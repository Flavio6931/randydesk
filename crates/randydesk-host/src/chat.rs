//! Hub de chat en vivo entre técnico remoto y usuario local, más servidor Named Pipe para servicio `SYSTEM`.

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::size_of;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufRead, AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::sync::{broadcast, watch};
use tracing::warn;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{LocalFree, BOOL, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};

/// Nombre de la Named Pipe local que conecta el worker `SYSTEM` con la GUI interactiva.
pub const HOST_CHAT_PIPE_NAME: &str = r"\\.\pipe\RandyDeskHostChat_v1";

/// Longitud máxima permitida (en caracteres Unicode) por mensaje de chat.
pub const MAX_CHAT_MESSAGE_CHARS: usize = 2000;

/// Máximo de entradas conservadas en el historial en memoria del host.
pub const MAX_CHAT_HISTORY: usize = 200;

/// DACL segura: `SYSTEM` y `Administrators` tienen control total; usuario interactivo (`IU`) lectura/escritura.
const CHAT_PIPE_SDDL: &str = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GRGW;;;IU)";
const MAX_SENDER_CHARS: usize = 64;
const MAX_PIPE_LINE_BYTES: usize = 32 * 1024;

/// Entrada individual del chat en vivo almacenada en el host.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatEntry {
    pub id: u64,
    pub from_remote: bool,
    pub sender: String,
    pub text: String,
    pub timestamp_unix: u64,
}

/// Mensajes JSON por línea intercambiados sobre la Named Pipe entre el servicio `SYSTEM` y la GUI.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum ChatPipeMsg {
    History(Vec<ChatEntry>),
    Entry(ChatEntry),
    SendLocal { sender: String, text: String },
    Clear,
}

/// Sanitiza un texto de chat eliminando caracteres de control peligrosos y truncando de forma segura en UTF-8.
pub fn sanitize_chat_text(raw: &str) -> Option<String> {
    let normalized = raw.replace("\r\n", "\n").replace('\r', "\n");
    let cleaned: String = normalized
        .chars()
        .filter(|&c| !c.is_control() || c == '\n' || c == '\t')
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        return None;
    }
    let truncated: String = trimmed.chars().take(MAX_CHAT_MESSAGE_CHARS).collect();
    if truncated.trim().is_empty() {
        None
    } else {
        Some(truncated)
    }
}

/// Devuelve la marca de tiempo actual en segundos Unix.
pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn sanitize_sender(raw: &str, fallback: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .collect();
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        fallback.to_string()
    } else {
        trimmed.chars().take(MAX_SENDER_CHARS).collect()
    }
}

/// Concentrador seguro en memoria del chat del host con historial acotado y canales broadcast inbound/outbound.
pub struct HostChatHub {
    next_id: AtomicU64,
    history: Mutex<VecDeque<ChatEntry>>,
    inbound_tx: broadcast::Sender<ChatEntry>,
    outbound_tx: broadcast::Sender<ChatEntry>,
}

impl HostChatHub {
    /// Crea un nuevo `HostChatHub` listo para compartirse entre sesiones QUIC/Relay y la GUI o Named Pipe.
    pub fn new() -> Arc<Self> {
        let (inbound_tx, _) = broadcast::channel(MAX_CHAT_HISTORY);
        let (outbound_tx, _) = broadcast::channel(MAX_CHAT_HISTORY);
        Arc::new(Self {
            next_id: AtomicU64::new(1),
            history: Mutex::new(VecDeque::with_capacity(MAX_CHAT_HISTORY)),
            inbound_tx,
            outbound_tx,
        })
    }

    /// Registra un mensaje entrante enviado por el técnico remoto y lo difunde a los suscriptores locales.
    pub fn push_from_technician(
        &self,
        sender: impl AsRef<str>,
        text: impl AsRef<str>,
        timestamp_unix: u64,
    ) -> Option<ChatEntry> {
        let clean_text = sanitize_chat_text(text.as_ref())?;
        let clean_sender = sanitize_sender(sender.as_ref(), "Técnico");
        let ts = if timestamp_unix == 0 {
            now_unix_secs()
        } else {
            timestamp_unix
        };
        let entry = self.append_entry(true, clean_sender, clean_text, ts);
        let _ = self.inbound_tx.send(entry.clone());
        Some(entry)
    }

    /// Registra una respuesta del usuario local y la difunde hacia sesiones activas y clientes de la pipe.
    pub fn push_from_local_user(
        &self,
        sender: impl AsRef<str>,
        text: impl AsRef<str>,
    ) -> Option<ChatEntry> {
        let clean_text = sanitize_chat_text(text.as_ref())?;
        let clean_sender = sanitize_sender(sender.as_ref(), "Usuario local");
        let entry = self.append_entry(false, clean_sender, clean_text, now_unix_secs());
        let _ = self.outbound_tx.send(entry.clone());
        Some(entry)
    }

    /// Devuelve una copia ordenada del historial actual del chat (máximo `MAX_CHAT_HISTORY` entradas).
    pub fn history(&self) -> Vec<ChatEntry> {
        let guard = self.history.lock().unwrap_or_else(|e| e.into_inner());
        guard.iter().cloned().collect()
    }

    /// Vacía el historial de mensajes almacenados en memoria.
    pub fn clear(&self) {
        let mut guard = self.history.lock().unwrap_or_else(|e| e.into_inner());
        guard.clear();
    }

    /// Se suscribe a mensajes entrantes enviados por técnicos remotos.
    pub fn subscribe_inbound(&self) -> broadcast::Receiver<ChatEntry> {
        self.inbound_tx.subscribe()
    }

    /// Se suscribe a mensajes salientes escritos por el usuario local.
    pub fn subscribe_outbound(&self) -> broadcast::Receiver<ChatEntry> {
        self.outbound_tx.subscribe()
    }

    fn append_entry(
        &self,
        from_remote: bool,
        sender: String,
        text: String,
        timestamp_unix: u64,
    ) -> ChatEntry {
        let id = self.next_id.fetch_add(1, Ordering::AcqRel);
        let entry = ChatEntry {
            id,
            from_remote,
            sender,
            text,
            timestamp_unix,
        };
        let mut guard = self.history.lock().unwrap_or_else(|e| e.into_inner());
        if guard.len() >= MAX_CHAT_HISTORY {
            guard.pop_front();
        }
        guard.push_back(entry.clone());
        entry
    }
}

struct SecurityDescriptorGuard(PSECURITY_DESCRIPTOR);

impl Drop for SecurityDescriptorGuard {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            // SAFETY: `self.0` fue asignado por `ConvertStringSecurityDescriptorToSecurityDescriptorW`.
            unsafe {
                let _ = LocalFree(HLOCAL(self.0 .0));
            }
        }
    }
}

fn create_chat_pipe_instance(
    pipe_name: &str,
    first_instance: bool,
) -> std::io::Result<NamedPipeServer> {
    let sddl_w: Vec<u16> = CHAT_PIPE_SDDL.encode_utf16().chain([0]).collect();
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR::from_raw(sddl_w.as_ptr()),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
    }
    .map_err(|err| std::io::Error::other(format!("SDDL de Named Pipe de chat inválida: {err}")))?;
    let _sd_guard = SecurityDescriptorGuard(sd);

    let mut sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0,
        bInheritHandle: BOOL(0),
    };

    let mut opts = ServerOptions::new();
    opts.first_pipe_instance(first_instance)
        .reject_remote_clients(true);

    // SAFETY: `sa` y el descriptor `sd` permanecen vivos durante la creación síncrona del handle,
    // y `_sd_guard` libera `sd` con `LocalFree` inmediatamente al retornar.
    unsafe {
        opts.create_with_security_attributes_raw(
            pipe_name,
            (&mut sa as *mut SECURITY_ATTRIBUTES).cast::<c_void>(),
        )
    }
}

/// Inicia el servidor Named Pipe `\\.\pipe\RandyDeskHostChat_v1` para puentear chat entre servicio `SYSTEM` y GUI.
pub fn spawn_host_chat_pipe_server(
    hub: Arc<HostChatHub>,
    rt: &tokio::runtime::Handle,
) -> tokio::task::JoinHandle<()> {
    spawn_host_chat_pipe_server_on(hub, rt, HOST_CHAT_PIPE_NAME.to_string())
}

pub(crate) fn spawn_host_chat_pipe_server_on(
    hub: Arc<HostChatHub>,
    rt: &tokio::runtime::Handle,
    pipe_name: String,
) -> tokio::task::JoinHandle<()> {
    rt.spawn(async move {
        let (_shutdown_tx, shutdown_rx) = watch::channel(());
        let mut first = true;
        loop {
            let server = match create_chat_pipe_instance(&pipe_name, first) {
                Ok(s) => {
                    first = false;
                    s
                }
                Err(err) => {
                    warn!("No se pudo crear Named Pipe de chat ({pipe_name}): {err}");
                    first = false;
                    tokio::time::sleep(Duration::from_millis(500)).await;
                    continue;
                }
            };

            if let Err(err) = server.connect().await {
                warn!("Error aceptando conexión en Named Pipe de chat ({pipe_name}): {err}");
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            }

            let client_hub = Arc::clone(&hub);
            let client_shutdown = shutdown_rx.clone();
            tokio::spawn(async move {
                handle_pipe_client(server, client_hub, client_shutdown).await;
            });
        }
    })
}

async fn write_pipe_msg<W: AsyncWriteExt + Unpin>(
    writer: &mut W,
    msg: &ChatPipeMsg,
) -> std::io::Result<()> {
    let mut line = serde_json::to_string(msg)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    line.push('\n');
    writer.write_all(line.as_bytes()).await?;
    writer.flush().await
}

/// Lee una línea UTF-8 acotada siendo 100% cancel-safe dentro de `tokio::select!`.
async fn read_bounded_line<R: AsyncBufRead + Unpin>(
    reader: &mut R,
    buf: &mut Vec<u8>,
    max_bytes: usize,
) -> std::io::Result<Option<String>> {
    loop {
        let available = reader.fill_buf().await?;
        if available.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            let raw = std::mem::take(buf);
            return Ok(Some(String::from_utf8_lossy(&raw).into_owned()));
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            let take = pos + 1;
            if buf.len() + pos <= max_bytes {
                buf.extend_from_slice(&available[..pos]);
                reader.consume(take);
                let raw = std::mem::take(buf);
                return Ok(Some(String::from_utf8_lossy(&raw).into_owned()));
            }
            reader.consume(take);
            buf.clear();
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "mensaje de chat en Named Pipe excede límite máximo",
            ));
        }
        let len = available.len();
        if buf.len() + len > max_bytes {
            reader.consume(len);
            buf.clear();
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "línea sin salto excede límite máximo en Named Pipe de chat",
            ));
        }
        buf.extend_from_slice(available);
        reader.consume(len);
    }
}

async fn handle_pipe_client(
    server: NamedPipeServer,
    hub: Arc<HostChatHub>,
    mut shutdown_rx: watch::Receiver<()>,
) {
    // Suscribir antes de fotografiar el historial garantiza cero pérdida entre snapshot y stream en vivo.
    let mut inbound_rx = hub.subscribe_inbound();
    let mut outbound_rx = hub.subscribe_outbound();
    let initial_history = hub.history();
    let mut snapshot_max_id = initial_history.last().map(|e| e.id).unwrap_or(0);

    let (read_half, mut writer) = tokio::io::split(server);
    let mut reader = BufReader::new(read_half);
    let mut line_buf = Vec::with_capacity(512);

    if write_pipe_msg(&mut writer, &ChatPipeMsg::History(initial_history))
        .await
        .is_err()
    {
        return;
    }

    loop {
        tokio::select! {
            biased;
            _ = shutdown_rx.changed() => {
                break;
            }
            line_res = read_bounded_line(&mut reader, &mut line_buf, MAX_PIPE_LINE_BYTES) => {
                match line_res {
                    Ok(Some(line)) => {
                        let trimmed = line.trim();
                        if trimmed.is_empty() {
                            continue;
                        }
                        match serde_json::from_str::<ChatPipeMsg>(trimmed) {
                            Ok(ChatPipeMsg::SendLocal { sender, text }) => {
                                let _ = hub.push_from_local_user(sender, text);
                            }
                            Ok(ChatPipeMsg::Clear) => {
                                hub.clear();
                            }
                            Ok(_) => {}
                            Err(err) => {
                                warn!("Mensaje JSON inválido en Named Pipe de chat: {err}");
                            }
                        }
                    }
                    Ok(None) | Err(_) => break,
                }
            }
            in_res = inbound_rx.recv() => {
                match in_res {
                    Ok(entry) => {
                        if entry.id > snapshot_max_id
                            && write_pipe_msg(&mut writer, &ChatPipeMsg::Entry(entry))
                                .await
                                .is_err()
                        {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let hist = hub.history();
                        snapshot_max_id = hist.last().map(|e| e.id).unwrap_or(snapshot_max_id);
                        if write_pipe_msg(&mut writer, &ChatPipeMsg::History(hist))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
            out_res = outbound_rx.recv() => {
                match out_res {
                    Ok(entry) => {
                        if entry.id > snapshot_max_id
                            && write_pipe_msg(&mut writer, &ChatPipeMsg::Entry(entry))
                                .await
                                .is_err()
                        {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        let hist = hub.history();
                        snapshot_max_id = hist.last().map(|e| e.id).unwrap_or(snapshot_max_id);
                        if write_pipe_msg(&mut writer, &ChatPipeMsg::History(hist))
                            .await
                            .is_err()
                        {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::windows::named_pipe::ClientOptions;

    #[test]
    fn sanitize_chat_text_cleans_controls_and_truncates_utf8_safely() {
        assert_eq!(sanitize_chat_text("   \r\n\t\x00  "), None);
        assert_eq!(
            sanitize_chat_text("  Hola\x07\x1b mundo\r\nlínea 2\t!  "),
            Some("Hola mundo\nlínea 2\t!".to_string())
        );

        // Caracteres multibyte (ñ = 2 bytes, 🚀 = 4 bytes) truncados exactamente a MAX_CHAT_MESSAGE_CHARS.
        let long_utf8 = "ñ🚀".repeat(MAX_CHAT_MESSAGE_CHARS);
        let truncated = sanitize_chat_text(&long_utf8).expect("texto largo válido");
        assert_eq!(truncated.chars().count(), MAX_CHAT_MESSAGE_CHARS);
        assert!(truncated.starts_with("ñ🚀"));
    }

    #[test]
    fn chat_hub_enforces_history_cap_and_broadcasts_inbound_and_outbound() {
        let hub = HostChatHub::new();
        let mut in_rx = hub.subscribe_inbound();
        let mut out_rx = hub.subscribe_outbound();

        assert!(hub.push_from_technician("Técnico", "   ", 100).is_none());
        assert!(hub.push_from_local_user("Cliente", "\x00\x01").is_none());

        let e1 = hub
            .push_from_technician("Soporte", "Acepta UAC", 1_760_000_000)
            .expect("entrada técnico");
        assert!(e1.from_remote);
        assert_eq!(e1.sender, "Soporte");
        assert_eq!(e1.text, "Acepta UAC");
        assert_eq!(in_rx.try_recv().expect("inbound recv"), e1);
        assert!(out_rx.try_recv().is_err());

        let e2 = hub
            .push_from_local_user("", "Ya acepté")
            .expect("entrada local");
        assert!(!e2.from_remote);
        assert_eq!(e2.sender, "Usuario local");
        assert_eq!(e2.text, "Ya acepté");
        assert_eq!(out_rx.try_recv().expect("outbound recv"), e2);
        assert!(in_rx.try_recv().is_err());

        // Superar el límite de 200 entradas conserva exactamente las últimas 200.
        for idx in 0..(MAX_CHAT_HISTORY + 25) {
            let _ = hub.push_from_technician("T", format!("msg-{idx}"), 1_760_000_000 + idx as u64);
        }
        let hist = hub.history();
        assert_eq!(hist.len(), MAX_CHAT_HISTORY);
        assert_eq!(hist.first().expect("first").text, "msg-25");
        assert_eq!(
            hist.last().expect("last").text,
            format!("msg-{}", MAX_CHAT_HISTORY + 24)
        );

        hub.clear();
        assert!(hub.history().is_empty());
    }

    #[test]
    fn chat_pipe_msg_json_roundtrip_all_variants() {
        let sample = ChatEntry {
            id: 7,
            from_remote: true,
            sender: "Técnico".to_string(),
            text: "Un momento, estoy revisando".to_string(),
            timestamp_unix: 1_760_000_123,
        };
        for msg in [
            ChatPipeMsg::History(vec![sample.clone()]),
            ChatPipeMsg::Entry(sample),
            ChatPipeMsg::SendLocal {
                sender: "Usuario".to_string(),
                text: "Gracias".to_string(),
            },
            ChatPipeMsg::Clear,
        ] {
            let json = serde_json::to_string(&msg).expect("serialize ChatPipeMsg");
            let back: ChatPipeMsg = serde_json::from_str(&json).expect("deserialize ChatPipeMsg");
            assert_eq!(msg, back);
        }
    }

    #[test]
    fn chat_pipe_sddl_is_valid_windows_security_descriptor() {
        let sddl_w: Vec<u16> = CHAT_PIPE_SDDL.encode_utf16().chain([0]).collect();
        let mut sd = PSECURITY_DESCRIPTOR::default();
        let ok = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR::from_raw(sddl_w.as_ptr()),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
        };
        assert!(ok.is_ok(), "SDDL de chat pipe debe ser válida");
        let _guard = SecurityDescriptorGuard(sd);
    }

    #[tokio::test]
    async fn named_pipe_server_streams_history_entries_and_handles_reconnect() {
        let hub = HostChatHub::new();
        let seed = hub
            .push_from_technician("Técnico", "Hola inicial", 1_760_000_010)
            .expect("seed");
        let mut out_rx = hub.subscribe_outbound();

        let pipe_name = format!(
            r"\\.\pipe\RandyDeskHostChat_test_{}_{}",
            std::process::id(),
            now_unix_secs()
        );
        let server_task = spawn_host_chat_pipe_server_on(
            Arc::clone(&hub),
            &tokio::runtime::Handle::current(),
            pipe_name.clone(),
        );

        // Conecta cliente 1 con breve reintento mientras la pipe termina de crearse.
        let client = {
            let mut connected = None;
            for _ in 0..20 {
                if let Ok(c) = ClientOptions::new().open(&pipe_name) {
                    connected = Some(c);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            connected.expect("debe conectar cliente 1 a Named Pipe de chat")
        };

        let (rd, mut wr) = tokio::io::split(client);
        let mut reader = BufReader::new(rd);
        let mut line = String::new();
        reader.read_line(&mut line).await.expect("leer History");
        let first_msg: ChatPipeMsg = serde_json::from_str(line.trim()).expect("parse History");
        assert_eq!(first_msg, ChatPipeMsg::History(vec![seed]));

        // Enviar mensaje local desde GUI hacia host
        let send_local = ChatPipeMsg::SendLocal {
            sender: "Cliente".to_string(),
            text: "Listo para ayuda".to_string(),
        };
        let mut payload = serde_json::to_string(&send_local).expect("ser SendLocal");
        payload.push('\n');
        wr.write_all(payload.as_bytes()).await.expect("write SendLocal");
        wr.flush().await.expect("flush SendLocal");

        let outbound = tokio::time::timeout(Duration::from_secs(2), out_rx.recv())
            .await
            .expect("timeout outbound")
            .expect("outbound entry");
        assert!(!outbound.from_remote);
        assert_eq!(outbound.text, "Listo para ayuda");

        // El cliente también recibe la entrada emitida
        line.clear();
        reader.read_line(&mut line).await.expect("leer Entry outbound");
        let echoed: ChatPipeMsg = serde_json::from_str(line.trim()).expect("parse Entry");
        assert_eq!(echoed, ChatPipeMsg::Entry(outbound));

        // Desconecta cliente 1 y reconecta cliente 2 para validar reconexiones secuenciales
        drop(reader);
        drop(wr);

        let client2 = {
            let mut connected = None;
            for _ in 0..20 {
                if let Ok(c) = ClientOptions::new().open(&pipe_name) {
                    connected = Some(c);
                    break;
                }
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
            connected.expect("debe conectar cliente 2 tras reconexión")
        };
        let (rd2, _wr2) = tokio::io::split(client2);
        let mut reader2 = BufReader::new(rd2);
        let mut line2 = String::new();
        reader2.read_line(&mut line2).await.expect("leer History 2");
        let hist2: ChatPipeMsg = serde_json::from_str(line2.trim()).expect("parse History 2");
        match hist2 {
            ChatPipeMsg::History(items) => assert_eq!(items.len(), 2),
            other => panic!("se esperaba History con 2 entradas, llegó {other:?}"),
        }

        server_task.abort();
    }
}
