//! Comandos IPC de Tauri v2 para host/servicio, equipos, presencia, roles, updater y sesiones remotas.

use crate::access::{
    api_create_user, api_delete_user, api_login, api_logout, api_patch_user, api_update_policy,
    fetch_admin_usage, fetch_admin_users, fetch_me, AccessIdentityDto, AccessPolicy,
    AdminUsersResp, CreateUserResp, PatchUserResp, ServerUsageDto,
};
use crate::config::{
    display_address, load_host_thumbnail_data_url, load_hosts, normalize_address, save_hosts,
    save_settings, SavedHost,
};
use crate::file_transfer::RemoteFileEntryDto;
use crate::host_service::HostInfoDto;
use crate::installer::{
    query_install_status, request_install_app_elevated, request_uninstall_app_elevated,
    InstallStatusDto,
};
use crate::keymap::{map_dom_key_event, map_js_mouse_button};
use crate::presence::fetch_presence;
use crate::session::{
    parse_codec, upload_file_via_cmd_tx, ConnectRequest, SessionCmd, SessionStateDto,
};
use crate::state::AppState;
use crate::updater::UpdateStateDto;
use arboard::Clipboard;
use randydesk_host::chat::ChatEntry;
use randydesk_proto::{
    normalize_relay_ws_url, CodecKind, InputEvent, StreamSettings, DEFAULT_RELAY_URL,
    STABLE_TARGET_FPS,
};
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;

/// Equipo guardado expuesto por `list_hosts`.
#[derive(Debug, Clone, Serialize)]
pub struct HostItemDto {
    pub id: String,
    pub name: String,
    pub address: String,
    pub display_address: String,
    pub favorite: bool,
    pub color_idx: u8,
    pub last_connected: u64,
    pub codec: CodecKind,
    pub quality: u8,
    pub fps: u8,
    pub thumbnail_data_url: Option<String>,
}

/// Ajustes globales expuestos por `get_settings`.
#[derive(Debug, Clone, Serialize)]
pub struct SettingsDto {
    pub relay_url: String,
    pub relay_disabled: bool,
    pub default_relay_url: String,
    pub version: String,
    pub minimize_to_tray: bool,
}

/// Resultado de actualizar la URL del servidor Relay.
#[derive(Debug, Clone, Serialize)]
pub struct SaveRelayResultDto {
    pub message: String,
    pub relay_disabled: bool,
    pub relay_url: String,
}

/// Resultado de `open_session`.
#[derive(Debug, Clone, Serialize)]
pub struct OpenSessionResp {
    pub session_id: String,
}

/// Resultado de `download_remote_file`.
#[derive(Debug, Clone, Serialize)]
pub struct DownloadFileResp {
    pub saved_to: String,
}

/// Resultado de `upload_remote_file`.
#[derive(Debug, Clone, Serialize)]
pub struct UploadFileResp {
    pub uploaded: String,
}

// ========================= Host / Servicio SYSTEM =========================

/// Devuelve el estado vivo del host local y del servicio Windows `SYSTEM`.
#[tauri::command]
pub fn get_host_info(state: State<'_, AppState>) -> Result<HostInfoDto, String> {
    let mut host = state
        .host
        .lock()
        .map_err(|_| "Controlador de host bloqueado".to_string())?;
    Ok(host.snapshot())
}

/// Copia texto al portapapeles local de Windows.
#[tauri::command]
pub fn copy_text(text: String) -> Result<(), String> {
    let mut cb = Clipboard::new().map_err(|e| format!("No se pudo abrir el portapapeles: {e}"))?;
    cb.set_text(text)
        .map_err(|e| format!("No se pudo copiar al portapapeles: {e}"))
}

/// Configura o limpia la contraseña opcional (PIN) del equipo local.
#[tauri::command]
pub fn set_host_password(state: State<'_, AppState>, password: String) -> Result<(), String> {
    let mut host = state
        .host
        .lock()
        .map_err(|_| "Controlador de host bloqueado".to_string())?;
    host.set_password(password)
}

/// Actualiza el puerto UDP QUIC de recepción local.
#[tauri::command]
pub fn set_host_port(state: State<'_, AppState>, port: u16) -> Result<(), String> {
    let mut host = state
        .host
        .lock()
        .map_err(|_| "Controlador de host bloqueado".to_string())?;
    host.set_port(port)
}

/// Inicia o pausa la recepción remota en este equipo.
#[tauri::command]
pub fn toggle_host_running(state: State<'_, AppState>, run: bool) -> Result<(), String> {
    let mut host = state
        .host
        .lock()
        .map_err(|_| "Controlador de host bloqueado".to_string())?;
    host.toggle_running(run)
}

/// Instala o actualiza el servicio Windows `SYSTEM` (bajo demanda con soporte UAC/SAS).
#[tauri::command]
pub fn install_or_update_service(state: State<'_, AppState>) -> Result<(), String> {
    let mut host = state
        .host
        .lock()
        .map_err(|_| "Controlador de host bloqueado".to_string())?;
    host.install_or_update_service()
}

/// Inicia el servicio `SYSTEM` instalado bajo demanda sin pedir UAC.
#[tauri::command]
pub fn start_system_service(state: State<'_, AppState>) -> Result<(), String> {
    let mut host = state
        .host
        .lock()
        .map_err(|_| "Controlador de host bloqueado".to_string())?;
    host.start_system_service()
}

/// Desinstala el servicio Windows `SYSTEM`.
#[tauri::command]
pub fn uninstall_system_service(state: State<'_, AppState>) -> Result<(), String> {
    let mut host = state
        .host
        .lock()
        .map_err(|_| "Controlador de host bloqueado".to_string())?;
    host.uninstall_system_service()
}

/// Relanza RandyDesk con privilegios de Administrador y cierra la instancia actual.
#[tauri::command]
pub fn relaunch_as_admin(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    randydesk_host::input::relaunch_as_admin().map_err(|e| format!("{e}"))?;
    state.prepare_exit();
    app.exit(0);
    Ok(())
}

/// Devuelve si RandyDesk está instalado en `C:\Program Files\RandyDesk\RandyDesk.exe` y accesos directos.
#[tauri::command]
pub fn get_install_status() -> InstallStatusDto {
    query_install_status()
}

/// Instala RandyDesk en Windows (`Program Files`, Menú Inicio, Escritorio, Aplicaciones instaladas y SYSTEM).
#[tauri::command]
pub fn install_app_to_windows(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let (host_id, port, password, relay_url) = {
        let mut host = state
            .host
            .lock()
            .map_err(|_| "Controlador de host bloqueado".to_string())?;
        host.install_params()
    };
    request_install_app_elevated(host_id.as_deref(), port, &password, relay_url.as_deref())
        .map_err(|e| format!("{e}"))?;
    state.prepare_exit();
    app.exit(0);
    Ok(())
}

/// Desinstala RandyDesk de Windows (accesos directos, Registro, servicio SYSTEM y `Program Files\RandyDesk`).
#[tauri::command]
pub fn uninstall_app_from_windows(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    request_uninstall_app_elevated().map_err(|e| format!("{e}"))?;
    state.prepare_exit();
    app.exit(0);
    Ok(())
}

// ========================= Equipos & Presencia =========================

/// Lista los equipos guardados con su dirección legible y miniatura JPEG en Data URL.
#[tauri::command]
pub fn list_hosts() -> Vec<HostItemDto> {
    load_hosts()
        .into_iter()
        .map(|h| {
            let disp = display_address(&h.address);
            let thumb = load_host_thumbnail_data_url(&h.address);
            HostItemDto {
                id: h.id,
                name: h.name,
                address: h.address,
                display_address: disp,
                favorite: h.favorite,
                color_idx: h.color_idx,
                last_connected: h.last_connected,
                codec: h.codec,
                quality: h.quality,
                fps: h.fps,
                thumbnail_data_url: thumb,
            }
        })
        .collect()
}

/// Crea o actualiza un equipo en `hosts.json`.
#[tauri::command]
pub fn save_host(
    id: Option<String>,
    name: String,
    address: String,
    color_idx: u8,
) -> Result<(), String> {
    let trimmed_addr = address.trim();
    if trimmed_addr.is_empty() {
        return Err("Ingresa un ID de 9 dígitos o una IP local válida.".to_string());
    }
    let normalized = normalize_address(trimmed_addr);
    let label = if name.trim().is_empty() {
        display_address(&normalized)
    } else {
        name.trim().to_string()
    };

    let mut hosts = load_hosts();
    let target_id = id.as_deref().map(str::trim).filter(|s| !s.is_empty());

    if let Some(existing_id) = target_id {
        if let Some(h) = hosts.iter_mut().find(|h| h.id == existing_id) {
            h.name = label;
            h.address = normalized;
            h.color_idx = color_idx % 7;
            return save_hosts(&hosts).map_err(|e| format!("{e}"));
        }
    }

    if let Some(h) = hosts.iter_mut().find(|h| h.address == normalized) {
        h.name = label;
        h.color_idx = color_idx % 7;
    } else {
        let mut created = SavedHost::new(label, normalized);
        created.color_idx = color_idx % 7;
        hosts.push(created);
    }
    save_hosts(&hosts).map_err(|e| format!("{e}"))
}

/// Elimina un equipo guardado por dirección normalizada.
#[tauri::command]
pub fn delete_host(address: String) -> Result<(), String> {
    let normalized = normalize_address(&address);
    let mut hosts = load_hosts();
    hosts.retain(|h| h.address != normalized && h.address != address);
    save_hosts(&hosts).map_err(|e| format!("{e}"))
}

/// Alterna el marcador de favorito de un equipo guardado.
#[tauri::command]
pub fn toggle_favorite(address: String) -> Result<(), String> {
    let normalized = normalize_address(&address);
    let mut hosts = load_hosts();
    if let Some(h) = hosts
        .iter_mut()
        .find(|h| h.address == normalized || h.address == address)
    {
        h.favorite = !h.favorite;
        save_hosts(&hosts).map_err(|e| format!("{e}"))?;
    }
    Ok(())
}

/// Consulta el estado Online/Offline de una lista de direcciones/IDs contra el servidor Relay.
#[tauri::command]
pub async fn get_presence(
    state: State<'_, AppState>,
    addresses: Vec<String>,
) -> Result<HashMap<String, bool>, String> {
    let (relay_url, access_key) = {
        let s = state
            .settings
            .lock()
            .map_err(|_| "Ajustes bloqueados".to_string())?;
        (s.normalized_relay_url(), s.trimmed_access_key())
    };
    Ok(fetch_presence(relay_url.as_deref(), access_key.as_deref(), &addresses).await)
}

// ========================= Ajustes & Relay =========================

/// Devuelve la configuración global (servidor Relay, bandeja del sistema y versión actual).
#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<SettingsDto, String> {
    let s = state
        .settings
        .lock()
        .map_err(|_| "Ajustes bloqueados".to_string())?;
    Ok(SettingsDto {
        relay_url: s.relay_url.clone(),
        relay_disabled: s.relay_disabled,
        default_relay_url: DEFAULT_RELAY_URL.to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        minimize_to_tray: s.minimize_to_tray,
    })
}

/// Activa o desactiva ocultar RandyDesk en la bandeja del sistema al pulsar cerrar (`X`).
#[tauri::command]
pub fn set_minimize_to_tray(state: State<'_, AppState>, enabled: bool) -> Result<bool, String> {
    let mut s = state
        .settings
        .lock()
        .map_err(|_| "Ajustes bloqueados".to_string())?;
    let prev = s.minimize_to_tray;
    s.minimize_to_tray = enabled;
    if let Err(err) = save_settings(&s) {
        s.minimize_to_tray = prev;
        return Err(format!("{err}"));
    }
    Ok(enabled)
}

/// Suspende el hook de teclado y oculta la ventana principal en la bandeja del sistema.
#[tauri::command]
pub fn hide_to_tray(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    if let Ok(mut hook) = state.keyboard_hook.lock() {
        hook.suspend_on_blur();
    }
    crate::tray::hide_main_window(&app);
    Ok(())
}

/// Valida, guarda y aplica una nueva URL de servidor Relay (vacía = modo solo LAN).
#[tauri::command]
pub fn save_relay_url(
    state: State<'_, AppState>,
    relay_url: String,
) -> Result<SaveRelayResultDto, String> {
    let trimmed = relay_url.trim();
    let (next_url, disabled, message) = if trimmed.is_empty() {
        (
            String::new(),
            true,
            "Relay desactivado (modo solo LAN).".to_string(),
        )
    } else {
        let Some(norm) = normalize_relay_ws_url(trimmed) else {
            return Err("URL inválida: usa wss://... o ws://...".to_string());
        };
        (norm, false, "Servidor Relay actualizado.".to_string())
    };

    let normalized_for_host = {
        let mut s = state
            .settings
            .lock()
            .map_err(|_| "Ajustes bloqueados".to_string())?;
        s.relay_url = next_url.clone();
        s.relay_disabled = disabled;
        save_settings(&s).map_err(|e| format!("{e}"))?;
        s.normalized_relay_url()
    };

    if let Ok(mut host) = state.host.lock() {
        host.set_relay_url(normalized_for_host);
    }

    Ok(SaveRelayResultDto {
        message,
        relay_disabled: disabled,
        relay_url: next_url,
    })
}

// ========================= Roles y Acceso (Cloudflare AccessControlDO) =========================

fn read_relay_and_key(state: &State<'_, AppState>) -> Result<(Option<String>, Option<String>), String> {
    let s = state
        .settings
        .lock()
        .map_err(|_| "Ajustes bloqueados".to_string())?;
    Ok((s.normalized_relay_url(), s.trimmed_access_key()))
}

fn require_access_key(state: &State<'_, AppState>) -> Result<(Option<String>, String), String> {
    let (relay_url, key_opt) = read_relay_and_key(state)?;
    let key = key_opt.ok_or_else(|| "Configura tu clave Senior primero.".to_string())?;
    Ok((relay_url, key))
}

/// Consulta `GET /api/me` para validar el rol actual (`senior` / `junior` / sin clave).
#[tauri::command]
pub async fn get_access_me(state: State<'_, AppState>) -> Result<AccessIdentityDto, String> {
    let (relay_url, access_key) = read_relay_and_key(&state)?;
    let has_saved = access_key.is_some();
    if relay_url.is_none() {
        state.set_access_user_label(None);
        return Ok(AccessIdentityDto::local_only(has_saved));
    }
    let id = fetch_me(relay_url.as_deref(), access_key.as_deref()).await?;
    state.set_access_user_label(if id.authenticated {
        id.label.clone()
    } else {
        None
    });
    Ok(AccessIdentityDto::from_identity(id, has_saved))
}

/// Inicia sesión con usuario y contraseña contra `/api/login` y guarda el token revocable en `settings.json`.
#[tauri::command]
pub async fn login_access_credentials(
    state: State<'_, AppState>,
    username: String,
    password: String,
) -> Result<AccessIdentityDto, String> {
    let clean_user = username.trim();
    if clean_user.is_empty() {
        return Err("Ingresa tu nombre de usuario.".to_string());
    }
    if password.trim().is_empty() {
        return Err("Ingresa tu contraseña.".to_string());
    }
    let relay_url = {
        let s = state
            .settings
            .lock()
            .map_err(|_| "Ajustes bloqueados".to_string())?;
        s.normalized_relay_url()
    };
    if relay_url.is_none() {
        return Err("Activa el servidor Relay en Ajustes antes de iniciar sesión.".to_string());
    }
    let resp = api_login(relay_url.as_deref(), clean_user, &password).await?;
    let token = resp.token.trim().to_string();
    if token.is_empty() {
        return Err("El servidor no devolvió un token de sesión válido.".to_string());
    }
    {
        let mut s = state
            .settings
            .lock()
            .map_err(|_| "Ajustes bloqueados".to_string())?;
        s.access_key = token;
        save_settings(&s).map_err(|e| format!("{e}"))?;
    }
    state.set_access_user_label(if resp.identity.authenticated {
        resp.identity.label.clone()
    } else {
        None
    });
    Ok(AccessIdentityDto::from_identity(resp.identity, true))
}

/// Guarda la clave personal en `settings.json` y la valida contra `GET /api/me`.
#[tauri::command]
pub async fn save_access_key(
    state: State<'_, AppState>,
    key: String,
) -> Result<AccessIdentityDto, String> {
    let cleaned = key.trim().to_string();
    let relay_url = {
        let mut s = state
            .settings
            .lock()
            .map_err(|_| "Ajustes bloqueados".to_string())?;
        s.access_key = cleaned.clone();
        save_settings(&s).map_err(|e| format!("{e}"))?;
        s.normalized_relay_url()
    };
    let has_saved = !cleaned.is_empty();
    if relay_url.is_none() {
        state.set_access_user_label(None);
        return Ok(AccessIdentityDto::local_only(has_saved));
    }
    let key_ref = if has_saved {
        Some(cleaned.as_str())
    } else {
        None
    };
    let id = fetch_me(relay_url.as_deref(), key_ref).await?;
    state.set_access_user_label(if id.authenticated {
        id.label.clone()
    } else {
        None
    });
    Ok(AccessIdentityDto::from_identity(id, has_saved))
}

/// Cierra la sesión en el servidor (best-effort), limpia la clave guardada en `settings.json` y refresca la identidad anónima.
#[tauri::command]
pub async fn clear_access_key(state: State<'_, AppState>) -> Result<AccessIdentityDto, String> {
    state.set_access_user_label(None);
    let (relay_url, old_key) = {
        let mut s = state
            .settings
            .lock()
            .map_err(|_| "Ajustes bloqueados".to_string())?;
        let prev_key = s.trimmed_access_key();
        let relay = s.normalized_relay_url();
        s.access_key.clear();
        save_settings(&s).map_err(|e| format!("{e}"))?;
        (relay, prev_key)
    };
    if relay_url.is_none() {
        return Ok(AccessIdentityDto::local_only(false));
    }
    if let Some(ref key) = old_key {
        let _ = api_logout(relay_url.as_deref(), key).await;
    }
    let id = fetch_me(relay_url.as_deref(), None).await?;
    Ok(AccessIdentityDto::from_identity(id, false))
}

/// Lista usuarios autorizados y política global (solo rol `senior`).
#[tauri::command]
pub async fn admin_list_users(state: State<'_, AppState>) -> Result<AdminUsersResp, String> {
    let (relay_url, key) = require_access_key(&state)?;
    fetch_admin_users(relay_url.as_deref(), &key).await
}

/// Consulta las métricas diarias (UTC) de consumo del servidor Cloudflare (solo rol `senior`).
#[tauri::command]
pub async fn admin_get_server_usage(state: State<'_, AppState>) -> Result<ServerUsageDto, String> {
    let (relay_url, key) = require_access_key(&state)?;
    fetch_admin_usage(relay_url.as_deref(), &key).await
}

/// Crea una nueva clave `senior` o `junior` (aleatoria o personalizada).
#[tauri::command]
pub async fn admin_create_user(
    state: State<'_, AppState>,
    label: String,
    role: String,
    custom_key: Option<String>,
) -> Result<CreateUserResp, String> {
    let clean_label = label.trim();
    if clean_label.is_empty() {
        return Err("Ingresa un nombre para la clave.".to_string());
    }
    let (relay_url, key) = require_access_key(&state)?;
    api_create_user(
        relay_url.as_deref(),
        &key,
        clean_label,
        role.trim(),
        custom_key.as_deref(),
    )
    .await
}

/// Revoca, reactiva o cambia el rol de un usuario existente.
#[tauri::command]
pub async fn admin_patch_user(
    state: State<'_, AppState>,
    id: String,
    active: Option<bool>,
    role: Option<String>,
) -> Result<PatchUserResp, String> {
    let (relay_url, key) = require_access_key(&state)?;
    api_patch_user(
        relay_url.as_deref(),
        &key,
        id.trim(),
        active,
        role.as_deref(),
    )
    .await
}

/// Elimina permanentemente un usuario autorizado.
#[tauri::command]
pub async fn admin_delete_user(state: State<'_, AppState>, id: String) -> Result<(), String> {
    let (relay_url, key) = require_access_key(&state)?;
    api_delete_user(relay_url.as_deref(), &key, id.trim()).await
}

/// Actualiza la política global de autenticación de clientes y hosts.
#[tauri::command]
pub async fn admin_update_policy(
    state: State<'_, AppState>,
    require_client_auth: bool,
    require_host_auth: bool,
) -> Result<AccessPolicy, String> {
    let (relay_url, key) = require_access_key(&state)?;
    let policy = AccessPolicy {
        require_client_auth,
        require_host_auth,
    };
    api_update_policy(relay_url.as_deref(), &key, &policy).await
}

// ========================= Actualizador en vivo =========================

/// Devuelve el estado actual del ciclo de actualización desde GitHub Releases.
#[tauri::command]
pub fn get_update_state(state: State<'_, AppState>) -> UpdateStateDto {
    state.updater.snapshot()
}

/// Dispara una comprobación inmediata de nuevas versiones.
#[tauri::command]
pub fn check_update_now(state: State<'_, AppState>, silent: bool) {
    state.updater.check_now(silent);
}

/// Descarga, verifica y aplica la actualización disponible cerrando la instancia actual.
#[tauri::command]
pub fn apply_update_now(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    let reinstall_service = state
        .host
        .lock()
        .map(|mut h| h.is_service_installed())
        .unwrap_or(false);
    let app_clone = app.clone();
    state.updater.apply_now(reinstall_service, move || {
        if let Some(st) = app_clone.try_state::<AppState>() {
            st.prepare_exit();
        }
        app_clone.exit(0);
    })
}

// ========================= Sesiones Remotas =========================

/// Abre una sesión remota y comienza a transmitir parches binarios RGBA o H.264 Annex-B sobre `on_frame`.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn open_session(
    state: State<'_, AppState>,
    address: String,
    title: String,
    password: String,
    codec: String,
    quality: u8,
    fps: u8,
    on_frame: Channel<InvokeResponseBody>,
    h264_passthrough: Option<bool>,
) -> Result<OpenSessionResp, String> {
    let normalized = normalize_address(&address);
    let expected_fingerprint = load_hosts()
        .into_iter()
        .find(|h| h.address == normalized)
        .and_then(|h| h.fingerprint_sha256);

    let (relay_url, access_key) = read_relay_and_key(&state)?;
    let req = ConnectRequest {
        original_address: normalized.clone(),
        address: normalized,
        password,
        expected_fingerprint,
        relay_url,
        access_key,
        settings: StreamSettings {
            codec: parse_codec(&codec),
            jpeg_quality: quality.clamp(35, 100),
            target_fps: fps.clamp(5, STABLE_TARGET_FPS),
        },
        stream_scale: 100,
        monitor_index: 0,
        audio_enabled: true,
        h264_passthrough: h264_passthrough.unwrap_or(false),
        block_remote_input: false,
    };

    let session_id = state.sessions.open_session(req, title, on_frame)?;
    Ok(OpenSessionResp { session_id })
}

/// Cierra una sesión remota activa, desactiva el hook de teclado si apuntaba a ella y guarda su última miniatura JPEG.
#[tauri::command]
pub fn close_session(state: State<'_, AppState>, session_id: String) {
    if let Ok(mut hook) = state.keyboard_hook.lock() {
        hook.deactivate_for_session(&session_id);
    }
    state.sessions.close_session(&session_id);
}

/// Activa o desactiva el passthrough binario H.264 Annex-B (WebCodecs GPU) y solicita un keyframe al host.
#[tauri::command]
pub fn set_h264_passthrough(
    state: State<'_, AppState>,
    session_id: String,
    enabled: bool,
) -> Result<(), String> {
    state.sessions.set_h264_passthrough(&session_id, enabled)
}

/// Activa o desactiva el hook nativo (`WH_KEYBOARD_LL`) para interceptar `Win` y `Alt+Tab` hacia la sesión remota.
#[tauri::command]
pub fn set_keyboard_capture(
    state: State<'_, AppState>,
    session_id: String,
    enabled: bool,
) -> Result<(), String> {
    let mut hook = state
        .keyboard_hook
        .lock()
        .map_err(|_| "Controlador de teclado bloqueado".to_string())?;
    if enabled {
        let tx = state.sessions.cmd_sender(&session_id)?;
        state.sessions.sync_lock_states(&session_id, true);
        hook.activate_for_session(session_id, tx);
    } else {
        hook.deactivate_for_session(&session_id);
    }
    Ok(())
}

/// Bloquea o desbloquea el teclado y ratón físico del equipo remoto (permite seguir operando desde aquí).
#[tauri::command]
pub fn set_block_remote_input(
    state: State<'_, AppState>,
    session_id: String,
    enabled: bool,
) -> Result<(), String> {
    state.sessions.set_block_remote_input(&session_id, enabled)
}

/// Solicita al equipo remoto iniciar la instalación de RandyDesk como servicio SYSTEM (muestra UAC local).
#[tauri::command]
pub fn request_remote_install(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<(), String> {
    state.sessions.request_remote_install(&session_id)
}

/// Devuelve el estado y métricas vivas de una sesión remota.
#[tauri::command]
pub fn get_session_state(
    state: State<'_, AppState>,
    session_id: String,
) -> Result<SessionStateDto, String> {
    state.sessions.get_state(&session_id)
}

/// Inyecta un evento de puntero (`move`, `down`, `up`) con coordenadas normalizadas `[0..1]`.
#[tauri::command]
pub fn send_mouse_event(
    state: State<'_, AppState>,
    session_id: String,
    kind: String,
    x: f32,
    y: f32,
    button: u8,
) -> Result<(), String> {
    let x_norm = x.clamp(0.0, 1.0);
    let y_norm = y.clamp(0.0, 1.0);
    match kind.as_str() {
        "move" => state
            .sessions
            .send_input(&session_id, InputEvent::MouseMove { x_norm, y_norm }),
        "down" | "up" => {
            let _ = state
                .sessions
                .send_input(&session_id, InputEvent::MouseMove { x_norm, y_norm });
            if let Some(btn) = map_js_mouse_button(button) {
                state.sessions.send_input(
                    &session_id,
                    InputEvent::MouseButton {
                        button: btn,
                        down: kind == "down",
                    },
                )?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

/// Convierte deltas de `WheelEvent` del DOM (`deltaY > 0` = bajar) al convenio Win32
/// (`MOUSEEVENTF_WHEEL > 0` = subir, `MOUSEEVENTF_HWHEEL > 0` = derecha) sin desbordamiento.
fn dom_wheel_to_win32(delta_x: f32, delta_y: f32) -> (i16, i16) {
    let dx = if delta_x.is_finite() {
        delta_x.round().clamp(i16::MIN as f32, i16::MAX as f32) as i16
    } else {
        0
    };
    let dy = if delta_y.is_finite() {
        (-delta_y).round().clamp(i16::MIN as f32, i16::MAX as f32) as i16
    } else {
        0
    };
    (dx, dy)
}

/// Inyecta un evento de rueda del ratón vertical/horizontal convirtiendo signo DOM → Win32.
#[tauri::command]
pub fn send_wheel_event(
    state: State<'_, AppState>,
    session_id: String,
    delta_x: f32,
    delta_y: f32,
) -> Result<(), String> {
    let (dx, dy) = dom_wheel_to_win32(delta_x, delta_y);
    if dx == 0 && dy == 0 {
        return Ok(());
    }
    state
        .sessions
        .send_input(&session_id, InputEvent::MouseWheel { delta_x: dx, delta_y: dy })
}

/// Payload del evento `"session-paste-notice"` emitido al pegar archivos `CF_HDROP` mediante `Ctrl+V`.
#[derive(Debug, Clone, Serialize)]
struct SessionPasteNoticePayload {
    session_id: String,
    kind: &'static str,
    message: String,
}

fn emit_paste_notice(app: &AppHandle, session_id: &str, kind: &'static str, message: String) {
    let _ = app.emit(
        "session-paste-notice",
        SessionPasteNoticePayload {
            session_id: session_id.to_string(),
            kind,
            message,
        },
    );
}

fn is_lock_key_code(code: &str) -> bool {
    matches!(code, "CapsLock" | "NumLock" | "ScrollLock")
}

/// Teclas que siempre deben permanecer locales en el equipo del técnico (nunca inyectarse en el remoto).
fn is_local_only_key_code(code: &str) -> bool {
    code == "PrintScreen"
}

fn is_ctrl_only_modifiers(ctrl: bool, alt: bool, shift: bool, win: bool) -> bool {
    ctrl && !alt && !shift && !win
}

fn is_shift_only_modifiers(ctrl: bool, alt: bool, shift: bool, win: bool) -> bool {
    shift && !ctrl && !alt && !win
}

/// Determina si la combinación actual corresponde a pegar (`Ctrl+V` o `Shift+Insert`).
fn is_paste_shortcut(code: &str, ctrl_only: bool, shift_only: bool) -> bool {
    (ctrl_only && code == "KeyV") || (shift_only && code == "Insert")
}

fn read_modifier_flags() -> (bool, bool, bool, bool) {
    let is_down = |vk: i32| unsafe { (GetAsyncKeyState(vk) as u16 & 0x8000) != 0 };
    (
        is_down(0x11),
        is_down(0x12),
        is_down(0x10),
        is_down(0x5B) || is_down(0x5C),
    )
}

fn format_paste_start_notice(files: &[PathBuf]) -> String {
    if files.len() == 1 {
        let name = files[0]
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("archivo");
        format!("Pegando archivo «{name}» en el equipo remoto...")
    } else {
        format!("Pegando {} archivos en el equipo remoto...", files.len())
    }
}

fn spawn_paste_files_upload(
    app: AppHandle,
    state: &State<'_, AppState>,
    session_id: &str,
    files: Vec<PathBuf>,
) {
    let Ok(tx) = state.sessions.cmd_sender(session_id) else {
        return;
    };
    let (x, y) = state.sessions.last_mouse_norm(session_id);
    let target_dir = randydesk_proto::encode_drop_at_dir(x, y);
    let sid = session_id.to_string();
    emit_paste_notice(&app, &sid, "info", format_paste_start_notice(&files));

    state.sessions.runtime_handle().spawn(async move {
        let total = files.len();
        let mut uploaded = 0usize;
        let mut first_err: Option<String> = None;

        for local_path in files {
            match upload_file_via_cmd_tx(&tx, local_path, target_dir.clone()).await {
                Ok(_) => uploaded += 1,
                Err(err) => {
                    if first_err.is_none() {
                        first_err = Some(err);
                    }
                }
            }
        }

        if let Some(err) = first_err {
            let msg = if uploaded > 0 {
                format!("Se pegaron {uploaded} de {total} archivos ({err}).")
            } else {
                format!("No se pudo pegar el archivo en el equipo remoto: {err}")
            };
            emit_paste_notice(&app, &sid, "error", msg);
        } else {
            let msg = if uploaded == 1 {
                "Archivo pegado en el equipo remoto.".to_string()
            } else {
                format!("{uploaded} archivos pegados en el equipo remoto.")
            };
            emit_paste_notice(&app, &sid, "success", msg);
        }
    });
}

/// Inyecta una tecla física o carácter Unicode (`ñ`, tildes) con sincronización real de `Bloq Mayús` y portapapeles `Ctrl+C`/`Ctrl+V`.
#[tauri::command]
pub fn send_key_event(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    code: String,
    key: String,
    down: bool,
) -> Result<(), String> {
    if is_local_only_key_code(&code) {
        return Ok(());
    }

    if is_lock_key_code(&code) {
        let fallback_key = map_dom_key_event(&code, &key, down);
        return state
            .sessions
            .send_lock_key_event(&session_id, down, fallback_key);
    }

    if !down && matches!(code.as_str(), "KeyV" | "Insert") {
        if let Some(clip) = state.sessions.clipboard_sync(&session_id) {
            if let Ok(mut cb) = clip.lock_state() {
                if let Some(at) = cb.suppressed_paste_at.take() {
                    if at.elapsed() < Duration::from_secs(2) {
                        return Ok(());
                    }
                }
            }
        }
    }

    if down {
        // Sincroniza Bloq Mayús/Num/Despl FIFO antes de la tecla si cambió fuera de RandyDesk.
        state.sessions.sync_lock_states(&session_id, false);

        let (ctrl, alt, shift, win) = read_modifier_flags();
        let ctrl_only = is_ctrl_only_modifiers(ctrl, alt, shift, win);
        let shift_only = is_shift_only_modifiers(ctrl, alt, shift, win);
        if ctrl_only && matches!(code.as_str(), "KeyC" | "KeyX") {
            if let Some(clip) = state.sessions.clipboard_sync(&session_id) {
                if let Ok(mut cb) = clip.lock_state() {
                    cb.mark_remote_copy_intent();
                }
            }
        } else if is_paste_shortcut(&code, ctrl_only, shift_only) {
            if let Some(clip) = state.sessions.clipboard_sync(&session_id) {
                let caps = state.sessions.session_protocol_caps(&session_id);
                if let Ok(tx) = state.sessions.cmd_sender(&session_id) {
                    // Portapapeles privado bajo demanda: envía texto/imagen local en orden FIFO
                    // exclusivamente al pulsar Ctrl+V / Shift+Insert dentro de la sesión remota.
                    clip.poll_and_enqueue(&tx, caps);
                }

                let files_to_upload: Option<Vec<PathBuf>> = {
                    let mut guard = clip.lock_state().ok();
                    match guard.as_mut() {
                        Some(cb)
                            if cb.local_clipboard_is_newest
                                && !cb.pending_local_files.is_empty() =>
                        {
                            if cb
                                .suppressed_paste_at
                                .is_some_and(|at| at.elapsed() < Duration::from_secs(2))
                            {
                                return Ok(());
                            }
                            let valid: Vec<PathBuf> = cb
                                .pending_local_files
                                .iter()
                                .filter(|p| p.is_file())
                                .cloned()
                                .collect();
                            if valid.is_empty() {
                                cb.pending_local_files.clear();
                                cb.local_clipboard_is_newest = false;
                                None
                            } else {
                                cb.suppressed_paste_at = Some(Instant::now());
                                Some(valid)
                            }
                        }
                        _ => None,
                    }
                };

                if let Some(files) = files_to_upload {
                    spawn_paste_files_upload(app, &state, &session_id, files);
                    return Ok(());
                }
            }
        }
    }

    if let Some(ev) = map_dom_key_event(&code, &key, down) {
        state.sessions.send_input(&session_id, ev)?;
    }
    Ok(())
}

/// Actualiza en vivo códec, calidad, FPS, escala de transmisión, monitor y audio de la sesión.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn update_session_settings(
    state: State<'_, AppState>,
    session_id: String,
    codec: String,
    quality: u8,
    fps: u8,
    scale_pct: u8,
    monitor: Option<u8>,
    audio_enabled: bool,
    audio_volume: f32,
) -> Result<(), String> {
    let tx = state.sessions.cmd_sender(&session_id)?;
    let _ = tx.try_send(SessionCmd::UpdateSettings(StreamSettings {
        codec: parse_codec(&codec),
        jpeg_quality: quality.clamp(35, 100),
        target_fps: fps.clamp(5, STABLE_TARGET_FPS),
    }));
    let _ = tx.try_send(SessionCmd::SetStreamScale(scale_pct.clamp(50, 100)));
    if let Some(idx) = monitor {
        let _ = tx.try_send(SessionCmd::SelectMonitor(idx));
    }
    let vol_pct = if audio_volume <= 1.0 {
        (audio_volume.clamp(0.0, 1.0) * 100.0).round() as u8
    } else {
        audio_volume.clamp(0.0, 100.0).round() as u8
    };
    state
        .sessions
        .set_audio_local(&session_id, audio_enabled, vol_pct);
    let _ = tx.try_send(SessionCmd::SetAudioEnabled(audio_enabled));
    Ok(())
}

/// Envía una acción especial remota (`sas`, `lock`, `taskmgr`, `win`, `keyframe`, `clipboard_*`).
#[tauri::command]
pub fn send_special_action(
    state: State<'_, AppState>,
    session_id: String,
    action: String,
) -> Result<(), String> {
    state.sessions.send_special_action(&session_id, &action)
}

/// Lista archivos y carpetas de una ruta remota (vacío = escritorio remoto por defecto).
#[tauri::command]
pub async fn list_remote_files(
    state: State<'_, AppState>,
    session_id: String,
    path: String,
) -> Result<Vec<RemoteFileEntryDto>, String> {
    let tx = state.sessions.cmd_sender(&session_id)?;
    let (reply_tx, reply_rx) = oneshot::channel();
    tx.send(SessionCmd::ListFiles {
        path,
        reply: reply_tx,
    })
    .await
    .map_err(|_| "Sesión remota cerrada".to_string())?;

    tokio::time::timeout(Duration::from_secs(15), reply_rx)
        .await
        .map_err(|_| "Tiempo de espera agotado al listar archivos remotos".to_string())?
        .map_err(|_| "Canal de respuesta cerrado".to_string())?
}

/// Pide carpeta local al usuario y descarga el archivo remoto cifrado en bloques de `128 KiB`.
#[tauri::command]
pub async fn download_remote_file(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    remote_path: String,
) -> Result<DownloadFileResp, String> {
    let (pick_tx, pick_rx) = oneshot::channel();
    app.dialog()
        .file()
        .set_title("Seleccionar carpeta de destino")
        .pick_folder(move |folder| {
            let _ = pick_tx.send(folder);
        });

    let picked = pick_rx
        .await
        .map_err(|_| "No se pudo abrir el selector de carpeta".to_string())?
        .ok_or_else(|| "Descarga cancelada por el usuario".to_string())?;

    let local_dir = picked
        .into_path()
        .map_err(|e| format!("Ruta local inválida: {e}"))?;

    let tx = state.sessions.cmd_sender(&session_id)?;
    let (reply_tx, reply_rx) = oneshot::channel();
    tx.send(SessionCmd::DownloadFile {
        remote_path,
        local_dir,
        reply: reply_tx,
    })
    .await
    .map_err(|_| "Sesión remota cerrada".to_string())?;

    let saved_to = reply_rx
        .await
        .map_err(|_| "Transferencia interrumpida".to_string())??;
    Ok(DownloadFileResp { saved_to })
}

/// Pide un archivo local al usuario y lo sube cifrado hacia `remote_dir`.
#[tauri::command]
pub async fn upload_remote_file(
    app: AppHandle,
    state: State<'_, AppState>,
    session_id: String,
    remote_dir: String,
) -> Result<UploadFileResp, String> {
    let (pick_tx, pick_rx) = oneshot::channel();
    app.dialog()
        .file()
        .set_title("Seleccionar archivo para subir al equipo remoto")
        .pick_file(move |file| {
            let _ = pick_tx.send(file);
        });

    let picked = pick_rx
        .await
        .map_err(|_| "No se pudo abrir el selector de archivo".to_string())?
        .ok_or_else(|| "Subida cancelada por el usuario".to_string())?;

    let local_path = picked
        .into_path()
        .map_err(|e| format!("Ruta de archivo inválida: {e}"))?;

    let tx = state.sessions.cmd_sender(&session_id)?;
    let (reply_tx, reply_rx) = oneshot::channel();
    tx.send(SessionCmd::UploadFile {
        local_path,
        remote_dir,
        reply: reply_tx,
    })
    .await
    .map_err(|_| "Sesión remota cerrada".to_string())?;

    let uploaded = reply_rx
        .await
        .map_err(|_| "Transferencia interrumpida".to_string())??;
    Ok(UploadFileResp { uploaded })
}

/// Resuelve el directorio destino para archivos arrastrados: carpeta explícita > coordenadas normalizadas > Escritorio.
fn resolve_drop_target_dir(
    remote_dir: Option<&str>,
    drop_x_norm: Option<f32>,
    drop_y_norm: Option<f32>,
) -> String {
    if let Some(dir) = remote_dir.map(str::trim).filter(|s| !s.is_empty()) {
        return dir.to_string();
    }
    if let (Some(x), Some(y)) = (drop_x_norm, drop_y_norm) {
        if x.is_finite() && y.is_finite() {
            return randydesk_proto::encode_drop_at_dir(x, y);
        }
    }
    String::new()
}

/// Sube uno o varios archivos locales arrastrados sobre la pantalla remota hacia `remote_dir` o el destino bajo el cursor.
#[tauri::command]
pub async fn upload_dropped_files(
    state: State<'_, AppState>,
    session_id: String,
    local_paths: Vec<String>,
    remote_dir: Option<String>,
    drop_x_norm: Option<f32>,
    drop_y_norm: Option<f32>,
) -> Result<Vec<String>, String> {
    let files: Vec<std::path::PathBuf> = local_paths
        .into_iter()
        .map(std::path::PathBuf::from)
        .filter(|p| p.is_file())
        .collect();
    if files.is_empty() {
        return Err("Arrastra uno o más archivos válidos (las carpetas no están soportadas aún).".to_string());
    }

    let target_dir = resolve_drop_target_dir(remote_dir.as_deref(), drop_x_norm, drop_y_norm);
    let mut uploaded_paths = Vec::with_capacity(files.len());

    for local_path in files {
        let saved = state
            .sessions
            .upload_file(&session_id, local_path, target_dir.clone())
            .await?;
        uploaded_paths.push(saved);
    }

    Ok(uploaded_paths)
}

/// Cancela una transferencia de archivo activa o pendiente (subida o descarga) dentro de la sesión.
#[tauri::command]
pub fn cancel_file_transfer(
    state: State<'_, AppState>,
    session_id: String,
    transfer_id: u64,
) -> Result<(), String> {
    state.sessions.cancel_file_transfer(&session_id, transfer_id)
}

// ========================= Chat en vivo (Técnico <-> Host) =========================

/// Envía un mensaje de chat al equipo remoto conectado (requiere host v1.0.17 / protocolo v9).
#[tauri::command]
pub fn send_session_chat(
    state: State<'_, AppState>,
    session_id: String,
    text: String,
) -> Result<(), String> {
    let sender = state
        .access_user_label()
        .unwrap_or_else(|| "Técnico".to_string());
    state.sessions.send_chat(&session_id, sender, text)
}

/// Devuelve el historial de mensajes del chat local en este equipo (modo embebido o servicio SYSTEM).
#[tauri::command]
pub fn get_host_chat_messages(state: State<'_, AppState>) -> Vec<ChatEntry> {
    state.host_chat.messages()
}

/// Envía una respuesta del usuario local hacia el técnico conectado.
#[tauri::command]
pub async fn send_host_chat_reply(
    state: State<'_, AppState>,
    text: String,
) -> Result<(), String> {
    state.host_chat.send_reply(text).await
}

/// Limpia el historial de chat del equipo local (modo embebido o servicio SYSTEM).
#[tauri::command]
pub fn clear_host_chat(state: State<'_, AppState>) -> Result<(), String> {
    state.host_chat.clear()
}

#[cfg(test)]
mod tests {
    use super::{
        dom_wheel_to_win32, format_paste_start_notice, is_ctrl_only_modifiers,
        is_local_only_key_code, is_lock_key_code, is_paste_shortcut, is_shift_only_modifiers,
        resolve_drop_target_dir,
    };
    use std::path::PathBuf;

    #[test]
    fn converts_dom_wheel_signs_to_win32_without_overflow() {
        // DOM bajar (+120) -> Win32 bajar (-120); DOM subir (-120) -> Win32 subir (+120)
        assert_eq!(dom_wheel_to_win32(0.0, 120.0), (0, -120));
        assert_eq!(dom_wheel_to_win32(0.0, -120.0), (0, 120));
        // Horizontal conserva el mismo signo (+ = derecha, - = izquierda)
        assert_eq!(dom_wheel_to_win32(120.0, 0.0), (120, 0));
        assert_eq!(dom_wheel_to_win32(-120.0, 0.0), (-120, 0));
        // Clamping seguro y valores no finitos
        assert_eq!(dom_wheel_to_win32(f32::NAN, f32::INFINITY), (0, 0));
        assert_eq!(dom_wheel_to_win32(99_999.0, -99_999.0), (i16::MAX, i16::MAX));
        assert_eq!(dom_wheel_to_win32(-99_999.0, 99_999.0), (i16::MIN, i16::MIN));
    }

    #[test]
    fn resolves_drop_target_dir_priority_and_sanitizes_coords() {
        // Carpeta explícita siempre tiene prioridad sobre las coordenadas de arrastre.
        assert_eq!(
            resolve_drop_target_dir(Some("  C:\\Users\\Demo\\Docs  "), Some(0.25), Some(0.75)),
            "C:\\Users\\Demo\\Docs"
        );
        // Sin carpeta explícita (None o solo espacios) y coordenadas finitas -> marcador __DROP_AT__:.
        let encoded = resolve_drop_target_dir(Some("   "), Some(0.25), Some(0.75));
        assert_eq!(encoded, randydesk_proto::encode_drop_at_dir(0.25, 0.75));
        assert!(encoded.starts_with(randydesk_proto::DROP_AT_PREFIX));
        // Coordenadas ausentes o no finitas -> carpeta por defecto vacía.
        assert_eq!(resolve_drop_target_dir(None, None, None), "");
        assert_eq!(resolve_drop_target_dir(Some(""), Some(f32::NAN), Some(0.5)), "");
        assert_eq!(
            resolve_drop_target_dir(None, Some(0.5), Some(f32::INFINITY)),
            ""
        );
    }

    #[test]
    fn recognizes_lock_keys_and_ctrl_only_modifiers() {
        assert!(is_lock_key_code("CapsLock"));
        assert!(is_lock_key_code("NumLock"));
        assert!(is_lock_key_code("ScrollLock"));
        assert!(!is_lock_key_code("KeyA"));
        assert!(!is_lock_key_code("ShiftLeft"));

        assert!(is_ctrl_only_modifiers(true, false, false, false));
        assert!(!is_ctrl_only_modifiers(false, false, false, false));
        // AltGr en teclado español activa Ctrl + Alt simultáneamente: no debe tratarse como Ctrl+V
        assert!(!is_ctrl_only_modifiers(true, true, false, false));
        assert!(!is_ctrl_only_modifiers(true, false, true, false));
        assert!(!is_ctrl_only_modifiers(true, false, false, true));

        // Shift+Insert y Ctrl+V activan pegado bajo demanda; PrintScreen siempre queda local.
        assert!(is_shift_only_modifiers(false, false, true, false));
        assert!(!is_shift_only_modifiers(true, false, true, false));
        assert!(is_paste_shortcut("KeyV", true, false));
        assert!(is_paste_shortcut("Insert", false, true));
        assert!(!is_paste_shortcut("KeyV", false, true));
        assert!(!is_paste_shortcut("Insert", true, false));
        assert!(!is_paste_shortcut("KeyC", true, false));
        assert!(is_local_only_key_code("PrintScreen"));
        assert!(!is_local_only_key_code("KeyS"));
    }

    #[test]
    fn formats_paste_notice_in_spanish_for_single_and_multiple_files() {
        let single = format_paste_start_notice(&[PathBuf::from(r"C:\Temp\reporte.pdf")]);
        assert!(single.contains("reporte.pdf"));
        assert!(single.contains("Pegando archivo"));

        let multi = format_paste_start_notice(&[
            PathBuf::from(r"C:\Temp\a.txt"),
            PathBuf::from(r"C:\Temp\b.txt"),
        ]);
        assert_eq!(multi, "Pegando 2 archivos en el equipo remoto...");
    }
}
