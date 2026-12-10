//! Prueba de integración end-to-end del servidor QUIC del host en loopback `127.0.0.1:0`.

use anyhow::Result;
use quinn::Endpoint;
use randydesk_host::capture::{CapturedFrame, MonitorGeometry, ScreenCapturer};
use randydesk_host::session::{accept_loop, HostServerConfig};
use randydesk_host::tls::{create_ephemeral_server_identity, ALPN_PROTOCOL};
use randydesk_proto::{
    compute_proof, read_msg, write_msg, ClientMsg, CodecKind, FramedReader, HostMsg,
    StreamSettings, FILE_CHUNK_SIZE_DIRECT, PROTOCOL_VERSION,
};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug)]
struct AcceptAnyCertForTest;

impl ServerCertVerifier for AcceptAnyCertForTest {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(
        &self,
        _message: &[u8],
        _cert: &CertificateDer<'_>,
        _dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        vec![
            SignatureScheme::ECDSA_NISTP256_SHA256,
            SignatureScheme::ED25519,
            SignatureScheme::RSA_PSS_SHA256,
        ]
    }
}

struct MockCapturer {
    emitted: bool,
}

impl ScreenCapturer for MockCapturer {
    fn capture(&mut self, _timeout_ms: u32) -> Result<Option<CapturedFrame>> {
        if self.emitted {
            std::thread::sleep(Duration::from_millis(20));
            return Ok(None);
        }
        self.emitted = true;
        Ok(Some(CapturedFrame {
            width: 128,
            height: 128,
            bgra: vec![120u8; 128 * 128 * 4],
        }))
    }

    fn dimensions(&self) -> MonitorGeometry {
        MonitorGeometry {
            origin_x: 0,
            origin_y: 0,
            width: 128,
            height: 128,
        }
    }
}

fn build_test_client_endpoint() -> Result<Endpoint> {
    let mut tls = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AcceptAnyCertForTest))
        .with_no_client_auth();
    tls.alpn_protocols = vec![ALPN_PROTOCOL.to_vec()];
    let quic_cfg = quinn::crypto::rustls::QuicClientConfig::try_from(tls)?;
    let mut endpoint = Endpoint::client(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0))?;
    endpoint.set_default_client_config(quinn::ClientConfig::new(Arc::new(quic_cfg)));
    Ok(endpoint)
}

#[tokio::test]
async fn quic_loopback_rejects_bad_password_and_streams_frame_on_valid_auth() -> Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let identity = create_ephemeral_server_identity()?;
    let server_ep = Endpoint::server(
        identity.server_config,
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
    )?;
    let server_addr = server_ep.local_addr()?;

    let capturer_calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let calls_clone = Arc::clone(&capturer_calls);
    let cfg = HostServerConfig {
        password: "secreto-test".to_string(),
        host_name: "PC-PRUEBA".to_string(),
        default_settings: StreamSettings {
            codec: CodecKind::Lz4Rgba,
            jpeg_quality: 80,
            target_fps: 30,
        },
        default_monitor: 0,
        capturer_factory: Arc::new(move |_| {
            calls_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Ok(Box::new(MockCapturer { emitted: false }))
        }),
        active_clients: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        direct_endpoints: Vec::new(),
        punch_socket: None,
        chat_hub: randydesk_host::chat::HostChatHub::new(),
    };

    let server_task = tokio::spawn(accept_loop(server_ep.clone(), cfg));
    let client_ep = build_test_client_endpoint()?;

    // 1. Intento con contraseña incorrecta debe ser rechazado
    {
        let conn = client_ep.connect(server_addr, "localhost")?.await?;
        let (mut tx, mut rx) = conn.open_bi().await?;
        write_msg(
            &mut tx,
            &ClientMsg::Hello {
                version: PROTOCOL_VERSION,
            },
        )
        .await?;
        let challenge: HostMsg = read_msg(&mut rx).await?;
        let nonce = match challenge {
            HostMsg::AuthChallenge { nonce, .. } => nonce,
            other => panic!("se esperaba AuthChallenge, llegó {other:?}"),
        };
        let wrong_proof = compute_proof(&nonce, "clave-incorrecta");
        write_msg(&mut tx, &ClientMsg::AuthResponse { proof: wrong_proof }).await?;
        let res: HostMsg = read_msg(&mut rx).await?;
        assert!(matches!(res, HostMsg::AuthResult { ok: false, .. }));
        assert_eq!(
            capturer_calls.load(std::sync::atomic::Ordering::SeqCst),
            0,
            "no debe crear capturador DXGI antes de autenticar"
        );
    }

    // 2. Intento con contraseña válida debe autenticar, responder Ping->Pong y entregar VideoFrame
    {
        let conn = client_ep.connect(server_addr, "localhost")?.await?;
        let (mut tx, mut rx) = conn.open_bi().await?;
        write_msg(
            &mut tx,
            &ClientMsg::Hello {
                version: PROTOCOL_VERSION,
            },
        )
        .await?;
        let challenge: HostMsg = read_msg(&mut rx).await?;
        let nonce = match challenge {
            HostMsg::AuthChallenge {
                host_name,
                width,
                height,
                nonce,
                ..
            } => {
                assert_eq!(host_name, "PC-PRUEBA");
                assert!(width > 0 && height > 0);
                nonce
            }
            other => panic!("se esperaba AuthChallenge, llegó {other:?}"),
        };
        let valid_proof = compute_proof(&nonce, "secreto-test");
        write_msg(&mut tx, &ClientMsg::AuthResponse { proof: valid_proof }).await?;
        let res: HostMsg = read_msg(&mut rx).await?;
        assert!(matches!(res, HostMsg::AuthResult { ok: true, .. }));
        assert_eq!(capturer_calls.load(std::sync::atomic::Ordering::SeqCst), 1);

        // Ping -> Pong (verificando PrivilegeState v6 e ignorando mensajes auxiliares como MonitorList/CursorShape)
        write_msg(&mut tx, &ClientMsg::Ping(12345)).await?;
        let mut saw_privilege_state = false;
        loop {
            match read_msg::<_, HostMsg>(&mut rx).await? {
                HostMsg::Pong(12345) => break,
                HostMsg::PrivilegeState { .. } => {
                    saw_privilege_state = true;
                }
                HostMsg::MonitorList { .. } | HostMsg::CursorShape(_) | HostMsg::AudioData(_) => {
                    continue
                }
                other => panic!("se esperaba Pong(12345), llegó {other:?}"),
            }
        }
        assert!(
            saw_privilege_state,
            "el host v6 debe emitir HostMsg::PrivilegeState tras autenticar"
        );

        // Recibir VideoFrame por el stream unidireccional de video
        let mut video_rx = conn.accept_uni().await?;
        if PROTOCOL_VERSION >= 7 {
            let (_file_tx, mut file_rx) = conn.accept_bi().await?;
            let init_msg: HostMsg = read_msg(&mut file_rx).await?;
            assert_eq!(init_msg, HostMsg::Pong(0));
        }
        let frame_msg: HostMsg = read_msg(&mut video_rx).await?;
        match frame_msg {
            HostMsg::VideoFrame {
                width,
                height,
                full_refresh,
                tiles,
                ..
            } => {
                assert_eq!((width, height), (128, 128));
                assert!(full_refresh);
                assert_eq!(tiles.len(), 1);
            }
            other => panic!("se esperaba VideoFrame, llegó {other:?}"),
        }

        write_msg(&mut tx, &ClientMsg::Disconnect).await?;
    }

    server_ep.close(0u32.into(), b"fin test");
    server_task.abort();
    Ok(())
}

struct DynamicHdCapturer {
    seq: u32,
}

impl ScreenCapturer for DynamicHdCapturer {
    fn capture(&mut self, _timeout_ms: u32) -> Result<Option<CapturedFrame>> {
        self.seq = self.seq.wrapping_add(1);
        let w = 1280u32;
        let h = 720u32;
        let len = (w * h * 4) as usize;
        // Patrón pseudoaleatorio de alta entropía que cambia cada cuadro para producir frames LZ4 >500 KiB.
        let mut bgra = vec![0u8; len];
        let mut x: u32 = self.seq.wrapping_mul(0x9E37_79B9) ^ 0xA5A5_1234;
        for chunk in bgra.as_chunks_mut::<4>().0 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            chunk[0] = (x & 0xFF) as u8;
            chunk[1] = ((x >> 8) & 0xFF) as u8;
            chunk[2] = ((x >> 16) & 0xFF) as u8;
            chunk[3] = 255;
        }
        Ok(Some(CapturedFrame {
            width: w,
            height: h,
            bgra,
        }))
    }

    fn dimensions(&self) -> MonitorGeometry {
        MonitorGeometry {
            origin_x: 0,
            origin_y: 0,
            width: 1280,
            height: 720,
        }
    }
}

#[tokio::test]
async fn quic_high_throughput_lz4_and_h264_survives_heavy_select_preemption() -> Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let identity = create_ephemeral_server_identity()?;
    let server_ep = Endpoint::server(
        identity.server_config,
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
    )?;
    let server_addr = server_ep.local_addr()?;

    let cfg = HostServerConfig {
        password: String::new(),
        host_name: "PC-STRESS".to_string(),
        default_settings: StreamSettings {
            codec: CodecKind::Lz4Rgba,
            jpeg_quality: 100,
            target_fps: 60,
        },
        default_monitor: 0,
        capturer_factory: Arc::new(|_| Ok(Box::new(DynamicHdCapturer { seq: 0 }))),
        active_clients: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        direct_endpoints: Vec::new(),
        punch_socket: None,
        chat_hub: randydesk_host::chat::HostChatHub::new(),
    };

    let server_task = tokio::spawn(accept_loop(server_ep.clone(), cfg));
    let client_ep = build_test_client_endpoint()?;

    let conn = client_ep.connect(server_addr, "localhost")?.await?;
    let (mut ctrl_send, mut ctrl_recv) = conn.open_bi().await?;
    write_msg(
        &mut ctrl_send,
        &ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        },
    )
    .await?;
    let nonce = match read_msg::<_, HostMsg>(&mut ctrl_recv).await? {
        HostMsg::AuthChallenge { nonce, .. } => nonce,
        other => panic!("inesperado: {other:?}"),
    };
    write_msg(
        &mut ctrl_send,
        &ClientMsg::AuthResponse {
            proof: compute_proof(&nonce, ""),
        },
    )
    .await?;
    let auth: HostMsg = read_msg(&mut ctrl_recv).await?;
    assert!(matches!(auth, HostMsg::AuthResult { ok: true, .. }));
    write_msg(&mut ctrl_send, &ClientMsg::SetAudioEnabled(false)).await?;

    let video_recv = conn.accept_uni().await?;
    let _file_bi = if PROTOCOL_VERSION >= 7 {
        Some(conn.accept_bi().await?)
    } else {
        None
    };
    let mut ctrl_reader = FramedReader::new(ctrl_recv);
    let mut video_reader = FramedReader::new(video_recv);

    // Simula el bucle real del cliente con select! biased: bombardeo de Ping/control cada 4ms
    // mientras llegan frames LZ4 HD (>500 KiB) y luego cambio en vivo a H.264.
    let mut control_tick = tokio::time::interval(Duration::from_millis(4));
    let mut pings_sent: u64 = 0;
    let mut pongs_received: u64 = 0;
    let mut lz4_frames: usize = 0;
    let mut h264_frames: usize = 0;
    let mut switched_to_h264 = false;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);

    while !(lz4_frames >= 4 && h264_frames >= 2 && pongs_received >= 12) {
        assert!(
            tokio::time::Instant::now() < deadline,
            "timeout en stress QUIC (lz4={lz4_frames}, h264={h264_frames}, pongs={pongs_received})"
        );
        tokio::select! {
            biased;
            _ = control_tick.tick() => {
                if pings_sent < 30 {
                    pings_sent += 1;
                    write_msg(&mut ctrl_send, &ClientMsg::Ping(pings_sent)).await?;
                } else {
                    // Tráfico de control continuo para forzar cancelaciones de video_reader.
                    write_msg(&mut ctrl_send, &ClientMsg::SetAudioEnabled(false)).await?;
                }
            }
            ctrl = ctrl_reader.read_msg::<HostMsg>() => {
                if let HostMsg::Pong(_) = ctrl? {
                    pongs_received += 1;
                }
            }
            video = video_reader.read_msg::<HostMsg>() => {
                if let HostMsg::VideoFrame { tiles, .. } = video? {
                    if tiles.iter().any(|t| t.codec == CodecKind::Lz4Rgba) {
                        lz4_frames += 1;
                        if lz4_frames == 4 && !switched_to_h264 {
                            switched_to_h264 = true;
                            write_msg(
                                &mut ctrl_send,
                                &ClientMsg::UpdateSettings(StreamSettings {
                                    codec: CodecKind::H264,
                                    jpeg_quality: 100,
                                    target_fps: 60,
                                }),
                            )
                            .await?;
                        }
                    } else if tiles.iter().any(|t| t.codec == CodecKind::H264) {
                        h264_frames += 1;
                    }
                }
            }
        }
    }

    write_msg(&mut ctrl_send, &ClientMsg::Disconnect).await?;
    conn.close(0u32.into(), b"stress ok");
    server_ep.close(0u32.into(), b"fin stress");
    server_task.abort();
    assert!(lz4_frames >= 4);
    assert!(h264_frames >= 2);
    assert!(pongs_received >= 12);
    Ok(())
}

#[tokio::test]
async fn quic_dedicated_file_stream_uploads_downloads_without_blocking_control() -> Result<()> {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let identity = create_ephemeral_server_identity()?;
    let server_ep = Endpoint::server(
        identity.server_config,
        SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0),
    )?;
    let server_addr = server_ep.local_addr()?;

    let cfg = HostServerConfig {
        password: "clave-archivos".to_string(),
        host_name: "PC-FILES".to_string(),
        default_settings: StreamSettings::default(),
        default_monitor: 0,
        capturer_factory: Arc::new(|_| Ok(Box::new(MockCapturer { emitted: false }))),
        active_clients: Arc::new(std::sync::atomic::AtomicUsize::new(0)),
        direct_endpoints: Vec::new(),
        punch_socket: None,
        chat_hub: randydesk_host::chat::HostChatHub::new(),
    };

    let server_task = tokio::spawn(accept_loop(server_ep.clone(), cfg));
    let client_ep = build_test_client_endpoint()?;

    let conn = client_ep.connect(server_addr, "localhost")?.await?;
    let (mut ctrl_send, mut ctrl_recv) = conn.open_bi().await?;
    write_msg(
        &mut ctrl_send,
        &ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        },
    )
    .await?;
    let nonce = match read_msg::<_, HostMsg>(&mut ctrl_recv).await? {
        HostMsg::AuthChallenge { version, nonce, .. } => {
            assert_eq!(version, PROTOCOL_VERSION);
            nonce
        }
        other => panic!("se esperaba AuthChallenge, llegó {other:?}"),
    };
    write_msg(
        &mut ctrl_send,
        &ClientMsg::AuthResponse {
            proof: compute_proof(&nonce, "clave-archivos"),
        },
    )
    .await?;
    assert!(matches!(
        read_msg::<_, HostMsg>(&mut ctrl_recv).await?,
        HostMsg::AuthResult { ok: true, .. }
    ));

    let _video_rx = conn.accept_uni().await?;
    let (mut file_send, file_recv) = conn.accept_bi().await?;
    let mut file_reader = FramedReader::new(file_recv);
    assert_eq!(file_reader.read_msg::<HostMsg>().await?, HostMsg::Pong(0));

    let base = std::env::temp_dir().join(format!(
        "randydesk-quic-files-e2e-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base)?;

    // 1. Subida de ~2.25 MiB en bloques de 1 MiB (FILE_CHUNK_SIZE_DIRECT) sobre el stream dedicado
    let total_len = 2 * FILE_CHUNK_SIZE_DIRECT + 262_144;
    let payload: Vec<u8> = (0..total_len)
        .map(|i| ((i.wrapping_mul(17)) ^ (i >> 9)) as u8)
        .collect();

    write_msg(
        &mut file_send,
        &ClientMsg::FileUploadStart {
            transfer_id: 1,
            remote_dir: base.to_string_lossy().to_string(),
            file_name: "video_grande.bin".to_string(),
            total_size: total_len as u64,
        },
    )
    .await?;

    let mut offset = 0u64;
    for chunk in payload.chunks(FILE_CHUNK_SIZE_DIRECT) {
        write_msg(
            &mut file_send,
            &ClientMsg::FileUploadChunk {
                transfer_id: 1,
                offset,
                data: chunk.to_vec(),
            },
        )
        .await?;
        offset += chunk.len() as u64;
    }
    write_msg(&mut file_send, &ClientMsg::FileUploadFinish { transfer_id: 1 }).await?;

    // Verificar en paralelo que el canal de control (Ping/Pong) responde sin bloqueo
    write_msg(&mut ctrl_send, &ClientMsg::Ping(98765)).await?;
    loop {
        match read_msg::<_, HostMsg>(&mut ctrl_recv).await? {
            HostMsg::Pong(98765) => break,
            HostMsg::MonitorList { .. }
            | HostMsg::PrivilegeState { .. }
            | HostMsg::CursorShape(_)
            | HostMsg::AudioData(_) => continue,
            other => panic!("mensaje inesperado en control: {other:?}"),
        }
    }

    let saved_path = match tokio::time::timeout(
        Duration::from_secs(10),
        file_reader.read_msg::<HostMsg>(),
    )
    .await??
    {
        HostMsg::FileTransferDone {
            transfer_id: 1,
            saved_path,
        } => saved_path,
        other => panic!("se esperaba FileTransferDone(1), llegó {other:?}"),
    };
    assert_eq!(std::fs::read(&saved_path)?, payload);

    // 2. Descarga completa del mismo archivo sobre el stream dedicado en bloques de 1 MiB
    write_msg(
        &mut file_send,
        &ClientMsg::FileDownloadReq {
            transfer_id: 2,
            remote_path: saved_path,
        },
    )
    .await?;

    let mut downloaded = Vec::with_capacity(total_len);
    let mut chunk_sizes = Vec::new();
    loop {
        match tokio::time::timeout(Duration::from_secs(10), file_reader.read_msg::<HostMsg>())
            .await??
        {
            HostMsg::FileDownloadMeta {
                transfer_id: 2,
                file_name,
                total_size,
            } => {
                assert_eq!(file_name, "video_grande.bin");
                assert_eq!(total_size, total_len as u64);
            }
            HostMsg::FileDownloadChunk {
                transfer_id: 2,
                offset,
                data,
            } => {
                assert_eq!(offset, downloaded.len() as u64);
                chunk_sizes.push(data.len());
                downloaded.extend_from_slice(&data);
            }
            HostMsg::FileTransferDone { transfer_id: 2, .. } => break,
            other => panic!("mensaje inesperado en descarga QUIC v7: {other:?}"),
        }
    }
    assert_eq!(downloaded, payload);
    assert_eq!(
        chunk_sizes,
        vec![FILE_CHUNK_SIZE_DIRECT, FILE_CHUNK_SIZE_DIRECT, 262_144]
    );

    write_msg(&mut ctrl_send, &ClientMsg::Disconnect).await?;
    conn.close(0u32.into(), b"files ok");
    server_ep.close(0u32.into(), b"fin files");
    server_task.abort();
    let _ = std::fs::remove_dir_all(&base);
    Ok(())
}
