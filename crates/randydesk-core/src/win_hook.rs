//! Hook de teclado de bajo nivel (`WH_KEYBOARD_LL`) para capturar `Win` y atajos de sistema sin duplicar texto DOM.

use crate::session::SessionCmd;
use randydesk_host::input::RANDYDESK_INPUT_EXTRA_INFO;
use randydesk_proto::InputEvent;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc as std_mpsc, Arc, Mutex, OnceLock};
use tokio::sync::mpsc;
use tracing::{debug, warn};
use windows::Win32::Foundation::{HINSTANCE, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId,
    PeekMessageW, PostThreadMessageW, SetWindowsHookExW, TranslateMessage, UnhookWindowsHookEx,
    HHOOK, KBDLLHOOKSTRUCT, LLKHF_EXTENDED, MSG, PM_NOREMOVE, PM_NOYIELD, WH_KEYBOARD_LL,
    WM_KEYDOWN, WM_KEYUP, WM_QUIT, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// Códigos Virtual-Key de modificadores que se liberan al desactivar o perder foco para evitar teclas pegadas.
const MODIFIER_VKS: &[u16] = &[0x5B, 0x5C, 0xA0, 0xA1, 0xA2, 0xA3, 0xA4, 0xA5];
const VK_PACKET_U16: u16 = 0x00E7;
const VK_CAPITAL_U16: u16 = 0x0014;
const VK_NUMLOCK_U16: u16 = 0x0090;
const VK_SNAPSHOT_U16: u16 = 0x002C;
const VK_S_U16: u16 = 0x0053;
const VK_LWIN_U16: u16 = 0x005B;
const VK_RWIN_U16: u16 = 0x005C;

/// Modo de captura de teclado en el cliente Tauri (`Translate` intercepta solo atajos de sistema).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyboardMode {
    /// Texto normal vía React DOM y captura de `Win`, `Win+*`, `Alt+Tab`, `Alt+Esc`, `Ctrl+Esc` y `PrintScreen` por hook.
    #[default]
    Translate,
}

struct HookSharedState {
    installed: AtomicBool,
    active: AtomicBool,
    window_focused: AtomicBool,
    win_down: AtomicBool,
    own_pid: u32,
    tx: Mutex<Option<mpsc::Sender<SessionCmd>>>,
    pressed_keys: Mutex<Vec<(u16, u16, bool)>>,
}

static HOOK_STATE: OnceLock<Arc<HookSharedState>> = OnceLock::new();

fn shared_state() -> &'static Arc<HookSharedState> {
    HOOK_STATE.get_or_init(|| {
        Arc::new(HookSharedState {
            installed: AtomicBool::new(false),
            active: AtomicBool::new(false),
            window_focused: AtomicBool::new(false),
            win_down: AtomicBool::new(false),
            own_pid: unsafe { GetCurrentProcessId() },
            tx: Mutex::new(None),
            pressed_keys: Mutex::new(Vec::new()),
        })
    })
}

/// Controlador RAII con ciclo de vida dinámico para `WH_KEYBOARD_LL` en modo `Translate`.
pub struct KeyboardHookGuard {
    thread_id: Arc<AtomicU32>,
    worker: Option<std::thread::JoinHandle<()>>,
    was_active: bool,
    active_session_id: Option<String>,
    suspended_session_id: Option<String>,
    mode: KeyboardMode,
}

impl Default for KeyboardHookGuard {
    fn default() -> Self {
        Self::new()
    }
}

impl KeyboardHookGuard {
    /// Crea el controlador en modo `Translate` sin instalar `WH_KEYBOARD_LL` hasta activar una sesión.
    pub fn new() -> Self {
        let _ = shared_state();
        Self {
            thread_id: Arc::new(AtomicU32::new(0)),
            worker: None,
            was_active: false,
            active_session_id: None,
            suspended_session_id: None,
            mode: KeyboardMode::default(),
        }
    }

    /// Devuelve el modo de teclado activo (`KeyboardMode::Translate`).
    #[cfg(test)]
    pub fn mode(&self) -> KeyboardMode {
        self.mode
    }

    /// Actualiza si la ventana principal de RandyDesk tiene foco en Windows.
    pub fn set_window_focused(&self, focused: bool) {
        shared_state()
            .window_focused
            .store(focused, Ordering::Relaxed);
    }

    /// Indica si el hook Win32 `WH_KEYBOARD_LL` está instalado actualmente.
    #[cfg(test)]
    pub fn is_installed(&self) -> bool {
        shared_state().installed.load(Ordering::Acquire)
    }

    /// Activa la captura de atajos de sistema para una sesión específica.
    pub fn activate_for_session(&mut self, session_id: String, tx: mpsc::Sender<SessionCmd>) {
        debug!(
            "Activando hook WH_KEYBOARD_LL en modo {:?} para sesión {}",
            self.mode, session_id
        );
        self.suspended_session_id = None;
        self.active_session_id = Some(session_id);
        self.set_capture(true, Some(tx));
    }

    /// Desactiva la captura solo si el hook pertenecía a `session_id` (evita carreras al cambiar de pestaña).
    pub fn deactivate_for_session(&mut self, session_id: &str) {
        if self.suspended_session_id.as_deref() == Some(session_id) {
            self.suspended_session_id = None;
        }
        if self.active_session_id.as_deref() == Some(session_id) {
            self.active_session_id = None;
            self.set_capture(false, None);
        }
    }

    /// Suspende temporalmente el hook al perder foco de ventana, liberando modificadores y desinstalando `WH_KEYBOARD_LL`.
    pub fn suspend_on_blur(&mut self) {
        if let Some(sid) = self.active_session_id.take() {
            self.suspended_session_id = Some(sid);
            self.set_capture(false, None);
        } else if self.was_active || self.worker.is_some() {
            self.set_capture(false, None);
        }
    }

    /// Devuelve la sesión que estaba capturando antes de perder foco para reanudar automáticamente al volver.
    pub fn take_suspended_session(&mut self) -> Option<String> {
        self.suspended_session_id.take()
    }

    /// Activa o desactiva la captura hacia `tx`; instala y desinstala el hilo con `UnhookWindowsHookEx`.
    pub fn set_capture(&mut self, active: bool, tx: Option<mpsc::Sender<SessionCmd>>) {
        let state = shared_state();

        if active {
            if self.worker.as_ref().is_some_and(|h| h.is_finished()) {
                if let Some(handle) = self.worker.take() {
                    let _ = handle.join();
                }
                self.thread_id.store(0, Ordering::SeqCst);
            }

            if let Some(new_tx) = tx {
                if let Ok(mut guard) = state.tx.lock() {
                    let needs_update = match guard.as_ref() {
                        None => true,
                        Some(old) => old.is_closed() || !old.same_channel(&new_tx),
                    };
                    if needs_update {
                        *guard = Some(new_tx);
                    }
                }
            }
            state.active.store(true, Ordering::SeqCst);

            if self.worker.is_none() {
                self.spawn_hook_thread();
            }
            self.was_active = true;
            return;
        }

        if self.was_active {
            self.release_modifiers_now();
        }
        state.win_down.store(false, Ordering::Relaxed);
        state.active.store(false, Ordering::SeqCst);

        if self.was_active || self.worker.is_some() {
            if let Ok(mut guard) = state.tx.lock() {
                *guard = None;
            }
            self.stop_hook_thread();
        }
        self.was_active = false;
    }

    /// Libera todos los modificadores y teclas interceptadas aún pulsadas en la PC remota.
    pub fn release_modifiers_now(&self) {
        shared_state().win_down.store(false, Ordering::Relaxed);
        if let Ok(guard) = shared_state().tx.try_lock() {
            if let Some(prev_tx) = guard.as_ref() {
                release_modifiers(prev_tx);
            }
        }
    }

    fn spawn_hook_thread(&mut self) {
        let tid_clone = Arc::clone(&self.thread_id);
        let (ready_tx, ready_rx) = std_mpsc::sync_channel::<()>(1);

        match std::thread::Builder::new()
            .name("randydesk-kb-hook".into())
            .spawn(move || unsafe {
                tid_clone.store(GetCurrentThreadId(), Ordering::SeqCst);
                let mut msg = MSG::default();
                let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE | PM_NOYIELD);

                let hmod: HINSTANCE = GetModuleHandleW(None).map(Into::into).unwrap_or_default();
                let hook: HHOOK =
                    match SetWindowsHookExW(WH_KEYBOARD_LL, Some(low_level_kb_proc), hmod, 0) {
                        Ok(h) => h,
                        Err(err) => {
                            warn!("No se pudo instalar hook WH_KEYBOARD_LL: {err}");
                            shared_state().installed.store(false, Ordering::SeqCst);
                            let _ = ready_tx.send(());
                            return;
                        }
                    };
                shared_state().installed.store(true, Ordering::SeqCst);
                let _ = ready_tx.send(());

                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }

                shared_state().installed.store(false, Ordering::SeqCst);
                let _ = UnhookWindowsHookEx(hook);
            }) {
            Ok(handle) => {
                let _ = ready_rx.recv();
                self.worker = Some(handle);
            }
            Err(err) => {
                warn!("No se pudo crear hilo del hook WH_KEYBOARD_LL: {err}");
                shared_state().installed.store(false, Ordering::SeqCst);
            }
        }
    }

    fn stop_hook_thread(&mut self) {
        let tid = self.thread_id.swap(0, Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
            }
        }
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
        shared_state().installed.store(false, Ordering::SeqCst);
    }
}

impl Drop for KeyboardHookGuard {
    fn drop(&mut self) {
        self.active_session_id = None;
        self.suspended_session_id = None;
        self.set_capture(false, None);
    }
}

fn track_pressed_key(state: &HookSharedState, ev: &InputEvent) {
    if let InputEvent::Key {
        vk,
        scan,
        extended,
        down,
    } = *ev
    {
        if vk == VK_PACKET_U16 {
            return;
        }
        if let Ok(mut keys) = state.pressed_keys.try_lock() {
            if down {
                if !keys.contains(&(vk, scan, extended)) {
                    keys.push((vk, scan, extended));
                }
            } else {
                keys.retain(|&k| !(k.0 == vk && k.1 == scan && k.2 == extended));
            }
        }
    }
}

fn release_modifiers(tx: &mpsc::Sender<SessionCmd>) {
    if let Ok(mut keys) = shared_state().pressed_keys.lock() {
        let drained = std::mem::take(&mut *keys);
        drop(keys);
        for (vk, scan, extended) in drained {
            let _ = tx.try_send(SessionCmd::Input(InputEvent::Key {
                vk,
                scan,
                extended,
                down: false,
            }));
            if (vk == 0 && scan == 0x38) || matches!(vk, 0xA4 | 0xA5) {
                let _ = tx.try_send(SessionCmd::Input(InputEvent::Key {
                    vk,
                    scan,
                    extended,
                    down: true,
                }));
                let _ = tx.try_send(SessionCmd::Input(InputEvent::Key {
                    vk,
                    scan,
                    extended,
                    down: false,
                }));
            }
        }
    }
    for &vk in MODIFIER_VKS {
        let extended = matches!(vk, 0x5B | 0x5C | 0xA3 | 0xA5);
        let _ = tx.try_send(SessionCmd::Input(InputEvent::Key {
            vk,
            scan: 0,
            extended,
            down: false,
        }));
    }
}

/// Detecta atajos locales de captura de pantalla (`Impr Pant` o `Win+Shift+S`) que nunca deben enviarse al remoto.
pub(crate) fn is_local_screenshot_shortcut(
    vk: u16,
    win_was_down: bool,
    shift_down: bool,
) -> bool {
    vk == VK_SNAPSHOT_U16 || (win_was_down && shift_down && vk == VK_S_U16)
}

/// Decide si una pulsación corresponde a un atajo de sistema (`Win`, `Win+*`, `Alt+Tab`, `Alt+Shift+Tab`,
/// `Alt+Esc`, `Ctrl+Esc`). Excluye `Impr Pant` para mantener siempre las capturas de pantalla locales.
pub(crate) fn should_intercept_system_key(
    vk: u16,
    down: bool,
    win_was_down: bool,
    alt_down: bool,
    ctrl_down: bool,
) -> (bool, bool) {
    match vk {
        VK_SNAPSHOT_U16 => (false, win_was_down),
        0x5B | 0x5C => (true, down),
        0x09 if alt_down => (true, win_was_down),
        0x1B if alt_down || ctrl_down => (true, win_was_down),
        _ if win_was_down => (true, win_was_down),
        _ => (false, win_was_down),
    }
}

/// Convierte los campos de `KBDLLHOOKSTRUCT` en `InputEvent::Key` manejando `VK_PACKET` y teclas extendidas.
pub(crate) fn build_hook_key_event(
    vk_code: u32,
    scan_code: u32,
    flags: u32,
    down: bool,
) -> InputEvent {
    let vk = vk_code as u16;
    if vk == VK_PACKET_U16 {
        return InputEvent::Key {
            vk,
            scan: scan_code as u16,
            extended: false,
            down,
        };
    }

    let raw_scan = (scan_code & 0x00FF) as u16;
    let extended = if matches!(raw_scan, 0x36 | 0x45) {
        false
    } else {
        (flags & LLKHF_EXTENDED.0) != 0
            || matches!(
                vk,
                0x21..=0x28 | 0x2D | 0x2E | 0x5B..=0x5D | 0xA3 | 0xA5 | 0x6F
            )
    };

    InputEvent::Key {
        vk,
        scan: raw_scan,
        extended,
        down,
    }
}

/// Bloquea en Windows local únicamente `KeyDown`; siempre deja pasar `KeyUp`, `CapsLock` y `NumLock`.
pub(crate) fn should_block_locally(vk: u16, down: bool) -> bool {
    if matches!(vk, VK_CAPITAL_U16 | VK_NUMLOCK_U16) {
        return false;
    }
    down
}

/// Captura atajos solo cuando la ventana de RandyDesk está en primer plano en Windows.
pub(crate) fn should_capture_for_focus(own_pid: u32, fg_pid: u32, window_focused: bool) -> bool {
    if own_pid == 0 {
        return false;
    }
    if fg_pid != 0 {
        fg_pid == own_pid
    } else {
        window_focused
    }
}

unsafe extern "system" fn low_level_kb_proc(
    n_code: i32,
    w_param: WPARAM,
    l_param: LPARAM,
) -> LRESULT {
    if n_code >= 0 {
        let state = shared_state();
        let kb = &*(l_param.0 as *const KBDLLHOOKSTRUCT);
        let vk = kb.vkCode as u16;
        let msg_id = w_param.0 as u32;
        let down = match msg_id {
            WM_KEYDOWN | WM_SYSKEYDOWN => Some(true),
            WM_KEYUP | WM_SYSKEYUP => Some(false),
            _ => None,
        };
        let active = state.active.load(Ordering::Relaxed);
        let is_self_injected = kb.dwExtraInfo == RANDYDESK_INPUT_EXTRA_INFO;
        let fg_pid = foreground_window_pid();
        let win_focused = state.window_focused.load(Ordering::Relaxed);
        let can_capture = active
            && !is_self_injected
            && should_capture_for_focus(state.own_pid, fg_pid, win_focused);

        // Limpia win_down siempre al soltar Win incluso si el foco salió de RandyDesk.
        if !is_self_injected
            && matches!(vk, VK_LWIN_U16 | VK_RWIN_U16)
            && down == Some(false)
            && !can_capture
        {
            let was_win_down = state.win_down.swap(false, Ordering::Relaxed);
            if active && was_win_down {
                if let Ok(guard) = state.tx.try_lock() {
                    if let Some(tx) = guard.as_ref() {
                        let ev = build_hook_key_event(kb.vkCode, kb.scanCode, kb.flags.0, false);
                        track_pressed_key(state, &ev);
                        let _ = tx.try_send(SessionCmd::Input(ev));
                    }
                }
            }
        }

        if can_capture {
            if let Some(down) = down {
                if let Ok(guard) = state.tx.try_lock() {
                    if let Some(tx) = guard.as_ref() {
                        let win_was_down = state.win_down.load(Ordering::Relaxed);
                        let alt_down = (GetAsyncKeyState(0x12) as u16 & 0x8000) != 0;
                        let ctrl_down = (GetAsyncKeyState(0x11) as u16 & 0x8000) != 0;
                        let shift_down = (GetAsyncKeyState(0x10) as u16 & 0x8000) != 0;
                        if is_local_screenshot_shortcut(vk, win_was_down, shift_down) {
                            if win_was_down {
                                state.win_down.store(false, Ordering::Relaxed);
                                release_modifiers(tx);
                            }
                            // En Win+Shift+S con Win bloqueado localmente, suprimimos la 'S' al bajar para evitar
                            // escribir una 'S' suelta en el remoto; Impr Pant pasa libremente a Windows local.
                            if vk == VK_S_U16 && down {
                                return LRESULT(1);
                            }
                            return CallNextHookEx(None, n_code, w_param, l_param);
                        }
                        let (hit, new_win_down) = should_intercept_system_key(
                            vk,
                            down,
                            win_was_down,
                            alt_down,
                            ctrl_down,
                        );
                        state.win_down.store(new_win_down, Ordering::Relaxed);
                        if hit {
                            let ev = build_hook_key_event(kb.vkCode, kb.scanCode, kb.flags.0, down);
                            if tx.try_send(SessionCmd::Input(ev.clone())).is_ok() {
                                track_pressed_key(state, &ev);
                                if should_block_locally(vk, down) {
                                    return LRESULT(1);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    CallNextHookEx(None, n_code, w_param, l_param)
}

unsafe fn foreground_window_pid() -> u32 {
    let hwnd = GetForegroundWindow();
    if hwnd.is_invalid() {
        return 0;
    }
    let mut fg_pid = 0u32;
    GetWindowThreadProcessId(hwnd, Some(&mut fg_pid));
    fg_pid
}

#[cfg(test)]
mod tests {
    use super::*;

    static LIFECYCLE_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn intercepts_only_system_hotkeys_and_passes_normal_keys_to_dom() {
        assert_eq!(KeyboardMode::default(), KeyboardMode::Translate);

        // Letras normales, Enter y Tab sin Alt pasan al DOM de React sin duplicarse
        assert_eq!(
            should_intercept_system_key(0x41, true, false, false, false),
            (false, false)
        );
        assert_eq!(
            should_intercept_system_key(0x0D, true, false, false, false),
            (false, false)
        );
        assert_eq!(
            should_intercept_system_key(0x09, true, false, false, false),
            (false, false)
        );
        assert_eq!(
            should_intercept_system_key(0x1B, true, false, false, false),
            (false, false)
        );

        // Win izquierda/derecha y combinaciones Win+R / Win+E
        assert_eq!(
            should_intercept_system_key(0x5B, true, false, false, false),
            (true, true)
        );
        assert_eq!(
            should_intercept_system_key(0x5C, true, false, false, false),
            (true, true)
        );
        assert_eq!(
            should_intercept_system_key(0x52, true, true, false, false),
            (true, true)
        );
        assert_eq!(
            should_intercept_system_key(0x45, true, true, false, false),
            (true, true)
        );
        assert_eq!(
            should_intercept_system_key(0x5B, false, true, false, false),
            (true, false)
        );

        // Alt+Tab, Alt+Shift+Tab, Alt+Esc y Ctrl+Esc se envían; PrintScreen siempre permanece local.
        assert_eq!(
            should_intercept_system_key(0x09, true, false, true, false),
            (true, false)
        );
        assert_eq!(
            should_intercept_system_key(0x1B, true, false, true, false),
            (true, false)
        );
        assert_eq!(
            should_intercept_system_key(0x1B, true, false, false, true),
            (true, false)
        );
        assert_eq!(
            should_intercept_system_key(0x2C, true, false, false, false),
            (false, false)
        );
        assert_eq!(
            should_intercept_system_key(0x2C, true, true, false, false),
            (false, true)
        );
    }

    #[test]
    fn keeps_local_screenshot_shortcuts_out_of_remote_session() {
        // PrintScreen (solo, con Alt o con Win) y Win+Shift+S jamás se reenvían al remoto.
        assert!(is_local_screenshot_shortcut(0x2C, false, false));
        assert!(is_local_screenshot_shortcut(0x2C, true, false));
        assert!(is_local_screenshot_shortcut(0x53, true, true));

        // Win+S (sin Shift) o Shift+S (sin Win) o Win+R siguen funcionando normalmente.
        assert!(!is_local_screenshot_shortcut(0x53, true, false));
        assert!(!is_local_screenshot_shortcut(0x53, false, true));
        assert!(!is_local_screenshot_shortcut(0x52, true, true));
    }

    #[test]
    fn captures_only_when_randydesk_window_is_foreground() {
        assert!(should_capture_for_focus(12736, 12736, true));
        assert!(should_capture_for_focus(12736, 12736, false));
        assert!(!should_capture_for_focus(12736, 7460, true));
        assert!(should_capture_for_focus(12736, 0, true));
        assert!(!should_capture_for_focus(12736, 0, false));
        assert!(!should_capture_for_focus(0, 0, true));
    }

    #[test]
    fn hook_lifecycle_installs_releases_modifiers_and_uninstalls_cleanly() {
        let _lock = LIFECYCLE_LOCK.lock().expect("lifecycle lock");
        let mut guard = KeyboardHookGuard::new();
        assert_eq!(guard.mode(), KeyboardMode::Translate);
        assert!(!guard.is_installed());
        assert!(guard.worker.is_none());

        let (tx, mut rx) = mpsc::channel(32);
        guard.activate_for_session("sess-1".to_string(), tx);
        assert!(guard.is_installed());
        assert_ne!(guard.thread_id.load(Ordering::SeqCst), 0);

        // Desactivar otra sesión no debe apagar la sesión activa
        guard.deactivate_for_session("sess-other");
        assert!(guard.is_installed());

        // Desactivar la sesión activa libera modificadores y desinstala el hook
        guard.deactivate_for_session("sess-1");
        assert!(!guard.is_installed());
        assert!(guard.worker.is_none());
        assert_eq!(guard.thread_id.load(Ordering::SeqCst), 0);

        let mut released_vks = Vec::new();
        while let Ok(SessionCmd::Input(InputEvent::Key { vk, down, .. })) = rx.try_recv() {
            assert!(!down);
            released_vks.push(vk);
        }
        assert_eq!(released_vks, MODIFIER_VKS);

        // Suspensión al perder foco + limpieza determinista en Drop
        let (tx2, _rx2) = mpsc::channel(16);
        guard.activate_for_session("sess-2".to_string(), tx2);
        assert!(guard.is_installed());
        guard.suspend_on_blur();
        assert!(!guard.is_installed());
        assert_eq!(guard.take_suspended_session().as_deref(), Some("sess-2"));

        let (tx3, _rx3) = mpsc::channel(16);
        guard.activate_for_session("sess-3".to_string(), tx3);
        assert!(guard.is_installed());
        drop(guard);
        assert!(!shared_state().installed.load(Ordering::Acquire));
    }
}
