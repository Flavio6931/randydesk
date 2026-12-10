//! Gestión de sesiones QUIC entrantes: autenticación, stream de control y streaming de video.

use crate::capture::{MonitorGeometry, ScreenCapturer};
use crate::chat::HostChatHub;
use crate::clipboard::{self, ClipboardChange};
use crate::encoder::TileEncoder;
use crate::h264_codec::H264FrameEncoder;
use crate::input;
use crate::video_qos::{spf_for_fps, FramePacer, VideoQoS, WinTimerResolutionGuard};
use anyhow::{anyhow, Context, Result};
use quinn::{Connection, Endpoint};
use randydesk_proto::{
    generate_nonce, read_msg, verify_proof, write_msg, ClientMsg, CodecKind, FramedReader, HostMsg,
    StreamSettings, FILE_CHUNK_SIZE_DIRECT, MIN_PROTOCOL_VERSION, PROTOCOL_VERSION,
};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tracing::{error, info, warn};

/// Máximo de sesiones remotas simultáneas permitidas por equipo anfitrión (QUIC + Relay).
pub const MAX_CONCURRENT_SESSIONS: usize = 4;

const AUTH_FAIL_WINDOW: Duration = Duration::from_secs(60);
const AUTH_MAX_FAILS_BEFORE_LOCK: u32 = 5;
const AUTH_BASE_LOCKOUT_SECS: u64 = 30;
const AUTH_MAX_LOCKOUT_SECS: u64 = 300;
const AUTH_FAIL_DELAY: Duration = Duration::from_millis(400);

#[derive(Debug, Clone)]
struct AuthFailureRecord {
    fails: u32,
    window_start: Instant,
    locked_until: Option<Instant>,
    lockout_level: u32,
}

/// Limitador en memoria anti-fuerza bruta con ventana de 60 s y backoff exponencial (`30s..300s`).
#[derive(Default)]
pub struct AuthRateLimiter {
    entries: Mutex<HashMap<String, AuthFailureRecord>>,
}

impl AuthRateLimiter {
    /// Crea un limitador aislado (útil para pruebas determinísticas).
    pub fn new() -> Self {
        Self::default()
    }

    /// Devuelve los segundos restantes de bloqueo si `key` está temporalmente bloqueado.
    pub fn check_locked(&self, key: &str) -> Option<u64> {
        self.check_locked_at(key, Instant::now())
    }

    pub(crate) fn check_locked_at(&self, key: &str, now: Instant) -> Option<u64> {
        let Ok(guard) = self.entries.lock() else {
            return None;
        };
        let rec = guard.get(key)?;
        let until = rec.locked_until?;
        if until > now {
            Some(until.duration_since(now).as_secs().max(1))
        } else {
            None
        }
    }

    /// Registra un fallo de autenticación; devuelve los segundos de bloqueo si superó el umbral.
    pub fn record_failure(&self, key: &str) -> Option<u64> {
        self.record_failure_at(key, Instant::now())
    }

    pub(crate) fn record_failure_at(&self, key: &str, now: Instant) -> Option<u64> {
        let Ok(mut guard) = self.entries.lock() else {
            return None;
        };
        if guard.len() > 256 {
            guard.retain(|_, v| {
                v.locked_until.is_some_and(|u| u > now)
                    || now.duration_since(v.window_start) <= AUTH_FAIL_WINDOW
            });
        }
        let rec = guard
            .entry(key.to_string())
            .or_insert_with(|| AuthFailureRecord {
                fails: 0,
                window_start: now,
                locked_until: None,
                lockout_level: 0,
            });
        if now.duration_since(rec.window_start) > AUTH_FAIL_WINDOW {
            rec.fails = 0;
            rec.window_start = now;
        }
        rec.fails = rec.fails.saturating_add(1);
        if rec.fails >= AUTH_MAX_FAILS_BEFORE_LOCK {
            let mult = 1u64.checked_shl(rec.lockout_level.min(4)).unwrap_or(16);
            let secs = (AUTH_BASE_LOCKOUT_SECS.saturating_mul(mult)).min(AUTH_MAX_LOCKOUT_SECS);
            rec.locked_until = Some(now + Duration::from_secs(secs));
            rec.lockout_level = rec.lockout_level.saturating_add(1);
            rec.fails = 0;
            rec.window_start = now;
            return Some(secs);
        }
        None
    }

    /// Reinicia el contador de fallos tras una autenticación válida.
    pub fn record_success(&self, key: &str) {
        if let Ok(mut guard) = self.entries.lock() {
            guard.remove(key);
        }
    }
}

/// Instancia global compartida del limitador anti-fuerza bruta entre QUIC y Relay.
pub(crate) fn global_auth_limiter() -> &'static AuthRateLimiter {
    static LIMITER: OnceLock<AuthRateLimiter> = OnceLock::new();
    LIMITER.get_or_init(AuthRateLimiter::new)
}

/// Consulta dimensiones iniciales del monitor objetivo sin asignar handles DXGI.
pub(crate) fn initial_monitor_dimensions(default_monitor: usize) -> (u32, u32) {
    let monitors = crate::capture::list_monitors();
    monitors
        .get(default_monitor)
        .or_else(|| monitors.first())
        .map(|m| (m.width.max(1), m.height.max(1)))
        .unwrap_or((1920, 1080))
}

/// Slot de último cuadro sin cola FIFO para evitar lag acumulado y preservar keyframes pendientes.
pub(crate) struct LatestFrameSlot {
    pending: Mutex<Option<HostMsg>>,
    closed: AtomicBool,
    notify: Notify,
}

impl LatestFrameSlot {
    /// Crea un nuevo slot vacío abierto para entrega de cuadros.
    pub(crate) fn new() -> Self {
        Self {
            pending: Mutex::new(None),
            closed: AtomicBool::new(false),
            notify: Notify::new(),
        }
    }

    /// Inserta el cuadro más reciente; devuelve `false` si el slot ya fue cerrado.
    ///
    /// Si había un cuadro pendiente sin enviar, combina los tiles (prevaleciendo los nuevos)
    /// y preserva `full_refresh = true` cuando el cuadro reemplazado era un keyframe.
    pub(crate) fn push(&self, mut msg: HostMsg) -> bool {
        if self.closed.load(Ordering::Acquire) {
            return false;
        }
        {
            let mut guard = match self.pending.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            if self.closed.load(Ordering::Acquire) {
                return false;
            }
            if let Some(prev) = guard.take() {
                merge_video_frames(prev, &mut msg);
            }
            *guard = Some(msg);
        }
        self.notify.notify_one();
        true
    }

    /// Espera y extrae el cuadro más reciente, o devuelve `None` si el slot cerró sin pendientes.
    pub(crate) async fn recv(&self) -> Option<HostMsg> {
        loop {
            let notified = self.notify.notified();
            if let Some(msg) = self.take_pending() {
                return Some(msg);
            }
            if self.closed.load(Ordering::Acquire) {
                return None;
            }
            notified.await;
        }
    }

    /// Marca el slot como cerrado, limpia cualquier cuadro pendiente y despierta al receptor.
    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        if let Ok(mut guard) = self.pending.lock() {
            *guard = None;
        }
        self.notify.notify_one();
        self.notify.notify_waiters();
    }

    /// Indica si ya hay un cuadro esperando ser enviado por la red.
    pub(crate) fn has_pending(&self) -> bool {
        self.pending
            .lock()
            .map(|g| g.is_some())
            .unwrap_or(false)
    }

    fn take_pending(&self) -> Option<HostMsg> {
        let mut guard = match self.pending.lock() {
            Ok(g) => g,
            Err(poisoned) => poisoned.into_inner(),
        };
        guard.take()
    }
}

fn merge_video_frames(prev: HostMsg, next: &mut HostMsg) {
    let HostMsg::VideoFrame {
        width: prev_w,
        height: prev_h,
        full_refresh: prev_full,
        tiles: prev_tiles,
        ..
    } = prev
    else {
        return;
    };

    let HostMsg::VideoFrame {
        width: next_w,
        height: next_h,
        full_refresh: next_full,
        tiles: next_tiles,
        ..
    } = next
    else {
        return;
    };

    let next_was_full = *next_full;
    if prev_full {
        *next_full = true;
    }

    let uses_h264 = prev_tiles.iter().any(|t| t.codec == CodecKind::H264)
        || next_tiles.iter().any(|t| t.codec == CodecKind::H264);
    if prev_w != *next_w || prev_h != *next_h || next_was_full || uses_h264 {
        return;
    }

    let mut merged = HashMap::with_capacity(prev_tiles.len() + next_tiles.len());
    for tile in prev_tiles {
        merged.insert((tile.x, tile.y), tile);
    }
    for tile in std::mem::take(next_tiles) {
        merged.insert((tile.x, tile.y), tile);
    }
    let mut out: Vec<_> = merged.into_values().collect();
    out.sort_unstable_by_key(|t| (t.y, t.x));
    *next_tiles = out;
}

/// Fábrica de capturadores de pantalla inyectable por índice de monitor.
pub type CapturerFactory = Arc<dyn Fn(usize) -> Result<Box<dyn ScreenCapturer>> + Send + Sync>;

/// Configuración compartida para ejecutar el servidor de sesiones del host.
#[derive(Clone)]
pub struct HostServerConfig {
    pub password: String,
    pub host_name: String,
    pub default_settings: StreamSettings,
    pub default_monitor: usize,
    pub capturer_factory: CapturerFactory,
    pub active_clients: Arc<AtomicUsize>,
    pub direct_endpoints: Vec<String>,
    /// Socket UDP compartido con `quinn::Endpoint` para emitir paquetes `P2P_PUNCH_MAGIC`.
    pub punch_socket: Option<Arc<std::net::UdpSocket>>,
    /// Concentrador de chat en vivo compartido entre sesiones activas y GUI/Named Pipe.
    pub chat_hub: Arc<HostChatHub>,
}

/// Guardia RAII para llevar el conteo exacto y acotado de sesiones activas en curso.
pub(crate) struct ActiveClientGuard {
    counter: Arc<AtomicUsize>,
}

impl ActiveClientGuard {
    /// Reserva atómicamente un cupo de sesión si `counter < max_sessions`.
    pub(crate) fn try_acquire(counter: Arc<AtomicUsize>, max_sessions: usize) -> Option<Self> {
        let mut current = counter.load(Ordering::Acquire);
        loop {
            if current >= max_sessions {
                return None;
            }
            match counter.compare_exchange_weak(
                current,
                current + 1,
                Ordering::AcqRel,
                Ordering::Acquire,
            ) {
                Ok(_) => return Some(Self { counter }),
                Err(actual) => current = actual,
            }
        }
    }
}

impl Drop for ActiveClientGuard {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Inicia el bucle de aceptación de conexiones QUIC hasta que se cierre el endpoint.
pub async fn accept_loop(endpoint: Endpoint, cfg: HostServerConfig) {
    while let Some(incoming) = endpoint.accept().await {
        let cfg_clone = cfg.clone();
        tokio::spawn(async move {
            match incoming.await {
                Ok(conn) => {
                    let remote = conn.remote_address();
                    info!("Nueva conexión entrante desde {remote}");
                    if let Err(err) = handle_connection(conn, cfg_clone).await {
                        warn!("Sesión con {remote} finalizada con error: {err:#}");
                    } else {
                        info!("Sesión con {remote} cerrada limpiamente");
                    }
                }
                Err(err) => warn!("Error completando handshake QUIC: {err}"),
            }
        });
    }
}

/// Atiende una conexión QUIC completa: control de cupo/rate-limit, autenticación previa a DXGI y streaming.
pub async fn handle_connection(conn: Connection, cfg: HostServerConfig) -> Result<()> {
    let peer_key = format!("quic:{}", conn.remote_address().ip());
    let (mut ctrl_send, mut ctrl_recv) = conn
        .accept_bi()
        .await
        .context("cliente cerró antes de abrir stream de control")?;
    let _ = ctrl_send.set_priority(10);

    let Some(_client_guard) =
        ActiveClientGuard::try_acquire(Arc::clone(&cfg.active_clients), MAX_CONCURRENT_SESSIONS)
    else {
        let _ = write_msg(
            &mut ctrl_send,
            &HostMsg::AuthResult {
                ok: false,
                reason: Some(format!(
                    "Límite de {MAX_CONCURRENT_SESSIONS} sesiones simultáneas alcanzado"
                )),
            },
        )
        .await;
        let _ = ctrl_send.finish();
        let _ = tokio::time::timeout(Duration::from_millis(200), conn.closed()).await;
        return Err(anyhow!("límite de sesiones simultáneas alcanzado"));
    };

    // 1. Saludo inicial del cliente
    let client_version = match read_msg::<_, ClientMsg>(&mut ctrl_recv).await? {
        ClientMsg::Hello { version }
            if (MIN_PROTOCOL_VERSION..=PROTOCOL_VERSION).contains(&version) =>
        {
            version
        }
        ClientMsg::Hello { version } => {
            let _ = write_msg(
                &mut ctrl_send,
                &HostMsg::AuthResult {
                    ok: false,
                    reason: Some(format!("Versión incompatible: {version}")),
                },
            )
            .await;
            let _ = ctrl_send.finish();
            let _ = tokio::time::timeout(Duration::from_millis(200), conn.closed()).await;
            return Err(anyhow!("versión de protocolo incompatible: {version}"));
        }
        other => {
            return Err(anyhow!("se esperaba ClientMsg::Hello, llegó {other:?}"));
        }
    };

    // 2. Verificar bloqueo anti-fuerza bruta ANTES de emitir reto o abrir capturador DXGI
    if !cfg.password.is_empty() {
        if let Some(wait_secs) = global_auth_limiter().check_locked(&peer_key) {
            let _ = write_msg(
                &mut ctrl_send,
                &HostMsg::AuthResult {
                    ok: false,
                    reason: Some(format!(
                        "Demasiados intentos fallidos. Espera {wait_secs}s e inténtalo de nuevo."
                    )),
                },
            )
            .await;
            let _ = ctrl_send.finish();
            let _ = tokio::time::timeout(Duration::from_millis(200), conn.closed()).await;
            return Err(anyhow!("autenticación bloqueada por rate-limit ({wait_secs}s)"));
        }
    }

    // 3. Emitir reto criptográfico usando geometría ligera (sin asignar DXGI aún)
    let (init_w, init_h) = initial_monitor_dimensions(cfg.default_monitor);
    let nonce = generate_nonce();

    write_msg(
        &mut ctrl_send,
        &HostMsg::AuthChallenge {
            version: PROTOCOL_VERSION,
            nonce,
            host_name: cfg.host_name.clone(),
            width: init_w,
            height: init_h,
        },
    )
    .await?;

    // 4. Verificar respuesta criptográfica ANTES de instanciar el capturador DXGI
    match read_msg::<_, ClientMsg>(&mut ctrl_recv).await? {
        ClientMsg::AuthResponse { proof } => {
            let auth_ok = cfg.password.is_empty() || verify_proof(&nonce, &cfg.password, &proof);
            if !auth_ok {
                let locked_secs = global_auth_limiter().record_failure(&peer_key);
                tokio::time::sleep(AUTH_FAIL_DELAY).await;
                let reason = match locked_secs {
                    Some(secs) => format!(
                        "Contraseña incorrecta. Demasiados intentos; espera {secs}s."
                    ),
                    None => "Contraseña o PIN incorrecto".to_string(),
                };
                write_msg(
                    &mut ctrl_send,
                    &HostMsg::AuthResult {
                        ok: false,
                        reason: Some(reason),
                    },
                )
                .await?;
                let _ = ctrl_send.finish();
                let _ = tokio::time::timeout(Duration::from_millis(200), conn.closed()).await;
                return Err(anyhow!("autenticación rechazada (contraseña incorrecta)"));
            }
            if !cfg.password.is_empty() {
                global_auth_limiter().record_success(&peer_key);
            }
        }
        other => {
            return Err(anyhow!(
                "se esperaba ClientMsg::AuthResponse, llegó {other:?}"
            ));
        }
    }

    let capturer = (cfg.capturer_factory)(cfg.default_monitor)?;
    let monitor = capturer.dimensions();

    write_msg(
        &mut ctrl_send,
        &HostMsg::AuthResult {
            ok: true,
            reason: None,
        },
    )
    .await?;

    if client_version >= 3 {
        let monitors = crate::capture::list_monitors();
        write_msg(
            &mut ctrl_send,
            &HostMsg::MonitorList {
                monitors,
                active_index: cfg.default_monitor as u8,
            },
        )
        .await?;
    }

    let is_system = crate::win_service::is_running_as_system();
    let is_elevated = input::is_process_elevated();
    let initial_uipi_blocked = if client_version >= 6 {
        let uipi_blocked = input::is_uipi_currently_blocked();
        write_msg(
            &mut ctrl_send,
            &HostMsg::PrivilegeState {
                is_system,
                is_elevated,
                uipi_blocked,
            },
        )
        .await?;
        uipi_blocked
    } else {
        false
    };

    // 4. Abrir stream dedicado unidireccional para video (sin Head-of-Line con control)
    let mut video_send = conn
        .open_uni()
        .await
        .context("no se pudo abrir stream unidireccional de video")?;
    let _ = video_send.set_priority(5);

    let active_monitor = Arc::new(Mutex::new(monitor));

    // 5. En protocolo >= v7 abrir bi-stream dedicado de archivos con prioridad mínima (-10)
    //    para maximizar velocidad LAN/SSD sin interferir nunca con mouse/teclado (10) ni video (5).
    let file_tasks_guard = if client_version >= 7 {
        let (mut file_send, file_recv) = conn
            .open_bi()
            .await
            .context("no se pudo abrir stream dedicado de archivos")?;
        let _ = file_send.set_priority(-10);
        // Materializa inmediatamente el stream en la red QUIC para que `conn.accept_bi()` del cliente no espere.
        write_msg(&mut file_send, &HostMsg::Pong(0))
            .await
            .context("no se pudo inicializar stream dedicado de archivos")?;

        let (ded_file_tx, mut ded_file_rx) = tokio::sync::mpsc::channel::<HostMsg>(16);
        let file_writer_task = tokio::spawn(async move {
            while let Some(msg) = ded_file_rx.recv().await {
                if write_msg(&mut file_send, &msg).await.is_err() {
                    break;
                }
            }
        });
        let file_active_monitor = Arc::clone(&active_monitor);
        let file_reader_task = tokio::spawn(async move {
            let mut file_mgr =
                crate::files::HostFileManager::with_chunk_size(FILE_CHUNK_SIZE_DIRECT);
            let mut file_reader = FramedReader::new(file_recv);
            while let Ok(msg) = file_reader.read_msg::<ClientMsg>().await {
                let geom = file_active_monitor.lock().map(|g| *g).unwrap_or(monitor);
                if let Some(unhandled) = file_mgr
                    .handle_client_msg_async_with_monitor(msg, &ded_file_tx, Some(geom))
                    .await
                {
                    warn!("Mensaje inesperado en stream dedicado de archivos: {unhandled:?}");
                }
            }
        });
        Some((AbortOnDrop(file_writer_task), AbortOnDrop(file_reader_task)))
    } else {
        None
    };

    let shared_settings = Arc::new(Mutex::new(cfg.default_settings));
    let scale_percent = Arc::new(AtomicU8::new(100));
    let force_keyframe = Arc::new(AtomicBool::new(true));
    let stop_flag = Arc::new(AtomicBool::new(false));
    let frame_slot = Arc::new(LatestFrameSlot::new());
    let video_qos = Arc::new(VideoQoS::new());
    let requested_monitor = Arc::new(AtomicU8::new(cfg.default_monitor as u8));
    let audio_enabled = Arc::new(AtomicBool::new(client_version >= 4));
    let (aux_tx, mut aux_rx) = tokio::sync::mpsc::channel::<HostMsg>(32);
    let (file_tx, mut file_rx) = tokio::sync::mpsc::channel::<HostMsg>(32);
    let (audio_tx, mut audio_rx) = tokio::sync::mpsc::channel::<HostMsg>(16);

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
        Arc::clone(&stop_flag),
        Arc::clone(&frame_slot),
        Arc::clone(&video_qos),
    );

    let audio_thread = if client_version >= 4 {
        Some(crate::audio::spawn_audio_capture_worker(
            Arc::clone(&audio_enabled),
            Arc::clone(&stop_flag),
            audio_tx,
        ))
    } else {
        None
    };

    // Escritor de video desacoplado con telemetría de duración para VideoQoS (ABR 30 FPS).
    let video_slot = Arc::clone(&frame_slot);
    let writer_qos = Arc::clone(&video_qos);
    let mut video_writer_task = tokio::spawn(async move {
        while let Some(frame_msg) = video_slot.recv().await {
            let started = Instant::now();
            write_msg(&mut video_send, &frame_msg).await?;
            writer_qos.record_send_duration(started.elapsed());
        }
        Ok::<(), anyhow::Error>(())
    });

    let priv_ctx = SessionPrivilegeCtx {
        client_version,
        is_system,
        is_elevated,
        last_uipi_blocked: initial_uipi_blocked,
        local_port: resolve_local_port(&cfg),
        password: cfg.password.clone(),
    };

    let session_res = run_session_loops(
        &conn,
        &mut ctrl_send,
        FramedReader::new(ctrl_recv),
        &mut video_writer_task,
        monitor,
        &active_monitor,
        &requested_monitor,
        &audio_enabled,
        &mut aux_rx,
        &file_tx,
        &mut file_rx,
        &mut audio_rx,
        &shared_settings,
        &scale_percent,
        &force_keyframe,
        priv_ctx,
        Arc::clone(&cfg.chat_hub),
    )
    .await;

    drop(file_tasks_guard);
    stop_flag.store(true, Ordering::Relaxed);
    frame_slot.close();
    video_writer_task.abort();
    let _ = capture_thread.join();
    if let Some(t) = audio_thread {
        let _ = t.join();
    }
    session_res
}

/// Guardia RAII para abortar tareas auxiliares (como el stream de archivos) al salir de la sesión.
struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

/// Guardia RAII para liberar una bandera booleana atómica aunque la tarea bloqueante retorne temprano.
pub(crate) struct ResetBoolGuard(pub(crate) Arc<AtomicBool>);

impl Drop for ResetBoolGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

/// Contexto de privilegios y configuración local para notificaciones UIPI y elevación remota.
struct SessionPrivilegeCtx {
    client_version: u16,
    is_system: bool,
    is_elevated: bool,
    last_uipi_blocked: bool,
    local_port: u16,
    password: String,
}

fn resolve_local_port(cfg: &HostServerConfig) -> u16 {
    cfg.punch_socket
        .as_ref()
        .and_then(|s| s.local_addr().ok())
        .map(|a| a.port())
        .or_else(|| {
            cfg.direct_endpoints
                .iter()
                .find_map(|ep| ep.parse::<std::net::SocketAddr>().ok().map(|sa| sa.port()))
        })
        .unwrap_or(randydesk_proto::DEFAULT_PORT)
}

#[allow(clippy::too_many_arguments)]
async fn run_session_loops(
    conn: &Connection,
    ctrl_send: &mut quinn::SendStream,
    mut ctrl_reader: FramedReader<quinn::RecvStream>,
    video_writer_task: &mut tokio::task::JoinHandle<Result<()>>,
    fallback_monitor: MonitorGeometry,
    active_monitor: &Arc<Mutex<MonitorGeometry>>,
    requested_monitor: &Arc<AtomicU8>,
    audio_enabled: &Arc<AtomicBool>,
    aux_rx: &mut tokio::sync::mpsc::Receiver<HostMsg>,
    file_tx: &tokio::sync::mpsc::Sender<HostMsg>,
    file_rx: &mut tokio::sync::mpsc::Receiver<HostMsg>,
    audio_rx: &mut tokio::sync::mpsc::Receiver<HostMsg>,
    shared_settings: &Arc<Mutex<StreamSettings>>,
    scale_percent: &Arc<AtomicU8>,
    force_keyframe: &Arc<AtomicBool>,
    mut priv_ctx: SessionPrivilegeCtx,
    chat_hub: Arc<HostChatHub>,
) -> Result<()> {
    let clip_watcher = Arc::new(Mutex::new(clipboard::ClipboardWatcher::new()));
    let clip_poll_busy = Arc::new(AtomicBool::new(false));
    let (clip_out_tx, mut clip_out_rx) = tokio::sync::mpsc::channel::<HostMsg>(8);
    let mut clip_ticker = tokio::time::interval(Duration::from_millis(300));
    clip_ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut chat_out_rx = chat_hub.subscribe_outbound();
    let mut chat_out_open = priv_ctx.client_version >= 9;
    let mut privilege_ticker =
        if priv_ctx.client_version >= 6 && !priv_ctx.is_system && !priv_ctx.is_elevated {
            let mut t = tokio::time::interval(Duration::from_millis(500));
            t.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            t.tick().await;
            Some(t)
        } else {
            None
        };
    let mut file_mgr = crate::files::HostFileManager::new();
    let mut input_block = crate::input_block::RemoteInputBlockGuard::new();

    loop {
        tokio::select! {
            biased;
            msg_res = ctrl_reader.read_msg::<ClientMsg>() => {
                match msg_res {
                    Ok(ClientMsg::Input(ev)) => {
                        let geom = active_monitor
                            .lock()
                            .map(|g| *g)
                            .unwrap_or(fallback_monitor);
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
                            if text.len() <= clipboard::MAX_CLIPBOARD_TEXT_BYTES {
                                guard.mark_applied(&text);
                                Some(text)
                            } else {
                                warn!(
                                    "Texto del portapapeles ({} B) excede el límite LAN ({} B); omitido en ClipboardGet",
                                    text.len(),
                                    clipboard::MAX_CLIPBOARD_TEXT_BYTES
                                );
                                None
                            }
                        })
                        .await
                        .ok()
                        .flatten();
                        if let Some(text) = text {
                            write_msg(ctrl_send, &HostMsg::ClipboardData(text)).await?;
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
                        let _ = chat_hub.push_from_technician(sender, text, timestamp_unix);
                    }
                    Ok(ClientMsg::Ping(ts)) => {
                        write_msg(ctrl_send, &HostMsg::Pong(ts)).await?;
                    }
                    Ok(ClientMsg::Disconnect) => {
                        conn.close(0u32.into(), b"cliente desconectado");
                        return Ok(());
                    }
                    Ok(ClientMsg::P2pPunch { .. }) => {
                        // Sesion ya establecida directamente por QUIC; no requiere punch.
                    }
                    Ok(ClientMsg::SetBlockRemoteInput(blocked)) => {
                        input_block.set_enabled(blocked);
                    }
                    Ok(ClientMsg::RequestRemoteInstall) => {
                        let req_port = priv_ctx.local_port;
                        let req_password = priv_ctx.password.clone();
                        tokio::task::spawn_blocking(move || {
                            let host_id = crate::relay_agent::load_or_create_host_id();
                            let relay_url = crate::relay_agent::active_relay_url()
                                .or_else(|| crate::win_service::load_service_config().relay_url);
                            if let Err(err) = crate::win_service::request_remote_install_elevated(
                                &host_id,
                                req_port,
                                &req_password,
                                relay_url.as_deref(),
                            ) {
                                warn!(
                                    "No se pudo solicitar instalación/elevación remota (QUIC): {err:#}"
                                );
                            }
                        });
                    }
                    Ok(other) => {
                        if priv_ctx.client_version < 7 {
                            let geom = active_monitor
                                .lock()
                                .map(|g| *g)
                                .unwrap_or(fallback_monitor);
                            if let Some(unhandled) =
                                file_mgr.handle_client_msg_with_monitor(other, file_tx, Some(geom))
                            {
                                warn!("Mensaje inesperado en sesión autenticada: {unhandled:?}");
                            }
                        } else {
                            warn!("Mensaje inesperado en stream de control v7+: {other:?}");
                        }
                    }
                    Err(err) => {
                        return Err(anyhow!("stream de control cerrado: {err}"));
                    }
                }
            }
            Some(aux_msg) = aux_rx.recv() => {
                write_msg(ctrl_send, &aux_msg).await?;
            }
            Some(file_msg) = file_rx.recv() => {
                write_msg(ctrl_send, &file_msg).await?;
            }
            Some(audio_msg) = audio_rx.recv() => {
                write_msg(ctrl_send, &audio_msg).await?;
            }
            Some(clip_msg) = clip_out_rx.recv() => {
                write_msg(ctrl_send, &clip_msg).await?;
            }
            chat_res = chat_out_rx.recv(), if chat_out_open => {
                match chat_res {
                    Ok(entry) => {
                        write_msg(
                            ctrl_send,
                            &HostMsg::ChatMessage {
                                sender: entry.sender,
                                text: entry.text,
                                timestamp_unix: entry.timestamp_unix,
                            },
                        )
                        .await?;
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(skipped)) => {
                        warn!("Chat saliente QUIC saturado ({skipped} mensajes omitidos)");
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
                        let tx = clip_out_tx.clone();
                        let allow_images = priv_ctx.client_version >= 9;
                        tokio::task::spawn_blocking(move || {
                            let _reset_busy = ResetBoolGuard(busy);
                            let change = {
                                let mut guard = watcher.lock().unwrap_or_else(|e| e.into_inner());
                                guard.poll_change_rich(false)
                            };
                            match change {
                                Some(ClipboardChange::Text(text)) => {
                                    let _ = tx.try_send(HostMsg::ClipboardData(text));
                                }
                                Some(ClipboardChange::Image(raw)) if allow_images => {
                                    if let Some(payload) = clipboard::encode_clipboard_image(
                                        &raw,
                                        clipboard::MAX_CLIPBOARD_IMAGE_LAN_BYTES,
                                    ) {
                                        let _ = tx.try_send(HostMsg::ClipboardImage(payload));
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
                if uipi_blocked != priv_ctx.last_uipi_blocked {
                    priv_ctx.last_uipi_blocked = uipi_blocked;
                    write_msg(
                        ctrl_send,
                        &HostMsg::PrivilegeState {
                            is_system: priv_ctx.is_system,
                            is_elevated: priv_ctx.is_elevated,
                            uipi_blocked,
                        },
                    )
                    .await?;
                }
            }
            video_res = &mut *video_writer_task => {
                match video_res {
                    Ok(Ok(())) => return Err(anyhow!("hilo de captura finalizado inesperadamente")),
                    Ok(Err(err)) => return Err(anyhow!("stream de video cerrado: {err}")),
                    Err(err) => return Err(anyhow!("tarea de video cancelada: {err}")),
                }
            }
        }
    }
}

struct SlotCloseGuard(Arc<LatestFrameSlot>);

impl Drop for SlotCloseGuard {
    fn drop(&mut self) {
        self.0.close();
    }
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_capture_worker(
    mut capturer: Box<dyn ScreenCapturer>,
    capturer_factory: CapturerFactory,
    initial_monitor: usize,
    active_monitor: Arc<Mutex<MonitorGeometry>>,
    requested_monitor: Arc<AtomicU8>,
    aux_tx: tokio::sync::mpsc::Sender<HostMsg>,
    emit_cursor: bool,
    shared_settings: Arc<Mutex<StreamSettings>>,
    scale_percent: Arc<AtomicU8>,
    force_keyframe: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
    frame_slot: Arc<LatestFrameSlot>,
    video_qos: Arc<VideoQoS>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        use randydesk_proto::CursorKind;
        let _slot_guard = SlotCloseGuard(Arc::clone(&frame_slot));
        let _timer_guard = WinTimerResolutionGuard::acquire_1ms();
        let mut pacer = FramePacer::new(Instant::now());
        let mut encoder = TileEncoder::new();
        let mut h264_encoder: Option<H264FrameEncoder> = None;
        let mut prev_codec = StreamSettings::default().codec;
        let mut current_monitor_idx = initial_monitor;
        let mut last_cursor = CursorKind::Default;
        let mut last_cursor_poll = Instant::now() - Duration::from_secs(1);
        let mut last_awake = Instant::now() - Duration::from_secs(60);
        while !stop_flag.load(Ordering::Relaxed) {
            if last_awake.elapsed() >= Duration::from_secs(30) {
                crate::power::keep_session_awake();
                last_awake = Instant::now();
            }

            let target_mon = requested_monitor.load(Ordering::Relaxed) as usize;
            if target_mon != current_monitor_idx {
                match (capturer_factory)(target_mon) {
                    Ok(new_cap) => {
                        let new_geom = new_cap.dimensions();
                        capturer = new_cap;
                        current_monitor_idx = target_mon;
                        if let Ok(mut g) = active_monitor.lock() {
                            *g = new_geom;
                        }
                        encoder.invalidate();
                        if let Some(h264) = h264_encoder.as_mut() {
                            h264.invalidate();
                        }
                        force_keyframe.store(true, Ordering::Relaxed);
                        let _ = aux_tx.try_send(HostMsg::MonitorList {
                            monitors: crate::capture::list_monitors(),
                            active_index: current_monitor_idx as u8,
                        });
                    }
                    Err(err) => {
                        warn!("No se pudo cambiar al monitor {target_mon}: {err:#}");
                        requested_monitor.store(current_monitor_idx as u8, Ordering::Relaxed);
                    }
                }
            }

            if emit_cursor && last_cursor_poll.elapsed() >= Duration::from_millis(50) {
                last_cursor_poll = Instant::now();
                let cur = crate::capture::query_system_cursor();
                if cur != last_cursor {
                    last_cursor = cur;
                    let _ = aux_tx.try_send(HostMsg::CursorShape(cur));
                }
            }
            let settings = shared_settings
                .lock()
                .map(|s| *s)
                .unwrap_or_default();
            if settings.codec != prev_codec {
                force_keyframe.store(true, Ordering::Relaxed);
                if settings.codec == CodecKind::H264 {
                    if let Some(h264) = h264_encoder.as_mut() {
                        h264.invalidate();
                    }
                } else {
                    encoder.invalidate();
                }
                prev_codec = settings.codec;
            }

            let scale = scale_percent.load(Ordering::Relaxed);
            let (effective_fps, bitrate_ratio) = video_qos.evaluate(settings.target_fps);
            let frame_budget = spf_for_fps(effective_fps);
            let effective_settings = StreamSettings {
                target_fps: effective_fps,
                ..settings
            };

            if frame_slot.has_pending() && !force_keyframe.load(Ordering::Relaxed) {
                video_qos.record_backpressure();
                std::thread::sleep(frame_budget.min(Duration::from_millis(16)));
                continue;
            }

            let timeout_ms = frame_budget.as_millis().min(33) as u32;
            match capturer.capture(timeout_ms) {
                Ok(Some(captured)) => {
                    let keyframe = force_keyframe.swap(false, Ordering::Relaxed);
                    let encode_res = if effective_settings.codec == CodecKind::H264 {
                        let h264 = h264_encoder.get_or_insert_with(H264FrameEncoder::new);
                        h264.encode_with_ratio(
                            &captured.bgra,
                            captured.width,
                            captured.height,
                            effective_settings,
                            scale,
                            keyframe,
                            bitrate_ratio,
                        )
                    } else {
                        encoder.encode_scaled(&captured, effective_settings, scale, keyframe)
                    };
                    match encode_res {
                        Ok(Some(msg)) => {
                            if !frame_slot.push(msg) {
                                break;
                            }
                        }
                        Ok(None) => {}
                        Err(err) => error!("Error codificando frame: {err:#}"),
                    }
                    capturer.recycle_buffer(captured.bgra);
                }
                Ok(None) => {
                    // Si el cliente pidió keyframe con pantalla estática, forzamos invalidación.
                    if force_keyframe.load(Ordering::Relaxed) {
                        if effective_settings.codec == CodecKind::H264 {
                            if let Some(h264) = h264_encoder.as_mut() {
                                h264.invalidate();
                            }
                        } else {
                            encoder.invalidate();
                        }
                    }
                }
                Err(err) => {
                    error!("Error en captura de pantalla: {err:#}");
                    std::thread::sleep(Duration::from_millis(200));
                }
            }

            if let Some(wait) = pacer.next_sleep_at(Instant::now(), effective_fps) {
                std::thread::sleep(wait);
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use randydesk_proto::{CodecKind, EncodedTile};

    fn make_frame(frame_id: u64, full_refresh: bool, coords: &[(u32, u32, u8)]) -> HostMsg {
        HostMsg::VideoFrame {
            frame_id,
            width: 256,
            height: 256,
            full_refresh,
            tiles: coords
                .iter()
                .map(|&(x, y, val)| EncodedTile {
                    x,
                    y,
                    width: 128,
                    height: 128,
                    codec: CodecKind::Jpeg,
                    data: vec![val],
                })
                .collect(),
        }
    }

    #[tokio::test]
    async fn latest_frame_slot_drops_lag_preserves_keyframe_and_merges_tiles() {
        let slot = LatestFrameSlot::new();

        // Keyframe inicial con 2 tiles pendiente, sobrescrito por delta antes de ser consumido
        assert!(slot.push(make_frame(1, true, &[(0, 0, 1), (128, 0, 2)])));
        assert!(slot.push(make_frame(2, false, &[(128, 0, 20), (0, 128, 3)])));

        let msg = slot.recv().await.expect("debe entregar frame fusionado");
        match msg {
            HostMsg::VideoFrame {
                frame_id,
                full_refresh,
                tiles,
                ..
            } => {
                assert_eq!(frame_id, 2);
                assert!(full_refresh, "debe preservar full_refresh del keyframe sobrescrito");
                assert_eq!(tiles.len(), 3);
                assert_eq!(tiles[0].data, vec![1]);
                assert_eq!(tiles[1].data, vec![20]);
                assert_eq!(tiles[2].data, vec![3]);
            }
            other => panic!("mensaje inesperado: {other:?}"),
        }

        // Un nuevo full_refresh reemplaza por completo un delta previo
        assert!(slot.push(make_frame(3, false, &[(0, 0, 5)])));
        assert!(slot.push(make_frame(4, true, &[(128, 128, 9)])));
        let msg2 = slot.recv().await.expect("debe entregar frame 4");
        match msg2 {
            HostMsg::VideoFrame {
                frame_id,
                full_refresh,
                tiles,
                ..
            } => {
                assert_eq!(frame_id, 4);
                assert!(full_refresh);
                assert_eq!(tiles.len(), 1);
                assert_eq!(tiles[0].data, vec![9]);
            }
            other => panic!("mensaje inesperado: {other:?}"),
        }

        slot.close();
        assert!(!slot.push(make_frame(5, false, &[(0, 0, 1)])));
        assert!(slot.recv().await.is_none());
    }

    #[test]
    fn auth_rate_limiter_locks_after_five_failures_with_backoff_and_resets_on_success() {
        let limiter = AuthRateLimiter::new();
        let t0 = Instant::now();

        for i in 0..4 {
            assert!(
                limiter.record_failure_at("peer-1", t0 + Duration::from_secs(i)).is_none(),
                "no debe bloquear antes del 5to fallo"
            );
            assert!(limiter.check_locked_at("peer-1", t0 + Duration::from_secs(i)).is_none());
        }

        // 5to fallo dispara bloqueo inicial de 30 s
        assert_eq!(limiter.record_failure_at("peer-1", t0 + Duration::from_secs(5)), Some(30));
        assert!(limiter.check_locked_at("peer-1", t0 + Duration::from_secs(10)).is_some());
        assert!(limiter.check_locked_at("peer-1", t0 + Duration::from_secs(40)).is_none());

        // Otra ronda de 5 fallos sube a 60 s (backoff exponencial)
        let t1 = t0 + Duration::from_secs(45);
        for _ in 0..4 {
            assert!(limiter.record_failure_at("peer-1", t1).is_none());
        }
        assert_eq!(limiter.record_failure_at("peer-1", t1), Some(60));

        // Autenticación exitosa limpia el registro
        limiter.record_success("peer-1");
        assert!(limiter.check_locked_at("peer-1", t1 + Duration::from_secs(1)).is_none());
    }

    #[test]
    fn session_slot_enforces_concurrent_cap_and_releases_on_drop() {
        let counter = Arc::new(AtomicUsize::new(0));
        let mut guards = Vec::new();
        for _ in 0..MAX_CONCURRENT_SESSIONS {
            guards.push(
                ActiveClientGuard::try_acquire(Arc::clone(&counter), MAX_CONCURRENT_SESSIONS)
                    .expect("debe conceder cupo"),
            );
        }
        assert_eq!(counter.load(Ordering::Acquire), MAX_CONCURRENT_SESSIONS);
        assert!(
            ActiveClientGuard::try_acquire(Arc::clone(&counter), MAX_CONCURRENT_SESSIONS).is_none(),
            "debe rechazar sesión por encima del tope"
        );
        guards.pop();
        assert_eq!(counter.load(Ordering::Acquire), MAX_CONCURRENT_SESSIONS - 1);
        assert!(
            ActiveClientGuard::try_acquire(Arc::clone(&counter), MAX_CONCURRENT_SESSIONS).is_some(),
            "debe liberar cupo al caer el guardia"
        );
    }
}
