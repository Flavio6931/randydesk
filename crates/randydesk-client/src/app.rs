//! Interfaz gráfica unificada de RandyDesk (bandeja, hook tecla Win, multi-sesión por pestañas y GPU parcial).

use crate::access_panel::{AccessModalAction, AccessPanelState};
use crate::cards::{render_host_cards, CardAction, HostTab, HostViewMode};
use crate::config::{
    display_address, load_host_thumbnail, load_hosts, load_settings, normalize_address, save_hosts,
    save_settings, upsert_recent, AppSettings, SavedHost,
};
use crate::host_panel::HostPanelState;
use crate::net::NetCommand;
use crate::presence::PresenceTracker;
use crate::session_bar::QualityPreset;
use crate::session_tab::{RemoteSessionTab, SessionTabOutcome, TabLaunchParams, TabPollSnapshot};
use crate::theme::{
    apply_rustdesk_theme, draw_grid_icon, draw_list_icon, draw_lock_icon, draw_logo_mark,
    draw_monitor_icon, draw_shield_icon, draw_sliders_icon, draw_window_control_icon,
    styled_text_input, WinBtnKind, ACCENT_BLUE, ACCENT_TEAL, ACCENT_TEAL_SOLID, BANNER_COLORS,
    BG_CARD, BG_MAIN, BG_SIDEBAR, BG_SURFACE_ELEVATED, BG_TITLEBAR, BORDER_HOVER,
    BORDER_SUBTLE, PILL_BLUE_BORDER, PILL_GREEN_BG, PILL_GREEN_BORDER, PILL_GREEN_TEXT,
    PILL_RED_BG, STATUS_ORANGE, TEXT_MUTED, TEXT_PRIMARY, TEXT_SECONDARY,
};
use crate::tray::TrayController;
use crate::updater::{ReleaseInfo, UpdateState, UpdaterHandle};
use crate::win_hook::{KeyboardHookGuard, KeyboardMode};
use eframe::egui::{self, Color32, Rounding, Stroke, Vec2};
use randydesk_proto::{normalize_relay_ws_url, parse_numeric_id, CodecKind, DEFAULT_RELAY_URL};
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// Sección activa en la barra lateral de navegación integrada (`Obsidian Craft 2.0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum NavSection {
    #[default]
    Equipos,
    Roles,
    Ajustes,
}

/// Datos para pedir contraseña solo si el host remoto tiene contraseña opcional activada.
#[derive(Clone)]
struct PasswordPrompt {
    title: String,
    address: String,
    password: String,
    expected_fp: Option<String>,
    codec: CodecKind,
    quality: u8,
    fps: u8,
    just_opened: bool,
    retry_tab_id: Option<u64>,
}

/// Datos temporales del modal para agregar o editar un equipo guardado.
struct HostEditor {
    editing_idx: Option<usize>,
    name: String,
    address: String,
    color_idx: u8,
}

/// Aplicación principal de RandyDesk (anfitrión + visor multi-sesión por pestañas con bandeja).
pub struct RandyDeskApp {
    rt_handle: tokio::runtime::Handle,
    host_panel: HostPanelState,
    hosts: Vec<SavedHost>,
    settings: AppSettings,
    tray: Option<TrayController>,
    updater: UpdaterHandle,
    kb_hook: KeyboardHookGuard,
    presence: PresenceTracker,
    access_panel: AccessPanelState,
    thumbnails: HashMap<String, egui::TextureHandle>,

    // Multi-sesión por pestañas (`None` = vista Lobby / Inicio)
    tabs: Vec<RemoteSessionTab>,
    active_session_tab: Option<usize>,
    next_tab_id: u64,

    // Estado de bandeja
    hidden_to_tray: bool,
    restored_at: Instant,

    // Estado de vista principal (Lobby / Navegación Obsidian Craft 2.0)
    active_nav: NavSection,
    view_mode: HostViewMode,
    quick_address: String,
    active_tab: HostTab,
    search_query: String,
    codec_input: CodecKind,
    quality_input: u8,
    fps_input: u8,
    ui_notice: Option<String>,

    // Modales y estado de ajustes
    last_attempt: Option<PasswordPrompt>,
    password_prompt: Option<PasswordPrompt>,
    host_editor: Option<HostEditor>,
    relay_url_input: String,
    relay_modal_msg: Option<String>,

    // Preferencias por defecto aplicadas a cada nueva pestaña
    stream_scale: u8,
    quality_preset: QualityPreset,
    show_remote_cursor: bool,
    keyboard_grab_enabled: bool,
    keyboard_mode: KeyboardMode,
    invert_wheel: bool,
    swap_mouse_buttons: bool,
    auto_clipboard: bool,
    audio_enabled: bool,
    audio_volume: u8,
}

impl RandyDeskApp {
    /// Inicializa la aplicación con bandeja del sistema, hook de teclado Win32 y servidor Relay.
    pub fn new(cc: &eframe::CreationContext<'_>, rt_handle: tokio::runtime::Handle) -> Self {
        apply_rustdesk_theme(&cc.egui_ctx);
        let hosts = load_hosts();
        let settings = load_settings();
        let relay_url_input = settings.relay_url.clone();
        let host_panel = HostPanelState::new(&rt_handle, settings.normalized_relay_url());
        let tray = TrayController::new(cc.egui_ctx.clone());
        let updater = UpdaterHandle::new(rt_handle.clone(), cc.egui_ctx.clone());
        let kb_hook = KeyboardHookGuard::new();
        let presence = PresenceTracker::new(rt_handle.clone());
        let access_panel = AccessPanelState::new(
            rt_handle.clone(),
            settings.normalized_relay_url().as_deref(),
            &settings.access_key,
            &cc.egui_ctx,
        );

        Self {
            rt_handle,
            host_panel,
            hosts,
            settings,
            tray,
            updater,
            kb_hook,
            presence,
            access_panel,
            thumbnails: HashMap::new(),
            tabs: Vec::new(),
            active_session_tab: None,
            next_tab_id: 1,
            hidden_to_tray: false,
            restored_at: Instant::now() - Duration::from_secs(5),
            active_nav: NavSection::Equipos,
            view_mode: HostViewMode::Grid,
            quick_address: String::new(),
            active_tab: HostTab::Recent,
            search_query: String::new(),
            codec_input: CodecKind::Jpeg,
            quality_input: 72,
            fps_input: 30,
            ui_notice: None,
            last_attempt: None,
            password_prompt: None,
            host_editor: None,
            relay_url_input,
            relay_modal_msg: None,
            stream_scale: 100,
            quality_preset: QualityPreset::Balanced,
            show_remote_cursor: true,
            keyboard_grab_enabled: true,
            keyboard_mode: KeyboardMode::default(),
            invert_wheel: false,
            swap_mouse_buttons: false,
            auto_clipboard: true,
            audio_enabled: true,
            audio_volume: 100,
        }
    }

    fn sync_thumbnails(&mut self, ctx: &egui::Context) {
        for host in &self.hosts {
            let norm = normalize_address(&host.address);
            if self.thumbnails.contains_key(&norm) {
                continue;
            }
            if let Some(img) = load_host_thumbnail(&norm) {
                let tex = ctx.load_texture(
                    format!("thumb-{norm}"),
                    img,
                    egui::TextureOptions::LINEAR,
                );
                self.thumbnails.insert(norm, tex);
            }
        }
    }

    fn refresh_thumbnail(&mut self, norm_addr: &str, ctx: &egui::Context) {
        if let Some(img) = load_host_thumbnail(norm_addr) {
            let tex = ctx.load_texture(
                format!("thumb-{norm_addr}"),
                img,
                egui::TextureOptions::LINEAR,
            );
            self.thumbnails.insert(norm_addr.to_string(), tex);
        }
    }

    fn release_all_tabs_modifiers(&mut self) {
        for tab in &mut self.tabs {
            tab.release_remote_modifiers();
        }
    }

    fn connect_direct_address(&mut self, raw_address: &str, ctx: &egui::Context) {
        let trimmed = raw_address.trim();
        if trimmed.is_empty() {
            self.ui_notice = Some("Escribe el ID de 9 dígitos o la IP local del equipo destino.".into());
            return;
        }
        let normalized = normalize_address(trimmed);
        if let Some(idx) = self.hosts.iter().position(|h| h.address == normalized) {
            self.connect_direct_host(idx, ctx);
            return;
        }
        let attempt = PasswordPrompt {
            title: display_address(&normalized),
            address: normalized,
            password: String::new(),
            expected_fp: None,
            codec: self.codec_input,
            quality: self.quality_input,
            fps: self.fps_input,
            just_opened: true,
            retry_tab_id: None,
        };
        self.launch_connection(attempt, ctx);
    }

    fn connect_direct_host(&mut self, idx: usize, ctx: &egui::Context) {
        let Some(host) = self.hosts.get(idx) else {
            return;
        };
        self.codec_input = host.codec;
        self.quality_input = host.quality;
        self.fps_input = host.fps;
        let attempt = PasswordPrompt {
            title: host.name.clone(),
            address: host.address.clone(),
            password: String::new(),
            expected_fp: host.fingerprint_sha256.clone(),
            codec: host.codec,
            quality: host.quality,
            fps: host.fps,
            just_opened: true,
            retry_tab_id: None,
        };
        self.launch_connection(attempt, ctx);
    }

    fn launch_connection(&mut self, prompt: PasswordPrompt, ctx: &egui::Context) {
        if parse_numeric_id(&prompt.address).is_some() && self.access_panel.blocks_remote_control() {
            self.active_session_tab = None;
            self.active_nav = NavSection::Roles;
            self.access_panel.sync_for_view(
                self.settings.normalized_relay_url().as_deref(),
                &self.settings.access_key,
                Some(
                    "Necesitas una clave Senior o Junior activa para controlar otros equipos."
                        .into(),
                ),
                ctx,
            );
            return;
        }
        self.ui_notice = None;
        self.last_attempt = Some(prompt.clone());
        self.release_all_tabs_modifiers();
        self.kb_hook.set_capture(false, None);

        if let Some(tab_id) = prompt.retry_tab_id {
            if let Some(pos) = self.tabs.iter().position(|t| t.id == tab_id) {
                self.tabs[pos].reconnect_with_password(
                    prompt.password,
                    self.settings.normalized_relay_url(),
                    self.settings.trimmed_access_key(),
                    ctx,
                );
                self.active_session_tab = Some(pos);
                return;
            }
        }

        let norm = normalize_address(&prompt.address);
        if let Some(existing_idx) = self
            .tabs
            .iter()
            .position(|t| normalize_address(&t.target_address) == norm)
        {
            self.active_session_tab = Some(existing_idx);
            return;
        }

        let tab_id = self.next_tab_id;
        self.next_tab_id += 1;
        let tab = RemoteSessionTab::launch(
            TabLaunchParams {
                id: tab_id,
                title: prompt.title,
                address: prompt.address,
                password: prompt.password,
                expected_fp: prompt.expected_fp,
                relay_url: self.settings.normalized_relay_url(),
                access_key: self.settings.trimmed_access_key(),
                codec: prompt.codec,
                quality: prompt.quality,
                fps: prompt.fps,
                stream_scale: self.stream_scale,
                quality_preset: self.quality_preset,
                show_remote_cursor: self.show_remote_cursor,
                keyboard_grab_enabled: self.keyboard_grab_enabled,
                keyboard_mode: self.keyboard_mode,
                invert_wheel: self.invert_wheel,
                swap_mouse_buttons: self.swap_mouse_buttons,
                auto_clipboard: self.auto_clipboard,
                audio_enabled: self.audio_enabled,
                audio_volume: self.audio_volume,
            },
            &self.rt_handle,
            ctx,
        );
        self.tabs.push(tab);
        self.active_session_tab = Some(self.tabs.len() - 1);
    }

    fn close_tab(&mut self, idx: usize, ctx: &egui::Context) {
        if idx >= self.tabs.len() {
            return;
        }
        self.kb_hook.set_capture(false, None);
        let mut removed = self.tabs.remove(idx);
        if let Some(addr) = removed.close_and_save(ctx) {
            self.refresh_thumbnail(&addr, ctx);
        }
        if self.tabs.is_empty() {
            self.active_session_tab = None;
        } else if let Some(active) = self.active_session_tab {
            if active == idx {
                self.active_session_tab = if idx > 0 { Some(idx - 1) } else { Some(0) };
            } else if active > idx {
                self.active_session_tab = Some(active - 1);
            }
        }
    }

    fn handle_card_action(&mut self, act: CardAction, ctx: &egui::Context) {
        match act {
            CardAction::Connect(idx) => self.connect_direct_host(idx, ctx),
            CardAction::ToggleFavorite(idx) => {
                if let Some(h) = self.hosts.get_mut(idx) {
                    h.favorite = !h.favorite;
                    let _ = save_hosts(&self.hosts);
                }
            }
            CardAction::Edit(idx) => {
                if let Some(h) = self.hosts.get(idx) {
                    self.host_editor = Some(HostEditor {
                        editing_idx: Some(idx),
                        name: h.name.clone(),
                        address: display_address(&h.address),
                        color_idx: h.color_idx,
                    });
                }
            }
            CardAction::Delete(idx) => {
                if idx < self.hosts.len() {
                    self.hosts.remove(idx);
                    let _ = save_hosts(&self.hosts);
                }
            }
        }
    }

    /// Habilita redimensionamiento nativo por los 8 bordes en ventana *frameless* (cuando no está maximizada).
    fn handle_frameless_resize(&self, ctx: &egui::Context) {
        let is_max_or_full = ctx.input(|i| {
            i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)
        });
        if is_max_or_full {
            return;
        }
        let rect = ctx.screen_rect();
        let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
            return;
        };
        let border = 5.0_f32;
        let left = pos.x <= rect.min.x + border;
        let right = pos.x >= rect.max.x - border;
        let top = pos.y <= rect.min.y + border;
        let bottom = pos.y >= rect.max.y - border;

        let dir = match (left, right, top, bottom) {
            (true, false, true, false) => Some((egui::ResizeDirection::NorthWest, egui::CursorIcon::ResizeNwSe)),
            (false, true, true, false) => Some((egui::ResizeDirection::NorthEast, egui::CursorIcon::ResizeNeSw)),
            (true, false, false, true) => Some((egui::ResizeDirection::SouthWest, egui::CursorIcon::ResizeNeSw)),
            (false, true, false, true) => Some((egui::ResizeDirection::SouthEast, egui::CursorIcon::ResizeNwSe)),
            (true, false, false, false) => Some((egui::ResizeDirection::West, egui::CursorIcon::ResizeHorizontal)),
            (false, true, false, false) => Some((egui::ResizeDirection::East, egui::CursorIcon::ResizeHorizontal)),
            (false, false, true, false) => Some((egui::ResizeDirection::North, egui::CursorIcon::ResizeVertical)),
            (false, false, false, true) => Some((egui::ResizeDirection::South, egui::CursorIcon::ResizeVertical)),
            _ => None,
        };

        if let Some((resize_dir, icon)) = dir {
            ctx.set_cursor_icon(icon);
            if ctx.input(|i| i.pointer.primary_pressed()) {
                ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(resize_dir));
            }
        }
    }

    /// Renderiza la barra superior *frameless* Obsidian Craft 2.0 con logo, pestañas, rol y botones de ventana.
    fn render_titlebar(&mut self, ctx: &egui::Context, show_tabs_and_role: bool) {
        if let Some(active) = self.active_session_tab {
            if self.tabs.get(active).is_some_and(|t| t.fullscreen) {
                return;
            }
        }

        let is_maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let mut next_active = self.active_session_tab;
        let mut close_idx: Option<usize> = None;
        let mut jump_to_roles = false;
        let mut want_close_app = false;

        egui::TopBottomPanel::top("frameless_titlebar")
            .exact_height(40.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_TITLEBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(12.0, 5.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;

                    // Logotipo + marca RandyDesk
                    let (logo_r, _) =
                        ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
                    draw_logo_mark(ui.painter(), logo_r.center(), 18.0);
                    ui.label(
                        egui::RichText::new("RandyDesk")
                            .size(13.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );

                    if show_tabs_and_role {
                        ui.add_space(6.0);
                        let lobby_active = self.active_session_tab.is_none();
                        let lobby_btn = egui::Button::new(
                            egui::RichText::new("Inicio").size(11.5).strong().color(
                                if lobby_active {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_SECONDARY
                                },
                            ),
                        )
                        .fill(if lobby_active {
                            BG_SURFACE_ELEVATED
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(Stroke::new(
                            1.0_f32,
                            if lobby_active {
                                BORDER_HOVER
                            } else {
                                Color32::TRANSPARENT
                            },
                        ))
                        .rounding(Rounding::same(7.0))
                        .min_size(Vec2::new(56.0, 26.0));
                        if ui.add(lobby_btn).clicked() {
                            next_active = None;
                        }

                        for (idx, tab) in self.tabs.iter().enumerate() {
                            let selected = self.active_session_tab == Some(idx);
                            egui::Frame::none()
                                .fill(if selected {
                                    BG_SURFACE_ELEVATED
                                } else {
                                    BG_CARD
                                })
                                .stroke(Stroke::new(
                                    1.0_f32,
                                    if selected { ACCENT_BLUE } else { BORDER_SUBTLE },
                                ))
                                .rounding(Rounding::same(7.0))
                                .inner_margin(egui::Margin::symmetric(8.0, 3.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let (dot_r, _) = ui.allocate_exact_size(
                                            Vec2::splat(8.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(
                                            dot_r.center(),
                                            3.4,
                                            tab.tab_dot_color(),
                                        );
                                        let short_title = if tab.title.chars().count() > 16 {
                                            let head: String =
                                                tab.title.chars().take(15).collect();
                                            format!("{head}...")
                                        } else {
                                            tab.title.clone()
                                        };
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    egui::RichText::new(short_title)
                                                        .size(11.5)
                                                        .color(if selected {
                                                            TEXT_PRIMARY
                                                        } else {
                                                            TEXT_SECONDARY
                                                        }),
                                                )
                                                .frame(false),
                                            )
                                            .clicked()
                                        {
                                            next_active = Some(idx);
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    egui::RichText::new("x")
                                                        .size(11.0)
                                                        .color(TEXT_MUTED),
                                                )
                                                .frame(false),
                                            )
                                            .on_hover_text("Cerrar sesión")
                                            .clicked()
                                        {
                                            close_idx = Some(idx);
                                        }
                                    });
                                });
                        }
                    }

                    // Zona arrastrable central (drag + doble clic maximizar)
                    let controls_reserve = if show_tabs_and_role { 196.0 } else { 108.0 };
                    let drag_w = (ui.available_width() - controls_reserve).max(24.0);
                    let (_drag_rect, drag_resp) = ui.allocate_exact_size(
                        Vec2::new(drag_w, 28.0),
                        egui::Sense::click_and_drag(),
                    );
                    if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                        ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                    }
                    if drag_resp.double_clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                    }

                    // Derecha: controles de ventana + pill de rol
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;

                        // Botón Cerrar
                        let (close_r, close_resp) = ui.allocate_exact_size(
                            Vec2::new(30.0, 26.0),
                            egui::Sense::click(),
                        );
                        ui.painter().rect_filled(
                            close_r,
                            Rounding::same(6.0),
                            if close_resp.hovered() {
                                Color32::from_rgb(0xC9, 0x2A, 0x36)
                            } else {
                                PILL_RED_BG.gamma_multiply(0.55)
                            },
                        );
                        draw_window_control_icon(
                            ui.painter(),
                            close_r.center(),
                            WinBtnKind::Close,
                            if close_resp.hovered() {
                                Color32::WHITE
                            } else {
                                TEXT_SECONDARY
                            },
                        );
                        if close_resp.on_hover_text("Cerrar RandyDesk").clicked() {
                            want_close_app = true;
                        }

                        // Botón Maximizar / Restaurar
                        let (max_r, max_resp) = ui.allocate_exact_size(
                            Vec2::new(30.0, 26.0),
                            egui::Sense::click(),
                        );
                        if max_resp.hovered() {
                            ui.painter()
                                .rect_filled(max_r, Rounding::same(6.0), BG_SURFACE_ELEVATED);
                        }
                        draw_window_control_icon(
                            ui.painter(),
                            max_r.center(),
                            if is_maximized {
                                WinBtnKind::Restore
                            } else {
                                WinBtnKind::Maximize
                            },
                            if max_resp.hovered() {
                                TEXT_PRIMARY
                            } else {
                                TEXT_SECONDARY
                            },
                        );
                        if max_resp
                            .on_hover_text(if is_maximized { "Restaurar" } else { "Maximizar" })
                            .clicked()
                        {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!is_maximized));
                        }

                        // Botón Minimizar (a bandeja)
                        let (min_r, min_resp) = ui.allocate_exact_size(
                            Vec2::new(30.0, 26.0),
                            egui::Sense::click(),
                        );
                        if min_resp.hovered() {
                            ui.painter()
                                .rect_filled(min_r, Rounding::same(6.0), BG_SURFACE_ELEVATED);
                        }
                        draw_window_control_icon(
                            ui.painter(),
                            min_r.center(),
                            WinBtnKind::Minimize,
                            if min_resp.hovered() {
                                TEXT_PRIMARY
                            } else {
                                TEXT_SECONDARY
                            },
                        );
                        if min_resp.on_hover_text("Minimizar").clicked() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                        }

                        if show_tabs_and_role {
                            ui.add_space(6.0);
                            let (badge_txt, bg, bd, fg, dot) =
                                self.access_panel.role_badge_spec();
                            let pill_resp = egui::Frame::none()
                                .fill(bg)
                                .stroke(Stroke::new(1.0_f32, bd))
                                .rounding(Rounding::same(99.0))
                                .inner_margin(egui::Margin::symmetric(9.0, 3.0))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 5.0;
                                        let (dr, _) = ui.allocate_exact_size(
                                            Vec2::splat(7.0),
                                            egui::Sense::hover(),
                                        );
                                        ui.painter().circle_filled(dr.center(), 3.0, dot);
                                        ui.label(
                                            egui::RichText::new(badge_txt)
                                                .size(10.0)
                                                .strong()
                                                .color(fg),
                                        );
                                    });
                                })
                                .response
                                .interact(egui::Sense::click());
                            if pill_resp
                                .on_hover_text("Abrir Roles y Control de Acceso")
                                .clicked()
                            {
                                jump_to_roles = true;
                            }
                        }
                    });
                });
            });

        if want_close_app {
            self.kb_hook.set_capture(false, None);
            for mut tab in self.tabs.drain(..) {
                let _ = tab.close_and_save(ctx);
            }
            self.host_panel.shutdown_on_exit();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if jump_to_roles {
            self.release_all_tabs_modifiers();
            self.kb_hook.set_capture(false, None);
            self.active_session_tab = None;
            self.active_nav = NavSection::Roles;
            self.access_panel.sync_for_view(
                self.settings.normalized_relay_url().as_deref(),
                &self.settings.access_key,
                None,
                ctx,
            );
            return;
        }
        if next_active != self.active_session_tab {
            self.release_all_tabs_modifiers();
            self.kb_hook.set_capture(false, None);
            self.active_session_tab = next_active;
        }
        if let Some(idx) = close_idx {
            self.close_tab(idx, ctx);
        }
    }

    fn apply_access_action(&mut self, action: AccessModalAction, ctx: &egui::Context) {
        match action {
            AccessModalAction::None => {}
            AccessModalAction::SaveAccessKey(new_key) => {
                self.settings.access_key = new_key;
                let _ = save_settings(&self.settings);
                self.access_panel.refresh_me(
                    self.settings.normalized_relay_url().as_deref(),
                    self.settings.trimmed_access_key(),
                    ctx,
                );
            }
            AccessModalAction::ClearAccessKey => {
                self.settings.access_key.clear();
                let _ = save_settings(&self.settings);
                self.access_panel.refresh_me(
                    self.settings.normalized_relay_url().as_deref(),
                    None,
                    ctx,
                );
            }
        }
    }
}

impl eframe::App for RandyDeskApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if self.updater.take_exit_requested() {
            self.kb_hook.set_capture(false, None);
            for mut tab in self.tabs.drain(..) {
                let _ = tab.close_and_save(ctx);
            }
            self.host_panel.shutdown_on_exit();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        // 1. Gestión de minimizar / restaurar desde la bandeja del sistema
        if let Some(tray) = self.tray.as_ref() {
            if tray.take_restore_requested() {
                self.hidden_to_tray = false;
                self.restored_at = Instant::now();
                if let Some(active) = self.active_session_tab {
                    if let Some(tab) = self.tabs.get(active) {
                        tab.net.send_cmd(NetCommand::RequestKeyframe);
                    }
                }
            } else if !self.hidden_to_tray {
                tray.cache_main_hwnd();
                if self.restored_at.elapsed() >= Duration::from_millis(450)
                    && tray.is_window_minimized()
                    && tray.hide_to_tray()
                {
                    self.hidden_to_tray = true;
                    self.release_all_tabs_modifiers();
                    self.kb_hook.set_capture(false, None);
                }
            }
        }

        // 1b. Bloqueo obligatorio de actualización (al abrir o apenas se publique nueva Release)
        if let Some(info) = self.updater.mandatory_release() {
            self.release_all_tabs_modifiers();
            self.kb_hook.set_capture(false, None);
            self.host_panel.stop_host();
            if !self.tabs.is_empty() {
                for mut tab in self.tabs.drain(..) {
                    let _ = tab.close_and_save(ctx);
                }
                self.active_session_tab = None;
            }
            if !self.hidden_to_tray {
                self.handle_frameless_resize(ctx);
                self.render_titlebar(ctx, false);
                self.render_mandatory_update_screen(ctx, &info);
            }
            return;
        }

        if self.updater.is_initial_check_pending() {
            if !self.hidden_to_tray {
                self.handle_frameless_resize(ctx);
                self.render_titlebar(ctx, false);
                self.render_checking_update_screen(ctx);
            }
            ctx.request_repaint_after(Duration::from_millis(120));
            return;
        }

        // 2. Presencia online y miniaturas cuando estamos en Lobby (o periodicamente)
        let addresses: Vec<String> = self.hosts.iter().map(|h| h.address.clone()).collect();
        self.presence.maybe_refresh(
            self.settings.normalized_relay_url().as_deref(),
            self.settings.trimmed_access_key().as_deref(),
            &addresses,
            ctx,
        );
        self.sync_thumbnails(ctx);

        // 3. Sondeo de todas las pestañas abiertas
        let active_idx = self.active_session_tab;
        let mut snapshots: Vec<TabPollSnapshot> = Vec::with_capacity(self.tabs.len());
        let mut refreshed_thumbs: Vec<String> = Vec::new();
        let mut recent_updates: Vec<(usize, String, Option<String>)> = Vec::new();
        let mut auth_tab: Option<usize> = None;

        for (idx, tab) in self.tabs.iter_mut().enumerate() {
            let is_active = active_idx == Some(idx);
            let snap = tab.poll(ctx, is_active, self.hidden_to_tray);
            if let Some(addr) = &snap.thumb_updated_addr {
                refreshed_thumbs.push(addr.clone());
            }
            if let Some((host_name, fp)) = &snap.need_recent_upsert {
                recent_updates.push((idx, host_name.clone(), fp.clone()));
            }
            if snap.auth_prompt_needed && auth_tab.is_none() {
                auth_tab = Some(idx);
            }
            snapshots.push(snap);
        }

        for addr in refreshed_thumbs {
            self.refresh_thumbnail(&addr, ctx);
        }
        if !recent_updates.is_empty() {
            for (idx, host_name, fp) in recent_updates {
                let tab = &self.tabs[idx];
                upsert_recent(
                    &mut self.hosts,
                    &tab.target_address,
                    &host_name,
                    fp.as_deref(),
                    tab.codec_input,
                    tab.quality_input,
                    tab.fps_input,
                );
            }
            let _ = save_hosts(&self.hosts);
        }
        if let Some(idx) = auth_tab {
            let tab = &self.tabs[idx];
            self.password_prompt = Some(PasswordPrompt {
                title: tab.title.clone(),
                address: tab.target_address.clone(),
                password: String::new(),
                expected_fp: tab.expected_fp.clone(),
                codec: tab.codec_input,
                quality: tab.quality_input,
                fps: tab.fps_input,
                just_opened: true,
                retry_tab_id: Some(tab.id),
            });
            self.active_session_tab = Some(idx);
        }

        if self.hidden_to_tray {
            self.release_all_tabs_modifiers();
            self.kb_hook.set_capture(false, None);
            return;
        }

        // 4. Redimensionamiento frameless + barra superior integrada (logo, pestañas, rol, controles)
        self.handle_frameless_resize(ctx);
        self.render_titlebar(ctx, true);

        // 5. Renderizado de vista activa (Lobby o Pestaña remota)
        if let Some(active) = self.active_session_tab {
            if active < self.tabs.len() {
                let snap = &snapshots[active];
                let outcome = self.tabs[active].render_active(
                    ctx,
                    &self.rt_handle,
                    &mut self.kb_hook,
                    self.tray.as_ref(),
                    self.hidden_to_tray,
                    snap,
                );
                match outcome {
                    SessionTabOutcome::None => {}
                    SessionTabOutcome::CloseTab => self.close_tab(active, ctx),
                    SessionTabOutcome::Reconnect => {
                        let relay_url = self.settings.normalized_relay_url();
                        let access_key = self.settings.trimmed_access_key();
                        self.tabs[active].reconnect_with_password(
                            String::new(),
                            relay_url,
                            access_key,
                            ctx,
                        );
                    }
                    SessionTabOutcome::ReconnectWithPrompt => {
                        let tab = &self.tabs[active];
                        self.password_prompt = Some(PasswordPrompt {
                            title: tab.title.clone(),
                            address: tab.target_address.clone(),
                            password: String::new(),
                            expected_fp: tab.expected_fp.clone(),
                            codec: tab.codec_input,
                            quality: tab.quality_input,
                            fps: tab.fps_input,
                            just_opened: true,
                            retry_tab_id: Some(tab.id),
                        });
                    }
                }
                self.render_modals(ctx);
                return;
            } else {
                self.active_session_tab = None;
            }
        }

        self.kb_hook.set_capture(false, None);
        self.render_lobby(ctx);
        self.render_modals(ctx);
    }
}

impl Drop for RandyDeskApp {
    fn drop(&mut self) {
        self.kb_hook.set_capture(false, None);
        for mut tab in self.tabs.drain(..) {
            let _ = tab.save_thumbnail_now();
            tab.net.disconnect();
        }
        self.host_panel.shutdown_on_exit();
    }
}

impl RandyDeskApp {
    fn render_checking_update_screen(&self, ctx: &egui::Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG_MAIN))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    let top_pad = ((ui.available_height() - 180.0) * 0.45).max(32.0);
                    ui.add_space(top_pad);
                    egui::Frame::none()
                        .fill(BG_CARD)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .rounding(Rounding::same(14.0))
                        .inner_margin(egui::Margin::symmetric(32.0, 26.0))
                        .show(ui, |ui| {
                            ui.set_max_width(400.0);
                            ui.vertical_centered(|ui| {
                                ui.add(egui::Spinner::new().size(28.0).color(ACCENT_BLUE));
                                ui.add_space(12.0);
                                ui.label(
                                    egui::RichText::new("Verificando versión de RandyDesk...")
                                        .size(16.0)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Versión instalada: v{}",
                                        env!("CARGO_PKG_VERSION")
                                    ))
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                                );
                            });
                        });
                });
            });
    }

    fn render_mandatory_update_screen(&mut self, ctx: &egui::Context, info: &ReleaseInfo) {
        let mut exit_now = false;
        let state = self.updater.state();

        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(BG_MAIN))
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    let top_pad = ((ui.available_height() - 290.0) * 0.42).max(28.0);
                    ui.add_space(top_pad);
                    egui::Frame::none()
                        .fill(BG_CARD)
                        .stroke(Stroke::new(1.0_f32, ACCENT_BLUE))
                        .rounding(Rounding::same(14.0))
                        .inner_margin(egui::Margin::symmetric(34.0, 28.0))
                        .show(ui, |ui| {
                            ui.set_max_width(460.0);
                            ui.vertical_centered(|ui| {
                                egui::Frame::none()
                                    .fill(BG_SURFACE_ELEVATED)
                                    .stroke(Stroke::new(1.0_f32, ACCENT_BLUE))
                                    .rounding(Rounding::same(99.0))
                                    .inner_margin(egui::Margin::symmetric(12.0, 4.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new("ACTUALIZACIÓN OBLIGATORIA")
                                                .size(10.5)
                                                .strong()
                                                .color(ACCENT_BLUE),
                                        );
                                    });

                                ui.add_space(14.0);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "RandyDesk v{} está disponible",
                                        info.version
                                    ))
                                    .size(21.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                                );
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "Tu versión actual (v{}) está desactualizada. Debes actualizar antes de continuar usando RandyDesk.",
                                        env!("CARGO_PKG_VERSION")
                                    ))
                                    .size(13.0)
                                    .color(TEXT_SECONDARY),
                                );
                                ui.add_space(20.0);

                                match &state {
                                    UpdateState::Downloading { percent, .. } => {
                                        let frac = (*percent as f32 / 100.0).clamp(0.0, 1.0);
                                        ui.add(
                                            egui::ProgressBar::new(frac)
                                                .desired_width(360.0)
                                                .desired_height(10.0)
                                                .fill(ACCENT_BLUE),
                                        );
                                        ui.add_space(8.0);
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "Descargando v{}... {}%",
                                                info.version, percent
                                            ))
                                            .size(12.5)
                                            .color(TEXT_SECONDARY),
                                        );
                                    }
                                    UpdateState::Applying { .. } => {
                                        ui.add(egui::Spinner::new().size(22.0).color(ACCENT_TEAL));
                                        ui.add_space(8.0);
                                        ui.label(
                                            egui::RichText::new(
                                                "Instalando actualización y reiniciando RandyDesk...",
                                            )
                                            .size(12.5)
                                            .strong()
                                            .color(ACCENT_TEAL),
                                        );
                                    }
                                    UpdateState::Error(err) => {
                                        ui.label(
                                            egui::RichText::new(format!("Error al actualizar: {err}"))
                                                .size(12.0)
                                                .color(STATUS_ORANGE),
                                        );
                                        ui.add_space(12.0);
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    egui::RichText::new(format!(
                                                        "Reintentar actualización a v{}",
                                                        info.version
                                                    ))
                                                    .size(13.5)
                                                    .strong()
                                                    .color(Color32::WHITE),
                                                )
                                                .fill(ACCENT_BLUE)
                                                .rounding(Rounding::same(8.0))
                                                .min_size(Vec2::new(260.0, 38.0)),
                                            )
                                            .clicked()
                                        {
                                            self.updater.download_and_apply(
                                                info.clone(),
                                                self.host_panel.is_service_installed(),
                                            );
                                        }
                                    }
                                    _ => {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    egui::RichText::new(format!(
                                                        "Actualizar ahora a v{}",
                                                        info.version
                                                    ))
                                                    .size(14.0)
                                                    .strong()
                                                    .color(Color32::WHITE),
                                                )
                                                .fill(ACCENT_BLUE)
                                                .rounding(Rounding::same(8.0))
                                                .min_size(Vec2::new(260.0, 40.0)),
                                            )
                                            .clicked()
                                        {
                                            self.updater.download_and_apply(
                                                info.clone(),
                                                self.host_panel.is_service_installed(),
                                            );
                                        }
                                    }
                                }

                                ui.add_space(14.0);
                                if !matches!(
                                    state,
                                    UpdateState::Downloading { .. } | UpdateState::Applying { .. }
                                ) && ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("Salir")
                                                .size(12.0)
                                                .color(TEXT_MUTED),
                                        )
                                        .fill(BG_SURFACE_ELEVATED)
                                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                        .rounding(Rounding::same(6.0))
                                        .min_size(Vec2::new(96.0, 28.0)),
                                    )
                                    .clicked()
                                {
                                    exit_now = true;
                                }
                            });
                        });
                });
            });

        if exit_now {
            self.host_panel.shutdown_on_exit();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn render_lobby(&mut self, ctx: &egui::Context) {
        let mut switched_to_roles = false;

        egui::SidePanel::left("este_equipo_panel")
            .resizable(false)
            .exact_width(264.0)
            .frame(
                egui::Frame::none()
                    .fill(BG_SIDEBAR)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(14.0, 14.0)),
            )
            .show(ctx, |ui| {
                // 1. Tarjeta fija compacta "ESTE EQUIPO"
                self.host_panel.render_compact_host_card(ui, &self.rt_handle);

                ui.add_space(16.0);
                ui.label(
                    egui::RichText::new("NAVEGACIÓN")
                        .size(10.0)
                        .strong()
                        .color(TEXT_MUTED),
                );
                ui.add_space(6.0);

                // 2. Menú de navegación integrada (Equipos · Roles y Accesos · Ajustes)
                let (role_txt, role_bg, role_bd, role_fg, _) = self.access_panel.role_badge_spec();
                let nav_items = [
                    (NavSection::Equipos, "Equipos", false),
                    (NavSection::Roles, "Roles y Accesos", true),
                    (NavSection::Ajustes, "Ajustes", false),
                ];
                for (section, label, show_role_pill) in nav_items {
                    let active = self.active_nav == section;
                    let fill = if active {
                        Color32::from_rgb(0x18, 0x22, 0x35)
                    } else {
                        Color32::TRANSPARENT
                    };
                    let stroke = if active {
                        Stroke::new(1.0_f32, PILL_BLUE_BORDER)
                    } else {
                        Stroke::NONE
                    };
                    let resp = egui::Frame::none()
                        .fill(fill)
                        .stroke(stroke)
                        .rounding(Rounding::same(8.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 10.0;
                                let (ic_r, _) = ui.allocate_exact_size(
                                    Vec2::splat(16.0),
                                    egui::Sense::hover(),
                                );
                                let ic_col = if active {
                                    Color32::from_rgb(0x79, 0xB8, 0xFF)
                                } else {
                                    TEXT_SECONDARY
                                };
                                match section {
                                    NavSection::Equipos => {
                                        draw_monitor_icon(ui.painter(), ic_r.center(), 15.0, ic_col)
                                    }
                                    NavSection::Roles => {
                                        draw_shield_icon(ui.painter(), ic_r.center(), 15.0, ic_col)
                                    }
                                    NavSection::Ajustes => {
                                        draw_sliders_icon(ui.painter(), ic_r.center(), 15.0, ic_col)
                                    }
                                }
                                ui.label(
                                    egui::RichText::new(label)
                                        .size(13.0)
                                        .strong()
                                        .color(if active { TEXT_PRIMARY } else { TEXT_SECONDARY }),
                                );
                                if show_role_pill {
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            egui::Frame::none()
                                                .fill(role_bg)
                                                .stroke(Stroke::new(1.0_f32, role_bd))
                                                .rounding(Rounding::same(99.0))
                                                .inner_margin(egui::Margin::symmetric(7.0, 1.5))
                                                .show(ui, |ui| {
                                                    ui.label(
                                                        egui::RichText::new(role_txt)
                                                            .size(9.0)
                                                            .strong()
                                                            .color(role_fg),
                                                    );
                                                });
                                        },
                                    );
                                }
                            });
                        })
                        .response
                        .interact(egui::Sense::click());

                    if resp.clicked() {
                        self.active_nav = section;
                        if section == NavSection::Roles {
                            switched_to_roles = true;
                        } else if section == NavSection::Ajustes {
                            self.relay_url_input = self.settings.relay_url.clone();
                        }
                    }
                    ui.add_space(4.0);
                }

                // 3. Pie del sidebar: versión, estado de actualización y cifrado E2E
                ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(format!("RandyDesk v{}", env!("CARGO_PKG_VERSION")))
                                .size(11.0)
                                .color(TEXT_MUTED),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            match self.updater.state() {
                                UpdateState::Idle => {
                                    if ui
                                        .link(
                                            egui::RichText::new("Buscar")
                                                .size(11.0)
                                                .color(ACCENT_BLUE),
                                        )
                                        .clicked()
                                    {
                                        self.updater.check_now(false);
                                    }
                                }
                                UpdateState::Checking => {
                                    ui.label(
                                        egui::RichText::new("Buscando...")
                                            .size(11.0)
                                            .color(TEXT_MUTED),
                                    );
                                }
                                UpdateState::UpToDate => {
                                    if ui
                                        .link(
                                            egui::RichText::new("Al día")
                                                .size(11.0)
                                                .strong()
                                                .color(ACCENT_TEAL),
                                        )
                                        .on_hover_text("Clic para comprobar de nuevo")
                                        .clicked()
                                    {
                                        self.updater.check_now(false);
                                    }
                                }
                                UpdateState::Available(info) => {
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new(format!("v{}", info.version))
                                                    .size(10.5)
                                                    .strong()
                                                    .color(Color32::WHITE),
                                            )
                                            .fill(ACCENT_TEAL_SOLID)
                                            .rounding(Rounding::same(5.0)),
                                        )
                                        .clicked()
                                    {
                                        self.updater.download_and_apply(
                                            info,
                                            self.host_panel.is_service_installed(),
                                        );
                                    }
                                }
                                UpdateState::Downloading { percent, .. } => {
                                    ui.label(
                                        egui::RichText::new(format!("{percent}%"))
                                            .size(11.0)
                                            .color(ACCENT_TEAL),
                                    );
                                }
                                UpdateState::Applying { .. } => {
                                    ui.label(
                                        egui::RichText::new("Aplicando...")
                                            .size(11.0)
                                            .color(ACCENT_TEAL),
                                    );
                                }
                                UpdateState::Error(msg) => {
                                    if ui
                                        .link(
                                            egui::RichText::new("Reintentar")
                                                .size(11.0)
                                                .color(STATUS_ORANGE),
                                        )
                                        .on_hover_text(msg)
                                        .clicked()
                                    {
                                        self.updater.check_now(false);
                                    }
                                }
                            }
                        });
                    });

                    ui.add_space(6.0);
                    ui.separator();
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        let (lk_r, _) =
                            ui.allocate_exact_size(Vec2::splat(13.0), egui::Sense::hover());
                        draw_lock_icon(ui.painter(), lk_r.center(), ACCENT_TEAL);
                        ui.label(
                            egui::RichText::new("Cifrado E2E · X25519")
                                .size(10.5)
                                .color(TEXT_MUTED),
                        );
                    });
                });
            });

        if switched_to_roles {
            self.access_panel.sync_for_view(
                self.settings.normalized_relay_url().as_deref(),
                &self.settings.access_key,
                None,
                ctx,
            );
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(BG_MAIN)
                    .inner_margin(egui::Margin::symmetric(24.0, 20.0)),
            )
            .show(ctx, |ui| {
                let content_w = ui.available_width().min(1180.0);
                ui.set_max_width(content_w);

                match self.active_nav {
                    NavSection::Equipos => self.render_equipos_view(ui, ctx),
                    NavSection::Roles => {
                        let relay_url = self.settings.normalized_relay_url();
                        let act = self.access_panel.render_embedded(
                            ui,
                            ctx,
                            relay_url.as_deref(),
                            &self.settings.access_key,
                        );
                        self.apply_access_action(act, ctx);
                    }
                    NavSection::Ajustes => self.render_ajustes_view(ui, ctx),
                }
            });
    }

    fn render_equipos_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        // 1. Command Bar de conexión rápida estilo Linear / Obsidian Craft 2.0
        egui::Frame::none()
            .fill(BG_CARD)
            .stroke(Stroke::new(1.0_f32, BORDER_HOVER))
            .rounding(Rounding::same(11.0))
            .inner_margin(egui::Margin::symmetric(12.0, 9.0))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let mut pressed_enter = false;
                let mut connect_clicked = false;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let (ic_r, _) =
                        ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
                    draw_monitor_icon(ui.painter(), ic_r.center(), 17.0, ACCENT_BLUE);

                    let right_reserve = 282.0_f32;
                    let input_w = (ui.available_width() - right_reserve).max(180.0);
                    let input_resp = styled_text_input(
                        ui,
                        &mut self.quick_address,
                        "Conectar rápido: escribe un ID de 9 dígitos o IP local...",
                        input_w,
                        36.0,
                        13.0,
                    );
                    pressed_enter = input_resp.lost_focus()
                        && ui.input(|i| i.key_pressed(egui::Key::Enter));

                    connect_clicked = ui
                        .add_sized(
                            [98.0, 36.0],
                            egui::Button::new(
                                egui::RichText::new("Conectar")
                                    .size(12.5)
                                    .color(Color32::WHITE)
                                    .strong(),
                            )
                            .fill(ACCENT_BLUE)
                            .rounding(Rounding::same(8.0)),
                        )
                        .clicked();

                    if ui
                        .add_sized(
                            [88.0, 36.0],
                            egui::Button::new(
                                egui::RichText::new("+ Agregar")
                                    .size(12.0)
                                    .color(TEXT_PRIMARY),
                            )
                            .fill(BG_SURFACE_ELEVATED)
                            .stroke(Stroke::new(1.0_f32, BORDER_HOVER))
                            .rounding(Rounding::same(8.0)),
                        )
                        .clicked()
                    {
                        self.host_editor = Some(HostEditor {
                            editing_idx: None,
                            name: String::new(),
                            address: String::new(),
                            color_idx: (self.hosts.len() % 7) as u8,
                        });
                    }

                    let codec_tag = match self.codec_input {
                        CodecKind::H264 => "H.264",
                        CodecKind::Jpeg => "JPEG",
                        CodecKind::Lz4Rgba => "LZ4",
                    };
                    ui.menu_button(codec_tag, |ui| {
                        ui.label("Códec de nueva sesión:");
                        ui.selectable_value(&mut self.codec_input, CodecKind::Jpeg, "JPEG");
                        ui.selectable_value(&mut self.codec_input, CodecKind::H264, "H.264 GPU");
                        ui.selectable_value(
                            &mut self.codec_input,
                            CodecKind::Lz4Rgba,
                            "LZ4 Nítido",
                        );
                        ui.separator();
                        ui.add(
                            egui::Slider::new(&mut self.quality_input, 35..=95).text("Calidad %"),
                        );
                        ui.add(egui::Slider::new(&mut self.fps_input, 5..=60).text("FPS"));
                    });
                });

                if connect_clicked || pressed_enter {
                    let addr = self.quick_address.clone();
                    self.connect_direct_address(&addr, ctx);
                }
            });

        if let Some(notice) = &self.ui_notice {
            ui.add_space(8.0);
            ui.colored_label(STATUS_ORANGE, notice);
        }

        ui.add_space(14.0);

        // 2. Barra de filtros + buscador + toggle Cuadrícula / Lista compacta
        ui.horizontal(|ui| {
            egui::Frame::none()
                .fill(BG_CARD)
                .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                .rounding(Rounding::same(8.0))
                .inner_margin(egui::Margin::same(3.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let all_lbl = format!("Todos ({})", self.hosts.len());
                        for (tab, lbl) in [
                            (HostTab::Recent, "Recientes".to_string()),
                            (HostTab::Favorites, "Favoritos".to_string()),
                            (HostTab::All, all_lbl),
                        ] {
                            let active = self.active_tab == tab;
                            let btn = ui.add(
                                egui::Button::new(
                                    egui::RichText::new(lbl)
                                        .size(12.0)
                                        .strong()
                                        .color(if active { TEXT_PRIMARY } else { TEXT_SECONDARY }),
                                )
                                .fill(if active {
                                    BG_SURFACE_ELEVATED
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(Stroke::NONE)
                                .rounding(Rounding::same(6.0))
                                .min_size(Vec2::new(72.0, 26.0)),
                            );
                            if btn.clicked() {
                                self.active_tab = tab;
                            }
                        }
                    });
                });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                // Selector Cuadrícula / Lista compacta
                egui::Frame::none()
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(8.0))
                    .inner_margin(egui::Margin::same(3.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;

                            let (list_r, list_resp) = ui.allocate_exact_size(
                                Vec2::new(28.0, 24.0),
                                egui::Sense::click(),
                            );
                            if self.view_mode == HostViewMode::List {
                                ui.painter().rect_filled(
                                    list_r,
                                    Rounding::same(6.0),
                                    BG_SURFACE_ELEVATED,
                                );
                            }
                            draw_list_icon(
                                ui.painter(),
                                list_r.center(),
                                13.0,
                                if self.view_mode == HostViewMode::List {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_MUTED
                                },
                            );
                            if list_resp.on_hover_text("Lista compacta").clicked() {
                                self.view_mode = HostViewMode::List;
                            }

                            let (grid_r, grid_resp) = ui.allocate_exact_size(
                                Vec2::new(28.0, 24.0),
                                egui::Sense::click(),
                            );
                            if self.view_mode == HostViewMode::Grid {
                                ui.painter().rect_filled(
                                    grid_r,
                                    Rounding::same(6.0),
                                    BG_SURFACE_ELEVATED,
                                );
                            }
                            draw_grid_icon(
                                ui.painter(),
                                grid_r.center(),
                                13.0,
                                if self.view_mode == HostViewMode::Grid {
                                    TEXT_PRIMARY
                                } else {
                                    TEXT_MUTED
                                },
                            );
                            if grid_resp.on_hover_text("Cuadrícula de tarjetas").clicked() {
                                self.view_mode = HostViewMode::Grid;
                            }
                        });
                    });

                styled_text_input(
                    ui,
                    &mut self.search_query,
                    "Buscar equipo...",
                    210.0,
                    32.0,
                    12.0,
                );
            });
        });

        ui.add_space(14.0);
        let addresses: Vec<String> = self.hosts.iter().map(|h| h.address.clone()).collect();
        let online_map = self.presence.snapshot(&addresses);
        if let Some(act) = render_host_cards(
            ui,
            &self.hosts,
            self.active_tab,
            self.view_mode,
            &self.search_query,
            &online_map,
            &self.thumbnails,
        ) {
            self.handle_card_action(act, ctx);
        }
    }

    fn render_ajustes_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.label(
            egui::RichText::new("Ajustes del Sistema")
                .size(20.0)
                .strong()
                .color(TEXT_PRIMARY),
        );
        ui.add_space(2.0);
        ui.label(
            egui::RichText::new(
                "Servidor Relay cifrado E2E, servicio Windows SYSTEM bajo demanda y guía rápida.",
            )
            .size(12.5)
            .color(TEXT_SECONDARY),
        );
        ui.add_space(14.0);

        let mut apply_relay: Option<String> = None;
        let info = self.host_panel.runtime_info();
        let relay_ok = info.as_ref().is_some_and(|i| i.relay_connected);

        egui::ScrollArea::vertical()
            .id_salt("ajustes_scroll")
            .show(ui, |ui| {
                // Tarjeta 1: Servidor Relay (Internet)
                egui::Frame::none()
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(11.0))
                    .inner_margin(egui::Margin::same(16.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Servidor Relay (Internet)")
                                    .size(14.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let (lbl, bg, bd, fg) = if relay_ok {
                                        (
                                            "Conectado",
                                            PILL_GREEN_BG,
                                            PILL_GREEN_BORDER,
                                            PILL_GREEN_TEXT,
                                        )
                                    } else if self.settings.relay_disabled {
                                        (
                                            "Solo LAN",
                                            BG_SURFACE_ELEVATED,
                                            BORDER_SUBTLE,
                                            TEXT_SECONDARY,
                                        )
                                    } else {
                                        (
                                            "Conectando...",
                                            BG_SURFACE_ELEVATED,
                                            BORDER_HOVER,
                                            STATUS_ORANGE,
                                        )
                                    };
                                    egui::Frame::none()
                                        .fill(bg)
                                        .stroke(Stroke::new(1.0_f32, bd))
                                        .rounding(Rounding::same(99.0))
                                        .inner_margin(egui::Margin::symmetric(9.0, 2.0))
                                        .show(ui, |ui| {
                                            ui.label(
                                                egui::RichText::new(lbl)
                                                    .size(10.0)
                                                    .strong()
                                                    .color(fg),
                                            );
                                        });
                                },
                            );
                        });
                        ui.add_space(4.0);
                        ui.label(
                            egui::RichText::new(
                                "Todo el tráfico viaja cifrado extremo a extremo (X25519 + ChaCha20). Si hay ruta directa, promociona automáticamente a P2P/LAN.",
                            )
                            .size(11.5)
                            .color(TEXT_SECONDARY),
                        );
                        ui.add_space(10.0);
                        ui.add_sized(
                            [ui.available_width().max(260.0), 32.0],
                            egui::TextEdit::singleline(&mut self.relay_url_input)
                                .font(egui::FontId::monospace(12.0))
                                .hint_text(DEFAULT_RELAY_URL),
                        );
                        if let Some(msg) = &self.relay_modal_msg {
                            ui.add_space(6.0);
                            ui.colored_label(ACCENT_TEAL, msg);
                        }
                        ui.add_space(10.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Guardar y conectar")
                                            .color(Color32::WHITE)
                                            .strong(),
                                    )
                                    .fill(ACCENT_BLUE),
                                )
                                .clicked()
                            {
                                apply_relay = Some(self.relay_url_input.trim().to_string());
                            }
                            if ui.button("Usar por defecto").clicked() {
                                self.relay_url_input = DEFAULT_RELAY_URL.to_string();
                                apply_relay = Some(DEFAULT_RELAY_URL.to_string());
                            }
                            if ui.button("Solo red local").clicked() {
                                self.relay_url_input.clear();
                                apply_relay = Some(String::new());
                            }
                        });
                    });

                ui.add_space(14.0);

                // Tarjeta 2: Servicio Windows SYSTEM y recepción entrante
                self.host_panel.render_settings_card(ui, &self.rt_handle);

                ui.add_space(14.0);

                // Tarjeta 3: Guía rápida y atajos
                egui::Frame::none()
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(11.0))
                    .inner_margin(egui::Margin::same(16.0))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            egui::RichText::new("Guía rápida y atajos")
                                .size(14.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(8.0);
                        for (t, d) in [
                            (
                                "1. Dar soporte sin fricción:",
                                "La PC que recibe ayuda no necesita clave: solo abre RandyDesk y comparte su ID de 9 dígitos.",
                            ),
                            (
                                "2. Control por roles (Senior / Junior):",
                                "Desde Roles y Accesos puedes crear claves personalizadas o aleatorias, revocar temporalmente y reactivar sin cambiar la clave.",
                            ),
                            (
                                "3. Tecla Windows, Alt+Tab y bandeja:",
                                "Con el puntero sobre el escritorio remoto, las teclas de sistema actúan directo en la otra PC. Minimizar mantiene RandyDesk en la bandeja.",
                            ),
                        ] {
                            ui.label(
                                egui::RichText::new(t)
                                    .size(12.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.label(egui::RichText::new(d).size(11.5).color(TEXT_MUTED));
                            ui.add_space(6.0);
                        }
                    });
            });

        if let Some(raw) = apply_relay {
            let normalized = normalize_relay_ws_url(&raw).unwrap_or_default();
            self.settings.relay_disabled = normalized.is_empty();
            self.settings.relay_url = normalized.clone();
            self.relay_url_input = normalized;
            match save_settings(&self.settings) {
                Ok(()) => {
                    self.host_panel
                        .set_relay_url(self.settings.normalized_relay_url(), &self.rt_handle);
                    self.access_panel.refresh_me(
                        self.settings.normalized_relay_url().as_deref(),
                        self.settings.trimmed_access_key(),
                        ctx,
                    );
                    self.relay_modal_msg = Some(if self.settings.relay_disabled {
                        "Relay desactivado (modo solo red local).".into()
                    } else {
                        "Servidor Relay guardado y conectando...".into()
                    });
                }
                Err(err) => self.relay_modal_msg = Some(format!("Error guardando: {err}")),
            }
        }
    }

    fn render_modals(&mut self, ctx: &egui::Context) {
        // 1. Modal de contraseña (solo si el equipo destino configuró contraseña opcional)
        let mut launch: Option<PasswordPrompt> = None;
        let mut close_prompt = false;
        if let Some(prompt) = &mut self.password_prompt {
            egui::Window::new(format!("Contraseña requerida — {}", prompt.title))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.set_min_width(320.0);
                    ui.label(
                        egui::RichText::new(format!("Destino: {}", display_address(&prompt.address)))
                            .small()
                            .color(TEXT_MUTED),
                    );
                    ui.add_space(8.0);
                    ui.label("Este equipo solicita contraseña opcional:");
                    let resp = ui.add_sized(
                        [310.0, 30.0],
                        egui::TextEdit::singleline(&mut prompt.password).password(true),
                    );
                    if prompt.just_opened {
                        resp.request_focus();
                        prompt.just_opened = false;
                    }
                    let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let ok = ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Conectar").color(Color32::WHITE),
                                    )
                                    .fill(ACCENT_BLUE),
                                )
                                .clicked();
                            if (ok || enter) && !prompt.password.is_empty() {
                                launch = Some(prompt.clone());
                            }
                            if ui.button("Cancelar").clicked()
                                || ui.input(|i| i.key_pressed(egui::Key::Escape))
                            {
                                close_prompt = true;
                            }
                        });
                    });
                });
        }
        if close_prompt {
            self.password_prompt = None;
        }
        if let Some(prompt) = launch {
            self.password_prompt = None;
            self.launch_connection(prompt, ctx);
        }

        // 2. Modal Agregar / Editar equipo
        let mut save_editor = false;
        let mut close_editor = false;
        if let Some(ed) = &mut self.host_editor {
            let title = if ed.editing_idx.is_some() {
                "Editar equipo"
            } else {
                "Agregar equipo"
            };
            egui::Window::new(title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    ui.set_min_width(330.0);
                    ui.label("Nombre:");
                    ui.add_sized([320.0, 28.0], egui::TextEdit::singleline(&mut ed.name));
                    ui.add_space(6.0);
                    ui.label("ID de 9 dígitos o IP local:");
                    ui.add_sized(
                        [320.0, 28.0],
                        egui::TextEdit::singleline(&mut ed.address)
                            .hint_text("482 910 331 o 192.168.1.25"),
                    );
                    ui.add_space(8.0);
                    ui.label("Color de tarjeta:");
                    ui.horizontal(|ui| {
                        for (i, &c) in BANNER_COLORS.iter().enumerate() {
                            let selected = ed.color_idx as usize == i;
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
                            ui.painter().rect_filled(rect, Rounding::same(4.0), c);
                            if selected {
                                ui.painter().rect_stroke(
                                    rect,
                                    Rounding::same(4.0),
                                    Stroke::new(2.0_f32, Color32::WHITE),
                                );
                            }
                            if resp.clicked() {
                                ed.color_idx = i as u8;
                            }
                        }
                    });

                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Guardar").color(Color32::WHITE),
                                    )
                                    .fill(ACCENT_BLUE),
                                )
                                .clicked()
                                && !ed.address.trim().is_empty()
                            {
                                save_editor = true;
                            }
                            if ui.button("Cancelar").clicked() {
                                close_editor = true;
                            }
                        });
                    });
                });
        }
        if save_editor {
            if let Some(ed) = self.host_editor.take() {
                let normalized = normalize_address(&ed.address);
                let name = if ed.name.trim().is_empty() {
                    display_address(&normalized)
                } else {
                    ed.name.trim().to_string()
                };
                if let Some(idx) = ed.editing_idx {
                    if let Some(h) = self.hosts.get_mut(idx) {
                        h.name = name;
                        h.address = normalized;
                        h.color_idx = ed.color_idx;
                    }
                } else {
                    let mut h = SavedHost::new(name, normalized);
                    h.color_idx = ed.color_idx;
                    self.hosts.push(h);
                }
                let _ = save_hosts(&self.hosts);
            }
        } else if close_editor {
            self.host_editor = None;
        }

        // 3. Modal fallback de Roles y Clave de Acceso (si se disparó desde pestaña remota)
        let relay_url = self.settings.normalized_relay_url();
        let act = self
            .access_panel
            .render_modal(ctx, relay_url.as_deref(), &self.settings.access_key);
        self.apply_access_action(act, ctx);

        // 4. Borde fino exterior de 1px en modo ventana frameless (no maximizada)
        let is_max_or_full = ctx.input(|i| {
            i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)
        });
        if !is_max_or_full {
            let fg = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("frameless_outer_border"),
            ));
            fg.rect_stroke(
                ctx.screen_rect().shrink(0.5),
                Rounding::ZERO,
                Stroke::new(1.0_f32, BORDER_HOVER),
            );
        }
    }
}
