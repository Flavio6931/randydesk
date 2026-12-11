//! Vista `Roles y Accesos`: login dual, estado en vivo + `Actualizar`, Panel Senior (consumo Cloudflare, bandeja, claves y políticas).

use crate::format::{
    format_bytes, format_relative_time, format_reset_countdown, format_thousands,
    usage_pct_and_tone,
};
use crate::icons::{self, icon};
use crate::state_ui::{AccessUiState, AuthTab, Message, ROLE_OPTIONS};
use crate::theme::{
    self, AMBER_LIGHT, BG_ELEVATED, BORDER_SUBTLE, COBALT, COBALT_LIGHT, DANGER, DANGER_LIGHT,
    EMERALD, EMERALD_LIGHT, FONT_BOLD, FONT_MONO, FONT_SEMIBOLD, TEXT_BODY, TEXT_DIM, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SOFT,
};
use iced::widget::{
    button, column, container, pick_list, progress_bar, row, scrollable, space, text, text_input,
    toggler,
};
use iced::{Alignment, Element, Length, Padding};
use randydesk_core::access::AccessIdentityDto;

/// Renderiza la vista `Roles y Accesos` con paridad completa de funciones Senior y Junior.
pub fn view<'a>(
    identity: Option<&'a AccessIdentityDto>,
    access: &'a AccessUiState,
    minimize_to_tray: bool,
) -> Element<'a, Message> {
    let is_senior = identity.is_some_and(|i| i.is_senior);
    let is_auth = identity.is_some_and(|i| i.authenticated && !i.revoked);
    let is_revoked = identity.is_some_and(|i| i.revoked);
    let has_saved_key = identity.is_some_and(|i| i.has_saved_key);

    let (status_title, status_desc, status_accent, status_fg) = if is_revoked {
        (
            "Acceso revocado por un Senior",
            "Tu clave está suspendida temporalmente. Cuando el Senior pulse Reactivar, recuperarás el acceso automáticamente sin cambiar de clave.",
            DANGER,
            DANGER_LIGHT,
        )
    } else if is_senior {
        (
            "Sesión activa: SENIOR",
            "Control total de usuarios Junior/Senior, cuotas del servidor Cloudflare y políticas globales.",
            COBALT,
            COBALT_LIGHT,
        )
    } else if is_auth {
        (
            "Sesión activa: JUNIOR",
            "Autorizado para conectarte a equipos remotos a través del servidor Relay E2E.",
            EMERALD,
            EMERALD_LIGHT,
        )
    } else {
        (
            "Sin clave configurada",
            "Inicia sesión con tu usuario y contraseña o con una clave directa emitida por tu Senior.",
            BORDER_SUBTLE,
            TEXT_SOFT,
        )
    };

    let identity_label = identity
        .and_then(|i| i.label.as_deref())
        .filter(|s| !s.is_empty());

    let mut id_actions = row![
        button(
            row![
                icon(icons::refresh(), 13.0, TEXT_SOFT),
                text(if access.refreshing_identity { "Actualizando..." } else { "Actualizar" })
                    .size(12),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([7, 12]))
        .style(theme::btn_secondary)
        .on_press_maybe((!access.refreshing_identity).then_some(Message::AccessManualRefresh)),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    if has_saved_key {
        id_actions = id_actions.push(
            button(
                row![
                    icon(icons::logout(), 13.0, DANGER_LIGHT),
                    text("Cerrar sesión").size(12),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([7, 12]))
            .style(theme::btn_tinted(DANGER, DANGER_LIGHT, 8.0))
            .on_press(Message::AccessClearKey),
        );
    }

    let mut id_card_col = column![
        row![
            container(icon(
                if is_senior {
                    icons::shield_check()
                } else if is_auth {
                    icons::shield()
                } else {
                    icons::key_round()
                },
                20.0,
                status_fg,
            ))
            .padding(10)
            .style(theme::pill_box(
                if status_accent == BORDER_SUBTLE {
                    BG_ELEVATED
                } else {
                    theme::with_alpha(status_accent, 0.16)
                },
                if status_accent == BORDER_SUBTLE {
                    BORDER_SUBTLE
                } else {
                    theme::with_alpha(status_accent, 0.34)
                },
                status_fg,
                10.0,
            )),
            column![
                row![
                    text(status_title).size(15).color(TEXT_PRIMARY),
                    if let Some(lbl) = identity_label {
                        container(text(lbl).size(11).color(status_fg))
                            .padding(Padding::from([2, 8]))
                            .style(theme::pill_box(BG_ELEVATED, BORDER_SUBTLE, status_fg, 999.0))
                    } else {
                        container(space())
                    },
                ]
                .spacing(8)
                .align_y(Alignment::Center),
                text(status_desc).size(12).color(TEXT_MUTED),
            ]
            .spacing(3)
            .width(Length::Fill),
            id_actions,
        ]
        .spacing(12)
        .align_y(Alignment::Center),
    ]
    .spacing(14);

    // Formulario de inicio de sesión dual (Usuario y contraseña | Clave directa)
    let auth_tabs = row![
        button(
            row![
                icon(icons::user(), 13.0, if access.auth_tab == AuthTab::Credentials { TEXT_PRIMARY } else { TEXT_MUTED }),
                text("Usuario y contraseña").size(12),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([6, 12]))
        .style(theme::btn_nav(access.auth_tab == AuthTab::Credentials))
        .on_press(Message::AccessAuthTabChanged(AuthTab::Credentials)),
        button(
            row![
                icon(icons::key_round(), 13.0, if access.auth_tab == AuthTab::Key { TEXT_PRIMARY } else { TEXT_MUTED }),
                text("Clave directa").size(12),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([6, 12]))
        .style(theme::btn_nav(access.auth_tab == AuthTab::Key))
        .on_press(Message::AccessAuthTabChanged(AuthTab::Key)),
    ]
    .spacing(4);

    let auth_form: Element<'a, Message> = match access.auth_tab {
        AuthTab::Credentials => row![
            text_input("Usuario (ej. Soporte Técnico)", &access.username_input)
                .size(13)
                .padding(Padding::from([8, 10]))
                .style(theme::input_dark)
                .on_input(Message::AccessUsernameChanged)
                .on_submit(Message::AccessLoginSubmit)
                .width(Length::FillPortion(2)),
            text_input("Contraseña o clave", &access.password_input)
                .secure(!access.show_password)
                .size(13)
                .padding(Padding::from([8, 10]))
                .style(theme::input_dark)
                .on_input(Message::AccessPasswordChanged)
                .on_submit(Message::AccessLoginSubmit)
                .width(Length::FillPortion(2)),
            button(text(if access.show_password { "Ocultar" } else { "Ver" }).size(11))
                .padding(Padding::from([8, 10]))
                .style(theme::btn_secondary)
                .on_press(Message::AccessToggleShowPassword),
            button(text(if access.validating { "Validando..." } else { "Iniciar sesión" }).size(12))
                .padding(Padding::from([8, 16]))
                .style(theme::btn_primary)
                .on_press_maybe((!access.validating).then_some(Message::AccessLoginSubmit)),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into(),
        AuthTab::Key => row![
            text_input("Pega tu clave personal (rd_...)", &access.key_input)
                .secure(!access.show_key)
                .font(FONT_MONO)
                .size(13)
                .padding(Padding::from([8, 10]))
                .style(theme::input_dark)
                .on_input(Message::AccessKeyChanged)
                .on_submit(Message::AccessSaveKeySubmit)
                .width(Length::Fill),
            button(text(if access.show_key { "Ocultar" } else { "Ver" }).size(11))
                .padding(Padding::from([8, 10]))
                .style(theme::btn_secondary)
                .on_press(Message::AccessToggleShowKey),
            button(text(if access.validating { "Validando..." } else { "Guardar y validar" }).size(12))
                .padding(Padding::from([8, 16]))
                .style(theme::btn_primary)
                .on_press_maybe((!access.validating).then_some(Message::AccessSaveKeySubmit)),
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into(),
    };

    id_card_col = id_card_col.push(
        container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
    );
    id_card_col = id_card_col.push(auth_tabs);
    id_card_col = id_card_col.push(auth_form);

    let mut page = column![
        column![
            text("Roles y Accesos")
                .font(FONT_BOLD)
                .size(19)
                .color(TEXT_PRIMARY),
            text("Gestiona tu sesión, los operadores Junior/Senior y el consumo diario del servidor Relay.")
                .size(12)
                .color(TEXT_MUTED),
        ]
        .spacing(2),
        container(id_card_col)
            .padding(18)
            .width(Length::Fill)
            .style(theme::card_box),
    ]
    .spacing(16);

    // ========================= Panel Senior =========================
    if is_senior {
        // 1. Consumo diario del servidor Cloudflare (UTC)
        let usage_card = senior_usage_card(access);
        page = page.push(usage_card);

        // 2. Acceso rápido Bandeja del sistema
        let tray_card = container(
            row![
                column![
                    text("Bandeja del sistema (segundo plano)")
                        .font(FONT_SEMIBOLD)
                        .size(14)
                        .color(TEXT_PRIMARY),
                    text("Al ocultar RandyDesk sin sesiones abiertas, se libera la ventana GPU quedando en ~15 MB de RAM.")
                        .size(11)
                        .color(TEXT_MUTED),
                ]
                .spacing(3)
                .width(Length::Fill),
                toggler(minimize_to_tray)
                    .label("Minimizar al cerrar (X)")
                    .text_size(12)
                    .style(theme::toggler_obsidian)
                    .on_toggle(Message::ToggleMinimizeToTray),
                button(
                    row![
                        icon(icons::arrow_down_tray(), 13.0, COBALT_LIGHT),
                        text("Enviar a bandeja").size(12),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([7, 12]))
                .style(theme::btn_tinted(COBALT, COBALT_LIGHT, 8.0))
                .on_press(Message::HideToTray),
            ]
            .spacing(14)
            .align_y(Alignment::Center),
        )
        .padding(16)
        .width(Length::Fill)
        .style(theme::card_box);
        page = page.push(tray_card);

        // 3. Emitir nueva clave
        let mut create_col = column![
            text("Panel Senior — Emitir nueva clave")
                .font(FONT_SEMIBOLD)
                .size(14)
                .color(TEXT_PRIMARY),
            text("Crea credenciales individuales para operadores Junior o Senior. Podrán iniciar sesión con Nombre + Clave o con su Clave directa.")
                .size(11)
                .color(TEXT_MUTED),
            row![
                text_input("Nombre de usuario (ej. Soporte Técnico 2)", &access.new_label)
                    .size(12)
                    .padding(Padding::from([8, 10]))
                    .style(theme::input_dark)
                    .on_input(Message::AccessNewLabelChanged)
                    .on_submit(Message::AccessCreateUserSubmit)
                    .width(Length::FillPortion(2)),
                text_input("Clave personalizada (opcional)", &access.new_custom_key)
                    .size(12)
                    .padding(Padding::from([8, 10]))
                    .style(theme::input_dark)
                    .on_input(Message::AccessNewCustomKeyChanged)
                    .on_submit(Message::AccessCreateUserSubmit)
                    .width(Length::FillPortion(2)),
                pick_list(
                    ROLE_OPTIONS.as_slice(),
                    Some(access.new_role),
                    Message::AccessNewRoleChanged,
                )
                .text_size(12)
                .padding(Padding::from([7, 10]))
                .style(theme::pick_list_dark)
                .menu_style(theme::menu_dark),
                button(
                    row![
                        icon(icons::plus(), 13.0, TEXT_PRIMARY),
                        text(if access.creating_user { "Creando..." } else { "Crear clave" }).size(12),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([8, 14]))
                .style(theme::btn_primary)
                .on_press_maybe(
                    (!access.creating_user && !access.new_label.trim().is_empty())
                        .then_some(Message::AccessCreateUserSubmit)
                ),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10);

        if let Some(ref banner) = access.created_banner {
            create_col = create_col.push(
                container(
                    row![
                        column![
                            text(format!(
                                "Clave generada para {} ({}) — cópiala ahora:",
                                banner.label,
                                banner.role.to_uppercase()
                            ))
                            .size(12)
                            .color(EMERALD_LIGHT),
                            text(&banner.access_key)
                                .font(FONT_MONO)
                                .size(13)
                                .color(TEXT_PRIMARY),
                        ]
                        .spacing(3)
                        .width(Length::Fill),
                        button(
                            row![
                                icon(
                                    if banner.copied { icons::check() } else { icons::copy() },
                                    13.0,
                                    EMERALD_LIGHT,
                                ),
                                text(if banner.copied { "Copiada" } else { "Copiar" }).size(12),
                            ]
                            .spacing(6)
                            .align_y(Alignment::Center),
                        )
                        .padding(Padding::from([6, 12]))
                        .style(theme::btn_tinted(EMERALD, EMERALD_LIGHT, 7.0))
                        .on_press(Message::AccessCopyCreatedKey),
                        button(icon(icons::x_close(), 13.0, TEXT_MUTED))
                            .padding(5)
                            .style(theme::btn_ghost)
                            .on_press(Message::AccessDismissCreatedBanner),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .padding(12)
                .width(Length::Fill)
                .style(theme::alert_banner(EMERALD, EMERALD_LIGHT)),
            );
        }

        page = page.push(
            container(create_col)
                .padding(16)
                .width(Length::Fill)
                .style(theme::card_box),
        );

        // 4. Claves registradas
        let mut users_col = column![
            row![
                text(format!("Claves registradas ({})", access.users.len()))
                    .font(FONT_SEMIBOLD)
                    .size(14)
                    .color(TEXT_PRIMARY)
                    .width(Length::Fill),
                button(
                    row![
                        icon(icons::refresh(), 12.0, TEXT_SOFT),
                        text(if access.loading_admin { "Cargando..." } else { "Refrescar" }).size(11),
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([5, 10]))
                .style(theme::btn_secondary)
                .on_press_maybe((!access.loading_admin).then_some(Message::AccessAdminRefresh)),
            ]
            .align_y(Alignment::Center),
        ]
        .spacing(10);

        for user in &access.users {
            let is_busy = access.busy_user_id.as_deref() == Some(user.id.as_str());
            let confirming_del = access.confirm_delete_id.as_deref() == Some(user.id.as_str());
            let dot_col = if user.active { EMERALD } else { DANGER };
            let is_user_senior = user.role == "senior";

            let role_chip = container(
                text(if is_user_senior { "SENIOR" } else { "JUNIOR" })
                    .size(10)
                    .color(if is_user_senior { COBALT_LIGHT } else { EMERALD_LIGHT }),
            )
            .padding(Padding::from([2, 7]))
            .style(theme::pill_box(
                theme::with_alpha(if is_user_senior { COBALT } else { EMERALD }, 0.15),
                theme::with_alpha(if is_user_senior { COBALT } else { EMERALD }, 0.32),
                if is_user_senior { COBALT_LIGHT } else { EMERALD_LIGHT },
                999.0,
            ));

            let mut title_row = row![
                text(&user.label)
                    .font(FONT_SEMIBOLD)
                    .size(13)
                    .color(TEXT_PRIMARY),
                role_chip,
            ]
            .spacing(8)
            .align_y(Alignment::Center);

            if user.protected {
                title_row = title_row.push(
                    container(
                        row![
                            icon(icons::lock(), 10.0, COBALT_LIGHT),
                            text("PRINCIPAL · PROTEGIDO").size(10).color(COBALT_LIGHT),
                        ]
                        .spacing(4)
                        .align_y(Alignment::Center),
                    )
                    .padding(Padding::from([2, 7]))
                    .style(theme::pill_box(
                        theme::with_alpha(COBALT, 0.14),
                        theme::with_alpha(COBALT, 0.35),
                        COBALT_LIGHT,
                        999.0,
                    )),
                );
            } else if !user.active {
                title_row = title_row.push(
                    container(text("REVOCADA").size(10).color(DANGER_LIGHT))
                        .padding(Padding::from([2, 7]))
                        .style(theme::pill_box(
                            theme::with_alpha(DANGER, 0.14),
                            theme::with_alpha(DANGER, 0.32),
                            DANGER_LIGHT,
                            999.0,
                        )),
                );
            }

            let right_controls: Element<'a, Message> = if user.protected {
                container(
                    row![
                        icon(icons::lock(), 12.0, TEXT_MUTED),
                        text("Cuenta protegida · No eliminable").size(11).color(TEXT_MUTED),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([6, 10]))
                .style(theme::inset_box)
                .into()
            } else if confirming_del {
                row![
                    text("¿Eliminar permanente?").size(11).color(DANGER_LIGHT),
                    button(text("Confirmar").size(11))
                        .padding(Padding::from([5, 10]))
                        .style(theme::btn_tinted(DANGER, DANGER_LIGHT, 7.0))
                        .on_press_maybe((!is_busy).then_some(Message::AccessConfirmDeleteUser(user.id.clone()))),
                    button(text("Cancelar").size(11))
                        .padding(Padding::from([5, 10]))
                        .style(theme::btn_secondary)
                        .on_press(Message::AccessAskDeleteUser(None)),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .into()
            } else {
                let next_role = if is_user_senior { "junior" } else { "senior" };
                let role_btn_txt = if is_user_senior {
                    "Pasar a Junior"
                } else {
                    "Pasar a Senior"
                };
                row![
                    button(text(if user.active { "Revocar" } else { "Reactivar" }).size(11))
                        .padding(Padding::from([6, 10]))
                        .style(if user.active {
                            theme::btn_secondary
                        } else {
                            theme::btn_primary
                        })
                        .on_press_maybe(
                            (!is_busy).then_some(Message::AccessToggleUserActive(
                                user.id.clone(),
                                !user.active,
                            ))
                        ),
                    button(text(role_btn_txt).size(11))
                        .padding(Padding::from([6, 10]))
                        .style(theme::btn_secondary)
                        .on_press_maybe(
                            (!is_busy).then_some(Message::AccessToggleUserRole(
                                user.id.clone(),
                                next_role.to_string(),
                            ))
                        ),
                    button(icon(icons::trash(), 12.0, DANGER_LIGHT))
                        .padding(Padding::from([6, 8]))
                        .style(theme::btn_ghost)
                        .on_press_maybe(
                            (!is_busy).then_some(Message::AccessAskDeleteUser(Some(user.id.clone())))
                        ),
                ]
                .spacing(6)
                .align_y(Alignment::Center)
                .into()
            };

            let user_row = container(
                row![
                    container(space().width(8).height(8))
                        .style(theme::pill_box(dot_col, dot_col, dot_col, 999.0)),
                    column![
                        title_row,
                        text(format!(
                            "Último uso: {}",
                            format_relative_time(user.last_used_at)
                        ))
                        .size(11)
                        .color(TEXT_DIM),
                    ]
                    .spacing(3)
                    .width(Length::Fill),
                    right_controls,
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([10, 12]))
            .width(Length::Fill)
            .style(theme::inset_box);

            users_col = users_col.push(user_row);
        }

        page = page.push(
            container(users_col)
                .padding(16)
                .width(Length::Fill)
                .style(theme::card_box),
        );

        // 5. Políticas globales de red
        let policies_card = container(
            column![
                text("Políticas globales de red")
                    .font(FONT_SEMIBOLD)
                    .size(14)
                    .color(TEXT_PRIMARY),
                row![
                    column![
                        text("Exigir clave para conectarse (Clientes)").size(12).color(TEXT_BODY),
                        text("Solo operadores con clave Junior o Senior activa podrán iniciar sesiones remotas.")
                            .size(11)
                            .color(TEXT_MUTED),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    toggler(access.policy.require_client_auth)
                        .style(theme::toggler_obsidian)
                        .on_toggle_maybe(
                            (!access.saving_policy).then_some(Message::AccessTogglePolicyClient)
                        ),
                ]
                .align_y(Alignment::Center),
                container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
                row![
                    column![
                        text("Exigir clave para anunciarse (Hosts)").size(12).color(TEXT_BODY),
                        text("Restringe qué equipos pueden registrar su ID de 9 dígitos en el Relay.")
                            .size(11)
                            .color(TEXT_MUTED),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    toggler(access.policy.require_host_auth)
                        .style(theme::toggler_obsidian)
                        .on_toggle_maybe(
                            (!access.saving_policy).then_some(Message::AccessTogglePolicyHost)
                        ),
                ]
                .align_y(Alignment::Center),
            ]
            .spacing(12),
        )
        .padding(16)
        .width(Length::Fill)
        .style(theme::card_box);

        page = page.push(policies_card);
    }

    scrollable(container(page).padding(22).width(Length::Fill))
        .direction(theme::slim_vertical())
        .style(theme::scrollable_dark)
        .height(Length::Fill)
        .into()
}

fn senior_usage_card<'a>(access: &'a AccessUiState) -> Element<'a, Message> {
    let mut col = column![
        row![
            icon(icons::activity(), 15.0, COBALT_LIGHT),
            text("Consumo del servidor Cloudflare (cuota diaria UTC)")
                .font(FONT_SEMIBOLD)
                .size(14)
                .color(TEXT_PRIMARY)
                .width(Length::Fill),
            button(
                row![
                    icon(icons::refresh(), 12.0, TEXT_SOFT),
                    text(if access.loading_usage { "..." } else { "Actualizar" }).size(11),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([5, 10]))
            .style(theme::btn_secondary)
            .on_press_maybe((!access.loading_usage).then_some(Message::AccessAdminRefresh)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    ]
    .spacing(12);

    if let Some(ref usage) = access.server_usage {
        let (w_pct, w_lbl, w_bar, w_fg) =
            usage_pct_and_tone(usage.worker_requests_used, usage.worker_requests_limit);
        let (d_pct, d_lbl, d_bar, d_fg) =
            usage_pct_and_tone(usage.do_requests_used, usage.do_requests_limit);

        let w_rem = usage
            .worker_requests_limit
            .saturating_sub(usage.worker_requests_used);
        let d_rem = usage.do_requests_limit.saturating_sub(usage.do_requests_used);

        let meters = row![
            quota_meter_box(
                "Workers (solicitudes HTTP/WS)",
                w_pct,
                w_lbl,
                w_bar,
                w_fg,
                format!(
                    "{} / {}",
                    format_thousands(usage.worker_requests_used),
                    format_thousands(usage.worker_requests_limit)
                ),
                format!("Quedan {}", format_thousands(w_rem)),
            ),
            quota_meter_box(
                "Durable Objects (actividad)",
                d_pct,
                d_lbl,
                d_bar,
                d_fg,
                format!(
                    "{} / {}",
                    format_thousands(usage.do_requests_used),
                    format_thousands(usage.do_requests_limit)
                ),
                format!("Quedan {}", format_thousands(d_rem)),
            ),
        ]
        .spacing(12);

        let stats_row = row![
            stat_pill(format!("Sesiones Relay hoy: {}", usage.sessions_today), TEXT_SOFT),
            stat_pill(
                format!(
                    "Tráfico Relay hoy: {} (Ilimitado $0/GB)",
                    format_bytes(usage.relay_bytes_today)
                ),
                EMERALD_LIGHT,
            ),
            stat_pill(
                format!(
                    "Reinicio UTC: {}",
                    format_reset_countdown(usage.resets_in_secs)
                ),
                AMBER_LIGHT,
            ),
        ]
        .spacing(8);

        col = col.push(meters).push(stats_row);
    } else if let Some(ref err) = access.usage_error {
        col = col.push(text(format!("No se pudo consultar consumo: {err}")).size(12).color(AMBER_LIGHT));
    } else {
        col = col.push(text("Consultando consumo diario del servidor...").size(12).color(TEXT_MUTED));
    }

    container(col)
        .padding(16)
        .width(Length::Fill)
        .style(theme::card_box)
        .into()
}

fn quota_meter_box<'a>(
    title: &'a str,
    pct: f32,
    pct_label: String,
    bar_color: iced::Color,
    fg_color: iced::Color,
    ratio_text: String,
    remaining_text: String,
) -> Element<'a, Message> {
    container(
        column![
            row![
                text(title).size(12).color(TEXT_SOFT).width(Length::Fill),
                container(text(pct_label).font(FONT_MONO).size(11).color(fg_color))
                    .padding(Padding::from([2, 7]))
                    .style(theme::pill_box(
                        theme::with_alpha(bar_color, 0.14),
                        theme::with_alpha(bar_color, 0.34),
                        fg_color,
                        999.0,
                    )),
            ]
            .align_y(Alignment::Center),
            progress_bar(0.0..=100.0, pct)
                .girth(7.0)
                .style(theme::progress_bar_tone(bar_color)),
            row![
                text(ratio_text).font(FONT_MONO).size(11).color(TEXT_MUTED).width(Length::Fill),
                text(remaining_text).font(FONT_MONO).size(11).color(fg_color),
            ],
        ]
        .spacing(8),
    )
    .padding(12)
    .width(Length::Fill)
    .style(theme::inset_box)
    .into()
}

fn stat_pill<'a>(label: String, color: iced::Color) -> Element<'a, Message> {
    container(text(label).size(11).color(color))
        .padding(Padding::from([5, 10]))
        .style(theme::inset_box)
        .into()
}
