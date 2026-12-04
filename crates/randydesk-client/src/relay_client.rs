//! Sesión remota de cliente a través del servidor Relay E2E con `TCP_NODELAY` y `ws.split()`.

use crate::audio::AudioPlayer;
use crate::decoder::FrameDecoder;
use crate::file_manager::{ClientFileTransfers, HandledFileCommand};
use crate::net::{
    discover_client_stun, probe_direct_quic, punch_and_connect_quic, push_frame_update,
    ConnectRequest, ConnectionState, NetCommand, SessionExit, SharedSessionState,
};
use anyhow::{anyhow, Context, Result};
use eframe::egui;
use futures_util::{SinkExt, StreamExt};
use randydesk_proto::{
    compute_proof, is_private_or_cgnat, ClientMsg, E2eCipher, E2eKeypair, HostMsg,
    MIN_PROTOCOL_VERSION, PROTOCOL_VERSION,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::Message;
use tracing::info;
use url::Url;

const ACCESS_KEY_HEADER: &str = "X-RandyDesk-Access-Key";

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
    cmd_rx: &mut mpsc::Receiver<NetCommand>,
    shared: &Arc<Mutex<SharedSessionState>>,
    ctx: &egui::Context,
    session_start: Instant,
    audio_player: &AudioPlayer,
) -> Result<SessionExit> {
    let base = relay_url.trim_end_matches('/');
    let ws_endpoint = format!("{base}/ws/client/{target_id}");
    Url::parse(&ws_endpoint).with_context(|| format!("URL de Relay inválida: {ws_endpoint}"))?;

    let mut ws_req = ws_endpoint
        .clone()
        .into_client_request()
        .with_context(|| format!("solicitud WebSocket inválida: {ws_endpoint}"))?;
    if let Some(key) = req.access_key.as_deref().map(str::trim).filter(|k| !k.is_empty()) {
        if let Ok(val) = HeaderValue::from_str(key) {
            ws_req.headers_mut().insert(ACCESS_KEY_HEADER, val);
        }
    }

    let (mut ws, _) = tokio_tungstenite::connect_async_with_config(ws_req, None, true)
        .await
        .with_context(|| format!("no se pudo conectar al servidor Relay ({base})"))?;

    // 1. Esperar señal READY o error de disponibilidad del Relay
    loop {
        match ws.next().await {
            Some(Ok(Message::Text(txt))) if txt == "READY" => break,
            Some(Ok(Message::Text(txt))) if txt.starts_with("ERR:") => {
                let reason = txt.trim_start_matches("ERR:").trim().to_string();
                return Ok(SessionExit::AuthFailed(reason));
            }
            Some(Ok(Message::Ping(p))) => {
                ws.send(Message::Pong(p)).await?;
            }
            Some(Ok(Message::Close(_))) | None => {
                return Err(anyhow!("el servidor Relay cerró la conexión antes de emparejar"));
            }
            Some(Err(err)) => return Err(anyhow!("error esperando puente Relay: {err}")),
            _ => {}
        }
    }

    // 2. Handshake E2E X25519 directo con el equipo destino
    let (secret, my_pub) = E2eKeypair::generate();
    let peer_pub = read_binary_32(&mut ws).await?;
    ws.send(Message::Binary(my_pub.to_vec())).await?;
    let mut cipher = E2eCipher::from_handshake(secret, peer_pub, true);

    // 3. Autenticación sobre el túnel cifrado
    send_e2e(
        &mut ws,
        &mut cipher,
        &ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        },
    )
    .await?;

    let (host_name, width, height, nonce) = match recv_e2e(&mut ws, &mut cipher).await? {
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
            (host_name, width, height, nonce)
        }
        other => return Err(anyhow!("respuesta inesperada al Hello E2E: {other:?}")),
    };

    let proof = compute_proof(&nonce, &req.password);
    send_e2e(&mut ws, &mut cipher, &ClientMsg::AuthResponse { proof }).await?;

    match recv_e2e(&mut ws, &mut cipher).await? {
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
        send_e2e(&mut ws, &mut cipher, &ClientMsg::SetStreamScale(initial_scale)).await?;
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

    if let Ok(mut guard) = shared.lock() {
        guard.status = ConnectionState::Connected {
            host_name,
            width,
            height,
        };
        guard.stats.transport_label = "Relay E2E".to_string();
    }
    ctx.request_repaint();
    info!("Sesión Relay E2E autenticada con ID {target_id}");

    let mut frame_decoder = FrameDecoder::new();
    let mut xfers = ClientFileTransfers::new();
    let (xfer_tx, mut xfer_rx) = mpsc::channel::<ClientMsg>(32);
    let (direct_tx, mut direct_rx) = mpsc::channel::<(String, Option<quinn::Endpoint>)>(1);
    let mut direct_probe_started = false;

    let (mut ws_tx, mut ws_rx) = ws.split();
    let (mut enc, mut dec) = cipher.split();
    let (out_tx, mut out_rx) = mpsc::channel::<OutboundClientItem>(256);

    let writer_task = tokio::spawn(async move {
        while let Some(item) = out_rx.recv().await {
            match item {
                OutboundClientItem::Client(msg) => {
                    let Ok(bytes) = enc.encrypt_msg(&msg) else { break; };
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
                    if ws_tx.send(Message::Ping(vec![])).await.is_err() {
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
    let mut ws_ping_ticker = tokio::time::interval(Duration::from_secs(20));
    let mut stat_window_start = Instant::now();
    let mut frames_in_window: u32 = 0;
    let mut bytes_in_window: usize = 0;

    let session_res: Result<SessionExit> = loop {
        tokio::select! {
            biased;
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(NetCommand::Input(ev)) => {
                        if out_tx.send(OutboundClientItem::Client(ClientMsg::Input(ev))).await.is_err() {
                            break Err(anyhow!("canal de envío Relay cerrado"));
                        }
                    }
                    Some(NetCommand::UpdateSettings(settings)) => {
                        req.settings = settings;
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::UpdateSettings(settings))).await;
                    }
                    Some(NetCommand::SetStreamScale(scale)) => {
                        let clamped = scale.clamp(50, 100);
                        req.stream_scale = clamped;
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::SetStreamScale(clamped))).await;
                    }
                    Some(NetCommand::SelectMonitor(idx)) => {
                        req.monitor_index = idx;
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::SelectMonitor(idx))).await;
                    }
                    Some(NetCommand::SetAudioEnabled(enabled)) => {
                        req.audio_enabled = enabled;
                        audio_player.set_muted(!enabled);
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::SetAudioEnabled(enabled))).await;
                    }
                    Some(NetCommand::LockWorkStation) => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::LockWorkStation)).await;
                    }
                    Some(NetCommand::SendSas) => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::SendSas)).await;
                    }
                    Some(NetCommand::RequestKeyframe) => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::RequestKeyframe)).await;
                    }
                    Some(NetCommand::ClipboardSet(text)) => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::ClipboardSet(text))).await;
                    }
                    Some(NetCommand::ClipboardGet) => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::ClipboardGet)).await;
                    }
                    Some(NetCommand::Disconnect) | None => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::Disconnect)).await;
                        let _ = out_tx.send(OutboundClientItem::Close).await;
                        break Ok(SessionExit::UserRequested);
                    }
                    Some(other) => {
                        if let HandledFileCommand::Direct(msg) =
                            xfers.handle_command(other, &xfer_tx, shared, ctx)
                        {
                            let _ = out_tx.send(OutboundClientItem::Client(msg)).await;
                        }
                    }
                }
            }
            Some(fmsg) = xfer_rx.recv() => {
                let _ = out_tx.send(OutboundClientItem::Client(fmsg)).await;
            }
            incoming = ws_rx.next() => {
                match incoming {
                    Some(Ok(Message::Binary(data))) => {
                        let msg: HostMsg = dec.decrypt_msg(&data)?;
                        match msg {
                            HostMsg::Pong(sent_ms) => {
                                let now_ms = session_start.elapsed().as_millis() as u64;
                                let rtt = now_ms.saturating_sub(sent_ms);
                                if let Ok(mut guard) = shared.lock() {
                                    guard.stats.rtt_ms = Some(rtt);
                                    guard.stats.elapsed_secs = session_start.elapsed().as_secs();
                                }
                                ctx.request_repaint();
                            }
                            HostMsg::ClipboardData(text) => {
                                if let Ok(mut guard) = shared.lock() {
                                    guard.incoming_clipboard = Some(text);
                                }
                                ctx.request_repaint();
                            }
                            HostMsg::MonitorList { monitors, active_index } => {
                                if let Ok(mut guard) = shared.lock() {
                                    guard.monitors = monitors;
                                    guard.active_monitor = active_index;
                                }
                                ctx.request_repaint();
                            }
                            HostMsg::CursorShape(kind) => {
                                if let Ok(mut guard) = shared.lock() {
                                    guard.remote_cursor = kind;
                                }
                                ctx.request_repaint();
                            }
                            HostMsg::AudioData(frame) => {
                                audio_player.push_frame(&frame);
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

                                    if !local_candidates.is_empty() {
                                        if let Some(addr) = probe_direct_quic(
                                            &local_candidates,
                                            expected_fp.clone(),
                                        )
                                        .await
                                        {
                                            let _ = tx_probe.send((addr, None)).await;
                                            return;
                                        }
                                    }

                                    if !wan_candidates.is_empty() {
                                        if let Some((sock, client_pub)) = discover_client_stun().await
                                        {
                                            let _ = out_for_punch
                                                .send(OutboundClientItem::Client(
                                                    ClientMsg::P2pPunch {
                                                        client_public_addr: client_pub.to_string(),
                                                    },
                                                ))
                                                .await;
                                            tokio::time::sleep(Duration::from_millis(60)).await;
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
                                    }
                                });
                            }
                            video @ HostMsg::VideoFrame { .. } => {
                                let (frame_w, frame_h) = if let HostMsg::VideoFrame {
                                    width,
                                    height,
                                    tiles,
                                    ..
                                } = &video
                                {
                                    bytes_in_window += tiles.iter().map(|t| t.data.len()).sum::<usize>();
                                    (*width, *height)
                                } else {
                                    (0, 0)
                                };
                                let update = frame_decoder.decode(&video)?;
                                frames_in_window += 1;

                                let elapsed_win = stat_window_start.elapsed().as_secs_f32();
                                if let Ok(mut guard) = shared.lock() {
                                    push_frame_update(&mut guard.pending_updates, update);
                                    if frame_w > 0 && frame_h > 0 {
                                        if let ConnectionState::Connected {
                                            width: ref mut w,
                                            height: ref mut h,
                                            ..
                                        } = guard.status
                                        {
                                            *w = frame_w;
                                            *h = frame_h;
                                        }
                                    }
                                    guard.stats.elapsed_secs = session_start.elapsed().as_secs();
                                    if elapsed_win >= 1.0 {
                                        guard.stats.fps = frames_in_window as f32 / elapsed_win;
                                        guard.stats.kbps = (bytes_in_window as f32 * 8.0 / 1000.0) / elapsed_win;
                                        frames_in_window = 0;
                                        bytes_in_window = 0;
                                        stat_window_start = Instant::now();
                                    }
                                }
                                ctx.request_repaint();
                            }
                            other => {
                                let _ = xfers.handle_host_msg(other, shared, ctx);
                            }
                        }
                    }
                    Some(Ok(Message::Ping(p))) => {
                        let _ = out_tx.try_send(OutboundClientItem::Pong(p));
                    }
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
