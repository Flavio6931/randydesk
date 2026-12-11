//! Estado global compartido de la aplicación Tauri v2 (`AppState`).

use crate::config::{load_settings, AppSettings};
use crate::host_chat::{sanitize_sender_label, HostChatBridge};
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
    pub host_chat: HostChatBridge,
    pub updater: UpdaterController,
    pub sessions: SessionManager,
    pub keyboard_hook: Mutex<KeyboardHookGuard>,
    pub tray_stop: Arc<AtomicBool>,
    pub allow_exit: AtomicBool,
    access_user_label: Mutex<Option<String>>,
    shut_down: AtomicBool,
}

impl AppState {
    /// Inicializa ajustes persistidos, host local/SYSTEM, puente de chat, actualizador, sesiones y hook de teclado.
    pub fn new(rt_handle: tokio::runtime::Handle) -> Self {
        let settings = load_settings();
        let relay_url = settings.normalized_relay_url();
        let host = HostController::new(rt_handle.clone(), relay_url);
        let host_chat = HostChatBridge::new(
            rt_handle.clone(),
            host.embedded_chat_hub(),
            host.subscribe_embedded_chat_hub(),
        );
        let updater = UpdaterController::new(rt_handle.clone());
        let sessions = SessionManager::new(rt_handle);
        Self {
            settings: Mutex::new(settings),
            host: Mutex::new(host),
            host_chat,
            updater,
            sessions,
            keyboard_hook: Mutex::new(KeyboardHookGuard::new()),
            tray_stop: Arc::new(AtomicBool::new(false)),
            allow_exit: AtomicBool::new(false),
            access_user_label: Mutex::new(None),
            shut_down: AtomicBool::new(false),
        }
    }

    /// Actualiza en memoria la etiqueta del usuario autenticado (usada como remitente en el chat técnico).
    pub fn set_access_user_label(&self, label: Option<String>) {
        if let Ok(mut guard) = self.access_user_label.lock() {
            *guard = label.and_then(|raw| {
                let clean = sanitize_sender_label(&raw, "");
                if clean.is_empty() {
                    None
                } else {
                    Some(clean)
                }
            });
        }
    }

    /// Devuelve el nombre del usuario autenticado si existe.
    pub fn access_user_label(&self) -> Option<String> {
        self.access_user_label.lock().ok().and_then(|g| g.clone())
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

    /// Apaga limpiamente el hook de teclado, todas las sesiones (guardando miniaturas), el puente de chat, el host embebido y `RandyDeskService`.
    pub fn shutdown_all(&self) {
        if self.shut_down.swap(true, Ordering::SeqCst) {
            return;
        }
        self.tray_stop.store(true, Ordering::Relaxed);
        if let Ok(mut hook) = self.keyboard_hook.lock() {
            hook.set_capture(false, None);
        }
        self.sessions.close_all();
        self.host_chat.shutdown();
        if let Ok(mut host) = self.host.lock() {
            host.shutdown_on_exit();
        }
    }
}
