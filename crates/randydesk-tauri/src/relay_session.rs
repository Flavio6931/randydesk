//! Sesión remota a través del servidor Relay E2E (X25519 + ChaCha20-Poly1305) con promoción LAN/P2P.

use crate::audio::AudioPlayer;
use crate::decoder::FrameDecoder;
use crate::file_transfer::SessionFileBridge;
use crate::session::{
    apply_decoded_frame, discover_client_stun, handle_incoming_clipboard, probe_direct_quic,
    punch_and_connect_quic, record_recent_host, ConnectRequest, SessionCmd, SessionExit,
    SharedSessionState,
};
use anyhow::{anyhow, Context, Result};
use futures_util::{SinkExt, StreamExt};
use randydesk_proto::{
    compute_proof, is_private_or_cgnat, ClientMsg, E2eCipher, E2eKeypair, HostMsg,
    MIN_PROTOCOL_VERSION, PROTOCOL_VERSION,
};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::ipc::{Channel, InvokeResponseBody};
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
    cmd_rx: &mut mpsc::Receiver<SessionCmd>,
    shared: &Arc<Mutex<SharedSessionState>>,
    on_frame: &Channel<InvokeResponseBody>,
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

    let (mut ws, _) = tokio_tungstenite::connect_async_with_config(ws_req, None, true)
        .await
        .with_context(|| format!("no se pudo conectar al servidor Relay ({base})"))?;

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
                return Err(anyhow!(
                    "el servidor Relay cerró la conexión antes de emparejar"
                ));
            }
            Some(Err(err)) => return Err(anyhow!("error esperando puente Relay: {err}")),
            _ => {}
        }
    }

    let (secret, my_pub) = E2eKeypair::generate();
    let peer_pub = read_binary_32(&mut ws).await?;
    ws.send(Message::Binary(my_pub.to_vec())).await?;
    let mut cipher = E2eCipher::from_handshake(secret, peer_pub, true);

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
        guard.transport = "Relay E2E".to_string();
    }
    info!("Sesión Relay E2E autenticada con ID {target_id}");

    let mut frame_decoder = FrameDecoder::new();
    let mut files = SessionFileBridge::new();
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
                    Some(SessionCmd::LockWorkStation) => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::LockWorkStation)).await;
                    }
                    Some(SessionCmd::SendSas) => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::SendSas)).await;
                    }
                    Some(SessionCmd::RequestKeyframe) => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::RequestKeyframe)).await;
                    }
                    Some(SessionCmd::ClipboardSet(text)) => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::ClipboardSet(text))).await;
                    }
                    Some(SessionCmd::ClipboardGet) => {
                        let _ = out_tx.send(OutboundClientItem::Client(ClientMsg::ClipboardGet)).await;
                    }
                    Some(SessionCmd::ListFiles { path, reply }) => {
                        let msg = files.begin_list(path, reply);
                        let _ = out_tx.send(OutboundClientItem::Client(msg)).await;
                    }
                    Some(SessionCmd::DownloadFile { remote_path, local_dir, reply }) => {
                        let msg = files.begin_download(remote_path, local_dir, reply);
                        let _ = out_tx.send(OutboundClientItem::Client(msg)).await;
                    }
                    Some(SessionCmd::UploadFile { local_path, remote_dir, reply }) => {
                        files.begin_upload(local_path, remote_dir, xfer_tx.clone(), reply);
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
                                handle_incoming_clipboard(&text);
                            }
                            HostMsg::MonitorList { monitors, active_index } => {
                                if let Ok(mut guard) = shared.lock() {
                                    guard.monitors = monitors;
                                    guard.active_monitor = active_index;
                                }
                            }
                            HostMsg::CursorShape(_) => {}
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
                                let update = frame_decoder.decode(&video)?;
                                frames_in_window += 1;
                                apply_decoded_frame(
                                    shared,
                                    on_frame,
                                    &req.original_address,
                                    update,
                                    &mut frames_in_window,
                                    &mut stat_window_start,
                                );
                            }
                            other => {
                                files.handle_host_msg(other);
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
