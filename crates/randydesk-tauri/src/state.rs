//! Estado global compartido de la aplicación Tauri v2 (`AppState`).

use crate::config::{load_settings, AppSettings};
use crate::host_service::HostController;
use crate::session::SessionManager;
use crate::updater::UpdaterController;
use crate::win_hook::KeyboardHookGuard;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// Estado compartido accesible desde todos los comandos IPC de Tauri.
pub struct AppState {
    pub settings: Mutex<AppSettings>,
    pub host: Mutex<HostController>,
    pub updater: UpdaterController,
    pub sessions: SessionManager,
    pub keyboard_hook: Mutex<KeyboardHookGuard>,
    pub tray_stop: Arc<AtomicBool>,
    shut_down: AtomicBool,
}

impl AppState {
    /// Inicializa ajustes persistidos, host local/SYSTEM, actualizador, gestor de sesiones y hook de teclado.
    pub fn new(rt_handle: tokio::runtime::Handle) -> Self {
        let settings = load_settings();
        let relay_url = settings.normalized_relay_url();
        let host = HostController::new(rt_handle.clone(), relay_url);
        let updater = UpdaterController::new(rt_handle.clone());
        let sessions = SessionManager::new(rt_handle);
        Self {
            settings: Mutex::new(settings),
            host: Mutex::new(host),
            updater,
            sessions,
            keyboard_hook: Mutex::new(KeyboardHookGuard::new()),
            tray_stop: Arc::new(AtomicBool::new(false)),
            shut_down: AtomicBool::new(false),
        }
    }

    /// Apaga limpiamente el hook de teclado, todas las sesiones (guardando miniaturas), el host embebido y `RandyDeskService`.
    pub fn shutdown_all(&self) {
        if self.shut_down.swap(true, Ordering::SeqCst) {
            return;
        }
        self.tray_stop.store(true, Ordering::Relaxed);
        if let Ok(mut hook) = self.keyboard_hook.lock() {
            hook.set_capture(false, None);
        }
        self.sessions.close_all();
        if let Ok(mut host) = self.host.lock() {
            host.shutdown_on_exit();
        }
    }
}
