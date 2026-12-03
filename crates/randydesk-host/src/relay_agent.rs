//! Agente saliente hacia el servidor Relay con cifrado E2E (X25519 + ChaCha20) y WebSocket `TCP_NODELAY`.

use crate::clipboard;
use crate::input;
use crate::session::{
    global_auth_limiter, initial_monitor_dimensions, spawn_capture_worker, ActiveClientGuard,
    HostServerConfig, LatestFrameSlot, MAX_CONCURRENT_SESSIONS,
};
use anyhow::{anyhow, Context, Result};
use futures_util::{SinkExt, StreamExt};
use randydesk_proto::{
    generate_host_id, generate_nonce, parse_numeric_id, verify_proof, ClientMsg, E2eCipher,
    E2eKeypair, HostMsg, MIN_PROTOCOL_VERSION, P2P_PUNCH_MAGIC, PROTOCOL_VERSION,
};
use std::fs;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use tracing::{info, warn};
use url::Url;

const HOST_CLAIM_TOKEN_HEADER: &str = "X-RandyDesk-Host-Token";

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
pub async fn run_relay_loop(
    relay_url: String,
    host_id: String,
    cfg: HostServerConfig,
    relay_connected: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
) {
    let base = relay_url.trim_end_matches('/').to_string();
    let claim_token = load_or_create_host_claim_token();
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

        match tokio_tungstenite::connect_async_with_config(ws_req, None, true).await {
            Ok((mut ws, _)) => {
                relay_connected.store(true, Ordering::Relaxed);
                info!("Host registrado en Relay {base} con ID {host_id}");
                let mut ping_ticker = tokio::time::interval(Duration::from_secs(20));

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
                                    if let Some(session_id) = txt.strip_prefix("PAIR:") {
                                        let bridge_url = format!("{base}/ws/bridge/{session_id}");
                                        let cfg_clone = cfg.clone();
                                        tokio::spawn(async move {
                                            if let Err(err) = handle_relay_bridge_session(bridge_url, cfg_clone).await {
                                                warn!("Sesión Relay finalizada con error: {err:#}");
                                            }
                                        });
                                    }
                                }
                                Some(Ok(Message::Ping(p))) => {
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
                            if ws.send(Message::Ping(vec![])).await.is_err() {
                                break;
                            }
                        }
                    }
                }
                relay_connected.store(false, Ordering::Relaxed);
            }
            Err(err) => {
                relay_connected.store(false, Ordering::Relaxed);
                warn!("No se pudo conectar al Relay {base}: {err}");
            }
        }

        for _ in 0..30 {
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

async fn handle_relay_bridge_session(bridge_url: String, cfg: HostServerConfig) -> Result<()> {
    let (mut ws, _) = tokio_tungstenite::connect_async_with_config(&bridge_url, None, true)
        .await
        .with_context(|| format!("error abriendo puente Relay {bridge_url}"))?;

    // 1. Handshake E2E X25519
    let (secret, my_pub) = E2eKeypair::generate();
    ws.send(Message::Binary(my_pub.to_vec())).await?;
    let peer_pub = read_binary_32(&mut ws).await?;
    let mut cipher = E2eCipher::from_handshake(secret, peer_pub, false);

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

    // 3. Hello cifrado
    let client_version = match recv_e2e(&mut ws, &mut cipher).await? {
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

    match recv_e2e(&mut ws, &mut cipher).await? {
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

    let writer_task = tokio::spawn(async move {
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
                            let Ok(bytes) = enc.encrypt_msg(&frame_msg) else { break; };
                            let started = Instant::now();
                            if ws_tx.send(Message::Binary(bytes)).await.is_err() {
                                break;
                            }
                            if started.elapsed() >= Duration::from_millis(180) {
                                tokio::task::yield_now().await;
                            }
                        }
                        None => break,
                    }
                }
            }
        }
    });

    let mut clip_watcher = clipboard::ClipboardWatcher::new();
    let mut clip_ticker = tokio::time::interval(Duration::from_millis(350));
    clip_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut file_mgr = crate::files::HostFileManager::new();

    let session_res: Result<()> = loop {
        tokio::select! {
            biased;
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Binary(data))) => match dec.decrypt_msg::<ClientMsg>(&data) {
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
                            clipboard::set_text(&text);
                            clip_watcher.mark_applied(&text);
                        }
                        Ok(ClientMsg::ClipboardGet) => {
                            let text = clipboard::get_text();
                            clip_watcher.mark_applied(&text);
                            let _ = ctrl_tx.try_send(OutboundItem::Host(HostMsg::ClipboardData(text)));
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
                        Ok(other) => {
                            if let Some(unhandled) = file_mgr.handle_client_msg(other, &file_tx) {
                                warn!("Mensaje inesperado en sesión Relay: {unhandled:?}");
                            }
                        }
                        Err(err) => break Err(anyhow!("error descifrando mensaje cliente: {err}")),
                    },
                    Some(Ok(Message::Ping(p))) => {
                        let _ = ctrl_tx.try_send(OutboundItem::Pong(p));
                    }
                    Some(Ok(Message::Close(_))) | None => break Ok(()),
                    Some(Err(err)) => break Err(anyhow!("error WS Relay host: {err}")),
                    _ => {}
                }
            }
            Some(aux_msg) = aux_rx.recv() => {
                let _ = ctrl_tx.try_send(OutboundItem::Host(aux_msg));
            }
            Some(file_msg) = file_rx.recv() => {
                if ctrl_tx.send(OutboundItem::Host(file_msg)).await.is_err() {
                    break Ok(());
                }
            }
            Some(audio_msg) = audio_rx.recv() => {
                let _ = ctrl_tx.try_send(OutboundItem::Host(audio_msg));
            }
            _ = clip_ticker.tick() => {
                if let Some(text) = clip_watcher.poll_changed() {
                    let _ = ctrl_tx.try_send(OutboundItem::Host(HostMsg::ClipboardData(text)));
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
}
