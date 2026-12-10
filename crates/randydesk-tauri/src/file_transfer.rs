//! Puente asíncrono de exploración y transferencia cifrada de archivos para sesiones Tauri.

use randydesk_host::files::{default_browse_dir, unique_dest_path, DRIVES_SENTINEL};
use randydesk_proto::{ClientMsg, HostMsg, FILE_CHUNK_SIZE, FILE_IO_BUFFER_BYTES};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, oneshot};

const SPEED_WINDOW_MIN: Duration = Duration::from_millis(400);
const DOWNLOAD_CHANNEL_CAPACITY: usize = 16;

type TransferReply = oneshot::Sender<Result<String, String>>;
type SharedTransferReply = Arc<Mutex<Option<TransferReply>>>;

/// Entrada de archivo remoto serializada para `list_remote_files`.
#[derive(Debug, Clone, Serialize)]
pub struct RemoteFileEntryDto {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub size: u64,
}

/// Estado en vivo de una transferencia activa o recién completada expuesto en `SessionStateDto`.
#[derive(Debug, Clone, Serialize)]
pub struct FileTransferProgressDto {
    pub transfer_id: u64,
    pub direction: String,
    pub file_name: String,
    pub bytes_done: u64,
    pub total_bytes: u64,
    pub percent: u8,
    pub speed_bps: u64,
    pub eta_secs: Option<u64>,
    pub status: String,
}

struct TrackedTransfer {
    transfer_id: u64,
    direction: String,
    file_name: String,
    bytes_done: u64,
    total_bytes: u64,
    started_at: Instant,
    window_start: Instant,
    window_bytes: u64,
    smoothed_bps: f64,
    finished_at: Option<Instant>,
    status: String,
}

impl TrackedTransfer {
    /// Actualiza la ventana EMA de velocidad si transcurrieron al menos 400 ms.
    fn maybe_roll_window(&mut self, now: Instant) {
        if self.status != "active" {
            return;
        }
        let elapsed = now.saturating_duration_since(self.window_start);
        if elapsed >= SPEED_WINDOW_MIN {
            let instant_bps = (self.window_bytes as f64) / elapsed.as_secs_f64();
            self.smoothed_bps = if self.smoothed_bps > 0.0 {
                0.35 * instant_bps + 0.65 * self.smoothed_bps
            } else {
                instant_bps
            };
            self.window_start = now;
            self.window_bytes = 0;
        }
    }
}

/// Registro compartido de progreso en vivo para subidas y descargas cifradas de una sesión.
#[derive(Clone, Default)]
pub struct TransferTracker {
    inner: Arc<Mutex<Vec<TrackedTransfer>>>,
}

impl TransferTracker {
    /// Crea un rastreador vacío de transferencias activas.
    pub fn new() -> Self {
        Self::default()
    }

    /// Registra el inicio de una subida o descarga con su tamaño total esperado.
    pub fn start(&self, transfer_id: u64, direction: &str, file_name: String, total_bytes: u64) {
        self.start_at(transfer_id, direction, file_name, total_bytes, Instant::now());
    }

    fn start_at(
        &self,
        transfer_id: u64,
        direction: &str,
        file_name: String,
        total_bytes: u64,
        now: Instant,
    ) {
        if let Ok(mut list) = self.inner.lock() {
            list.retain(|t| t.transfer_id != transfer_id);
            list.push(TrackedTransfer {
                transfer_id,
                direction: direction.to_string(),
                file_name,
                bytes_done: 0,
                total_bytes,
                started_at: now,
                window_start: now,
                window_bytes: 0,
                smoothed_bps: 0.0,
                finished_at: None,
                status: "active".to_string(),
            });
        }
    }

    /// Actualiza los bytes transferidos y la ventana deslizante EMA de velocidad.
    pub fn update(&self, transfer_id: u64, bytes_done: u64) {
        self.update_at(transfer_id, bytes_done, Instant::now());
    }

    fn update_at(&self, transfer_id: u64, bytes_done: u64, now: Instant) {
        if let Ok(mut list) = self.inner.lock() {
            if let Some(item) = list.iter_mut().find(|t| t.transfer_id == transfer_id) {
                let next_done = bytes_done.min(item.total_bytes.max(bytes_done));
                let delta = next_done.saturating_sub(item.bytes_done);
                item.bytes_done = next_done;
                item.window_bytes = item.window_bytes.saturating_add(delta);
                item.maybe_roll_window(now);
            }
        }
    }

    /// Marca la transferencia como completada al 100% (permanece visible brevemente en la UI).
    pub fn finish(&self, transfer_id: u64) {
        if let Ok(mut list) = self.inner.lock() {
            if let Some(item) = list.iter_mut().find(|t| t.transfer_id == transfer_id) {
                item.bytes_done = item.total_bytes;
                item.status = "done".to_string();
                item.finished_at = Some(Instant::now());
            }
        }
    }

    /// Marca la transferencia como fallida para mostrarlo y retirarla tras unos segundos.
    pub fn fail(&self, transfer_id: u64) {
        if let Ok(mut list) = self.inner.lock() {
            if let Some(item) = list.iter_mut().find(|t| t.transfer_id == transfer_id) {
                item.status = "error".to_string();
                item.finished_at = Some(Instant::now());
            }
        }
    }

    /// Retira inmediatamente una transferencia cancelada por el usuario.
    pub fn cancel(&self, transfer_id: u64) {
        if let Ok(mut list) = self.inner.lock() {
            list.retain(|t| t.transfer_id != transfer_id);
        }
    }

    /// Devuelve la instantánea serializable y purga entradas finalizadas hace más de 4 segundos.
    pub fn snapshot(&self) -> Vec<FileTransferProgressDto> {
        self.snapshot_at(Instant::now())
    }

    fn snapshot_at(&self, now: Instant) -> Vec<FileTransferProgressDto> {
        let Ok(mut list) = self.inner.lock() else {
            return Vec::new();
        };
        list.retain(|t| match t.finished_at {
            Some(at) => now.saturating_duration_since(at) < Duration::from_secs(4),
            None => true,
        });
        list.iter_mut()
            .map(|t| {
                t.maybe_roll_window(now);
                let speed_bps = if t.status == "active" && t.smoothed_bps > 0.0 {
                    t.smoothed_bps.round() as u64
                } else {
                    let elapsed_secs = t
                        .finished_at
                        .map(|f| f.saturating_duration_since(t.started_at))
                        .unwrap_or_else(|| now.saturating_duration_since(t.started_at))
                        .as_secs_f64()
                        .max(0.05);
                    ((t.bytes_done as f64) / elapsed_secs) as u64
                };
                let eta_secs =
                    if t.status == "active" && speed_bps > 0 && t.total_bytes > t.bytes_done {
                        Some((t.total_bytes - t.bytes_done) / speed_bps)
                    } else {
                        None
                    };
                FileTransferProgressDto {
                    transfer_id: t.transfer_id,
                    direction: t.direction.clone(),
                    file_name: t.file_name.clone(),
                    bytes_done: t.bytes_done,
                    total_bytes: t.total_bytes,
                    percent: compute_transfer_percent(t.bytes_done, t.total_bytes, &t.status),
                    speed_bps,
                    eta_secs,
                    status: t.status.clone(),
                }
            })
            .collect()
    }
}

/// Calcula porcentaje seguro `0..=100` evitando división por cero en archivos vacíos.
pub fn compute_transfer_percent(bytes_done: u64, total_bytes: u64, status: &str) -> u8 {
    if status == "done" {
        return 100;
    }
    if total_bytes == 0 {
        return 0;
    }
    bytes_done
        .saturating_mul(100)
        .checked_div(total_bytes)
        .unwrap_or(0)
        .min(100) as u8
}

fn complete_reply(shared_reply: &SharedTransferReply, result: Result<String, String>) {
    if let Ok(mut guard) = shared_reply.lock() {
        if let Some(tx) = guard.take() {
            let _ = tx.send(result);
        }
    }
}

enum DownloadWriteCmd {
    Chunk { offset: u64, data: Vec<u8> },
    Finish,
}

struct ActiveDownload {
    transfer_id: u64,
    cmd_tx: Option<mpsc::Sender<DownloadWriteCmd>>,
    cancelled: Arc<AtomicBool>,
    shared_reply: SharedTransferReply,
    tracker: TransferTracker,
    finished_sent: bool,
}

impl Drop for ActiveDownload {
    fn drop(&mut self) {
        self.cmd_tx.take();
        if !self.finished_sent {
            self.cancelled.store(true, Ordering::Relaxed);
            self.tracker.fail(self.transfer_id);
            complete_reply(
                &self.shared_reply,
                Err("Descarga interrumpida".to_string()),
            );
        }
    }
}

/// Gestiona solicitudes de listado, descarga y subida dentro de una sesión remota activa.
pub struct SessionFileBridge {
    next_transfer_id: u64,
    pending_lists: Vec<oneshot::Sender<Result<Vec<RemoteFileEntryDto>, String>>>,
    pending_downloads: HashMap<u64, (PathBuf, TransferReply)>,
    cancelled_downloads: HashSet<u64>,
    active_downloads: HashMap<u64, ActiveDownload>,
    pending_uploads: HashMap<u64, SharedTransferReply>,
    cancelled_uploads: HashMap<u64, Arc<AtomicBool>>,
    tracker: TransferTracker,
}

impl Default for SessionFileBridge {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for SessionFileBridge {
    fn drop(&mut self) {
        for flag in self.cancelled_uploads.values() {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

impl SessionFileBridge {
    /// Crea un puente de archivos limpio para la sesión.
    pub fn new() -> Self {
        Self::with_tracker(TransferTracker::new())
    }

    /// Crea un puente conectado al `TransferTracker` compartido de la sesión para progreso en vivo.
    pub fn with_tracker(tracker: TransferTracker) -> Self {
        Self {
            next_transfer_id: 1,
            pending_lists: Vec::new(),
            pending_downloads: HashMap::new(),
            cancelled_downloads: HashSet::new(),
            active_downloads: HashMap::new(),
            pending_uploads: HashMap::new(),
            cancelled_uploads: HashMap::new(),
            tracker,
        }
    }

    fn alloc_id(&mut self) -> u64 {
        let id = self.next_transfer_id;
        self.next_transfer_id = self.next_transfer_id.wrapping_add(1).max(1);
        id
    }

    /// Registra una consulta `FileListReq` y devuelve el mensaje de protocolo a enviar al host.
    pub fn begin_list(
        &mut self,
        path: String,
        reply: oneshot::Sender<Result<Vec<RemoteFileEntryDto>, String>>,
    ) -> ClientMsg {
        self.pending_lists.push(reply);
        ClientMsg::FileListReq { path }
    }

    /// Registra una descarga remota hacia `local_dir` y devuelve el `ClientMsg` a enviar al host.
    pub fn begin_download(
        &mut self,
        remote_path: String,
        local_dir: PathBuf,
        reply: TransferReply,
    ) -> ClientMsg {
        let transfer_id = self.alloc_id();
        self.pending_downloads
            .insert(transfer_id, (local_dir, reply));
        ClientMsg::FileDownloadReq {
            transfer_id,
            remote_path,
        }
    }

    /// Lanza en segundo plano la lectura por bloques (`128 KiB`) y subida hacia `remote_dir`.
    pub fn begin_upload(
        &mut self,
        local_path: PathBuf,
        remote_dir: String,
        out_tx: mpsc::Sender<ClientMsg>,
        reply: TransferReply,
    ) {
        self.begin_upload_with_chunk_size(local_path, remote_dir, FILE_CHUNK_SIZE, out_tx, reply);
    }

    /// Lanza en hilo bloqueante dedicado con `BufReader` (`4 MiB`) la lectura por bloques de `chunk_size`.
    pub fn begin_upload_with_chunk_size(
        &mut self,
        local_path: PathBuf,
        remote_dir: String,
        chunk_size: usize,
        out_tx: mpsc::Sender<ClientMsg>,
        reply: TransferReply,
    ) {
        let transfer_id = self.alloc_id();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let shared_reply: SharedTransferReply = Arc::new(Mutex::new(Some(reply)));
        self.pending_uploads
            .insert(transfer_id, Arc::clone(&shared_reply));
        self.cancelled_uploads
            .insert(transfer_id, Arc::clone(&cancel_flag));
        let tracker = self.tracker.clone();
        let effective_chunk = chunk_size.max(16 * 1024);

        let spawn_res = std::thread::Builder::new()
            .name("randydesk-client-upload".to_string())
            .spawn(move || {
                let file_name = local_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("archivo")
                    .to_string();

                let file = match std::fs::File::open(&local_path) {
                    Ok(f) => f,
                    Err(err) => {
                        complete_reply(
                            &shared_reply,
                            Err(format!("No se pudo abrir el archivo local: {err}")),
                        );
                        let _ = out_tx.blocking_send(ClientMsg::FileTransferCancel { transfer_id });
                        return;
                    }
                };
                let total_size = match file.metadata() {
                    Ok(m) if m.is_file() => m.len(),
                    _ => {
                        complete_reply(
                            &shared_reply,
                            Err("La ruta seleccionada no es un archivo válido".to_string()),
                        );
                        let _ = out_tx.blocking_send(ClientMsg::FileTransferCancel { transfer_id });
                        return;
                    }
                };

                if cancel_flag.load(Ordering::Relaxed) {
                    complete_reply(&shared_reply, Err("Transferencia cancelada".to_string()));
                    let _ = out_tx.blocking_send(ClientMsg::FileTransferCancel { transfer_id });
                    return;
                }

                tracker.start(transfer_id, "upload", file_name.clone(), total_size);

                if out_tx
                    .blocking_send(ClientMsg::FileUploadStart {
                        transfer_id,
                        remote_dir,
                        file_name,
                        total_size,
                    })
                    .is_err()
                {
                    if !cancel_flag.load(Ordering::Relaxed) {
                        tracker.fail(transfer_id);
                        complete_reply(
                            &shared_reply,
                            Err("Canal de transferencia cerrado".to_string()),
                        );
                    }
                    return;
                }

                let mut reader = BufReader::with_capacity(FILE_IO_BUFFER_BYTES, file);
                let mut offset = 0u64;
                let mut buf = vec![0u8; effective_chunk];

                loop {
                    if cancel_flag.load(Ordering::Relaxed) {
                        complete_reply(&shared_reply, Err("Transferencia cancelada".to_string()));
                        let _ = out_tx.blocking_send(ClientMsg::FileTransferCancel { transfer_id });
                        return;
                    }

                    let mut filled = 0usize;
                    let mut read_err: Option<std::io::Error> = None;
                    while filled < buf.len() {
                        match reader.read(&mut buf[filled..]) {
                            Ok(0) => break,
                            Ok(n) => filled += n,
                            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                            Err(err) => {
                                read_err = Some(err);
                                break;
                            }
                        }
                    }

                    if let Some(err) = read_err {
                        if !cancel_flag.load(Ordering::Relaxed) {
                            tracker.fail(transfer_id);
                            complete_reply(
                                &shared_reply,
                                Err(format!("Error leyendo archivo local: {err}")),
                            );
                        }
                        let _ = out_tx.blocking_send(ClientMsg::FileTransferCancel { transfer_id });
                        return;
                    }
                    if filled == 0 {
                        break;
                    }
                    if cancel_flag.load(Ordering::Relaxed) {
                        complete_reply(&shared_reply, Err("Transferencia cancelada".to_string()));
                        let _ = out_tx.blocking_send(ClientMsg::FileTransferCancel { transfer_id });
                        return;
                    }

                    let data = buf[..filled].to_vec();
                    if out_tx
                        .blocking_send(ClientMsg::FileUploadChunk {
                            transfer_id,
                            offset,
                            data,
                        })
                        .is_err()
                    {
                        if !cancel_flag.load(Ordering::Relaxed) {
                            tracker.fail(transfer_id);
                            complete_reply(
                                &shared_reply,
                                Err("Canal de transferencia cerrado".to_string()),
                            );
                        }
                        return;
                    }
                    offset = offset.saturating_add(filled as u64);
                    tracker.update(transfer_id, offset);
                }

                if cancel_flag.load(Ordering::Relaxed) {
                    complete_reply(&shared_reply, Err("Transferencia cancelada".to_string()));
                    let _ = out_tx.blocking_send(ClientMsg::FileTransferCancel { transfer_id });
                    return;
                }

                let _ = out_tx.blocking_send(ClientMsg::FileUploadFinish { transfer_id });
            });

        if spawn_res.is_err() {
            self.cancelled_uploads.remove(&transfer_id);
            if let Some(rep) = self.pending_uploads.remove(&transfer_id) {
                complete_reply(&rep, Err("No se pudo iniciar el hilo de subida".to_string()));
            }
        }
    }

    /// Cancela una transferencia activa o pendiente, notifica al llamador y devuelve `FileTransferCancel`.
    pub fn cancel_transfer(&mut self, transfer_id: u64) -> Option<ClientMsg> {
        let mut found = false;

        if let Some(flag) = self.cancelled_uploads.remove(&transfer_id) {
            flag.store(true, Ordering::Relaxed);
            found = true;
        }
        if let Some(rep) = self.pending_uploads.remove(&transfer_id) {
            complete_reply(&rep, Err("Transferencia cancelada".to_string()));
            found = true;
        }
        if let Some((_, tx)) = self.pending_downloads.remove(&transfer_id) {
            self.cancelled_downloads.insert(transfer_id);
            let _ = tx.send(Err("Transferencia cancelada".to_string()));
            found = true;
        }
        if let Some(mut dl) = self.active_downloads.remove(&transfer_id) {
            dl.cancelled.store(true, Ordering::Relaxed);
            dl.finished_sent = true;
            complete_reply(
                &dl.shared_reply,
                Err("Transferencia cancelada".to_string()),
            );
            drop(dl);
            found = true;
        }

        self.tracker.cancel(transfer_id);

        if found {
            Some(ClientMsg::FileTransferCancel { transfer_id })
        } else {
            None
        }
    }

    fn start_download_worker(
        &mut self,
        transfer_id: u64,
        file_name: String,
        total_size: u64,
    ) {
        if self.cancelled_downloads.remove(&transfer_id) {
            return;
        }
        let (local_dir, reply) = match self.pending_downloads.remove(&transfer_id) {
            Some((d, r)) => (d, Some(r)),
            None => (default_browse_dir(), None),
        };
        let temp_path = local_dir.join(format!(".randydesk-dl-{transfer_id}.rdpart"));
        let (cmd_tx, mut cmd_rx) = mpsc::channel::<DownloadWriteCmd>(DOWNLOAD_CHANNEL_CAPACITY);
        let cancelled = Arc::new(AtomicBool::new(false));
        let shared_reply: SharedTransferReply = Arc::new(Mutex::new(reply));
        let tracker = self.tracker.clone();

        tracker.start(transfer_id, "download", file_name.clone(), total_size);

        let worker_cancelled = Arc::clone(&cancelled);
        let worker_reply = Arc::clone(&shared_reply);
        let worker_tracker = tracker.clone();
        let worker_temp = temp_path.clone();

        let spawn_res = std::thread::Builder::new()
            .name("randydesk-client-download".to_string())
            .spawn(move || {
                if worker_cancelled.load(Ordering::Relaxed) {
                    complete_reply(&worker_reply, Err("Transferencia cancelada".to_string()));
                    return;
                }

                let file = match OpenOptions::new()
                    .create(true)
                    .write(true)
                    .truncate(true)
                    .open(&worker_temp)
                {
                    Ok(f) => f,
                    Err(err) => {
                        worker_tracker.fail(transfer_id);
                        complete_reply(
                            &worker_reply,
                            Err(format!("No se pudo crear temporal: {err}")),
                        );
                        return;
                    }
                };

                if total_size > 0 {
                    if let Err(err) = file.set_len(total_size) {
                        drop(file);
                        let _ = fs::remove_file(&worker_temp);
                        worker_tracker.fail(transfer_id);
                        complete_reply(
                            &worker_reply,
                            Err(format!(
                                "No se pudo preasignar archivo local ({total_size} bytes): {err}"
                            )),
                        );
                        return;
                    }
                }

                let mut writer = BufWriter::with_capacity(FILE_IO_BUFFER_BYTES, file);
                let mut written = 0u64;
                let mut finished = false;
                let mut err_msg: Option<String> = None;

                while let Some(cmd) = cmd_rx.blocking_recv() {
                    if worker_cancelled.load(Ordering::Relaxed) {
                        break;
                    }
                    match cmd {
                        DownloadWriteCmd::Chunk { offset, data } => {
                            if offset != written {
                                err_msg = Some("Bloque de descarga fuera de orden".to_string());
                                break;
                            }
                            if let Err(err) = writer.write_all(&data) {
                                err_msg = Some(format!("Error escribiendo archivo local: {err}"));
                                break;
                            }
                            written = written.saturating_add(data.len() as u64);
                            worker_tracker.update(transfer_id, written);
                        }
                        DownloadWriteCmd::Finish => {
                            if written != total_size {
                                err_msg = Some(format!(
                                    "Descarga incompleta ({written} de {total_size} bytes)"
                                ));
                                break;
                            }
                            if let Err(err) = writer.flush() {
                                err_msg = Some(format!("Error vaciando búfer de descarga: {err}"));
                                break;
                            }
                            finished = true;
                            break;
                        }
                    }
                }

                // Cerramos explícitamente el handle antes de renombrar o eliminar `.rdpart` en Windows.
                drop(writer);

                if finished && !worker_cancelled.load(Ordering::Relaxed) {
                    let dest = unique_dest_path(&local_dir, &file_name);
                    match fs::rename(&worker_temp, &dest) {
                        Ok(()) => {
                            worker_tracker.finish(transfer_id);
                            complete_reply(
                                &worker_reply,
                                Ok(dest.to_string_lossy().to_string()),
                            );
                        }
                        Err(err) => {
                            let _ = fs::remove_file(&worker_temp);
                            worker_tracker.fail(transfer_id);
                            complete_reply(
                                &worker_reply,
                                Err(format!("Error guardando descarga: {err}")),
                            );
                        }
                    }
                } else {
                    let _ = fs::remove_file(&worker_temp);
                    if worker_cancelled.load(Ordering::Relaxed) {
                        complete_reply(&worker_reply, Err("Transferencia cancelada".to_string()));
                    } else {
                        worker_tracker.fail(transfer_id);
                        complete_reply(
                            &worker_reply,
                            Err(err_msg.unwrap_or_else(|| "Descarga interrumpida".to_string())),
                        );
                    }
                }
            });

        if spawn_res.is_ok() {
            self.active_downloads.insert(
                transfer_id,
                ActiveDownload {
                    transfer_id,
                    cmd_tx: Some(cmd_tx),
                    cancelled,
                    shared_reply,
                    tracker,
                    finished_sent: false,
                },
            );
        } else {
            self.tracker.fail(transfer_id);
            complete_reply(
                &shared_reply,
                Err("No se pudo iniciar el hilo de descarga".to_string()),
            );
        }
    }

    fn handle_non_chunk_msg(&mut self, msg: HostMsg) {
        match msg {
            HostMsg::FileListResp {
                path,
                entries,
                error,
                ..
            } => {
                let result = if let Some(err) = error {
                    Err(err)
                } else {
                    let mapped = entries
                        .into_iter()
                        .map(|e| {
                            let full_path = if path == DRIVES_SENTINEL {
                                e.name.clone()
                            } else {
                                Path::new(&path)
                                    .join(&e.name)
                                    .to_string_lossy()
                                    .to_string()
                            };
                            RemoteFileEntryDto {
                                name: e.name,
                                path: full_path,
                                is_dir: e.is_dir,
                                size: e.size,
                            }
                        })
                        .collect();
                    Ok(mapped)
                };
                if !self.pending_lists.is_empty() {
                    let tx = self.pending_lists.remove(0);
                    let _ = tx.send(result);
                }
            }
            HostMsg::FileDownloadMeta {
                transfer_id,
                file_name,
                total_size,
            } => {
                self.start_download_worker(transfer_id, file_name, total_size);
            }
            HostMsg::FileTransferError {
                transfer_id,
                message,
            } => {
                self.tracker.fail(transfer_id);
                if let Some(flag) = self.cancelled_uploads.remove(&transfer_id) {
                    flag.store(true, Ordering::Relaxed);
                }
                if let Some((_, tx)) = self.pending_downloads.remove(&transfer_id) {
                    let _ = tx.send(Err(message.clone()));
                }
                if let Some(mut dl) = self.active_downloads.remove(&transfer_id) {
                    dl.cancelled.store(true, Ordering::Relaxed);
                    dl.finished_sent = true;
                    complete_reply(&dl.shared_reply, Err(message.clone()));
                }
                if let Some(rep) = self.pending_uploads.remove(&transfer_id) {
                    complete_reply(&rep, Err(message));
                }
            }
            _ => {}
        }
    }

    /// Procesa respuestas de archivo provenientes del host remoto con contrapresión asíncrona hacia disco.
    pub async fn handle_host_msg_async(&mut self, msg: HostMsg) {
        match msg {
            HostMsg::FileDownloadChunk {
                transfer_id,
                offset,
                data,
            } => {
                let tx_opt = self
                    .active_downloads
                    .get(&transfer_id)
                    .and_then(|dl| dl.cmd_tx.clone());
                if let Some(tx) = tx_opt {
                    if tx
                        .send(DownloadWriteCmd::Chunk { offset, data })
                        .await
                        .is_err()
                    {
                        self.active_downloads.remove(&transfer_id);
                    }
                }
            }
            HostMsg::FileTransferDone {
                transfer_id,
                saved_path,
            } => {
                if let Some(mut dl) = self.active_downloads.remove(&transfer_id) {
                    dl.finished_sent = true;
                    if let Some(tx) = dl.cmd_tx.take() {
                        let _ = tx.send(DownloadWriteCmd::Finish).await;
                    }
                } else {
                    self.cancelled_uploads.remove(&transfer_id);
                    if let Some(rep) = self.pending_uploads.remove(&transfer_id) {
                        self.tracker.finish(transfer_id);
                        complete_reply(&rep, Ok(saved_path));
                    }
                }
            }
            other => self.handle_non_chunk_msg(other),
        }
    }

    /// Procesa respuestas de archivo en contexto síncrono (compatibilidad).
    #[allow(dead_code)]
    pub fn handle_host_msg(&mut self, msg: HostMsg) {
        match msg {
            HostMsg::FileDownloadChunk {
                transfer_id,
                offset,
                data,
            } => {
                let tx_opt = self
                    .active_downloads
                    .get(&transfer_id)
                    .and_then(|dl| dl.cmd_tx.clone());
                if let Some(tx) = tx_opt {
                    let cmd = DownloadWriteCmd::Chunk { offset, data };
                    match tx.try_send(cmd) {
                        Ok(()) => {}
                        Err(mpsc::error::TrySendError::Full(cmd))
                            if tokio::runtime::Handle::try_current().is_err() =>
                        {
                            if tx.blocking_send(cmd).is_err() {
                                self.active_downloads.remove(&transfer_id);
                            }
                        }
                        Err(_) => {
                            self.active_downloads.remove(&transfer_id);
                        }
                    }
                }
            }
            HostMsg::FileTransferDone {
                transfer_id,
                saved_path,
            } => {
                if let Some(mut dl) = self.active_downloads.remove(&transfer_id) {
                    dl.finished_sent = true;
                    if let Some(tx) = dl.cmd_tx.take() {
                        match tx.try_send(DownloadWriteCmd::Finish) {
                            Ok(()) => {}
                            Err(mpsc::error::TrySendError::Full(cmd))
                                if tokio::runtime::Handle::try_current().is_err() =>
                            {
                                let _ = tx.blocking_send(cmd);
                            }
                            Err(_) => {}
                        }
                    }
                } else {
                    self.cancelled_uploads.remove(&transfer_id);
                    if let Some(rep) = self.pending_uploads.remove(&transfer_id) {
                        self.tracker.finish(transfer_id);
                        complete_reply(&rep, Ok(saved_path));
                    }
                }
            }
            other => self.handle_non_chunk_msg(other),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracker_reports_live_percent_and_done_state() {
        let tracker = TransferTracker::new();
        tracker.start(7, "upload", "reporte.pdf".to_string(), 1000);
        tracker.update(7, 500);
        let snap = tracker.snapshot();
        assert_eq!(snap.len(), 1);
        assert_eq!(snap[0].transfer_id, 7);
        assert_eq!(snap[0].percent, 50);
        assert_eq!(snap[0].status, "active");

        tracker.finish(7);
        let done = tracker.snapshot();
        assert_eq!(done.len(), 1);
        assert_eq!(done[0].percent, 100);
        assert_eq!(done[0].status, "done");
        assert_eq!(done[0].eta_secs, None);
        assert_eq!(compute_transfer_percent(0, 0, "active"), 0);
        assert_eq!(compute_transfer_percent(0, 0, "done"), 100);
    }

    #[test]
    fn tracker_computes_ema_speed_eta_and_cancels_immediately() {
        let tracker = TransferTracker::new();
        let t0 = Instant::now();
        tracker.start_at(1, "download", "imagen.iso".to_string(), 100_000_000, t0);

        // Antes de 400 ms usa promedio general: 2 MB en 0.2 s = 10 MB/s -> ETA = 98 MB / 10 MB/s = 9 s.
        let t1 = t0 + Duration::from_millis(200);
        tracker.update_at(1, 2_000_000, t1);
        let snap1 = tracker.snapshot_at(t1);
        assert_eq!(snap1.len(), 1);
        assert_eq!(snap1[0].speed_bps, 10_000_000);
        assert_eq!(snap1[0].eta_secs, Some(9));

        // Primera ventana >= 400 ms (500 ms totales, 5 MB totales => 10 MB/s inicial).
        let t2 = t0 + Duration::from_millis(500);
        tracker.update_at(1, 5_000_000, t2);
        let snap2 = tracker.snapshot_at(t2);
        assert_eq!(snap2[0].speed_bps, 10_000_000);
        assert_eq!(snap2[0].eta_secs, Some(9));

        // Segunda ventana >= 400 ms (500 ms nuevos, +10 MB => 20 MB/s instantáneos).
        // EMA = 0.35 * 20_000_000 + 0.65 * 10_000_000 = 13_500_000 B/s.
        let t3 = t2 + Duration::from_millis(500);
        tracker.update_at(1, 15_000_000, t3);
        let snap3 = tracker.snapshot_at(t3);
        assert_eq!(snap3[0].speed_bps, 13_500_000);
        assert_eq!(snap3[0].eta_secs, Some((100_000_000 - 15_000_000) / 13_500_000));

        // Cancelación elimina de inmediato del tracker.
        tracker.cancel(1);
        assert!(tracker.snapshot_at(t3).is_empty());
    }

    #[tokio::test]
    async fn buffered_download_preallocates_writes_renames_and_cleans_up_on_cancel() {
        let base = std::env::temp_dir().join(format!(
            "randydesk-xfer-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let tracker = TransferTracker::new();
        let mut bridge = SessionFileBridge::with_tracker(tracker.clone());

        // 1) Descarga multi-bloque exitosa
        let (reply_tx, reply_rx) = oneshot::channel();
        let req = bridge.begin_download("C:\\remoto\\datos.bin".to_string(), base.clone(), reply_tx);
        let transfer_id = match req {
            ClientMsg::FileDownloadReq { transfer_id, .. } => transfer_id,
            other => panic!("esperado FileDownloadReq, recibido {other:?}"),
        };

        let chunk_a = vec![0xABu8; 64 * 1024];
        let chunk_b = vec![0xCDu8; 32 * 1024];
        let total = (chunk_a.len() + chunk_b.len()) as u64;

        bridge
            .handle_host_msg_async(HostMsg::FileDownloadMeta {
                transfer_id,
                file_name: "datos.bin".to_string(),
                total_size: total,
            })
            .await;
        bridge
            .handle_host_msg_async(HostMsg::FileDownloadChunk {
                transfer_id,
                offset: 0,
                data: chunk_a.clone(),
            })
            .await;
        bridge
            .handle_host_msg_async(HostMsg::FileDownloadChunk {
                transfer_id,
                offset: chunk_a.len() as u64,
                data: chunk_b.clone(),
            })
            .await;
        bridge
            .handle_host_msg_async(HostMsg::FileTransferDone {
                transfer_id,
                saved_path: String::new(),
            })
            .await;

        let saved_path = reply_rx.await.unwrap().expect("descarga debe completarse");
        let saved_bytes = fs::read(&saved_path).unwrap();
        assert_eq!(saved_bytes.len(), total as usize);
        assert_eq!(&saved_bytes[..chunk_a.len()], &chunk_a[..]);
        assert_eq!(&saved_bytes[chunk_a.len()..], &chunk_b[..]);
        assert!(!base
            .join(format!(".randydesk-dl-{transfer_id}.rdpart"))
            .exists());

        // 2) Descarga cancelada a mitad elimina `.rdpart` y responde con error de cancelación
        let (cancel_tx, cancel_rx) = oneshot::channel();
        let req2 = bridge.begin_download("C:\\remoto\\parcial.bin".to_string(), base.clone(), cancel_tx);
        let transfer_id2 = match req2 {
            ClientMsg::FileDownloadReq { transfer_id, .. } => transfer_id,
            other => panic!("esperado FileDownloadReq, recibido {other:?}"),
        };

        bridge
            .handle_host_msg_async(HostMsg::FileDownloadMeta {
                transfer_id: transfer_id2,
                file_name: "parcial.bin".to_string(),
                total_size: 128 * 1024,
            })
            .await;
        bridge
            .handle_host_msg_async(HostMsg::FileDownloadChunk {
                transfer_id: transfer_id2,
                offset: 0,
                data: vec![0x55u8; 4096],
            })
            .await;

        let cancel_msg = bridge.cancel_transfer(transfer_id2);
        assert_eq!(
            cancel_msg,
            Some(ClientMsg::FileTransferCancel {
                transfer_id: transfer_id2
            })
        );
        let cancel_err = cancel_rx.await.unwrap().unwrap_err();
        assert_eq!(cancel_err, "Transferencia cancelada");

        // Espera breve a que el hilo escritor cierre handle y borre el `.rdpart`.
        let rdpart = base.join(format!(".randydesk-dl-{transfer_id2}.rdpart"));
        for _ in 0..50 {
            if !rdpart.exists() {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(!rdpart.exists(), "el temporal .rdpart debe eliminarse tras cancelar");

        let _ = fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn cancel_transfer_aborts_active_upload_and_sends_cancel_msg() {
        let base = std::env::temp_dir().join(format!(
            "randydesk-xfer-up-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();

        let src = base.join("grande.bin");
        fs::write(&src, vec![0x42u8; 256 * 1024]).unwrap();

        let tracker = TransferTracker::new();
        let mut bridge = SessionFileBridge::with_tracker(tracker.clone());
        let (out_tx, mut out_rx) = mpsc::channel::<ClientMsg>(1);
        let (reply_tx, reply_rx) = oneshot::channel();

        bridge.begin_upload_with_chunk_size(
            src,
            String::new(),
            16 * 1024,
            out_tx,
            reply_tx,
        );

        // Consumir al menos el inicio de subida para confirmar que el hilo arrancó.
        let first = tokio::time::timeout(Duration::from_secs(2), out_rx.recv())
            .await
            .unwrap()
            .unwrap();
        let transfer_id = match first {
            ClientMsg::FileUploadStart { transfer_id, .. } => transfer_id,
            other => panic!("esperado FileUploadStart, recibido {other:?}"),
        };

        let cancel_msg = bridge.cancel_transfer(transfer_id);
        assert_eq!(
            cancel_msg,
            Some(ClientMsg::FileTransferCancel { transfer_id })
        );
        assert_eq!(
            reply_rx.await.unwrap().unwrap_err(),
            "Transferencia cancelada"
        );
        assert!(tracker.snapshot().is_empty());

        // Drenar canal hasta recibir FileTransferCancel del hilo bloqueante o cierre limpio.
        let mut saw_cancel = false;
        while let Ok(Some(msg)) = tokio::time::timeout(Duration::from_secs(2), out_rx.recv()).await {
            if matches!(msg, ClientMsg::FileTransferCancel { transfer_id: id } if id == transfer_id) {
                saw_cancel = true;
                break;
            }
        }
        assert!(saw_cancel, "el hilo de subida debe emitir FileTransferCancel y salir");

        let _ = fs::remove_dir_all(&base);
    }
}
