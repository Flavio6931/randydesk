//! Aplicación principal `iced::daemon` de RandyDesk: ciclo de vida, suscripciones, bandeja sin GPU y vistas.

use crate::format::{codec_api_name, decode_data_url_bytes, format_chat_time, parent_remote_path};
use crate::keymap_iced::iced_key_to_dom;
use crate::remote_canvas::{RemoteCanvasEvent, ZoomMode};
use crate::state_ui::{
    AccessUiState, ActiveTab, CodecOption, CreatedKeyBanner, HostFilter, HostModalState,
    HostUiItem, HostViewMode, Message, NavSection, PasswordModalState, SessionPopover, SessionTab,
    SettingsUiState, ToastItem, ToastKind, TransferHistoryItem,
};
use crate::theme;
use crate::tray::{NativeEvent, TrayController};
use crate::views;
use iced::futures::sink::SinkExt;
use iced::futures::Stream;
use iced::mouse;
use iced::widget::{column, container, image, mouse_area, row, space, stack};
use iced::{keyboard, stream, time, window, Alignment, Element, Length, Padding, Size, Subscription, Task, Theme};
use randydesk_core::access::AccessIdentityDto;
use randydesk_core::actions::{self, PasteNoticeSink, SettingsDto};
use randydesk_core::config::{display_address, normalize_address};
use randydesk_core::host_service::HostInfoDto;
use randydesk_core::installer::InstallStatusDto;
use randydesk_core::single_instance::render_portal_r_rgba;
use randydesk_core::state::AppState;
use randydesk_core::updater::UpdateStateDto;
use randydesk_core::NativeFrameSink;
use randydesk_host::chat::ChatEntry;
use randydesk_proto::CodecKind;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender};

/// Contexto compartido inicializado en `main()` antes de arrancar `iced::daemon`.
pub struct BootContext {
    pub core: Arc<AppState>,
    pub native_tx: UnboundedSender<NativeEvent>,
    pub tray: TrayController,
}

static BOOT_CTX: OnceLock<Arc<BootContext>> = OnceLock::new();
static NATIVE_RX: OnceLock<Mutex<Option<UnboundedReceiver<NativeEvent>>>> = OnceLock::new();

/// Registra el contexto global antes de llamar a `iced::daemon(...).run()`.
pub fn install_boot_context(ctx: BootContext, native_rx: UnboundedReceiver<NativeEvent>) {
    let _ = BOOT_CTX.set(Arc::new(ctx));
    let _ = NATIVE_RX.set(Mutex::new(Some(native_rx)));
}

/// Construye la configuración de ventana principal sin bordes con icono `Portal R`.
fn main_window_settings() -> window::Settings {
    let icon = window::icon::from_rgba(render_portal_r_rgba(64), 64, 64).ok();
    window::Settings {
        size: Size::new(1240.0, 740.0),
        min_size: Some(Size::new(920.0, 580.0)),
        decorations: false,
        resizable: true,
        exit_on_close_request: false,
        icon,
        ..window::Settings::default()
    }
}

/// Estado raíz de la interfaz nativa Iced de RandyDesk.
pub struct RandyDeskApp {
    ctx: Arc<BootContext>,
    main_window: Option<window::Id>,
    window_focused: bool,
    maximized: bool,

    // Navegación
    active_tab: ActiveTab,
    active_section: NavSection,

    // Estado del backend cacheado en UI
    host_info: Option<HostInfoDto>,
    install_status: Option<InstallStatusDto>,
    settings: Option<SettingsDto>,
    identity: Option<AccessIdentityDto>,
    update_state: Option<UpdateStateDto>,
    minimize_to_tray: bool,
    copied_id: bool,
    local_banner_dismissed: bool,

    // Vista Equipos
    hosts: Vec<HostUiItem>,
    presence: HashMap<String, bool>,
    quick_address: String,
    quick_codec: CodecOption,
    host_filter: HostFilter,
    host_search: String,
    host_view_mode: HostViewMode,
    open_host_menu_addr: Option<String>,
    host_modal: Option<HostModalState>,
    password_modal: Option<PasswordModalState>,

    // Vistas Accesos y Ajustes
    access_ui: AccessUiState,
    settings_ui: SettingsUiState,
    access_poll_in_flight: bool,
    last_access_poll: Instant,

    // Chat local (equipo que recibe soporte)
    host_chat_messages: Vec<ChatEntry>,
    host_chat_open: bool,
    host_chat_unread: usize,
    host_chat_draft: String,
    host_chat_sending: bool,
    last_host_chat_remote_id: u64,

    // Sesiones remotas activas
    sessions: Vec<SessionTab>,
    frame_notify_flags: HashMap<String, Arc<AtomicBool>>,

    // Notificaciones toast
    toasts: Vec<ToastItem>,
    next_toast_id: u64,
}

impl RandyDeskApp {
    /// Inicializa el estado y abre la ventana principal junto con las consultas iniciales.
    pub fn boot() -> (Self, Task<Message>) {
        let ctx = Arc::clone(BOOT_CTX.get().expect("BootContext inicializado en main"));

        // Conectar callback del chat local al puente nativo de Iced
        let tx_chat = ctx.native_tx.clone();
        ctx.core.host_chat.attach_listener(Arc::new(move |entry| {
            let _ = tx_chat.send(NativeEvent::HostChatArrived(entry));
        }));

        let initial_host_chat = actions::get_host_chat_messages(&ctx.core);
        let initial_max_remote = initial_host_chat
            .iter()
            .filter(|m| m.from_remote)
            .map(|m| m.id)
            .max()
            .unwrap_or(0);
        let initial_minimize_to_tray = ctx.core.minimize_to_tray_enabled();
        let initial_settings = actions::get_settings(&ctx.core).ok();
        let initial_host = actions::get_host_info(&ctx.core).ok();
        let initial_install = Some(actions::get_install_status());
        let initial_update = Some(actions::get_update_state(&ctx.core));

        let mut settings_ui = SettingsUiState::default();
        if let Some(ref s) = initial_settings {
            settings_ui.relay_input = s.relay_url.clone();
        }
        if let Some(ref h) = initial_host {
            settings_ui.port_input = h.port.to_string();
        }

        let (win_id, open_task) = window::open(main_window_settings());

        let app = Self {
            ctx,
            main_window: Some(win_id),
            window_focused: true,
            maximized: false,
            active_tab: ActiveTab::Home,
            active_section: NavSection::Hosts,
            host_info: initial_host,
            install_status: initial_install,
            settings: initial_settings,
            identity: None,
            update_state: initial_update,
            minimize_to_tray: initial_minimize_to_tray,
            copied_id: false,
            local_banner_dismissed: false,
            hosts: Vec::new(),
            presence: HashMap::new(),
            quick_address: String::new(),
            quick_codec: CodecOption(CodecKind::H264),
            host_filter: HostFilter::All,
            host_search: String::new(),
            host_view_mode: HostViewMode::Grid,
            open_host_menu_addr: None,
            host_modal: None,
            password_modal: None,
            access_ui: AccessUiState::default(),
            settings_ui,
            access_poll_in_flight: false,
            last_access_poll: Instant::now() - Duration::from_secs(60),
            host_chat_messages: initial_host_chat,
            host_chat_open: false,
            host_chat_unread: 0,
            host_chat_draft: String::new(),
            host_chat_sending: false,
            last_host_chat_remote_id: initial_max_remote,
            sessions: Vec::new(),
            frame_notify_flags: HashMap::new(),
            toasts: Vec::new(),
            next_toast_id: 1,
        };

        let init_tasks = Task::batch([
            open_task.map(Message::WindowOpened),
            app.task_load_hosts(),
            app.task_refresh_identity(false),
        ]);

        (app, init_tasks)
    }

    pub fn title(&self, _window: window::Id) -> String {
        match &self.active_tab {
            ActiveTab::Home => "RandyDesk".to_string(),
            ActiveTab::Session(sid) => self
                .sessions
                .iter()
                .find(|s| &s.session_id == sid)
                .map(|s| format!("RandyDesk — {}", s.title))
                .unwrap_or_else(|| "RandyDesk".to_string()),
        }
    }

    pub fn theme(&self, _window: window::Id) -> Theme {
        theme::obsidian_theme()
    }

    /// Suscripciones reactivas: eventos de ventana, teclado en sesión, canal nativo (bandeja/chat/frames) y ticks acotados.
    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            Subscription::run(native_event_stream).map(Message::NativeEvent),
            window::events().map(|(id, ev)| Message::WindowEvent(id, ev)),
            time::every(Duration::from_secs(3)).map(|_| Message::TickSlow),
        ];

        // Solo activar tick rápido cuando la ventana está visible y hay sesiones o toasts activos
        if self.main_window.is_some()
            && (!self.sessions.is_empty()
                || !self.toasts.is_empty()
                || self
                    .update_state
                    .as_ref()
                    .is_some_and(|u| matches!(u.kind.as_str(), "downloading" | "applying")))
        {
            subs.push(time::every(Duration::from_millis(250)).map(|_| Message::TickFast));
        }

        // Presencia solo con ventana visible y equipos guardados
        if self.main_window.is_some() && !self.hosts.is_empty() {
            subs.push(time::every(Duration::from_secs(12)).map(|_| Message::TickPresence));
        }

        // Refresco inteligente de rol/revocación solo si existe sesión guardada y la ventana está visible
        if self.main_window.is_some()
            && self.identity.as_ref().is_some_and(|i| i.has_saved_key)
        {
            let fast_access = self.active_section == NavSection::Access
                || self.identity.as_ref().is_some_and(|i| i.revoked);
            let interval = if fast_access {
                Duration::from_secs(6)
            } else {
                Duration::from_secs(25)
            };
            subs.push(time::every(interval).map(|_| Message::TickAccessPoll));
        }

        // Captura de teclado solo cuando hay una sesión activa visible sin cajones ni popovers encima
        if self.is_session_keyboard_active() {
            subs.push(keyboard::listen().map(Message::KeyboardEvent));
        }

        Subscription::batch(subs)
    }

    fn is_session_keyboard_active(&self) -> bool {
        if self.main_window.is_none() || !self.window_focused {
            return false;
        }
        let ActiveTab::Session(ref sid) = self.active_tab else {
            return false;
        };
        let Some(sess) = self.sessions.iter().find(|s| &s.session_id == sid) else {
            return false;
        };
        sess.state.status == "connected"
            && !sess.view_only
            && !sess.chat_open
            && !sess.file_drawer.open
            && sess.popover == SessionPopover::None
    }

    fn push_toast(&mut self, kind: ToastKind, message: impl Into<String>) {
        let id = self.next_toast_id;
        self.next_toast_id = self.next_toast_id.saturating_add(1);
        self.toasts.push(ToastItem {
            id,
            kind,
            message: message.into(),
            created_at: Instant::now(),
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    fn open_or_focus_window(&mut self) -> Task<Message> {
        if let Some(id) = self.main_window {
            Task::batch([window::minimize(id, false), window::gain_focus(id)])
        } else {
            let (id, task) = window::open(main_window_settings());
            self.main_window = Some(id);
            self.window_focused = true;
            Task::batch([
                task.map(Message::WindowOpened),
                self.task_refresh_all_home(),
                self.task_refresh_identity(false),
            ])
        }
    }

    /// Oculta hacia la bandeja: si no hay sesiones salientes abiertas destruye la ventana GPU (0 MB GPU).
    fn hide_to_tray_smart(&mut self) -> Task<Message> {
        if let Ok(mut hook) = self.ctx.core.keyboard_hook.lock() {
            hook.suspend_on_blur();
        }
        let Some(win_id) = self.main_window else {
            return Task::none();
        };
        if self.ctx.core.sessions.has_active_sessions() {
            window::minimize(win_id, true)
        } else {
            self.main_window = None;
            self.window_focused = false;
            window::close(win_id)
        }
    }

    fn shutdown_and_exit(&mut self) -> Task<Message> {
        self.ctx.core.prepare_exit();
        self.ctx.tray.shutdown();
        iced::exit()
    }

    fn paste_notice_sink(&self) -> PasteNoticeSink {
        let tx = self.ctx.native_tx.clone();
        Arc::new(move |notice| {
            let _ = tx.send(NativeEvent::PasteNotice(notice));
        })
    }

    // ========================= Tareas Asíncronas =========================

    fn task_load_hosts(&self) -> Task<Message> {
        Task::perform(
            async { tokio::task::spawn_blocking(actions::list_hosts).await.unwrap_or_default() },
            Message::HostsLoaded,
        )
    }

    fn task_refresh_presence(&self) -> Task<Message> {
        let addrs: Vec<String> = self.hosts.iter().map(|h| h.dto.address.clone()).collect();
        if addrs.is_empty() {
            return Task::none();
        }
        let core = Arc::clone(&self.ctx.core);
        Task::perform(
            async move { actions::get_presence(&core, addrs).await.unwrap_or_default() },
            Message::PresenceLoaded,
        )
    }

    fn task_refresh_all_home(&self) -> Task<Message> {
        let core_h = Arc::clone(&self.ctx.core);
        let core_s = Arc::clone(&self.ctx.core);
        let core_u = Arc::clone(&self.ctx.core);
        Task::batch([
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || actions::get_host_info(&core_h))
                        .await
                        .unwrap_or_else(|e| Err(format!("{e}")))
                },
                Message::HostInfoLoaded,
            ),
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(actions::get_install_status)
                        .await
                        .unwrap_or_else(|_| actions::get_install_status())
                },
                Message::InstallStatusLoaded,
            ),
            Task::perform(
                async move { actions::get_settings(&core_s) },
                Message::SettingsLoaded,
            ),
            Task::perform(
                async move { actions::get_update_state(&core_u) },
                Message::UpdateStateLoaded,
            ),
            self.task_load_hosts(),
        ])
    }

    fn task_refresh_identity(&self, manual: bool) -> Task<Message> {
        let core = Arc::clone(&self.ctx.core);
        Task::perform(
            async move { actions::get_access_me(&core).await },
            move |res| Message::IdentityLoaded(res, manual),
        )
    }

    fn task_load_admin_data(&mut self) -> Task<Message> {
        if !self.identity.as_ref().is_some_and(|i| i.is_senior) {
            return Task::none();
        }
        self.access_ui.loading_admin = true;
        self.access_ui.loading_usage = true;
        let core_u = Arc::clone(&self.ctx.core);
        let core_m = Arc::clone(&self.ctx.core);
        Task::batch([
            Task::perform(
                async move { actions::admin_list_users(&core_u).await },
                Message::AccessAdminUsersLoaded,
            ),
            Task::perform(
                async move { actions::admin_get_server_usage(&core_m).await },
                Message::AccessUsageLoaded,
            ),
        ])
    }

    fn open_remote_session(
        &mut self,
        address: String,
        title: String,
        codec: CodecKind,
        quality: u8,
        fps: u8,
        password: String,
    ) -> Task<Message> {
        let norm = normalize_address(&address);
        if norm.is_empty() {
            self.push_toast(ToastKind::Warning, "Ingresa un ID o IP válida.");
            return Task::none();
        }
        let clean_title = if title.trim().is_empty() {
            display_address(&norm)
        } else {
            title.trim().to_string()
        };

        let tx_frame = self.ctx.native_tx.clone();
        let sid_cell: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let sid_cb = Arc::clone(&sid_cell);
        let notify_pending = Arc::new(AtomicBool::new(false));
        let pending_cb = Arc::clone(&notify_pending);
        let sink = Arc::new(NativeFrameSink::new(move |_w, _h, _seq| {
            // Coalescing O(1): como máximo 1 notificación pendiente en el canal por sesión.
            if !pending_cb.swap(true, Ordering::AcqRel) {
                if let Ok(g) = sid_cb.lock() {
                    if let Some(ref sid) = *g {
                        let _ = tx_frame.send(NativeEvent::FrameUpdated(sid.clone()));
                    } else {
                        pending_cb.store(false, Ordering::Release);
                    }
                } else {
                    pending_cb.store(false, Ordering::Release);
                }
            }
        }));

        match actions::open_session(
            &self.ctx.core,
            norm.clone(),
            clean_title.clone(),
            password,
            codec_api_name(codec),
            quality,
            fps,
            sink,
            false, // Iced renderiza directo desde framebuffer RGBA compartido vía GPU wgpu
        ) {
            Ok(session_id) => {
                if let Ok(mut g) = sid_cell.lock() {
                    *g = Some(session_id.clone());
                }
                self.frame_notify_flags.insert(session_id.clone(), notify_pending);
                let shared = self.ctx.core.sessions.shared_state(&session_id);
                let tab = SessionTab::new(
                    session_id.clone(),
                    norm,
                    clean_title,
                    codec,
                    quality,
                    fps,
                    shared,
                );
                self.sessions.push(tab);
                self.active_tab = ActiveTab::Session(session_id);
                self.task_load_hosts()
            }
            Err(err) => {
                self.push_toast(ToastKind::Error, format!("No se pudo abrir sesión: {err}"));
                Task::none()
            }
        }
    }

    fn push_session_settings(&self, sid: &str) {
        if let Some(s) = self.sessions.iter().find(|s| s.session_id == sid) {
            let _ = actions::update_session_settings(
                &self.ctx.core,
                sid,
                codec_api_name(s.codec),
                s.quality,
                s.fps,
                s.scale_pct,
                Some(s.state.active_monitor),
                s.audio_enabled,
                s.audio_volume,
            );
        }
    }

    // ========================= Update Loop =========================

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WindowOpened(id) => {
                self.main_window = Some(id);
                self.window_focused = true;
                window::is_maximized(id).map(Message::MaximizeStateFetched)
            }
            Message::MaximizeStateFetched(m) => {
                self.maximized = m;
                Task::none()
            }
            Message::DragWindow => {
                if let Some(id) = self.main_window {
                    window::drag(id)
                } else {
                    Task::none()
                }
            }
            Message::DragResizeWindow(dir) => {
                if let Some(id) = self.main_window {
                    window::drag_resize(id, dir)
                } else {
                    Task::none()
                }
            }
            Message::MinimizeWindow => {
                if let Some(id) = self.main_window {
                    window::minimize(id, true)
                } else {
                    Task::none()
                }
            }
            Message::ToggleMaximizeWindow => {
                if let Some(id) = self.main_window {
                    self.maximized = !self.maximized;
                    window::toggle_maximize(id)
                } else {
                    Task::none()
                }
            }
            Message::CloseOrHideWindow => {
                if self.minimize_to_tray {
                    self.hide_to_tray_smart()
                } else {
                    self.shutdown_and_exit()
                }
            }
            Message::HideToTray => self.hide_to_tray_smart(),

            Message::WindowEvent(id, ev) => self.handle_window_event(id, ev),
            Message::NativeEvent(ev) => self.handle_native_event(ev),

            // Ticks periódicos
            Message::TickFast => {
                self.toasts.retain(|t| t.created_at.elapsed() < Duration::from_secs(4));

                // Actualizar estado de sesiones abiertas
                for sess in &mut self.sessions {
                    if let Ok(dto) = actions::get_session_state(&self.ctx.core, &sess.session_id) {
                        if let Some(newest_remote) = dto
                            .chat_messages
                            .iter()
                            .filter(|m| !m.from_self)
                            .map(|m| m.id)
                            .max()
                        {
                            if newest_remote > sess.last_seen_chat_id {
                                if !sess.chat_open {
                                    let added = dto
                                        .chat_messages
                                        .iter()
                                        .filter(|m| !m.from_self && m.id > sess.last_seen_chat_id)
                                        .count();
                                    sess.chat_unread = sess.chat_unread.saturating_add(added);
                                }
                                sess.last_seen_chat_id = newest_remote;
                            }
                        }
                        if sess.chat_open {
                            sess.chat_unread = 0;
                        }
                        if !dto.host_name.is_empty() && dto.status == "connected" {
                            sess.title = dto.host_name.clone();
                        }
                        sess.state = dto;
                    }
                    if let Some(ref shared) = sess.shared {
                        if let Ok(g) = shared.lock() {
                            sess.frame_seq = g.frame_seq;
                        }
                    }
                }

                // Actualizar barra de progreso del updater si está descargando
                self.update_state = Some(actions::get_update_state(&self.ctx.core));
                Task::none()
            }
            Message::TickSlow => {
                let mut tasks = vec![
                    Task::perform(
                        {
                            let c = Arc::clone(&self.ctx.core);
                            async move { actions::get_update_state(&c) }
                        },
                        Message::UpdateStateLoaded,
                    ),
                    Task::perform(
                        {
                            let c = Arc::clone(&self.ctx.core);
                            async move { actions::get_host_chat_messages(&c) }
                        },
                        Message::HostChatRefresh,
                    ),
                ];
                if self.main_window.is_some() {
                    let c_h = Arc::clone(&self.ctx.core);
                    tasks.push(Task::perform(
                        async move {
                            tokio::task::spawn_blocking(move || actions::get_host_info(&c_h))
                                .await
                                .unwrap_or_else(|e| Err(format!("{e}")))
                        },
                        Message::HostInfoLoaded,
                    ));
                }
                Task::batch(tasks)
            }
            Message::TickPresence => self.task_refresh_presence(),
            Message::TickAccessPoll => {
                if self.access_poll_in_flight || self.last_access_poll.elapsed() < Duration::from_secs(4) {
                    return Task::none();
                }
                self.access_poll_in_flight = true;
                self.last_access_poll = Instant::now();
                self.task_refresh_identity(false)
            }

            // Navegación
            Message::SelectHome => {
                self.active_tab = ActiveTab::Home;
                if let Ok(mut hook) = self.ctx.core.keyboard_hook.lock() {
                    hook.suspend_on_blur();
                }
                Task::none()
            }
            Message::SelectSection(sec) => {
                self.active_tab = ActiveTab::Home;
                self.active_section = sec;
                match sec {
                    NavSection::Access => {
                        let mut tasks = vec![self.task_refresh_identity(false)];
                        if self.identity.as_ref().is_some_and(|i| i.is_senior) {
                            tasks.push(self.task_load_admin_data());
                        }
                        Task::batch(tasks)
                    }
                    NavSection::Settings => self.task_refresh_all_home(),
                    NavSection::Hosts => self.task_load_hosts(),
                }
            }
            Message::SelectSession(sid) => {
                self.active_tab = ActiveTab::Session(sid.clone());
                self.ctx.core.sessions.sync_lock_states(&sid, true);
                Task::none()
            }
            Message::CloseSession(sid) => {
                actions::close_session(&self.ctx.core, &sid);
                self.sessions.retain(|s| s.session_id != sid);
                self.frame_notify_flags.remove(&sid);
                if self.active_tab == ActiveTab::Session(sid) {
                    self.active_tab = self
                        .sessions
                        .last()
                        .map(|s| ActiveTab::Session(s.session_id.clone()))
                        .unwrap_or(ActiveTab::Home);
                }
                self.task_load_hosts()
            }
            Message::CopyLocalId => {
                if let Some(id) = self.host_info.as_ref().map(|h| h.formatted_id.clone()) {
                    if let Err(err) = actions::copy_text(&id) {
                        self.push_toast(ToastKind::Error, err);
                    } else {
                        self.copied_id = true;
                        self.push_toast(ToastKind::Success, format!("ID {id} copiado al portapapeles."));
                        return Task::perform(
                            async {
                                tokio::time::sleep(Duration::from_millis(1600)).await;
                            },
                            |_| Message::ClearCopiedFlag,
                        );
                    }
                }
                Task::none()
            }
            Message::ClearCopiedFlag => {
                self.copied_id = false;
                Task::none()
            }
            Message::CheckUpdateNow(silent) => {
                actions::check_update_now(&self.ctx.core, silent);
                self.update_state = Some(actions::get_update_state(&self.ctx.core));
                Task::none()
            }
            Message::ApplyUpdateNow => {
                let tx_exit = self.ctx.native_tx.clone();
                if let Err(err) = actions::apply_update_now(&self.ctx.core, move || {
                    let _ = tx_exit.send(NativeEvent::ForceExit);
                }) {
                    self.push_toast(ToastKind::Error, err);
                } else {
                    self.update_state = Some(actions::get_update_state(&self.ctx.core));
                }
                Task::none()
            }
            Message::DismissToast(id) => {
                self.toasts.retain(|t| t.id != id);
                Task::none()
            }
            Message::DismissLocalSystemBanner => {
                self.local_banner_dismissed = true;
                Task::none()
            }

            // Resultados globales
            Message::HostInfoLoaded(res) => {
                if let Ok(info) = res {
                    if !self.settings_ui.saving_port {
                        self.settings_ui.port_input = info.port.to_string();
                    }
                    self.host_info = Some(info);
                }
                Task::none()
            }
            Message::InstallStatusLoaded(st) => {
                self.install_status = Some(st);
                Task::none()
            }
            Message::SettingsLoaded(res) => {
                if let Ok(s) = res {
                    self.minimize_to_tray = s.minimize_to_tray;
                    if !self.settings_ui.saving_relay {
                        self.settings_ui.relay_input = s.relay_url.clone();
                    }
                    self.settings = Some(s);
                }
                Task::none()
            }
            Message::HostsLoaded(dtos) => {
                self.hosts = dtos
                    .into_iter()
                    .map(|dto| {
                        let thumb = dto
                            .thumbnail_data_url
                            .as_deref()
                            .and_then(decode_data_url_bytes)
                            .map(image::Handle::from_bytes);
                        HostUiItem { dto, thumb }
                    })
                    .collect();
                self.task_refresh_presence()
            }
            Message::PresenceLoaded(map) => {
                self.presence = map;
                Task::none()
            }
            Message::UpdateStateLoaded(st) => {
                self.update_state = Some(st);
                Task::none()
            }
            Message::IdentityLoaded(res, manual) => {
                self.access_poll_in_flight = false;
                self.access_ui.refreshing_identity = false;
                self.access_ui.validating = false;
                match res {
                    Ok(next) => {
                        let prev = self.identity.clone();
                        let became_senior = next.is_senior
                            && !prev.as_ref().is_some_and(|p| p.is_senior);

                        // Notificar transiciones reales en vivo (reactivación / revocación / cambio de rol)
                        if let Some(p) = prev.as_ref() {
                            if p.revoked && next.authenticated && !next.revoked {
                                self.push_toast(
                                    ToastKind::Success,
                                    format!(
                                        "Acceso reactivado: ya tienes permiso {}.",
                                        next.role.as_deref().unwrap_or("activo").to_uppercase()
                                    ),
                                );
                            } else if !p.revoked && next.revoked {
                                self.push_toast(
                                    ToastKind::Error,
                                    "Tu acceso fue revocado por un administrador Senior.",
                                );
                            } else if p.role != next.role && next.authenticated && !next.revoked {
                                self.push_toast(
                                    ToastKind::Info,
                                    format!(
                                        "Tu rol cambió a {}.",
                                        next.role.as_deref().unwrap_or("activo").to_uppercase()
                                    ),
                                );
                            } else if manual {
                                self.push_toast(ToastKind::Info, "Estado de acceso actualizado.");
                            }
                        } else if manual {
                            self.push_toast(ToastKind::Info, "Estado de acceso actualizado.");
                        }

                        self.identity = Some(next);
                        if became_senior {
                            return self.task_load_admin_data();
                        }
                    }
                    Err(err) => {
                        if manual {
                            self.push_toast(
                                ToastKind::Error,
                                format!("No se pudo verificar el acceso: {err}"),
                            );
                        }
                    }
                }
                Task::none()
            }

            // ========================= Vista Equipos =========================
            Message::QuickAddressChanged(v) => {
                self.quick_address = v;
                Task::none()
            }
            Message::QuickCodecChanged(c) => {
                self.quick_codec = c;
                Task::none()
            }
            Message::QuickConnectSubmit => {
                let norm = normalize_address(&self.quick_address);
                if norm.is_empty() {
                    return Task::none();
                }
                let title = self
                    .hosts
                    .iter()
                    .find(|h| h.dto.address == norm)
                    .map(|h| h.dto.name.clone())
                    .unwrap_or_else(|| display_address(&norm));
                self.open_remote_session(norm, title, self.quick_codec.0, 100, 30, String::new())
            }
            Message::HostFilterChanged(f) => {
                self.host_filter = f;
                self.open_host_menu_addr = None;
                Task::none()
            }
            Message::HostSearchChanged(s) => {
                self.host_search = s;
                self.open_host_menu_addr = None;
                Task::none()
            }
            Message::HostViewModeChanged(m) => {
                self.host_view_mode = m;
                self.open_host_menu_addr = None;
                Task::none()
            }
            Message::ConnectHost {
                address,
                title,
                codec,
                quality,
                fps,
                password,
            } => {
                self.open_host_menu_addr = None;
                self.open_remote_session(address, title, codec, quality, fps, password)
            }
            Message::OpenPasswordModal {
                address,
                title,
                codec,
                quality,
                fps,
            } => {
                self.open_host_menu_addr = None;
                self.password_modal = Some(PasswordModalState {
                    address,
                    title,
                    codec,
                    quality,
                    fps,
                    password: String::new(),
                    show_password: false,
                });
                Task::none()
            }
            Message::PasswordModalChanged(v) => {
                if let Some(m) = self.password_modal.as_mut() {
                    m.password = v;
                }
                Task::none()
            }
            Message::PasswordModalToggleShow => {
                if let Some(m) = self.password_modal.as_mut() {
                    m.show_password = !m.show_password;
                }
                Task::none()
            }
            Message::PasswordModalSubmit => {
                if let Some(m) = self.password_modal.take() {
                    return self.open_remote_session(
                        m.address, m.title, m.codec, m.quality, m.fps, m.password,
                    );
                }
                Task::none()
            }
            Message::PasswordModalCancel => {
                self.password_modal = None;
                Task::none()
            }
            Message::OpenAddHostModal(prefill) => {
                self.host_modal = Some(HostModalState {
                    editing_id: None,
                    name: String::new(),
                    address: prefill,
                    color_idx: 0,
                });
                Task::none()
            }
            Message::OpenEditHostModal(id) => {
                self.open_host_menu_addr = None;
                if let Some(h) = self.hosts.iter().find(|h| h.dto.id == id) {
                    self.host_modal = Some(HostModalState {
                        editing_id: Some(h.dto.id.clone()),
                        name: h.dto.name.clone(),
                        address: h.dto.display_address.clone(),
                        color_idx: h.dto.color_idx,
                    });
                }
                Task::none()
            }
            Message::HostModalNameChanged(v) => {
                if let Some(m) = self.host_modal.as_mut() {
                    m.name = v;
                }
                Task::none()
            }
            Message::HostModalAddressChanged(v) => {
                if let Some(m) = self.host_modal.as_mut() {
                    m.address = v;
                }
                Task::none()
            }
            Message::HostModalColorChanged(idx) => {
                if let Some(m) = self.host_modal.as_mut() {
                    m.color_idx = idx;
                }
                Task::none()
            }
            Message::HostModalCancel => {
                self.host_modal = None;
                Task::none()
            }
            Message::HostModalSave => {
                if let Some(m) = self.host_modal.take() {
                    match actions::save_host(m.editing_id, m.name, m.address, m.color_idx) {
                        Ok(()) => {
                            self.push_toast(ToastKind::Success, "Equipo guardado.");
                            return self.task_load_hosts();
                        }
                        Err(err) => {
                            self.push_toast(ToastKind::Error, err);
                        }
                    }
                }
                Task::none()
            }
            Message::ToggleFavoriteHost(addr) => {
                if let Err(err) = actions::toggle_favorite(&addr) {
                    self.push_toast(ToastKind::Error, err);
                    return Task::none();
                }
                self.task_load_hosts()
            }
            Message::ToggleHostMenu(addr) => {
                self.open_host_menu_addr = addr;
                Task::none()
            }
            Message::DeleteHost(addr) => {
                self.open_host_menu_addr = None;
                if let Err(err) = actions::delete_host(&addr) {
                    self.push_toast(ToastKind::Error, err);
                    return Task::none();
                }
                self.push_toast(ToastKind::Info, "Equipo eliminado.");
                self.task_load_hosts()
            }

            // ========================= Roles y Accesos =========================
            Message::AccessAuthTabChanged(tab) => {
                self.access_ui.auth_tab = tab;
                Task::none()
            }
            Message::AccessUsernameChanged(v) => {
                self.access_ui.username_input = v;
                Task::none()
            }
            Message::AccessPasswordChanged(v) => {
                self.access_ui.password_input = v;
                Task::none()
            }
            Message::AccessToggleShowPassword => {
                self.access_ui.show_password = !self.access_ui.show_password;
                Task::none()
            }
            Message::AccessKeyChanged(v) => {
                self.access_ui.key_input = v;
                Task::none()
            }
            Message::AccessToggleShowKey => {
                self.access_ui.show_key = !self.access_ui.show_key;
                Task::none()
            }
            Message::AccessLoginSubmit => {
                let user = self.access_ui.username_input.trim().to_string();
                let pass = self.access_ui.password_input.clone();
                if user.is_empty() || pass.trim().is_empty() {
                    self.push_toast(ToastKind::Warning, "Ingresa tu usuario y contraseña.");
                    return Task::none();
                }
                self.access_ui.validating = true;
                let core = Arc::clone(&self.ctx.core);
                Task::perform(
                    async move { actions::login_access_credentials(&core, user, pass).await },
                    |res| Message::IdentityLoaded(res, true),
                )
            }
            Message::AccessSaveKeySubmit => {
                let key = self.access_ui.key_input.trim().to_string();
                if key.is_empty() {
                    self.push_toast(ToastKind::Warning, "Ingresa tu clave personal.");
                    return Task::none();
                }
                self.access_ui.validating = true;
                let core = Arc::clone(&self.ctx.core);
                Task::perform(
                    async move { actions::save_access_key(&core, key).await },
                    |res| Message::IdentityLoaded(res, true),
                )
            }
            Message::AccessClearKey => {
                self.access_ui.validating = true;
                self.access_ui.users.clear();
                self.access_ui.server_usage = None;
                let core = Arc::clone(&self.ctx.core);
                Task::perform(
                    async move { actions::clear_access_key(&core).await },
                    |res| Message::IdentityLoaded(res, true),
                )
            }
            Message::AccessManualRefresh => {
                self.access_ui.refreshing_identity = true;
                let mut tasks = vec![self.task_refresh_identity(true)];
                if self.identity.as_ref().is_some_and(|i| i.is_senior) {
                    tasks.push(self.task_load_admin_data());
                }
                Task::batch(tasks)
            }
            Message::AccessAdminRefresh => self.task_load_admin_data(),
            Message::AccessAdminUsersLoaded(res) => {
                self.access_ui.loading_admin = false;
                match res {
                    Ok(data) => {
                        self.access_ui.users = data.users;
                        self.access_ui.policy = data.policy;
                    }
                    Err(err) => {
                        self.push_toast(
                            ToastKind::Error,
                            format!("No se pudo cargar panel Senior: {err}"),
                        );
                    }
                }
                Task::none()
            }
            Message::AccessUsageLoaded(res) => {
                self.access_ui.loading_usage = false;
                match res {
                    Ok(u) => {
                        self.access_ui.server_usage = Some(u);
                        self.access_ui.usage_error = None;
                    }
                    Err(err) => {
                        self.access_ui.usage_error = Some(err);
                    }
                }
                Task::none()
            }
            Message::AccessNewLabelChanged(v) => {
                self.access_ui.new_label = v;
                Task::none()
            }
            Message::AccessNewCustomKeyChanged(v) => {
                self.access_ui.new_custom_key = v;
                Task::none()
            }
            Message::AccessNewRoleChanged(r) => {
                self.access_ui.new_role = r;
                Task::none()
            }
            Message::AccessCreateUserSubmit => {
                let label = self.access_ui.new_label.trim().to_string();
                if label.is_empty() {
                    return Task::none();
                }
                let custom = self.access_ui.new_custom_key.trim().to_string();
                let custom_opt = if custom.is_empty() { None } else { Some(custom) };
                let role = self.access_ui.new_role.as_api_str().to_string();
                self.access_ui.creating_user = true;
                let core = Arc::clone(&self.ctx.core);
                Task::perform(
                    async move { actions::admin_create_user(&core, label, role, custom_opt).await },
                    Message::AccessUserCreated,
                )
            }
            Message::AccessUserCreated(res) => {
                self.access_ui.creating_user = false;
                match res {
                    Ok(created) => {
                        self.access_ui.new_label.clear();
                        self.access_ui.new_custom_key.clear();
                        self.access_ui.created_banner = Some(CreatedKeyBanner {
                            label: created.user.label.clone(),
                            role: created.user.role.clone(),
                            access_key: created.access_key,
                            copied: false,
                        });
                        self.push_toast(
                            ToastKind::Success,
                            format!("Clave creada para {}.", created.user.label),
                        );
                        return self.task_load_admin_data();
                    }
                    Err(err) => self.push_toast(ToastKind::Error, err),
                }
                Task::none()
            }
            Message::AccessCopyCreatedKey => {
                if let Some(ref mut b) = self.access_ui.created_banner {
                    if actions::copy_text(&b.access_key).is_ok() {
                        b.copied = true;
                        self.push_toast(ToastKind::Success, "Clave copiada al portapapeles.");
                    }
                }
                Task::none()
            }
            Message::AccessDismissCreatedBanner => {
                self.access_ui.created_banner = None;
                Task::none()
            }
            Message::AccessToggleUserActive(id, next_active) => {
                self.access_ui.busy_user_id = Some(id.clone());
                let core = Arc::clone(&self.ctx.core);
                let id_c = id.clone();
                Task::perform(
                    async move { actions::admin_patch_user(&core, id_c, Some(next_active), None).await },
                    move |res| Message::AccessUserPatched(id, res),
                )
            }
            Message::AccessToggleUserRole(id, next_role) => {
                self.access_ui.busy_user_id = Some(id.clone());
                let core = Arc::clone(&self.ctx.core);
                let id_c = id.clone();
                Task::perform(
                    async move { actions::admin_patch_user(&core, id_c, None, Some(next_role)).await },
                    move |res| Message::AccessUserPatched(id, res),
                )
            }
            Message::AccessUserPatched(_id, res) => {
                self.access_ui.busy_user_id = None;
                match res {
                    Ok(p) => {
                        let msg = if p.user.active {
                            format!(
                                "Usuario {} activo ({}). Si estaba revocado, recuperará acceso al instante sin nueva clave.",
                                p.user.label,
                                p.user.role.to_uppercase()
                            )
                        } else {
                            format!("Acceso revocado para {}.", p.user.label)
                        };
                        self.push_toast(ToastKind::Success, msg);
                        return self.task_load_admin_data();
                    }
                    Err(err) => self.push_toast(ToastKind::Error, err),
                }
                Task::none()
            }
            Message::AccessAskDeleteUser(id_opt) => {
                self.access_ui.confirm_delete_id = id_opt;
                Task::none()
            }
            Message::AccessConfirmDeleteUser(id) => {
                self.access_ui.busy_user_id = Some(id.clone());
                self.access_ui.confirm_delete_id = None;
                let core = Arc::clone(&self.ctx.core);
                let id_c = id.clone();
                Task::perform(
                    async move { actions::admin_delete_user(&core, id_c).await },
                    move |res| Message::AccessUserDeleted(id, res),
                )
            }
            Message::AccessUserDeleted(_id, res) => {
                self.access_ui.busy_user_id = None;
                match res {
                    Ok(()) => {
                        self.push_toast(ToastKind::Info, "Usuario eliminado permanentemente.");
                        return self.task_load_admin_data();
                    }
                    Err(err) => self.push_toast(ToastKind::Error, err),
                }
                Task::none()
            }
            Message::AccessTogglePolicyClient(v) => {
                let host_v = self.access_ui.policy.require_host_auth;
                self.access_ui.saving_policy = true;
                let core = Arc::clone(&self.ctx.core);
                Task::perform(
                    async move { actions::admin_update_policy(&core, v, host_v).await },
                    Message::AccessPolicyUpdated,
                )
            }
            Message::AccessTogglePolicyHost(v) => {
                let client_v = self.access_ui.policy.require_client_auth;
                self.access_ui.saving_policy = true;
                let core = Arc::clone(&self.ctx.core);
                Task::perform(
                    async move { actions::admin_update_policy(&core, client_v, v).await },
                    Message::AccessPolicyUpdated,
                )
            }
            Message::AccessPolicyUpdated(res) => {
                self.access_ui.saving_policy = false;
                match res {
                    Ok(p) => {
                        self.access_ui.policy = p;
                        self.push_toast(ToastKind::Success, "Política de red actualizada.");
                    }
                    Err(err) => self.push_toast(ToastKind::Error, err),
                }
                Task::none()
            }

            // ========================= Ajustes =========================
            Message::ToggleMinimizeToTray(enabled) => {
                match actions::set_minimize_to_tray(&self.ctx.core, enabled) {
                    Ok(val) => {
                        self.minimize_to_tray = val;
                        self.push_toast(
                            ToastKind::Success,
                            if val {
                                "Cerrar (X) ocultará RandyDesk en la bandeja (~15 MB RAM)."
                            } else {
                                "Cerrar (X) saldrá completamente de RandyDesk."
                            },
                        );
                    }
                    Err(err) => self.push_toast(ToastKind::Error, err),
                }
                Task::none()
            }
            Message::SettingsPinChanged(v) => {
                self.settings_ui.pin_input = v;
                Task::none()
            }
            Message::SettingsToggleShowPin => {
                self.settings_ui.show_pin = !self.settings_ui.show_pin;
                Task::none()
            }
            Message::SettingsSavePin => {
                let pin = self.settings_ui.pin_input.clone();
                match actions::set_host_password(&self.ctx.core, pin.clone()) {
                    Ok(()) => {
                        self.settings_ui.pin_input.clear();
                        self.push_toast(
                            ToastKind::Success,
                            if pin.trim().is_empty() {
                                "PIN eliminado de este equipo."
                            } else {
                                "PIN de acceso local actualizado."
                            },
                        );
                        return self.task_refresh_all_home();
                    }
                    Err(err) => self.push_toast(ToastKind::Error, err),
                }
                Task::none()
            }
            Message::SettingsClearPin => {
                match actions::set_host_password(&self.ctx.core, String::new()) {
                    Ok(()) => {
                        self.settings_ui.pin_input.clear();
                        self.push_toast(ToastKind::Info, "PIN eliminado de este equipo.");
                        return self.task_refresh_all_home();
                    }
                    Err(err) => self.push_toast(ToastKind::Error, err),
                }
                Task::none()
            }
            Message::SettingsToggleAdvancedNet => {
                self.settings_ui.advanced_net_open = !self.settings_ui.advanced_net_open;
                Task::none()
            }
            Message::SettingsPortChanged(v) => {
                self.settings_ui.port_input = v;
                Task::none()
            }
            Message::SettingsSavePort => {
                match self.settings_ui.port_input.trim().parse::<u16>() {
                    Ok(p) if p >= 1024 => match actions::set_host_port(&self.ctx.core, p) {
                        Ok(()) => {
                            self.push_toast(ToastKind::Success, format!("Puerto QUIC actualizado a {p}."));
                            return self.task_refresh_all_home();
                        }
                        Err(err) => self.push_toast(ToastKind::Error, err),
                    },
                    _ => self.push_toast(ToastKind::Warning, "Ingresa un puerto válido entre 1024 y 65535."),
                }
                Task::none()
            }
            Message::SettingsRelayChanged(v) => {
                self.settings_ui.relay_input = v;
                Task::none()
            }
            Message::SettingsUseOfficialRelay => {
                if let Some(ref s) = self.settings {
                    self.settings_ui.relay_input = s.default_relay_url.clone();
                }
                Task::none()
            }
            Message::SettingsUseLanOnlyRelay => {
                self.settings_ui.relay_input.clear();
                Task::none()
            }
            Message::SettingsSaveRelay => {
                let url = self.settings_ui.relay_input.clone();
                match actions::save_relay_url(&self.ctx.core, url) {
                    Ok(res) => {
                        self.push_toast(ToastKind::Success, res.message);
                        return self.task_refresh_all_home();
                    }
                    Err(err) => self.push_toast(ToastKind::Error, err),
                }
                Task::none()
            }
            Message::SettingsCopyText(label, val) => {
                if actions::copy_text(&val).is_ok() {
                    self.push_toast(ToastKind::Success, format!("{label} copiado al portapapeles."));
                }
                Task::none()
            }
            Message::SettingsToggleHostRunning(run) => {
                match actions::toggle_host_running(&self.ctx.core, run) {
                    Ok(()) => {
                        self.push_toast(
                            ToastKind::Info,
                            if run { "Recepción remota iniciada." } else { "Recepción remota pausada." },
                        );
                        return self.task_refresh_all_home();
                    }
                    Err(err) => self.push_toast(ToastKind::Error, err),
                }
                Task::none()
            }
            Message::SettingsInstallService => {
                self.settings_ui.busy_action = Some("install-svc".into());
                let core = Arc::clone(&self.ctx.core);
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            actions::install_or_update_service(&core)
                                .map(|()| "Solicitud de instalación/actualización del servicio SYSTEM enviada.".to_string())
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("{e}")))
                    },
                    Message::SettingsActionFinished,
                )
            }
            Message::SettingsStartService => {
                self.settings_ui.busy_action = Some("start-svc".into());
                let core = Arc::clone(&self.ctx.core);
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            actions::start_system_service(&core)
                                .map(|()| "Servicio Windows SYSTEM iniciado.".to_string())
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("{e}")))
                    },
                    Message::SettingsActionFinished,
                )
            }
            Message::SettingsUninstallService => {
                self.settings_ui.busy_action = Some("uninst-svc".into());
                let core = Arc::clone(&self.ctx.core);
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            actions::uninstall_system_service(&core)
                                .map(|()| "Solicitud de desinstalación del servicio SYSTEM enviada.".to_string())
                        })
                        .await
                        .unwrap_or_else(|e| Err(format!("{e}")))
                    },
                    Message::SettingsActionFinished,
                )
            }
            Message::SettingsRelaunchAdmin => {
                if let Err(err) = actions::relaunch_as_admin(&self.ctx.core) {
                    self.push_toast(ToastKind::Error, err);
                    Task::none()
                } else {
                    self.shutdown_and_exit()
                }
            }
            Message::SettingsInstallApp => {
                if let Err(err) = actions::install_app_to_windows(&self.ctx.core) {
                    self.push_toast(ToastKind::Error, err);
                    Task::none()
                } else {
                    self.shutdown_and_exit()
                }
            }
            Message::SettingsUninstallApp => {
                if let Err(err) = actions::uninstall_app_from_windows(&self.ctx.core) {
                    self.push_toast(ToastKind::Error, err);
                    Task::none()
                } else {
                    self.shutdown_and_exit()
                }
            }
            Message::SettingsActionFinished(res) => {
                self.settings_ui.busy_action = None;
                match res {
                    Ok(msg) => {
                        self.push_toast(ToastKind::Success, msg);
                        return self.task_refresh_all_home();
                    }
                    Err(err) => self.push_toast(ToastKind::Error, err),
                }
                Task::none()
            }

            // ========================= Chat local (Host) =========================
            Message::HostChatToggleOpen(open) => {
                self.host_chat_open = open;
                if open {
                    self.host_chat_unread = 0;
                }
                Task::none()
            }
            Message::HostChatDraftChanged(v) => {
                self.host_chat_draft = v;
                Task::none()
            }
            Message::HostChatSendReply => {
                let txt = self.host_chat_draft.trim().to_string();
                if txt.is_empty() || self.host_chat_sending {
                    return Task::none();
                }
                self.host_chat_sending = true;
                self.host_chat_draft.clear();
                let core = Arc::clone(&self.ctx.core);
                Task::perform(
                    async move { actions::send_host_chat_reply(&core, txt).await },
                    Message::HostChatReplyFinished,
                )
            }
            Message::HostChatReplyFinished(res) => {
                self.host_chat_sending = false;
                if let Err(err) = res {
                    self.push_toast(ToastKind::Error, err);
                }
                self.host_chat_messages = actions::get_host_chat_messages(&self.ctx.core);
                Task::none()
            }
            Message::HostChatClear => {
                if let Err(err) = actions::clear_host_chat(&self.ctx.core) {
                    self.push_toast(ToastKind::Error, err);
                } else {
                    self.host_chat_messages.clear();
                    self.host_chat_unread = 0;
                }
                Task::none()
            }
            Message::HostChatRefresh(msgs) => {
                let newest_remote = msgs
                    .iter()
                    .filter(|m| m.from_remote)
                    .map(|m| m.id)
                    .max()
                    .unwrap_or(0);
                if newest_remote > self.last_host_chat_remote_id {
                    if !self.host_chat_open {
                        let added = msgs
                            .iter()
                            .filter(|m| m.from_remote && m.id > self.last_host_chat_remote_id)
                            .count();
                        self.host_chat_unread = self.host_chat_unread.saturating_add(added);
                    }
                    self.last_host_chat_remote_id = newest_remote;
                }
                self.host_chat_messages = msgs;
                Task::none()
            }

            // ========================= Sesión Remota =========================
            Message::SessionCanvasEvent(sid, ev) => {
                match ev {
                    RemoteCanvasEvent::MouseMove { x_norm, y_norm } => {
                        if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                            s.last_drop_norm = (x_norm, y_norm);
                        }
                        let _ = actions::send_mouse_event(&self.ctx.core, &sid, "move", x_norm, y_norm, 0);
                    }
                    RemoteCanvasEvent::HoverCursorNorm { x_norm, y_norm } => {
                        if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                            s.last_drop_norm = (x_norm, y_norm);
                        }
                    }
                    RemoteCanvasEvent::MouseButton {
                        x_norm,
                        y_norm,
                        button,
                        down,
                    } => {
                        if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                            s.last_drop_norm = (x_norm, y_norm);
                        }
                        let kind = if down { "down" } else { "up" };
                        let _ = actions::send_mouse_event(&self.ctx.core, &sid, kind, x_norm, y_norm, button);
                    }
                    RemoteCanvasEvent::MouseWheel { delta_x, delta_y } => {
                        let _ = actions::send_native_wheel_event(&self.ctx.core, &sid, delta_x, delta_y);
                    }
                }
                Task::none()
            }
            Message::KeyboardEvent(kb_ev) => {
                if !self.is_session_keyboard_active() {
                    return Task::none();
                }
                let ActiveTab::Session(ref sid) = self.active_tab else {
                    return Task::none();
                };
                match kb_ev {
                    keyboard::Event::KeyPressed {
                        key,
                        modified_key,
                        physical_key,
                        text,
                        repeat,
                        ..
                    } => {
                        let (code, dom_key) = iced_key_to_dom(
                            physical_key,
                            if matches!(modified_key, keyboard::Key::Character(_)) {
                                &modified_key
                            } else {
                                &key
                            },
                            text.as_deref(),
                        );
                        // Ignorar auto-repetición en teclas de bloqueo (Bloq Mayús/Num/Despl)
                        if repeat && actions::is_lock_key_code(&code) {
                            return Task::none();
                        }
                        let _ = actions::send_key_event(
                            &self.ctx.core,
                            sid,
                            &code,
                            &dom_key,
                            true,
                            Some(self.paste_notice_sink()),
                        );
                    }
                    keyboard::Event::KeyReleased {
                        key,
                        modified_key,
                        physical_key,
                        ..
                    } => {
                        let (code, dom_key) = iced_key_to_dom(
                            physical_key,
                            if matches!(modified_key, keyboard::Key::Character(_)) {
                                &modified_key
                            } else {
                                &key
                            },
                            None,
                        );
                        let _ = actions::send_key_event(
                            &self.ctx.core,
                            sid,
                            &code,
                            &dom_key,
                            false,
                            None,
                        );
                    }
                    keyboard::Event::ModifiersChanged(_) => {}
                }
                Task::none()
            }
            Message::SessionToggleBar(sid) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.bar_expanded = !s.bar_expanded;
                    if !s.bar_expanded {
                        s.popover = SessionPopover::None;
                    }
                }
                Task::none()
            }
            Message::SessionSetPopover(sid, pop) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.popover = pop;
                }
                Task::none()
            }
            Message::SessionSetCodec(sid, codec) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.codec = codec;
                }
                self.push_session_settings(&sid);
                Task::none()
            }
            Message::SessionSetQuality(sid, q) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.quality = q;
                }
                self.push_session_settings(&sid);
                Task::none()
            }
            Message::SessionSetFps(sid, fps) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.fps = fps;
                }
                self.push_session_settings(&sid);
                Task::none()
            }
            Message::SessionSetScale(sid, pct) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.scale_pct = pct;
                }
                self.push_session_settings(&sid);
                Task::none()
            }
            Message::SessionSelectMonitor(sid, idx) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.state.active_monitor = idx;
                    s.popover = SessionPopover::None;
                }
                self.push_session_settings(&sid);
                Task::none()
            }
            Message::SessionToggleAudio(sid) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.audio_enabled = !s.audio_enabled;
                }
                self.push_session_settings(&sid);
                Task::none()
            }
            Message::SessionSetVolume(sid, vol) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.audio_volume = vol;
                }
                self.push_session_settings(&sid);
                Task::none()
            }
            Message::SessionToggleZoom(sid) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.zoom_mode = if s.zoom_mode == ZoomMode::Fit {
                        ZoomMode::Native
                    } else {
                        ZoomMode::Fit
                    };
                }
                Task::none()
            }
            Message::SessionToggleViewOnly(sid) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.view_only = !s.view_only;
                }
                Task::none()
            }
            Message::SessionToggleKeyboardCapture(sid) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    let next = !s.keyboard_capture;
                    match actions::set_keyboard_capture(&self.ctx.core, &sid, next) {
                        Ok(()) => {
                            s.keyboard_capture = next;
                            self.push_toast(
                                ToastKind::Info,
                                if next {
                                    "Captura de Win / Alt+Tab activada (Impr Pant y Win+Shift+S siguen locales)."
                                } else {
                                    "Captura de teclado del sistema desactivada."
                                },
                            );
                        }
                        Err(err) => self.push_toast(ToastKind::Error, err),
                    }
                }
                Task::none()
            }
            Message::SessionToggleBlockRemoteInput(sid) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    let next = !s.block_remote_input;
                    match actions::set_block_remote_input(&self.ctx.core, &sid, next) {
                        Ok(()) => {
                            s.block_remote_input = next;
                            self.push_toast(
                                ToastKind::Info,
                                if next {
                                    "Entrada física del equipo remoto bloqueada (Ctrl+Alt+Supr siempre libera)."
                                } else {
                                    "Entrada física del equipo remoto restaurada."
                                },
                            );
                        }
                        Err(err) => self.push_toast(ToastKind::Error, err),
                    }
                }
                Task::none()
            }
            Message::SessionToggleFullscreen(sid) => {
                let mut next_fs = false;
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.fullscreen = !s.fullscreen;
                    next_fs = s.fullscreen;
                }
                if let Some(win_id) = self.main_window {
                    window::set_mode(
                        win_id,
                        if next_fs {
                            window::Mode::Fullscreen
                        } else {
                            window::Mode::Windowed
                        },
                    )
                } else {
                    Task::none()
                }
            }
            Message::SessionSpecialAction(sid, act) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.popover = SessionPopover::None;
                }
                match actions::send_special_action(&self.ctx.core, &sid, &act) {
                    Ok(()) => {
                        if act == "clipboard_push" {
                            self.push_toast(ToastKind::Success, "Portapapeles enviado al equipo remoto.");
                        } else if act == "clipboard_pull" {
                            self.push_toast(ToastKind::Info, "Solicitando portapapeles del equipo remoto...");
                        }
                    }
                    Err(err) => self.push_toast(ToastKind::Error, err),
                }
                Task::none()
            }
            Message::SessionRequestRemoteInstall(sid) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.remote_install_busy = true;
                }
                match actions::request_remote_install(&self.ctx.core, &sid) {
                    Ok(()) => self.push_toast(
                        ToastKind::Info,
                        "Solicitud enviada al equipo remoto: el usuario verá el aviso UAC de instalación.",
                    ),
                    Err(err) => self.push_toast(ToastKind::Error, err),
                }
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.remote_install_busy = false;
                }
                Task::none()
            }
            Message::SessionDismissUipiBanner(sid) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.uipi_banner_dismissed = true;
                }
                Task::none()
            }
            Message::SessionInlinePasswordChanged(sid, v) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.inline_password = v;
                }
                Task::none()
            }
            Message::SessionReconnectWithInlinePassword(sid) => {
                let info = self
                    .sessions
                    .iter()
                    .find(|s| s.session_id == sid)
                    .map(|s| {
                        (
                            s.address.clone(),
                            s.title.clone(),
                            s.codec,
                            s.quality,
                            s.fps,
                            s.inline_password.clone(),
                        )
                    });
                if let Some((addr, title, codec, q, fps, pass)) = info {
                    actions::close_session(&self.ctx.core, &sid);
                    self.sessions.retain(|s| s.session_id != sid);
                    self.frame_notify_flags.remove(&sid);
                    return self.open_remote_session(addr, title, codec, q, fps, pass);
                }
                Task::none()
            }
            Message::SessionCancelTransfer(sid, tid) => {
                match actions::cancel_file_transfer(&self.ctx.core, &sid, tid) {
                    Ok(()) => self.push_toast(ToastKind::Info, "Transferencia cancelada."),
                    Err(err) => self.push_toast(ToastKind::Error, err),
                }
                Task::none()
            }
            Message::SessionDroppedFilesFinished(_sid, res) => {
                match res {
                    Ok(paths) => {
                        let msg = if paths.len() == 1 {
                            format!("Archivo enviado: {}", paths[0])
                        } else {
                            format!("{} archivos enviados al equipo remoto.", paths.len())
                        };
                        self.push_toast(ToastKind::Success, msg);
                    }
                    Err(err) => self.push_toast(ToastKind::Error, err),
                }
                Task::none()
            }

            // ========================= Gestor de Archivos =========================
            Message::SessionToggleFileDrawer(sid) => {
                let mut should_load = None;
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.file_drawer.open = !s.file_drawer.open;
                    if s.file_drawer.open {
                        s.chat_open = false;
                        s.popover = SessionPopover::None;
                        should_load = Some(s.file_drawer.current_path.clone());
                    }
                }
                if let Some(path) = should_load {
                    return self.update(Message::SessionFileNavigate(sid, path));
                }
                Task::none()
            }
            Message::SessionFilePathInputChanged(sid, v) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.file_drawer.path_input = v;
                }
                Task::none()
            }
            Message::SessionFileGoParent(sid) => {
                let next = self
                    .sessions
                    .iter()
                    .find(|s| s.session_id == sid)
                    .map(|s| parent_remote_path(&s.file_drawer.current_path))
                    .unwrap_or_default();
                self.update(Message::SessionFileNavigate(sid, next))
            }
            Message::SessionFileNavigate(sid, path) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.file_drawer.loading = true;
                }
                let core = Arc::clone(&self.ctx.core);
                let sid_c = sid.clone();
                let path_c = path.clone();
                Task::perform(
                    async move { actions::list_remote_files(&core, &sid_c, path_c).await },
                    move |res| Message::SessionFilesLoaded(sid, path, res),
                )
            }
            Message::SessionFilesLoaded(sid, path, res) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.file_drawer.loading = false;
                    match res {
                        Ok(mut list) => {
                            list.sort_by(|a, b| {
                                b.is_dir
                                    .cmp(&a.is_dir)
                                    .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                            });
                            s.file_drawer.entries = list;
                            s.file_drawer.current_path = path.clone();
                            s.file_drawer.path_input = path;
                        }
                        Err(err) => {
                            self.push_toast(
                                ToastKind::Error,
                                format!("Error al listar archivos: {err}"),
                            );
                        }
                    }
                }
                Task::none()
            }
            Message::SessionFileDownload(sid, remote_path, name) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.file_drawer.busy_path = Some(remote_path.clone());
                }
                let core = Arc::clone(&self.ctx.core);
                let sid_c = sid.clone();
                let name_c = name.clone();
                Task::perform(
                    async move {
                        let Some(folder) = rfd::AsyncFileDialog::new()
                            .set_title("Seleccionar carpeta de destino")
                            .pick_folder()
                            .await
                        else {
                            return Err("Descarga cancelada por el usuario".to_string());
                        };
                        actions::download_remote_file_to_dir(
                            &core,
                            &sid_c,
                            remote_path,
                            folder.path().to_path_buf(),
                        )
                        .await
                    },
                    move |res| Message::SessionFileDownloaded(sid, name_c, res),
                )
            }
            Message::SessionFileDownloaded(sid, name, res) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.file_drawer.busy_path = None;
                    if let Ok(ref saved_to) = res {
                        s.file_drawer.history.insert(
                            0,
                            TransferHistoryItem {
                                is_upload: false,
                                name,
                                target: saved_to.clone(),
                                time_label: format_chat_time(crate::format::now_unix_secs()),
                            },
                        );
                        s.file_drawer.history.truncate(15);
                    }
                }
                match res {
                    Ok(saved) => self.push_toast(ToastKind::Success, format!("Descargado en: {saved}")),
                    Err(err) if !err.to_lowercase().contains("cancel") => {
                        self.push_toast(ToastKind::Error, format!("Error al descargar: {err}"));
                    }
                    _ => {}
                }
                Task::none()
            }
            Message::SessionFileUpload(sid) => {
                let remote_dir = self
                    .sessions
                    .iter_mut()
                    .find(|s| s.session_id == sid)
                    .map(|s| {
                        s.file_drawer.uploading = true;
                        s.file_drawer.current_path.clone()
                    })
                    .unwrap_or_default();
                let core = Arc::clone(&self.ctx.core);
                let sid_c = sid.clone();
                Task::perform(
                    async move {
                        let Some(file) = rfd::AsyncFileDialog::new()
                            .set_title("Seleccionar archivo para subir al equipo remoto")
                            .pick_file()
                            .await
                        else {
                            return Err("Subida cancelada por el usuario".to_string());
                        };
                        actions::upload_local_file_to_remote(
                            &core,
                            &sid_c,
                            file.path().to_path_buf(),
                            remote_dir,
                        )
                        .await
                    },
                    move |res| Message::SessionFileUploaded(sid, res),
                )
            }
            Message::SessionFileUploaded(sid, res) => {
                let mut reload_dir = None;
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.file_drawer.uploading = false;
                    if res.is_ok() {
                        reload_dir = Some(s.file_drawer.current_path.clone());
                    }
                }
                match res {
                    Ok(uploaded) => {
                        self.push_toast(ToastKind::Success, format!("Archivo subido: {uploaded}"));
                        if let Some(dir) = reload_dir {
                            return self.update(Message::SessionFileNavigate(sid, dir));
                        }
                    }
                    Err(err) if !err.to_lowercase().contains("cancel") => {
                        self.push_toast(ToastKind::Error, format!("Error al subir archivo: {err}"));
                    }
                    _ => {}
                }
                Task::none()
            }

            // ========================= Chat Técnico =========================
            Message::SessionToggleChat(sid) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.chat_open = !s.chat_open;
                    if s.chat_open {
                        s.file_drawer.open = false;
                        s.popover = SessionPopover::None;
                        s.chat_unread = 0;
                    }
                }
                Task::none()
            }
            Message::SessionChatDraftChanged(sid, v) => {
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    s.chat_draft = v;
                }
                Task::none()
            }
            Message::SessionChatSend(sid, override_txt) => {
                let text_to_send = if let Some(t) = override_txt {
                    t
                } else {
                    self.sessions
                        .iter_mut()
                        .find(|s| s.session_id == sid)
                        .map(|s| std::mem::take(&mut s.chat_draft))
                        .unwrap_or_default()
                };
                if text_to_send.trim().is_empty() {
                    return Task::none();
                }
                if let Err(err) = actions::send_session_chat(&self.ctx.core, &sid, text_to_send) {
                    self.push_toast(ToastKind::Error, err);
                }
                Task::none()
            }
        }
    }

    fn handle_window_event(&mut self, id: window::Id, ev: window::Event) -> Task<Message> {
        if self.main_window != Some(id) {
            return Task::none();
        }
        match ev {
            window::Event::CloseRequested => {
                if self.minimize_to_tray {
                    self.hide_to_tray_smart()
                } else {
                    self.shutdown_and_exit()
                }
            }
            window::Event::Closed => {
                self.main_window = None;
                self.window_focused = false;
                Task::none()
            }
            window::Event::Focused => {
                self.window_focused = true;
                let mut resumed_sid: Option<String> = None;
                if let Ok(mut hook) = self.ctx.core.keyboard_hook.lock() {
                    hook.set_window_focused(true);
                    if let Some(sid) = hook.take_suspended_session() {
                        if let Ok(tx) = self.ctx.core.sessions.cmd_sender(&sid) {
                            resumed_sid = Some(sid.clone());
                            hook.activate_for_session(sid, tx);
                        }
                    }
                }
                if let Some(sid) = resumed_sid {
                    self.ctx.core.sessions.sync_lock_states(&sid, true);
                }
                // Revalidación instantánea (0 ms) al recuperar foco si hay clave guardada
                if self.identity.as_ref().is_some_and(|i| i.has_saved_key)
                    && !self.access_poll_in_flight
                {
                    self.access_poll_in_flight = true;
                    self.last_access_poll = Instant::now();
                    return self.task_refresh_identity(false);
                }
                Task::none()
            }
            window::Event::Unfocused => {
                self.window_focused = false;
                if let Ok(mut hook) = self.ctx.core.keyboard_hook.lock() {
                    hook.set_window_focused(false);
                    hook.suspend_on_blur();
                }
                Task::none()
            }
            window::Event::FileHovered(_path) => {
                if let ActiveTab::Session(ref sid) = self.active_tab {
                    if let Some(s) = self.sessions.iter_mut().find(|s| &s.session_id == sid) {
                        s.drag_hover_files = s.drag_hover_files.saturating_add(1);
                    }
                }
                Task::none()
            }
            window::Event::FilesHoveredLeft => {
                for s in &mut self.sessions {
                    s.drag_hover_files = 0;
                }
                Task::none()
            }
            window::Event::FileDropped(path) => {
                let ActiveTab::Session(sid) = self.active_tab.clone() else {
                    return Task::none();
                };
                let (remote_dir, drop_xy) = match self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    Some(s) => {
                        s.drag_hover_files = 0;
                        let dir = if s.file_drawer.open && !s.file_drawer.current_path.trim().is_empty() {
                            Some(s.file_drawer.current_path.clone())
                        } else {
                            None
                        };
                        (dir, Some(s.last_drop_norm))
                    }
                    None => return Task::none(),
                };
                let core = Arc::clone(&self.ctx.core);
                let sid_c = sid.clone();
                Task::perform(
                    async move {
                        actions::upload_dropped_files(
                            &core,
                            &sid_c,
                            vec![path],
                            remote_dir,
                            drop_xy.map(|(x, _)| x),
                            drop_xy.map(|(_, y)| y),
                        )
                        .await
                    },
                    move |res| Message::SessionDroppedFilesFinished(sid, res),
                )
            }
            _ => Task::none(),
        }
    }

    fn handle_native_event(&mut self, ev: NativeEvent) -> Task<Message> {
        match ev {
            NativeEvent::OpenWindow => self.open_or_focus_window(),
            NativeEvent::HideToTray => self.hide_to_tray_smart(),
            NativeEvent::ForceExit => self.shutdown_and_exit(),
            NativeEvent::HostChatArrived(entry) => {
                self.host_chat_messages = actions::get_host_chat_messages(&self.ctx.core);
                if entry.from_remote {
                    self.last_host_chat_remote_id = self.last_host_chat_remote_id.max(entry.id);
                    self.host_chat_open = true;
                    self.host_chat_unread = 0;
                    return self.open_or_focus_window();
                }
                Task::none()
            }
            NativeEvent::PasteNotice(notice) => {
                let kind = match notice.kind {
                    "success" => ToastKind::Success,
                    "error" => ToastKind::Error,
                    "warning" => ToastKind::Warning,
                    _ => ToastKind::Info,
                };
                self.push_toast(kind, notice.message);
                Task::none()
            }
            NativeEvent::FrameUpdated(sid) => {
                if let Some(flag) = self.frame_notify_flags.get(&sid) {
                    flag.store(false, Ordering::Release);
                }
                if let Some(s) = self.sessions.iter_mut().find(|s| s.session_id == sid) {
                    if let Some(ref shared) = s.shared {
                        if let Ok(g) = shared.lock() {
                            s.frame_seq = g.frame_seq;
                            s.state.width = g.width;
                            s.state.height = g.height;
                        }
                    }
                }
                Task::none()
            }
        }
    }

    // ========================= Vista Raíz =========================

    pub fn view(&self, _window: window::Id) -> Element<'_, Message> {
        let active_fullscreen = matches!(&self.active_tab, ActiveTab::Session(sid)
            if self.sessions.iter().any(|s| &s.session_id == sid && s.fullscreen));

        let body: Element<'_, Message> = match &self.active_tab {
            ActiveTab::Home => {
                let sidebar_el = views::sidebar::view(
                    self.active_section,
                    self.host_info.as_ref(),
                    self.install_status.as_ref(),
                    self.settings.as_ref(),
                    self.identity.as_ref(),
                    self.update_state.as_ref(),
                    self.copied_id,
                );
                let main_panel: Element<'_, Message> = match self.active_section {
                    NavSection::Hosts => views::hosts::view(
                        &self.hosts,
                        &self.presence,
                        self.host_info.as_ref(),
                        self.install_status.as_ref(),
                        self.local_banner_dismissed,
                        &self.quick_address,
                        self.quick_codec,
                        self.host_filter,
                        &self.host_search,
                        self.host_view_mode,
                        self.open_host_menu_addr.as_deref(),
                    ),
                    NavSection::Access => views::access::view(
                        self.identity.as_ref(),
                        &self.access_ui,
                        self.minimize_to_tray,
                    ),
                    NavSection::Settings => views::settings::view(
                        self.host_info.as_ref(),
                        self.install_status.as_ref(),
                        self.settings.as_ref(),
                        &self.settings_ui,
                        self.identity.as_ref().is_some_and(|i| i.is_senior),
                        self.minimize_to_tray,
                    ),
                };
                row![
                    sidebar_el,
                    container(space().width(1.0).height(Length::Fill)).style(theme::divider_box),
                    main_panel,
                ]
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
            }
            ActiveTab::Session(sid) => {
                if let Some(sess) = self.sessions.iter().find(|s| &s.session_id == sid) {
                    views::session::view(sess)
                } else {
                    container(space())
                        .width(Length::Fill)
                        .height(Length::Fill)
                        .style(theme::canvas_box)
                        .into()
                }
            }
        };

        let root_content: Element<'_, Message> = if active_fullscreen {
            body
        } else {
            let titlebar = views::titlebar::view(
                &self.active_tab,
                &self.sessions,
                self.identity.as_ref(),
                self.maximized,
                self.minimize_to_tray,
            );
            column![
                titlebar,
                container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
                body,
            ]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        };

        let mut layers = stack![container(root_content)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::canvas_box)];

        // Widget flotante del chat local (visible en Inicio o sobre sesiones si tiene mensajes)
        if !self.host_chat_messages.is_empty() || self.host_chat_open {
            layers = layers.push(views::overlays::host_chat_overlay(
                &self.host_chat_messages,
                self.host_chat_open,
                self.host_chat_unread,
                self.host_info.as_ref().map(|h| h.active_clients).unwrap_or(0),
                &self.host_chat_draft,
                self.host_chat_sending,
            ));
        }

        // Modales
        if let Some(ref m) = self.host_modal {
            layers = layers.push(views::hosts::host_modal_overlay(m));
        }
        if let Some(ref m) = self.password_modal {
            layers = layers.push(views::hosts::password_modal_overlay(m));
        }

        // Pantalla bloqueante de actualización obligatoria
        if let Some(ref u) = self.update_state {
            if u.mandatory
                && matches!(
                    u.kind.as_str(),
                    "available" | "downloading" | "applying" | "error"
                )
            {
                let cur_ver = self
                    .settings
                    .as_ref()
                    .map(|s| s.version.as_str())
                    .unwrap_or(env!("CARGO_PKG_VERSION"));
                layers = layers.push(views::overlays::mandatory_update_overlay(u, cur_ver));
            }
        }

        // Toasts superiores derechos
        if !self.toasts.is_empty() {
            layers = layers.push(views::overlays::toast_overlay(&self.toasts));
        }

        // Asas invisibles de redimensionamiento en ventana sin bordes (solo cuando no está maximizada ni fullscreen)
        if !self.maximized && !active_fullscreen {
            let east_grip = container(
                mouse_area(space().width(5.0).height(Length::Fill))
                    .interaction(mouse::Interaction::ResizingHorizontally)
                    .on_press(Message::DragResizeWindow(window::Direction::East)),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::End)
            .padding(Padding {
                top: 44.0,
                right: 0.0,
                bottom: 12.0,
                left: 0.0,
            });

            let west_grip = container(
                mouse_area(space().width(5.0).height(Length::Fill))
                    .interaction(mouse::Interaction::ResizingHorizontally)
                    .on_press(Message::DragResizeWindow(window::Direction::West)),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::Start)
            .padding(Padding {
                top: 44.0,
                right: 0.0,
                bottom: 12.0,
                left: 0.0,
            });

            let south_grip = container(
                mouse_area(space().width(Length::Fill).height(5.0))
                    .interaction(mouse::Interaction::ResizingVertically)
                    .on_press(Message::DragResizeWindow(window::Direction::South)),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_y(Alignment::End)
            .padding(Padding {
                top: 0.0,
                right: 12.0,
                bottom: 0.0,
                left: 12.0,
            });

            let se_grip = container(
                mouse_area(space().width(12.0).height(12.0))
                    .interaction(mouse::Interaction::ResizingDiagonallyDown)
                    .on_press(Message::DragResizeWindow(window::Direction::SouthEast)),
            )
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(Alignment::End)
            .align_y(Alignment::End);

            layers = layers
                .push(east_grip)
                .push(west_grip)
                .push(south_grip)
                .push(se_grip);
        }

        layers.width(Length::Fill).height(Length::Fill).into()
    }
}

/// Stream permanente que reenvía eventos nativos (bandeja, single-instance, chat, frames) a Iced.
fn native_event_stream() -> impl Stream<Item = NativeEvent> {
    stream::channel(
        128,
        |mut output: iced::futures::channel::mpsc::Sender<NativeEvent>| async move {
        let rx_opt = NATIVE_RX
            .get()
            .and_then(|m| m.lock().ok())
            .and_then(|mut g| g.take());
        if let Some(mut rx) = rx_opt {
            while let Some(ev) = rx.recv().await {
                if output.send(ev).await.is_err() {
                    break;
                }
            }
        }
        // Mantiene el stream abierto sin consumir CPU si el receptor ya terminó
        std::future::pending::<()>().await;
    })
}
