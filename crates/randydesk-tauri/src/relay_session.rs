//! Sesión remota a través del servidor Relay E2E (X25519 + ChaCha20-Poly1305) con promoción LAN/P2P.

use crate::audio::AudioPlayer;
use crate::decoder::FrameDecoder;
use crate::file_transfer::SessionFileBridge;
use crate::session::{
    cursor_kind_to_css, discover_client_stun, handle_video_frame, is_clipboard_text_within_limit,
    legacy_lock_release_for_version, lock_key_input_for_version, lock_states_input_if_supported,
    probe_direct_quic, punch_and_connect_quic, record_recent_host, sanitize_upload_remote_dir,
    spawn_clipboard_tasks, ConnectRequest, IncomingClipboard, SessionClipboardCaps,
    SessionClipboardSync, SessionCmd, SessionExit, SharedLockStates, SharedSessionState,
};
use anyhow::{anyhow, Context, Result};
use futures_util::{SinkExt, StreamExt};
use randydesk_host::clipboard::{MAX_CLIPBOARD_IMAGE_RELAY_BYTES, MAX_CLIPBOARD_TEXT_RELAY_BYTES};
use randydesk_host::input::read_local_lock_states;
use randydesk_proto::{
    compute_proof, is_private_or_cgnat, ClientMsg, E2eCipher, E2eKeypair, HostMsg, InputEvent,
    MIN_PROTOCOL_VERSION, PROTOCOL_VERSION,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::ipc::{Channel, InvokeResponseBody};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use tracing::{info, warn};
use url::Url;

const ACCESS_KEY_HEADER: &str = "X-RandyDesk-Access-Key";
const RELAY_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const RELAY_READY_TIMEOUT: Duration = Duration::from_secs(12);
const RELAY_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
const RELAY_SESSION_IDLE_TIMEOUT: Duration = Duration::from_secs(25);

enum OutboundClientItem {
    Client(ClientMsg),
    Pong(Vec<u8>),
    Ping,
    Close,
}

/// Conecta con un host remoto identificado por `target_id` vía `relay_url` usando X25519 + ChaCha20.
#[allow(clippy::too_many_arguments)]
pub async fn run_relay_session(
    relay_url: &str,
    target_id: &str,
    req: &mut ConnectRequest,
    cmd_tx_weak: mpsc::WeakSender<SessionCmd>,
    cmd_rx: &mut mpsc::Receiver<SessionCmd>,
    shared: &Arc<Mutex<SharedSessionState>>,
    on_frame: &Channel<InvokeResponseBody>,
    session_start: Instant,
    audio_player: &AudioPlayer,
    h264_passthrough: &Arc<AtomicBool>,
    last_synced_locks: &SharedLockStates,
    clipboard: &Arc<SessionClipboardSync>,
    allow_direct_probe: bool,
) -> Result<SessionExit> {
    let base = relay_url.trim_end_matches('/');
    let ws_endpoint = format!("{base}/ws/client/{target_id}");
    Url::parse(&ws_endpoint).with_context(|| format!("URL de Relay inválida: {ws_endpoint}"))?;

    let mut ws_req = ws_endpoint
        .clone()
        .into_client_request()
        .with_context(|| format!("solicitud WebSocket inválida: {ws_endpoint}"))?;
    if let Some(key) = req
        .access_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty())
    {
        if let Ok(val) = HeaderValue::from_str(key) {
            ws_req.headers_mut().insert(ACCESS_KEY_HEADER, val);
        }
    }

    let (mut ws, _) = tokio::time::timeout(
        RELAY_CONNECT_TIMEOUT,
        tokio_tungstenite::connect_async_with_config(ws_req, None, true),
    )
    .await
    .map_err(|_| anyhow!("tiempo de espera agotado conectando al servidor Relay ({base})"))?
    .with_context(|| format!("no se pudo conectar al servidor Relay ({base})"))?;

    let ready_res = tokio::time::timeout(RELAY_READY_TIMEOUT, async {
        loop {
            match ws.next().await {
                Some(Ok(Message::Text(txt))) if txt == "READY" => return Ok(None),
                Some(Ok(Message::Text(txt))) if txt.starts_with("ERR:") => {
                    let reason = txt.trim_start_matches("ERR:").trim().to_string();
                    return Ok(Some(SessionExit::AuthFailed(reason)));
                }
                Some(Ok(Message::Ping(p))) => {
                    ws.send(Message::Pong(p)).await?;
                }
                Some(Ok(Message::Close(_))) | None => {
                    return Err(anyhow!(
                        "el servidor Relay cerró la conexión antes de emparejar"
                    ));
                }
                Some(Err(err)) => return Err(anyhow!("error esperando puente Relay: {err}")),
                _ => {}
            }
        }
    })
    .await
    .map_err(|_| anyhow!("el equipo destino tardó demasiado en responder al puente Relay"))??;
    if let Some(early_exit) = ready_res {
        return Ok(early_exit);
    }

    // Intercambio X25519 simultáneo: enviamos nuestra clave pública antes de leer la del host (-1 RTT).
    let (secret, my_pub) = E2eKeypair::generate();
    ws.send(Message::Binary(my_pub.to_vec())).await?;
    let peer_pub = tokio::time::timeout(RELAY_HANDSHAKE_TIMEOUT, read_binary_32(&mut ws))
        .await
        .map_err(|_| anyhow!("timeout esperando clave pública E2E del equipo remoto"))??;
    let mut cipher = E2eCipher::try_from_handshake(secret, peer_pub, true)
        .context("handshake E2E rechazado: clave pública remota inválida")?;

    send_e2e(
        &mut ws,
        &mut cipher,
        &ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        },
    )
    .await?;

    let (host_version, host_name, width, height, nonce) = match tokio::time::timeout(
        RELAY_HANDSHAKE_TIMEOUT,
        recv_e2e(&mut ws, &mut cipher),
    )
    .await
    .map_err(|_| anyhow!("timeout esperando AuthChallenge del equipo remoto"))??
    {
        HostMsg::AuthChallenge {
            version,
            nonce,
            host_name,
            width,
            height,
        } => {
            if !(MIN_PROTOCOL_VERSION..=PROTOCOL_VERSION).contains(&version) {
                return Ok(SessionExit::AuthFailed(format!(
                    "Versión incompatible del equipo remoto: {version}"
                )));
            }
            (version, host_name, width, height, nonce)
        }
        other => return Err(anyhow!("respuesta inesperada al Hello E2E: {other:?}")),
    };

    let proof = compute_proof(&nonce, &req.password);
    send_e2e(&mut ws, &mut cipher, &ClientMsg::AuthResponse { proof }).await?;

    match tokio::time::timeout(RELAY_HANDSHAKE_TIMEOUT, recv_e2e(&mut ws, &mut cipher))
        .await
        .map_err(|_| anyhow!("timeout esperando confirmación de acceso del equipo remoto"))??
    {
        HostMsg::AuthResult { ok: true, .. } => {}
        HostMsg::AuthResult {
            ok: false, reason, ..
        } => {
            return Ok(SessionExit::AuthFailed(
                reason.unwrap_or_else(|| "Contraseña o PIN incorrecto".to_string()),
            ));
        }
        other => return Err(anyhow!("respuesta inesperada a AuthResponse E2E: {other:?}")),
    }

    send_e2e(&mut ws, &mut cipher, &ClientMsg::UpdateSettings(req.settings)).await?;
    let initial_scale = req.stream_scale.clamp(50, 100);
    if initial_scale != 100 {
        send_e2e(
            &mut ws,
            &mut cipher,
            &ClientMsg::SetStreamScale(initial_scale),
        )
        .await?;
    }
    if req.monitor_index != 0 {
        send_e2e(
            &mut ws,
            &mut cipher,
            &ClientMsg::SelectMonitor(req.monitor_index),
        )
        .await?;
    }
    if !req.audio_enabled {
        send_e2e(&mut ws, &mut cipher, &ClientMsg::SetAudioEnabled(false)).await?;
    }
    if req.block_remote_input {
        send_e2e(&mut ws, &mut cipher, &ClientMsg::SetBlockRemoteInput(true)).await?;
    }
    if host_version >= 9 {
        let (caps_lock, num_lock, scroll_lock) = read_local_lock_states();
        if let Ok(mut last) = last_synced_locks.lock() {
            *last = Some((caps_lock, num_lock, scroll_lock));
        }
        send_e2e(
            &mut ws,
            &mut cipher,
            &ClientMsg::Input(InputEvent::LockStates {
                caps_lock,
                num_lock,
                scroll_lock,
            }),
        )
        .await?;
    }

    record_recent_host(
        &req.original_address,
        &host_name,
        None,
        req.settings,
    );

    if let Ok(mut guard) = shared.lock() {
        guard.status = "connected".to_string();
        guard.host_name = host_name;
        guard.error = None;
        guard.width = width;
        guard.height = height;
        guard.host_version = host_version;
        guard.max_clipboard_text_bytes = MAX_CLIPBOARD_TEXT_RELAY_BYTES;
        guard.max_clipboard_image_bytes = MAX_CLIPBOARD_IMAGE_RELAY_BYTES;
        guard.peer_supports_chat = host_version >= 9;
        guard.transport = "Relay E2E".to_string();
    }
    info!("Sesión Relay E2E autenticada con ID {target_id}");

    let (clip_in_tx, _clip_tasks) = spawn_clipboard_tasks(
        Arc::clone(clipboard),
        cmd_tx_weak,
        SessionClipboardCaps {
            host_version,
            max_text_bytes: MAX_CLIPBOARD_TEXT_RELAY_BYTES,
            max_image_bytes: MAX_CLIPBOARD_IMAGE_RELAY_BYTES,
        },
    );

    let mut frame_decoder = FrameDecoder::new();
    let tracker = shared
        .lock()
        .map(|g| g.transfer_tracker.clone())
        .unwrap_or_default();
    let mut files = SessionFileBridge::with_tracker(tracker);
    let (xfer_tx, mut xfer_rx) = mpsc::channel::<ClientMsg>(32);
    let (direct_tx, mut direct_rx) = mpsc::channel::<(String, Option<quinn::Endpoint>)>(1);
    let mut direct_probe_started = !allow_direct_probe;

    let (mut ws_tx, mut ws_rx) = ws.split();
    let (mut enc, mut dec) = cipher.split();
    let (out_tx, mut out_rx) = mpsc::channel::<OutboundClientItem>(256);

    let writer_task = tokio::spawn(async move {
        while let Some(item) = out_rx.recv().await {
            match item {
                OutboundClientItem::Client(msg) => {
                    let Ok(bytes) = enc.encrypt_msg(&msg) else {
                        break;
                    };
                    if ws_tx.send(Message::Binary(bytes)).await.is_err() {
                        break;
                    }
                }
                OutboundClientItem::Pong(p) => {
                    if ws_tx.send(Message::Pong(p)).await.is_err() {
                        break;
                    }
                }
                OutboundClientItem::Ping => {
                    if ws_tx.send(Message::Text("PING".to_string())).await.is_err() {
                        break;
                    }
                }
                OutboundClientItem::Close => {
                    let _ = ws_tx.close().await;
                    break;
                }
            }
        }
    });

    let mut ping_ticker = tokio::time::interval(Duration::from_secs(2));
    ping_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut ws_ping_ticker = tokio::time::interval(Duration::from_secs(15));
    ws_ping_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    ws_ping_ticker.tick().await;
    let mut last_host_activity = Instant::now();
    let mut stat_window_start = Instant::now();
    let mut frames_in_window: u32 = 0;
    let mut last_counted_frame_id: Option<u64> = None;

    let session_res: Result<SessionExit> = loop {
        tokio::select! {
            biased;
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(SessionCmd::Input(ev)) => {
                        if out_tx.send(OutboundClientItem::Client(ClientMsg::Input(ev))).await.is_err() {
                            break Err(anyhow!("canal de envío Relay cerrado"));
                        }
                    }
                    Some(SessionCmd::SyncLockStates {
                        caps_lock,
                        num_lock,
                        scroll_lock,
                    }) => {
                        if let Some(ev) = lock_states_input_if_supported(
                            host_version,
                            caps_lock,
                            num_lock,
                            scroll_lock,
                        ) {
                            if out_tx
                                .send(OutboundClientItem::Client(ClientMsg::Input(ev)))
                                .await
                                .is_err()
                            {
                                break Err(anyhow!("canal de envío Relay cerrado"));
                            }
                        }
                    }
                    Some(SessionCmd::SyncLockKey {
                        caps_lock,
                        num_lock,
                        scroll_lock,
                        fallback_key,
                    }) => {
                        if let Some(ev) = lock_key_input_for_version(
                            host_version,
                            caps_lock,
                            num_lock,
                            scroll_lock,
                            fallback_key,
                        ) {
                            if out_tx
                                .send(OutboundClientItem::Client(ClientMsg::Input(ev)))
                                .await
                                .is_err()
                            {
                                break Err(anyhow!("canal de envío Relay cerrado"));
                            }
                        }
                    }
                    Some(SessionCmd::ReleaseLegacyLockKey(ev)) => {
                        if let Some(ev) = legacy_lock_release_for_version(host_version, ev) {
                            if out_tx
                                .send(OutboundClientItem::Client(ClientMsg::Input(ev)))
                                .await
                                .is_err()
                            {
                                break Err(anyhow!("canal de envío Relay cerrado"));
                            }
                        }
                    }
                    Some(SessionCmd::UpdateSettings(settings)) => {
                        req.settings = settings;
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::UpdateSettings(settings))).await;
                    }
                    Some(SessionCmd::SetStreamScale(scale)) => {
                        let clamped = scale.clamp(50, 100);
                        req.stream_scale = clamped;
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::SetStreamScale(clamped))).await;
                    }
                    Some(SessionCmd::SelectMonitor(idx)) => {
                        req.monitor_index = idx;
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::SelectMonitor(idx))).await;
                    }
                    Some(SessionCmd::SetAudioEnabled(enabled)) => {
                        req.audio_enabled = enabled;
                        audio_player.set_muted(!enabled);
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::SetAudioEnabled(enabled))).await;
                    }
                    Some(SessionCmd::SetH264Passthrough(enabled)) => {
                        req.h264_passthrough = enabled;
                        h264_passthrough.store(enabled, Ordering::Relaxed);
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::RequestKeyframe)).await;
                    }
                    Some(SessionCmd::SetBlockRemoteInput(blocked)) => {
                        req.block_remote_input = blocked;
                        let _ = out_tx
                            .send(OutboundClientItem::Client(ClientMsg::SetBlockRemoteInput(
                                blocked,
                            )))
                            .await;
                    }
                    Some(SessionCmd::LockWorkStation) => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::LockWorkStation)).await;
                    }
                    Some(SessionCmd::SendSas) => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::SendSas)).await;
                    }
                    Some(SessionCmd::RequestKeyframe) => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::RequestKeyframe)).await;
                    }
                    Some(SessionCmd::RequestRemoteInstall) => {
                        let _ = out_tx
                            .send(OutboundClientItem::Client(ClientMsg::RequestRemoteInstall))
                            .await;
                    }
                    Some(SessionCmd::ClipboardSet(text)) => {
                        if is_clipboard_text_within_limit(&text, MAX_CLIPBOARD_TEXT_RELAY_BYTES) {
                            let _ = out_tx
                                .send(OutboundClientItem::Client(ClientMsg::ClipboardSet(text)))
                                .await;
                        } else {
                            warn!(
                                "Texto de portapapeles excede techo Relay ({} bytes); omitido",
                                text.len()
                            );
                        }
                    }
                    Some(SessionCmd::ClipboardImage(payload)) => {
                        if host_version >= 9 {
                            if payload.data.len() <= MAX_CLIPBOARD_IMAGE_RELAY_BYTES {
                                let _ = out_tx
                                    .send(OutboundClientItem::Client(ClientMsg::ClipboardImage(
                                        payload,
                                    )))
                                    .await;
                            } else {
                                warn!(
                                    "Imagen de portapapeles excede techo Relay ({} bytes); omitida",
                                    payload.data.len()
                                );
                            }
                        }
                    }
                    Some(SessionCmd::ClipboardGet) => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::ClipboardGet)).await;
                    }
                    Some(SessionCmd::SendChat {
                        sender,
                        text,
                        timestamp_unix,
                    }) => {
                        if host_version >= 9 {
                            let _ = out_tx
                                .send(OutboundClientItem::Client(ClientMsg::ChatMessage {
                                    sender: sender.clone(),
                                    text: text.clone(),
                                    timestamp_unix,
                                }))
                                .await;
                            if let Ok(mut guard) = shared.lock() {
                                guard.push_chat_message(true, sender, text, timestamp_unix);
                            }
                        }
                    }
                    Some(SessionCmd::ListFiles { path, reply }) => {
                        let msg = files.begin_list(path, reply);
                        let _ = out_tx.send(OutboundClientItem::Client(msg)).await;
                    }
                    Some(SessionCmd::DownloadFile { remote_path, local_dir, reply }) => {
                        let msg = files.begin_download(remote_path, local_dir, reply);
                        let _ = out_tx.send(OutboundClientItem::Client(msg)).await;
                    }
                    Some(SessionCmd::UploadFile { local_path, mut remote_dir, reply }) => {
                        sanitize_upload_remote_dir(&mut remote_dir, host_version);
                        files.begin_upload(local_path, remote_dir, xfer_tx.clone(), reply);
                    }
                    Some(SessionCmd::CancelFileTransfer(transfer_id)) => {
                        if let Some(cancel_msg) = files.cancel_transfer(transfer_id) {
                            let _ = out_tx
                                .send(OutboundClientItem::Client(cancel_msg))
                                .await;
                        }
                    }
                    Some(SessionCmd::Disconnect) | None => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::Disconnect)).await;
                        let _ = out_tx.send(OutboundClientItem::Close).await;
                        break Ok(SessionExit::UserRequested);
                    }
                }
            }
            Some(fmsg) = xfer_rx.recv() => {
                let _ = out_tx.send(OutboundClientItem::Client(fmsg)).await;
            }
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Binary(data))) => {
                        last_host_activity = Instant::now();
                        let msg: HostMsg = dec.decrypt_msg(&data)?;
                        match msg {
                            HostMsg::Pong(sent_ms) => {
                                let now_ms = session_start.elapsed().as_millis() as u64;
                                let rtt = now_ms.saturating_sub(sent_ms);
                                if let Ok(mut guard) = shared.lock() {
                                    guard.rtt_ms = Some(rtt);
                                }
                            }
                            HostMsg::ClipboardData(text) => {
                                let _ = clip_in_tx.try_send(IncomingClipboard::Text(text));
                            }
                            HostMsg::ClipboardImage(payload) => {
                                let _ = clip_in_tx.try_send(IncomingClipboard::Image(payload));
                            }
                            HostMsg::ChatMessage {
                                sender,
                                text,
                                timestamp_unix,
                            } => {
                                if let Ok(mut guard) = shared.lock() {
                                    guard.push_chat_message(false, sender, text, timestamp_unix);
                                }
                            }
                            HostMsg::MonitorList { monitors, active_index } => {
                                if let Ok(mut guard) = shared.lock() {
                                    guard.monitors = monitors;
                                    guard.active_monitor = active_index;
                                }
                            }
                            HostMsg::CursorShape(kind) => {
                                if let Ok(mut guard) = shared.lock() {
                                    guard.cursor = cursor_kind_to_css(kind).to_string();
                                }
                            }
                            HostMsg::AudioData(frame) => {
                                audio_player.push_frame(&frame);
                            }
                            HostMsg::PrivilegeState {
                                is_system,
                                is_elevated,
                                uipi_blocked,
                            } => {
                                if let Ok(mut guard) = shared.lock() {
                                    guard.remote_is_system = Some(is_system);
                                    guard.remote_is_elevated = Some(is_elevated);
                                    guard.remote_uipi_blocked = uipi_blocked;
                                }
                            }
                            HostMsg::DirectEndpoints(candidates)
                                if !direct_probe_started && !candidates.is_empty() =>
                            {
                                direct_probe_started = true;
                                let tx_probe = direct_tx.clone();
                                let expected_fp = req.expected_fingerprint.clone();
                                let out_for_punch = out_tx.clone();
                                tokio::spawn(async move {
                                    let mut local_candidates = Vec::new();
                                    let mut wan_candidates = Vec::new();
                                    for c in candidates {
                                        if let Ok(sa) = c.parse::<std::net::SocketAddr>() {
                                            if sa.ip().is_loopback() {
                                                continue;
                                            }
                                            if is_private_or_cgnat(sa.ip()) {
                                                local_candidates.push(c);
                                            } else {
                                                wan_candidates.push(c);
                                            }
                                        }
                                    }

                                    // Ejecutamos sondeo LAN/Tailscale y descubrimiento STUN en paralelo para no perder 1.4s en WAN.
                                    let lan_fut = async {
                                        if local_candidates.is_empty() {
                                            None
                                        } else {
                                            probe_direct_quic(&local_candidates, expected_fp.clone())
                                                .await
                                        }
                                    };
                                    let stun_fut = async {
                                        if wan_candidates.is_empty() {
                                            None
                                        } else {
                                            discover_client_stun().await
                                        }
                                    };
                                    let (lan_winner, stun_result) = tokio::join!(lan_fut, stun_fut);

                                    if let Some(addr) = lan_winner {
                                        let _ = tx_probe.send((addr, None)).await;
                                        return;
                                    }

                                    if let Some((sock, client_pub)) = stun_result {
                                        let _ = out_for_punch
                                            .send(OutboundClientItem::Client(
                                                ClientMsg::P2pPunch {
                                                    client_public_addr: client_pub.to_string(),
                                                },
                                            ))
                                            .await;
                                        tokio::time::sleep(Duration::from_millis(50)).await;
                                        if let Some((addr, ep)) = punch_and_connect_quic(
                                            sock,
                                            &wan_candidates,
                                            expected_fp,
                                        )
                                        .await
                                        {
                                            let _ = tx_probe.send((addr, Some(ep))).await;
                                        }
                                    }
                                });
                            }
                            video @ HostMsg::VideoFrame { .. } => {
                                handle_video_frame(
                                    &video,
                                    &mut frame_decoder,
                                    h264_passthrough,
                                    shared,
                                    on_frame,
                                    &req.original_address,
                                    session_start,
                                    &mut frames_in_window,
                                    &mut stat_window_start,
                                    &mut last_counted_frame_id,
                                )?;
                            }
                            other => {
                                files.handle_host_msg_async(other).await;
                            }
                        }
                    }
                    Some(Ok(Message::Ping(p))) => {
                        let _ = out_tx.try_send(OutboundClientItem::Pong(p));
                    }
                    Some(Ok(Message::Pong(_))) | Some(Ok(Message::Text(_))) => {}
                    Some(Ok(Message::Close(_))) | None => {
                        break Err(anyhow!("sesión cerrada por el equipo remoto o Relay"));
                    }
                    Some(Err(err)) => break Err(anyhow!("error WS Relay cliente: {err}")),
                    _ => {}
                }
            }
            Some((direct_addr, prebound_ep)) = direct_rx.recv() => {
                let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::Disconnect)).await;
                let _ = out_tx.send(OutboundClientItem::Close).await;
                break Ok(SessionExit::SwitchToDirect {
                    addr: direct_addr,
                    prebound_endpoint: prebound_ep,
                });
            }
            _ = ping_ticker.tick() => {
                if last_host_activity.elapsed() >= RELAY_SESSION_IDLE_TIMEOUT {
                    break Err(anyhow!(
                        "sin respuesta del equipo remoto durante {}s; reconectando...",
                        RELAY_SESSION_IDLE_TIMEOUT.as_secs()
                    ));
                }
                let now_ms = session_start.elapsed().as_millis() as u64;
                let _ = out_tx.try_send(OutboundClientItem::Client(ClientMsg::Ping(now_ms)));
            }
            _ = ws_ping_ticker.tick() => {
                let _ = out_tx.try_send(OutboundClientItem::Ping);
            }
        }
    };

    writer_task.abort();
    session_res
}

async fn read_binary_32<S>(ws: &mut S) -> Result<[u8; 32]>
where
    S: StreamExt<Item = std::result::Result<Message, tokio_tungstenite::tungstenite::Error>>
        + Unpin,
{
    while let Some(item) = ws.next().await {
        match item? {
            Message::Binary(bytes) if bytes.len() == 32 => {
                let mut out = [0u8; 32];
                out.copy_from_slice(&bytes);
                return Ok(out);
            }
            Message::Binary(bytes) => {
                return Err(anyhow!(
                    "clave pública X25519 inválida ({} bytes)",
                    bytes.len()
                ));
            }
            Message::Close(_) => return Err(anyhow!("puente cerrado durante handshake E2E")),
            _ => {}
        }
    }
    Err(anyhow!("fin de stream durante handshake E2E"))
}

async fn send_e2e<S>(ws: &mut S, cipher: &mut E2eCipher, msg: &ClientMsg) -> Result<()>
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
) -> Result<HostMsg> {
    while let Some(item) = ws.next().await {
        match item? {
            Message::Binary(bytes) => return Ok(cipher.decrypt_msg::<HostMsg>(&bytes)?),
            Message::Close(_) => return Err(anyhow!("sesión Relay cerrada por el par")),
            _ => {}
        }
    }
    Err(anyhow!("fin de stream Relay"))
}
