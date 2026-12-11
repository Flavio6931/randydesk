//! Gestor de sesiones remotas concurrentes (QUIC TLS 1.3 TOFU + Relay E2E + streaming binario IPC).

use crate::audio::AudioPlayer;
use crate::config::{load_hosts, normalize_address, save_host_thumbnail, save_hosts, upsert_recent};
use crate::decoder::{
    annexb_contains_keyframe, pack_h264_annexb_bytes, pack_tile_patch_bytes, FrameDecoder,
    FrameUpdate,
};
use crate::file_transfer::{
    FileTransferProgressDto, RemoteFileEntryDto, SessionFileBridge, TransferTracker,
};
use crate::h264_hw_dec::{is_gpu_surface_supported, SharedDxgiSlot};
use anyhow::{anyhow, Context, Result};
use quinn::{ClientConfig, Endpoint, TransportConfig, VarInt};
use randydesk_host::chat::{now_unix_secs, sanitize_chat_text, MAX_CHAT_HISTORY};
use randydesk_host::clipboard::{
    decode_clipboard_image, encode_clipboard_image, get_image_rgba, get_text, hash_image,
    read_clipboard_files, set_image_rgba, set_text, ClipboardChange, ClipboardWatcher,
    MAX_CLIPBOARD_IMAGE_LAN_BYTES, MAX_CLIPBOARD_IMAGE_RELAY_BYTES, MAX_CLIPBOARD_TEXT_BYTES,
    MAX_CLIPBOARD_TEXT_RELAY_BYTES,
};
use randydesk_host::input::read_local_lock_states;
use randydesk_host::service::tune_udp_socket_buffers;
use randydesk_proto::{
    compute_proof, discover_public_addr_sync, is_private_or_cgnat, parse_numeric_id, read_msg,
    write_msg, ClientMsg, ClipboardImagePayload, CodecKind, CursorKind, FramedReader, HostMsg,
    InputEvent, MonitorInfo, StreamSettings, FILE_CHUNK_SIZE, FILE_CHUNK_SIZE_DIRECT,
    MIN_PROTOCOL_VERSION, P2P_PUNCH_MAGIC, PROTOCOL_VERSION,
};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{DigitallySignedStruct, SignatureScheme};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use crate::FrameSink;
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};
use tracing::{info, warn};

const ALPN_PROTOCOL: &[u8] = b"randydesk-v1";

/// Parámetros de apertura de una sesión remota.
#[derive(Debug, Clone)]
pub struct ConnectRequest {
    pub original_address: String,
    pub address: String,
    pub password: String,
    pub expected_fingerprint: Option<String>,
    pub relay_url: Option<String>,
    pub access_key: Option<String>,
    pub settings: StreamSettings,
    pub stream_scale: u8,
    pub monitor_index: u8,
    pub audio_enabled: bool,
    pub h264_passthrough: bool,
    pub block_remote_input: bool,
}

/// Mensaje del chat en vivo dentro de una sesión remota (expuesto en `SessionStateDto`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ChatMessageDto {
    pub id: u64,
    pub from_self: bool,
    pub sender: String,
    pub text: String,
    pub timestamp_unix: u64,
}

/// Límites negociados de portapapeles y protocolo para la sesión activa.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionClipboardCaps {
    pub host_version: u16,
    pub max_text_bytes: usize,
    pub max_image_bytes: usize,
}

/// Verifica que el tamaño UTF-8 de texto de portapapeles respete el techo del transporte activo (LAN `2 MiB` / Relay `700 KiB`).
pub(crate) fn is_clipboard_text_within_limit(text: &str, max_text_bytes: usize) -> bool {
    !text.is_empty() && text.len() <= max_text_bytes
}

/// Estado compartido del portapapeles privado de una sesión (envío bajo demanda al pulsar `Ctrl+V`/`Shift+Insert`).
pub struct ClientClipboardState {
    pub watcher: ClipboardWatcher,
    pub local_clipboard_is_newest: bool,
    pub pending_local_files: Vec<PathBuf>,
    pub suppressed_paste_at: Option<Instant>,
    /// Permite enviar en el primer `Ctrl+V`/`Shift+Insert` lo que el usuario ya había copiado antes de conectar
    /// sin empujar nada en segundo plano ni al abrir la sesión.
    pub initial_paste_sync_pending: bool,
}

impl Default for ClientClipboardState {
    fn default() -> Self {
        Self::new()
    }
}

impl ClientClipboardState {
    /// Inicializa el estado sincronizado con el portapapeles actual sin enviar contenido en segundo plano.
    pub fn new() -> Self {
        Self {
            watcher: ClipboardWatcher::with_max_text_bytes(MAX_CLIPBOARD_TEXT_RELAY_BYTES),
            local_clipboard_is_newest: false,
            pending_local_files: Vec::new(),
            suppressed_paste_at: None,
            initial_paste_sync_pending: true,
        }
    }

    /// Registra un intento de copia/corte dentro del equipo remoto para descartar archivos locales viejos.
    pub fn mark_remote_copy_intent(&mut self) {
        self.local_clipboard_is_newest = false;
        self.pending_local_files.clear();
        self.suppressed_paste_at = None;
        self.initial_paste_sync_pending = false;
    }

    /// Marca texto recibido desde el equipo remoto para neutralizar bucles eco y limpiar archivos pendientes.
    pub fn mark_remote_text_applied(&mut self, text: &str) {
        self.watcher.mark_applied(text);
        self.local_clipboard_is_newest = false;
        self.pending_local_files.clear();
        self.initial_paste_sync_pending = false;
    }

    /// Marca una imagen recibida desde el equipo remoto para neutralizar ecos del historial de Windows.
    pub fn mark_remote_image_applied(&mut self, image_hash: u64) {
        self.watcher.mark_applied_image_hash(image_hash);
        self.local_clipboard_is_newest = false;
        self.pending_local_files.clear();
        self.initial_paste_sync_pending = false;
    }
}

/// Coordina envío bajo demanda en `Ctrl+V`/`Shift+Insert` y aplicación atómica anti-eco de portapapeles remoto.
/// Orden estricto de bloqueos: adquirir siempre `poll_lock` antes que `state` (nunca a la inversa).
pub struct SessionClipboardSync {
    poll_lock: Mutex<()>,
    state: Mutex<ClientClipboardState>,
}

impl Default for SessionClipboardSync {
    fn default() -> Self {
        Self::new()
    }
}

impl SessionClipboardSync {
    /// Crea el coordinador de portapapeles para una sesión remota.
    pub fn new() -> Self {
        Self {
            poll_lock: Mutex::new(()),
            state: Mutex::new(ClientClipboardState::new()),
        }
    }

    /// Obtiene el lock del estado de portapapeles (sin tocar `poll_lock`).
    pub fn lock_state(
        &self,
    ) -> std::sync::LockResult<std::sync::MutexGuard<'_, ClientClipboardState>> {
        self.state.lock()
    }

    /// Actualiza el techo máximo de texto del vigilante según el transporte negociado (LAN vs Relay).
    pub fn set_transport_text_limit(&self, max_text_bytes: usize) {
        if let Ok(mut cb) = self.state.lock() {
            cb.watcher.set_max_text_bytes(max_text_bytes);
        }
    }

    /// Sondea el portapapeles local bajo demanda (al pulsar `Ctrl+V`/`Shift+Insert`), comprime si corresponde
    /// y lo encola en `cmd_tx` bajo `poll_lock` garantizando orden estrictamente FIFO antes de pegar.
    pub fn poll_and_enqueue(&self, cmd_tx: &mpsc::Sender<SessionCmd>, caps: SessionClipboardCaps) {
        let Ok(_poll_guard) = self.poll_lock.lock() else {
            return;
        };

        enum PendingOutbound {
            Text(String),
            Image(randydesk_host::clipboard::RawClipboardImage),
        }

        let outbound = {
            let Ok(mut cb) = self.state.lock() else {
                return;
            };
            cb.watcher.set_max_text_bytes(caps.max_text_bytes);
            if let Some(change) = cb.watcher.poll_change_rich(true) {
                cb.initial_paste_sync_pending = false;
                match change {
                    ClipboardChange::Files(paths) => {
                        cb.pending_local_files = paths;
                        cb.local_clipboard_is_newest = true;
                        None
                    }
                    ClipboardChange::Text(text) => {
                        cb.pending_local_files.clear();
                        cb.local_clipboard_is_newest = true;
                        Some(PendingOutbound::Text(text))
                    }
                    ClipboardChange::Image(raw) => {
                        cb.pending_local_files.clear();
                        cb.local_clipboard_is_newest = true;
                        Some(PendingOutbound::Image(raw))
                    }
                }
            } else if cb.initial_paste_sync_pending {
                cb.initial_paste_sync_pending = false;
                let files = read_clipboard_files();
                if !files.is_empty() {
                    cb.pending_local_files = files;
                    cb.local_clipboard_is_newest = true;
                    None
                } else {
                    let text = get_text();
                    if !text.is_empty() {
                        cb.pending_local_files.clear();
                        cb.local_clipboard_is_newest = true;
                        cb.watcher.mark_applied(&text);
                        Some(PendingOutbound::Text(text))
                    } else if let Some(raw) = get_image_rgba() {
                        let hash = hash_image(raw.width, raw.height, &raw.rgba);
                        cb.pending_local_files.clear();
                        cb.local_clipboard_is_newest = true;
                        cb.watcher.mark_applied_image_hash(hash);
                        Some(PendingOutbound::Image(raw))
                    } else {
                        None
                    }
                }
            } else {
                None
            }
        };

        match outbound {
            Some(PendingOutbound::Text(text)) => {
                if is_clipboard_text_within_limit(&text, caps.max_text_bytes) {
                    let _ = cmd_tx.try_send(SessionCmd::ClipboardSet(text));
                } else {
                    warn!(
                        "Texto de portapapeles excede techo de transporte ({} > {} bytes); omitido",
                        text.len(),
                        caps.max_text_bytes
                    );
                }
            }
            Some(PendingOutbound::Image(raw)) if caps.host_version >= 9 => {
                if let Some(payload) = encode_clipboard_image(&raw, caps.max_image_bytes) {
                    let _ = cmd_tx.try_send(SessionCmd::ClipboardImage(payload));
                }
            }
            Some(PendingOutbound::Image(_)) | None => {}
        }
    }
}

pub(crate) enum IncomingClipboard {
    Text(String),
    Image(ClipboardImagePayload),
}

/// Comandos internos enviados desde los handlers IPC hacia el supervisor de sesión.
pub enum SessionCmd {
    Input(InputEvent),
    SyncLockStates {
        caps_lock: bool,
        num_lock: bool,
        scroll_lock: bool,
    },
    SyncLockKey {
        caps_lock: bool,
        num_lock: bool,
        scroll_lock: bool,
        fallback_key: Option<InputEvent>,
    },
    ReleaseLegacyLockKey(InputEvent),
    UpdateSettings(StreamSettings),
    SetStreamScale(u8),
    SelectMonitor(u8),
    SetAudioEnabled(bool),
    SetH264Passthrough(bool),
    SetBlockRemoteInput(bool),
    LockWorkStation,
    SendSas,
    RequestKeyframe,
    RequestRemoteInstall,
    ClipboardSet(String),
    ClipboardImage(ClipboardImagePayload),
    ClipboardGet,
    SendChat {
        sender: String,
        text: String,
        timestamp_unix: u64,
    },
    ListFiles {
        path: String,
        reply: oneshot::Sender<Result<Vec<RemoteFileEntryDto>, String>>,
    },
    DownloadFile {
        remote_path: String,
        local_dir: PathBuf,
        reply: oneshot::Sender<Result<String, String>>,
    },
    UploadFile {
        local_path: PathBuf,
        remote_dir: String,
        reply: oneshot::Sender<Result<String, String>>,
    },
    CancelFileTransfer(u64),
    Disconnect,
}

/// Instantánea JSON devuelta por `get_session_state`.
#[derive(Debug, Clone, Serialize)]
pub struct SessionStateDto {
    pub status: String,
    pub host_name: String,
    pub error: Option<String>,
    pub transport: String,
    pub rtt_ms: Option<u64>,
    pub fps: f32,
    pub width: u32,
    pub height: u32,
    pub monitors: Vec<MonitorInfo>,
    pub active_monitor: u8,
    pub cursor: String,
    pub transfers: Vec<FileTransferProgressDto>,
    pub remote_is_system: Option<bool>,
    pub remote_is_elevated: Option<bool>,
    pub remote_uipi_blocked: bool,
    pub chat_messages: Vec<ChatMessageDto>,
    pub peer_supports_chat: bool,
}

/// Estado compartido entre el supervisor de red y las lecturas de `get_session_state`.
pub struct SharedSessionState {
    pub status: String,
    pub host_name: String,
    pub error: Option<String>,
    pub transport: String,
    pub rtt_ms: Option<u64>,
    pub fps: f32,
    pub width: u32,
    pub height: u32,
    pub monitors: Vec<MonitorInfo>,
    pub active_monitor: u8,
    pub cursor: String,
    pub last_frame_rgba: Vec<u8>,
    pub last_frame_w: u32,
    pub last_frame_h: u32,
    pub frame_seq: u64,
    pub last_gpu_surface: Option<Arc<SharedDxgiSlot>>,
    pub gpu_surface_seq: u64,
    pub last_thumb_save: Instant,
    pub last_frame_at: Option<Instant>,
    pub transfer_tracker: TransferTracker,
    pub remote_is_system: Option<bool>,
    pub remote_is_elevated: Option<bool>,
    pub remote_uipi_blocked: bool,
    pub host_version: u16,
    pub max_clipboard_text_bytes: usize,
    pub max_clipboard_image_bytes: usize,
    pub peer_supports_chat: bool,
    pub chat_messages: VecDeque<ChatMessageDto>,
    pub next_chat_id: u64,
}

impl SharedSessionState {
    fn connecting(title: String) -> Self {
        Self {
            status: "connecting".to_string(),
            host_name: title,
            error: None,
            transport: String::new(),
            rtt_ms: None,
            fps: 0.0,
            width: 0,
            height: 0,
            monitors: Vec::new(),
            active_monitor: 0,
            cursor: "default".to_string(),
            last_frame_rgba: Vec::new(),
            last_frame_w: 0,
            last_frame_h: 0,
            frame_seq: 0,
            last_gpu_surface: None,
            gpu_surface_seq: 0,
            last_thumb_save: Instant::now() - Duration::from_secs(40),
            last_frame_at: None,
            transfer_tracker: TransferTracker::new(),
            remote_is_system: None,
            remote_is_elevated: None,
            remote_uipi_blocked: false,
            host_version: 0,
            max_clipboard_text_bytes: MAX_CLIPBOARD_TEXT_RELAY_BYTES,
            max_clipboard_image_bytes: MAX_CLIPBOARD_IMAGE_RELAY_BYTES,
            peer_supports_chat: false,
            chat_messages: VecDeque::with_capacity(32),
            next_chat_id: 1,
        }
    }

    /// Agrega un mensaje sanitizado al anillo acotado de chat de la sesión (máximo 200 mensajes).
    pub(crate) fn push_chat_message(
        &mut self,
        from_self: bool,
        sender: String,
        text: String,
        timestamp_unix: u64,
    ) -> Option<ChatMessageDto> {
        let clean_text = sanitize_chat_text(&text)?;
        let fallback = if from_self { "Técnico" } else { "Cliente" };
        let clean_sender = crate::host_chat::sanitize_sender_label(&sender, fallback);
        let ts = if timestamp_unix == 0 {
            now_unix_secs()
        } else {
            timestamp_unix
        };
        let id = self.next_chat_id;
        self.next_chat_id = self.next_chat_id.saturating_add(1);
        let dto = ChatMessageDto {
            id,
            from_self,
            sender: clean_sender,
            text: clean_text,
            timestamp_unix: ts,
        };
        self.chat_messages.push_back(dto.clone());
        while self.chat_messages.len() > MAX_CHAT_HISTORY {
            self.chat_messages.pop_front();
        }
        Some(dto)
    }

    fn to_dto(&self) -> SessionStateDto {
        let effective_fps = match self.last_frame_at {
            Some(at) if at.elapsed() < Duration::from_millis(2200) => self.fps,
            _ => 0.0,
        };
        SessionStateDto {
            status: self.status.clone(),
            host_name: self.host_name.clone(),
            error: self.error.clone(),
            transport: self.transport.clone(),
            rtt_ms: self.rtt_ms,
            fps: effective_fps,
            width: self.width,
            height: self.height,
            monitors: self.monitors.clone(),
            active_monitor: self.active_monitor,
            cursor: self.cursor.clone(),
            transfers: self.transfer_tracker.snapshot(),
            remote_is_system: self.remote_is_system,
            remote_is_elevated: self.remote_is_elevated,
            remote_uipi_blocked: self.remote_uipi_blocked,
            chat_messages: self.chat_messages.iter().cloned().collect(),
            peer_supports_chat: self.peer_supports_chat,
        }
    }
}

/// Estado compartido de las últimas teclas de bloqueo sincronizadas (`CapsLock`, `NumLock`, `ScrollLock`).
pub(crate) type SharedLockStates = Arc<Mutex<Option<(bool, bool, bool)>>>;

struct ActiveSession {
    address: String,
    shared: Arc<Mutex<SharedSessionState>>,
    cmd_tx: mpsc::Sender<SessionCmd>,
    task: tokio::task::JoinHandle<()>,
    audio_player: Arc<AudioPlayer>,
    h264_passthrough: Arc<AtomicBool>,
    last_mouse_move: Mutex<Instant>,
    last_mouse_norm: Mutex<(f32, f32)>,
    last_synced_locks: SharedLockStates,
    clipboard: Arc<SessionClipboardSync>,
}

/// Administrador central de todas las pestañas de sesión remota activas.
pub struct SessionManager {
    rt_handle: tokio::runtime::Handle,
    next_id: AtomicU64,
    sessions: Mutex<HashMap<String, ActiveSession>>,
}

impl SessionManager {
    /// Inicializa un gestor vacío acoplado al runtime Tokio compartido.
    pub fn new(rt_handle: tokio::runtime::Handle) -> Self {
        Self {
            rt_handle,
            next_id: AtomicU64::new(1),
            sessions: Mutex::new(HashMap::new()),
        }
    }

    /// Abre una sesión remota y devuelve su `session_id` único.
    pub fn open_session(
        &self,
        req: ConnectRequest,
        title: String,
        on_frame: Arc<dyn FrameSink>,
    ) -> Result<String, String> {
        let num = self.next_id.fetch_add(1, Ordering::Relaxed);
        let session_id = format!("sess-{num}");
        let (cmd_tx, cmd_rx) = mpsc::channel(256);
        let shared = Arc::new(Mutex::new(SharedSessionState::connecting(title)));
        let audio_player = Arc::new(AudioPlayer::new());
        audio_player.set_muted(!req.audio_enabled);
        let h264_passthrough = Arc::new(AtomicBool::new(req.h264_passthrough));
        let last_synced_locks = Arc::new(Mutex::new(None));
        let clipboard = Arc::new(SessionClipboardSync::new());

        let address = req.original_address.clone();
        let shared_task = Arc::clone(&shared);
        let audio_task = Arc::clone(&audio_player);
        let passthrough_task = Arc::clone(&h264_passthrough);
        let locks_task = Arc::clone(&last_synced_locks);
        let clipboard_task = Arc::clone(&clipboard);
        let task = self.rt_handle.spawn(async move {
            session_supervisor(
                req,
                cmd_rx,
                &shared_task,
                on_frame.as_ref(),
                audio_task,
                passthrough_task,
                locks_task,
                clipboard_task,
            )
            .await;
        });

        let entry = ActiveSession {
            address,
            shared,
            cmd_tx,
            task,
            audio_player,
            h264_passthrough,
            last_mouse_move: Mutex::new(Instant::now() - Duration::from_secs(1)),
            last_mouse_norm: Mutex::new((0.5, 0.5)),
            last_synced_locks,
            clipboard,
        };

        let mut map = self
            .sessions
            .lock()
            .map_err(|_| "gestor de sesiones bloqueado".to_string())?;
        map.insert(session_id.clone(), entry);
        Ok(session_id)
    }

    /// Indica si existe al menos una sesión remota saliente abierta.
    pub fn has_active_sessions(&self) -> bool {
        self.sessions.lock().map(|m| !m.is_empty()).unwrap_or(false)
    }

    /// Devuelve el estado interno compartido de una sesión para lectura directa del framebuffer RGBA.
    pub fn shared_state(&self, session_id: &str) -> Option<Arc<Mutex<SharedSessionState>>> {
        self.sessions
            .lock()
            .ok()
            .and_then(|m| m.get(session_id).map(|s| Arc::clone(&s.shared)))
    }

    /// Cierra una sesión individual guardando primero su última miniatura JPEG.
    pub fn close_session(&self, session_id: &str) {
        let removed = self.sessions.lock().ok().and_then(|mut m| m.remove(session_id));
        if let Some(sess) = removed {
            save_session_thumbnail(&sess.address, &sess.shared);
            let _ = sess.cmd_tx.try_send(SessionCmd::Disconnect);
            sess.task.abort();
        }
    }

    /// Cierra todas las sesiones abiertas y persiste sus miniaturas al cerrar la app.
    pub fn close_all(&self) {
        let all: Vec<ActiveSession> = self
            .sessions
            .lock()
            .map(|mut m| m.drain().map(|(_, v)| v).collect())
            .unwrap_or_default();
        for sess in all {
            save_session_thumbnail(&sess.address, &sess.shared);
            let _ = sess.cmd_tx.try_send(SessionCmd::Disconnect);
            sess.task.abort();
        }
    }

    /// Devuelve el estado actual de una sesión para `get_session_state`.
    pub fn get_state(&self, session_id: &str) -> Result<SessionStateDto, String> {
        let map = self
            .sessions
            .lock()
            .map_err(|_| "gestor de sesiones bloqueado".to_string())?;
        let Some(sess) = map.get(session_id) else {
            return Ok(SessionStateDto {
                status: "disconnected".to_string(),
                host_name: String::new(),
                error: Some("Sesión cerrada".to_string()),
                transport: String::new(),
                rtt_ms: None,
                fps: 0.0,
                width: 0,
                height: 0,
                monitors: Vec::new(),
                active_monitor: 0,
                cursor: "default".to_string(),
                transfers: Vec::new(),
                remote_is_system: None,
                remote_is_elevated: None,
                remote_uipi_blocked: false,
                chat_messages: Vec::new(),
                peer_supports_chat: false,
            });
        };
        let guard = sess
            .shared
            .lock()
            .map_err(|_| "estado de sesión bloqueado".to_string())?;
        Ok(guard.to_dto())
    }

    /// Envía un `InputEvent` aplicando throttle de ~90 Hz para `MouseMove`.
    pub fn send_input(&self, session_id: &str, ev: InputEvent) -> Result<(), String> {
        let map = self
            .sessions
            .lock()
            .map_err(|_| "gestor de sesiones bloqueado".to_string())?;
        let Some(sess) = map.get(session_id) else {
            return Ok(());
        };
        if let InputEvent::MouseMove { x_norm, y_norm } = ev {
            if let Ok(mut pos) = sess.last_mouse_norm.lock() {
                *pos = (x_norm.clamp(0.0, 1.0), y_norm.clamp(0.0, 1.0));
            }
            if let Ok(mut last) = sess.last_mouse_move.lock() {
                let now = Instant::now();
                if now.duration_since(*last) < Duration::from_millis(11) {
                    return Ok(());
                }
                *last = now;
            }
        }
        let _ = sess.cmd_tx.try_send(SessionCmd::Input(ev));
        Ok(())
    }

    /// Devuelve el handle del runtime Tokio compartido para lanzar tareas asíncronas de sesión.
    pub fn runtime_handle(&self) -> tokio::runtime::Handle {
        self.rt_handle.clone()
    }

    /// Devuelve las últimas coordenadas normalizadas del ratón en la sesión (fallback al centro `0.5, 0.5`).
    pub fn last_mouse_norm(&self, session_id: &str) -> (f32, f32) {
        self.sessions
            .lock()
            .ok()
            .and_then(|m| {
                m.get(session_id)
                    .and_then(|s| s.last_mouse_norm.lock().ok().map(|p| *p))
            })
            .unwrap_or((0.5, 0.5))
    }

    /// Devuelve el coordinador de portapapeles compartido de una sesión activa.
    pub fn clipboard_sync(&self, session_id: &str) -> Option<Arc<SessionClipboardSync>> {
        self.sessions
            .lock()
            .ok()
            .and_then(|m| m.get(session_id).map(|s| Arc::clone(&s.clipboard)))
    }

    /// Devuelve la versión de protocolo y techos de portapapeles negociados en la sesión activa.
    pub fn session_protocol_caps(&self, session_id: &str) -> SessionClipboardCaps {
        self.sessions
            .lock()
            .ok()
            .and_then(|m| {
                m.get(session_id).and_then(|s| {
                    s.shared.lock().ok().map(|g| SessionClipboardCaps {
                        host_version: g.host_version,
                        max_text_bytes: g.max_clipboard_text_bytes,
                        max_image_bytes: g.max_clipboard_image_bytes,
                    })
                })
            })
            .unwrap_or(SessionClipboardCaps {
                host_version: 0,
                max_text_bytes: MAX_CLIPBOARD_TEXT_RELAY_BYTES,
                max_image_bytes: MAX_CLIPBOARD_IMAGE_RELAY_BYTES,
            })
    }

    /// Sincroniza el estado real de `Bloq Mayús` / `Bloq Num` / `Bloq Despl` hacia la sesión remota.
    pub fn sync_lock_states(&self, session_id: &str, force: bool) {
        let locks = read_local_lock_states();
        let tx_to_send = {
            let Ok(map) = self.sessions.lock() else {
                return;
            };
            let Some(sess) = map.get(session_id) else {
                return;
            };
            let should_send = match sess.last_synced_locks.lock() {
                Ok(mut last) => {
                    if force || *last != Some(locks) {
                        *last = Some(locks);
                        true
                    } else {
                        false
                    }
                }
                Err(_) => force,
            };
            if should_send {
                Some(sess.cmd_tx.clone())
            } else {
                None
            }
        };
        if let Some(tx) = tx_to_send {
            let _ = tx.try_send(SessionCmd::SyncLockStates {
                caps_lock: locks.0,
                num_lock: locks.1,
                scroll_lock: locks.2,
            });
        }
    }

    /// Procesa una tecla de bloqueo (`CapsLock`/`NumLock`/`ScrollLock`): `LockStates` en `>= v9`, tecla física en `< v9`.
    pub fn send_lock_key_event(
        &self,
        session_id: &str,
        down: bool,
        fallback_key: Option<InputEvent>,
    ) -> Result<(), String> {
        let locks = read_local_lock_states();
        let tx = {
            let map = self
                .sessions
                .lock()
                .map_err(|_| "gestor de sesiones bloqueado".to_string())?;
            let Some(sess) = map.get(session_id) else {
                return Ok(());
            };
            if down {
                if let Ok(mut last) = sess.last_synced_locks.lock() {
                    *last = Some(locks);
                }
            }
            sess.cmd_tx.clone()
        };
        if down {
            let _ = tx.try_send(SessionCmd::SyncLockKey {
                caps_lock: locks.0,
                num_lock: locks.1,
                scroll_lock: locks.2,
                fallback_key,
            });
        } else if let Some(ev) = fallback_key {
            let _ = tx.try_send(SessionCmd::ReleaseLegacyLockKey(ev));
        }
        Ok(())
    }

    /// Sube un archivo local hacia `remote_dir` reutilizando la infraestructura rápida de transferencia v7/v8.
    pub async fn upload_file(
        &self,
        session_id: &str,
        local_path: PathBuf,
        remote_dir: String,
    ) -> Result<String, String> {
        let tx = self.cmd_sender(session_id)?;
        upload_file_via_cmd_tx(&tx, local_path, remote_dir).await
    }

    /// Envía un mensaje de chat al equipo remoto si soporta protocolo `>= v9` (v1.0.17+).
    pub fn send_chat(&self, session_id: &str, sender: String, text: String) -> Result<(), String> {
        let Some(clean) = sanitize_chat_text(&text) else {
            return Err("Escribe un mensaje antes de enviar.".to_string());
        };
        let tx = {
            let map = self
                .sessions
                .lock()
                .map_err(|_| "gestor de sesiones bloqueado".to_string())?;
            let Some(sess) = map.get(session_id) else {
                return Err("Sesión no encontrada o cerrada".to_string());
            };
            let supports_chat = sess
                .shared
                .lock()
                .map(|g| g.peer_supports_chat)
                .unwrap_or(false);
            if !supports_chat {
                return Err("El equipo remoto debe actualizar a v1.0.17 para usar el chat.".to_string());
            }
            sess.cmd_tx.clone()
        };
        let clean_sender = crate::host_chat::sanitize_sender_label(&sender, "Técnico");
        tx.try_send(SessionCmd::SendChat {
            sender: clean_sender,
            text: clean,
            timestamp_unix: now_unix_secs(),
        })
        .map_err(|_| "No se pudo enviar el mensaje de chat a la sesión activa".to_string())
    }

    /// Obtiene un clon del canal de comandos de la sesión.
    pub fn cmd_sender(&self, session_id: &str) -> Result<mpsc::Sender<SessionCmd>, String> {
        let map = self
            .sessions
            .lock()
            .map_err(|_| "gestor de sesiones bloqueado".to_string())?;
        map.get(session_id)
            .map(|s| s.cmd_tx.clone())
            .ok_or_else(|| "Sesión no encontrada o cerrada".to_string())
    }

    /// Actualiza volumen y estado de silencio del reproductor WASAPI local de la sesión.
    pub fn set_audio_local(&self, session_id: &str, enabled: bool, volume: u8) {
        if let Ok(map) = self.sessions.lock() {
            if let Some(sess) = map.get(session_id) {
                sess.audio_player.set_muted(!enabled);
                sess.audio_player.set_volume(volume);
            }
        }
    }

    /// Activa o desactiva el passthrough binario H.264 (WebCodecs) y solicita un keyframe inmediato al host.
    pub fn set_h264_passthrough(&self, session_id: &str, enabled: bool) -> Result<(), String> {
        let tx = {
            let map = self
                .sessions
                .lock()
                .map_err(|_| "gestor de sesiones bloqueado".to_string())?;
            let Some(sess) = map.get(session_id) else {
                return Err("Sesión no encontrada o cerrada".to_string());
            };
            sess.h264_passthrough.store(enabled, Ordering::Relaxed);
            sess.cmd_tx.clone()
        };
        let _ = tx.try_send(SessionCmd::SetH264Passthrough(enabled));
        Ok(())
    }

    /// Bloquea o desbloquea el teclado y ratón físico del equipo remoto durante la sesión activa.
    pub fn set_block_remote_input(&self, session_id: &str, enabled: bool) -> Result<(), String> {
        let tx = self.cmd_sender(session_id)?;
        tx.try_send(SessionCmd::SetBlockRemoteInput(enabled))
            .map_err(|_| "No se pudo enviar la orden de bloqueo a la sesión activa".to_string())
    }

    /// Solicita al equipo remoto iniciar la instalación de RandyDesk como servicio SYSTEM (con UAC local).
    pub fn request_remote_install(&self, session_id: &str) -> Result<(), String> {
        let tx = self.cmd_sender(session_id)?;
        tx.try_send(SessionCmd::RequestRemoteInstall).map_err(|_| {
            "No se pudo enviar la solicitud de instalación a la sesión activa".to_string()
        })
    }

    /// Cancela una transferencia de archivo activa o pendiente dentro de la sesión remota.
    pub fn cancel_file_transfer(&self, session_id: &str, transfer_id: u64) -> Result<(), String> {
        let tx = self.cmd_sender(session_id)?;
        tx.try_send(SessionCmd::CancelFileTransfer(transfer_id))
            .map_err(|_| "No se pudo enviar la cancelación a la sesión activa".to_string())
    }

    /// Ejecuta una acción especial remota (`sas`, `lock`, `taskmgr`, `win`, `keyframe`, `clipboard_*`).
    pub fn send_special_action(&self, session_id: &str, action: &str) -> Result<(), String> {
        let tx = self.cmd_sender(session_id)?;
        match action {
            "sas" => {
                let _ = tx.try_send(SessionCmd::SendSas);
            }
            "lock" => {
                let _ = tx.try_send(SessionCmd::LockWorkStation);
            }
            "keyframe" => {
                let _ = tx.try_send(SessionCmd::RequestKeyframe);
            }
            "clipboard_send" => {
                let caps = self.session_protocol_caps(session_id);
                self.rt_handle.spawn(async move {
                    let cmd_opt = tokio::task::spawn_blocking(move || {
                        let text = get_text();
                        if !text.is_empty() {
                            if is_clipboard_text_within_limit(&text, caps.max_text_bytes) {
                                return Some(SessionCmd::ClipboardSet(text));
                            }
                            warn!(
                                "Texto de portapapeles excede techo de transporte ({} > {} bytes); envío manual omitido",
                                text.len(),
                                caps.max_text_bytes
                            );
                            return None;
                        }
                        if caps.host_version >= 9 {
                            if let Some(raw) = get_image_rgba() {
                                if let Some(payload) =
                                    encode_clipboard_image(&raw, caps.max_image_bytes)
                                {
                                    return Some(SessionCmd::ClipboardImage(payload));
                                }
                            }
                        }
                        None
                    })
                    .await
                    .ok()
                    .flatten();
                    if let Some(cmd) = cmd_opt {
                        let _ = tx.send(cmd).await;
                    }
                });
            }
            "clipboard_fetch" => {
                let _ = tx.try_send(SessionCmd::ClipboardGet);
            }
            "win" => {
                self.rt_handle.spawn(async move {
                    let _ = tx
                        .send(SessionCmd::Input(InputEvent::Key {
                            vk: 0x5B,
                            scan: 0x5B,
                            extended: true,
                            down: true,
                        }))
                        .await;
                    tokio::time::sleep(Duration::from_millis(35)).await;
                    let _ = tx
                        .send(SessionCmd::Input(InputEvent::Key {
                            vk: 0x5B,
                            scan: 0x5B,
                            extended: true,
                            down: false,
                        }))
                        .await;
                });
            }
            "taskmgr" => {
                self.rt_handle.spawn(async move {
                    for (vk, scan) in [(0xA2u16, 0x1Du16), (0xA0, 0x2A), (0x1B, 0x01)] {
                        let _ = tx
                            .send(SessionCmd::Input(InputEvent::Key {
                                vk,
                                scan,
                                extended: false,
                                down: true,
                            }))
                            .await;
                    }
                    tokio::time::sleep(Duration::from_millis(35)).await;
                    for (vk, scan) in [(0x1Bu16, 0x01u16), (0xA0, 0x2A), (0xA2, 0x1D)] {
                        let _ = tx
                            .send(SessionCmd::Input(InputEvent::Key {
                                vk,
                                scan,
                                extended: false,
                                down: false,
                            }))
                            .await;
                    }
                });
            }
            other => return Err(format!("Acción remota desconocida: {other}")),
        }
        Ok(())
    }
}

pub(crate) enum SessionExit {
    UserRequested,
    AuthFailed(String),
    SwitchToDirect {
        addr: String,
        prebound_endpoint: Option<Endpoint>,
    },
}

fn save_session_thumbnail(address: &str, shared: &Arc<Mutex<SharedSessionState>>) {
    let mut gpu_fallback: Option<Arc<SharedDxgiSlot>> = None;
    let snapshot = shared.lock().ok().and_then(|g| {
        if g.last_frame_w > 0 && g.last_frame_h > 0 && !g.last_frame_rgba.is_empty() {
            Some((
                g.last_frame_rgba.clone(),
                g.last_frame_w as usize,
                g.last_frame_h as usize,
            ))
        } else {
            gpu_fallback = g.last_gpu_surface.as_ref().map(Arc::clone);
            None
        }
    });
    if let Some((rgba, w, h)) = snapshot {
        let _ = save_host_thumbnail(address, &rgba, w, h);
    } else if let Some(slot) = gpu_fallback {
        if let Some(rgba) = slot.readback_rgba_oneshot() {
            let _ = save_host_thumbnail(address, &rgba, slot.width() as usize, slot.height() as usize);
        }
    }
}

/// Sube un archivo local enviando `SessionCmd::UploadFile` sobre un canal de sesión existente.
pub(crate) async fn upload_file_via_cmd_tx(
    tx: &mpsc::Sender<SessionCmd>,
    local_path: PathBuf,
    remote_dir: String,
) -> Result<String, String> {
    let (reply_tx, reply_rx) = oneshot::channel();
    tx.send(SessionCmd::UploadFile {
        local_path,
        remote_dir,
        reply: reply_tx,
    })
    .await
    .map_err(|_| "Sesión remota cerrada".to_string())?;

    reply_rx
        .await
        .map_err(|_| "Transferencia interrumpida".to_string())?
}

/// Genera `InputEvent::LockStates` solo si el host remoto soporta protocolo `>= 9` (`bincode` seguro).
pub(crate) fn lock_states_input_if_supported(
    host_version: u16,
    caps_lock: bool,
    num_lock: bool,
    scroll_lock: bool,
) -> Option<InputEvent> {
    if host_version >= 9 {
        Some(InputEvent::LockStates {
            caps_lock,
            num_lock,
            scroll_lock,
        })
    } else {
        None
    }
}

/// Traduce una pulsación de `CapsLock`/`NumLock`/`ScrollLock` a `LockStates` (`>= v9`) o tecla física (`< v9`).
pub(crate) fn lock_key_input_for_version(
    host_version: u16,
    caps_lock: bool,
    num_lock: bool,
    scroll_lock: bool,
    fallback_key: Option<InputEvent>,
) -> Option<InputEvent> {
    if host_version >= 9 {
        Some(InputEvent::LockStates {
            caps_lock,
            num_lock,
            scroll_lock,
        })
    } else {
        fallback_key
    }
}

/// Permite reenviar `KeyUp` de tecla de bloqueo únicamente hacia hosts legados `< v9`.
pub(crate) fn legacy_lock_release_for_version(
    host_version: u16,
    ev: InputEvent,
) -> Option<InputEvent> {
    if host_version < 9 {
        Some(ev)
    } else {
        None
    }
}

/// Lanza únicamente la tarea de aplicación atómica anti-eco para contenido recibido desde el host remoto.
/// No ejecuta vigilancia saliente en segundo plano: tu portapapeles local solo se envía al pulsar `Ctrl+V`/`Shift+Insert`.
pub(crate) fn spawn_clipboard_applier(
    clipboard: Arc<SessionClipboardSync>,
    max_text_bytes: usize,
) -> (mpsc::Sender<IncomingClipboard>, AbortOnDrop) {
    clipboard.set_transport_text_limit(max_text_bytes);

    let (in_tx, mut in_rx) = mpsc::channel::<IncomingClipboard>(8);
    let clip_apply = Arc::clone(&clipboard);
    let applier_task = tokio::spawn(async move {
        while let Some(item) = in_rx.recv().await {
            let c = Arc::clone(&clip_apply);
            let _ = tokio::task::spawn_blocking(move || match item {
                IncomingClipboard::Text(text) => {
                    if let Ok(mut cb) = c.lock_state() {
                        set_text(&text);
                        cb.mark_remote_text_applied(&text);
                    }
                }
                IncomingClipboard::Image(payload) => {
                    // Decodificar LZ4/JPEG fuera del lock y aplicar SetClipboardData + marca anti-eco atómicamente.
                    if let Some(raw) = decode_clipboard_image(&payload) {
                        let hash = hash_image(raw.width, raw.height, &raw.rgba);
                        if let Ok(mut cb) = c.lock_state() {
                            if set_image_rgba(raw.width, raw.height, &raw.rgba) {
                                cb.mark_remote_image_applied(hash);
                            }
                        }
                    }
                }
            })
            .await;
        }
    });

    (in_tx, AbortOnDrop(vec![applier_task]))
}

pub(crate) fn record_recent_host(
    address: &str,
    host_name: &str,
    fingerprint: Option<&str>,
    settings: StreamSettings,
) {
    let mut hosts = load_hosts();
    upsert_recent(
        &mut hosts,
        address,
        host_name,
        fingerprint,
        settings.codec,
        settings.jpeg_quality,
        settings.target_fps,
    );
    let _ = save_hosts(&hosts);
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_decoded_frame(
    frame_decoder: &mut FrameDecoder,
    shared: &Arc<Mutex<SharedSessionState>>,
    on_frame: &dyn FrameSink,
    original_address: &str,
    update: FrameUpdate,
    frames_in_window: &mut u32,
    stat_window_start: &mut Instant,
) {
    let fw = update.width;
    let fh = update.height;
    let mut thumb_to_save: Option<(Vec<u8>, usize, usize)> = None;
    let mut next_seq = 0u64;
    let try_gpu_upload =
        !on_frame.wants_raw_packets() && !update.tiles.is_empty() && is_gpu_surface_supported();

    if let Ok(mut guard) = shared.lock() {
        guard.width = fw;
        guard.height = fh;
        if guard.last_frame_w != fw || guard.last_frame_h != fh {
            guard.last_frame_w = fw;
            guard.last_frame_h = fh;
            guard
                .last_frame_rgba
                .resize((fw as usize) * (fh as usize) * 4, 0);
        }

        let fwu = fw as usize;
        let fhu = fh as usize;
        for tile in &update.tiles {
            let tw = tile.width as usize;
            let th = tile.height as usize;
            let tx = tile.x as usize;
            let ty = tile.y as usize;
            if tx + tw <= fwu && ty + th <= fhu && tile.rgba.len() >= tw * th * 4 {
                for row in 0..th {
                    let src_off = row * tw * 4;
                    let dst_off = ((ty + row) * fwu + tx) * 4;
                    guard.last_frame_rgba[dst_off..dst_off + tw * 4]
                        .copy_from_slice(&tile.rgba[src_off..src_off + tw * 4]);
                }
            }
        }

        if try_gpu_upload && !guard.last_frame_rgba.is_empty() {
            if let Some(slot) = frame_decoder.upload_rgba_to_gpu(fw, fh, &guard.last_frame_rgba) {
                guard.last_gpu_surface = Some(slot);
                guard.gpu_surface_seq = guard.gpu_surface_seq.saturating_add(1);
            }
        }

        guard.frame_seq = guard.frame_seq.saturating_add(1);
        next_seq = guard.frame_seq;

        if guard.last_thumb_save.elapsed() >= Duration::from_secs(30)
            && !guard.last_frame_rgba.is_empty()
        {
            guard.last_thumb_save = Instant::now();
            thumb_to_save = Some((guard.last_frame_rgba.clone(), fwu, fhu));
        }

        update_fps_window(&mut guard, frames_in_window, stat_window_start);
    }

    if on_frame.wants_raw_packets() {
        for tile in &update.tiles {
            let packet = pack_tile_patch_bytes(fw, fh, tile);
            on_frame.send_raw(packet);
        }
    }
    on_frame.on_framebuffer_updated(fw, fh, next_seq);

    if let Some((rgba, w, h)) = thumb_to_save {
        let addr = normalize_address(original_address);
        std::thread::spawn(move || {
            let _ = save_host_thumbnail(&addr, &rgba, w, h);
        });
    }
}

/// Incrementa el contador de cuadros solo una vez por `frame_id` único para que los lotes
/// fragmentados de Relay no inflen artificialmente la lectura de FPS.
fn count_unique_frame(
    frame_id: Option<u64>,
    last_counted_frame_id: &mut Option<u64>,
    frames_in_window: &mut u32,
) {
    match frame_id {
        Some(id) if *last_counted_frame_id == Some(id) => {}
        Some(id) => {
            *last_counted_frame_id = Some(id);
            *frames_in_window = frames_in_window.saturating_add(1);
        }
        None => {
            *frames_in_window = frames_in_window.saturating_add(1);
        }
    }
}

/// Procesa un `HostMsg::VideoFrame`: usa passthrough binario H.264 Annex-B si está activo, o decodifica en CPU.
#[allow(clippy::too_many_arguments)]
pub(crate) fn handle_video_frame(
    msg: &HostMsg,
    frame_decoder: &mut FrameDecoder,
    h264_passthrough: &AtomicBool,
    shared: &Arc<Mutex<SharedSessionState>>,
    on_frame: &dyn FrameSink,
    original_address: &str,
    session_start: Instant,
    frames_in_window: &mut u32,
    stat_window_start: &mut Instant,
    last_counted_frame_id: &mut Option<u64>,
) -> Result<()> {
    let incoming_frame_id = match msg {
        HostMsg::VideoFrame { frame_id, .. } => Some(*frame_id),
        _ => None,
    };

    if h264_passthrough.load(Ordering::Relaxed) {
        if let HostMsg::VideoFrame {
            width,
            height,
            full_refresh,
            tiles,
            ..
        } = msg
        {
            if *width > 0
                && *height > 0
                && tiles.len() == 1
                && tiles[0].codec == CodecKind::H264
                && tiles[0].x == 0
                && tiles[0].y == 0
                && !tiles[0].data.is_empty()
            {
                let annexb = &tiles[0].data;
                let is_keyframe = *full_refresh || annexb_contains_keyframe(annexb);
                let ts_us = session_start.elapsed().as_micros() as u32;
                let packet = pack_h264_annexb_bytes(*width, *height, is_keyframe, ts_us, annexb);
                count_unique_frame(incoming_frame_id, last_counted_frame_id, frames_in_window);
                if let Ok(mut guard) = shared.lock() {
                    guard.width = *width;
                    guard.height = *height;
                    update_fps_window(&mut guard, frames_in_window, stat_window_start);
                }
                on_frame.send_raw(packet);
                return Ok(());
            }
        }
    }

    // Ruta GPU zero-copy para cliente nativo Flutter (H.264 Media Foundation DXVA -> DXGI shared).
    if !on_frame.wants_raw_packets() && frame_decoder.hw_h264_enabled() && is_gpu_surface_supported()
    {
        if let HostMsg::VideoFrame {
            width,
            height,
            tiles,
            ..
        } = msg
        {
            if *width > 0
                && *height > 0
                && tiles.len() == 1
                && tiles[0].codec == CodecKind::H264
                && tiles[0].x == 0
                && tiles[0].y == 0
                && !tiles[0].data.is_empty()
            {
                match frame_decoder.decode_h264_gpu(&tiles[0].data, *width, *height) {
                    Ok(Some(slot)) => {
                        let slot_w = slot.width();
                        let slot_h = slot.height();
                        count_unique_frame(
                            incoming_frame_id,
                            last_counted_frame_id,
                            frames_in_window,
                        );

                        let need_thumb = shared
                            .lock()
                            .map(|g| g.last_thumb_save.elapsed() >= Duration::from_secs(30))
                            .unwrap_or(false);
                        let thumb_rgba = if need_thumb {
                            frame_decoder.readback_gpu_rgba(&slot)
                        } else {
                            None
                        };

                        let mut next_seq = 0u64;
                        let mut thumb_to_save: Option<(Vec<u8>, usize, usize)> = None;
                        if let Ok(mut guard) = shared.lock() {
                            guard.width = slot_w;
                            guard.height = slot_h;
                            guard.last_gpu_surface = Some(slot);
                            guard.gpu_surface_seq = guard.gpu_surface_seq.saturating_add(1);
                            guard.frame_seq = guard.frame_seq.saturating_add(1);
                            next_seq = guard.frame_seq;

                            if let Some(rgba) = thumb_rgba {
                                guard.last_frame_w = slot_w;
                                guard.last_frame_h = slot_h;
                                guard.last_frame_rgba = rgba.clone();
                                guard.last_thumb_save = Instant::now();
                                thumb_to_save = Some((rgba, slot_w as usize, slot_h as usize));
                            }

                            update_fps_window(&mut guard, frames_in_window, stat_window_start);
                        }

                        on_frame.on_framebuffer_updated(slot_w, slot_h, next_seq);

                        if let Some((rgba, w, h)) = thumb_to_save {
                            let addr = normalize_address(original_address);
                            std::thread::spawn(move || {
                                let _ = save_host_thumbnail(&addr, &rgba, w, h);
                            });
                        }
                        return Ok(());
                    }
                    Ok(None) => {
                        // MFT esperando primer IDR completo para emitir salida DXVA.
                        return Ok(());
                    }
                    Err(err) => {
                        warn!(
                            "Decodificador H.264 GPU Media Foundation desactivado ({err:#}); usando fallback OpenH264 CPU"
                        );
                        frame_decoder.disable_hw_h264();
                    }
                }
            }
        }
    }

    let update = frame_decoder.decode(msg)?;
    count_unique_frame(incoming_frame_id, last_counted_frame_id, frames_in_window);
    apply_decoded_frame(
        frame_decoder,
        shared,
        on_frame,
        original_address,
        update,
        frames_in_window,
        stat_window_start,
    );
    Ok(())
}

/// Actualiza la medición de FPS evitando divisiones distorsionadas tras pausas de pantalla estática.
fn update_fps_window(
    guard: &mut SharedSessionState,
    frames_in_window: &mut u32,
    stat_window_start: &mut Instant,
) {
    let now = Instant::now();
    guard.last_frame_at = Some(now);
    let elapsed = stat_window_start.elapsed().as_secs_f32();
    if elapsed >= 2.0 && *frames_in_window <= 1 {
        guard.fps = 1.0;
        *frames_in_window = 0;
        *stat_window_start = now;
    } else if elapsed >= 1.0 {
        guard.fps = (*frames_in_window as f32) / elapsed;
        *frames_in_window = 0;
        *stat_window_start = now;
    }
}

fn is_password_error(reason: &str) -> bool {
    let lower = reason.to_lowercase();
    lower.contains("contraseña")
        || lower.contains("contrasena")
        || lower.contains("pin")
        || lower.contains("password")
        || lower.contains("autenticación")
        || lower.contains("autenticacion")
}

/// Calcula el enfriamiento antes de reintentar promoción a QUIC directo tras un fallo.
/// Devuelve `None` a partir del 3.er fallo consecutivo para permanecer estable en Relay E2E.
fn direct_probe_cooldown(fail_count: u32) -> Option<Duration> {
    match fail_count {
        0 => Some(Duration::ZERO),
        1 => Some(Duration::from_secs(30)),
        2 => Some(Duration::from_secs(120)),
        _ => None,
    }
}

/// Duración mínima en QUIC directo para considerar la ruta sana y reiniciar fallos previos.
const DIRECT_HEALTHY_RESET_SECS: u64 = 120;

#[allow(clippy::too_many_arguments)]
async fn session_supervisor(
    mut req: ConnectRequest,
    mut cmd_rx: mpsc::Receiver<SessionCmd>,
    shared: &Arc<Mutex<SharedSessionState>>,
    on_frame: &dyn FrameSink,
    audio_player: Arc<AudioPlayer>,
    h264_passthrough: Arc<AtomicBool>,
    last_synced_locks: SharedLockStates,
    clipboard: Arc<SessionClipboardSync>,
) {
    let mut attempt: u32 = 0;
    let session_start = Instant::now();
    let original_address = req.original_address.clone();
    let mut direct_override: Option<(String, Option<Endpoint>)> = None;
    let mut direct_fail_count: u32 = 0;
    let mut direct_cooldown_until: Option<Instant> = None;

    loop {
        let is_direct_attempt = direct_override.is_some();
        let direct_started_at = is_direct_attempt.then(Instant::now);
        let allow_direct_probe = direct_probe_cooldown(direct_fail_count).is_some()
            && direct_cooldown_until.is_none_or(|until| Instant::now() >= until);

        let prebound_ep = if let Some((ref direct, ref mut ep_opt)) = direct_override {
            req.address = direct.clone();
            ep_opt.take()
        } else {
            req.address = original_address.clone();
            None
        };

        let res = run_single_session(
            &mut req,
            &mut cmd_rx,
            shared,
            on_frame,
            session_start,
            Arc::clone(&audio_player),
            Arc::clone(&h264_passthrough),
            Arc::clone(&last_synced_locks),
            Arc::clone(&clipboard),
            prebound_ep,
            allow_direct_probe,
        )
        .await;

        match res {
            Ok(SessionExit::UserRequested) => {
                if let Ok(mut guard) = shared.lock() {
                    guard.status = "disconnected".to_string();
                }
                break;
            }
            Ok(SessionExit::SwitchToDirect {
                addr: direct_addr,
                prebound_endpoint,
            }) => {
                info!("Promoviendo sesión Relay a ruta directa en {direct_addr}");
                direct_override = Some((direct_addr, prebound_endpoint));
                attempt = 0;
                continue;
            }
            Ok(SessionExit::AuthFailed(reason)) => {
                if let Ok(mut guard) = shared.lock() {
                    guard.status = if is_password_error(&reason) {
                        "auth_required".to_string()
                    } else {
                        "disconnected".to_string()
                    };
                    guard.error = Some(reason);
                }
                break;
            }
            Err(err) => {
                if direct_override.take().is_some() {
                    let stayed_healthy = direct_started_at
                        .is_some_and(|t| t.elapsed() >= Duration::from_secs(DIRECT_HEALTHY_RESET_SECS));
                    direct_fail_count = if stayed_healthy {
                        1
                    } else {
                        direct_fail_count.saturating_add(1)
                    };
                    match direct_probe_cooldown(direct_fail_count) {
                        Some(wait) => {
                            direct_cooldown_until = Some(Instant::now() + wait);
                            warn!(
                                "Ruta directa QUIC caída ({err:#}); regresando a Relay automático (enfriamiento directo: {}s, fallo #{direct_fail_count})",
                                wait.as_secs()
                            );
                        }
                        None => {
                            direct_cooldown_until = None;
                            warn!(
                                "Ruta directa QUIC inestable ({err:#}); manteniendo Relay E2E el resto de la sesión"
                            );
                        }
                    }
                    attempt = 0;
                    continue;
                }
                attempt += 1;
                req.block_remote_input = false;
                let backoff_ms: u64 = match attempt {
                    1 => 500,
                    2 => 1_500,
                    3 => 3_000,
                    _ => 5_000,
                };
                warn!("Conexión interrumpida ({err:#}); reintentando en {backoff_ms}ms");
                if let Ok(mut guard) = shared.lock() {
                    guard.status = "reconnecting".to_string();
                    guard.error = Some(format!("{err}"));
                    guard.remote_uipi_blocked = false;
                    guard.peer_supports_chat = false;
                    guard.host_version = 0;
                }

                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(backoff_ms)) => {}
                    cmd = cmd_rx.recv() => {
                        match cmd {
                            Some(SessionCmd::Disconnect) | None => {
                                if let Ok(mut guard) = shared.lock() {
                                    guard.status = "disconnected".to_string();
                                }
                                break;
                            }
                            Some(SessionCmd::UpdateSettings(s)) => req.settings = s,
                            Some(SessionCmd::SetStreamScale(s)) => req.stream_scale = s.clamp(50, 100),
                            Some(SessionCmd::SelectMonitor(m)) => req.monitor_index = m,
                            Some(SessionCmd::SetAudioEnabled(en)) => {
                                req.audio_enabled = en;
                                audio_player.set_muted(!en);
                            }
                            Some(SessionCmd::SetH264Passthrough(en)) => {
                                req.h264_passthrough = en;
                                h264_passthrough.store(en, Ordering::Relaxed);
                            }
                            _ => {}
                        }
                    }
                }
            }
        }
    }
}

#[derive(Debug)]
struct TofuCertVerifier {
    expected_fingerprint: Option<String>,
    observed_fingerprint: Arc<Mutex<Option<String>>>,
}

impl ServerCertVerifier for TofuCertVerifier {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp_response: &[u8],
        _now: UnixTime,
    ) -> std::result::Result<ServerCertVerified, rustls::Error> {
        let fp = format_sha256(end_entity.as_ref());
        if let Some(expected) = &self.expected_fingerprint {
            if !expected.eq_ignore_ascii_case(&fp) {
                return Err(rustls::Error::General(format!(
                    "Huella TLS cambió (posible MITM). Esperada: {expected}, recibida: {fp}"
                )));
            }
        }
        if let Ok(mut guard) = self.observed_fingerprint.lock() {
            *guard = Some(fp);
        }
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> std::result::Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &rustls::crypto::ring::default_provider().signature_verification_algorithms,
        )
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        rustls::crypto::ring::default_provider()
            .signature_verification_algorithms
            .supported_schemes()
    }
}

fn build_quic_client_config(
    expected_fingerprint: Option<String>,
    observed_fp: Arc<Mutex<Option<String>>>,
) -> Result<ClientConfig> {
    let verifier = Arc::new(TofuCertVerifier {
        expected_fingerprint,
        observed_fingerprint: observed_fp,
    });

    let mut tls = rustls::ClientConfig::builder()
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    tls.alpn_protocols = vec![ALPN_PROTOCOL.to_vec()];

    let quic_crypto = quinn::crypto::rustls::QuicClientConfig::try_from(tls)?;
    let mut client_cfg = ClientConfig::new(Arc::new(quic_crypto));
    let mut transport = TransportConfig::default();
    transport.keep_alive_interval(Some(Duration::from_secs(5)));
    transport.max_idle_timeout(Some(VarInt::from_u32(60_000).into()));
    transport.receive_window(VarInt::from_u32(32 * 1024 * 1024));
    transport.stream_receive_window(VarInt::from_u32(16 * 1024 * 1024));
    transport.send_window(32 * 1024 * 1024);
    transport.congestion_controller_factory(Arc::new(quinn::congestion::BbrConfig::default()));
    transport.mtu_discovery_config(Some(quinn::MtuDiscoveryConfig::default()));
    client_cfg.transport_config(Arc::new(transport));
    Ok(client_cfg)
}

/// Prueba en paralelo rutas directas LAN/Tailscale anunciadas por el host.
pub(crate) async fn probe_direct_quic(
    candidates: &[String],
    expected_fingerprint: Option<String>,
) -> Option<String> {
    let mut set = tokio::task::JoinSet::new();
    for raw in candidates {
        let Ok(addr) = raw.parse::<SocketAddr>() else {
            continue;
        };
        if addr.ip().is_loopback() {
            continue;
        }
        let raw_owned = raw.clone();
        let fp = expected_fingerprint.clone();
        set.spawn(async move {
            let observed = Arc::new(Mutex::new(None));
            let client_cfg = build_quic_client_config(fp, observed).ok()?;
            let bind_addr = match addr {
                SocketAddr::V4(_) => SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
                SocketAddr::V6(_) => {
                    SocketAddr::new(IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED), 0)
                }
            };
            let mut ep = Endpoint::client(bind_addr).ok()?;
            ep.set_default_client_config(client_cfg);
            let connecting = ep.connect(addr, "randydesk.local").ok()?;
            if let Ok(Ok(conn)) =
                tokio::time::timeout(Duration::from_millis(1400), connecting).await
            {
                conn.close(0u32.into(), b"probe");
                return Some(raw_owned);
            }
            None
        });
    }
    while let Some(res) = set.join_next().await {
        if let Ok(Some(winner)) = res {
            set.abort_all();
            return Some(winner);
        }
    }
    None
}

/// Descubre la IP:puerto pública STUN del cliente para coordinar hole punching P2P.
pub(crate) async fn discover_client_stun() -> Option<(std::net::UdpSocket, SocketAddr)> {
    tokio::task::spawn_blocking(|| {
        let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
        tune_udp_socket_buffers(&sock);
        let pub_addr = discover_public_addr_sync(&sock, Duration::from_millis(350))?;
        Some((sock, pub_addr))
    })
    .await
    .ok()
    .flatten()
}

/// Envía paquetes de hole punch desde `sock` hacia candidatos públicos y reutiliza el socket en Quinn.
pub(crate) async fn punch_and_connect_quic(
    sock: std::net::UdpSocket,
    candidates: &[String],
    expected_fingerprint: Option<String>,
) -> Option<(String, Endpoint)> {
    let addrs: Vec<(String, SocketAddr)> = candidates
        .iter()
        .filter_map(|raw| raw.parse::<SocketAddr>().ok().map(|sa| (raw.clone(), sa)))
        .filter(|(_, sa)| !sa.ip().is_loopback() && !is_private_or_cgnat(sa.ip()))
        .collect();
    if addrs.is_empty() {
        return None;
    }

    for _ in 0..8 {
        for (_, target) in &addrs {
            let _ = sock.send_to(P2P_PUNCH_MAGIC, *target);
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }

    let observed = Arc::new(Mutex::new(None));
    let client_cfg = build_quic_client_config(expected_fingerprint, observed).ok()?;
    let mut ep = Endpoint::new(
        quinn::EndpointConfig::default(),
        None,
        sock,
        Arc::new(quinn::TokioRuntime),
    )
    .ok()?;
    ep.set_default_client_config(client_cfg);

    let mut set = tokio::task::JoinSet::new();
    for (raw, addr) in addrs {
        let ep_clone = ep.clone();
        set.spawn(async move {
            let connecting = ep_clone.connect(addr, "randydesk.local").ok()?;
            if let Ok(Ok(conn)) =
                tokio::time::timeout(Duration::from_millis(2000), connecting).await
            {
                conn.close(0u32.into(), b"p2p-probe");
                return Some(raw);
            }
            None
        });
    }
    while let Some(res) = set.join_next().await {
        if let Ok(Some(winner)) = res {
            set.abort_all();
            return Some((winner, ep));
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
async fn run_single_session(
    req: &mut ConnectRequest,
    cmd_rx: &mut mpsc::Receiver<SessionCmd>,
    shared: &Arc<Mutex<SharedSessionState>>,
    on_frame: &dyn FrameSink,
    session_start: Instant,
    audio_player: Arc<AudioPlayer>,
    h264_passthrough: Arc<AtomicBool>,
    last_synced_locks: SharedLockStates,
    clipboard: Arc<SessionClipboardSync>,
    prebound_endpoint: Option<Endpoint>,
    allow_direct_probe: bool,
) -> Result<SessionExit> {
    if let Some(target_id) = parse_numeric_id(&req.address) {
        let Some(relay_url) = req.relay_url.clone() else {
            return Ok(SessionExit::AuthFailed(
                "Para conectar con un ID de 9 dígitos, configura primero la URL del servidor Relay en Ajustes."
                    .to_string(),
            ));
        };
        return crate::relay_session::run_relay_session(
            &relay_url,
            &target_id,
            req,
            cmd_rx,
            shared,
            on_frame,
            session_start,
            &audio_player,
            &h264_passthrough,
            &last_synced_locks,
            &clipboard,
            allow_direct_probe,
        )
        .await;
    }

    let addr: SocketAddr = tokio::net::lookup_host(&req.address)
        .await
        .with_context(|| format!("no se pudo resolver {}", req.address))?
        .next()
        .ok_or_else(|| anyhow!("dirección sin resultados DNS: {}", req.address))?;

    let observed_fp = Arc::new(Mutex::new(None));
    let client_cfg = build_quic_client_config(
        req.expected_fingerprint.clone(),
        Arc::clone(&observed_fp),
    )?;

    let mut endpoint = if let Some(ep) = prebound_endpoint {
        ep
    } else {
        let bind_addr = match addr {
            SocketAddr::V4(_) => SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), 0),
            SocketAddr::V6(_) => SocketAddr::new(IpAddr::V6(std::net::Ipv6Addr::UNSPECIFIED), 0),
        };
        let sock = std::net::UdpSocket::bind(bind_addr)?;
        tune_udp_socket_buffers(&sock);
        Endpoint::new(
            quinn::EndpointConfig::default(),
            None,
            sock,
            Arc::new(quinn::TokioRuntime),
        )?
    };
    endpoint.set_default_client_config(client_cfg);

    let conn = tokio::time::timeout(
        Duration::from_secs(10),
        endpoint.connect(addr, "randydesk.local")?,
    )
    .await
    .map_err(|_| anyhow!("tiempo de espera agotado conectando por QUIC directo a {addr}"))?
    .with_context(|| {
        format!(
            "sin respuesta en {addr} (si está en otra red usa su ID numérico vía Relay o revisa Firewall UDP)"
        )
    })?;

    let fingerprint = observed_fp.lock().ok().and_then(|g| g.clone());
    if req.expected_fingerprint.is_none() {
        req.expected_fingerprint = fingerprint.clone();
    }

    let (mut ctrl_send, mut ctrl_recv) = conn.open_bi().await?;
    let _ = ctrl_send.set_priority(10);
    write_msg(
        &mut ctrl_send,
        &ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        },
    )
    .await?;

    let (host_version, host_name, width, height, nonce) =
        match read_msg::<_, HostMsg>(&mut ctrl_recv).await? {
            HostMsg::AuthChallenge {
                version,
                nonce,
                host_name,
                width,
                height,
            } => {
                if !(MIN_PROTOCOL_VERSION..=PROTOCOL_VERSION).contains(&version) {
                    return Ok(SessionExit::AuthFailed(format!(
                        "Versión incompatible del host: {version}"
                    )));
                }
                (version, host_name, width, height, nonce)
            }
            other => return Err(anyhow!("respuesta inesperada al Hello: {other:?}")),
        };

    let proof = compute_proof(&nonce, &req.password);
    write_msg(&mut ctrl_send, &ClientMsg::AuthResponse { proof }).await?;

    match read_msg::<_, HostMsg>(&mut ctrl_recv).await? {
        HostMsg::AuthResult { ok: true, .. } => {}
        HostMsg::AuthResult {
            ok: false, reason, ..
        } => {
            return Ok(SessionExit::AuthFailed(
                reason.unwrap_or_else(|| "Contraseña o PIN incorrecto".to_string()),
            ));
        }
        other => return Err(anyhow!("respuesta inesperada a AuthResponse: {other:?}")),
    }

    write_msg(&mut ctrl_send, &ClientMsg::UpdateSettings(req.settings)).await?;
    let initial_scale = req.stream_scale.clamp(50, 100);
    if initial_scale != 100 {
        write_msg(&mut ctrl_send, &ClientMsg::SetStreamScale(initial_scale)).await?;
    }
    if req.monitor_index != 0 {
        write_msg(&mut ctrl_send, &ClientMsg::SelectMonitor(req.monitor_index)).await?;
    }
    if !req.audio_enabled {
        write_msg(&mut ctrl_send, &ClientMsg::SetAudioEnabled(false)).await?;
    }
    if req.block_remote_input {
        write_msg(&mut ctrl_send, &ClientMsg::SetBlockRemoteInput(true)).await?;
    }
    if host_version >= 9 {
        let (caps_lock, num_lock, scroll_lock) = read_local_lock_states();
        if let Ok(mut last) = last_synced_locks.lock() {
            *last = Some((caps_lock, num_lock, scroll_lock));
        }
        write_msg(
            &mut ctrl_send,
            &ClientMsg::Input(InputEvent::LockStates {
                caps_lock,
                num_lock,
                scroll_lock,
            }),
        )
        .await?;
    }

    let video_recv = conn
        .accept_uni()
        .await
        .context("el host no abrió stream de video")?;

    let use_dedicated_file_stream = host_version >= 7;
    let upload_chunk_size = if use_dedicated_file_stream {
        FILE_CHUNK_SIZE_DIRECT
    } else {
        FILE_CHUNK_SIZE
    };

    let (xfer_tx, mut legacy_xfer_rx, file_ctrl_tx, mut file_in_rx, _file_tasks) =
        if use_dedicated_file_stream {
            let (mut file_send, file_recv) = conn
                .accept_bi()
                .await
                .context("el host no abrió stream de archivos")?;
            let _ = file_send.set_priority(-10);

            let (xfer_tx, mut xfer_rx) = mpsc::channel::<ClientMsg>(16);
            let (file_ctrl_tx, mut file_ctrl_rx) = mpsc::channel::<ClientMsg>(64);
            let file_writer_task = tokio::spawn(async move {
                loop {
                    let fmsg = tokio::select! {
                        biased;
                        Some(ctrl_fmsg) = file_ctrl_rx.recv() => ctrl_fmsg,
                        Some(upload_fmsg) = xfer_rx.recv() => upload_fmsg,
                        else => break,
                    };
                    if write_msg(&mut file_send, &fmsg).await.is_err() {
                        break;
                    }
                }
            });

            let (file_in_tx, file_in_rx) = mpsc::channel::<HostMsg>(16);
            let file_reader_task = tokio::spawn(async move {
                let mut file_reader = FramedReader::new(file_recv);
                while let Ok(f_host_msg) = file_reader.read_msg::<HostMsg>().await {
                    if file_in_tx.send(f_host_msg).await.is_err() {
                        break;
                    }
                }
            });

            (
                xfer_tx,
                None,
                Some(file_ctrl_tx),
                Some(file_in_rx),
                AbortOnDrop(vec![file_writer_task, file_reader_task]),
            )
        } else {
            let (xfer_tx, xfer_rx) = mpsc::channel::<ClientMsg>(32);
            (xfer_tx, Some(xfer_rx), None, None, AbortOnDrop(Vec::new()))
        };

    record_recent_host(
        &req.original_address,
        &host_name,
        fingerprint.as_deref(),
        req.settings,
    );

    let is_wan_p2p = !is_private_or_cgnat(addr.ip()) && !addr.ip().is_loopback();
    if let Ok(mut guard) = shared.lock() {
        guard.status = "connected".to_string();
        guard.host_name = host_name;
        guard.error = None;
        guard.width = width;
        guard.height = height;
        guard.host_version = host_version;
        guard.max_clipboard_text_bytes = MAX_CLIPBOARD_TEXT_BYTES;
        guard.max_clipboard_image_bytes = MAX_CLIPBOARD_IMAGE_LAN_BYTES;
        guard.peer_supports_chat = host_version >= 9;
        guard.transport = if is_wan_p2p {
            "P2P directo".to_string()
        } else {
            "QUIC directo".to_string()
        };
    }
    info!("Sesión QUIC autenticada con {}", req.address);

    let (clip_in_tx, _clip_tasks) =
        spawn_clipboard_applier(clipboard, MAX_CLIPBOARD_TEXT_BYTES);

    let mut ctrl_reader = FramedReader::new(ctrl_recv);
    let mut video_reader = FramedReader::new(video_recv);
    let mut frame_decoder = FrameDecoder::new();
    let tracker = shared
        .lock()
        .map(|g| g.transfer_tracker.clone())
        .unwrap_or_default();
    let mut files = SessionFileBridge::with_tracker(tracker);
    let mut ping_ticker = tokio::time::interval(Duration::from_secs(2));
    ping_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut stat_window_start = Instant::now();
    let mut frames_in_window: u32 = 0;
    let mut last_counted_frame_id: Option<u64> = None;

    loop {
        tokio::select! {
            biased;
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(SessionCmd::Input(ev)) => {
                        write_msg(&mut ctrl_send, &ClientMsg::Input(ev)).await?;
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
                            write_msg(&mut ctrl_send, &ClientMsg::Input(ev)).await?;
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
                            write_msg(&mut ctrl_send, &ClientMsg::Input(ev)).await?;
                        }
                    }
                    Some(SessionCmd::ReleaseLegacyLockKey(ev)) => {
                        if let Some(ev) = legacy_lock_release_for_version(host_version, ev) {
                            write_msg(&mut ctrl_send, &ClientMsg::Input(ev)).await?;
                        }
                    }
                    Some(SessionCmd::UpdateSettings(settings)) => {
                        req.settings = settings;
                        write_msg(&mut ctrl_send, &ClientMsg::UpdateSettings(settings)).await?;
                    }
                    Some(SessionCmd::SetStreamScale(scale)) => {
                        let clamped = scale.clamp(50, 100);
                        req.stream_scale = clamped;
                        write_msg(&mut ctrl_send, &ClientMsg::SetStreamScale(clamped)).await?;
                    }
                    Some(SessionCmd::SelectMonitor(idx)) => {
                        req.monitor_index = idx;
                        write_msg(&mut ctrl_send, &ClientMsg::SelectMonitor(idx)).await?;
                    }
                    Some(SessionCmd::SetAudioEnabled(enabled)) => {
                        req.audio_enabled = enabled;
                        audio_player.set_muted(!enabled);
                        write_msg(&mut ctrl_send, &ClientMsg::SetAudioEnabled(enabled)).await?;
                    }
                    Some(SessionCmd::SetH264Passthrough(enabled)) => {
                        req.h264_passthrough = enabled;
                        h264_passthrough.store(enabled, Ordering::Relaxed);
                        write_msg(&mut ctrl_send, &ClientMsg::RequestKeyframe).await?;
                    }
                    Some(SessionCmd::SetBlockRemoteInput(blocked)) => {
                        req.block_remote_input = blocked;
                        write_msg(&mut ctrl_send, &ClientMsg::SetBlockRemoteInput(blocked)).await?;
                    }
                    Some(SessionCmd::LockWorkStation) => {
                        write_msg(&mut ctrl_send, &ClientMsg::LockWorkStation).await?;
                    }
                    Some(SessionCmd::SendSas) => {
                        write_msg(&mut ctrl_send, &ClientMsg::SendSas).await?;
                    }
                    Some(SessionCmd::RequestKeyframe) => {
                        write_msg(&mut ctrl_send, &ClientMsg::RequestKeyframe).await?;
                    }
                    Some(SessionCmd::RequestRemoteInstall) => {
                        write_msg(&mut ctrl_send, &ClientMsg::RequestRemoteInstall).await?;
                    }
                    Some(SessionCmd::ClipboardSet(text)) => {
                        if is_clipboard_text_within_limit(&text, MAX_CLIPBOARD_TEXT_BYTES) {
                            write_msg(&mut ctrl_send, &ClientMsg::ClipboardSet(text)).await?;
                        } else {
                            warn!(
                                "Texto de portapapeles excede techo LAN ({} bytes); omitido",
                                text.len()
                            );
                        }
                    }
                    Some(SessionCmd::ClipboardImage(payload)) => {
                        if host_version >= 9 {
                            write_msg(&mut ctrl_send, &ClientMsg::ClipboardImage(payload)).await?;
                        }
                    }
                    Some(SessionCmd::ClipboardGet) => {
                        write_msg(&mut ctrl_send, &ClientMsg::ClipboardGet).await?;
                    }
                    Some(SessionCmd::SendChat {
                        sender,
                        text,
                        timestamp_unix,
                    }) => {
                        if host_version >= 9 {
                            write_msg(
                                &mut ctrl_send,
                                &ClientMsg::ChatMessage {
                                    sender: sender.clone(),
                                    text: text.clone(),
                                    timestamp_unix,
                                },
                            )
                            .await?;
                            if let Ok(mut guard) = shared.lock() {
                                guard.push_chat_message(true, sender, text, timestamp_unix);
                            }
                        }
                    }
                    Some(SessionCmd::ListFiles { path, reply }) => {
                        let msg = files.begin_list(path, reply);
                        if let Some(ref fctrl_tx) = file_ctrl_tx {
                            let _ = fctrl_tx.send(msg).await;
                        } else {
                            write_msg(&mut ctrl_send, &msg).await?;
                        }
                    }
                    Some(SessionCmd::DownloadFile { remote_path, local_dir, reply }) => {
                        let msg = files.begin_download(remote_path, local_dir, reply);
                        if let Some(ref fctrl_tx) = file_ctrl_tx {
                            let _ = fctrl_tx.send(msg).await;
                        } else {
                            write_msg(&mut ctrl_send, &msg).await?;
                        }
                    }
                    Some(SessionCmd::UploadFile { local_path, mut remote_dir, reply }) => {
                        sanitize_upload_remote_dir(&mut remote_dir, host_version);
                        files.begin_upload_with_chunk_size(
                            local_path,
                            remote_dir,
                            upload_chunk_size,
                            xfer_tx.clone(),
                            reply,
                        );
                    }
                    Some(SessionCmd::CancelFileTransfer(transfer_id)) => {
                        if let Some(cancel_msg) = files.cancel_transfer(transfer_id) {
                            if let Some(ref fctrl_tx) = file_ctrl_tx {
                                let _ = fctrl_tx.send(cancel_msg).await;
                            } else {
                                write_msg(&mut ctrl_send, &cancel_msg).await?;
                            }
                        }
                    }
                    Some(SessionCmd::Disconnect) | None => {
                        let _ = write_msg(&mut ctrl_send, &ClientMsg::Disconnect).await;
                        conn.close(0u32.into(), b"cierre de usuario");
                        return Ok(SessionExit::UserRequested);
                    }
                }
            }
            ctrl_msg = ctrl_reader.read_msg::<HostMsg>() => {
                match ctrl_msg? {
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
                    other => {
                        files.handle_host_msg_async(other).await;
                    }
                }
            }
            video_msg = video_reader.read_msg::<HostMsg>() => {
                let msg = video_msg?;
                handle_video_frame(
                    &msg,
                    &mut frame_decoder,
                    &h264_passthrough,
                    shared,
                    on_frame,
                    &req.original_address,
                    session_start,
                    &mut frames_in_window,
                    &mut stat_window_start,
                    &mut last_counted_frame_id,
                )?;
            }
            legacy_fmsg = recv_opt(&mut legacy_xfer_rx) => {
                match legacy_fmsg {
                    Some(fmsg) => write_msg(&mut ctrl_send, &fmsg).await?,
                    None => legacy_xfer_rx = None,
                }
            }
            f_host_msg = recv_opt(&mut file_in_rx) => {
                match f_host_msg {
                    Some(msg) => files.handle_host_msg_async(msg).await,
                    None => file_in_rx = None,
                }
            }
            _ = ping_ticker.tick() => {
                let now_ms = session_start.elapsed().as_millis() as u64;
                write_msg(&mut ctrl_send, &ClientMsg::Ping(now_ms)).await?;
            }
        }
    }
}

pub(crate) struct AbortOnDrop(pub(crate) Vec<tokio::task::JoinHandle<()>>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        for handle in &self.0 {
            handle.abort();
        }
    }
}

async fn recv_opt<T>(rx: &mut Option<mpsc::Receiver<T>>) -> Option<T> {
    match rx {
        Some(r) => r.recv().await,
        None => std::future::pending().await,
    }
}

/// Limpia el marcador `DROP_AT_PREFIX` si el host remoto usa protocolo `< 8` (retrocompatibilidad `<= v1.0.15`).
pub(crate) fn sanitize_upload_remote_dir(remote_dir: &mut String, host_version: u16) {
    if host_version < 8 && remote_dir.starts_with(randydesk_proto::DROP_AT_PREFIX) {
        remote_dir.clear();
    }
}

/// Mapea una forma de cursor del protocolo (`CursorKind`) al nombre CSS estándar.
pub fn cursor_kind_to_css(kind: CursorKind) -> &'static str {
    match kind {
        CursorKind::Default => "default",
        CursorKind::Text => "text",
        CursorKind::PointingHand => "pointer",
        CursorKind::Crosshair => "crosshair",
        CursorKind::Move => "move",
        CursorKind::ResizeHorizontal => "ew-resize",
        CursorKind::ResizeVertical => "ns-resize",
        CursorKind::ResizeNeSw => "nesw-resize",
        CursorKind::ResizeNwSe => "nwse-resize",
        CursorKind::NotAllowed => "not-allowed",
        CursorKind::Wait => "wait",
        CursorKind::Progress => "progress",
        CursorKind::Hidden => "none",
    }
}

/// Parsea el nombre de códec enviado desde la UI (`"Jpeg"`, `"H264"`, `"Lz4Rgba"`).
pub fn parse_codec(raw: &str) -> CodecKind {
    match raw.trim().to_ascii_lowercase().as_str() {
        "h264" => CodecKind::H264,
        "lz4rgba" | "lz4" => CodecKind::Lz4Rgba,
        _ => CodecKind::Jpeg,
    }
}

fn format_sha256(der: &[u8]) -> String {
    let digest = Sha256::digest(der);
    digest
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_all_cursor_kinds_to_standard_css() {
        let cases = [
            (CursorKind::Default, "default"),
            (CursorKind::Text, "text"),
            (CursorKind::PointingHand, "pointer"),
            (CursorKind::Crosshair, "crosshair"),
            (CursorKind::Move, "move"),
            (CursorKind::ResizeHorizontal, "ew-resize"),
            (CursorKind::ResizeVertical, "ns-resize"),
            (CursorKind::ResizeNeSw, "nesw-resize"),
            (CursorKind::ResizeNwSe, "nwse-resize"),
            (CursorKind::NotAllowed, "not-allowed"),
            (CursorKind::Wait, "wait"),
            (CursorKind::Progress, "progress"),
            (CursorKind::Hidden, "none"),
        ];
        for (kind, expected) in cases {
            assert_eq!(cursor_kind_to_css(kind), expected);
        }
    }

    #[test]
    fn direct_probe_cooldown_escalates_and_disables_flapping_route() {
        assert_eq!(direct_probe_cooldown(0), Some(Duration::ZERO));
        assert_eq!(direct_probe_cooldown(1), Some(Duration::from_secs(30)));
        assert_eq!(direct_probe_cooldown(2), Some(Duration::from_secs(120)));
        assert_eq!(direct_probe_cooldown(3), None);
        assert_eq!(direct_probe_cooldown(10), None);
    }

    #[test]
    fn unique_frame_counter_deduplicates_chunked_relay_frames() {
        let mut last_id = None;
        let mut count = 0u32;
        for _ in 0..6 {
            count_unique_frame(Some(42), &mut last_id, &mut count);
        }
        assert_eq!(count, 1, "6 lotes del mismo frame_id deben contar como 1 cuadro real");
        count_unique_frame(Some(43), &mut last_id, &mut count);
        count_unique_frame(Some(44), &mut last_id, &mut count);
        assert_eq!(count, 3);
    }

    #[test]
    fn shared_session_state_initializes_and_propagates_privilege_fields() {
        let mut st = SharedSessionState::connecting("PC-Remota".to_string());
        let initial = st.to_dto();
        assert_eq!(initial.remote_is_system, None);
        assert_eq!(initial.remote_is_elevated, None);
        assert!(!initial.remote_uipi_blocked);

        st.remote_is_system = Some(false);
        st.remote_is_elevated = Some(true);
        st.remote_uipi_blocked = true;
        let updated = st.to_dto();
        assert_eq!(updated.remote_is_system, Some(false));
        assert_eq!(updated.remote_is_elevated, Some(true));
        assert!(updated.remote_uipi_blocked);
    }

    #[test]
    fn strips_drop_at_marker_only_for_hosts_older_than_v8() {
        let marker = randydesk_proto::encode_drop_at_dir(0.4, 0.6);

        let mut legacy = marker.clone();
        sanitize_upload_remote_dir(&mut legacy, 7);
        assert!(legacy.is_empty(), "hosts v7 deben recibir carpeta por defecto");

        let mut modern = marker.clone();
        sanitize_upload_remote_dir(&mut modern, 8);
        assert_eq!(modern, marker, "hosts v8 conservan el marcador de coordenadas");

        let mut explicit = r"C:\Users\Demo\Downloads".to_string();
        sanitize_upload_remote_dir(&mut explicit, 7);
        assert_eq!(
            explicit, r"C:\Users\Demo\Downloads",
            "rutas reales explícitas no deben limpiarse en hosts legados"
        );
    }

    #[test]
    fn lock_state_helpers_gate_protocol_v9_and_preserve_legacy_fallback() {
        let legacy_key = InputEvent::Key {
            vk: 0x14,
            scan: 0x3A,
            extended: false,
            down: true,
        };
        let legacy_release = InputEvent::Key {
            vk: 0x14,
            scan: 0x3A,
            extended: false,
            down: false,
        };

        // Hosts < v9 ignoran LockStates y conservan tecla física + KeyUp
        assert_eq!(lock_states_input_if_supported(8, true, false, false), None);
        assert_eq!(
            lock_key_input_for_version(8, true, false, false, Some(legacy_key.clone())),
            Some(legacy_key.clone())
        );
        assert_eq!(
            legacy_lock_release_for_version(8, legacy_release.clone()),
            Some(legacy_release.clone())
        );

        // Hosts >= v9 reciben LockStates absoluto e ignoran KeyUp legado
        let expected = InputEvent::LockStates {
            caps_lock: true,
            num_lock: true,
            scroll_lock: false,
        };
        assert_eq!(
            lock_states_input_if_supported(9, true, true, false),
            Some(expected.clone())
        );
        assert_eq!(
            lock_key_input_for_version(9, true, true, false, Some(legacy_key)),
            Some(expected)
        );
        assert_eq!(legacy_lock_release_for_version(9, legacy_release), None);
    }

    #[test]
    fn session_chat_ring_sanitizes_and_caps_at_200_messages() {
        let mut st = SharedSessionState::connecting("Equipo-Demo".to_string());
        assert!(!st.to_dto().peer_supports_chat);
        assert!(st.push_chat_message(true, "Técnico".into(), "   ".into(), 100).is_none());

        for i in 0..205u64 {
            let msg = st
                .push_chat_message(i % 2 == 0, "".into(), format!("Mensaje #{i}"), 1_700_000_000 + i)
                .expect("debe registrar mensaje");
            assert_eq!(msg.id, i + 1);
            assert_eq!(msg.sender, if i % 2 == 0 { "Técnico" } else { "Cliente" });
        }

        let dto = st.to_dto();
        assert_eq!(dto.chat_messages.len(), MAX_CHAT_HISTORY);
        assert_eq!(dto.chat_messages.first().map(|m| m.id), Some(6));
        assert_eq!(dto.chat_messages.last().map(|m| m.id), Some(205));
    }

    #[test]
    fn client_clipboard_state_clears_pending_files_on_remote_copy_or_data() {
        let mut cb = ClientClipboardState {
            watcher: ClipboardWatcher::new(),
            local_clipboard_is_newest: true,
            pending_local_files: vec![PathBuf::from(r"C:\demo.txt")],
            suppressed_paste_at: None,
            initial_paste_sync_pending: true,
        };
        cb.mark_remote_copy_intent();
        assert!(!cb.local_clipboard_is_newest);
        assert!(cb.pending_local_files.is_empty());
        assert!(!cb.initial_paste_sync_pending);

        cb.local_clipboard_is_newest = true;
        cb.initial_paste_sync_pending = true;
        cb.pending_local_files.push(PathBuf::from(r"C:\a.png"));
        cb.mark_remote_text_applied("texto remoto");
        assert!(!cb.local_clipboard_is_newest);
        assert!(cb.pending_local_files.is_empty());
        assert!(!cb.initial_paste_sync_pending);

        cb.local_clipboard_is_newest = true;
        cb.initial_paste_sync_pending = true;
        cb.pending_local_files.push(PathBuf::from(r"C:\b.png"));
        cb.mark_remote_image_applied(0x1234_5678);
        assert!(!cb.local_clipboard_is_newest);
        assert!(cb.pending_local_files.is_empty());
        assert!(!cb.initial_paste_sync_pending);
    }

    #[test]
    fn clipboard_applier_runs_without_background_outbound_watcher() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio rt");
        rt.block_on(async {
            let sync = Arc::new(SessionClipboardSync::new());
            let (_in_tx, guard) =
                spawn_clipboard_applier(Arc::clone(&sync), MAX_CLIPBOARD_TEXT_RELAY_BYTES);
            // Solo existe la tarea receptora (remoto -> local); nunca un vigilante saliente en segundo plano.
            assert_eq!(guard.0.len(), 1);
            assert!(sync.lock_state().expect("state").initial_paste_sync_pending);
        });
    }

    #[test]
    fn enforces_clipboard_text_limits_for_relay_and_lan() {
        assert!(!is_clipboard_text_within_limit("", MAX_CLIPBOARD_TEXT_RELAY_BYTES));
        assert!(is_clipboard_text_within_limit(
            &"a".repeat(MAX_CLIPBOARD_TEXT_RELAY_BYTES),
            MAX_CLIPBOARD_TEXT_RELAY_BYTES
        ));
        assert!(!is_clipboard_text_within_limit(
            &"a".repeat(MAX_CLIPBOARD_TEXT_RELAY_BYTES + 1),
            MAX_CLIPBOARD_TEXT_RELAY_BYTES
        ));
        assert!(is_clipboard_text_within_limit(
            &"a".repeat(MAX_CLIPBOARD_TEXT_BYTES),
            MAX_CLIPBOARD_TEXT_BYTES
        ));
        assert!(!is_clipboard_text_within_limit(
            &"a".repeat(MAX_CLIPBOARD_TEXT_BYTES + 1),
            MAX_CLIPBOARD_TEXT_BYTES
        ));
    }

    #[test]
    fn clipboard_poll_lock_serializes_inflight_sync_fifo_before_ctrl_v() {
        let sync = Arc::new(SessionClipboardSync::new());
        // Simula sesión ya inicializada (sin sincronización inicial pendiente del portapapeles real del SO).
        sync.lock_state().expect("state").initial_paste_sync_pending = false;
        let (tx, mut rx) = mpsc::channel::<SessionCmd>(16);

        // Simula al vigilante 250 ms manteniendo `poll_lock` mientras codifica y encola ClipboardSet.
        let poll_guard = sync.poll_lock.lock().expect("poll_lock");

        let sync_for_paste = Arc::clone(&sync);
        let tx_for_paste = tx.clone();
        let paste_thread = std::thread::spawn(move || {
            sync_for_paste.poll_and_enqueue(
                &tx_for_paste,
                SessionClipboardCaps {
                    host_version: 9,
                    max_text_bytes: MAX_CLIPBOARD_TEXT_RELAY_BYTES,
                    max_image_bytes: MAX_CLIPBOARD_IMAGE_RELAY_BYTES,
                },
            );
            let _ = tx_for_paste.try_send(SessionCmd::Input(InputEvent::Key {
                vk: 0x56,
                scan: 0x2F,
                extended: false,
                down: true,
            }));
        });

        // Permite que el hilo de Ctrl+V quede esperando en `poll_lock`, luego encola ClipboardSet y libera.
        std::thread::sleep(Duration::from_millis(25));
        tx.try_send(SessionCmd::ClipboardSet("texto en vuelo".to_string()))
            .expect("encolar ClipboardSet");
        drop(poll_guard);

        paste_thread.join().expect("join paste_thread");

        match rx.try_recv().expect("primer comando FIFO") {
            SessionCmd::ClipboardSet(t) => assert_eq!(t, "texto en vuelo"),
            _ => panic!("ClipboardSet debe salir estrictamente antes que KeyV"),
        }
        match rx.try_recv().expect("segundo comando FIFO") {
            SessionCmd::Input(InputEvent::Key { vk: 0x56, down: true, .. }) => {}
            _ => panic!("KeyV debe salir estrictamente después de ClipboardSet"),
        }
    }

    #[test]
    fn handle_video_frame_publishes_gpu_surface_across_h264_and_lz4_switch() {
        use crate::NativeFrameSink;
        use openh264::encoder::{Encoder as OpenH264Encoder, EncoderConfig};
        use openh264::formats::{RgbSliceU8, YUVBuffer};
        use randydesk_proto::EncodedTile;

        let shared = Arc::new(Mutex::new(SharedSessionState::connecting("GPU-Test".into())));
        let mut decoder = FrameDecoder::new();
        let passthrough = AtomicBool::new(false);
        let notify_count = Arc::new(AtomicU64::new(0));
        let notify_ref = Arc::clone(&notify_count);
        let sink = NativeFrameSink::new(move |_w, _h, _seq| {
            notify_ref.fetch_add(1, Ordering::Relaxed);
        });

        let w = 160u32;
        let h = 120u32;
        let mut rgb = Vec::with_capacity((w * h * 3) as usize);
        for _ in 0..(w * h) {
            rgb.extend_from_slice(&[20u8, 190, 60]);
        }
        let yuv = YUVBuffer::from_rgb_source(RgbSliceU8::new(&rgb, (w as usize, h as usize)));
        let mut enc = OpenH264Encoder::with_api_config(
            openh264::OpenH264API::from_source(),
            EncoderConfig::new(),
        )
        .expect("OpenH264 encoder");

        let mut frames_in_window = 0u32;
        let mut stat_window = Instant::now();
        let mut last_id = None;
        let session_start = Instant::now();

        for i in 1..=3u64 {
            let annexb = enc.encode(&yuv).expect("encode H264").to_vec();
            let msg = HostMsg::VideoFrame {
                frame_id: i,
                width: w,
                height: h,
                full_refresh: i == 1,
                tiles: vec![EncodedTile {
                    x: 0,
                    y: 0,
                    width: w,
                    height: h,
                    codec: CodecKind::H264,
                    data: annexb,
                }],
            };
            handle_video_frame(
                &msg,
                &mut decoder,
                &passthrough,
                &shared,
                &sink,
                "127.0.0.1:21118",
                session_start,
                &mut frames_in_window,
                &mut stat_window,
                &mut last_id,
            )
            .expect("handle_video_frame H264");
        }

        let seq_after_h264 = {
            let g = shared.lock().expect("shared");
            assert!(g.frame_seq >= 1, "debe haber decodificado al menos un frame H.264");
            if is_gpu_surface_supported() {
                let slot = g
                    .last_gpu_surface
                    .as_ref()
                    .expect("debe haber publicado SharedDxgiSlot tras H.264");
                assert_eq!((slot.width(), slot.height()), (w, h));
                assert!(g.gpu_surface_seq >= 1);
            }
            g.gpu_surface_seq
        };

        // Cambiar a LZ4 en caliente: debe actualizar también la superficie GPU compartida sin parpadeo.
        let raw_lz4 = vec![128u8; (w * h * 4) as usize];
        let lz4_msg = HostMsg::VideoFrame {
            frame_id: 10,
            width: w,
            height: h,
            full_refresh: true,
            tiles: vec![EncodedTile {
                x: 0,
                y: 0,
                width: w,
                height: h,
                codec: CodecKind::Lz4Rgba,
                data: lz4_flex::compress_prepend_size(&raw_lz4),
            }],
        };
        handle_video_frame(
            &lz4_msg,
            &mut decoder,
            &passthrough,
            &shared,
            &sink,
            "127.0.0.1:21118",
            session_start,
            &mut frames_in_window,
            &mut stat_window,
            &mut last_id,
        )
        .expect("handle_video_frame LZ4");

        let g = shared.lock().expect("shared");
        if is_gpu_surface_supported() {
            assert!(
                g.gpu_surface_seq > seq_after_h264,
                "LZ4 debe avanzar gpu_surface_seq sobre la misma superficie compartida"
            );
            assert!(g.last_gpu_surface.is_some());
        }
        assert!(notify_count.load(Ordering::Relaxed) >= 2);
    }
}
