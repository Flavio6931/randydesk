//! Controlador del host embebido y del servicio Windows `SYSTEM` bajo demanda (`RandyDeskService`).

use randydesk_host::chat::HostChatHub;
use randydesk_host::service::{HostRuntimeInfo, HostService};
use randydesk_host::win_service::{
    is_service_on_demand, query_service_status, read_service_runtime_state,
    request_install_service_elevated, request_uninstall_service_elevated, save_service_config,
    start_service_now, stop_service_now, ServiceConfig, ServiceRuntimeState, ServiceStatusKind,
};
use randydesk_proto::{format_host_id, StreamSettings, DEFAULT_PORT};
use serde::Serialize;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::watch;

/// DTO de estado del host local y servicio Windows expuesto por `get_host_info`.
#[derive(Debug, Clone, Serialize)]
pub struct HostInfoDto {
    pub running: bool,
    pub host_id: String,
    pub formatted_id: String,
    pub port: u16,
    pub lan_ip: Option<String>,
    pub tailscale_ip: Option<String>,
    pub relay_url: Option<String>,
    pub relay_connected: bool,
    pub fingerprint_sha256: String,
    pub active_clients: usize,
    pub has_password: bool,
    pub is_elevated: bool,
    pub is_system: bool,
    pub service_status: String,
    pub service_on_demand: bool,
    pub service_needs_update: bool,
    pub status_msg: Option<String>,
}

/// Estado del servicio host local y caché del servicio `RandyDeskService` (`NT AUTHORITY\SYSTEM`).
pub struct HostController {
    rt_handle: tokio::runtime::Handle,
    service: Option<HostService>,
    chat_hub_tx: watch::Sender<Option<Arc<HostChatHub>>>,
    port: u16,
    password: String,
    relay_url: Option<String>,
    monitor_index: usize,
    status_msg: Option<String>,
    last_svc_poll: Instant,
    cached_svc_status: ServiceStatusKind,
    cached_svc_on_demand: bool,
    cached_svc_state: Option<ServiceRuntimeState>,
    service_starting_until: Option<Instant>,
    user_stopped: bool,
    shut_down: bool,
}

impl HostController {
    /// Inicializa el host; si `RandyDeskService` está instalado, lo inicia bajo demanda sin UAC.
    pub fn new(rt_handle: tokio::runtime::Handle, relay_url: Option<String>) -> Self {
        let initial_pwd = std::env::var("RANDYDESK_PASSWORD").unwrap_or_default();
        let mut svc_status = query_service_status();
        let svc_on_demand = is_service_on_demand().unwrap_or(false);
        let mut status_msg = None;
        let mut service_starting_until = None;

        if svc_status == ServiceStatusKind::Stopped {
            match start_service_now() {
                Ok(()) => {
                    svc_status = ServiceStatusKind::Pending;
                    service_starting_until = Some(Instant::now() + Duration::from_secs(6));
                    status_msg = Some("Iniciando servicio SYSTEM...".into());
                }
                Err(_) => {
                    status_msg = Some(
                        "Servicio SYSTEM detenido: pulsa Actualizar para habilitar el modo bajo demanda."
                            .into(),
                    );
                }
            }
        } else if svc_status == ServiceStatusKind::Pending {
            service_starting_until = Some(Instant::now() + Duration::from_secs(6));
        }

        let svc_state = if svc_status == ServiceStatusKind::Running {
            read_service_runtime_state()
        } else {
            None
        };

        let (chat_hub_tx, _) = watch::channel(None);
        let mut ctrl = Self {
            rt_handle,
            service: None,
            chat_hub_tx,
            port: DEFAULT_PORT,
            password: initial_pwd,
            relay_url,
            monitor_index: 0,
            status_msg,
            last_svc_poll: Instant::now(),
            cached_svc_status: svc_status,
            cached_svc_on_demand: svc_on_demand,
            cached_svc_state: svc_state,
            service_starting_until,
            user_stopped: false,
            shut_down: false,
        };
        if !matches!(
            svc_status,
            ServiceStatusKind::Running | ServiceStatusKind::Pending
        ) {
            ctrl.start_host();
        }
        ctrl
    }

    fn refresh_service_cache(&mut self, force: bool) {
        let fast_poll = self.cached_svc_status == ServiceStatusKind::Pending
            || (self.cached_svc_status == ServiceStatusKind::Running
                && self.cached_svc_state.is_none());
        let poll_interval = if fast_poll {
            Duration::from_millis(400)
        } else {
            Duration::from_secs(2)
        };
        if !force && self.last_svc_poll.elapsed() < poll_interval {
            return;
        }
        self.last_svc_poll = Instant::now();
        let status = query_service_status();
        self.cached_svc_status = status;
        self.cached_svc_on_demand = is_service_on_demand().unwrap_or(false);

        match status {
            ServiceStatusKind::Running => {
                self.stop_host();
                self.service_starting_until = None;
                self.cached_svc_state = read_service_runtime_state();
                if self.cached_svc_state.is_some()
                    && self.status_msg.as_deref() == Some("Iniciando servicio SYSTEM...")
                {
                    self.status_msg = None;
                }
            }
            ServiceStatusKind::Pending => {
                self.stop_host();
                self.cached_svc_state = None;
            }
            ServiceStatusKind::Stopped | ServiceStatusKind::NotInstalled => {
                let still_starting = self
                    .service_starting_until
                    .is_some_and(|deadline| Instant::now() < deadline);
                if status == ServiceStatusKind::Stopped && still_starting {
                    self.cached_svc_state = None;
                } else {
                    self.service_starting_until = None;
                    self.cached_svc_state = None;
                    if self.service.is_none() && !self.user_stopped {
                        self.start_host();
                    }
                }
            }
        }
    }

    /// Inicia o reinicia el servicio host embebido si `RandyDeskService` no está activo.
    pub fn start_host(&mut self) {
        self.user_stopped = false;
        self.stop_host();
        let svc_status = query_service_status();
        if matches!(
            svc_status,
            ServiceStatusKind::Running | ServiceStatusKind::Pending
        ) {
            self.cached_svc_status = svc_status;
            self.cached_svc_state = if svc_status == ServiceStatusKind::Running {
                read_service_runtime_state()
            } else {
                None
            };
            return;
        }
        match HostService::start(
            &self.rt_handle,
            self.port,
            self.password.clone(),
            self.monitor_index,
            StreamSettings::default(),
            self.relay_url.clone(),
        ) {
            Ok(svc) => {
                let hub = svc.chat_hub();
                self.service = Some(svc);
                let _ = self.chat_hub_tx.send(Some(hub));
                self.status_msg = None;
            }
            Err(err) => {
                let _ = self.chat_hub_tx.send(None);
                self.status_msg = Some(format!("Puerto {} ocupado: {err}", self.port));
            }
        }
    }

    /// Detiene el host embebido local.
    pub fn stop_host(&mut self) {
        if let Some(mut svc) = self.service.take() {
            svc.stop();
        }
        let _ = self.chat_hub_tx.send(None);
    }

    /// Devuelve el hub de chat en proceso cuando el host embebido está activo.
    pub fn embedded_chat_hub(&self) -> Option<Arc<HostChatHub>> {
        self.service.as_ref().map(|s| s.chat_hub())
    }

    /// Suscribe observadores al ciclo de vida del `HostChatHub` embebido (para alternar entre modo embebido y pipe SYSTEM).
    pub fn subscribe_embedded_chat_hub(&self) -> watch::Receiver<Option<Arc<HostChatHub>>> {
        self.chat_hub_tx.subscribe()
    }

    /// Devuelve los parámetros actuales del host para propagarlos al instalar la app en Windows.
    pub fn install_params(&mut self) -> (Option<String>, u16, String, Option<String>) {
        let snap = self.snapshot();
        let hid = if snap.host_id.trim().is_empty() {
            None
        } else {
            Some(snap.host_id)
        };
        (hid, self.port, self.password.clone(), self.relay_url.clone())
    }

    /// Activa o pausa la recepción remota (host embebido o servicio `SYSTEM` bajo demanda).
    pub fn toggle_running(&mut self, run: bool) -> Result<(), String> {
        self.refresh_service_cache(true);
        if run {
            self.user_stopped = false;
            if self.cached_svc_status == ServiceStatusKind::Stopped && self.cached_svc_on_demand {
                self.start_system_service()?;
            } else if self.cached_svc_status != ServiceStatusKind::Running {
                self.start_host();
            }
            Ok(())
        } else {
            self.user_stopped = true;
            self.stop_host();
            if matches!(
                self.cached_svc_status,
                ServiceStatusKind::Running | ServiceStatusKind::Pending
            ) {
                let _ = stop_service_now(Duration::from_secs(4));
                self.cached_svc_status = query_service_status();
                self.cached_svc_state = None;
            }
            self.status_msg = Some("Recepción pausada.".into());
            Ok(())
        }
    }

    /// Actualiza la contraseña opcional (PIN) del host y reinicia el servicio activo.
    pub fn set_password(&mut self, password: String) -> Result<(), String> {
        self.password = password;
        self.apply_config_change();
        self.status_msg = Some(if self.password.is_empty() {
            "Acceso directo sin contraseña.".into()
        } else {
            "Contraseña opcional activada.".into()
        });
        Ok(())
    }

    /// Actualiza el puerto UDP QUIC del host y reinicia el servicio activo.
    pub fn set_port(&mut self, port: u16) -> Result<(), String> {
        if port == 0 {
            return Err("El puerto debe estar entre 1 y 65535.".into());
        }
        self.port = port;
        self.apply_config_change();
        Ok(())
    }

    /// Actualiza la URL del servidor Relay y reinicia el host o servicio `SYSTEM`.
    pub fn set_relay_url(&mut self, relay_url: Option<String>) {
        self.relay_url = relay_url;
        self.apply_config_change();
    }

    fn apply_config_change(&mut self) {
        self.refresh_service_cache(true);
        if self.cached_svc_status == ServiceStatusKind::Running {
            let _ = save_service_config(&ServiceConfig {
                port: self.port,
                password: self.password.clone(),
                relay_url: self.relay_url.clone(),
                monitor: self.monitor_index,
            });
            if self.cached_svc_on_demand {
                let _ = stop_service_now(Duration::from_secs(4));
                match start_service_now() {
                    Ok(()) => {
                        self.cached_svc_status = ServiceStatusKind::Pending;
                        self.cached_svc_state = None;
                        self.service_starting_until =
                            Some(Instant::now() + Duration::from_secs(6));
                        self.last_svc_poll = Instant::now() - Duration::from_secs(2);
                        self.status_msg = Some("Reiniciando servicio SYSTEM...".into());
                    }
                    Err(err) => {
                        self.status_msg = Some(format!(
                            "Configuración guardada, pero no se pudo reiniciar el servicio: {err}"
                        ));
                    }
                }
            } else {
                self.status_msg = Some(
                    "Configuración guardada; actualiza el servicio SYSTEM para aplicarla.".into(),
                );
            }
            return;
        }
        if !self.user_stopped {
            self.start_host();
        }
    }

    /// Instala o actualiza el servicio Windows `SYSTEM` (pide elevación UAC si es necesario).
    pub fn install_or_update_service(&mut self) -> Result<(), String> {
        self.refresh_service_cache(true);
        let host_id = self
            .runtime_info()
            .map(|i| i.host_id)
            .unwrap_or_default();
        request_install_service_elevated(
            &host_id,
            self.port,
            &self.password,
            self.relay_url.as_deref(),
        )
        .map_err(|e| format!("{e}"))?;
        self.stop_host();
        self.user_stopped = false;
        self.service_starting_until = Some(Instant::now() + Duration::from_secs(8));
        self.last_svc_poll = Instant::now() - Duration::from_secs(2);
        self.status_msg = Some("Instalando e iniciando servicio SYSTEM...".into());
        Ok(())
    }

    /// Inicia el servicio `SYSTEM` bajo demanda sin elevar privilegios.
    pub fn start_system_service(&mut self) -> Result<(), String> {
        start_service_now().map_err(|e| format!("{e}"))?;
        self.stop_host();
        self.user_stopped = false;
        self.cached_svc_status = ServiceStatusKind::Pending;
        self.cached_svc_state = None;
        self.service_starting_until = Some(Instant::now() + Duration::from_secs(6));
        self.status_msg = Some("Iniciando servicio SYSTEM...".into());
        Ok(())
    }

    /// Desinstala el servicio Windows `SYSTEM` (pide elevación UAC si es necesario).
    pub fn uninstall_system_service(&mut self) -> Result<(), String> {
        request_uninstall_service_elevated().map_err(|e| format!("{e}"))?;
        self.last_svc_poll = Instant::now() - Duration::from_secs(2);
        self.status_msg = Some("Desinstalando servicio SYSTEM...".into());
        Ok(())
    }

    /// Indica si el servicio `RandyDeskService` está instalado (usado por el auto-actualizador).
    pub fn is_service_installed(&mut self) -> bool {
        self.refresh_service_cache(true);
        self.cached_svc_status != ServiceStatusKind::NotInstalled
    }

    /// Apaga limpiamente el host embebido y el servicio `SYSTEM` bajo demanda al salir.
    pub fn shutdown_on_exit(&mut self) {
        if self.shut_down {
            return;
        }
        self.shut_down = true;
        self.stop_host();
        if matches!(
            query_service_status(),
            ServiceStatusKind::Running | ServiceStatusKind::Pending
        ) {
            let _ = stop_service_now(Duration::from_secs(4));
        }
    }

    fn runtime_info(&self) -> Option<HostRuntimeInfo> {
        if let Some(ref s) = self.cached_svc_state {
            return Some(HostRuntimeInfo {
                running: true,
                host_id: s.host_id.clone(),
                port: s.port,
                lan_ip: s.lan_ip.clone(),
                tailscale_ip: s.tailscale_ip.clone(),
                relay_url: s.relay_url.clone(),
                relay_connected: s.relay_connected,
                fingerprint_sha256: s.fingerprint_sha256.clone(),
                active_clients: s.active_clients,
                is_elevated: true,
                is_system: s.running_as_system,
                uipi_warning: false,
            });
        }
        self.service.as_ref().map(|s| s.info())
    }

    /// Construye la instantánea completa de estado para el comando `get_host_info`.
    pub fn snapshot(&mut self) -> HostInfoDto {
        self.refresh_service_cache(false);
        let info = self.runtime_info();
        let service_status = match self.cached_svc_status {
            ServiceStatusKind::Running => "running",
            ServiceStatusKind::Stopped => "stopped",
            ServiceStatusKind::Pending => "pending",
            ServiceStatusKind::NotInstalled => "not_installed",
        }
        .to_string();

        let service_needs_update = match self.cached_svc_status {
            ServiceStatusKind::Running => {
                !self.cached_svc_on_demand
                    || self
                        .cached_svc_state
                        .as_ref()
                        .is_some_and(|s| s.version != env!("CARGO_PKG_VERSION"))
            }
            ServiceStatusKind::Stopped => !self.cached_svc_on_demand,
            _ => false,
        };

        if let Some(i) = info {
            let formatted_id = format_host_id(&i.host_id);
            HostInfoDto {
                running: i.running,
                host_id: i.host_id,
                formatted_id,
                port: i.port,
                lan_ip: i.lan_ip,
                tailscale_ip: i.tailscale_ip,
                relay_url: i.relay_url,
                relay_connected: i.relay_connected,
                fingerprint_sha256: i.fingerprint_sha256,
                active_clients: i.active_clients,
                has_password: !self.password.is_empty(),
                is_elevated: i.is_elevated,
                is_system: i.is_system,
                service_status,
                service_on_demand: self.cached_svc_on_demand,
                service_needs_update,
                status_msg: self.status_msg.clone(),
            }
        } else {
            HostInfoDto {
                running: false,
                host_id: String::new(),
                formatted_id: String::new(),
                port: self.port,
                lan_ip: None,
                tailscale_ip: None,
                relay_url: self.relay_url.clone(),
                relay_connected: false,
                fingerprint_sha256: String::new(),
                active_clients: 0,
                has_password: !self.password.is_empty(),
                is_elevated: randydesk_host::input::is_process_elevated(),
                is_system: false,
                service_status,
                service_on_demand: self.cached_svc_on_demand,
                service_needs_update,
                status_msg: self.status_msg.clone(),
            }
        }
    }
}

impl Drop for HostController {
    fn drop(&mut self) {
        self.shutdown_on_exit();
    }
}
