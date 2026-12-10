//! Servicio embebible del agente host (QUIC directo LAN + agente Relay E2E por Internet).

use crate::capture;
use crate::chat::HostChatHub;
use crate::relay_agent;
use crate::session::{accept_loop, HostServerConfig};
use crate::tls;
use anyhow::{Context, Result};
use quinn::Endpoint;
use randydesk_proto::{discover_public_addr_sync, normalize_relay_ws_url, StreamSettings};
use std::io::ErrorKind;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Handle;
use tokio::task::JoinHandle;
use tracing::warn;

/// Resumen vivo del estado del servidor host para mostrar en UI.
#[derive(Debug, Clone)]
pub struct HostRuntimeInfo {
    pub running: bool,
    pub host_id: String,
    pub port: u16,
    pub lan_ip: Option<String>,
    pub tailscale_ip: Option<String>,
    pub relay_url: Option<String>,
    pub relay_connected: bool,
    pub fingerprint_sha256: String,
    pub active_clients: usize,
    pub is_elevated: bool,
    pub is_system: bool,
    pub uipi_warning: bool,
}

/// Controlador activo del servidor QUIC y del agente Relay del host embebido.
pub struct HostService {
    endpoint: Endpoint,
    task: JoinHandle<()>,
    relay_task: Option<JoinHandle<()>>,
    relay_stop: Arc<AtomicBool>,
    relay_connected: Arc<AtomicBool>,
    active_clients: Arc<AtomicUsize>,
    chat_hub: Arc<HostChatHub>,
    host_id: String,
    port: u16,
    lan_ip: Option<String>,
    tailscale_ip: Option<String>,
    relay_url: Option<String>,
    fingerprint_sha256: String,
    stopped: bool,
}

impl HostService {
    /// Inicia el servidor QUIC LAN y, si se indica `relay_url`, registra el ID en el servidor Relay.
    pub fn start(
        rt: &Handle,
        port: u16,
        password: String,
        monitor: usize,
        settings: StreamSettings,
        relay_url: Option<String>,
    ) -> Result<Self> {
        let identity = tls::load_or_create_server_identity()?;
        let normalized_relay = relay_url.and_then(|u| normalize_relay_ws_url(&u));
        // Entrar al reactor Tokio es obligatorio si se invoca desde el hilo de UI.
        let _guard = rt.enter();
        let std_udp = bind_udp_with_fallback(port)?;
        tune_udp_socket_buffers(&std_udp);
        let actual_port = std_udp.local_addr()?.port();
        let punch_socket = std_udp.try_clone().ok().map(Arc::new);
        let public_endpoint = if normalized_relay.is_some() {
            discover_public_addr_sync(&std_udp, Duration::from_millis(350))
        } else {
            None
        };
        let endpoint = Endpoint::new(
            quinn::EndpointConfig::default(),
            Some(identity.server_config),
            std_udp,
            Arc::new(quinn::TokioRuntime),
        )
        .with_context(|| format!("no se pudo iniciar endpoint QUIC en puerto {port}"))?;

        let active_clients = Arc::new(AtomicUsize::new(0));
        let chat_hub = HostChatHub::new();
        let host_name =
            std::env::var("COMPUTERNAME").unwrap_or_else(|_| "Windows-Host".to_string());
        let lan_ip = detect_lan_ip();
        let tailscale_ip = detect_tailscale_ip();
        let mut direct_endpoints = Vec::new();
        if let Some(ref ts) = tailscale_ip {
            direct_endpoints.push(format!("{ts}:{actual_port}"));
        }
        if let Some(ref lan) = lan_ip {
            direct_endpoints.push(format!("{lan}:{actual_port}"));
        }
        if let Some(pub_addr) = public_endpoint {
            let pub_str = pub_addr.to_string();
            if !direct_endpoints.contains(&pub_str) {
                direct_endpoints.push(pub_str);
            }
        }

        let cfg = HostServerConfig {
            password,
            host_name,
            default_settings: settings,
            default_monitor: monitor,
            capturer_factory: Arc::new(capture::create_capturer),
            active_clients: Arc::clone(&active_clients),
            direct_endpoints,
            punch_socket,
            chat_hub: Arc::clone(&chat_hub),
        };

        let host_id = relay_agent::load_or_create_host_id();
        let relay_stop = Arc::new(AtomicBool::new(false));
        let relay_connected = Arc::new(AtomicBool::new(false));

        let task = rt.spawn(accept_loop(endpoint.clone(), cfg.clone()));
        let relay_task = normalized_relay.as_ref().map(|url| {
            rt.spawn(relay_agent::run_relay_loop(
                url.clone(),
                host_id.clone(),
                cfg,
                Arc::clone(&relay_connected),
                Arc::clone(&relay_stop),
            ))
        });

        Ok(Self {
            endpoint,
            task,
            relay_task,
            relay_stop,
            relay_connected,
            active_clients,
            chat_hub,
            host_id,
            port: actual_port,
            lan_ip,
            tailscale_ip,
            relay_url: normalized_relay,
            fingerprint_sha256: identity.fingerprint_sha256,
            stopped: false,
        })
    }

    /// Devuelve la información actual de red, ID numérico, estado Relay y sesiones conectadas.
    pub fn info(&self) -> HostRuntimeInfo {
        HostRuntimeInfo {
            running: !self.stopped && !self.task.is_finished(),
            host_id: self.host_id.clone(),
            port: self.port,
            lan_ip: self.lan_ip.clone(),
            tailscale_ip: self.tailscale_ip.clone(),
            relay_url: self.relay_url.clone(),
            relay_connected: !self.stopped && self.relay_connected.load(Ordering::Relaxed),
            fingerprint_sha256: self.fingerprint_sha256.clone(),
            active_clients: self.active_clients.load(Ordering::Relaxed),
            is_elevated: crate::input::is_process_elevated(),
            is_system: crate::win_service::is_running_as_system(),
            uipi_warning: crate::input::uipi_block_detected(),
        }
    }

    /// Devuelve el concentrador de chat en vivo compartido con las sesiones del host.
    pub fn chat_hub(&self) -> Arc<HostChatHub> {
        Arc::clone(&self.chat_hub)
    }

    /// Detiene tanto el endpoint QUIC como la conexión saliente al servidor Relay.
    pub fn stop(&mut self) {
        if self.stopped {
            return;
        }
        self.stopped = true;
        self.relay_stop.store(true, Ordering::Relaxed);
        self.relay_connected.store(false, Ordering::Relaxed);
        self.endpoint.close(0u32.into(), b"host detenido");
        self.task.abort();
        if let Some(t) = self.relay_task.take() {
            t.abort();
        }
    }
}

impl Drop for HostService {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Detecta la IP local LAN sin enviar paquetes reales a Internet.
pub fn detect_lan_ip() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    Some(sock.local_addr().ok()?.ip().to_string())
}

/// Detecta la IP de Tailscale (rango CGNAT `100.64.0.0/10`) consultando la tabla de rutas local.
pub fn detect_tailscale_ip() -> Option<String> {
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("100.100.100.100:53").ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(v4) if is_tailscale_ipv4(v4) => Some(v4.to_string()),
        _ => None,
    }
}

/// Abre el socket UDP en `port`; si ya está ocupado por otra app (ej. RustDesk), elige un puerto libre del SO.
fn bind_udp_with_fallback(port: u16) -> Result<UdpSocket> {
    let primary = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port);
    match UdpSocket::bind(primary) {
        Ok(sock) => Ok(sock),
        Err(err) if port != 0 && err.kind() == ErrorKind::AddrInUse => {
            warn!(
                "Puerto UDP {port} ocupado por otro proceso; usando un puerto UDP libre automáticamente"
            );
            let fallback = SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0);
            UdpSocket::bind(fallback)
                .with_context(|| format!("no se pudo abrir puerto UDP alternativo tras {port}"))
        }
        Err(err) => Err(err).with_context(|| format!("no se pudo abrir puerto UDP {port}")),
    }
}

/// Amplía de forma best-effort los búferes de envío y recepción del socket UDP del SO a `4 MiB` para QUIC de alto rendimiento.
pub fn tune_udp_socket_buffers(sock: &UdpSocket) {
    use std::os::windows::io::AsRawSocket;
    use windows::Win32::Networking::WinSock::{
        setsockopt, SOCKET, SOL_SOCKET, SO_RCVBUF, SO_SNDBUF,
    };

    const TARGET_UDP_BUF_BYTES: i32 = 4 * 1024 * 1024;
    let raw = SOCKET(sock.as_raw_socket() as usize);
    let val_bytes = TARGET_UDP_BUF_BYTES.to_ne_bytes();

    // SAFETY: `raw` es un socket WinSock válido durante el préstamo de `sock` y `val_bytes` es un `i32` válido de 4 bytes.
    unsafe {
        let rc_send = setsockopt(raw, SOL_SOCKET, SO_SNDBUF, Some(&val_bytes));
        if rc_send != 0 {
            warn!("No se pudo ampliar SO_SNDBUF UDP a {TARGET_UDP_BUF_BYTES} B (rc={rc_send})");
        }
        let rc_recv = setsockopt(raw, SOL_SOCKET, SO_RCVBUF, Some(&val_bytes));
        if rc_recv != 0 {
            warn!("No se pudo ampliar SO_RCVBUF UDP a {TARGET_UDP_BUF_BYTES} B (rc={rc_recv})");
        }
    }
}

/// Comprueba si una IPv4 pertenece al rango CGNAT `100.64.0.0/10` usado por Tailscale.
pub fn is_tailscale_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    octets[0] == 100 && (octets[1] & 0xC0) == 64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_tailscale_cgnat_range() {
        assert!(is_tailscale_ipv4(Ipv4Addr::new(100, 64, 0, 1)));
        assert!(is_tailscale_ipv4(Ipv4Addr::new(100, 100, 55, 12)));
        assert!(is_tailscale_ipv4(Ipv4Addr::new(100, 127, 255, 254)));
        assert!(!is_tailscale_ipv4(Ipv4Addr::new(100, 63, 255, 255)));
        assert!(!is_tailscale_ipv4(Ipv4Addr::new(100, 128, 0, 1)));
        assert!(!is_tailscale_ipv4(Ipv4Addr::new(192, 168, 1, 10)));
    }

    #[test]
    fn host_service_starts_and_stops_on_ephemeral_port() {
        let _ = rustls::crypto::ring::default_provider().install_default();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");

        let mut svc = HostService::start(
            rt.handle(),
            0,
            "clave-prueba".to_string(),
            0,
            StreamSettings::default(),
            None,
        )
        .expect("iniciar HostService");

        let info = svc.info();
        assert!(info.running);
        assert!(info.port > 0);
        assert_eq!(info.host_id.len(), 9);
        assert_eq!(info.active_clients, 0);
        assert!(!info.fingerprint_sha256.is_empty());

        svc.stop();
        assert!(!svc.info().running);
    }

    #[test]
    fn bind_udp_with_fallback_picks_ephemeral_port_when_busy() {
        let blocker = UdpSocket::bind(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0))
            .expect("bind bloqueador");
        let busy_port = blocker.local_addr().expect("local_addr").port();

        let fallback = bind_udp_with_fallback(busy_port)
            .expect("debe elegir otro puerto libre cuando el preferido está ocupado");
        let fallback_port = fallback.local_addr().expect("fallback local_addr").port();
        assert!(fallback_port > 0);
        assert_ne!(fallback_port, busy_port);
    }

    #[test]
    fn tune_udp_socket_buffers_applies_4mib_on_bound_socket() {
        use std::os::windows::io::AsRawSocket;
        use windows::core::PSTR;
        use windows::Win32::Networking::WinSock::{
            getsockopt, SOCKET, SOL_SOCKET, SO_RCVBUF, SO_SNDBUF,
        };

        let sock = UdpSocket::bind("127.0.0.1:0").expect("bind UDP loopback");
        tune_udp_socket_buffers(&sock);

        let raw = SOCKET(sock.as_raw_socket() as usize);
        let mut snd_buf = 0i32;
        let mut rcv_buf = 0i32;
        let mut snd_len = std::mem::size_of::<i32>() as i32;
        let mut rcv_len = std::mem::size_of::<i32>() as i32;

        // SAFETY: `raw` es un socket válido y los punteros apuntan a `i32` inicializados en pila.
        let (rc_s, rc_r) = unsafe {
            (
                getsockopt(
                    raw,
                    SOL_SOCKET,
                    SO_SNDBUF,
                    PSTR(&mut snd_buf as *mut i32 as *mut u8),
                    &mut snd_len,
                ),
                getsockopt(
                    raw,
                    SOL_SOCKET,
                    SO_RCVBUF,
                    PSTR(&mut rcv_buf as *mut i32 as *mut u8),
                    &mut rcv_len,
                ),
            )
        };

        assert_eq!(rc_s, 0, "getsockopt SO_SNDBUF debe tener éxito");
        assert_eq!(rc_r, 0, "getsockopt SO_RCVBUF debe tener éxito");
        assert!(
            snd_buf >= 4 * 1024 * 1024,
            "SO_SNDBUF esperado >= 4 MiB, obtenido {snd_buf}"
        );
        assert!(
            rcv_buf >= 4 * 1024 * 1024,
            "SO_RCVBUF esperado >= 4 MiB, obtenido {rcv_buf}"
        );
    }
}
