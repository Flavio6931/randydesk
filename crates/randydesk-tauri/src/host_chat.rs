//! Puente de chat en vivo del lado host: soporta modo embebido (`HostChatHub`) y servicio `SYSTEM` vía Named Pipe.

use randydesk_host::chat::{
    sanitize_chat_text, ChatEntry, ChatPipeMsg, HostChatHub, HOST_CHAT_PIPE_NAME, MAX_CHAT_HISTORY,
};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::ClientOptions;
use tokio::sync::{broadcast, mpsc, watch, Notify};
use tracing::debug;

const PIPE_RETRY_INTERVAL: Duration = Duration::from_millis(1500);
const PIPE_BUSY_RETRY_INTERVAL: Duration = Duration::from_millis(150);
const ERROR_PIPE_BUSY_CODE: i32 = 231;
const LOCAL_ECHO_WAIT_TIMEOUT: Duration = Duration::from_millis(200);
const MAX_SENDER_CHARS: usize = 32;

struct HostChatInner {
    messages: VecDeque<ChatEntry>,
    last_notified_remote_id: u64,
    embedded_hub: Option<Arc<HostChatHub>>,
    pipe_out_tx: Option<mpsc::Sender<ChatPipeMsg>>,
    app_handle: Option<AppHandle>,
}

impl HostChatInner {
    fn new(initial_embedded_hub: Option<Arc<HostChatHub>>) -> Self {
        let initial_messages: VecDeque<ChatEntry> = initial_embedded_hub
            .as_ref()
            .map(|hub| hub.history().into_iter().collect())
            .unwrap_or_else(|| VecDeque::with_capacity(32));
        let initial_max_remote_id = initial_messages
            .iter()
            .filter(|e| e.from_remote)
            .map(|e| e.id)
            .max()
            .unwrap_or(0);
        Self {
            messages: initial_messages,
            last_notified_remote_id: initial_max_remote_id,
            embedded_hub: initial_embedded_hub,
            pipe_out_tx: None,
            app_handle: None,
        }
    }
}

/// Sincroniza el historial y los eventos de chat entrantes/salientes del equipo local (modo embebido o `SYSTEM`).
pub struct HostChatBridge {
    inner: Arc<Mutex<HostChatInner>>,
    local_echo_notify: Arc<Notify>,
    supervisor_task: Mutex<Option<tokio::task::JoinHandle<()>>>,
}

impl HostChatBridge {
    /// Inicia el puente de chat en segundo plano conectado al hub embebido o al Named Pipe del servicio `SYSTEM`.
    pub fn new(
        rt_handle: tokio::runtime::Handle,
        initial_embedded_hub: Option<Arc<HostChatHub>>,
        embedded_hub_rx: watch::Receiver<Option<Arc<HostChatHub>>>,
    ) -> Self {
        Self::new_with_pipe(
            rt_handle,
            initial_embedded_hub,
            embedded_hub_rx,
            HOST_CHAT_PIPE_NAME.to_string(),
        )
    }

    /// Constructor configurable por nombre de pipe (usado también en pruebas de integración aisladas).
    pub(crate) fn new_with_pipe(
        rt_handle: tokio::runtime::Handle,
        initial_embedded_hub: Option<Arc<HostChatHub>>,
        embedded_hub_rx: watch::Receiver<Option<Arc<HostChatHub>>>,
        pipe_name: String,
    ) -> Self {
        let inner = Arc::new(Mutex::new(HostChatInner::new(initial_embedded_hub)));
        let local_echo_notify = Arc::new(Notify::new());

        let inner_task = Arc::clone(&inner);
        let notify_task = Arc::clone(&local_echo_notify);
        let task = rt_handle.spawn(async move {
            host_chat_supervisor(inner_task, notify_task, embedded_hub_rx, pipe_name).await;
        });

        Self {
            inner,
            local_echo_notify,
            supervisor_task: Mutex::new(Some(task)),
        }
    }

    /// Adjunta el `AppHandle` de Tauri para emitir `"host-chat-message"` y restaurar la ventana al llegar mensajes.
    pub fn attach_app_handle(&self, app: AppHandle) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.app_handle = Some(app);
        }
    }

    /// Devuelve una copia ordenada del historial acotado (máximo 200 mensajes) del chat local.
    pub fn messages(&self) -> Vec<ChatEntry> {
        self.inner
            .lock()
            .map(|g| g.messages.iter().cloned().collect())
            .unwrap_or_default()
    }

    /// Envía una respuesta del usuario local hacia el técnico conectado (en modo embebido o vía Named Pipe `SYSTEM`).
    pub async fn send_reply(&self, text: String) -> Result<(), String> {
        let Some(clean) = sanitize_chat_text(&text) else {
            return Err("Escribe un mensaje antes de enviar.".to_string());
        };
        let sender = resolve_local_host_sender();

        let (embedded_hub, pipe_tx) = {
            let guard = self
                .inner
                .lock()
                .map_err(|_| "Puente de chat bloqueado".to_string())?;
            (guard.embedded_hub.clone(), guard.pipe_out_tx.clone())
        };

        if let Some(hub) = embedded_hub {
            let entry = hub
                .push_from_local_user(sender, clean)
                .ok_or_else(|| "No se pudo registrar el mensaje de chat.".to_string())?;
            record_entry(&self.inner, &self.local_echo_notify, entry);
            return Ok(());
        }

        if let Some(tx) = pipe_tx {
            let notified = self.local_echo_notify.notified();
            tx.send(ChatPipeMsg::SendLocal {
                sender,
                text: clean,
            })
            .await
            .map_err(|_| "El canal de chat con el servicio SYSTEM se desconectó.".to_string())?;
            let _ = tokio::time::timeout(LOCAL_ECHO_WAIT_TIMEOUT, notified).await;
            return Ok(());
        }

        Err("No hay servicio de recepción activo para responder al chat.".to_string())
    }

    /// Limpia el historial local del chat y propaga la limpieza al hub embebido o al servicio `SYSTEM`.
    pub fn clear(&self) -> Result<(), String> {
        let (embedded_hub, pipe_tx) = {
            let mut guard = self
                .inner
                .lock()
                .map_err(|_| "Puente de chat bloqueado".to_string())?;
            guard.messages.clear();
            (guard.embedded_hub.clone(), guard.pipe_out_tx.clone())
        };

        if let Some(hub) = embedded_hub {
            hub.clear();
        } else if let Some(tx) = pipe_tx {
            let _ = tx.try_send(ChatPipeMsg::Clear);
        }
        Ok(())
    }

    /// Detiene de forma determinista la tarea supervisora de chat al cerrar la aplicación.
    pub fn shutdown(&self) {
        if let Ok(mut slot) = self.supervisor_task.lock() {
            if let Some(handle) = slot.take() {
                handle.abort();
            }
        }
        if let Ok(mut guard) = self.inner.lock() {
            guard.embedded_hub = None;
            guard.pipe_out_tx = None;
        }
    }
}

impl Drop for HostChatBridge {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Resuelve el nombre visible del usuario local (cuenta Windows o `"Equipo local"`).
pub(crate) fn resolve_local_host_sender() -> String {
    let raw = std::env::var("USERNAME")
        .ok()
        .or_else(|| std::env::var("COMPUTERNAME").ok())
        .unwrap_or_default();
    sanitize_sender_label(&raw, "Equipo local")
}

/// Limpia y acota el nombre del remitente a un formato seguro de una sola línea.
pub(crate) fn sanitize_sender_label(raw: &str, fallback: &str) -> String {
    let clean: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_SENDER_CHARS)
        .collect();
    if clean.is_empty() {
        fallback.to_string()
    } else {
        clean
    }
}

/// Inserta una entrada nueva (deduplicada por `id`) y devuelve `Some(entry)` solo si es un mensaje remoto no notificado.
fn apply_incoming_entry(guard: &mut HostChatInner, entry: ChatEntry) -> Option<ChatEntry> {
    if guard.messages.iter().any(|m| m.id == entry.id) {
        return None;
    }
    guard.messages.push_back(entry.clone());
    while guard.messages.len() > MAX_CHAT_HISTORY {
        guard.messages.pop_front();
    }
    if entry.from_remote && entry.id > guard.last_notified_remote_id {
        guard.last_notified_remote_id = entry.id;
        Some(entry)
    } else {
        None
    }
}

/// Reemplaza el historial local. Si `notify_unseen == false` (snapshot inicial o reconexión),
/// sincroniza `last_notified_remote_id` al máximo del snapshot (o `0` tras reinicio de hub/servicio)
/// sin emitir eventos ni restaurar la ventana; si `notify_unseen == true` (recuperación `Lagged`),
/// devuelve el último mensaje remoto aún no notificado.
fn apply_history_snapshot(
    guard: &mut HostChatInner,
    entries: Vec<ChatEntry>,
    notify_unseen: bool,
) -> Option<ChatEntry> {
    let keep_from = entries.len().saturating_sub(MAX_CHAT_HISTORY);
    let trimmed = &entries[keep_from..];
    guard.messages.clear();
    guard.messages.extend(trimmed.iter().cloned());

    let snapshot_max_remote_id = trimmed
        .iter()
        .filter(|e| e.from_remote)
        .map(|e| e.id)
        .max()
        .unwrap_or(0);

    if !notify_unseen {
        guard.last_notified_remote_id = snapshot_max_remote_id;
        return None;
    }

    let newest_unseen = trimmed
        .iter()
        .filter(|e| e.from_remote && e.id > guard.last_notified_remote_id)
        .max_by_key(|e| e.id)
        .cloned();

    if let Some(msg) = newest_unseen {
        guard.last_notified_remote_id = msg.id;
        Some(msg)
    } else {
        if snapshot_max_remote_id < guard.last_notified_remote_id {
            guard.last_notified_remote_id = snapshot_max_remote_id;
        }
        None
    }
}

fn record_entry(inner: &Arc<Mutex<HostChatInner>>, local_echo_notify: &Notify, entry: ChatEntry) {
    let is_local_echo = !entry.from_remote;
    let notify_ui: Option<(AppHandle, ChatEntry)> = {
        let Ok(mut guard) = inner.lock() else {
            return;
        };
        apply_incoming_entry(&mut guard, entry)
            .and_then(|msg| guard.app_handle.clone().map(|app| (app, msg)))
    };

    if is_local_echo {
        local_echo_notify.notify_waiters();
    }
    if let Some((app, msg)) = notify_ui {
        emit_and_restore_for_remote_message(&app, &msg);
    }
}

fn replace_history(inner: &Arc<Mutex<HostChatInner>>, entries: Vec<ChatEntry>, notify_unseen: bool) {
    let notify_ui: Option<(AppHandle, ChatEntry)> = {
        let Ok(mut guard) = inner.lock() else {
            return;
        };
        apply_history_snapshot(&mut guard, entries, notify_unseen)
            .and_then(|msg| guard.app_handle.clone().map(|app| (app, msg)))
    };

    if let Some((app, msg)) = notify_ui {
        emit_and_restore_for_remote_message(&app, &msg);
    }
}

fn emit_and_restore_for_remote_message(app: &AppHandle, entry: &ChatEntry) {
    let _ = app.emit("host-chat-message", entry);
    crate::tray::restore_window_for_chat(app);
}

async fn host_chat_supervisor(
    inner: Arc<Mutex<HostChatInner>>,
    local_echo_notify: Arc<Notify>,
    mut embedded_hub_rx: watch::Receiver<Option<Arc<HostChatHub>>>,
    pipe_name: String,
) {
    loop {
        let embedded_opt = embedded_hub_rx.borrow_and_update().clone();
        if let Some(hub) = embedded_opt {
            if !run_embedded_mode(&inner, &local_echo_notify, hub, &mut embedded_hub_rx).await {
                break;
            }
        } else if !run_pipe_mode_step(&inner, &local_echo_notify, &mut embedded_hub_rx, &pipe_name)
            .await
        {
            break;
        }
    }
}

/// Escucha eventos del `HostChatHub` embebido hasta que el host cambie o el canal se cierre.
async fn run_embedded_mode(
    inner: &Arc<Mutex<HostChatInner>>,
    local_echo_notify: &Notify,
    hub: Arc<HostChatHub>,
    embedded_hub_rx: &mut watch::Receiver<Option<Arc<HostChatHub>>>,
) -> bool {
    if let Ok(mut guard) = inner.lock() {
        guard.embedded_hub = Some(Arc::clone(&hub));
        guard.pipe_out_tx = None;
    }
    // Suscribir antes de fotografiar el historial inicial evita perder mensajes intermedios
    // y el snapshot inicial nunca debe restaurar la ventana por historial viejo.
    let mut rx_in = hub.subscribe_inbound();
    let mut rx_out = hub.subscribe_outbound();
    replace_history(inner, hub.history(), false);

    loop {
        tokio::select! {
            biased;
            changed = embedded_hub_rx.changed() => {
                if let Ok(mut guard) = inner.lock() {
                    guard.embedded_hub = None;
                }
                return changed.is_ok();
            }
            res = rx_in.recv() => {
                match res {
                    Ok(entry) => record_entry(inner, local_echo_notify, entry),
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        replace_history(inner, hub.history(), true);
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        if let Ok(mut guard) = inner.lock() {
                            guard.embedded_hub = None;
                        }
                        return true;
                    }
                }
            }
            res = rx_out.recv() => {
                match res {
                    Ok(entry) => record_entry(inner, local_echo_notify, entry),
                    Err(broadcast::error::RecvError::Lagged(_)) => {
                        replace_history(inner, hub.history(), true);
                    }
                    Err(broadcast::error::RecvError::Closed) => {
                        if let Ok(mut guard) = inner.lock() {
                            guard.embedded_hub = None;
                        }
                        return true;
                    }
                }
            }
        }
    }
}

/// Intenta conectar al Named Pipe del servicio `SYSTEM` y sincronizar mensajes hasta desconexión o cambio a modo embebido.
async fn run_pipe_mode_step(
    inner: &Arc<Mutex<HostChatInner>>,
    local_echo_notify: &Notify,
    embedded_hub_rx: &mut watch::Receiver<Option<Arc<HostChatHub>>>,
    pipe_name: &str,
) -> bool {
    if let Ok(mut guard) = inner.lock() {
        guard.embedded_hub = None;
        guard.pipe_out_tx = None;
    }

    match ClientOptions::new().open(pipe_name) {
        Ok(client) => {
            debug!("Conectado al Named Pipe de chat SYSTEM ({pipe_name})");
            let (out_tx, mut out_rx) = mpsc::channel::<ChatPipeMsg>(64);
            if let Ok(mut guard) = inner.lock() {
                guard.pipe_out_tx = Some(out_tx);
            }

            let (rd, mut wr) = tokio::io::split(client);
            let (in_tx, mut in_rx) = mpsc::channel::<ChatPipeMsg>(128);

            // Lector dedicado en tarea aparte para preservar cancel-safety de `read_line`.
            let reader_task = tokio::spawn(async move {
                let mut reader = BufReader::new(rd);
                let mut line = String::new();
                loop {
                    line.clear();
                    match reader.read_line(&mut line).await {
                        Ok(0) | Err(_) => break,
                        Ok(_) => {
                            let trimmed = line.trim();
                            if !trimmed.is_empty() {
                                if let Ok(msg) = serde_json::from_str::<ChatPipeMsg>(trimmed) {
                                    if in_tx.send(msg).await.is_err() {
                                        break;
                                    }
                                }
                            }
                            if line.capacity() > 64 * 1024 {
                                line.shrink_to(4096);
                            }
                        }
                    }
                }
            });

            let writer_task = tokio::spawn(async move {
                while let Some(msg) = out_rx.recv().await {
                    let Ok(mut payload) = serde_json::to_string(&msg) else {
                        continue;
                    };
                    payload.push('\n');
                    if wr.write_all(payload.as_bytes()).await.is_err() {
                        break;
                    }
                    if wr.flush().await.is_err() {
                        break;
                    }
                }
            });

            let mut keep_running = true;
            let mut received_initial_history = false;
            loop {
                tokio::select! {
                    biased;
                    changed = embedded_hub_rx.changed() => {
                        if changed.is_err() {
                            keep_running = false;
                            break;
                        }
                        if embedded_hub_rx.borrow().is_some() {
                            break;
                        }
                    }
                    incoming = in_rx.recv() => {
                        match incoming {
                            Some(ChatPipeMsg::History(entries)) => {
                                let notify_unseen = received_initial_history;
                                received_initial_history = true;
                                replace_history(inner, entries, notify_unseen);
                            }
                            Some(ChatPipeMsg::Entry(entry)) => {
                                record_entry(inner, local_echo_notify, entry);
                            }
                            Some(ChatPipeMsg::Clear) => {
                                if let Ok(mut guard) = inner.lock() {
                                    guard.messages.clear();
                                }
                            }
                            Some(ChatPipeMsg::SendLocal { .. }) => {}
                            None => break,
                        }
                    }
                }
            }

            reader_task.abort();
            writer_task.abort();
            if let Ok(mut guard) = inner.lock() {
                guard.pipe_out_tx = None;
            }
            keep_running
        }
        Err(err) => {
            let delay = if err.raw_os_error() == Some(ERROR_PIPE_BUSY_CODE) {
                PIPE_BUSY_RETRY_INTERVAL
            } else {
                PIPE_RETRY_INTERVAL
            };
            tokio::select! {
                _ = tokio::time::sleep(delay) => true,
                changed = embedded_hub_rx.changed() => changed.is_ok(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_sender_label_and_uses_fallback() {
        assert_eq!(sanitize_sender_label("  Flavio\r\n ", "Equipo local"), "Flavio");
        assert_eq!(sanitize_sender_label("   \t\n", "Equipo local"), "Equipo local");
        let long = "a".repeat(60);
        assert_eq!(
            sanitize_sender_label(&long, "Equipo local").chars().count(),
            MAX_SENDER_CHARS
        );
    }

    #[test]
    fn initial_history_does_not_notify_and_service_restart_resets_remote_watermark() {
        let mut inner = HostChatInner::new(None);
        let old_remote = ChatEntry {
            id: 10,
            from_remote: true,
            sender: "Soporte".to_string(),
            text: "Mensaje anterior".to_string(),
            timestamp_unix: 1_760_000_001,
        };
        let old_local = ChatEntry {
            id: 11,
            from_remote: false,
            sender: "Cliente".to_string(),
            text: "Respuesta anterior".to_string(),
            timestamp_unix: 1_760_000_002,
        };

        // Snapshot inicial al conectar: carga historial pero NO notifica ni restaura ventana.
        assert_eq!(
            apply_history_snapshot(&mut inner, vec![old_remote.clone(), old_local], false),
            None
        );
        assert_eq!(inner.last_notified_remote_id, 10);
        assert_eq!(inner.messages.len(), 2);

        // Recuperación Lagged en medio de la conexión: sí notifica un mensaje remoto nuevo (id=12).
        let lagged_new = ChatEntry {
            id: 12,
            from_remote: true,
            sender: "Soporte".to_string(),
            text: "Mensaje perdido por lag".to_string(),
            timestamp_unix: 1_760_000_003,
        };
        assert_eq!(
            apply_history_snapshot(&mut inner, vec![old_remote, lagged_new.clone()], true),
            Some(lagged_new)
        );
        assert_eq!(inner.last_notified_remote_id, 12);

        // Reinicio del servicio SYSTEM / HostChatHub: el snapshot inicial viene vacío y baja watermark a 0.
        assert_eq!(apply_history_snapshot(&mut inner, Vec::new(), false), None);
        assert_eq!(inner.last_notified_remote_id, 0);

        // El primer mensaje tras reinicio (id=1) SÍ debe notificar y restaurar ventana.
        let after_restart = ChatEntry {
            id: 1,
            from_remote: true,
            sender: "Soporte".to_string(),
            text: "Hola tras reinicio".to_string(),
            timestamp_unix: 1_760_000_010,
        };
        assert_eq!(
            apply_incoming_entry(&mut inner, after_restart.clone()),
            Some(after_restart)
        );
        assert_eq!(inner.last_notified_remote_id, 1);

        // Respuesta local nunca debe disparar notificación/restauración.
        let local_reply = ChatEntry {
            id: 2,
            from_remote: false,
            sender: "Cliente".to_string(),
            text: "Aquí estoy".to_string(),
            timestamp_unix: 1_760_000_011,
        };
        assert_eq!(apply_incoming_entry(&mut inner, local_reply), None);
    }

    #[test]
    fn embedded_inner_seeds_watermark_from_existing_hub_history() {
        let hub = HostChatHub::new();
        let seed = hub
            .push_from_technician("Soporte", "Mensaje previo", 1_760_000_001)
            .expect("seed");
        let mut inner = HostChatInner::new(Some(Arc::clone(&hub)));
        assert_eq!(inner.last_notified_remote_id, seed.id);
        assert_eq!(apply_incoming_entry(&mut inner, seed), None);
    }

    #[test]
    fn embedded_bridge_receives_replies_deduplicates_and_clears() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");

        rt.block_on(async {
            let hub = HostChatHub::new();
            let (tx, rx) = watch::channel(Some(Arc::clone(&hub)));
            let pipe = format!(r"\\.\pipe\RandyDeskHostChat_test_{}_emb", std::process::id());
            let bridge = HostChatBridge::new_with_pipe(
                tokio::runtime::Handle::current(),
                Some(Arc::clone(&hub)),
                rx,
                pipe,
            );

            // Espera breve para que la tarea supervisora suscriba los canales broadcast del hub
            tokio::time::sleep(Duration::from_millis(25)).await;

            let inbound = hub
                .push_from_technician("Soporte", "Hola, acepta UAC", 1700)
                .expect("debe registrar mensaje de técnico");

            for _ in 0..20 {
                if !bridge.messages().is_empty() {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            let msgs = bridge.messages();
            assert_eq!(msgs.len(), 1);
            assert_eq!(msgs[0].id, inbound.id);
            assert!(msgs[0].from_remote);

            // Respuesta local del usuario no duplica aunque vuelva por broadcast
            bridge
                .send_reply("Listo, ya acepté".to_string())
                .await
                .expect("send_reply en modo embebido");
            tokio::time::sleep(Duration::from_millis(25)).await;
            let msgs_after = bridge.messages();
            assert_eq!(msgs_after.len(), 2);
            assert!(!msgs_after[1].from_remote);
            assert_eq!(msgs_after[1].text, "Listo, ya acepté");

            // Mensaje vacío es rechazado
            assert!(bridge.send_reply("   ".to_string()).await.is_err());

            // Clear limpia historial local y hub
            bridge.clear().expect("clear");
            assert!(bridge.messages().is_empty());
            assert!(hub.history().is_empty());

            drop(tx);
            bridge.shutdown();
        });
    }

    #[test]
    fn named_pipe_bridge_syncs_history_entries_replies_and_clear() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio runtime");

        rt.block_on(async {
            let pipe_name = format!(
                r"\\.\pipe\RandyDeskHostChat_tauri_test_{}",
                std::process::id()
            );
            let server = tokio::net::windows::named_pipe::ServerOptions::new()
                .first_pipe_instance(true)
                .create(&pipe_name)
                .expect("crear Named Pipe de prueba");

            let server_task = tokio::spawn(async move {
                server.connect().await.expect("aceptar cliente pipe");
                let (rd, mut wr) = tokio::io::split(server);
                let mut reader = BufReader::new(rd);

                // Envía historial inicial con 1 mensaje del técnico
                let hist = ChatPipeMsg::History(vec![ChatEntry {
                    id: 1,
                    from_remote: true,
                    sender: "Soporte".to_string(),
                    text: "Hola desde SYSTEM".to_string(),
                    timestamp_unix: 1_760_000_001,
                }]);
                let mut hist_line = serde_json::to_string(&hist).expect("ser history");
                hist_line.push('\n');
                wr.write_all(hist_line.as_bytes()).await.expect("write history");
                wr.flush().await.expect("flush history");

                // Lee SendLocal del cliente y emite el eco Entry(id=2)
                let mut line = String::new();
                reader.read_line(&mut line).await.expect("leer SendLocal");
                let incoming: ChatPipeMsg = serde_json::from_str(line.trim()).expect("parse SendLocal");
                let reply_text = match incoming {
                    ChatPipeMsg::SendLocal { text, .. } => text,
                    other => panic!("se esperaba SendLocal, llegó {other:?}"),
                };
                let echoed = ChatPipeMsg::Entry(ChatEntry {
                    id: 2,
                    from_remote: false,
                    sender: "Cliente".to_string(),
                    text: reply_text,
                    timestamp_unix: 1_760_000_002,
                });
                let mut echo_line = serde_json::to_string(&echoed).expect("ser echo");
                echo_line.push('\n');
                wr.write_all(echo_line.as_bytes()).await.expect("write echo");
                wr.flush().await.expect("flush echo");

                // Lee Clear del cliente
                line.clear();
                reader.read_line(&mut line).await.expect("leer Clear");
                let clear_msg: ChatPipeMsg = serde_json::from_str(line.trim()).expect("parse Clear");
                assert_eq!(clear_msg, ChatPipeMsg::Clear);
            });

            let (tx, rx) = watch::channel(None);
            let bridge = HostChatBridge::new_with_pipe(
                tokio::runtime::Handle::current(),
                None,
                rx,
                pipe_name,
            );

            // Espera a que el puente lea el History inicial desde la Named Pipe
            for _ in 0..40 {
                if bridge.messages().len() == 1 {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let msgs = bridge.messages();
            assert_eq!(msgs.len(), 1);
            assert_eq!(msgs[0].text, "Hola desde SYSTEM");
            assert!(msgs[0].from_remote);

            // Envía respuesta por Named Pipe y verifica que se refleje inmediatamente tras send_reply
            bridge
                .send_reply("Recibido en pipe".to_string())
                .await
                .expect("send_reply vía pipe");
            let msgs_after = bridge.messages();
            assert_eq!(msgs_after.len(), 2);
            assert_eq!(msgs_after[1].text, "Recibido en pipe");
            assert!(!msgs_after[1].from_remote);

            // Clear se propaga al servidor pipe
            bridge.clear().expect("clear pipe");
            assert!(bridge.messages().is_empty());

            tokio::time::timeout(Duration::from_secs(2), server_task)
                .await
                .expect("timeout server_task")
                .expect("join server_task");

            drop(tx);
            bridge.shutdown();
        });
    }
}
