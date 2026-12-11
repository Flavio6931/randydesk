//! Despachador JSON (`randydesk_invoke`) con cobertura completa de los comandos de `randydesk-core::actions`.

use crate::{push_event, FfiContext, FfiEvent};
use randydesk_core::actions;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Serialize)]
struct OkEnvelope<T: Serialize> {
    ok: bool,
    data: T,
}

#[derive(Serialize)]
struct ErrEnvelope {
    ok: bool,
    error: String,
}

/// Serializa una respuesta de éxito en el formato estándar `{"ok":true,"data":...}`.
pub(crate) fn encode_ok<T: Serialize>(data: T) -> String {
    serde_json::to_string(&OkEnvelope { ok: true, data })
        .unwrap_or_else(|e| encode_err(format!("Error serializando respuesta JSON: {e}")))
}

/// Serializa una respuesta de error en el formato estándar `{"ok":false,"error":"..."}`.
pub(crate) fn encode_err(error: impl Into<String>) -> String {
    serde_json::to_string(&ErrEnvelope {
        ok: false,
        error: error.into(),
    })
    .unwrap_or_else(|_| r#"{"ok":false,"error":"Error interno serializando respuesta"}"#.to_string())
}

fn parse_args<T: for<'de> Deserialize<'de>>(value: Value) -> Result<T, String> {
    serde_json::from_value(value).map_err(|e| format!("Parámetros inválidos: {e}"))
}

/// Lista canónica de todos los comandos soportados por `randydesk_invoke`.
pub(crate) fn is_known_command(cmd: &str) -> bool {
    matches!(
        cmd,
        "get_host_info"
            | "get_install_status"
            | "get_settings"
            | "list_hosts"
            | "save_host"
            | "delete_host"
            | "toggle_favorite"
            | "check_presence"
            | "get_access_identity"
            | "login_access_credentials"
            | "save_access_key"
            | "clear_access_key"
            | "admin_list_users"
            | "admin_create_user"
            | "admin_patch_user"
            | "admin_delete_user"
            | "admin_update_policy"
            | "admin_get_server_usage"
            | "get_update_state"
            | "check_update_now"
            | "apply_update_now"
            | "set_minimize_to_tray"
            | "set_host_password"
            | "set_host_port"
            | "set_relay_url"
            | "set_host_running"
            | "install_service"
            | "start_service"
            | "uninstall_service"
            | "relaunch_as_admin"
            | "install_app"
            | "uninstall_app"
            | "copy_text"
            | "get_host_chat_messages"
            | "send_host_chat_reply"
            | "clear_host_chat"
            | "connect_session"
            | "disconnect_session"
            | "get_session_state"
            | "set_session_video"
            | "set_session_audio"
            | "set_session_monitor"
            | "set_session_keyboard_capture"
            | "set_session_block_remote_input"
            | "send_session_special"
            | "request_remote_install"
            | "send_session_chat"
            | "list_remote_files"
            | "download_remote_file"
            | "upload_remote_file"
            | "upload_dropped_files"
            | "cancel_file_transfer"
            | "prepare_exit"
            | "set_window_focused"
    )
}

#[derive(Deserialize)]
struct SaveHostArgs {
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: String,
    address: String,
    #[serde(default, alias = "colorIdx")]
    color_idx: u8,
}

#[derive(Deserialize)]
struct AddressArgs {
    address: String,
}

#[derive(Deserialize)]
struct CheckPresenceArgs {
    #[serde(default)]
    addresses: Vec<String>,
}

#[derive(Deserialize)]
struct LoginArgs {
    username: String,
    password: String,
}

#[derive(Deserialize)]
struct SaveAccessKeyArgs {
    key: String,
}

#[derive(Deserialize)]
struct AdminCreateUserArgs {
    label: String,
    role: String,
    #[serde(default, alias = "customKey")]
    custom_key: Option<String>,
}

#[derive(Deserialize)]
struct AdminPatchUserArgs {
    id: String,
    #[serde(default)]
    active: Option<bool>,
    #[serde(default)]
    role: Option<String>,
}

#[derive(Deserialize)]
struct IdArgs {
    id: String,
}

#[derive(Deserialize)]
struct AdminUpdatePolicyArgs {
    #[serde(alias = "requireClientAuth")]
    require_client_auth: bool,
    #[serde(alias = "requireHostAuth")]
    require_host_auth: bool,
}

#[derive(Deserialize)]
struct CheckUpdateArgs {
    #[serde(default)]
    silent: bool,
}

#[derive(Deserialize)]
struct EnabledArgs {
    enabled: bool,
}

#[derive(Deserialize)]
struct PasswordArgs {
    password: String,
}

#[derive(Deserialize)]
struct PortArgs {
    port: u16,
}

#[derive(Deserialize)]
struct RelayUrlArgs {
    #[serde(alias = "relayUrl", alias = "url")]
    relay_url: String,
}

#[derive(Deserialize)]
struct HostRunningArgs {
    #[serde(alias = "run")]
    running: bool,
}

#[derive(Deserialize)]
struct TextArgs {
    text: String,
}

fn default_codec() -> String {
    "h264".to_string()
}

fn default_quality() -> u8 {
    72
}

fn default_fps() -> u8 {
    randydesk_proto::STABLE_TARGET_FPS
}

#[derive(Deserialize)]
struct ConnectSessionArgs {
    address: String,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    password: String,
    #[serde(default = "default_codec")]
    codec: String,
    #[serde(default = "default_quality")]
    quality: u8,
    #[serde(default = "default_fps")]
    fps: u8,
}

#[derive(Deserialize)]
struct SessionIdArgs {
    #[serde(alias = "sessionId")]
    session_id: String,
}

#[derive(Deserialize)]
struct SetSessionVideoArgs {
    #[serde(alias = "sessionId")]
    session_id: String,
    #[serde(default)]
    codec: Option<String>,
    #[serde(default)]
    quality: Option<u8>,
    #[serde(default)]
    fps: Option<u8>,
    #[serde(default, alias = "scalePct", alias = "scale")]
    scale_pct: Option<u8>,
}

#[derive(Deserialize)]
struct SetSessionAudioArgs {
    #[serde(alias = "sessionId")]
    session_id: String,
    enabled: bool,
    #[serde(default)]
    volume: Option<f32>,
}

#[derive(Deserialize)]
struct SetSessionMonitorArgs {
    #[serde(alias = "sessionId")]
    session_id: String,
    #[serde(alias = "monitorIndex", alias = "monitor", alias = "index")]
    monitor_index: u8,
}

#[derive(Deserialize)]
struct SessionEnabledArgs {
    #[serde(alias = "sessionId")]
    session_id: String,
    enabled: bool,
}

#[derive(Deserialize)]
struct SendSessionSpecialArgs {
    #[serde(alias = "sessionId")]
    session_id: String,
    action: String,
}

#[derive(Deserialize)]
struct SendSessionChatArgs {
    #[serde(alias = "sessionId")]
    session_id: String,
    text: String,
}

#[derive(Deserialize)]
struct ListRemoteFilesArgs {
    #[serde(alias = "sessionId")]
    session_id: String,
    #[serde(default)]
    path: String,
}

#[derive(Deserialize)]
struct DownloadRemoteFileArgs {
    #[serde(alias = "sessionId")]
    session_id: String,
    #[serde(alias = "remotePath")]
    remote_path: String,
    #[serde(alias = "localDir")]
    local_dir: String,
}

#[derive(Deserialize)]
struct UploadRemoteFileArgs {
    #[serde(alias = "sessionId")]
    session_id: String,
    #[serde(alias = "localPath")]
    local_path: String,
    #[serde(default, alias = "remoteDir")]
    remote_dir: String,
}

#[derive(Deserialize)]
struct UploadDroppedFilesArgs {
    #[serde(alias = "sessionId")]
    session_id: String,
    #[serde(alias = "localPaths", alias = "paths")]
    local_paths: Vec<String>,
    #[serde(default, alias = "remoteDir")]
    remote_dir: Option<String>,
    #[serde(default, alias = "dropXNorm", alias = "x_norm", alias = "xNorm")]
    drop_x_norm: Option<f32>,
    #[serde(default, alias = "dropYNorm", alias = "y_norm", alias = "yNorm")]
    drop_y_norm: Option<f32>,
}

#[derive(Deserialize)]
struct CancelTransferArgs {
    #[serde(alias = "sessionId")]
    session_id: String,
    #[serde(alias = "transferId")]
    transfer_id: u64,
}

#[derive(Deserialize)]
struct SetWindowFocusedArgs {
    focused: bool,
}

/// Parsea `args_json` (nulo o vacío -> `{}`), valida el nombre del comando y despacha al motor.
pub(crate) fn invoke_command(
    ctx: Option<FfiContext>,
    cmd: &str,
    args_json: Option<&str>,
) -> String {
    let args_val: Value = match args_json.map(str::trim).filter(|s| !s.is_empty()) {
        None => Value::Object(serde_json::Map::new()),
        Some(raw) => match serde_json::from_str(raw) {
            Ok(v) => v,
            Err(err) => return encode_err(format!("JSON de argumentos inválido: {err}")),
        },
    };

    if !is_known_command(cmd) {
        return encode_err(format!("Comando FFI desconocido: {cmd}"));
    }

    let Some(ctx) = ctx else {
        return encode_err(
            "RandyDesk core no inicializado (llama a randydesk_init primero)".to_string(),
        );
    };

    match dispatch_with_context(&ctx, cmd, args_val) {
        Ok(data) => encode_ok(data),
        Err(err) => encode_err(err),
    }
}

fn dispatch_with_context(ctx: &FfiContext, cmd: &str, args: Value) -> Result<Value, String> {
    let state = ctx.state.as_ref();
    let rt = &ctx.rt_handle;

    match cmd {
        // ========================= Host / Servicio / Instalación =========================
        "get_host_info" => serde_json::to_value(actions::get_host_info(state)?).map_err(|e| e.to_string()),
        "get_install_status" => serde_json::to_value(actions::get_install_status()).map_err(|e| e.to_string()),
        "set_host_password" => {
            let a: PasswordArgs = parse_args(args)?;
            actions::set_host_password(state, a.password)?;
            Ok(Value::Null)
        }
        "set_host_port" => {
            let a: PortArgs = parse_args(args)?;
            actions::set_host_port(state, a.port)?;
            Ok(Value::Null)
        }
        "set_host_running" => {
            let a: HostRunningArgs = parse_args(args)?;
            actions::toggle_host_running(state, a.running)?;
            Ok(Value::Null)
        }
        "install_service" => {
            actions::install_or_update_service(state)?;
            Ok(Value::Null)
        }
        "start_service" => {
            actions::start_system_service(state)?;
            Ok(Value::Null)
        }
        "uninstall_service" => {
            actions::uninstall_system_service(state)?;
            Ok(Value::Null)
        }
        "relaunch_as_admin" => {
            actions::relaunch_as_admin(state)?;
            push_event(FfiEvent::ForceExit);
            Ok(Value::Null)
        }
        "install_app" => {
            actions::install_app_to_windows(state)?;
            push_event(FfiEvent::ForceExit);
            Ok(Value::Null)
        }
        "uninstall_app" => {
            actions::uninstall_app_from_windows(state)?;
            push_event(FfiEvent::ForceExit);
            Ok(Value::Null)
        }
        "copy_text" => {
            let a: TextArgs = parse_args(args)?;
            actions::copy_text(&a.text)?;
            Ok(Value::Null)
        }

        // ========================= Ajustes & Actualizador =========================
        "get_settings" => serde_json::to_value(actions::get_settings(state)?).map_err(|e| e.to_string()),
        "set_minimize_to_tray" => {
            let a: EnabledArgs = parse_args(args)?;
            let enabled = actions::set_minimize_to_tray(state, a.enabled)?;
            Ok(Value::Bool(enabled))
        }
        "set_relay_url" => {
            let a: RelayUrlArgs = parse_args(args)?;
            let res = actions::save_relay_url(state, a.relay_url)?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "get_update_state" => serde_json::to_value(actions::get_update_state(state)).map_err(|e| e.to_string()),
        "check_update_now" => {
            let a: CheckUpdateArgs = parse_args(args)?;
            actions::check_update_now(state, a.silent);
            Ok(Value::Null)
        }
        "apply_update_now" => {
            let state_exit = Arc::clone(&ctx.state);
            actions::apply_update_now(state, move || {
                state_exit.prepare_exit();
                push_event(FfiEvent::ForceExit);
            })?;
            Ok(Value::Null)
        }
        "prepare_exit" => {
            state.prepare_exit();
            Ok(Value::Null)
        }
        "set_window_focused" => {
            let a: SetWindowFocusedArgs = parse_args(args)?;
            apply_window_focus(state, a.focused);
            Ok(Value::Null)
        }

        // ========================= Equipos & Presencia =========================
        "list_hosts" => serde_json::to_value(actions::list_hosts()).map_err(|e| e.to_string()),
        "save_host" => {
            let a: SaveHostArgs = parse_args(args)?;
            actions::save_host(a.id, a.name, a.address, a.color_idx)?;
            Ok(Value::Null)
        }
        "delete_host" => {
            let a: AddressArgs = parse_args(args)?;
            actions::delete_host(&a.address)?;
            Ok(Value::Null)
        }
        "toggle_favorite" => {
            let a: AddressArgs = parse_args(args)?;
            actions::toggle_favorite(&a.address)?;
            Ok(Value::Null)
        }
        "check_presence" => {
            let a: CheckPresenceArgs = parse_args(args)?;
            let res = rt.block_on(actions::get_presence(state, a.addresses))?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }

        // ========================= Roles y Accesos Cloudflare =========================
        "get_access_identity" => {
            let res = rt.block_on(actions::get_access_me(state))?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "login_access_credentials" => {
            let a: LoginArgs = parse_args(args)?;
            let res = rt.block_on(actions::login_access_credentials(
                state, a.username, a.password,
            ))?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "save_access_key" => {
            let a: SaveAccessKeyArgs = parse_args(args)?;
            let res = rt.block_on(actions::save_access_key(state, a.key))?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "clear_access_key" => {
            let res = rt.block_on(actions::clear_access_key(state))?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "admin_list_users" => {
            let res = rt.block_on(actions::admin_list_users(state))?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "admin_create_user" => {
            let a: AdminCreateUserArgs = parse_args(args)?;
            let res = rt.block_on(actions::admin_create_user(
                state,
                a.label,
                a.role,
                a.custom_key,
            ))?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "admin_patch_user" => {
            let a: AdminPatchUserArgs = parse_args(args)?;
            let res = rt.block_on(actions::admin_patch_user(state, a.id, a.active, a.role))?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "admin_delete_user" => {
            let a: IdArgs = parse_args(args)?;
            rt.block_on(actions::admin_delete_user(state, a.id))?;
            Ok(Value::Null)
        }
        "admin_update_policy" => {
            let a: AdminUpdatePolicyArgs = parse_args(args)?;
            let res = rt.block_on(actions::admin_update_policy(
                state,
                a.require_client_auth,
                a.require_host_auth,
            ))?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "admin_get_server_usage" => {
            let res = rt.block_on(actions::admin_get_server_usage(state))?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }

        // ========================= Chat Local (Equipo Host) =========================
        "get_host_chat_messages" => {
            serde_json::to_value(actions::get_host_chat_messages(state)).map_err(|e| e.to_string())
        }
        "send_host_chat_reply" => {
            let a: TextArgs = parse_args(args)?;
            rt.block_on(actions::send_host_chat_reply(state, a.text))?;
            Ok(Value::Null)
        }
        "clear_host_chat" => {
            actions::clear_host_chat(state)?;
            Ok(Value::Null)
        }

        // ========================= Sesiones Remotas =========================
        "connect_session" => {
            let a: ConnectSessionArgs = parse_args(args)?;
            let session_id = ctx.bridge.connect_session(
                state, a.address, a.title, a.password, a.codec, a.quality, a.fps,
            )?;
            Ok(json!({ "session_id": session_id }))
        }
        "disconnect_session" => {
            let a: SessionIdArgs = parse_args(args)?;
            ctx.bridge.disconnect_session(state, &a.session_id);
            Ok(Value::Null)
        }
        "get_session_state" => {
            let a: SessionIdArgs = parse_args(args)?;
            let dto = actions::get_session_state(state, &a.session_id)?;
            serde_json::to_value(dto).map_err(|e| e.to_string())
        }
        "set_session_video" => {
            let a: SetSessionVideoArgs = parse_args(args)?;
            ctx.bridge
                .set_session_video(state, &a.session_id, a.codec, a.quality, a.fps, a.scale_pct)?;
            Ok(Value::Null)
        }
        "set_session_audio" => {
            let a: SetSessionAudioArgs = parse_args(args)?;
            ctx.bridge
                .set_session_audio(state, &a.session_id, a.enabled, a.volume)?;
            Ok(Value::Null)
        }
        "set_session_monitor" => {
            let a: SetSessionMonitorArgs = parse_args(args)?;
            ctx.bridge
                .set_session_monitor(state, &a.session_id, a.monitor_index)?;
            Ok(Value::Null)
        }
        "set_session_keyboard_capture" => {
            let a: SessionEnabledArgs = parse_args(args)?;
            actions::set_keyboard_capture(state, &a.session_id, a.enabled)?;
            Ok(Value::Null)
        }
        "set_session_block_remote_input" => {
            let a: SessionEnabledArgs = parse_args(args)?;
            actions::set_block_remote_input(state, &a.session_id, a.enabled)?;
            Ok(Value::Null)
        }
        "send_session_special" => {
            let a: SendSessionSpecialArgs = parse_args(args)?;
            let action = match a.action.as_str() {
                "clipboard_push" => "clipboard_send",
                "clipboard_pull" => "clipboard_fetch",
                other => other,
            };
            actions::send_special_action(state, &a.session_id, action)?;
            Ok(Value::Null)
        }
        "request_remote_install" => {
            let a: SessionIdArgs = parse_args(args)?;
            actions::request_remote_install(state, &a.session_id)?;
            Ok(Value::Null)
        }
        "send_session_chat" => {
            let a: SendSessionChatArgs = parse_args(args)?;
            actions::send_session_chat(state, &a.session_id, a.text)?;
            Ok(Value::Null)
        }
        "list_remote_files" => {
            let a: ListRemoteFilesArgs = parse_args(args)?;
            let res = rt.block_on(actions::list_remote_files(state, &a.session_id, a.path))?;
            serde_json::to_value(res).map_err(|e| e.to_string())
        }
        "download_remote_file" => {
            let a: DownloadRemoteFileArgs = parse_args(args)?;
            let saved_to = rt.block_on(actions::download_remote_file_to_dir(
                state,
                &a.session_id,
                a.remote_path,
                PathBuf::from(a.local_dir),
            ))?;
            Ok(json!({ "saved_to": saved_to }))
        }
        "upload_remote_file" => {
            let a: UploadRemoteFileArgs = parse_args(args)?;
            let uploaded = rt.block_on(actions::upload_local_file_to_remote(
                state,
                &a.session_id,
                PathBuf::from(a.local_path),
                a.remote_dir,
            ))?;
            Ok(json!({ "uploaded": uploaded }))
        }
        "upload_dropped_files" => {
            let a: UploadDroppedFilesArgs = parse_args(args)?;
            let paths = a.local_paths.into_iter().map(PathBuf::from).collect();
            let uploaded = rt.block_on(actions::upload_dropped_files(
                state,
                &a.session_id,
                paths,
                a.remote_dir,
                a.drop_x_norm,
                a.drop_y_norm,
            ))?;
            Ok(json!({ "uploaded": uploaded }))
        }
        "cancel_file_transfer" => {
            let a: CancelTransferArgs = parse_args(args)?;
            actions::cancel_file_transfer(state, &a.session_id, a.transfer_id)?;
            Ok(Value::Null)
        }

        _ => Err(format!("Comando FFI desconocido: {cmd}")),
    }
}

/// Sincroniza foco de ventana con el hook `WH_KEYBOARD_LL` (suspende en blur y reanuda + sincroniza `LockStates` en focus).
fn apply_window_focus(state: &randydesk_core::state::AppState, focused: bool) {
    if focused {
        let mut resumed_sid: Option<String> = None;
        if let Ok(mut hook) = state.keyboard_hook.lock() {
            hook.set_window_focused(true);
            if let Some(sid) = hook.take_suspended_session() {
                if let Ok(tx) = state.sessions.cmd_sender(&sid) {
                    resumed_sid = Some(sid.clone());
                    hook.activate_for_session(sid, tx);
                }
            }
        }
        if let Some(sid) = resumed_sid {
            state.sessions.sync_lock_states(&sid, true);
        }
    } else if let Ok(mut hook) = state.keyboard_hook.lock() {
        hook.set_window_focused(false);
        hook.suspend_on_blur();
    }
}
