//! Bloqueo temporal de teclado y ratón físico local en el host remoto (estilo RustDesk).
//!
//! Instala hooks `WH_KEYBOARD_LL` y `WH_MOUSE_LL` únicamente mientras al menos una sesión activa
//! lo solicita, filtrando toda entrada física pero permitiendo siempre la entrada remota inyectada
//! por RandyDesk (`RANDYDESK_INPUT_EXTRA_INFO`) y eventos de liberación (`KEYUP`/`BUTTONUP`) para
//! no dejar teclas ni botones atascados. Un guardia RAII garantiza el desbloqueo al desconectar.

use crate::input::RANDYDESK_INPUT_EXTRA_INFO;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Duration;
use tracing::{info, warn};
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetMessageW, PeekMessageW, PostThreadMessageW,
    SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx, HHOOK, KBDLLHOOKSTRUCT, MSG,
    MSLLHOOKSTRUCT, PM_NOREMOVE, PM_NOYIELD, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYUP, WM_LBUTTONUP,
    WM_MBUTTONUP, WM_QUIT, WM_RBUTTONUP, WM_SYSKEYUP, WM_XBUTTONUP,
};

static BLOCK_ACTIVE: AtomicBool = AtomicBool::new(false);

struct InputBlockManager {
    active_sessions: usize,
    thread_id: Arc<AtomicU32>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl InputBlockManager {
    fn new() -> Self {
        Self {
            active_sessions: 0,
            thread_id: Arc::new(AtomicU32::new(0)),
            worker: None,
        }
    }

    fn acquire(&mut self) {
        self.active_sessions = self.active_sessions.saturating_add(1);
        if self.active_sessions == 1 {
            self.start_hooks();
        }
    }

    fn release(&mut self) {
        if self.active_sessions == 0 {
            return;
        }
        self.active_sessions -= 1;
        if self.active_sessions == 0 {
            self.stop_hooks();
        }
    }

    fn start_hooks(&mut self) {
        if self.worker.is_some() {
            BLOCK_ACTIVE.store(true, Ordering::Release);
            return;
        }
        BLOCK_ACTIVE.store(true, Ordering::Release);
        let tid_ref = Arc::clone(&self.thread_id);
        tid_ref.store(0, Ordering::SeqCst);
        let (ready_tx, ready_rx) = mpsc::sync_channel::<bool>(1);

        let handle = std::thread::Builder::new()
            .name("randydesk-input-block".into())
            .spawn(move || {
                let _ = crate::input::sync_thread_to_input_desktop();
                let tid = unsafe { GetCurrentThreadId() };
                tid_ref.store(tid, Ordering::SeqCst);

                // Crea la cola de mensajes del hilo antes de instalar hooks para recibir WM_QUIT.
                let mut msg = MSG::default();
                unsafe {
                    let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE | PM_NOYIELD);
                }

                let module: HINSTANCE =
                    unsafe { GetModuleHandleW(None).map(Into::into).unwrap_or_default() };
                let kbd_hook = unsafe {
                    SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_keyboard_proc), module, 0)
                };
                let mouse_hook = unsafe {
                    SetWindowsHookExW(WH_MOUSE_LL, Some(low_level_mouse_proc), module, 0)
                };

                let (kh, mh) = match (kbd_hook, mouse_hook) {
                    (Ok(kh), Ok(mh)) => (kh, mh),
                    (k_res, m_res) => {
                        if let Ok(kh) = k_res {
                            unsafe {
                                let _ = UnhookWindowsHookEx(kh);
                            }
                        }
                        if let Ok(mh) = m_res {
                            unsafe {
                                let _ = UnhookWindowsHookEx(mh);
                            }
                        }
                        warn!("No se pudieron instalar los hooks de bloqueo de entrada física");
                        let _ = ready_tx.send(false);
                        tid_ref.store(0, Ordering::SeqCst);
                        return;
                    }
                };

                info!("Bloqueo de teclado y ratón físico local activado");
                let _ = ready_tx.send(true);

                unsafe {
                    while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    let _ = UnhookWindowsHookEx(kh);
                    let _ = UnhookWindowsHookEx(mh);
                }
                tid_ref.store(0, Ordering::SeqCst);
                info!("Bloqueo de teclado y ratón físico local desactivado");
            });

        match handle {
            Ok(join) => {
                let installed = ready_rx
                    .recv_timeout(Duration::from_secs(2))
                    .unwrap_or(false);
                if installed {
                    self.worker = Some(join);
                } else {
                    BLOCK_ACTIVE.store(false, Ordering::Release);
                    let tid = self.thread_id.swap(0, Ordering::SeqCst);
                    if tid != 0 {
                        unsafe {
                            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
                        }
                    }
                    let _ = join.join();
                }
            }
            Err(err) => {
                BLOCK_ACTIVE.store(false, Ordering::Release);
                warn!("No se pudo crear hilo de bloqueo físico: {err}");
            }
        }
    }

    fn stop_hooks(&mut self) {
        BLOCK_ACTIVE.store(false, Ordering::Release);
        let tid = self.thread_id.swap(0, Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(join) = self.worker.take() {
            let _ = join.join();
        }
    }
}

fn global_manager() -> &'static Mutex<InputBlockManager> {
    static MANAGER: OnceLock<Mutex<InputBlockManager>> = OnceLock::new();
    MANAGER.get_or_init(|| Mutex::new(InputBlockManager::new()))
}

/// Determina si un evento de teclado `WH_KEYBOARD_LL` pertenece a entrada física local bloqueable.
/// Permite siempre la entrada remota inyectada por RandyDesk y las liberaciones de teclas (`KEYUP`).
pub(crate) fn should_block_physical_keyboard(msg: u32, extra_info: usize) -> bool {
    if extra_info == RANDYDESK_INPUT_EXTRA_INFO {
        return false;
    }
    if msg == WM_KEYUP || msg == WM_SYSKEYUP {
        return false;
    }
    true
}

/// Determina si un evento de ratón `WH_MOUSE_LL` pertenece a entrada física local bloqueable.
/// Permite siempre la entrada remota inyectada por RandyDesk y liberaciones de botones (`*BUTTONUP`).
pub(crate) fn should_block_physical_mouse(msg: u32, extra_info: usize) -> bool {
    if extra_info == RANDYDESK_INPUT_EXTRA_INFO {
        return false;
    }
    if matches!(msg, WM_LBUTTONUP | WM_RBUTTONUP | WM_MBUTTONUP | WM_XBUTTONUP) {
        return false;
    }
    true
}

unsafe extern "system" fn low_level_keyboard_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code >= 0 && BLOCK_ACTIVE.load(Ordering::Acquire) {
        let info = &*(l_param.0 as *const KBDLLHOOKSTRUCT);
        if should_block_physical_keyboard(w_param.0 as u32, info.dwExtraInfo) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(HHOOK::default(), n_code, w_param, l_param)
}

unsafe extern "system" fn low_level_mouse_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code >= 0 && BLOCK_ACTIVE.load(Ordering::Acquire) {
        let info = &*(l_param.0 as *const MSLLHOOKSTRUCT);
        if should_block_physical_mouse(w_param.0 as u32, info.dwExtraInfo) {
            return LRESULT(1);
        }
    }
    CallNextHookEx(HHOOK::default(), n_code, w_param, l_param)
}

/// Guardia RAII por sesión remota que garantiza desbloquear el teclado y ratón físico al desconectar.
pub(crate) struct RemoteInputBlockGuard {
    enabled: bool,
}

impl RemoteInputBlockGuard {
    /// Crea un guardia inactivo (sin hooks instalados hasta que el usuario remoto lo active).
    pub(crate) fn new() -> Self {
        Self { enabled: false }
    }

    /// Activa o desactiva el bloqueo físico local de forma idempotente.
    pub(crate) fn set_enabled(&mut self, enable: bool) {
        if self.enabled == enable {
            return;
        }
        self.enabled = enable;
        if let Ok(mut mgr) = global_manager().lock() {
            if enable {
                mgr.acquire();
            } else {
                mgr.release();
            }
        }
    }
}

impl Drop for RemoteInputBlockGuard {
    fn drop(&mut self) {
        self.set_enabled(false);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::UI::WindowsAndMessaging::{
        WM_KEYDOWN, WM_LBUTTONDOWN, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_SYSKEYDOWN,
    };

    #[test]
    fn keyboard_filter_blocks_physical_presses_and_allows_remote_or_keyups() {
        // Tecla física normal -> bloqueada
        assert!(should_block_physical_keyboard(WM_KEYDOWN, 0));
        assert!(should_block_physical_keyboard(WM_SYSKEYDOWN, 0));
        // Liberación física -> permitida para no dejar modificadores pegados
        assert!(!should_block_physical_keyboard(WM_KEYUP, 0));
        assert!(!should_block_physical_keyboard(WM_SYSKEYUP, 0));
        // Entrada inyectada por RandyDesk -> siempre permitida
        assert!(!should_block_physical_keyboard(
            WM_KEYDOWN,
            RANDYDESK_INPUT_EXTRA_INFO
        ));
        assert!(!should_block_physical_keyboard(
            WM_SYSKEYDOWN,
            RANDYDESK_INPUT_EXTRA_INFO
        ));
    }

    #[test]
    fn mouse_filter_blocks_physical_events_and_allows_remote_or_button_ups() {
        // Ratón físico local -> bloqueado
        assert!(should_block_physical_mouse(WM_MOUSEMOVE, 0));
        assert!(should_block_physical_mouse(WM_LBUTTONDOWN, 0));
        assert!(should_block_physical_mouse(WM_MOUSEWHEEL, 0));
        // Liberación de botones físicos -> permitida para no dejar arrastres atascados
        assert!(!should_block_physical_mouse(WM_LBUTTONUP, 0));
        assert!(!should_block_physical_mouse(WM_RBUTTONUP, 0));
        assert!(!should_block_physical_mouse(WM_MBUTTONUP, 0));
        assert!(!should_block_physical_mouse(WM_XBUTTONUP, 0));
        // Entrada inyectada por RandyDesk -> siempre permitida
        assert!(!should_block_physical_mouse(
            WM_MOUSEMOVE,
            RANDYDESK_INPUT_EXTRA_INFO
        ));
        assert!(!should_block_physical_mouse(
            WM_LBUTTONDOWN,
            RANDYDESK_INPUT_EXTRA_INFO
        ));
    }

    #[test]
    fn guard_is_inactive_by_default_and_releases_on_drop() {
        let mut g = RemoteInputBlockGuard::new();
        assert!(!g.enabled);
        g.set_enabled(false);
        assert!(!g.enabled);
        drop(g);
        assert!(!BLOCK_ACTIVE.load(Ordering::Acquire));
    }
}
