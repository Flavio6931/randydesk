//! Gestión de claves de acceso y roles (`senior` / `junior`) contra el servidor Relay en Cloudflare.

use crate::presence::ws_to_http_base;
use crate::theme::{
    ACCENT_BLUE, ACCENT_TEAL, BG_CARD, BG_SURFACE_ELEVATED, BORDER_HOVER, BORDER_SUBTLE,
    PILL_AMBER_BG, PILL_AMBER_BORDER, PILL_AMBER_TEXT, PILL_BLUE_BG, PILL_BLUE_BORDER,
    PILL_BLUE_TEXT, PILL_GREEN_BG, PILL_GREEN_BORDER, PILL_GREEN_TEXT, STATUS_ORANGE, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use arboard::Clipboard;
use eframe::egui::{self, Color32, Rounding, Stroke, Vec2};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const ACCESS_KEY_HEADER: &str = "X-RandyDesk-Access-Key";

/// Identidad y permisos resueltos por `GET /api/me` del servidor Relay.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct AccessIdentity {
    #[serde(default)]
    pub authenticated: bool,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default)]
    pub role: Option<String>,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default = "default_true")]
    pub can_control: bool,
    #[serde(default)]
    pub is_senior: bool,
    #[serde(default = "default_true")]
    pub require_client_auth: bool,
    #[serde(default)]
    pub require_host_auth: bool,
}

fn default_true() -> bool {
    true
}

/// Política global del servidor administrada por usuarios con rol `senior`.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct AccessPolicy {
    #[serde(default = "default_true")]
    pub require_client_auth: bool,
    #[serde(default)]
    pub require_host_auth: bool,
}

impl Default for AccessPolicy {
    fn default() -> Self {
        Self {
            require_client_auth: true,
            require_host_auth: false,
        }
    }
}

/// Usuario registrado en `AccessControlDO` (sin exponer clave ni hash).
#[derive(Debug, Clone, Deserialize)]
pub struct ManagedUser {
    pub id: String,
    pub label: String,
    pub role: String,
    pub active: bool,
}

#[derive(Debug, Clone)]
struct CreatedKeyNotice {
    label: String,
    role: String,
    access_key: String,
}

#[derive(Deserialize)]
struct AdminUsersResp {
    #[serde(default)]
    users: Vec<ManagedUser>,
    #[serde(default)]
    policy: AccessPolicy,
}

#[derive(Deserialize)]
struct CreateUserResp {
    user: ManagedUser,
    access_key: String,
}

#[derive(Deserialize)]
struct PolicyResp {
    policy: AccessPolicy,
}

#[derive(Deserialize)]
struct ApiErrorResp {
    error: String,
}

#[derive(Default)]
struct AccessShared {
    identity: Option<AccessIdentity>,
    users: Vec<ManagedUser>,
    policy: AccessPolicy,
    created_key: Option<CreatedKeyNotice>,
    busy: bool,
    notice: Option<String>,
    error: Option<String>,
}

/// Acción que el modal de roles puede pedir a `RandyDeskApp` para persistir `settings.json`.
pub enum AccessModalAction {
    None,
    SaveAccessKey(String),
    ClearAccessKey,
}

/// Estado completo del cliente de roles y modal Obsidian Craft (`senior` / `junior`).
pub struct AccessPanelState {
    rt_handle: tokio::runtime::Handle,
    shared: Arc<Mutex<AccessShared>>,
    pub show_modal: bool,
    key_input: String,
    show_key_plain: bool,
    new_user_label: String,
    new_user_role: String,
}

impl AccessPanelState {
    /// Inicializa el controlador y valida la clave guardada contra `GET /api/me`.
    pub fn new(
        rt_handle: tokio::runtime::Handle,
        relay_url: Option<&str>,
        access_key: &str,
        ctx: &egui::Context,
    ) -> Self {
        let state = Self {
            rt_handle,
            shared: Arc::new(Mutex::new(AccessShared::default())),
            show_modal: false,
            key_input: access_key.to_string(),
            show_key_plain: false,
            new_user_label: String::new(),
            new_user_role: "junior".to_string(),
        };
        state.refresh_me(relay_url, trimmed_opt(access_key), ctx);
        state
    }

    /// Abre el modal de roles y refresca identidad + lista de usuarios si el rol es `senior`.
    pub fn open_modal(
        &mut self,
        relay_url: Option<&str>,
        current_key: &str,
        notice: Option<String>,
        ctx: &egui::Context,
    ) {
        self.key_input = current_key.to_string();
        if let Ok(mut guard) = self.shared.lock() {
            if let Some(msg) = notice {
                guard.error = Some(msg);
            }
        }
        self.show_modal = true;
        self.refresh_me(relay_url, trimmed_opt(current_key), ctx);
        if self.is_senior() {
            self.refresh_users(relay_url, trimmed_opt(current_key), ctx);
        }
    }

    /// Devuelve la identidad conocida actual (si el servidor ya respondió `/api/me`).
    pub fn identity(&self) -> Option<AccessIdentity> {
        self.shared.lock().ok().and_then(|g| g.identity.clone())
    }

    /// Indica si el servidor confirmó que esta PC tiene rol `senior`.
    pub fn is_senior(&self) -> bool {
        self.identity().is_some_and(|id| id.is_senior)
    }

    /// Indica si el servidor confirmó explícitamente que este usuario NO puede controlar equipos remotos.
    pub fn blocks_remote_control(&self) -> bool {
        self.identity().is_some_and(|id| !id.can_control)
    }

    /// Texto y color de la etiqueta de rol para la barra inferior del Lobby.
    pub fn footer_badge(&self) -> (String, Color32) {
        match self.identity() {
            Some(id) if id.is_senior => ("Rol: Senior · Gestionar".to_string(), ACCENT_TEAL),
            Some(id) if id.authenticated && id.role.as_deref() == Some("junior") => {
                ("Rol: Junior".to_string(), ACCENT_BLUE)
            }
            Some(id) if id.revoked => ("Acceso revocado · Clave".to_string(), STATUS_ORANGE),
            Some(id) if !id.can_control => ("Solo recibir · Ingresar clave".to_string(), STATUS_ORANGE),
            _ => ("Roles / Clave".to_string(), TEXT_SECONDARY),
        }
    }

    /// Consulta `GET /api/me` y, si corresponde a `senior`, carga también la lista de usuarios.
    pub fn refresh_me(
        &self,
        relay_url: Option<&str>,
        access_key: Option<String>,
        ctx: &egui::Context,
    ) {
        let Some(http_base) = relay_url.and_then(ws_to_http_base) else {
            return;
        };
        if let Ok(mut guard) = self.shared.lock() {
            guard.busy = true;
        }
        let shared = Arc::clone(&self.shared);
        let ctx_clone = ctx.clone();
        self.rt_handle.spawn(async move {
            let res = fetch_me(&http_base, access_key.as_deref()).await;
            let mut is_senior_now = false;
            if let Ok(mut guard) = shared.lock() {
                guard.busy = false;
                match res {
                    Ok(id) => {
                        is_senior_now = id.is_senior;
                        guard.policy = AccessPolicy {
                            require_client_auth: id.require_client_auth,
                            require_host_auth: id.require_host_auth,
                        };
                        guard.identity = Some(id);
                    }
                    Err(err) => {
                        guard.error = Some(err);
                    }
                }
            }
            ctx_clone.request_repaint();

            if is_senior_now {
                if let Some(ref key) = access_key {
                    if let Ok(resp) = fetch_admin_users(&http_base, key).await {
                        if let Ok(mut guard) = shared.lock() {
                            guard.users = resp.users;
                            guard.policy = resp.policy;
                        }
                        ctx_clone.request_repaint();
                    }
                }
            }
        });
    }

    fn refresh_users(
        &self,
        relay_url: Option<&str>,
        access_key: Option<String>,
        ctx: &egui::Context,
    ) {
        let (Some(http_base), Some(key)) = (relay_url.and_then(ws_to_http_base), access_key) else {
            return;
        };
        let shared = Arc::clone(&self.shared);
        let ctx_clone = ctx.clone();
        self.rt_handle.spawn(async move {
            match fetch_admin_users(&http_base, &key).await {
                Ok(resp) => {
                    if let Ok(mut guard) = shared.lock() {
                        guard.users = resp.users;
                        guard.policy = resp.policy;
                    }
                }
                Err(err) => {
                    if let Ok(mut guard) = shared.lock() {
                        guard.error = Some(err);
                    }
                }
            }
            ctx_clone.request_repaint();
        });
    }

    fn create_user_async(
        &self,
        relay_url: Option<&str>,
        access_key: Option<String>,
        label: String,
        role: String,
        ctx: &egui::Context,
    ) {
        let (Some(http_base), Some(key)) = (relay_url.and_then(ws_to_http_base), access_key) else {
            return;
        };
        if let Ok(mut guard) = self.shared.lock() {
            guard.busy = true;
            guard.error = None;
            guard.notice = None;
        }
        let shared = Arc::clone(&self.shared);
        let ctx_clone = ctx.clone();
        self.rt_handle.spawn(async move {
            let res = api_create_user(&http_base, &key, &label, &role).await;
            if let Ok(mut guard) = shared.lock() {
                guard.busy = false;
                match res {
                    Ok(created) => {
                        guard.created_key = Some(CreatedKeyNotice {
                            label: created.user.label.clone(),
                            role: created.user.role.clone(),
                            access_key: created.access_key,
                        });
                        guard.users.insert(0, created.user);
                        guard.notice = Some("Clave creada. Cópiala y entrégala al usuario.".into());
                    }
                    Err(err) => guard.error = Some(err),
                }
            }
            ctx_clone.request_repaint();
        });
    }

    fn patch_user_async(
        &self,
        relay_url: Option<&str>,
        access_key: Option<String>,
        user_id: String,
        active: Option<bool>,
        role: Option<String>,
        ctx: &egui::Context,
    ) {
        let (Some(http_base), Some(key)) = (relay_url.and_then(ws_to_http_base), access_key) else {
            return;
        };
        let shared = Arc::clone(&self.shared);
        let ctx_clone = ctx.clone();
        self.rt_handle.spawn(async move {
            let res = api_patch_user(&http_base, &key, &user_id, active, role.as_deref()).await;
            if let Ok(mut guard) = shared.lock() {
                match res {
                    Ok(updated) => {
                        if let Some(slot) = guard.users.iter_mut().find(|u| u.id == updated.id) {
                            *slot = updated;
                        }
                        guard.error = None;
                    }
                    Err(err) => guard.error = Some(err),
                }
            }
            ctx_clone.request_repaint();
        });
    }

    fn delete_user_async(
        &self,
        relay_url: Option<&str>,
        access_key: Option<String>,
        user_id: String,
        ctx: &egui::Context,
    ) {
        let (Some(http_base), Some(key)) = (relay_url.and_then(ws_to_http_base), access_key) else {
            return;
        };
        let shared = Arc::clone(&self.shared);
        let ctx_clone = ctx.clone();
        self.rt_handle.spawn(async move {
            match api_delete_user(&http_base, &key, &user_id).await {
                Ok(()) => {
                    if let Ok(mut guard) = shared.lock() {
                        guard.users.retain(|u| u.id != user_id);
                        guard.error = None;
                    }
                }
                Err(err) => {
                    if let Ok(mut guard) = shared.lock() {
                        guard.error = Some(err);
                    }
                }
            }
            ctx_clone.request_repaint();
        });
    }

    fn update_policy_async(
        &self,
        relay_url: Option<&str>,
        access_key: Option<String>,
        policy: AccessPolicy,
        ctx: &egui::Context,
    ) {
        let (Some(http_base), Some(key)) = (relay_url.and_then(ws_to_http_base), access_key) else {
            return;
        };
        let shared = Arc::clone(&self.shared);
        let ctx_clone = ctx.clone();
        self.rt_handle.spawn(async move {
            match api_update_policy(&http_base, &key, &policy).await {
                Ok(saved) => {
                    if let Ok(mut guard) = shared.lock() {
                        guard.policy = saved;
                        guard.notice = Some("Política del servidor actualizada.".into());
                        guard.error = None;
                    }
                }
                Err(err) => {
                    if let Ok(mut guard) = shared.lock() {
                        guard.error = Some(err);
                    }
                }
            }
            ctx_clone.request_repaint();
        });
    }

    /// Renderiza el modal de Clave de Acceso + Panel de Administración Senior (si aplica).
    pub fn render_modal(
        &mut self,
        ctx: &egui::Context,
        relay_url: Option<&str>,
        saved_key: &str,
    ) -> AccessModalAction {
        if !self.show_modal {
            return AccessModalAction::None;
        }

        let mut open = true;
        let mut action = AccessModalAction::None;
        let mut pending_create: Option<(String, String)> = None;
        let mut pending_patch: Option<(String, Option<bool>, Option<String>)> = None;
        let mut pending_delete: Option<String> = None;
        let mut pending_policy: Option<AccessPolicy> = None;
        let mut pending_refresh_users = false;
        let mut copy_key_text: Option<String> = None;
        let mut clear_created_banner = false;

        let (identity, users, policy, created_key, busy, notice, error) = {
            let guard = self.shared.lock().ok();
            if let Some(g) = guard {
                (
                    g.identity.clone(),
                    g.users.clone(),
                    g.policy.clone(),
                    g.created_key.clone(),
                    g.busy,
                    g.notice.clone(),
                    g.error.clone(),
                )
            } else {
                (None, Vec::new(), AccessPolicy::default(), None, false, None, None)
            }
        };

        let is_senior = identity.as_ref().is_some_and(|i| i.is_senior);

        egui::Window::new("Roles y acceso al servidor")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                ui.set_min_width(if is_senior { 520.0 } else { 440.0 });
                ui.set_max_width(540.0);

                // Tarjeta 1: Estado de tu clave actual
                egui::Frame::none()
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .rounding(Rounding::same(10.0))
                    .inner_margin(egui::Margin::same(12.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new("Tu acceso actual")
                                    .size(13.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                let (badge_txt, bg, border, fg) = match identity.as_ref() {
                                    Some(id) if id.is_senior => (
                                        "SENIOR",
                                        PILL_GREEN_BG,
                                        PILL_GREEN_BORDER,
                                        PILL_GREEN_TEXT,
                                    ),
                                    Some(id)
                                        if id.authenticated
                                            && id.role.as_deref() == Some("junior") =>
                                    {
                                        ("JUNIOR", PILL_BLUE_BG, PILL_BLUE_BORDER, PILL_BLUE_TEXT)
                                    }
                                    Some(id) if id.revoked => (
                                        "REVOCADA",
                                        PILL_AMBER_BG,
                                        PILL_AMBER_BORDER,
                                        PILL_AMBER_TEXT,
                                    ),
                                    _ => (
                                        "SOLO SOPORTE",
                                        BG_SURFACE_ELEVATED,
                                        BORDER_SUBTLE,
                                        TEXT_SECONDARY,
                                    ),
                                };
                                egui::Frame::none()
                                    .fill(bg)
                                    .stroke(Stroke::new(1.0_f32, border))
                                    .rounding(Rounding::same(4.0))
                                    .inner_margin(egui::Margin::symmetric(8.0, 2.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(badge_txt)
                                                .size(10.0)
                                                .strong()
                                                .color(fg),
                                        );
                                    });
                            });
                        });

                        ui.add_space(4.0);
                        let desc = match identity.as_ref() {
                            Some(id) if id.is_senior => format!(
                                "{} — Control total de equipos y gestión de claves Junior/Senior.",
                                id.label.as_deref().unwrap_or("Senior")
                            ),
                            Some(id) if id.authenticated => format!(
                                "{} — Autorizado para controlar otras máquinas.",
                                id.label.as_deref().unwrap_or("Junior")
                            ),
                            Some(id) if id.revoked => {
                                "Tu clave fue revocada por un Senior. Solicita una clave nueva."
                                    .to_string()
                            }
                            _ => "Sin clave puedes recibir soporte con tu ID, pero necesitas una clave Senior o Junior para controlar otras PCs.".to_string(),
                        };
                        ui.label(egui::RichText::new(desc).size(11.5).color(TEXT_SECONDARY));

                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            ui.add_sized(
                                [ui.available_width() - 78.0, 28.0],
                                egui::TextEdit::singleline(&mut self.key_input)
                                    .password(!self.show_key_plain)
                                    .hint_text("Pega tu clave (rd_sr_... o rd_jr_...)"),
                            );
                            if ui
                                .button(if self.show_key_plain { "Ocultar" } else { "Ver" })
                                .clicked()
                            {
                                self.show_key_plain = !self.show_key_plain;
                            }
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new("Guardar y validar")
                                            .color(Color32::WHITE)
                                            .strong(),
                                    )
                                    .fill(ACCENT_BLUE),
                                )
                                .clicked()
                            {
                                action =
                                    AccessModalAction::SaveAccessKey(self.key_input.trim().to_string());
                            }
                            if !saved_key.trim().is_empty()
                                && ui.button("Quitar clave").clicked()
                            {
                                self.key_input.clear();
                                action = AccessModalAction::ClearAccessKey;
                            }
                            if busy {
                                ui.add(egui::Spinner::new().size(14.0).color(ACCENT_BLUE));
                            }
                        });
                    });

                if let Some(ref err) = error {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(err).size(11.5).color(STATUS_ORANGE));
                }
                if let Some(ref ok) = notice {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(ok).size(11.5).color(ACCENT_TEAL));
                }

                // Tarjeta 2: Panel exclusivo del rol SENIOR
                if is_senior {
                    ui.add_space(10.0);
                    egui::Frame::none()
                        .fill(BG_CARD)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .rounding(Rounding::same(10.0))
                        .inner_margin(egui::Margin::same(12.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new("Panel Senior — Gestionar accesos")
                                        .size(13.0)
                                        .strong()
                                        .color(TEXT_PRIMARY),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.small_button("Actualizar lista").clicked() {
                                            pending_refresh_users = true;
                                        }
                                    },
                                );
                            });

                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.add_sized(
                                    [220.0, 26.0],
                                    egui::TextEdit::singleline(&mut self.new_user_label)
                                        .hint_text("Nombre (ej. Camila, Soporte 1)"),
                                );
                                egui::ComboBox::from_id_salt("new_user_role_combo")
                                    .selected_text(if self.new_user_role == "senior" {
                                        "Senior"
                                    } else {
                                        "Junior"
                                    })
                                    .width(84.0)
                                    .show_ui(ui, |ui| {
                                        ui.selectable_value(
                                            &mut self.new_user_role,
                                            "junior".to_string(),
                                            "Junior",
                                        );
                                        ui.selectable_value(
                                            &mut self.new_user_role,
                                            "senior".to_string(),
                                            "Senior",
                                        );
                                    });
                                if ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new("+ Crear clave")
                                                .color(Color32::WHITE)
                                                .strong(),
                                        )
                                        .fill(ACCENT_BLUE),
                                    )
                                    .clicked()
                                {
                                    let lbl = self.new_user_label.trim().to_string();
                                    if !lbl.is_empty() {
                                        pending_create = Some((lbl, self.new_user_role.clone()));
                                        self.new_user_label.clear();
                                    }
                                }
                            });

                            if let Some(ref created) = created_key {
                                ui.add_space(8.0);
                                egui::Frame::none()
                                    .fill(PILL_GREEN_BG)
                                    .stroke(Stroke::new(1.0_f32, PILL_GREEN_BORDER))
                                    .rounding(Rounding::same(8.0))
                                    .inner_margin(egui::Margin::same(10.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "Nueva clave {} para {} (cópiala ahora):",
                                                created.role.to_uppercase(),
                                                created.label
                                            ))
                                            .size(11.5)
                                            .strong()
                                            .color(PILL_GREEN_TEXT),
                                        );
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            let mut readonly_key = created.access_key.clone();
                                            ui.add_sized(
                                                [330.0, 24.0],
                                                egui::TextEdit::singleline(&mut readonly_key)
                                                    .interactive(false),
                                            );
                                            if ui.button("Copiar").clicked() {
                                                copy_key_text = Some(created.access_key.clone());
                                            }
                                            if ui.small_button("Cerrar").clicked() {
                                                clear_created_banner = true;
                                            }
                                        });
                                    });
                            }

                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(6.0);

                            egui::ScrollArea::vertical()
                                .max_height(190.0)
                                .id_salt("senior_users_scroll")
                                .show(ui, |ui| {
                                    if users.is_empty() {
                                        ui.label(
                                            egui::RichText::new(
                                                "Aún no creaste claves Junior. Crea una arriba para autorizar a otra persona.",
                                            )
                                            .size(11.5)
                                            .color(TEXT_MUTED),
                                        );
                                    }
                                    for u in &users {
                                        egui::Frame::none()
                                            .fill(BG_SURFACE_ELEVATED)
                                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                                            .rounding(Rounding::same(6.0))
                                            .inner_margin(egui::Margin::symmetric(10.0, 6.0))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    let (dot_r, _) = ui.allocate_exact_size(
                                                        Vec2::splat(8.0),
                                                        egui::Sense::hover(),
                                                    );
                                                    ui.painter().circle_filled(
                                                        dot_r.center(),
                                                        3.5,
                                                        if u.active {
                                                            ACCENT_TEAL
                                                        } else {
                                                            STATUS_ORANGE
                                                        },
                                                    );
                                                    ui.label(
                                                        egui::RichText::new(&u.label)
                                                            .size(12.0)
                                                            .strong()
                                                            .color(TEXT_PRIMARY),
                                                    );
                                                    ui.label(
                                                        egui::RichText::new(format!(
                                                            "[{}]",
                                                            u.role.to_uppercase()
                                                        ))
                                                        .size(10.5)
                                                        .color(if u.role == "senior" {
                                                            PILL_GREEN_TEXT
                                                        } else {
                                                            PILL_BLUE_TEXT
                                                        }),
                                                    );
                                                    ui.with_layout(
                                                        egui::Layout::right_to_left(
                                                            egui::Align::Center,
                                                        ),
                                                        |ui| {
                                                            if ui
                                                                .small_button("Eliminar")
                                                                .clicked()
                                                            {
                                                                pending_delete = Some(u.id.clone());
                                                            }
                                                            let next_role = if u.role == "senior" {
                                                                "junior"
                                                            } else {
                                                                "senior"
                                                            };
                                                            if ui
                                                                .small_button(format!(
                                                                    "Pasar a {}",
                                                                    if next_role == "senior" {
                                                                        "Senior"
                                                                    } else {
                                                                        "Junior"
                                                                    }
                                                                ))
                                                                .clicked()
                                                            {
                                                                pending_patch = Some((
                                                                    u.id.clone(),
                                                                    None,
                                                                    Some(next_role.to_string()),
                                                                ));
                                                            }
                                                            let toggle_lbl = if u.active {
                                                                "Revocar"
                                                            } else {
                                                                "Reactivar"
                                                            };
                                                            if ui
                                                                .add(
                                                                    egui::Button::new(
                                                                        egui::RichText::new(
                                                                            toggle_lbl,
                                                                        )
                                                                        .size(10.5)
                                                                        .color(if u.active {
                                                                            STATUS_ORANGE
                                                                        } else {
                                                                            ACCENT_TEAL
                                                                        }),
                                                                    )
                                                                    .fill(BG_CARD)
                                                                    .stroke(Stroke::new(
                                                                        1.0_f32,
                                                                        BORDER_HOVER,
                                                                    )),
                                                                )
                                                                .clicked()
                                                            {
                                                                pending_patch = Some((
                                                                    u.id.clone(),
                                                                    Some(!u.active),
                                                                    None,
                                                                ));
                                                            }
                                                        },
                                                    );
                                                });
                                            });
                                        ui.add_space(4.0);
                                    }
                                });

                            ui.add_space(6.0);
                            ui.separator();
                            ui.add_space(4.0);
                            let mut req_client = policy.require_client_auth;
                            let mut req_host = policy.require_host_auth;
                            let c1 = ui
                                .checkbox(
                                    &mut req_client,
                                    "Exigir rol Senior/Junior para controlar otras máquinas",
                                )
                                .changed();
                            let c2 = ui
                                .checkbox(
                                    &mut req_host,
                                    "Exigir clave también a equipos que solo reciben soporte",
                                )
                                .changed();
                            if c1 || c2 {
                                pending_policy = Some(AccessPolicy {
                                    require_client_auth: req_client,
                                    require_host_auth: req_host,
                                });
                            }
                        });
                }
            });

        if !open {
            self.show_modal = false;
        }
        if clear_created_banner {
            if let Ok(mut guard) = self.shared.lock() {
                guard.created_key = None;
            }
        }
        if let Some(txt) = copy_key_text {
            if let Ok(mut cb) = Clipboard::new() {
                if cb.set_text(txt).is_ok() {
                    if let Ok(mut guard) = self.shared.lock() {
                        guard.notice = Some("Clave copiada al portapapeles.".into());
                    }
                }
            }
        }
        if pending_refresh_users {
            self.refresh_users(relay_url, trimmed_opt(saved_key), ctx);
        }
        if let Some((lbl, role)) = pending_create {
            self.create_user_async(relay_url, trimmed_opt(saved_key), lbl, role, ctx);
        }
        if let Some((uid, active, role)) = pending_patch {
            self.patch_user_async(relay_url, trimmed_opt(saved_key), uid, active, role, ctx);
        }
        if let Some(uid) = pending_delete {
            self.delete_user_async(relay_url, trimmed_opt(saved_key), uid, ctx);
        }
        if let Some(pol) = pending_policy {
            self.update_policy_async(relay_url, trimmed_opt(saved_key), pol, ctx);
        }

        action
    }
}

fn trimmed_opt(raw: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_string())
    }
}

fn build_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(8))
        .build()
        .map_err(|e| format!("Error HTTP: {e}"))
}

async fn fetch_me(http_base: &str, access_key: Option<&str>) -> Result<AccessIdentity, String> {
    let client = build_client()?;
    let mut req = client.get(format!("{http_base}/api/me"));
    if let Some(k) = access_key {
        req = req.header(ACCESS_KEY_HEADER, k);
    }
    let resp = req
        .send()
        .await
        .map_err(|e| format!("No se pudo contactar el servidor Relay: {e}"))?;
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| format!("Error leyendo respuesta: {e}"))?;
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    serde_json::from_str::<AccessIdentity>(&text)
        .map_err(|e| format!("Respuesta inválida de /api/me: {e}"))
}

async fn fetch_admin_users(http_base: &str, access_key: &str) -> Result<AdminUsersResp, String> {
    let client = build_client()?;
    let resp = client
        .get(format!("{http_base}/api/admin/users"))
        .header(ACCESS_KEY_HEADER, access_key)
        .send()
        .await
        .map_err(|e| format!("Error listando usuarios: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    serde_json::from_str::<AdminUsersResp>(&text)
        .map_err(|e| format!("Respuesta inválida de usuarios: {e}"))
}

async fn api_create_user(
    http_base: &str,
    access_key: &str,
    label: &str,
    role: &str,
) -> Result<CreateUserResp, String> {
    let client = build_client()?;
    let body = serde_json::json!({ "label": label, "role": role }).to_string();
    let resp = client
        .post(format!("{http_base}/api/admin/users"))
        .header(ACCESS_KEY_HEADER, access_key)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Error creando clave: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    serde_json::from_str::<CreateUserResp>(&text)
        .map_err(|e| format!("Respuesta inválida al crear usuario: {e}"))
}

async fn api_patch_user(
    http_base: &str,
    access_key: &str,
    user_id: &str,
    active: Option<bool>,
    role: Option<&str>,
) -> Result<ManagedUser, String> {
    #[derive(Deserialize)]
    struct PatchResp {
        user: ManagedUser,
    }
    let mut payload = serde_json::Map::new();
    if let Some(a) = active {
        payload.insert("active".into(), serde_json::Value::Bool(a));
    }
    if let Some(r) = role {
        payload.insert("role".into(), serde_json::Value::String(r.to_string()));
    }
    let body = serde_json::Value::Object(payload).to_string();
    let client = build_client()?;
    let resp = client
        .patch(format!("{http_base}/api/admin/users/{user_id}"))
        .header(ACCESS_KEY_HEADER, access_key)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Error actualizando usuario: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    serde_json::from_str::<PatchResp>(&text)
        .map(|p| p.user)
        .map_err(|e| format!("Respuesta inválida al actualizar usuario: {e}"))
}

async fn api_delete_user(
    http_base: &str,
    access_key: &str,
    user_id: &str,
) -> Result<(), String> {
    let client = build_client()?;
    let resp = client
        .delete(format!("{http_base}/api/admin/users/{user_id}"))
        .header(ACCESS_KEY_HEADER, access_key)
        .send()
        .await
        .map_err(|e| format!("Error eliminando usuario: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    Ok(())
}

async fn api_update_policy(
    http_base: &str,
    access_key: &str,
    policy: &AccessPolicy,
) -> Result<AccessPolicy, String> {
    let body = serde_json::to_string(policy).map_err(|e| format!("Error serializando: {e}"))?;
    let client = build_client()?;
    let resp = client
        .post(format!("{http_base}/api/admin/policy"))
        .header(ACCESS_KEY_HEADER, access_key)
        .header("Content-Type", "application/json")
        .body(body)
        .send()
        .await
        .map_err(|e| format!("Error actualizando política: {e}"))?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(extract_error_msg(&text, status.as_u16()));
    }
    serde_json::from_str::<PolicyResp>(&text)
        .map(|p| p.policy)
        .map_err(|e| format!("Respuesta inválida al actualizar política: {e}"))
}

fn extract_error_msg(body: &str, status: u16) -> String {
    if let Ok(parsed) = serde_json::from_str::<ApiErrorResp>(body) {
        return parsed.error;
    }
    format!("El servidor respondió HTTP {status}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_access_identity_defaults_and_senior_role() {
        let anon: AccessIdentity = serde_json::from_str(
            r#"{"authenticated":false,"revoked":false,"role":null,"label":null,"can_control":false,"is_senior":false}"#,
        )
        .expect("anon json");
        assert!(!anon.can_control);
        assert!(!anon.is_senior);

        let sr: AccessIdentity = serde_json::from_str(
            r#"{"authenticated":true,"revoked":false,"role":"senior","label":"Senior Principal","can_control":true,"is_senior":true}"#,
        )
        .expect("senior json");
        assert!(sr.can_control);
        assert!(sr.is_senior);
        assert_eq!(sr.role.as_deref(), Some("senior"));
    }
}
