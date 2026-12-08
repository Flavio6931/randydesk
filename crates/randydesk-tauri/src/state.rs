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
    pub allow_exit: AtomicBool,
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
            allow_exit: AtomicBool::new(false),
            shut_down: AtomicBool::new(false),
        }
    }

    /// Indica si la opción de ocultar la ventana en la bandeja al pulsar cerrar (`X`) está activa.
    pub fn minimize_to_tray_enabled(&self) -> bool {
        self.settings
            .lock()
            .map(|s| s.minimize_to_tray)
            .unwrap_or(false)
    }

    /// Autoriza el cierre definitivo de la aplicación y apaga todos los subsistemas activos.
    pub fn prepare_exit(&self) {
        self.allow_exit.store(true, Ordering::SeqCst);
        self.shutdown_all();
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
