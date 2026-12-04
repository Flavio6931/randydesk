//! Puente asíncrono de exploración y transferencia cifrada de archivos para sesiones Tauri.

use randydesk_host::files::{default_browse_dir, unique_dest_path, DRIVES_SENTINEL};
use randydesk_proto::{ClientMsg, HostMsg, FILE_CHUNK_SIZE};
use serde::Serialize;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::AsyncReadExt;
use tokio::sync::{mpsc, oneshot};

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
    pub status: String,
}

struct TrackedTransfer {
    transfer_id: u64,
    direction: String,
    file_name: String,
    bytes_done: u64,
    total_bytes: u64,
    started_at: Instant,
    finished_at: Option<Instant>,
    status: String,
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
        if let Ok(mut list) = self.inner.lock() {
            list.retain(|t| t.transfer_id != transfer_id);
            list.push(TrackedTransfer {
                transfer_id,
                direction: direction.to_string(),
                file_name,
                bytes_done: 0,
                total_bytes,
                started_at: Instant::now(),
                finished_at: None,
                status: "active".to_string(),
            });
        }
    }

    /// Actualiza los bytes transferidos de la operación activa.
    pub fn update(&self, transfer_id: u64, bytes_done: u64) {
        if let Ok(mut list) = self.inner.lock() {
            if let Some(item) = list.iter_mut().find(|t| t.transfer_id == transfer_id) {
                item.bytes_done = bytes_done.min(item.total_bytes.max(bytes_done));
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

    /// Devuelve la instantánea serializable y purga entradas finalizadas hace más de 4 segundos.
    pub fn snapshot(&self) -> Vec<FileTransferProgressDto> {
        let Ok(mut list) = self.inner.lock() else {
            return Vec::new();
        };
        list.retain(|t| match t.finished_at {
            Some(at) => at.elapsed() < Duration::from_secs(4),
            None => true,
        });
        list.iter()
            .map(|t| {
                let elapsed_secs = t
                    .finished_at
                    .map(|f| f.saturating_duration_since(t.started_at))
                    .unwrap_or_else(|| t.started_at.elapsed())
                    .as_secs_f64()
                    .max(0.05);
                let speed_bps = ((t.bytes_done as f64) / elapsed_secs) as u64;
                FileTransferProgressDto {
                    transfer_id: t.transfer_id,
                    direction: t.direction.clone(),
                    file_name: t.file_name.clone(),
                    bytes_done: t.bytes_done,
                    total_bytes: t.total_bytes,
                    percent: compute_transfer_percent(t.bytes_done, t.total_bytes, &t.status),
                    speed_bps,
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

struct ActiveDownload {
    temp_path: PathBuf,
    local_dir: PathBuf,
    file_name: String,
    file: File,
    written: u64,
    total_size: u64,
    completed: bool,
    reply: Option<oneshot::Sender<Result<String, String>>>,
}

impl Drop for ActiveDownload {
    fn drop(&mut self) {
        if !self.completed {
            let _ = fs::remove_file(&self.temp_path);
            if let Some(tx) = self.reply.take() {
                let _ = tx.send(Err("Descarga interrumpida".to_string()));
            }
        }
    }
}

/// Gestiona solicitudes de listado, descarga y subida dentro de una sesión remota activa.
pub struct SessionFileBridge {
    next_transfer_id: u64,
    pending_lists: Vec<oneshot::Sender<Result<Vec<RemoteFileEntryDto>, String>>>,
    pending_downloads: HashMap<u64, (PathBuf, oneshot::Sender<Result<String, String>>)>,
    active_downloads: HashMap<u64, ActiveDownload>,
    pending_uploads: HashMap<u64, oneshot::Sender<Result<String, String>>>,
    tracker: TransferTracker,
}

impl Default for SessionFileBridge {
    fn default() -> Self {
        Self::new()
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
            active_downloads: HashMap::new(),
            pending_uploads: HashMap::new(),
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
        reply: oneshot::Sender<Result<String, String>>,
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
        reply: oneshot::Sender<Result<String, String>>,
    ) {
        let transfer_id = self.alloc_id();
        self.pending_uploads.insert(transfer_id, reply);
        let tracker = self.tracker.clone();

        tokio::spawn(async move {
            let file_name = local_path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("archivo")
                .to_string();
            let Ok(mut file) = tokio::fs::File::open(&local_path).await else {
                let _ = out_tx
                    .send(ClientMsg::FileTransferCancel { transfer_id })
                    .await;
                return;
            };
            let total_size = match file.metadata().await {
                Ok(m) if m.is_file() => m.len(),
                _ => {
                    let _ = out_tx
                        .send(ClientMsg::FileTransferCancel { transfer_id })
                        .await;
                    return;
                }
            };

            tracker.start(transfer_id, "upload", file_name.clone(), total_size);

            if out_tx
                .send(ClientMsg::FileUploadStart {
                    transfer_id,
                    remote_dir,
                    file_name,
                    total_size,
                })
                .await
                .is_err()
            {
                tracker.fail(transfer_id);
                return;
            }

            let mut offset = 0u64;
            let mut buf = vec![0u8; FILE_CHUNK_SIZE];
            loop {
                match file.read(&mut buf).await {
                    Ok(0) => break,
                    Ok(n) => {
                        let data = buf[..n].to_vec();
                        if out_tx
                            .send(ClientMsg::FileUploadChunk {
                                transfer_id,
                                offset,
                                data,
                            })
                            .await
                            .is_err()
                        {
                            tracker.fail(transfer_id);
                            return;
                        }
                        offset = offset.saturating_add(n as u64);
                        tracker.update(transfer_id, offset);
                    }
                    Err(_) => {
                        tracker.fail(transfer_id);
                        let _ = out_tx
                            .send(ClientMsg::FileTransferCancel { transfer_id })
                            .await;
                        return;
                    }
                }
            }

            let _ = out_tx
                .send(ClientMsg::FileUploadFinish { transfer_id })
                .await;
        });
    }

    /// Procesa respuestas de archivo provenientes del host remoto.
    pub fn handle_host_msg(&mut self, msg: HostMsg) {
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
                let (dir, reply) = match self.pending_downloads.remove(&transfer_id) {
                    Some((d, r)) => (d, Some(r)),
                    None => (default_browse_dir(), None),
                };
                let temp_path = dir.join(format!(".randydesk-dl-{transfer_id}.rdpart"));
                match OpenOptions::new()
                    .create(true)
                    .write(true)
                    .truncate(true)
                    .open(&temp_path)
                {
                    Ok(file) => {
                        self.tracker
                            .start(transfer_id, "download", file_name.clone(), total_size);
                        self.active_downloads.insert(
                            transfer_id,
                            ActiveDownload {
                                temp_path,
                                local_dir: dir,
                                file_name,
                                file,
                                written: 0,
                                total_size,
                                completed: false,
                                reply,
                            },
                        );
                    }
                    Err(err) => {
                        if let Some(tx) = reply {
                            let _ = tx.send(Err(format!("No se pudo crear temporal: {err}")));
                        }
                    }
                }
            }
            HostMsg::FileDownloadChunk {
                transfer_id,
                offset,
                data,
            } => {
                let err_msg = if let Some(dl) = self.active_downloads.get_mut(&transfer_id) {
                    if offset != dl.written {
                        Some("Bloque de descarga fuera de orden".to_string())
                    } else if let Err(err) = dl.file.write_all(&data) {
                        Some(format!("Error escribiendo archivo local: {err}"))
                    } else {
                        dl.written = dl.written.saturating_add(data.len() as u64);
                        self.tracker.update(transfer_id, dl.written);
                        None
                    }
                } else {
                    None
                };
                if let Some(msg) = err_msg {
                    self.tracker.fail(transfer_id);
                    if let Some(mut dl) = self.active_downloads.remove(&transfer_id) {
                        if let Some(tx) = dl.reply.take() {
                            let _ = tx.send(Err(msg));
                        }
                    }
                }
            }
            HostMsg::FileTransferDone {
                transfer_id,
                saved_path,
            } => {
                if let Some(mut dl) = self.active_downloads.remove(&transfer_id) {
                    if dl.written != dl.total_size {
                        self.tracker.fail(transfer_id);
                        if let Some(tx) = dl.reply.take() {
                            let _ = tx.send(Err(format!(
                                "Descarga incompleta ({} de {} bytes)",
                                dl.written, dl.total_size
                            )));
                        }
                        return;
                    }
                    let _ = dl.file.flush();
                    let dest = unique_dest_path(&dl.local_dir, &dl.file_name);
                    match fs::rename(&dl.temp_path, &dest) {
                        Ok(()) => {
                            dl.completed = true;
                            self.tracker.finish(transfer_id);
                            if let Some(tx) = dl.reply.take() {
                                let _ = tx.send(Ok(dest.to_string_lossy().to_string()));
                            }
                        }
                        Err(err) => {
                            self.tracker.fail(transfer_id);
                            if let Some(tx) = dl.reply.take() {
                                let _ = tx.send(Err(format!("Error guardando descarga: {err}")));
                            }
                        }
                    }
                } else if let Some(tx) = self.pending_uploads.remove(&transfer_id) {
                    self.tracker.finish(transfer_id);
                    let _ = tx.send(Ok(saved_path));
                }
            }
            HostMsg::FileTransferError {
                transfer_id,
                message,
            } => {
                self.tracker.fail(transfer_id);
                if let Some((_, tx)) = self.pending_downloads.remove(&transfer_id) {
                    let _ = tx.send(Err(message.clone()));
                }
                if let Some(mut dl) = self.active_downloads.remove(&transfer_id) {
                    if let Some(tx) = dl.reply.take() {
                        let _ = tx.send(Err(message.clone()));
                    }
                }
                if let Some(tx) = self.pending_uploads.remove(&transfer_id) {
                    let _ = tx.send(Err(message));
                }
            }
            _ => {}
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
        assert_eq!(compute_transfer_percent(0, 0, "active"), 0);
        assert_eq!(compute_transfer_percent(0, 0, "done"), 100);
    }
}
