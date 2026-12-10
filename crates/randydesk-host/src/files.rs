//! Exploración segura de archivos del host y transferencias por bloques cifrados (`128 KiB` Relay / `1 MiB` QUIC directo) con E/S en disco de alto rendimiento (`4 MiB` + pre-asignación).

use crate::capture::MonitorGeometry;
use crate::drop_target::{
    map_norm_to_screen_point, primary_monitor_geometry, resolve_active_user_desktop,
    resolve_active_user_temp_dir, resolve_drop_target_at, send_file_to_active_user_recycle_bin,
    ResolvedDropTarget,
};
use anyhow::{anyhow, Result};
use randydesk_proto::{
    parse_drop_at_dir, ClientMsg, FileEntry, HostMsg, FILE_CHUNK_SIZE, FILE_IO_BUFFER_BYTES,
};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File, OpenOptions};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};
use tokio::sync::mpsc;

/// Ruta especial que indica listar las unidades lógicas de Windows (`C:\`, `D:\`, etc.).
pub const DRIVES_SENTINEL: &str = "__DRIVES__";

/// Devuelve el directorio inicial seguro para abrir el navegador remoto de archivos.
pub fn default_browse_dir() -> PathBuf {
    resolve_active_user_desktop()
}

/// Valida que un nombre de archivo o carpeta sea un componente simple sin path traversal.
pub fn sanitize_file_name(name: &str) -> Result<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return Err(anyhow!("Nombre de archivo o carpeta inválido"));
    }
    if trimmed.chars().any(|c| {
        matches!(
            c,
            '/' | '\\' | ':' | '\0' | '*' | '?' | '"' | '<' | '>' | '|'
        )
    }) {
        return Err(anyhow!("El nombre contiene caracteres no permitidos"));
    }
    Ok(trimmed.to_string())
}

/// Calcula una ruta destino sin sobrescribir archivos existentes (`archivo (1).ext`).
pub fn unique_dest_path(dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let p = Path::new(file_name);
    let stem = p
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("archivo");
    let ext = p.extension().and_then(|e| e.to_str());
    for n in 1..=9999u32 {
        let next_name = match ext {
            Some(e) if !e.is_empty() => format!("{stem} ({n}).{e}"),
            _ => format!("{stem} ({n})"),
        };
        let next = dir.join(next_name);
        if !next.exists() {
            return next;
        }
    }
    candidate
}

/// Enumera un directorio o lista de unidades del equipo host y construye `HostMsg::FileListResp`.
pub fn list_directory(raw_path: &str) -> HostMsg {
    let trimmed = raw_path.trim();
    if trimmed == DRIVES_SENTINEL {
        let mut entries = Vec::new();
        for letter in b'A'..=b'Z' {
            let root = format!("{}:\\", letter as char);
            if Path::new(&root).exists() {
                entries.push(FileEntry {
                    name: root,
                    is_dir: true,
                    size: 0,
                    modified_unix: 0,
                });
            }
        }
        return HostMsg::FileListResp {
            path: DRIVES_SENTINEL.to_string(),
            parent: None,
            entries,
            error: None,
        };
    }

    let dir = if trimmed.is_empty() {
        default_browse_dir()
    } else {
        PathBuf::from(trimmed)
    };
    let display_path = dir.to_string_lossy().to_string();
    let parent = match dir.parent() {
        Some(p) if !p.as_os_str().is_empty() => Some(p.to_string_lossy().to_string()),
        _ => Some(DRIVES_SENTINEL.to_string()),
    };

    let read_dir = match fs::read_dir(&dir) {
        Ok(rd) => rd,
        Err(err) => {
            return HostMsg::FileListResp {
                path: display_path,
                parent,
                entries: Vec::new(),
                error: Some(format!("No se pudo leer la carpeta: {err}")),
            };
        }
    };

    let mut entries = Vec::new();
    for entry in read_dir.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let meta = entry.metadata();
        let (is_dir, size, modified_unix) = match meta {
            Ok(m) => {
                let ts = m
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                (m.is_dir(), if m.is_dir() { 0 } else { m.len() }, ts)
            }
            Err(_) => (false, 0, 0),
        };
        entries.push(FileEntry {
            name,
            is_dir,
            size,
            modified_unix,
        });
    }

    entries.sort_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    HostMsg::FileListResp {
        path: display_path,
        parent,
        entries,
        error: None,
    }
}

/// Crea una subcarpeta dentro de `parent_dir` y devuelve el listado actualizado.
pub fn create_directory(parent_dir: &str, name: &str) -> HostMsg {
    let base = if parent_dir.trim().is_empty() {
        default_browse_dir()
    } else {
        PathBuf::from(parent_dir.trim())
    };
    let clean = match sanitize_file_name(name) {
        Ok(c) => c,
        Err(err) => {
            return HostMsg::FileListResp {
                path: base.to_string_lossy().to_string(),
                parent: base.parent().map(|p| p.to_string_lossy().to_string()),
                entries: Vec::new(),
                error: Some(format!("{err}")),
            };
        }
    };
    let target = base.join(clean);
    if let Err(err) = fs::create_dir_all(&target) {
        return HostMsg::FileListResp {
            path: base.to_string_lossy().to_string(),
            parent: base.parent().map(|p| p.to_string_lossy().to_string()),
            entries: Vec::new(),
            error: Some(format!("No se pudo crear la carpeta: {err}")),
        };
    }
    list_directory(&base.to_string_lossy())
}

enum UploadCmd {
    Write {
        offset: u64,
        data: Vec<u8>,
    },
    Finish {
        sync_reply: Option<std::sync::mpsc::SyncSender<std::result::Result<String, String>>>,
    },
}

struct ActiveUpload {
    cmd_tx: Option<mpsc::Sender<UploadCmd>>,
    expected_offset: u64,
    total_size: u64,
    cancel_flag: Arc<AtomicBool>,
    error_reported: Arc<AtomicBool>,
    detached_for_finish: bool,
    join_handle: Option<std::thread::JoinHandle<()>>,
}

impl Drop for ActiveUpload {
    fn drop(&mut self) {
        if !self.detached_for_finish {
            self.cancel_flag.store(true, Ordering::Release);
            self.cmd_tx.take();
            if let Some(handle) = self.join_handle.take() {
                let _ = handle.join();
            }
        }
    }
}

/// Envía un mensaje al canal de salida sin bloquear indefinidamente si la transferencia fue cancelada.
fn send_host_msg_cancellable(
    out_tx: &mpsc::Sender<HostMsg>,
    mut msg: HostMsg,
    cancel_flag: &AtomicBool,
) {
    loop {
        match out_tx.try_send(msg) {
            Ok(()) => return,
            Err(mpsc::error::TrySendError::Closed(_)) => return,
            Err(mpsc::error::TrySendError::Full(returned)) => {
                if cancel_flag.load(Ordering::Acquire) {
                    return;
                }
                msg = returned;
                std::thread::sleep(Duration::from_millis(2));
            }
        }
    }
}

/// Envía un comando al hilo escritor desde APIs síncronas sin hacer panic dentro ni fuera de Tokio.
fn send_upload_cmd_sync(
    tx: &mpsc::Sender<UploadCmd>,
    mut cmd: UploadCmd,
) -> std::result::Result<(), ()> {
    match tx.try_send(cmd) {
        Ok(()) => return Ok(()),
        Err(mpsc::error::TrySendError::Closed(_)) => return Err(()),
        Err(mpsc::error::TrySendError::Full(returned)) => {
            cmd = returned;
        }
    }
    if tokio::runtime::Handle::try_current().is_err() {
        return tx.blocking_send(cmd).map_err(|_| ());
    }
    loop {
        std::thread::sleep(Duration::from_millis(1));
        match tx.try_send(cmd) {
            Ok(()) => return Ok(()),
            Err(mpsc::error::TrySendError::Closed(_)) => return Err(()),
            Err(mpsc::error::TrySendError::Full(returned)) => {
                cmd = returned;
            }
        }
    }
}

/// Lee hasta llenar `buf` por completo o alcanzar EOF, evitando bloques parciales en bordes de `BufReader`.
fn read_full_chunk(reader: &mut impl Read, buf: &mut [u8]) -> std::io::Result<usize> {
    let mut total = 0usize;
    while total < buf.len() {
        match reader.read(&mut buf[total..]) {
            Ok(0) => break,
            Ok(n) => total += n,
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(err) => return Err(err),
        }
    }
    Ok(total)
}

enum UploadDestination {
    /// Guardar el archivo final directamente en una carpeta del sistema de archivos.
    Directory(PathBuf),
    /// Escribir en `<user_temp>/randydesk_recycle_<id>` y mover a la Papelera real al concluir.
    RecycleBin { staging_dir: PathBuf },
}

fn cleanup_failed_destination(temp_path: &Path, destination: &UploadDestination) {
    let _ = fs::remove_file(temp_path);
    if let UploadDestination::RecycleBin { staging_dir } = destination {
        let _ = fs::remove_dir_all(staging_dir);
    }
}

fn resolve_upload_destination(
    transfer_id: u64,
    remote_dir: &str,
    monitor: Option<MonitorGeometry>,
) -> std::result::Result<(UploadDestination, PathBuf), String> {
    if let Some((x_norm, y_norm)) = parse_drop_at_dir(remote_dir) {
        let geom = monitor.unwrap_or_else(primary_monitor_geometry);
        let (sx, sy) = map_norm_to_screen_point(x_norm, y_norm, geom);
        match resolve_drop_target_at(sx, sy) {
            ResolvedDropTarget::Directory(dir) => {
                if !dir.is_dir() {
                    return Err("La carpeta de destino remota no existe".to_string());
                }
                let temp_path = dir.join(format!(".randydesk-{transfer_id}.rdpart"));
                return Ok((UploadDestination::Directory(dir), temp_path));
            }
            ResolvedDropTarget::RecycleBin => {
                let base_temp = resolve_active_user_temp_dir();
                let candidate = base_temp.join(format!("randydesk_recycle_{transfer_id}"));
                let staging_dir = if candidate.exists() {
                    base_temp.join(format!(
                        "randydesk_recycle_{}_{transfer_id}",
                        std::process::id()
                    ))
                } else {
                    candidate
                };
                fs::create_dir_all(&staging_dir).map_err(|err| {
                    format!("No se pudo crear carpeta temporal para la Papelera: {err}")
                })?;
                let temp_path = staging_dir.join(format!(".randydesk-{transfer_id}.rdpart"));
                return Ok((UploadDestination::RecycleBin { staging_dir }, temp_path));
            }
        }
    }

    let dir = if remote_dir.trim().is_empty() || remote_dir.trim() == DRIVES_SENTINEL {
        default_browse_dir()
    } else {
        PathBuf::from(remote_dir.trim())
    };
    if !dir.is_dir() {
        return Err("La carpeta de destino remota no existe".to_string());
    }
    let temp_path = dir.join(format!(".randydesk-{transfer_id}.rdpart"));
    Ok((UploadDestination::Directory(dir), temp_path))
}

#[allow(clippy::too_many_arguments)]
fn run_upload_worker(
    transfer_id: u64,
    temp_path: PathBuf,
    destination: UploadDestination,
    file_name: String,
    total_size: u64,
    mut cmd_rx: mpsc::Receiver<UploadCmd>,
    out_tx: Option<mpsc::Sender<HostMsg>>,
    cancel_flag: Arc<AtomicBool>,
    error_reported: Arc<AtomicBool>,
    init_tx: Option<std::sync::mpsc::SyncSender<std::result::Result<(), String>>>,
) {
    let file = match OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&temp_path)
    {
        Ok(f) => f,
        Err(err) => {
            cleanup_failed_destination(&temp_path, &destination);
            let message = format!(
                "No se pudo crear archivo temporal {}: {err}",
                temp_path.display()
            );
            if let Some(itx) = init_tx {
                let _ = itx.send(Err(message));
            } else if let Some(tx) = out_tx.as_ref() {
                error_reported.store(true, Ordering::Release);
                send_host_msg_cancellable(
                    tx,
                    HostMsg::FileTransferError {
                        transfer_id,
                        message,
                    },
                    &cancel_flag,
                );
            }
            return;
        }
    };

    if total_size > 0 {
        if let Err(err) = file.set_len(total_size) {
            drop(file);
            cleanup_failed_destination(&temp_path, &destination);
            let message = format!(
                "No se pudo reservar espacio en disco ({total_size} bytes; espacio insuficiente o permiso denegado): {err}"
            );
            if let Some(itx) = init_tx {
                let _ = itx.send(Err(message));
            } else if let Some(tx) = out_tx.as_ref() {
                error_reported.store(true, Ordering::Release);
                send_host_msg_cancellable(
                    tx,
                    HostMsg::FileTransferError {
                        transfer_id,
                        message,
                    },
                    &cancel_flag,
                );
            }
            return;
        }
    }

    if let Some(itx) = init_tx {
        let _ = itx.send(Ok(()));
    }

    let mut writer = Some(BufWriter::with_capacity(FILE_IO_BUFFER_BYTES, file));
    let mut written = 0u64;
    let mut completed = false;
    let mut pending_sync_reply: Option<
        std::sync::mpsc::SyncSender<std::result::Result<String, String>>,
    > = None;

    let outcome: std::result::Result<Option<String>, String> = loop {
        if cancel_flag.load(Ordering::Acquire) {
            break Ok(None);
        }
        match cmd_rx.blocking_recv() {
            Some(UploadCmd::Write { offset, data }) => {
                if cancel_flag.load(Ordering::Acquire) {
                    break Ok(None);
                }
                if offset != written {
                    break Err(format!(
                        "Desplazamiento inválido (esperado {written}, recibido {offset})"
                    ));
                }
                let new_written = written.saturating_add(data.len() as u64);
                if new_written > total_size {
                    break Err(format!(
                        "El archivo supera el tamaño declarado ({new_written} > {total_size} bytes)"
                    ));
                }
                if let Some(w) = writer.as_mut() {
                    if let Err(err) = w.write_all(&data) {
                        break Err(format!("Error escribiendo archivo: {err}"));
                    }
                }
                written = new_written;
            }
            Some(UploadCmd::Finish { sync_reply }) => {
                pending_sync_reply = sync_reply;
                if written != total_size {
                    break Err(format!(
                        "Tamaño incompleto ({written} de {total_size} bytes)"
                    ));
                }
                if let Some(mut w) = writer.take() {
                    if let Err(err) = w.flush() {
                        drop(w);
                        break Err(format!("Error vaciando búfer de escritura en disco: {err}"));
                    }
                    // Cerrar handle de Windows antes de `fs::rename` para evitar error de archivo en uso.
                    drop(w);
                }
                match &destination {
                    UploadDestination::Directory(final_dir) => {
                        let dest = unique_dest_path(final_dir, &file_name);
                        if let Err(err) = fs::rename(&temp_path, &dest) {
                            break Err(format!("Error al guardar archivo final: {err}"));
                        }
                        completed = true;
                        break Ok(Some(dest.to_string_lossy().to_string()));
                    }
                    UploadDestination::RecycleBin { staging_dir } => {
                        let staged_final = staging_dir.join(&file_name);
                        if let Err(err) = fs::rename(&temp_path, &staged_final) {
                            break Err(format!(
                                "Error al preparar archivo para la Papelera: {err}"
                            ));
                        }
                        if let Err(err) = send_file_to_active_user_recycle_bin(&staged_final) {
                            let _ = fs::remove_dir_all(staging_dir);
                            break Err(format!(
                                "No se pudo enviar '{file_name}' a la Papelera de reciclaje: {err}"
                            ));
                        }
                        let _ = fs::remove_dir(staging_dir);
                        completed = true;
                        break Ok(Some(format!("Papelera de reciclaje ({file_name})")));
                    }
                }
            }
            None => break Ok(None),
        }
    };

    drop(writer);
    if !completed {
        cleanup_failed_destination(&temp_path, &destination);
    }

    match outcome {
        Ok(Some(saved_path)) => {
            if let Some(reply) = pending_sync_reply {
                let _ = reply.send(Ok(saved_path));
            } else if let Some(tx) = out_tx.as_ref() {
                send_host_msg_cancellable(
                    tx,
                    HostMsg::FileTransferDone {
                        transfer_id,
                        saved_path,
                    },
                    &cancel_flag,
                );
            }
        }
        Ok(None) => {
            if let Some(reply) = pending_sync_reply {
                let _ = reply.send(Err("Transferencia cancelada".to_string()));
            }
        }
        Err(message) => {
            if let Some(reply) = pending_sync_reply {
                let _ = reply.send(Err(message));
            } else if let Some(tx) = out_tx.as_ref() {
                error_reported.store(true, Ordering::Release);
                send_host_msg_cancellable(
                    tx,
                    HostMsg::FileTransferError {
                        transfer_id,
                        message,
                    },
                    &cancel_flag,
                );
            }
        }
    }
}

/// Gestiona subidas entrantes (`.rdpart` en hilo dedicado `4 MiB`) y descargas salientes por bloques configurables.
pub struct HostFileManager {
    chunk_size: usize,
    active_uploads: HashMap<u64, ActiveUpload>,
    recently_failed_uploads: HashSet<u64>,
    cancelled_downloads: Arc<Mutex<HashSet<u64>>>,
}

impl Default for HostFileManager {
    fn default() -> Self {
        Self::new()
    }
}

impl HostFileManager {
    /// Crea un gestor vacío con tamaño de bloque estándar (`FILE_CHUNK_SIZE` = `128 KiB`).
    pub fn new() -> Self {
        Self::with_chunk_size(FILE_CHUNK_SIZE)
    }

    /// Crea un gestor con tamaño de bloque de descarga personalizado (`1 MiB` en QUIC directo, `128 KiB` en Relay).
    pub fn with_chunk_size(chunk_size: usize) -> Self {
        Self {
            chunk_size: chunk_size.max(4096),
            active_uploads: HashMap::new(),
            recently_failed_uploads: HashSet::new(),
            cancelled_downloads: Arc::new(Mutex::new(HashSet::new())),
        }
    }

    fn mark_failed_upload(&mut self, transfer_id: u64) {
        if self.recently_failed_uploads.len() >= 64 {
            self.recently_failed_uploads.clear();
        }
        self.recently_failed_uploads.insert(transfer_id);
    }

    #[allow(clippy::too_many_arguments)]
    fn start_upload_with_destination(
        &mut self,
        transfer_id: u64,
        destination: UploadDestination,
        temp_path: PathBuf,
        clean_name: String,
        total_size: u64,
        out_tx: Option<mpsc::Sender<HostMsg>>,
        wait_init: bool,
    ) -> std::result::Result<(), String> {
        self.recently_failed_uploads.remove(&transfer_id);
        self.active_uploads.remove(&transfer_id);

        let (cmd_tx, cmd_rx) = mpsc::channel::<UploadCmd>(16);
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let error_reported = Arc::new(AtomicBool::new(false));
        let (init_tx, init_rx) = if wait_init {
            let (tx, rx) = std::sync::mpsc::sync_channel::<std::result::Result<(), String>>(1);
            (Some(tx), Some(rx))
        } else {
            (None, None)
        };

        let cleanup_staging = match &destination {
            UploadDestination::RecycleBin { staging_dir } => Some(staging_dir.clone()),
            UploadDestination::Directory(_) => None,
        };
        let worker_cancel = Arc::clone(&cancel_flag);
        let worker_reported = Arc::clone(&error_reported);
        let join_handle = match std::thread::Builder::new()
            .name("randydesk-host-upload".to_string())
            .spawn(move || {
                run_upload_worker(
                    transfer_id,
                    temp_path,
                    destination,
                    clean_name,
                    total_size,
                    cmd_rx,
                    out_tx,
                    worker_cancel,
                    worker_reported,
                    init_tx,
                );
            }) {
            Ok(h) => h,
            Err(e) => {
                if let Some(dir) = cleanup_staging {
                    let _ = fs::remove_dir_all(dir);
                }
                return Err(format!("No se pudo iniciar hilo de escritura en disco: {e}"));
            }
        };

        if let Some(rx) = init_rx {
            match rx.recv() {
                Ok(Ok(())) => {}
                Ok(Err(err)) => {
                    let _ = join_handle.join();
                    return Err(err);
                }
                Err(_) => {
                    let _ = join_handle.join();
                    return Err("El hilo de escritura finalizó durante la inicialización".to_string());
                }
            }
        }

        self.active_uploads.insert(
            transfer_id,
            ActiveUpload {
                cmd_tx: Some(cmd_tx),
                expected_offset: 0,
                total_size,
                cancel_flag,
                error_reported,
                detached_for_finish: false,
                join_handle: Some(join_handle),
            },
        );
        Ok(())
    }

    /// Inicia una recepción de archivo escribiendo en `.rdpart` pre-asignado sobre un hilo dedicado.
    pub fn start_upload(
        &mut self,
        transfer_id: u64,
        remote_dir: &str,
        file_name: &str,
        total_size: u64,
    ) -> std::result::Result<(), String> {
        self.start_upload_with_monitor(transfer_id, remote_dir, file_name, total_size, None)
    }

    /// Inicia una recepción de archivo conociendo el `MonitorGeometry` activo para resolver marcadores `__DROP_AT__:x,y`.
    pub fn start_upload_with_monitor(
        &mut self,
        transfer_id: u64,
        remote_dir: &str,
        file_name: &str,
        total_size: u64,
        monitor: Option<MonitorGeometry>,
    ) -> std::result::Result<(), String> {
        let clean_name = sanitize_file_name(file_name).map_err(|e| e.to_string())?;
        let (destination, temp_path) =
            resolve_upload_destination(transfer_id, remote_dir, monitor)?;
        self.start_upload_with_destination(
            transfer_id,
            destination,
            temp_path,
            clean_name,
            total_size,
            None,
            true,
        )
    }

    /// Encola un bloque secuencial del archivo en subida hacia el hilo escritor verificando su desplazamiento.
    pub fn write_upload_chunk(
        &mut self,
        transfer_id: u64,
        offset: u64,
        data: &[u8],
    ) -> std::result::Result<(), String> {
        let Some(up) = self.active_uploads.get_mut(&transfer_id) else {
            return Err("Transferencia no iniciada o cancelada".to_string());
        };
        if offset != up.expected_offset {
            return Err(format!(
                "Desplazamiento inválido (esperado {}, recibido {offset})",
                up.expected_offset
            ));
        }
        let new_offset = up.expected_offset.saturating_add(data.len() as u64);
        if new_offset > up.total_size {
            return Err(format!(
                "El archivo supera el tamaño declarado ({new_offset} > {} bytes)",
                up.total_size
            ));
        }
        let Some(tx) = up.cmd_tx.as_ref() else {
            return Err("Transferencia ya cerrada".to_string());
        };
        send_upload_cmd_sync(
            tx,
            UploadCmd::Write {
                offset,
                data: data.to_vec(),
            },
        )
        .map_err(|_| "Error escribiendo archivo en disco".to_string())?;
        up.expected_offset = new_offset;
        Ok(())
    }

    /// Finaliza y renombra el archivo `.rdpart` de forma síncrona evitando sobrescribir archivos existentes.
    pub fn finish_upload(&mut self, transfer_id: u64) -> std::result::Result<String, String> {
        let mut up = self
            .active_uploads
            .remove(&transfer_id)
            .ok_or_else(|| "Transferencia no encontrada".to_string())?;
        let (reply_tx, reply_rx) =
            std::sync::mpsc::sync_channel::<std::result::Result<String, String>>(1);
        if let Some(tx) = up.cmd_tx.take() {
            if send_upload_cmd_sync(
                &tx,
                UploadCmd::Finish {
                    sync_reply: Some(reply_tx),
                },
            )
            .is_err()
            {
                return Err("El hilo de escritura finalizó inesperadamente".to_string());
            }
        }
        up.detached_for_finish = true;
        let result = reply_rx
            .recv()
            .map_err(|_| "El hilo de escritura cerró sin confirmar".to_string())?;
        if let Some(handle) = up.join_handle.take() {
            let _ = handle.join();
        }
        result
    }

    /// Cancela una subida o descarga activa y limpia determinísticamente los temporales `.rdpart`.
    pub fn cancel_transfer(&mut self, transfer_id: u64) {
        self.active_uploads.remove(&transfer_id);
        self.mark_failed_upload(transfer_id);
        if let Ok(mut set) = self.cancelled_downloads.lock() {
            set.insert(transfer_id);
        }
    }

    /// Procesa de forma asíncrona un mensaje de archivos con backpressure natural hacia QUIC/Relay.
    /// Devuelve `None` si fue atendido o `Some(msg)` si corresponde a otro subsistema.
    pub async fn handle_client_msg_async(
        &mut self,
        msg: ClientMsg,
        out_tx: &mpsc::Sender<HostMsg>,
    ) -> Option<ClientMsg> {
        self.handle_client_msg_async_with_monitor(msg, out_tx, None)
            .await
    }

    /// Procesa de forma asíncrona un mensaje de archivos pasando la geometría del monitor capturado
    /// para resolver coordenadas `__DROP_AT__:x,y` sin bloquear hilos del runtime Tokio.
    pub async fn handle_client_msg_async_with_monitor(
        &mut self,
        msg: ClientMsg,
        out_tx: &mpsc::Sender<HostMsg>,
        monitor: Option<MonitorGeometry>,
    ) -> Option<ClientMsg> {
        match msg {
            ClientMsg::FileListReq { path } => {
                let resp = tokio::task::spawn_blocking(move || list_directory(&path))
                    .await
                    .unwrap_or_else(|_| HostMsg::FileListResp {
                        path: String::new(),
                        parent: None,
                        entries: Vec::new(),
                        error: Some("Error interno listando directorio".to_string()),
                    });
                let _ = out_tx.send(resp).await;
                None
            }
            ClientMsg::FileMkdir { parent_dir, name } => {
                let resp = tokio::task::spawn_blocking(move || create_directory(&parent_dir, &name))
                    .await
                    .unwrap_or_else(|_| HostMsg::FileListResp {
                        path: String::new(),
                        parent: None,
                        entries: Vec::new(),
                        error: Some("Error interno creando carpeta".to_string()),
                    });
                let _ = out_tx.send(resp).await;
                None
            }
            ClientMsg::FileUploadStart {
                transfer_id,
                remote_dir,
                file_name,
                total_size,
            } => {
                let start_res = match sanitize_file_name(&file_name) {
                    Err(err) => Err(err.to_string()),
                    Ok(clean_name) => {
                        let resolved = if parse_drop_at_dir(&remote_dir).is_some() {
                            let remote_dir_owned = remote_dir.clone();
                            tokio::task::spawn_blocking(move || {
                                resolve_upload_destination(transfer_id, &remote_dir_owned, monitor)
                            })
                            .await
                            .unwrap_or_else(|_| {
                                Err("Error interno resolviendo destino de soltado".to_string())
                            })
                        } else {
                            resolve_upload_destination(transfer_id, &remote_dir, monitor)
                        };
                        match resolved {
                            Ok((destination, temp_path)) => self.start_upload_with_destination(
                                transfer_id,
                                destination,
                                temp_path,
                                clean_name,
                                total_size,
                                Some(out_tx.clone()),
                                false,
                            ),
                            Err(err) => Err(err),
                        }
                    }
                };
                if let Err(message) = start_res {
                    self.mark_failed_upload(transfer_id);
                    let _ = out_tx
                        .send(HostMsg::FileTransferError {
                            transfer_id,
                            message,
                        })
                        .await;
                }
                None
            }
            ClientMsg::FileUploadChunk {
                transfer_id,
                offset,
                data,
            } => {
                enum ChunkOutcome {
                    Ok,
                    Error(String),
                    WorkerFailed { already_reported: bool },
                    Missing,
                }
                let outcome = if let Some(up) = self.active_uploads.get_mut(&transfer_id) {
                    if offset != up.expected_offset {
                        ChunkOutcome::Error(format!(
                            "Desplazamiento inválido (esperado {}, recibido {offset})",
                            up.expected_offset
                        ))
                    } else {
                        let new_offset = up.expected_offset.saturating_add(data.len() as u64);
                        if new_offset > up.total_size {
                            ChunkOutcome::Error(format!(
                                "El archivo supera el tamaño declarado ({new_offset} > {} bytes)",
                                up.total_size
                            ))
                        } else if let Some(tx) = up.cmd_tx.as_ref() {
                            if tx.send(UploadCmd::Write { offset, data }).await.is_ok() {
                                up.expected_offset = new_offset;
                                ChunkOutcome::Ok
                            } else {
                                ChunkOutcome::WorkerFailed {
                                    already_reported: up.error_reported.load(Ordering::Acquire),
                                }
                            }
                        } else {
                            ChunkOutcome::WorkerFailed {
                                already_reported: up.error_reported.load(Ordering::Acquire),
                            }
                        }
                    }
                } else {
                    ChunkOutcome::Missing
                };

                match outcome {
                    ChunkOutcome::Ok => {}
                    ChunkOutcome::Error(message) => {
                        self.active_uploads.remove(&transfer_id);
                        self.mark_failed_upload(transfer_id);
                        let _ = out_tx
                            .send(HostMsg::FileTransferError {
                                transfer_id,
                                message,
                            })
                            .await;
                    }
                    ChunkOutcome::WorkerFailed { already_reported } => {
                        self.active_uploads.remove(&transfer_id);
                        self.mark_failed_upload(transfer_id);
                        if !already_reported {
                            let _ = out_tx
                                .send(HostMsg::FileTransferError {
                                    transfer_id,
                                    message: "Error escribiendo archivo en disco".to_string(),
                                })
                                .await;
                        }
                    }
                    ChunkOutcome::Missing => {
                        if !self.recently_failed_uploads.contains(&transfer_id) {
                            let _ = out_tx
                                .send(HostMsg::FileTransferError {
                                    transfer_id,
                                    message: "Transferencia no iniciada o cancelada".to_string(),
                                })
                                .await;
                        }
                    }
                }
                None
            }
            ClientMsg::FileUploadFinish { transfer_id } => {
                if let Some(mut up) = self.active_uploads.remove(&transfer_id) {
                    let send_res = if let Some(tx) = up.cmd_tx.as_ref() {
                        tx.send(UploadCmd::Finish { sync_reply: None }).await
                    } else {
                        Ok(())
                    };
                    match send_res {
                        Ok(()) => {
                            up.detached_for_finish = true;
                            up.cmd_tx.take();
                        }
                        Err(_) => {
                            if !up.error_reported.load(Ordering::Acquire) {
                                let _ = out_tx
                                    .send(HostMsg::FileTransferError {
                                        transfer_id,
                                        message: "El hilo de escritura finalizó inesperadamente"
                                            .to_string(),
                                    })
                                    .await;
                            }
                        }
                    }
                } else if !self.recently_failed_uploads.contains(&transfer_id) {
                    let _ = out_tx
                        .send(HostMsg::FileTransferError {
                            transfer_id,
                            message: "Transferencia no encontrada".to_string(),
                        })
                        .await;
                }
                None
            }
            ClientMsg::FileDownloadReq {
                transfer_id,
                remote_path,
            } => {
                self.spawn_download(transfer_id, remote_path, out_tx.clone());
                None
            }
            ClientMsg::FileTransferCancel { transfer_id } => {
                self.cancel_transfer(transfer_id);
                None
            }
            other => Some(other),
        }
    }

    /// Procesa síncronamente un mensaje de control de archivos (compatibilidad con sesiones legadas `< v7` y pruebas).
    pub fn handle_client_msg(
        &mut self,
        msg: ClientMsg,
        out_tx: &mpsc::Sender<HostMsg>,
    ) -> Option<ClientMsg> {
        self.handle_client_msg_with_monitor(msg, out_tx, None)
    }

    /// Procesa síncronamente un mensaje de control de archivos conociendo el monitor activo.
    pub fn handle_client_msg_with_monitor(
        &mut self,
        msg: ClientMsg,
        out_tx: &mpsc::Sender<HostMsg>,
        monitor: Option<MonitorGeometry>,
    ) -> Option<ClientMsg> {
        match msg {
            ClientMsg::FileListReq { path } => {
                let _ = out_tx.try_send(list_directory(&path));
                None
            }
            ClientMsg::FileMkdir { parent_dir, name } => {
                let _ = out_tx.try_send(create_directory(&parent_dir, &name));
                None
            }
            ClientMsg::FileUploadStart {
                transfer_id,
                remote_dir,
                file_name,
                total_size,
            } => {
                if let Err(message) = self.start_upload_with_monitor(
                    transfer_id,
                    &remote_dir,
                    &file_name,
                    total_size,
                    monitor,
                ) {
                    let _ = out_tx.try_send(HostMsg::FileTransferError {
                        transfer_id,
                        message,
                    });
                }
                None
            }
            ClientMsg::FileUploadChunk {
                transfer_id,
                offset,
                data,
            } => {
                if let Err(message) = self.write_upload_chunk(transfer_id, offset, &data) {
                    self.active_uploads.remove(&transfer_id);
                    let _ = out_tx.try_send(HostMsg::FileTransferError {
                        transfer_id,
                        message,
                    });
                }
                None
            }
            ClientMsg::FileUploadFinish { transfer_id } => {
                let resp = match self.finish_upload(transfer_id) {
                    Ok(saved_path) => HostMsg::FileTransferDone {
                        transfer_id,
                        saved_path,
                    },
                    Err(message) => HostMsg::FileTransferError {
                        transfer_id,
                        message,
                    },
                };
                let _ = out_tx.try_send(resp);
                None
            }
            ClientMsg::FileDownloadReq {
                transfer_id,
                remote_path,
            } => {
                self.spawn_download(transfer_id, remote_path, out_tx.clone());
                None
            }
            ClientMsg::FileTransferCancel { transfer_id } => {
                self.cancel_transfer(transfer_id);
                None
            }
            other => Some(other),
        }
    }

    /// Lanza en un hilo bloqueante dedicado la lectura con `BufReader(4 MiB)` y envío por bloques de un archivo remoto.
    pub fn spawn_download(
        &self,
        transfer_id: u64,
        remote_path: String,
        out_tx: mpsc::Sender<HostMsg>,
    ) {
        let cancelled = Arc::clone(&self.cancelled_downloads);
        let chunk_size = self.chunk_size;
        let err_tx = out_tx.clone();
        let spawn_res = std::thread::Builder::new()
            .name("randydesk-host-download".to_string())
            .spawn(move || {
                let path = PathBuf::from(&remote_path);
                let file_name = match path.file_name().and_then(|n| n.to_str()) {
                    Some(n) if !n.is_empty() => n.to_string(),
                    _ => {
                        let _ = out_tx.blocking_send(HostMsg::FileTransferError {
                            transfer_id,
                            message: "Ruta de archivo inválida".to_string(),
                        });
                        return;
                    }
                };
                let file = match File::open(&path) {
                    Ok(f) => f,
                    Err(err) => {
                        let _ = out_tx.blocking_send(HostMsg::FileTransferError {
                            transfer_id,
                            message: format!("No se pudo abrir archivo: {err}"),
                        });
                        return;
                    }
                };
                let total_size = match file.metadata() {
                    Ok(m) if m.is_file() => m.len(),
                    Ok(_) => {
                        let _ = out_tx.blocking_send(HostMsg::FileTransferError {
                            transfer_id,
                            message: "Solo se pueden descargar archivos".to_string(),
                        });
                        return;
                    }
                    Err(err) => {
                        let _ = out_tx.blocking_send(HostMsg::FileTransferError {
                            transfer_id,
                            message: format!("Error leyendo metadatos: {err}"),
                        });
                        return;
                    }
                };

                if out_tx
                    .blocking_send(HostMsg::FileDownloadMeta {
                        transfer_id,
                        file_name,
                        total_size,
                    })
                    .is_err()
                {
                    return;
                }

                let mut reader = BufReader::with_capacity(FILE_IO_BUFFER_BYTES, file);
                let mut offset = 0u64;
                let mut buf = vec![0u8; chunk_size];
                loop {
                    if cancelled
                        .lock()
                        .map(|mut s| s.remove(&transfer_id))
                        .unwrap_or(false)
                    {
                        let _ = out_tx.blocking_send(HostMsg::FileTransferError {
                            transfer_id,
                            message: "Transferencia cancelada".to_string(),
                        });
                        return;
                    }

                    match read_full_chunk(&mut reader, &mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            let chunk = buf[..n].to_vec();
                            if out_tx
                                .blocking_send(HostMsg::FileDownloadChunk {
                                    transfer_id,
                                    offset,
                                    data: chunk,
                                })
                                .is_err()
                            {
                                return;
                            }
                            offset = offset.saturating_add(n as u64);
                        }
                        Err(err) => {
                            let _ = out_tx.blocking_send(HostMsg::FileTransferError {
                                transfer_id,
                                message: format!("Error leyendo archivo: {err}"),
                            });
                            return;
                        }
                    }
                }

                let _ = out_tx.blocking_send(HostMsg::FileTransferDone {
                    transfer_id,
                    saved_path: remote_path,
                });
            });

        if let Err(err) = spawn_res {
            let _ = err_tx.try_send(HostMsg::FileTransferError {
                transfer_id,
                message: format!("No se pudo iniciar hilo de lectura de descarga: {err}"),
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_blocks_traversal_and_reserved_chars() {
        assert_eq!(sanitize_file_name("informe.pdf").unwrap(), "informe.pdf");
        assert!(sanitize_file_name("").is_err());
        assert!(sanitize_file_name("..").is_err());
        assert!(sanitize_file_name("../secreto.txt").is_err());
        assert!(sanitize_file_name(r"a\b").is_err());
        assert!(sanitize_file_name("C:test").is_err());
    }

    #[test]
    fn upload_lifecycle_renames_safely_and_cancel_cleans_rdpart() {
        let base = std::env::temp_dir().join(format!("randydesk-files-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let dir_str = base.to_string_lossy().to_string();

        let mut mgr = HostFileManager::new();
        mgr.start_upload(1, &dir_str, "nota.txt", 10).unwrap();
        mgr.write_upload_chunk(1, 0, b"hola ").unwrap();
        mgr.write_upload_chunk(1, 5, b"mundo").unwrap();
        let saved1 = mgr.finish_upload(1).unwrap();
        assert_eq!(fs::read_to_string(&saved1).unwrap(), "hola mundo");

        // Segunda subida con mismo nombre no sobrescribe la primera
        mgr.start_upload(2, &dir_str, "nota.txt", 4).unwrap();
        mgr.write_upload_chunk(2, 0, b"1234").unwrap();
        let saved2 = mgr.finish_upload(2).unwrap();
        assert_ne!(saved1, saved2);
        assert!(saved2.contains("nota (1).txt"));

        // Cancelación limpia temporal .rdpart
        mgr.start_upload(3, &dir_str, "abortado.bin", 100).unwrap();
        mgr.write_upload_chunk(3, 0, b"abc").unwrap();
        mgr.cancel_transfer(3);
        assert!(!base.join(".randydesk-3.rdpart").exists());

        let HostMsg::FileListResp { entries, error, .. } = list_directory(&dir_str) else {
            panic!("se esperaba FileListResp");
        };
        assert!(error.is_none());
        assert_eq!(entries.len(), 2);

        let _ = fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn async_buffered_upload_preallocates_roundtrips_multichunk_and_cleans_cancel() {
        use randydesk_proto::FILE_CHUNK_SIZE_DIRECT;

        let base = std::env::temp_dir().join(format!(
            "randydesk-files-async-test-{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let dir_str = base.to_string_lossy().to_string();

        let (out_tx, mut out_rx) = mpsc::channel::<HostMsg>(16);
        let mut mgr = HostFileManager::with_chunk_size(FILE_CHUNK_SIZE_DIRECT);

        // 1. Subida multi-bloque (~2.5 MiB) usando canal acotado + BufWriter(4 MiB) + set_len
        let total_len = 2 * FILE_CHUNK_SIZE_DIRECT + 137_513;
        let payload: Vec<u8> = (0..total_len).map(|i| ((i * 31) ^ (i >> 7)) as u8).collect();

        assert!(mgr
            .handle_client_msg_async(
                ClientMsg::FileUploadStart {
                    transfer_id: 10,
                    remote_dir: dir_str.clone(),
                    file_name: "paquete.bin".to_string(),
                    total_size: total_len as u64,
                },
                &out_tx,
            )
            .await
            .is_none());

        let mut offset = 0u64;
        for chunk in payload.chunks(FILE_CHUNK_SIZE_DIRECT) {
            assert!(mgr
                .handle_client_msg_async(
                    ClientMsg::FileUploadChunk {
                        transfer_id: 10,
                        offset,
                        data: chunk.to_vec(),
                    },
                    &out_tx,
                )
                .await
                .is_none());
            offset += chunk.len() as u64;
        }

        assert!(mgr
            .handle_client_msg_async(
                ClientMsg::FileUploadFinish { transfer_id: 10 },
                &out_tx,
            )
            .await
            .is_none());

        let saved_path = match tokio::time::timeout(Duration::from_secs(5), out_rx.recv())
            .await
            .expect("timeout esperando FileTransferDone")
            .expect("canal cerrado")
        {
            HostMsg::FileTransferDone {
                transfer_id: 10,
                saved_path,
            } => saved_path,
            other => panic!("se esperaba FileTransferDone(10), llegó {other:?}"),
        };
        assert_eq!(fs::read(&saved_path).unwrap(), payload);
        assert!(!base.join(".randydesk-10.rdpart").exists());

        // 2. Descarga con bloques de 1 MiB (FILE_CHUNK_SIZE_DIRECT) y BufReader(4 MiB)
        assert!(mgr
            .handle_client_msg_async(
                ClientMsg::FileDownloadReq {
                    transfer_id: 11,
                    remote_path: saved_path.clone(),
                },
                &out_tx,
            )
            .await
            .is_none());

        let mut downloaded = Vec::with_capacity(total_len);
        let mut chunk_sizes = Vec::new();
        loop {
            match tokio::time::timeout(Duration::from_secs(5), out_rx.recv())
                .await
                .expect("timeout leyendo descarga")
                .expect("canal descarga cerrado")
            {
                HostMsg::FileDownloadMeta {
                    transfer_id: 11,
                    file_name,
                    total_size,
                } => {
                    assert_eq!(file_name, "paquete.bin");
                    assert_eq!(total_size, total_len as u64);
                }
                HostMsg::FileDownloadChunk {
                    transfer_id: 11,
                    offset,
                    data,
                } => {
                    assert_eq!(offset, downloaded.len() as u64);
                    chunk_sizes.push(data.len());
                    downloaded.extend_from_slice(&data);
                }
                HostMsg::FileTransferDone {
                    transfer_id: 11, ..
                } => break,
                other => panic!("mensaje inesperado en descarga: {other:?}"),
            }
        }
        assert_eq!(downloaded, payload);
        assert_eq!(
            chunk_sizes,
            vec![FILE_CHUNK_SIZE_DIRECT, FILE_CHUNK_SIZE_DIRECT, 137_513]
        );

        // 3. Pre-asignación `set_len` y limpieza determinista de `.rdpart` al cancelar
        let cancel_total = 2 * 1024 * 1024u64;
        assert!(mgr
            .handle_client_msg_async(
                ClientMsg::FileUploadStart {
                    transfer_id: 12,
                    remote_dir: dir_str,
                    file_name: "cancelado.bin".to_string(),
                    total_size: cancel_total,
                },
                &out_tx,
            )
            .await
            .is_none());
        assert!(mgr
            .handle_client_msg_async(
                ClientMsg::FileUploadChunk {
                    transfer_id: 12,
                    offset: 0,
                    data: vec![0xAB; 64 * 1024],
                },
                &out_tx,
            )
            .await
            .is_none());

        let rdpart = base.join(".randydesk-12.rdpart");
        let mut preallocated_len = None;
        for _ in 0..50 {
            if let Ok(meta) = fs::metadata(&rdpart) {
                if meta.len() == cancel_total {
                    preallocated_len = Some(meta.len());
                    break;
                }
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            preallocated_len,
            Some(cancel_total),
            "el archivo .rdpart debe pre-asignarse a total_size con set_len"
        );

        assert!(mgr
            .handle_client_msg_async(
                ClientMsg::FileTransferCancel { transfer_id: 12 },
                &out_tx,
            )
            .await
            .is_none());
        assert!(
            !rdpart.exists(),
            "cancelar debe cerrar el handle y borrar .rdpart determinísticamente"
        );

        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn recycle_staging_upload_cleans_rdpart_and_folder_on_cancel() {
        let staging_dir = std::env::temp_dir().join(format!(
            "randydesk_recycle_cancel_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&staging_dir);
        fs::create_dir_all(&staging_dir).unwrap();
        let temp_path = staging_dir.join(".randydesk-77.rdpart");

        let mut mgr = HostFileManager::new();
        mgr.start_upload_with_destination(
            77,
            UploadDestination::RecycleBin {
                staging_dir: staging_dir.clone(),
            },
            temp_path.clone(),
            "borrador.txt".to_string(),
            64,
            None,
            true,
        )
        .unwrap();
        mgr.write_upload_chunk(77, 0, b"contenido parcial").unwrap();
        assert!(temp_path.exists());

        mgr.cancel_transfer(77);
        assert!(
            !temp_path.exists(),
            "cancelar debe eliminar .rdpart dentro del staging de Papelera"
        );
        assert!(
            !staging_dir.exists(),
            "cancelar debe eliminar también la carpeta randydesk_recycle_<id>"
        );
    }

    #[tokio::test]
    async fn drop_at_upload_rejects_invalid_filename_before_probing() {
        let (out_tx, mut out_rx) = mpsc::channel::<HostMsg>(4);
        let mut mgr = HostFileManager::new();
        let geom = MonitorGeometry {
            origin_x: 0,
            origin_y: 0,
            width: 1920,
            height: 1080,
        };
        assert!(mgr
            .handle_client_msg_async_with_monitor(
                ClientMsg::FileUploadStart {
                    transfer_id: 99,
                    remote_dir: randydesk_proto::encode_drop_at_dir(0.5, 0.5),
                    file_name: "../escape.txt".to_string(),
                    total_size: 4,
                },
                &out_tx,
                Some(geom),
            )
            .await
            .is_none());

        match out_rx.recv().await.expect("debe reportar error") {
            HostMsg::FileTransferError { transfer_id: 99, .. } => {}
            other => panic!("se esperaba FileTransferError(99), llegó {other:?}"),
        }
    }
}
