//! Biblioteca compartida FFI de RandyDesk (`librandydesk.dll`) con ABI C panic-safe sobre `randydesk-core`.

mod cli;
mod dispatch;
mod session_bridge;

use randydesk_core::actions::{PasteNoticeSink, SessionPasteNotice};
use randydesk_core::single_instance::{
    acquire_single_instance_or_restore, spawn_instance_event_listener, SingleInstanceGuard,
};
use randydesk_core::state::AppState;
use randydesk_host::chat::ChatEntry;
use serde::Serialize;
use session_bridge::{FrameNotifyCallback, SessionBridge};
use std::collections::VecDeque;
use std::ffi::{c_void, CStr, CString};
use std::os::raw::c_char;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tracing::error;

const MAX_EVENT_QUEUE: usize = 256;
const CLEANUP_SINGLE_INSTANCE_RETRY_MS: u64 = 2500;
const RUNTIME_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);

/// Envoltorio `Send` para `SingleInstanceGuard` (cerrar un `HANDLE` de mutex Win32 no poseído es seguro desde cualquier hilo).
struct SendSingleInstance {
    _guard: SingleInstanceGuard,
}

// SAFETY: `SingleInstanceGuard` solo posee un kernel `HANDLE` de mutex creado con `bInitialOwner = false`
// y su única operación en `Drop` es `CloseHandle`, válida desde cualquier hilo en Windows.
unsafe impl Send for SendSingleInstance {}

/// Evento push drenado por Flutter mediante `randydesk_poll_events`.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub(crate) enum FfiEvent {
    ShowWindow,
    ForceExit,
    HostChatMessage {
        #[serde(flatten)]
        entry: ChatEntry,
    },
    SessionPasteNotice {
        session_id: String,
        kind: String,
        message: String,
    },
}

/// Contexto ligero clonable en `O(1)` para ejecutar comandos concurrentes sin retener el lock global.
#[derive(Clone)]
pub(crate) struct FfiContext {
    pub(crate) rt_handle: tokio::runtime::Handle,
    pub(crate) state: Arc<AppState>,
    pub(crate) bridge: Arc<SessionBridge>,
}

struct FfiOwnedRuntime {
    ctx: FfiContext,
    runtime: tokio::runtime::Runtime,
    _single_instance: SendSingleInstance,
}

static RUNTIME_SLOT: Mutex<Option<FfiOwnedRuntime>> = Mutex::new(None);
static EVENT_QUEUE: Mutex<VecDeque<FfiEvent>> = Mutex::new(VecDeque::new());

/// Inserta un evento en la cola acotada preservando siempre `ForceExit` frente a saturación.
pub(crate) fn push_event(ev: FfiEvent) {
    if let Ok(mut q) = EVENT_QUEUE.lock() {
        if q.len() >= MAX_EVENT_QUEUE {
            if let Some(pos) = q.iter().position(|e| !matches!(e, FfiEvent::ForceExit)) {
                q.remove(pos);
            } else {
                q.pop_front();
            }
        }
        q.push_back(ev);
    }
}

fn drain_events() -> Vec<FfiEvent> {
    EVENT_QUEUE
        .lock()
        .map(|mut q| q.drain(..).collect())
        .unwrap_or_default()
}

fn paste_notice_sink() -> PasteNoticeSink {
    Arc::new(|notice: SessionPasteNotice| {
        push_event(FfiEvent::SessionPasteNotice {
            session_id: notice.session_id,
            kind: notice.kind.to_string(),
            message: notice.message,
        });
    })
}

fn current_context() -> Option<FfiContext> {
    RUNTIME_SLOT
        .lock()
        .ok()
        .and_then(|g| g.as_ref().map(|owned| owned.ctx.clone()))
}

/// Convierte una cadena Rust en `*mut c_char` UTF-8 terminada en NUL (reemplazando NULs internos defensivamente).
pub(crate) fn to_c_string(s: String) -> *mut c_char {
    let cstr = CString::new(s).unwrap_or_else(|err| {
        let mut bytes = err.into_vec();
        for b in &mut bytes {
            if *b == 0 {
                *b = b' ';
            }
        }
        CString::new(bytes).unwrap_or_default()
    });
    cstr.into_raw()
}

/// Lee un `*const c_char` UTF-8 obligatorio devolviendo `None` si es nulo o UTF-8 inválido.
unsafe fn read_c_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        return None;
    }
    CStr::from_ptr(ptr).to_str().ok()
}

/// Lee un `*const c_char` UTF-8 opcional (`NULL` -> `Ok(None)`).
unsafe fn read_optional_c_str<'a>(ptr: *const c_char) -> Result<Option<&'a str>, ()> {
    if ptr.is_null() {
        return Ok(None);
    }
    CStr::from_ptr(ptr).to_str().map(Some).map_err(|_| ())
}

// =========================================================================
// Exportaciones C ABI (`extern "C"` panic-safe)
// =========================================================================

/// Libera una cadena UTF-8 asignada por `randydesk_invoke` o `randydesk_poll_events`.
///
/// # Safety
/// `ptr` debe ser nulo o provenir de una llamada previa a `randydesk_invoke` / `randydesk_poll_events`
/// y no haberse liberado antes.
#[no_mangle]
pub unsafe extern "C" fn randydesk_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        drop(CString::from_raw(ptr));
    }));
}

/// Procesa flags CLI internos de RandyDesk antes de lanzar la GUI de Flutter.
///
/// Devuelve un código de salida `>= 0` si fue manejado o `-1` para continuar con la GUI.
///
/// # Safety
/// Si `argc > 0` y `argv` no es nulo, `argv` debe contener al menos `argc` punteros `const char*` válidos (o nulos).
#[no_mangle]
pub unsafe extern "C" fn randydesk_handle_cli_early(
    argc: i32,
    argv: *const *const c_char,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let args = cli::collect_c_args(argc, argv);
        cli::handle_cli_args(&args)
    }))
    .unwrap_or(1)
}

/// Inicializa el runtime Tokio global, instancia única Win32, `AppState`, puente de chat y eventos push.
///
/// Devuelve `0` en éxito (o si ya estaba inicializado), `2` si otra instancia GUI está abierta (señalizada) o `-1` en error.
#[no_mangle]
pub extern "C" fn randydesk_init() -> i32 {
    catch_unwind(|| {
        let mut slot = match RUNTIME_SLOT.lock() {
            Ok(g) => g,
            Err(_) => return -1,
        };
        if slot.is_some() {
            return 0;
        }

        cli::install_crypto_provider();
        cli::init_logging();

        let retry_ms = if cli::cleanup_file_was_seen() {
            CLEANUP_SINGLE_INSTANCE_RETRY_MS
        } else {
            0
        };
        let Some(single_guard) = acquire_single_instance_or_restore(retry_ms) else {
            return 2;
        };

        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(err) => {
                error!("No se pudo crear el runtime Tokio de RandyDesk FFI: {err}");
                return -1;
            }
        };

        let rt_handle = runtime.handle().clone();
        let state = Arc::new(AppState::new(rt_handle.clone()));
        let bridge = Arc::new(SessionBridge::new());

        state.host_chat.attach_listener(Arc::new(|entry: ChatEntry| {
            push_event(FfiEvent::HostChatMessage { entry });
        }));

        spawn_instance_event_listener(
            Arc::clone(&state.tray_stop),
            || push_event(FfiEvent::ShowWindow),
            || push_event(FfiEvent::ForceExit),
        );

        let ctx = FfiContext {
            rt_handle,
            state,
            bridge,
        };
        *slot = Some(FfiOwnedRuntime {
            ctx,
            runtime,
            _single_instance: SendSingleInstance {
                _guard: single_guard,
            },
        });
        0
    })
    .unwrap_or(-1)
}

/// Apaga deterministamente todos los subsistemas, libera el mutex single-instance y detiene Tokio.
#[no_mangle]
pub extern "C" fn randydesk_shutdown() {
    let _ = catch_unwind(|| {
        session_bridge::set_frame_callback(None);
        let owned = RUNTIME_SLOT.lock().ok().and_then(|mut g| g.take());
        if let Some(owned) = owned {
            owned.ctx.state.prepare_exit();
            owned.ctx.bridge.clear_all();
            drop(owned._single_instance);
            owned.runtime.shutdown_timeout(RUNTIME_SHUTDOWN_TIMEOUT);
        }
        if let Ok(mut q) = EVENT_QUEUE.lock() {
            q.clear();
        }
    });
}

/// Ejecuta un comando de alto nivel en JSON y devuelve `{"ok":true,"data":...}` o `{"ok":false,"error":"..."}`.
///
/// La cadena devuelta debe liberarse con `randydesk_free_string`.
///
/// # Safety
/// `cmd` y `args_json` (si no son nulos) deben apuntar a cadenas C terminadas en NUL válidas durante la llamada.
#[no_mangle]
pub unsafe extern "C" fn randydesk_invoke(
    cmd: *const c_char,
    args_json: *const c_char,
) -> *mut c_char {
    let out = catch_unwind(AssertUnwindSafe(|| {
        let Some(cmd_str) = read_c_str(cmd) else {
            return dispatch::encode_err("Comando FFI nulo o UTF-8 inválido");
        };
        let Ok(args_opt) = read_optional_c_str(args_json) else {
            return dispatch::encode_err("Argumentos JSON con UTF-8 inválido");
        };
        let ctx = current_context();
        dispatch::invoke_command(ctx, cmd_str, args_opt)
    }))
    .unwrap_or_else(|_| dispatch::encode_err("Pánico interno interceptado en randydesk_invoke"));
    to_c_string(out)
}

/// Drena los eventos push acumulados y devuelve un arreglo JSON (`[]` si no hay eventos).
///
/// La cadena devuelta debe liberarse con `randydesk_free_string`.
#[no_mangle]
pub extern "C" fn randydesk_poll_events() -> *mut c_char {
    let out = catch_unwind(|| {
        let events = drain_events();
        serde_json::to_string(&events).unwrap_or_else(|_| "[]".to_string())
    })
    .unwrap_or_else(|_| "[]".to_string());
    to_c_string(out)
}

/// Registra (o desregistra pasando `None`) el callback C++ invocado al llegar nuevos cuadros RGBA.
#[no_mangle]
pub extern "C" fn randydesk_session_register_frame_callback(cb: Option<FrameNotifyCallback>) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        session_bridge::set_frame_callback(cb);
    }));
}

/// Copia el último framebuffer RGBA8 de `session_id` hacia `dst` sin serialización JSON.
///
/// # Safety
/// `session_id` debe ser una cadena C válida; `out_width`, `out_height` y `out_seq` punteros válidos no nulos;
/// y `dst` (si no nulo) debe apuntar a al menos `dst_cap` bytes escribibles.
#[no_mangle]
pub unsafe extern "C" fn randydesk_session_copy_rgba(
    session_id: *const c_char,
    dst: *mut u8,
    dst_cap: usize,
    out_width: *mut u32,
    out_height: *mut u32,
    out_seq: *mut u64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(sid) = read_c_str(session_id) else {
            return -1;
        };
        if out_width.is_null() || out_height.is_null() || out_seq.is_null() {
            return -1;
        }
        if dst.is_null() && dst_cap > 0 {
            return -1;
        }
        let Some(ctx) = current_context() else {
            return 0;
        };
        ctx.bridge.copy_rgba_for_session(
            &ctx.state,
            sid,
            dst,
            dst_cap,
            out_width,
            out_height,
            out_seq,
        )
    }))
    .unwrap_or(-1)
}

/// Configura el `AdapterLuid` empaquetado (`(HighPart << 32) | LowPart`) del adaptador gráfico de Flutter.
#[no_mangle]
pub extern "C" fn randydesk_set_graphics_adapter_luid(luid: i64) {
    let _ = catch_unwind(|| {
        randydesk_core::h264_hw_dec::set_graphics_adapter_luid(luid);
    });
}

/// Indica si el adaptador gráfico configurado soporta texturas compartidas DXGI (`1` = sí, `0` = no).
#[no_mangle]
pub extern "C" fn randydesk_gpu_surface_supported() -> i32 {
    catch_unwind(|| i32::from(randydesk_core::h264_hw_dec::is_gpu_surface_supported())).unwrap_or(0)
}

/// Adquiere la última superficie GPU DXGI compartida de `session_id` sin copiar píxeles a CPU.
///
/// # Safety
/// `session_id` debe ser una cadena C válida; todos los punteros de salida (`out_handle`,
/// `out_width`, `out_height`, `out_seq`, `out_release_token`) deben ser punteros válidos no nulos.
/// Cuando el retorno es `1` o `2`, `*out_release_token` debe liberarse con `randydesk_release_gpu_surface`.
#[no_mangle]
pub unsafe extern "C" fn randydesk_session_acquire_gpu_surface(
    session_id: *const c_char,
    out_handle: *mut *mut c_void,
    out_width: *mut u32,
    out_height: *mut u32,
    out_seq: *mut u64,
    out_release_token: *mut *mut c_void,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(sid) = read_c_str(session_id) else {
            return -1;
        };
        if out_handle.is_null()
            || out_width.is_null()
            || out_height.is_null()
            || out_seq.is_null()
            || out_release_token.is_null()
        {
            return -1;
        }
        *out_handle = std::ptr::null_mut();
        *out_release_token = std::ptr::null_mut();

        let Some(ctx) = current_context() else {
            return 0;
        };
        ctx.bridge.acquire_gpu_surface_for_session(
            &ctx.state,
            sid,
            out_handle,
            out_width,
            out_height,
            out_seq,
            out_release_token,
        )
    }))
    .unwrap_or(-1)
}

/// Libera un token devuelto por `randydesk_session_acquire_gpu_surface` (`NULL` es no-op seguro).
///
/// # Safety
/// `release_token` debe ser nulo o haber sido devuelto por `randydesk_session_acquire_gpu_surface`
/// y no haberse liberado previamente.
#[no_mangle]
pub unsafe extern "C" fn randydesk_release_gpu_surface(release_token: *mut c_void) {
    if release_token.is_null() {
        return;
    }
    let _ = catch_unwind(AssertUnwindSafe(|| {
        session_bridge::release_gpu_surface_token(release_token);
    }));
}

/// Inyecta movimiento de ratón con coordenadas normalizadas `[0.0, 1.0]`.
///
/// # Safety
/// `session_id` debe ser una cadena C UTF-8 válida terminada en NUL.
#[no_mangle]
pub unsafe extern "C" fn randydesk_session_mouse_move(
    session_id: *const c_char,
    x_norm: f64,
    y_norm: f64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(sid) = read_c_str(session_id) else {
            return -1;
        };
        let Some(ctx) = current_context() else {
            return -1;
        };
        session_bridge::mouse_move(&ctx.state, sid, x_norm, y_norm)
    }))
    .unwrap_or(-1)
}

/// Inyecta pulsación o liberación de botón de ratón (`0=izq, 1=medio, 2=der, 3=extra1, 4=extra2`).
///
/// # Safety
/// `session_id` debe ser una cadena C UTF-8 válida terminada en NUL.
#[no_mangle]
pub unsafe extern "C" fn randydesk_session_mouse_button(
    session_id: *const c_char,
    button: u8,
    pressed: bool,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(sid) = read_c_str(session_id) else {
            return -1;
        };
        let Some(ctx) = current_context() else {
            return -1;
        };
        session_bridge::mouse_button(&ctx.state, sid, button, pressed)
    }))
    .unwrap_or(-1)
}

/// Inyecta rueda de ratón en convención Flutter/DOM (`dy > 0` bajar, `dx > 0` derecha).
///
/// # Safety
/// `session_id` debe ser una cadena C UTF-8 válida terminada en NUL.
#[no_mangle]
pub unsafe extern "C" fn randydesk_session_mouse_wheel(
    session_id: *const c_char,
    dx: f64,
    dy: f64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(sid) = read_c_str(session_id) else {
            return -1;
        };
        let Some(ctx) = current_context() else {
            return -1;
        };
        session_bridge::mouse_wheel(&ctx.state, sid, dx, dy)
    }))
    .unwrap_or(-1)
}

/// Inyecta un evento de teclado con sincronización de `Bloq Mayús` y portapapeles privado bajo demanda.
///
/// # Safety
/// `session_id` debe ser una cadena C válida; `dom_code` y `key_str` pueden ser nulos o cadenas C UTF-8 válidas.
#[no_mangle]
pub unsafe extern "C" fn randydesk_session_key_event(
    session_id: *const c_char,
    dom_code: *const c_char,
    key_str: *const c_char,
    pressed: bool,
    ctrl: bool,
    alt: bool,
    shift: bool,
    meta: bool,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        let Some(sid) = read_c_str(session_id) else {
            return -1;
        };
        let Ok(code_opt) = read_optional_c_str(dom_code) else {
            return -1;
        };
        let Ok(key_opt) = read_optional_c_str(key_str) else {
            return -1;
        };
        let Some(ctx) = current_context() else {
            return -1;
        };
        session_bridge::key_event(
            &ctx.state,
            sid,
            code_opt.unwrap_or(""),
            key_opt.unwrap_or(""),
            pressed,
            ctrl,
            alt,
            shift,
            meta,
            paste_notice_sink(),
        )
    }))
    .unwrap_or(-1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::ptr;

    unsafe fn take_and_free_c_string(ptr: *mut c_char) -> String {
        assert!(!ptr.is_null(), "puntero C devuelto no debe ser nulo");
        let s = CStr::from_ptr(ptr)
            .to_str()
            .expect("cadena C debe ser UTF-8 válida")
            .to_string();
        randydesk_free_string(ptr);
        s
    }

    #[test]
    fn c_string_roundtrip_and_null_free() {
        unsafe {
            randydesk_free_string(ptr::null_mut());

            let original = "Conexión rápida — ñ áéíóú";
            let raw = to_c_string(original.to_string());
            let back = take_and_free_c_string(raw);
            assert_eq!(back, original);

            // NUL interior se sanitiza defensivamente sin pánico ni truncamiento silencioso.
            let raw_nul = to_c_string("hola\0mundo".to_string());
            let back_nul = take_and_free_c_string(raw_nul);
            assert_eq!(back_nul, "hola mundo");
        }
    }

    #[test]
    fn cli_early_returns_minus_one_for_normal_and_invalid_args() {
        unsafe {
            assert_eq!(randydesk_handle_cli_early(0, ptr::null()), -1);
            assert_eq!(randydesk_handle_cli_early(-3, ptr::null()), -1);

            let exe = CString::new("RandyDesk.exe").unwrap();
            let flag = CString::new("--flag-desconocido").unwrap();
            let arg = CString::new("valor").unwrap();
            let argv = [exe.as_ptr(), ptr::null(), flag.as_ptr(), arg.as_ptr()];
            assert_eq!(randydesk_handle_cli_early(argv.len() as i32, argv.as_ptr()), -1);

            // --probe-drop-target sin coordenadas debe fallar con código 1.
            let probe = CString::new("--probe-drop-target").unwrap();
            let bad_x = CString::new("no_num").unwrap();
            let probe_argv = [exe.as_ptr(), probe.as_ptr(), bad_x.as_ptr()];
            assert_eq!(
                randydesk_handle_cli_early(probe_argv.len() as i32, probe_argv.as_ptr()),
                1
            );

            // --apply-update sin --target debe fallar con código 1.
            let apply = CString::new("--apply-update").unwrap();
            let apply_argv = [exe.as_ptr(), apply.as_ptr()];
            assert_eq!(
                randydesk_handle_cli_early(apply_argv.len() as i32, apply_argv.as_ptr()),
                1
            );
        }
    }

    #[test]
    fn cli_early_recycle_file_outside_staging_returns_one() {
        unsafe {
            let exe = CString::new("RandyDesk.exe").unwrap();
            let flag = CString::new("--recycle-file").unwrap();
            let outside = CString::new(r"C:\Windows\System32\notepad.exe").unwrap();
            let argv = [exe.as_ptr(), flag.as_ptr(), outside.as_ptr()];
            assert_eq!(
                randydesk_handle_cli_early(argv.len() as i32, argv.as_ptr()),
                1
            );

            let missing_argv = [exe.as_ptr(), flag.as_ptr()];
            assert_eq!(
                randydesk_handle_cli_early(missing_argv.len() as i32, missing_argv.as_ptr()),
                1
            );
        }
    }

    #[test]
    fn json_dispatch_error_handling_and_all_commands_registered() {
        unsafe {
            // Comando nulo
            let null_resp: Value =
                serde_json::from_str(&take_and_free_c_string(randydesk_invoke(ptr::null(), ptr::null())))
                    .unwrap();
            assert_eq!(null_resp["ok"], false);
            assert!(null_resp["error"].as_str().unwrap().contains("nulo"));

            // JSON inválido
            let cmd = CString::new("get_host_info").unwrap();
            let bad_json = CString::new("{invalid").unwrap();
            let bad_resp: Value = serde_json::from_str(&take_and_free_c_string(randydesk_invoke(
                cmd.as_ptr(),
                bad_json.as_ptr(),
            )))
            .unwrap();
            assert_eq!(bad_resp["ok"], false);
            assert!(bad_resp["error"].as_str().unwrap().contains("JSON"));

            // Comando desconocido
            let unknown = CString::new("no_existe_este_comando").unwrap();
            let empty = CString::new("{}").unwrap();
            let unk_resp: Value = serde_json::from_str(&take_and_free_c_string(randydesk_invoke(
                unknown.as_ptr(),
                empty.as_ptr(),
            )))
            .unwrap();
            assert_eq!(unk_resp["ok"], false);
            assert!(unk_resp["error"].as_str().unwrap().contains("desconocido"));

            // Comando válido sin `randydesk_init` -> error claro sin pánico
            let uninit_resp: Value = serde_json::from_str(&take_and_free_c_string(
                randydesk_invoke(cmd.as_ptr(), ptr::null()),
            ))
            .unwrap();
            assert_eq!(uninit_resp["ok"], false);
            assert!(uninit_resp["error"]
                .as_str()
                .unwrap()
                .contains("no inicializado"));
        }

        // Cobertura exacta del 100% de comandos requeridos en el contrato FFI
        let required_commands = [
            "get_host_info",
            "get_install_status",
            "get_settings",
            "list_hosts",
            "save_host",
            "delete_host",
            "toggle_favorite",
            "check_presence",
            "get_access_identity",
            "login_access_credentials",
            "save_access_key",
            "clear_access_key",
            "admin_list_users",
            "admin_create_user",
            "admin_patch_user",
            "admin_delete_user",
            "admin_update_policy",
            "admin_get_server_usage",
            "get_update_state",
            "check_update_now",
            "apply_update_now",
            "set_minimize_to_tray",
            "set_host_password",
            "set_host_port",
            "set_relay_url",
            "set_host_running",
            "install_service",
            "start_service",
            "uninstall_service",
            "relaunch_as_admin",
            "install_app",
            "uninstall_app",
            "copy_text",
            "get_host_chat_messages",
            "send_host_chat_reply",
            "clear_host_chat",
            "connect_session",
            "disconnect_session",
            "get_session_state",
            "set_session_video",
            "set_session_audio",
            "set_session_monitor",
            "set_session_keyboard_capture",
            "set_session_block_remote_input",
            "send_session_special",
            "request_remote_install",
            "send_session_chat",
            "list_remote_files",
            "download_remote_file",
            "upload_remote_file",
            "upload_dropped_files",
            "cancel_file_transfer",
            "prepare_exit",
            "set_window_focused",
        ];
        for name in required_commands {
            assert!(
                dispatch::is_known_command(name),
                "falta registrar comando FFI requerido: {name}"
            );
        }
    }

    #[test]
    fn copy_rgba_buffer_sizing_and_sequence_contract() {
        unsafe {
            let sid = CString::new("sess-1").unwrap();
            let mut w = 0u32;
            let mut h = 0u32;
            let mut seq = 0u64;
            let mut buf = [0u8; 16];

            // Validación de punteros inválidos en entrypoint C
            assert_eq!(
                randydesk_session_copy_rgba(ptr::null(), buf.as_mut_ptr(), buf.len(), &mut w, &mut h, &mut seq),
                -1
            );
            assert_eq!(
                randydesk_session_copy_rgba(sid.as_ptr(), buf.as_mut_ptr(), buf.len(), ptr::null_mut(), &mut h, &mut seq),
                -1
            );
            assert_eq!(
                randydesk_session_copy_rgba(sid.as_ptr(), ptr::null_mut(), 16, &mut w, &mut h, &mut seq),
                -1
            );
            // Sin runtime inicializado -> 0 (sin cuadro)
            assert_eq!(
                randydesk_session_copy_rgba(sid.as_ptr(), buf.as_mut_ptr(), buf.len(), &mut w, &mut h, &mut seq),
                0
            );

            // Contrato exacto de tamaños y secuencia sobre el copiador RGBA
            let frame1: Vec<u8> = (1u8..=16u8).collect();
            let frame2: Vec<u8> = (101u8..=116u8).collect();

            // Sin cuadro (seq == 0) -> 0
            assert_eq!(
                session_bridge::copy_rgba_bytes(&frame1, 2, 2, 0, buf.as_mut_ptr(), buf.len(), &mut w, &mut h, &mut seq),
                0
            );

            // Búfer vacío inicial (dst == null, cap == 0) -> -2 escribiendo w/h requeridos sin alterar seq
            assert_eq!(
                session_bridge::copy_rgba_bytes(&frame1, 2, 2, 7, ptr::null_mut(), 0, &mut w, &mut h, &mut seq),
                -2
            );
            assert_eq!((w, h, seq), (2, 2, 0));

            // Búfer demasiado pequeño -> -2 escribiendo w/h requeridos sin alterar seq
            let mut small = [0u8; 8];
            w = 0;
            h = 0;
            assert_eq!(
                session_bridge::copy_rgba_bytes(&frame1, 2, 2, 7, small.as_mut_ptr(), small.len(), &mut w, &mut h, &mut seq),
                -2
            );
            assert_eq!((w, h, seq), (2, 2, 0));

            // Búfer suficiente -> 1 copiando píxeles y actualizando seq
            assert_eq!(
                session_bridge::copy_rgba_bytes(&frame1, 2, 2, 7, buf.as_mut_ptr(), buf.len(), &mut w, &mut h, &mut seq),
                1
            );
            assert_eq!((w, h, seq), (2, 2, 7));
            assert_eq!(buf.as_slice(), frame1.as_slice());

            // Mismo frame_seq -> 0 (sin copia redundante)
            assert_eq!(
                session_bridge::copy_rgba_bytes(&frame1, 2, 2, 7, buf.as_mut_ptr(), buf.len(), &mut w, &mut h, &mut seq),
                0
            );

            // Nuevo frame_seq -> 1 con píxeles actualizados
            assert_eq!(
                session_bridge::copy_rgba_bytes(&frame2, 2, 2, 8, buf.as_mut_ptr(), buf.len(), &mut w, &mut h, &mut seq),
                1
            );
            assert_eq!((w, h, seq), (2, 2, 8));
            assert_eq!(buf.as_slice(), frame2.as_slice());
        }
    }

    #[test]
    fn poll_events_drains_queue_and_preserves_force_exit_under_overflow() {
        let _ = drain_events();
        push_event(FfiEvent::ShowWindow);
        push_event(FfiEvent::HostChatMessage {
            entry: ChatEntry {
                id: 42,
                from_remote: true,
                sender: "Soporte".to_string(),
                text: "Hola desde soporte".to_string(),
                timestamp_unix: 1_700_000_000,
            },
        });
        push_event(FfiEvent::SessionPasteNotice {
            session_id: "sess-1".to_string(),
            kind: "info".to_string(),
            message: "Pegando archivo".to_string(),
        });
        push_event(FfiEvent::ForceExit);

        unsafe {
            let drained: Vec<Value> =
                serde_json::from_str(&take_and_free_c_string(randydesk_poll_events())).unwrap();
            assert_eq!(drained.len(), 4);
            assert_eq!(drained[0]["type"], "show_window");
            assert_eq!(drained[1]["type"], "host_chat_message");
            assert_eq!(drained[1]["id"], 42);
            assert_eq!(drained[1]["sender"], "Soporte");
            assert_eq!(drained[2]["type"], "session_paste_notice");
            assert_eq!(drained[2]["session_id"], "sess-1");
            assert_eq!(drained[3]["type"], "force_exit");

            let second: Vec<Value> =
                serde_json::from_str(&take_and_free_c_string(randydesk_poll_events())).unwrap();
            assert!(second.is_empty());
        }

        // Saturar cola > MAX_EVENT_QUEUE debe conservar ForceExit sin descartarlo
        push_event(FfiEvent::ForceExit);
        for _ in 0..(MAX_EVENT_QUEUE + 20) {
            push_event(FfiEvent::ShowWindow);
        }
        let overflowed = drain_events();
        assert_eq!(overflowed.len(), MAX_EVENT_QUEUE);
        assert!(
            overflowed.iter().any(|e| matches!(e, FfiEvent::ForceExit)),
            "ForceExit nunca debe perderse por saturación de eventos"
        );
    }

    #[test]
    fn gpu_surface_ffi_contract_and_release_token_lifecycle() {
        unsafe {
            // Configurar LUID y consultar soporte sin pánico (valor estrictamente 0 o 1).
            let prev_luid = randydesk_core::h264_hw_dec::graphics_adapter_luid();
            randydesk_set_graphics_adapter_luid(0);
            assert_eq!(randydesk_core::h264_hw_dec::graphics_adapter_luid(), 0);
            let supported = randydesk_gpu_surface_supported();
            assert!(supported == 0 || supported == 1);

            // Liberar token nulo debe ser no-op seguro.
            randydesk_release_gpu_surface(ptr::null_mut());

            let sid = CString::new("sess-inexistente").unwrap();
            let mut handle: *mut c_void = ptr::null_mut();
            let mut w = 0u32;
            let mut h = 0u32;
            let mut seq = 0u64;
            let mut token: *mut c_void = ptr::null_mut();

            // Punteros nulos -> -1
            assert_eq!(
                randydesk_session_acquire_gpu_surface(
                    ptr::null(),
                    &mut handle,
                    &mut w,
                    &mut h,
                    &mut seq,
                    &mut token
                ),
                -1
            );
            assert_eq!(
                randydesk_session_acquire_gpu_surface(
                    sid.as_ptr(),
                    ptr::null_mut(),
                    &mut w,
                    &mut h,
                    &mut seq,
                    &mut token
                ),
                -1
            );
            assert_eq!(
                randydesk_session_acquire_gpu_surface(
                    sid.as_ptr(),
                    &mut handle,
                    &mut w,
                    &mut h,
                    &mut seq,
                    ptr::null_mut()
                ),
                -1
            );

            // Sesión inexistente / sin runtime -> 0
            assert_eq!(
                randydesk_session_acquire_gpu_surface(
                    sid.as_ptr(),
                    &mut handle,
                    &mut w,
                    &mut h,
                    &mut seq,
                    &mut token
                ),
                0
            );
            assert!(handle.is_null());
            assert!(token.is_null());

            // Contrato exacto de secuencias (1 = nuevo, 2 = mismo cuadro válido) y conteo de Arc.
            if let Some(mut publisher) = randydesk_core::h264_hw_dec::GpuFramePublisher::try_new(0)
            {
                let rgba = vec![255u8; 8 * 8 * 4];
                let slot = publisher
                    .upload_rgba(8, 8, &rgba)
                    .expect("upload_rgba 8x8 para prueba FFI");
                let baseline_refs = Arc::strong_count(&slot);

                // Sin slot -> 0
                assert_eq!(
                    session_bridge::acquire_gpu_surface_slot(
                        None,
                        1,
                        &mut handle,
                        &mut w,
                        &mut h,
                        &mut seq,
                        &mut token
                    ),
                    0
                );

                // Primera adquisición (seq=5 != 0) -> 1 y strong_count + 1
                assert_eq!(
                    session_bridge::acquire_gpu_surface_slot(
                        Some(Arc::clone(&slot)),
                        5,
                        &mut handle,
                        &mut w,
                        &mut h,
                        &mut seq,
                        &mut token
                    ),
                    1
                );
                assert!(!handle.is_null());
                assert_eq!((w, h, seq), (8, 8, 5));
                assert!(!token.is_null());
                assert_eq!(Arc::strong_count(&slot), baseline_refs + 1);
                randydesk_release_gpu_surface(token);
                assert_eq!(Arc::strong_count(&slot), baseline_refs);

                // Misma secuencia (seq=5 == 5) -> 2 para redibujado Flutter y strong_count + 1
                assert_eq!(
                    session_bridge::acquire_gpu_surface_slot(
                        Some(Arc::clone(&slot)),
                        5,
                        &mut handle,
                        &mut w,
                        &mut h,
                        &mut seq,
                        &mut token
                    ),
                    2
                );
                assert!(!handle.is_null());
                assert!(!token.is_null());
                assert_eq!(Arc::strong_count(&slot), baseline_refs + 1);
                randydesk_release_gpu_surface(token);
                assert_eq!(Arc::strong_count(&slot), baseline_refs);
            }

            randydesk_set_graphics_adapter_luid(prev_luid);
        }
    }
}
