//! Barra lateral fija izquierda (264 px): tarjeta `Este equipo`, navegación y pie con actualizador.

use crate::icons::{self, icon};
use crate::state_ui::{Message, NavSection};
use crate::theme::{
    self, AMBER, AMBER_LIGHT, BG_ELEVATED, BORDER_SUBTLE, COBALT, COBALT_LIGHT, DANGER,
    DANGER_LIGHT, EMERALD, EMERALD_LIGHT, FONT_BOLD, FONT_MEDIUM, FONT_MONO, FONT_MONO_BOLD,
    FONT_SEMIBOLD, TEXT_DIM, TEXT_MUTED, TEXT_PRIMARY, TEXT_SOFT,
};
use iced::widget::{button, column, container, row, space, text};
use iced::{Alignment, Element, Length, Padding};
use randydesk_core::access::AccessIdentityDto;
use randydesk_core::actions::SettingsDto;
use randydesk_core::host_service::HostInfoDto;
use randydesk_core::installer::InstallStatusDto;
use randydesk_core::updater::UpdateStateDto;

/// Renderiza la barra lateral izquierda (264 px) con estado del host, navegación y actualizador.
#[allow(clippy::too_many_arguments)]
pub fn view<'a>(
    active_section: NavSection,
    host_info: Option<&'a HostInfoDto>,
    install_status: Option<&'a InstallStatusDto>,
    settings: Option<&'a SettingsDto>,
    identity: Option<&'a AccessIdentityDto>,
    update_state: Option<&'a UpdateStateDto>,
    copied_id: bool,
) -> Element<'a, Message> {
    let is_online = host_info.is_some_and(|h| h.running);
    let is_system = host_info.is_some_and(|h| h.is_system || h.service_status == "running");
    let relay_on = host_info.is_some_and(|h| h.relay_connected);
    let has_pin = host_info.is_some_and(|h| h.has_password);
    let active_clients = host_info.map(|h| h.active_clients).unwrap_or(0);
    let formatted_id = host_info
        .map(|h| h.formatted_id.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("--- --- ---");

    // Tarjeta "Este equipo"
    let status_dot_col = if is_online { EMERALD } else { TEXT_DIM };
    let status_pill = container(
        row![
            container(space().width(6).height(6)).style(theme::pill_box(
                status_dot_col,
                status_dot_col,
                status_dot_col,
                999.0
            )),
            text(if is_online { "En línea" } else { "Detenido" })
                .font(FONT_MEDIUM)
                .size(11),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([2, 8]))
    .style(theme::pill_box(
        if is_online {
            theme::with_alpha(EMERALD, 0.14)
        } else {
            BG_ELEVATED
        },
        if is_online {
            theme::with_alpha(EMERALD, 0.32)
        } else {
            BORDER_SUBTLE
        },
        if is_online { EMERALD_LIGHT } else { TEXT_MUTED },
        999.0,
    ));

    let id_box = container(
        row![
            text(formatted_id)
                .font(FONT_MONO_BOLD)
                .size(18)
                .color(TEXT_PRIMARY)
                .width(Length::Fill),
            button(icon(
                if copied_id { icons::check() } else { icons::copy() },
                14.0,
                if copied_id { EMERALD } else { TEXT_SOFT },
            ))
            .padding(Padding::from([5, 6]))
            .style(theme::btn_secondary)
            .on_press(Message::CopyLocalId),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([8, 11]))
    .width(Length::Fill)
    .style(theme::inset_box);

    let mut badges = row![].spacing(6).align_y(Alignment::Center);
    if is_system {
        badges = badges.push(badge_chip(
            icons::cpu(),
            "SYSTEM",
            COBALT,
            COBALT_LIGHT,
        ));
    }
    if relay_on {
        badges = badges.push(badge_chip(
            icons::wifi(),
            "Relay E2E",
            EMERALD,
            EMERALD_LIGHT,
        ));
    }
    if has_pin {
        badges = badges.push(badge_chip(icons::lock(), "PIN", AMBER, AMBER_LIGHT));
    }

    let mut host_card_col = column![
        row![
            text("ESTE EQUIPO")
                .font(FONT_SEMIBOLD)
                .size(10)
                .color(TEXT_MUTED),
            space().width(Length::Fill),
            status_pill,
        ]
        .align_y(Alignment::Center),
        id_box,
        badges,
    ]
    .spacing(10);

    if active_clients > 0 {
        let label = format!(
            "{active_clients} conectado{}",
            if active_clients > 1 { "s" } else { "" }
        );
        host_card_col = host_card_col.push(badge_chip(
            icons::user(),
            label,
            DANGER,
            DANGER_LIGHT,
        ));
    }

    if host_info.is_some_and(|h| h.service_needs_update) {
        host_card_col = host_card_col.push(
            button(text("Servicio SYSTEM requiere actualización →").size(11))
                .width(Length::Fill)
                .padding(Padding::from([6, 8]))
                .style(theme::btn_tinted(AMBER, AMBER_LIGHT, 7.0))
                .on_press(Message::SelectSection(NavSection::Settings)),
        );
    }

    if let Some(inst) = install_status.filter(|i| !i.running_from_installed) {
        let cta = if inst.installed {
            "Abrir versión instalada →"
        } else {
            "Instalar en Windows →"
        };
        host_card_col = host_card_col.push(
            button(
                row![
                    icon(icons::download(), 12.0, COBALT_LIGHT),
                    text(cta).size(11).color(COBALT_LIGHT),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(Padding::from([6, 8]))
            .style(theme::btn_tinted(COBALT, COBALT_LIGHT, 7.0))
            .on_press(Message::SelectSection(NavSection::Settings)),
        );
    }

    let host_card = container(
        column![
            container(space().width(Length::Fill).height(1.5))
                .width(Length::Fill)
                .style(theme::card_top_accent_bar),
            container(host_card_col).padding(13).width(Length::Fill),
        ],
    )
    .clip(true)
    .width(Length::Fill)
    .style(theme::card_box);

    // Navegación vertical
    let (role_text, role_accent, role_fg) = match identity {
        Some(id) if id.authenticated && !id.revoked && id.role.as_deref() == Some("senior") => {
            ("SENIOR", COBALT, COBALT_LIGHT)
        }
        Some(id) if id.authenticated && !id.revoked && id.role.as_deref() == Some("junior") => {
            ("JUNIOR", EMERALD, EMERALD_LIGHT)
        }
        _ => ("SIN CLAVE", BG_ELEVATED, TEXT_MUTED),
    };

    let nav_hosts = nav_button(
        NavSection::Hosts,
        active_section == NavSection::Hosts,
        icons::monitor(),
        "Equipos",
        None,
    );
    let nav_access = nav_button(
        NavSection::Access,
        active_section == NavSection::Access,
        icons::shield_check(),
        "Roles y Accesos",
        Some((role_text, role_accent, role_fg)),
    );
    let nav_settings = nav_button(
        NavSection::Settings,
        active_section == NavSection::Settings,
        icons::settings(),
        "Ajustes",
        None,
    );

    let nav_col = column![nav_hosts, nav_access, nav_settings].spacing(4);

    // Pie de barra lateral: versión, E2E y actualizador
    let version = settings
        .map(|s| s.version.as_str())
        .unwrap_or(env!("CARGO_PKG_VERSION"));

    let e2e_badge = container(
        row![
            icon(icons::lock(), 10.0, EMERALD_LIGHT),
            text("E2E").font(FONT_MONO).size(10).color(EMERALD_LIGHT),
        ]
        .spacing(4)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([2, 6]))
    .style(theme::pill_box(
        theme::with_alpha(EMERALD, 0.11),
        theme::with_alpha(EMERALD, 0.28),
        EMERALD_LIGHT,
        5.0,
    ));

    let update_el: Element<'a, Message> = match update_state.map(|u| u.kind.as_str()) {
        Some("checking") => row![
            icon(icons::refresh(), 12.0, COBALT_LIGHT),
            text("Buscando...").size(11).color(COBALT_LIGHT),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into(),
        Some("available") => {
            let ver = update_state
                .and_then(|u| u.version.as_deref())
                .unwrap_or("nueva");
            button(
                row![
                    icon(icons::download(), 13.0, AMBER_LIGHT),
                    text(format!("Actualizar a v{ver}")).size(11).color(AMBER_LIGHT),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([4, 6]))
            .style(theme::btn_tinted(AMBER, AMBER_LIGHT, 6.0))
            .on_press(Message::ApplyUpdateNow)
            .into()
        }
        Some("downloading") => {
            let pct = update_state.and_then(|u| u.percent).unwrap_or(0);
            row![
                icon(icons::refresh(), 12.0, COBALT),
                text(format!("Descargando {pct}%")).size(11).color(COBALT_LIGHT),
            ]
            .spacing(6)
            .align_y(Alignment::Center)
            .into()
        }
        Some("applying") => row![
            icon(icons::refresh(), 12.0, COBALT),
            text("Aplicando...").size(11).color(COBALT_LIGHT),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into(),
        Some("error") => button(
            row![
                icon(icons::refresh(), 12.0, DANGER_LIGHT),
                text("Reintentar act.").size(11).color(DANGER_LIGHT),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([3, 4]))
        .style(theme::btn_ghost)
        .on_press(Message::CheckUpdateNow(false))
        .into(),
        other => {
            let label = if other == Some("up_to_date") {
                "Al día"
            } else {
                "Buscar act."
            };
            button(
                row![
                    icon(icons::refresh(), 12.0, TEXT_MUTED),
                    text(label).size(11).color(TEXT_MUTED),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([3, 4]))
            .style(theme::btn_ghost)
            .on_press(Message::CheckUpdateNow(false))
            .into()
        }
    };

    let footer = column![
        container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
        row![
            text(format!("RandyDesk v{version}"))
                .font(FONT_MEDIUM)
                .size(12)
                .color(TEXT_SOFT),
            space().width(Length::Fill),
            e2e_badge,
        ]
        .align_y(Alignment::Center),
        update_el,
    ]
    .spacing(8);

    container(
        column![
            host_card,
            nav_col,
            space().height(Length::Fill),
            footer,
        ]
        .spacing(16),
    )
    .width(264)
    .height(Length::Fill)
    .padding(14)
    .style(theme::sidebar_box)
    .into()
}

fn badge_chip<'a>(
    handle: iced::widget::svg::Handle,
    label: impl Into<String>,
    accent: iced::Color,
    fg: iced::Color,
) -> Element<'a, Message> {
    container(
        row![
            icon(handle, 10.0, fg),
            text(label.into()).font(FONT_SEMIBOLD).size(10).color(fg)
        ]
            .spacing(4)
            .align_y(Alignment::Center),
    )
    .padding(Padding::from([2, 6]))
    .style(theme::pill_box(
        theme::with_alpha(accent, 0.14),
        theme::with_alpha(accent, 0.28),
        fg,
        6.0,
    ))
    .into()
}

fn nav_button<'a>(
    section: NavSection,
    active: bool,
    handle: iced::widget::svg::Handle,
    label: &'a str,
    badge: Option<(&'a str, iced::Color, iced::Color)>,
) -> Element<'a, Message> {
    let icon_tint = if active { COBALT } else { TEXT_DIM };
    let mut content = row![
        icon(handle, 15.0, icon_tint),
        text(label).font(if active { FONT_SEMIBOLD } else { FONT_MEDIUM }).size(13),
        space().width(Length::Fill),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    if let Some((badge_txt, accent, fg)) = badge {
        let bg = if accent == BG_ELEVATED {
            BG_ELEVATED
        } else {
            theme::with_alpha(accent, 0.15)
        };
        let border = if accent == BG_ELEVATED {
            BORDER_SUBTLE
        } else {
            theme::with_alpha(accent, 0.32)
        };
        content = content.push(
            container(text(badge_txt).font(FONT_BOLD).size(9).color(fg))
                .padding(Padding::from([2, 6]))
                .style(theme::pill_box(bg, border, fg, 5.0)),
        );
    }

    button(content)
        .width(Length::Fill)
        .padding(Padding::from([9, 11]))
        .style(theme::btn_nav(active))
        .on_press(Message::SelectSection(section))
        .into()
}
