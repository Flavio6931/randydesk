//! Guardia de instancia única Win32, restauración de ventana e icono de bandeja Tauri v2.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};
use tracing::warn;
use windows::core::w;
use windows::Win32::Foundation::{
    CloseHandle, GetLastError, BOOL, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, TRUE,
    WAIT_OBJECT_0, WPARAM,
};
use windows::Win32::System::Threading::{
    CreateEventW, CreateMutexW, GetCurrentProcessId, OpenEventW, SetEvent, WaitForMultipleObjects,
    WaitForSingleObject, EVENT_MODIFY_STATE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, BringWindowToTop, EnumWindows, GetWindow, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, PostMessageW, SetForegroundWindow, ShowWindow, ASFW_ANY,
    GW_OWNER, SW_RESTORE, SW_SHOW, WM_CLOSE,
};

const SINGLE_INSTANCE_MUTEX: windows::core::PCWSTR = w!("Local\\RandyDesk_SingleInstance_GUI_v1");
const RESTORE_INSTANCE_EVENT: windows::core::PCWSTR = w!("Local\\RandyDesk_RestoreEvent_v1");
const FORCE_EXIT_EVENT: windows::core::PCWSTR = w!("Local\\RandyDesk_ForceExitEvent_v1");

/// Guardia RAII que garantiza una única instancia GUI de RandyDesk por sesión de usuario.
pub struct SingleInstanceGuard {
    mutex: HANDLE,
}

impl Drop for SingleInstanceGuard {
    fn drop(&mut self) {
        if !self.mutex.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.mutex);
            }
        }
    }
}

/// Adquiere el mutex de instancia única GUI; si ya existe una abierta, la restaura y devuelve `None`.
pub fn acquire_single_instance_or_restore(retry_ms: u64) -> Option<SingleInstanceGuard> {
    let deadline = std::time::Instant::now() + Duration::from_millis(retry_ms);
    loop {
        let Ok(handle) = (unsafe { CreateMutexW(None, false, SINGLE_INSTANCE_MUTEX) }) else {
            return Some(SingleInstanceGuard {
                mutex: HANDLE::default(),
            });
        };
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        if !already_exists {
            return Some(SingleInstanceGuard { mutex: handle });
        }
        unsafe {
            let _ = CloseHandle(handle);
        }
        if std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(100));
            continue;
        }
        signal_existing_instance_to_restore();
        return None;
    }
}

fn signal_existing_instance_to_restore() {
    if let Ok(ev) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, RESTORE_INSTANCE_EVENT) } {
        unsafe {
            let _ = SetEvent(ev);
            let _ = CloseHandle(ev);
        }
        return;
    }
    if let Some(hwnd) = find_all_other_randydesk_hwnds().into_iter().next() {
        unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            let _ = ShowWindow(
                hwnd,
                if IsIconic(hwnd).as_bool() {
                    SW_RESTORE
                } else {
                    SW_SHOW
                },
            );
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

/// Señaliza `FORCE_EXIT_EVENT` y envía `WM_CLOSE` a otras instancias GUI de `RandyDesk` (usado antes de actualizar, instalar o desinstalar).
pub fn close_other_gui_instances() {
    if let Ok(ev) = unsafe { OpenEventW(EVENT_MODIFY_STATE, false, FORCE_EXIT_EVENT) } {
        unsafe {
            let _ = SetEvent(ev);
            let _ = CloseHandle(ev);
        }
    }
    for hwnd in find_all_other_randydesk_hwnds() {
        unsafe {
            let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
        }
    }
}

struct ExternalHwndSearch {
    own_pid: u32,
    found: Vec<HWND>,
}

unsafe extern "system" fn enum_other_randydesk_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let search = &mut *(lparam.0 as *mut ExternalHwndSearch);
    let mut pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut pid));
    if pid == search.own_pid || pid == 0 {
        return TRUE;
    }
    let owner = GetWindow(hwnd, GW_OWNER).unwrap_or_default();
    if !owner.is_invalid() {
        return TRUE;
    }
    let mut title_buf = [0u16; 128];
    let len = GetWindowTextW(hwnd, &mut title_buf);
    if len > 0 {
        let title = String::from_utf16_lossy(&title_buf[..len as usize]);
        if title.starts_with("RandyDesk") {
            search.found.push(hwnd);
        }
    }
    TRUE
}

fn find_all_other_randydesk_hwnds() -> Vec<HWND> {
    let mut search = ExternalHwndSearch {
        own_pid: unsafe { GetCurrentProcessId() },
        found: Vec::new(),
    };
    unsafe {
        let _ = EnumWindows(
            Some(enum_other_randydesk_proc),
            LPARAM(&mut search as *mut ExternalHwndSearch as isize),
        );
    }
    search.found
}

/// Renderiza el logotipo vectorial `Portal R` en RGBA8 a cualquier tamaño con supersampling 4x4.
pub fn render_portal_r_rgba(size: u32) -> Vec<u8> {
    let mut out = vec![0u8; (size * size * 4) as usize];
    for py in 0..size {
        for px in 0..size {
            let mut acc_r = 0.0f32;
            let mut acc_g = 0.0f32;
            let mut acc_b = 0.0f32;
            let mut acc_a = 0.0f32;

            for sy in 0..4 {
                for sx in 0..4 {
                    let x = ((px as f32) + (sx as f32 + 0.5) * 0.25) * 100.0 / (size as f32);
                    let y = ((py as f32) + (sy as f32 + 0.5) * 0.25) * 100.0 / (size as f32);
                    let (r, g, b, a) = sample_portal_r(x, y);
                    acc_r += r * a;
                    acc_g += g * a;
                    acc_b += b * a;
                    acc_a += a;
                }
            }

            let idx = ((py * size + px) * 4) as usize;
            if acc_a > 0.0 {
                out[idx] = (acc_r / acc_a).round().clamp(0.0, 255.0) as u8;
                out[idx + 1] = (acc_g / acc_a).round().clamp(0.0, 255.0) as u8;
                out[idx + 2] = (acc_b / acc_a).round().clamp(0.0, 255.0) as u8;
                out[idx + 3] = ((acc_a / 16.0) * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    out
}

fn lerp_chan(a: u8, b: u8, t: f32) -> f32 {
    let tc = t.clamp(0.0, 1.0);
    (a as f32) + ((b as f32) - (a as f32)) * tc
}

fn sample_portal_r(x: f32, y: f32) -> (f32, f32, f32, f32) {
    let rad = 24.0f32;
    let b = 50.0 - rad;
    let qx = (x - 50.0).abs() - b;
    let qy = (y - 50.0).abs() - b;
    let sd = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - rad;
    if sd > 0.0 {
        return (0.0, 0.0, 0.0, 0.0);
    }
    if (x - 78.5).hypot(y - 22.5) <= 5.5 {
        return (0x10 as f32, 0xB9 as f32, 0x81 as f32, 1.0);
    }
    let in_spine = (26.0..=39.0).contains(&x) && (22.0..=78.0).contains(&y);
    let in_bowl_outer = ((26.0..=56.0).contains(&x) && (22.0..=60.0).contains(&y))
        || ((x - 56.0).hypot(y - 41.0) <= 19.0);
    let in_bowl_inner = ((39.0..=55.0).contains(&x) && (33.0..=49.0).contains(&y))
        || ((x - 55.0).hypot(y - 41.0) <= 8.0);
    if (in_spine || in_bowl_outer) && !in_bowl_inner {
        let t = (y - 22.0) / 56.0;
        return (
            lerp_chan(255, 0xD8, t),
            lerp_chan(255, 0xE8, t),
            255.0,
            1.0,
        );
    }
    if (55.0..=78.0).contains(&y) {
        let u = (y - 55.0) / 23.0;
        let xl = 47.0 + 16.0 * u;
        let xr = 61.0 + 17.0 * u;
        if x >= xl && x <= xr {
            return (
                lerp_chan(0x3B, 0x06, u),
                lerp_chan(0x82, 0xB6, u),
                lerp_chan(0xF6, 0xD4, u),
                1.0,
            );
        }
    }
    if sd > -2.0 {
        return (0x2D as f32, 0x46 as f32, 0x78 as f32, 1.0);
    }
    let bg_t = (x + y) / 200.0;
    let mut r = lerp_chan(0x10, 0x07, bg_t);
    let mut g = lerp_chan(0x1A, 0x0B, bg_t);
    let mut b_col = lerp_chan(0x33, 0x14, bg_t);
    let glow_d = (x - 50.0).hypot(y - 48.0);
    if glow_d < 44.0 {
        let k = (1.0 - glow_d / 44.0).powi(2) * 0.24;
        r = r * (1.0 - k) + (0x2F as f32) * k;
        g = g * (1.0 - k) + (0x81 as f32) * k;
        b_col = b_col * (1.0 - k) + (0xF7 as f32) * k;
    }
    (r, g, b_col, 1.0)
}

/// Restaura y enfoca la ventana principal de Tauri.
pub fn show_and_focus_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.unminimize();
        let _ = win.show();
        let _ = win.set_focus();
    }
}

/// Muestra y des-minimiza la ventana principal al recibir un mensaje de chat del técnico.
pub fn restore_window_for_chat(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let is_visible = win.is_visible().unwrap_or(true);
        let is_minimized = win.is_minimized().unwrap_or(false);
        if !is_visible || is_minimized {
            let _ = win.unminimize();
            let _ = win.show();
            let _ = win.set_focus();
        } else {
            let _ = win.request_user_attention(Some(tauri::UserAttentionType::Informational));
        }
    }
}

/// Oculta la ventana principal de Tauri hacia la bandeja del sistema.
pub fn hide_main_window(app: &AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let _ = win.hide();
    }
}

/// Registra el icono de bandeja de Tauri v2 ("Abrir RandyDesk" / "Ocultar en bandeja" / "Salir de RandyDesk") y escucha eventos de instancia única y cierre forzado.
pub fn setup_tray_and_restore_listener<F>(
    app: &AppHandle,
    stop_flag: Arc<AtomicBool>,
    on_exit: F,
) where
    F: Fn(&AppHandle) + Send + Sync + 'static,
{
    let on_exit = Arc::new(on_exit);
    let open_item = match MenuItem::with_id(app, "open", "Abrir RandyDesk", true, None::<&str>) {
        Ok(i) => i,
        Err(err) => {
            warn!("No se pudo crear item de bandeja: {err}");
            return;
        }
    };
    let hide_item = match MenuItem::with_id(app, "hide", "Ocultar en bandeja", true, None::<&str>) {
        Ok(i) => i,
        Err(err) => {
            warn!("No se pudo crear item Ocultar de bandeja: {err}");
            return;
        }
    };
    let exit_item = match MenuItem::with_id(app, "exit", "Salir de RandyDesk", true, None::<&str>) {
        Ok(i) => i,
        Err(err) => {
            warn!("No se pudo crear item Salir de bandeja: {err}");
            return;
        }
    };
    let menu = match Menu::with_items(app, &[&open_item, &hide_item, &exit_item]) {
        Ok(m) => m,
        Err(err) => {
            warn!("No se pudo construir menú de bandeja: {err}");
            return;
        }
    };

    let rgba = render_portal_r_rgba(32);
    let icon = Image::new_owned(rgba, 32, 32);
    let exit_cb = Arc::clone(&on_exit);

    if let Err(err) = TrayIconBuilder::with_id("randydesk-tray")
        .icon(icon)
        .tooltip("RandyDesk — Escritorio remoto")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(move |app_handle, event| match event.id.as_ref() {
            "open" => show_and_focus_main_window(app_handle),
            "hide" => {
                if let Some(st) = app_handle.try_state::<crate::state::AppState>() {
                    if let Ok(mut h) = st.keyboard_hook.lock() {
                        h.suspend_on_blur();
                    }
                }
                hide_main_window(app_handle);
            }
            "exit" => exit_cb(app_handle),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            let should_open = matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            );
            if should_open {
                show_and_focus_main_window(tray.app_handle());
            }
        })
        .build(app)
    {
        warn!("No se pudo inicializar icono de bandeja Tauri: {err}");
    }

    let app_clone = app.clone();
    std::thread::Builder::new()
        .name("randydesk-restore-event".into())
        .spawn(move || {
            let restore_ev =
                unsafe { CreateEventW(None, false, false, RESTORE_INSTANCE_EVENT) }.ok();
            let force_exit_ev =
                unsafe { CreateEventW(None, false, false, FORCE_EXIT_EVENT) }.ok();

            while !stop_flag.load(Ordering::Relaxed) {
                match (restore_ev, force_exit_ev) {
                    (Some(r_ev), Some(e_ev)) => {
                        let handles = [e_ev, r_ev];
                        let waited = unsafe { WaitForMultipleObjects(&handles, false, 100) };
                        if waited == WAIT_OBJECT_0 {
                            on_exit(&app_clone);
                            break;
                        } else if waited.0 == WAIT_OBJECT_0.0 + 1 {
                            show_and_focus_main_window(&app_clone);
                        }
                    }
                    (Some(r_ev), None) => {
                        if unsafe { WaitForSingleObject(r_ev, 100) } == WAIT_OBJECT_0 {
                            show_and_focus_main_window(&app_clone);
                        }
                    }
                    (None, Some(e_ev)) => {
                        if unsafe { WaitForSingleObject(e_ev, 100) } == WAIT_OBJECT_0 {
                            on_exit(&app_clone);
                            break;
                        }
                    }
                    (None, None) => {
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
            }

            if let Some(ev) = restore_ev {
                unsafe {
                    let _ = CloseHandle(ev);
                }
            }
            if let Some(ev) = force_exit_ev {
                unsafe {
                    let _ = CloseHandle(ev);
                }
            }
        })
        .ok();
}
