//! Agente saliente hacia el servidor Relay con cifrado E2E (X25519 + ChaCha20) y WebSocket `TCP_NODELAY`.

use crate::clipboard::{self, ClipboardChange};
use crate::input;
use crate::session::{
    global_auth_limiter, initial_monitor_dimensions, spawn_capture_worker, ActiveClientGuard,
    HostServerConfig, LatestFrameSlot, ResetBoolGuard, MAX_CONCURRENT_SESSIONS,
};
use crate::video_qos::VideoQoS;
use anyhow::{anyhow, Context, Result};
use futures_util::{SinkExt, StreamExt};
use randydesk_proto::{
    generate_host_id, generate_nonce, parse_numeric_id, verify_proof, ClientMsg, E2eCipher,
    E2eKeypair, HostMsg, MIN_PROTOCOL_VERSION, P2P_PUNCH_MAGIC, PROTOCOL_VERSION,
};
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use tracing::{info, warn};
use url::Url;

const HOST_CLAIM_TOKEN_HEADER: &str = "X-RandyDesk-Host-Token";
const RELAY_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RELAY_HEARTBEAT_INTERVAL: Duration = Duration::from_secs(15);
const RELAY_PONG_TIMEOUT: Duration = Duration::from_secs(8);
const BRIDGE_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const BRIDGE_IDLE_CLIENT_TIMEOUT: Duration = Duration::from_secs(60);
/// Tamaño máximo aproximado de lote de tiles por mensaje WebSocket en Relay para no bloquear Pong/control.
const RELAY_VIDEO_CHUNK_BUDGET_BYTES: usize = 256 * 1024;

static ACTIVE_RELAY_URL: OnceLock<Mutex<Option<(u64, String)>>> = OnceLock::new();
static ACTIVE_RELAY_GEN: AtomicU64 = AtomicU64::new(0);

/// Devuelve la URL del Relay actualmente registrada en el bucle saliente del host (si está activo).
pub(crate) fn active_relay_url() -> Option<String> {
    ACTIVE_RELAY_URL
        .get()
        .and_then(|m| m.lock().ok())
        .and_then(|g| g.as_ref().map(|(_, url)| url.clone()))
}

struct ActiveRelayUrlGuard {
    generation: u64,
}

impl ActiveRelayUrlGuard {
    fn enter(url: String) -> Self {
        let generation = ACTIVE_RELAY_GEN
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        let lock = ACTIVE_RELAY_URL.get_or_init(|| Mutex::new(None));
        let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
        *guard = Some((generation, url));
        Self { generation }
    }
}

impl Drop for ActiveRelayUrlGuard {
    fn drop(&mut self) {
        if let Some(lock) = ACTIVE_RELAY_URL.get() {
            let mut guard = lock.lock().unwrap_or_else(|e| e.into_inner());
            if guard
                .as_ref()
                .is_some_and(|(current_gen, _)| *current_gen == self.generation)
            {
                *guard = None;
            }
        }
    }
}

/// Divide un `HostMsg::VideoFrame` multi-tile (LZ4/JPEG) en lotes pequeños para evitar bloqueos de
/// latencia sobre WebSocket Relay; mantiene intactos los frames H.264 y cualquier mensaje de 0–1 tile.
fn split_video_frame_for_relay(msg: HostMsg, max_chunk_bytes: usize) -> Vec<HostMsg> {
    let HostMsg::VideoFrame {
        frame_id,
        width,
        height,
        full_refresh,
        tiles,
    } = msg
    else {
        return vec![msg];
    };

    let budget = max_chunk_bytes.max(16 * 1024);
    let total_payload: usize = tiles.iter().map(|t| t.data.len() + 32).sum();
    if tiles.len() <= 1 || total_payload <= budget {
        return vec![HostMsg::VideoFrame {
            frame_id,
            width,
            height,
            full_refresh,
            tiles,
        }];
    }

    let mut chunks = Vec::new();
    let mut current = Vec::new();
    let mut current_bytes = 0usize;
    let mut is_first = true;

    for tile in tiles {
        let tile_cost = tile.data.len() + 32;
        if !current.is_empty() && current_bytes + tile_cost > budget {
            chunks.push(HostMsg::VideoFrame {
                frame_id,
                width,
                height,
                full_refresh: is_first && full_refresh,
                tiles: std::mem::take(&mut current),
            });
            is_first = false;
            current_bytes = 0;
        }
        current_bytes += tile_cost;
        current.push(tile);
    }

    if !current.is_empty() {
        chunks.push(HostMsg::VideoFrame {
            frame_id,
            width,
            height,
            full_refresh: is_first && full_refresh,
            tiles: current,
        });
    }

    chunks
}

/// Calcula espera progresiva con jitter determinista ligero (`1s → 2s → 4s → 8s`) para reconexión al Relay.
fn next_backoff_ms(attempt: u32, jitter_seed: u64) -> u64 {
    let shift = attempt.saturating_sub(1).min(3);
    let base_ms = 1_000u64 << shift;
    let jitter_ms = jitter_seed % 450;
    base_ms + jitter_ms
}

/// Refresca las IPs LAN/Tailscale actuales preservando los candidatos públicos STUN existentes.
fn refresh_local_direct_endpoints(base: &[String], local_port: Option<u16>) -> Vec<String> {
    let mut out = Vec::with_capacity(base.len() + 2);
    if let Some(port) = local_port {
        if let Some(ts) = crate::service::detect_tailscale_ip() {
            out.push(format!("{ts}:{port}"));
        }
        if let Some(lan) = crate::service::detect_lan_ip() {
            let ep = format!("{lan}:{port}");
            if !out.contains(&ep) {
                out.push(ep);
            }
        }
    }
    for ep in base {
        let is_public = ep
            .parse::<std::net::SocketAddr>()
            .map(|sa| !randydesk_proto::is_private_or_cgnat(sa.ip()))
            .unwrap_or(false);
        if (is_public || local_port.is_none()) && !out.contains(ep) {
            out.push(ep.clone());
        }
    }
    out
}

fn parse_valid_claim_token(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() == 64 && trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(trimmed.to_ascii_lowercase())
    } else {
        None
    }
}

fn user_config_dir_fallback() -> Option<std::path::PathBuf> {
    directories::ProjectDirs::from("com", "RandyDesk", "RandyDesk")
        .map(|p| p.config_dir().to_path_buf())
}

/// Carga o genera un token secreto persistente de 256 bits (64 hex) para demostrar propiedad del `host_id` en el Relay.
/// Nunca devuelve un token efímero no guardado en disco (evita bloquear el ID en Cloudflare si `ProgramData` no es escribible).
pub fn load_or_create_host_claim_token() -> Option<String> {
    let primary_dir = crate::win_service::shared_host_data_dir();
    let fallback_dir = user_config_dir_fallback().filter(|d| d != &primary_dir);

    for dir in std::iter::once(&primary_dir).chain(fallback_dir.iter()) {
        let path = dir.join("host_claim_token.txt");
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Some(valid) = parse_valid_claim_token(&raw) {
                return Some(valid);
            }
        }
    }

    let bytes = generate_nonce();
    let mut token = String::with_capacity(64);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut token, "{b:02x}");
    }

    for dir in std::iter::once(&primary_dir).chain(fallback_dir.iter()) {
        let path = dir.join("host_claim_token.txt");
        if fs::create_dir_all(dir).is_ok() && fs::write(&path, &token).is_ok() {
            return Some(token);
        }
    }

    warn!("No se pudo persistir host_claim_token.txt en disco; se omitirá el header de propiedad");
    None
}

/// Carga o genera un ID numérico persistente de 9 dígitos para este equipo (`ProgramData` si hay servicio, o `%APPDATA%`).
pub fn load_or_create_host_id() -> String {
    let dir = crate::win_service::shared_host_data_dir();
    let path = dir.join("host_id.txt");
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Some(id) = parse_numeric_id(&raw) {
            return id;
        }
    }
    let id = generate_host_id();
    if fs::create_dir_all(&dir).is_ok() {
        let _ = fs::write(&path, &id);
    }
    id
}

/// Mantiene registrado el host en el servidor Relay y atiende solicitudes `PAIR:<session_id>`.
/// Incluye timeout de conexión, latido `"PING"`/`"PONG"` con detección de sockets zombi y backoff con jitter.
pub async fn run_relay_loop(
    relay_url: String,
    host_id: String,
    cfg: HostServerConfig,
    relay_connected: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
) {
    let base = relay_url.trim_end_matches('/').to_string();
    let _active_relay_guard = ActiveRelayUrlGuard::enter(base.clone());
    let claim_token = load_or_create_host_claim_token();
    let local_udp_port = cfg
        .punch_socket
        .as_ref()
        .and_then(|s| s.local_addr().ok())
        .map(|a| a.port());
    let local_port = local_udp_port
        .or_else(|| {
            cfg.direct_endpoints
                .iter()
                .find_map(|ep| ep.parse::<std::net::SocketAddr>().ok().map(|sa| sa.port()))
        })
        .unwrap_or(randydesk_proto::DEFAULT_PORT);
    let nat_keepalive_target = if cfg.punch_socket.is_some()
        && cfg.direct_endpoints.iter().any(|ep| {
            ep.parse::<std::net::SocketAddr>()
                .map(|sa| !randydesk_proto::is_private_or_cgnat(sa.ip()))
                .unwrap_or(false)
        }) {
        tokio::task::spawn_blocking(randydesk_proto::stun::resolve_nat_keepalive_target)
            .await
            .ok()
            .flatten()
    } else {
        None
    };

    let mut attempt: u32 = 0;
    while !stop_flag.load(Ordering::Relaxed) {
        let ws_endpoint = format!("{base}/ws/host/{host_id}");
        if let Err(err) = Url::parse(&ws_endpoint) {
            warn!("URL de Relay inválida ({ws_endpoint}): {err}");
            relay_connected.store(false, Ordering::Relaxed);
            break;
        }

        let mut ws_req = match ws_endpoint.clone().into_client_request() {
            Ok(r) => r,
            Err(err) => {
                warn!("No se pudo construir solicitud WebSocket ({ws_endpoint}): {err}");
                relay_connected.store(false, Ordering::Relaxed);
                break;
            }
        };
        if let Some(ref tok) = claim_token {
            if let Ok(val) = HeaderValue::from_str(tok) {
                ws_req.headers_mut().insert(HOST_CLAIM_TOKEN_HEADER, val);
            }
        }

        let connect_res = tokio::time::timeout(
            RELAY_CONNECT_TIMEOUT,
            tokio_tungstenite::connect_async_with_config(ws_req, None, true),
        )
        .await;

        match connect_res {
            Ok(Ok((mut ws, _))) => {
                let connected_at = Instant::now();
                relay_connected.store(true, Ordering::Relaxed);
                info!("Host registrado en Relay {base} con ID {host_id}");

                let mut live_cfg = cfg.clone();
                live_cfg.direct_endpoints =
                    refresh_local_direct_endpoints(&cfg.direct_endpoints, local_udp_port);

                let mut ping_ticker = tokio::time::interval(RELAY_HEARTBEAT_INTERVAL);
                ping_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
                ping_ticker.tick().await;
                let mut watchdog_ticker = tokio::time::interval(Duration::from_secs(2));
                watchdog_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                let mut pending_pong_since: Option<Instant> = None;
                let mut text_pong_supported = false;
                let mut first_heartbeat_sent = false;
                let mut nat_tick_counter: u32 = 0;

                loop {
                    if stop_flag.load(Ordering::Relaxed) {
                        let _ = ws.close(None).await;
                        relay_connected.store(false, Ordering::Relaxed);
                        return;
                    }

                    tokio::select! {
                        incoming = ws.next() => {
                            match incoming {
                                Some(Ok(Message::Text(txt))) => {
                                    pending_pong_since = None;
                                    if txt == "PONG" {
                                        // Auto-respuesta de hibernación de Cloudflare o servidor propio.
                                        text_pong_supported = true;
                                    } else if let Some(session_id) = txt.strip_prefix("PAIR:") {
                                        let bridge_url = format!("{base}/ws/bridge/{session_id}");
                                        let bridge_host_id = host_id.clone();
                                        let bridge_relay_url = base.clone();
                                        let mut cfg_clone = live_cfg.clone();
                                        cfg_clone.direct_endpoints = refresh_local_direct_endpoints(
                                            &cfg.direct_endpoints,
                                            local_udp_port,
                                        );
                                        tokio::spawn(async move {
                                            if let Err(err) = handle_relay_bridge_session(
                                                bridge_url,
                                                bridge_host_id,
                                                bridge_relay_url,
                                                local_port,
                                                cfg_clone,
                                            )
                                            .await
                                            {
                                                warn!("Sesión Relay finalizada con error: {err:#}");
                                            }
                                        });
                                    }
                                }
                                Some(Ok(Message::Pong(_))) => {
                                    pending_pong_since = None;
                                }
                                Some(Ok(Message::Ping(p))) => {
                                    pending_pong_since = None;
                                    if ws.send(Message::Pong(p)).await.is_err() {
                                        break;
                                    }
                                }
                                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => break,
                                _ => {}
                            }
                        }
                        _ = ping_ticker.tick() => {
                            crate::power::keep_system_awake();
                            nat_tick_counter = nat_tick_counter.wrapping_add(1);
                            // Cada ~30s mantiene vivo el mapeo NAT UDP para que P2P siga alcanzable.
                            if nat_tick_counter.is_multiple_of(2) {
                                if let (Some(sock), Some(stun_target)) =
                                    (live_cfg.punch_socket.as_ref(), nat_keepalive_target)
                                {
                                    let _ = sock.send_to(P2P_PUNCH_MAGIC, stun_target);
                                }
                            }
                            if pending_pong_since.is_none() {
                                pending_pong_since = Some(Instant::now());
                            }
                            if text_pong_supported {
                                if ws.send(Message::Text("PING".to_string())).await.is_err() {
                                    break;
                                }
                            } else if !first_heartbeat_sent {
                                first_heartbeat_sent = true;
                                // Sondea auto-response textual y mantiene fallback de Ping WebSocket nativo.
                                if ws.send(Message::Text("PING".to_string())).await.is_err()
                                    || ws.send(Message::Ping(vec![])).await.is_err()
                                {
                                    break;
                                }
                            } else if ws.send(Message::Ping(vec![])).await.is_err() {
                                break;
                            }
                        }
                        _ = watchdog_ticker.tick() => {
                            if let Some(sent_at) = pending_pong_since {
                                if sent_at.elapsed() >= RELAY_PONG_TIMEOUT {
                                    warn!(
                                        "Relay sin respuesta PONG en {}s (socket zombi); reconectando...",
                                        RELAY_PONG_TIMEOUT.as_secs()
                                    );
                                    let _ = ws.close(None).await;
                                    break;
                                }
                            }
                        }
                    }
                }
                relay_connected.store(false, Ordering::Relaxed);
                if connected_at.elapsed() >= Duration::from_secs(5) {
                    attempt = 0;
                }
            }
            Ok(Err(err)) => {
                relay_connected.store(false, Ordering::Relaxed);
                warn!("No se pudo conectar al Relay {base}: {err}");
            }
            Err(_) => {
                relay_connected.store(false, Ordering::Relaxed);
                warn!(
                    "Timeout ({}s) conectando al Relay {base}; reintentando...",
                    RELAY_CONNECT_TIMEOUT.as_secs()
                );
            }
        }

        attempt = attempt.saturating_add(1);
        let jitter_seed = Instant::now().elapsed().subsec_nanos() as u64 ^ (attempt as u64 * 131);
        let wait_ms = next_backoff_ms(attempt, jitter_seed);
        let steps = (wait_ms / 100).max(1);
        for _ in 0..steps {
            if stop_flag.load(Ordering::Relaxed) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    }
    relay_connected.store(false, Ordering::Relaxed);
}

enum OutboundItem {
    Host(HostMsg),
    Pong(Vec<u8>),
    Close,
}

async fn handle_relay_bridge_session(
    bridge_url: String,
    host_id: String,
    relay_url: String,
    local_port: u16,
    cfg: HostServerConfig,
) -> Result<()> {
    let (mut ws, _) = tokio::time::timeout(
        BRIDGE_HANDSHAKE_TIMEOUT,
        tokio_tungstenite::connect_async_with_config(&bridge_url, None, true),
    )
    .await
    .map_err(|_| anyhow!("timeout abriendo puente Relay {bridge_url}"))?
    .with_context(|| format!("error abriendo puente Relay {bridge_url}"))?;

    // 1. Handshake E2E X25519 (con timeout)
    let (secret, my_pub) = E2eKeypair::generate();
    ws.send(Message::Binary(my_pub.to_vec())).await?;
    let peer_pub = tokio::time::timeout(BRIDGE_HANDSHAKE_TIMEOUT, read_binary_32(&mut ws))
        .await
        .map_err(|_| anyhow!("timeout esperando clave pública X25519 del cliente"))??;
    let mut cipher = E2eCipher::try_from_handshake(secret, peer_pub, false)
        .context("handshake E2E rechazado: clave pública débil")?;

    // 2. Cupo atómico de sesiones simultáneas (QUIC + Relay)
    let Some(_active_guard) =
        ActiveClientGuard::try_acquire(Arc::clone(&cfg.active_clients), MAX_CONCURRENT_SESSIONS)
    else {
        let _ = send_e2e(
            &mut ws,
            &mut cipher,
            &HostMsg::AuthResult {
                ok: false,
                reason: Some(format!(
                    "Límite de {MAX_CONCURRENT_SESSIONS} sesiones simultáneas alcanzado"
                )),
            },
        )
        .await;
        let _ = ws.close(None).await;
        return Err(anyhow!("límite de sesiones simultáneas alcanzado (Relay)"));
    };

    // 3. Hello cifrado (con timeout)
    let client_version = match tokio::time::timeout(
        BRIDGE_HANDSHAKE_TIMEOUT,
        recv_e2e(&mut ws, &mut cipher),
    )
    .await
    .map_err(|_| anyhow!("timeout esperando Hello cifrado del cliente"))??
    {
        ClientMsg::Hello { version }
            if (MIN_PROTOCOL_VERSION..=PROTOCOL_VERSION).contains(&version) =>
        {
            version
        }
        ClientMsg::Hello { version } => {
            let _ = send_e2e(
                &mut ws,
                &mut cipher,
                &HostMsg::AuthResult {
                    ok: false,
                    reason: Some(format!("Versión incompatible: {version}")),
                },
            )
            .await;
            let _ = ws.close(None).await;
            return Err(anyhow!("versión incompatible: {version}"));
        }
        other => return Err(anyhow!("se esperaba Hello, llegó {other:?}")),
    };

    // 4. Rate-limit anti-fuerza bruta ANTES de abrir DXGI
    let peer_key = "relay:bridge";
    if !cfg.password.is_empty() {
        if let Some(wait_secs) = global_auth_limiter().check_locked(peer_key) {
            let _ = send_e2e(
                &mut ws,
                &mut cipher,
                &HostMsg::AuthResult {
                    ok: false,
                    reason: Some(format!(
                        "Demasiados intentos fallidos. Espera {wait_secs}s e inténtalo de nuevo."
                    )),
                },
            )
            .await;
            let _ = ws.close(None).await;
            return Err(anyhow!("autenticación Relay bloqueada ({wait_secs}s)"));
        }
    }

    // 5. Autenticación previa a DXGI (acceso directo si password está vacío)
    let (init_w, init_h) = initial_monitor_dimensions(cfg.default_monitor);
    let nonce = generate_nonce();
    send_e2e(
        &mut ws,
        &mut cipher,
        &HostMsg::AuthChallenge {
            version: PROTOCOL_VERSION,
            nonce,
            host_name: cfg.host_name.clone(),
            width: init_w,
            height: init_h,
        },
    )
    .await?;

    match tokio::time::timeout(BRIDGE_HANDSHAKE_TIMEOUT, recv_e2e(&mut ws, &mut cipher))
        .await
        .map_err(|_| anyhow!("timeout esperando AuthResponse del cliente"))??
    {
        ClientMsg::AuthResponse { proof } => {
            let auth_ok = cfg.password.is_empty() || verify_proof(&nonce, &cfg.password, &proof);
            if !auth_ok {
                let locked_secs = global_auth_limiter().record_failure(peer_key);
                tokio::time::sleep(Duration::from_millis(400)).await;
                let reason = match locked_secs {
                    Some(secs) => format!(
                        "Contraseña incorrecta. Demasiados intentos; espera {secs}s."
                    ),
                    None => "Contraseña o PIN incorrecto".to_string(),
                };
                let _ = send_e2e(
                    &mut ws,
                    &mut cipher,
                    &HostMsg::AuthResult {
                        ok: false,
                        reason: Some(reason),
                    },
                )
                .await;
                let _ = ws.close(None).await;
                return Err(anyhow!("autenticación Relay rechazada"));
            }
            if !cfg.password.is_empty() {
                global_auth_limiter().record_success(peer_key);
            }
        }
        other => return Err(anyhow!("se esperaba AuthResponse, llegó {other:?}")),
    }

    let capturer = (cfg.capturer_factory)(cfg.default_monitor)?;
    let monitor = capturer.dimensions();

    send_e2e(
        &mut ws,
        &mut cipher,
        &HostMsg::AuthResult {
            ok: true,
            reason: None,
        },
    )
    .await?;

    if client_version >= 3 {
        let monitors = crate::capture::list_monitors();
        let _ = send_e2e(
            &mut ws,
            &mut cipher,
            &HostMsg::MonitorList {
                monitors,
                active_index: cfg.default_monitor as u8,
            },
        )
        .await;
    }

    let is_system = crate::win_service::is_running_as_system();
    let is_elevated = input::is_process_elevated();
    let mut last_uipi_blocked = if client_version >= 6 {
        let uipi_blocked = input::is_uipi_currently_blocked();
        let _ = send_e2e(
            &mut ws,
            &mut cipher,
            &HostMsg::PrivilegeState {
                is_system,
                is_elevated,
                uipi_blocked,
            },
        )
        .await;
        uipi_blocked
    } else {
        false
    };

    if client_version >= 2 && !cfg.direct_endpoints.is_empty() {
        let _ = send_e2e(
            &mut ws,
            &mut cipher,
            &HostMsg::DirectEndpoints(cfg.direct_endpoints.clone()),
        )
        .await;
    }

    let shared_settings = Arc::new(Mutex::new(cfg.default_settings));
    let scale_percent = Arc::new(AtomicU8::new(100));
    let force_keyframe = Arc::new(AtomicBool::new(true));
    let stop_capture = Arc::new(AtomicBool::new(false));
    let frame_slot = Arc::new(LatestFrameSlot::new());
    let video_qos = Arc::new(VideoQoS::new());
    let active_monitor = Arc::new(Mutex::new(monitor));
    let requested_monitor = Arc::new(AtomicU8::new(cfg.default_monitor as u8));
    let audio_enabled = Arc::new(AtomicBool::new(client_version >= 4));
    let (aux_tx, mut aux_rx) = mpsc::channel::<HostMsg>(32);
    let (file_tx, mut file_rx) = mpsc::channel::<HostMsg>(32);
    let (audio_tx, mut audio_rx) = mpsc::channel::<HostMsg>(16);
    let (ctrl_tx, mut ctrl_rx) = mpsc::channel::<OutboundItem>(128);

    let capture_thread = spawn_capture_worker(
        capturer,
        Arc::clone(&cfg.capturer_factory),
        cfg.default_monitor,
        Arc::clone(&active_monitor),
        Arc::clone(&requested_monitor),
        aux_tx,
        client_version >= 3,
        Arc::clone(&shared_settings),
        Arc::clone(&scale_percent),
        Arc::clone(&force_keyframe),
        Arc::clone(&stop_capture),
        Arc::clone(&frame_slot),
        Arc::clone(&video_qos),
    );

    let audio_thread = if client_version >= 4 {
        Some(crate::audio::spawn_audio_capture_worker(
            Arc::clone(&audio_enabled),
            Arc::clone(&stop_capture),
            audio_tx,
        ))
    } else {
        None
    };

    let (mut ws_tx, mut ws_rx) = ws.split();
    let (mut enc, mut dec) = cipher.split();
    let writer_slot = Arc::clone(&frame_slot);
    let writer_qos = Arc::clone(&video_qos);

    let writer_task = tokio::spawn(async move {
        let mut file_open = true;
        loop {
            tokio::select! {
                biased;
                maybe_ctrl = ctrl_rx.recv() => {
                    match maybe_ctrl {
                        Some(OutboundItem::Host(msg)) => {
                            let Ok(bytes) = enc.encrypt_msg(&msg) else { break; };
                            if ws_tx.send(Message::Binary(bytes)).await.is_err() {
                                break;
                            }
                        }
                        Some(OutboundItem::Pong(p)) => {
                            if ws_tx.send(Message::Pong(p)).await.is_err() {
                                break;
                            }
                        }
                        Some(OutboundItem::Close) | None => {
                            let _ = ws_tx.close().await;
                            break;
                        }
                    }
                }
                maybe_frame = writer_slot.recv() => {
                    match maybe_frame {
                        Some(frame_msg) => {
                            let frame_started = Instant::now();
                            let chunks = split_video_frame_for_relay(
                                frame_msg,
                                RELAY_VIDEO_CHUNK_BUDGET_BYTES,
                            );
                            let mut closed = false;
                            for chunk in chunks {
                                // Prioriza Pong, cursor y control entre lotes para evitar bloqueos y falsos timeouts.
                                while let Ok(ctrl_item) = ctrl_rx.try_recv() {
                                    match ctrl_item {
                                        OutboundItem::Host(msg) => {
                                            let Ok(bytes) = enc.encrypt_msg(&msg) else {
                                                closed = true;
                                                break;
                                            };
                                            if ws_tx.send(Message::Binary(bytes)).await.is_err() {
                                                closed = true;
                                                break;
                                            }
                                        }
                                        OutboundItem::Pong(p) => {
                                            if ws_tx.send(Message::Pong(p)).await.is_err() {
                                                closed = true;
                                                break;
                                            }
                                        }
                                        OutboundItem::Close => {
                                            let _ = ws_tx.close().await;
                                            closed = true;
                                            break;
                                        }
                                    }
                                }
                                if closed {
                                    break;
                                }
                                let Ok(bytes) = enc.encrypt_msg(&chunk) else {
                                    closed = true;
                                    break;
                                };
                                let started = Instant::now();
                                if ws_tx.send(Message::Binary(bytes)).await.is_err() {
                                    closed = true;
                                    break;
                                }
                                if started.elapsed() >= Duration::from_millis(120) {
                                    tokio::task::yield_now().await;
                                }
                            }
                            if closed {
                                break;
                            }
                            writer_qos.record_send_duration(frame_started.elapsed());
                        }
                        None => break,
                    }
                }
                maybe_file = file_rx.recv(), if file_open => {
                    match maybe_file {
                        Some(file_msg) => {
                            let Ok(bytes) = enc.encrypt_msg(&file_msg) else { break; };
                            if ws_tx.send(Message::Binary(bytes)).await.is_err() {
                                break;
                            }
                        }
                        None => {
                            file_open = false;
                        }
                    }
                }
            }
        }
    });

    let clip_watcher = Arc::new(Mutex::new(
        clipboard::ClipboardWatcher::with_max_text_bytes(clipboard::MAX_CLIPBOARD_TEXT_RELAY_BYTES),
    ));
    let clip_poll_busy = Arc::new(AtomicBool::new(false));
    let mut clip_ticker = tokio::time::interval(Duration::from_millis(300));
    clip_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut chat_out_rx = cfg.chat_hub.subscribe_outbound();
    let mut chat_out_open = client_version >= 9;
    let mut privilege_ticker = if client_version >= 6 && !is_system && !is_elevated {
        let mut t = tokio::time::interval(Duration::from_millis(500));
        t.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        t.tick().await;
        Some(t)
    } else {
        None
    };
    let mut idle_ticker = tokio::time::interval(Duration::from_secs(10));
    idle_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut last_client_activity = Instant::now();
    let mut file_mgr =
        crate::files::HostFileManager::with_chunk_size(randydesk_proto::FILE_CHUNK_SIZE);
    let mut input_block = crate::input_block::RemoteInputBlockGuard::new();

    let session_res: Result<()> = loop {
        tokio::select! {
            biased;
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Binary(data))) => {
                        last_client_activity = Instant::now();
                        match dec.decrypt_msg::<ClientMsg>(&data) {
                        Ok(ClientMsg::Input(ev)) => {
                            let geom = active_monitor.lock().map(|g| *g).unwrap_or(monitor);
                            input::inject_input(&ev, geom);
                        }
                        Ok(ClientMsg::UpdateSettings(new_settings)) => {
                            if let Ok(mut guard) = shared_settings.lock() {
                                if guard.codec != new_settings.codec {
                                    force_keyframe.store(true, Ordering::Relaxed);
                                }
                                *guard = new_settings;
                            }
                        }
                        Ok(ClientMsg::SetStreamScale(pct)) => {
                            let clamped = pct.clamp(50, 100);
                            if scale_percent.swap(clamped, Ordering::Relaxed) != clamped {
                                force_keyframe.store(true, Ordering::Relaxed);
                            }
                        }
                        Ok(ClientMsg::SelectMonitor(idx)) => {
                            requested_monitor.store(idx, Ordering::Relaxed);
                        }
                        Ok(ClientMsg::SetAudioEnabled(enabled)) => {
                            audio_enabled.store(enabled, Ordering::Relaxed);
                        }
                        Ok(ClientMsg::LockWorkStation) => {
                            let _ = crate::power::lock_workstation();
                        }
                        Ok(ClientMsg::SendSas) => {
                            let _ = crate::power::send_sas();
                        }
                        Ok(ClientMsg::RequestKeyframe) => {
                            force_keyframe.store(true, Ordering::Relaxed);
                        }
                        Ok(ClientMsg::ClipboardSet(text)) => {
                            let watcher = Arc::clone(&clip_watcher);
                            let _ = tokio::task::spawn_blocking(move || {
                                let mut guard = watcher.lock().unwrap_or_else(|e| e.into_inner());
                                clipboard::set_text(&text);
                                guard.mark_applied(&text);
                            })
                            .await;
                        }
                        Ok(ClientMsg::ClipboardGet) => {
                            let watcher = Arc::clone(&clip_watcher);
                            let text = tokio::task::spawn_blocking(move || {
                                let mut guard = watcher.lock().unwrap_or_else(|e| e.into_inner());
                                let text = clipboard::get_text();
                                if text.len() <= clipboard::MAX_CLIPBOARD_TEXT_RELAY_BYTES {
                                    guard.mark_applied(&text);
                                    Some(text)
                                } else {
                                    warn!(
                                        "Texto del portapapeles ({} B) excede el límite Relay ({} B); omitido en ClipboardGet",
                                        text.len(),
                                        clipboard::MAX_CLIPBOARD_TEXT_RELAY_BYTES
                                    );
                                    None
                                }
                            })
                            .await
                            .ok()
                            .flatten();
                            if let Some(text) = text {
                                let _ = ctrl_tx
                                    .try_send(OutboundItem::Host(HostMsg::ClipboardData(text)));
                            }
                        }
                        Ok(ClientMsg::ClipboardImage(payload)) => {
                            let watcher = Arc::clone(&clip_watcher);
                            let _ = tokio::task::spawn_blocking(move || {
                                let Some(raw) = clipboard::decode_clipboard_image(&payload) else {
                                    return;
                                };
                                let hash = clipboard::hash_image(raw.width, raw.height, &raw.rgba);
                                let mut guard = watcher.lock().unwrap_or_else(|e| e.into_inner());
                                if clipboard::set_image_rgba(raw.width, raw.height, &raw.rgba) {
                                    guard.mark_applied_image_hash(hash);
                                }
                            })
                            .await;
                        }
                        Ok(ClientMsg::ChatMessage {
                            sender,
                            text,
                            timestamp_unix,
                        }) => {
                            let _ = cfg
                                .chat_hub
                                .push_from_technician(sender, text, timestamp_unix);
                        }
                        Ok(ClientMsg::Ping(ts)) => {
                            let _ = ctrl_tx.try_send(OutboundItem::Host(HostMsg::Pong(ts)));
                        }
                        Ok(ClientMsg::Disconnect) => {
                            let _ = ctrl_tx.send(OutboundItem::Close).await;
                            break Ok(());
                        }
                        Ok(ClientMsg::P2pPunch { client_public_addr }) => {
                            if let (Some(sock), Ok(target)) = (
                                cfg.punch_socket.as_ref().map(Arc::clone),
                                client_public_addr.parse::<std::net::SocketAddr>(),
                            ) {
                                tokio::spawn(async move {
                                    for _ in 0..6 {
                                        let _ = sock.send_to(P2P_PUNCH_MAGIC, target);
                                        tokio::time::sleep(Duration::from_millis(20)).await;
                                    }
                                });
                            }
                        }
                        Ok(ClientMsg::SetBlockRemoteInput(blocked)) => {
                            input_block.set_enabled(blocked);
                        }
                        Ok(ClientMsg::RequestRemoteInstall) => {
                            let req_host_id = host_id.clone();
                            let req_password = cfg.password.clone();
                            let req_relay = Some(relay_url.clone());
                            tokio::task::spawn_blocking(move || {
                                if let Err(err) =
                                    crate::win_service::request_remote_install_elevated(
                                        &req_host_id,
                                        local_port,
                                        &req_password,
                                        req_relay.as_deref(),
                                    )
                                {
                                    warn!(
                                        "No se pudo solicitar instalación/elevación remota (Relay): {err:#}"
                                    );
                                }
                            });
                        }
                        Ok(other) => {
                            let geom = active_monitor.lock().map(|g| *g).unwrap_or(monitor);
                            if let Some(unhandled) = file_mgr
                                .handle_client_msg_async_with_monitor(other, &file_tx, Some(geom))
                                .await
                            {
                                warn!("Mensaje inesperado en sesión Relay: {unhandled:?}");
                            }
                        }
                        Err(err) => break Err(anyhow!("error descifrando mensaje cliente: {err}")),
                    }
                    }
                    Some(Ok(Message::Ping(p))) => {
                        last_client_activity = Instant::now();
                        let _ = ctrl_tx.try_send(OutboundItem::Pong(p));
                    }
                    Some(Ok(Message::Pong(_))) | Some(Ok(Message::Text(_))) => {
                        last_client_activity = Instant::now();
                    }
                    Some(Ok(Message::Close(_))) | None => break Ok(()),
                    Some(Err(err)) => break Err(anyhow!("error WS Relay host: {err}")),
                    _ => {}
                }
            }
            Some(aux_msg) = aux_rx.recv() => {
                let _ = ctrl_tx.try_send(OutboundItem::Host(aux_msg));
            }
            Some(audio_msg) = audio_rx.recv() => {
                let _ = ctrl_tx.try_send(OutboundItem::Host(audio_msg));
            }
            chat_res = chat_out_rx.recv(), if chat_out_open => {
                match chat_res {
                    Ok(entry) => {
                        let _ = ctrl_tx.try_send(OutboundItem::Host(HostMsg::ChatMessage {
                            sender: entry.sender,
                            text: entry.text,
                            timestamp_unix: entry.timestamp_unix,
                        }));
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                        warn!("Chat saliente Relay saturado ({skipped} mensajes omitidos)");
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                        chat_out_open = false;
                    }
                }
            }
            _ = clip_ticker.tick() => {
                if !clip_poll_busy.swap(true, Ordering::AcqRel) {
                    let needs_poll = clip_watcher
                        .try_lock()
                        .map(|w| w.has_pending_seq_change())
                        .unwrap_or(false);
                    if !needs_poll {
                        clip_poll_busy.store(false, Ordering::Release);
                    } else {
                        let watcher = Arc::clone(&clip_watcher);
                        let busy = Arc::clone(&clip_poll_busy);
                        let tx = ctrl_tx.clone();
                        let allow_images = client_version >= 9;
                        tokio::task::spawn_blocking(move || {
                            let _reset_busy = ResetBoolGuard(busy);
                            let change = {
                                let mut guard = watcher.lock().unwrap_or_else(|e| e.into_inner());
                                guard.poll_change_rich(false)
                            };
                            match change {
                                Some(ClipboardChange::Text(text))
                                    if text.len() <= clipboard::MAX_CLIPBOARD_TEXT_RELAY_BYTES =>
                                {
                                    let _ = tx.try_send(OutboundItem::Host(HostMsg::ClipboardData(text)));
                                }
                                Some(ClipboardChange::Image(raw)) if allow_images => {
                                    if let Some(payload) = clipboard::encode_clipboard_image(
                                        &raw,
                                        clipboard::MAX_CLIPBOARD_IMAGE_RELAY_BYTES,
                                    ) {
                                        let _ = tx.try_send(OutboundItem::Host(HostMsg::ClipboardImage(payload)));
                                    }
                                }
                                _ => {}
                            }
                        });
                    }
                }
            }
            _ = async {
                if let Some(t) = privilege_ticker.as_mut() {
                    t.tick().await;
                }
            }, if privilege_ticker.is_some() => {
                let uipi_blocked = input::is_uipi_currently_blocked();
                if uipi_blocked != last_uipi_blocked
                    && ctrl_tx
                        .try_send(OutboundItem::Host(HostMsg::PrivilegeState {
                            is_system,
                            is_elevated,
                            uipi_blocked,
                        }))
                        .is_ok()
                {
                    last_uipi_blocked = uipi_blocked;
                }
            }
            _ = idle_ticker.tick() => {
                if last_client_activity.elapsed() >= BRIDGE_IDLE_CLIENT_TIMEOUT {
                    warn!(
                        "Cliente Relay sin actividad por {}s; cerrando sesión puente",
                        BRIDGE_IDLE_CLIENT_TIMEOUT.as_secs()
                    );
                    let _ = ctrl_tx.send(OutboundItem::Close).await;
                    break Ok(());
                }
            }
        }
    };

    stop_capture.store(true, Ordering::Relaxed);
    frame_slot.close();
    writer_task.abort();
    let _ = capture_thread.join();
    if let Some(t) = audio_thread {
        let _ = t.join();
    }
    session_res
}

async fn read_binary_32<S>(ws: &mut S) -> Result<[u8; 32]>
where
    S: StreamExt<Item = std::result::Result<Message, tokio_tungstenite::tungstenite::Error>> + Unpin,
{
    while let Some(item) = ws.next().await {
        match item? {
            Message::Binary(bytes) if bytes.len() == 32 => {
                let mut out = [0u8; 32];
                out.copy_from_slice(&bytes);
                return Ok(out);
            }
            Message::Binary(bytes) => {
                return Err(anyhow!("clave pública X25519 inválida ({} bytes)", bytes.len()));
            }
            Message::Close(_) => return Err(anyhow!("puente cerrado durante handshake E2E")),
            _ => {}
        }
    }
    Err(anyhow!("fin de stream durante handshake E2E"))
}

async fn send_e2e<S>(ws: &mut S, cipher: &mut E2eCipher, msg: &HostMsg) -> Result<()>
where
    S: SinkExt<Message, Error = tokio_tungstenite::tungstenite::Error> + Unpin,
{
    let encrypted = cipher.encrypt_msg(msg)?;
    ws.send(Message::Binary(encrypted)).await?;
    Ok(())
}

async fn recv_e2e(
    ws: &mut (impl StreamExt<Item = std::result::Result<Message, tokio_tungstenite::tungstenite::Error>>
              + Unpin),
    cipher: &mut E2eCipher,
) -> Result<ClientMsg> {
    while let Some(item) = ws.next().await {
        match item? {
            Message::Binary(bytes) => return Ok(cipher.decrypt_msg::<ClientMsg>(&bytes)?),
            Message::Close(_) => return Err(anyhow!("sesión Relay cerrada por el par")),
            _ => {}
        }
    }
    Err(anyhow!("fin de stream Relay"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_valid_claim_token_validates_64_hex_chars() {
        let valid_upper = "A".repeat(64);
        assert_eq!(parse_valid_claim_token(&format!("  {valid_upper}\n")), Some("a".repeat(64)));
        assert_eq!(parse_valid_claim_token(&"a".repeat(63)), None);
        assert_eq!(parse_valid_claim_token(&"z".repeat(64)), None);
        assert_eq!(parse_valid_claim_token(""), None);
    }

    #[test]
    fn next_backoff_grows_exponentially_and_caps_at_8s() {
        assert_eq!(next_backoff_ms(1, 0), 1_000);
        assert_eq!(next_backoff_ms(2, 0), 2_000);
        assert_eq!(next_backoff_ms(3, 0), 4_000);
        assert_eq!(next_backoff_ms(4, 0), 8_000);
        assert_eq!(next_backoff_ms(10, 250), 8_250);
    }

    #[test]
    fn split_video_frame_for_relay_chunks_large_lz4_and_preserves_all_tiles() {
        use randydesk_proto::{CodecKind, EncodedTile};

        let tiles: Vec<EncodedTile> = (0u32..10)
            .map(|i| EncodedTile {
                x: i * 128,
                y: 0,
                width: 128,
                height: 128,
                codec: CodecKind::Lz4Rgba,
                data: vec![i as u8; 64 * 1024],
            })
            .collect();
        let frame = HostMsg::VideoFrame {
            frame_id: 42,
            width: 1920,
            height: 1080,
            full_refresh: true,
            tiles,
        };

        let chunks = split_video_frame_for_relay(frame, 150 * 1024);
        assert!(chunks.len() >= 4, "debe dividir en múltiples lotes <= 150 KiB");

        let mut total_tiles = 0usize;
        for (idx, chunk) in chunks.iter().enumerate() {
            let HostMsg::VideoFrame {
                frame_id,
                full_refresh,
                tiles,
                ..
            } = chunk
            else {
                panic!("se esperaba VideoFrame");
            };
            assert_eq!(*frame_id, 42);
            assert_eq!(*full_refresh, idx == 0);
            assert!(!tiles.is_empty());
            total_tiles += tiles.len();
        }
        assert_eq!(total_tiles, 10);

        // Un frame H.264 de 1 solo tile nunca se fragmenta aunque supere el presupuesto.
        let h264_frame = HostMsg::VideoFrame {
            frame_id: 43,
            width: 1920,
            height: 1080,
            full_refresh: true,
            tiles: vec![EncodedTile {
                x: 0,
                y: 0,
                width: 1920,
                height: 1080,
                codec: CodecKind::H264,
                data: vec![0xAA; 400 * 1024],
            }],
        };
        assert_eq!(
            split_video_frame_for_relay(h264_frame, 150 * 1024).len(),
            1
        );
    }

    #[test]
    fn active_relay_url_guard_ignores_stale_drop_on_overlap() {
        let guard_old = ActiveRelayUrlGuard::enter("wss://relay-old.example.com".to_string());
        assert_eq!(
            active_relay_url().as_deref(),
            Some("wss://relay-old.example.com")
        );

        let guard_new = ActiveRelayUrlGuard::enter("wss://relay-new.example.com".to_string());
        assert_eq!(
            active_relay_url().as_deref(),
            Some("wss://relay-new.example.com")
        );

        // Soltar la guardia antigua tras iniciar una nueva no debe limpiar la URL activa.
        drop(guard_old);
        assert_eq!(
            active_relay_url().as_deref(),
            Some("wss://relay-new.example.com")
        );

        drop(guard_new);
        assert_eq!(active_relay_url(), None);
    }
}
