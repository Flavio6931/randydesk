//! Barra de título personalizada sin bordes (42 px) con pestañas de sesión, insignia de rol y controles nativos.

use crate::icons::{self, icon, portal_r_logo};
use crate::state_ui::{ActiveTab, Message, SessionTab};
use crate::theme::{
    self, AMBER, BG_ELEVATED, BORDER_SUBTLE, COBALT, COBALT_LIGHT, DANGER, DANGER_LIGHT, EMERALD,
    EMERALD_LIGHT, FONT_BOLD, FONT_MEDIUM, FONT_SEMIBOLD, TEXT_DIM, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SOFT,
};
use iced::widget::{button, container, mouse_area, row, scrollable, space, text};
use iced::{Alignment, Element, Length, Padding};
use randydesk_core::access::AccessIdentityDto;

/// Renderiza la barra superior de 42 px de RandyDesk.
pub fn view<'a>(
    active_tab: &'a ActiveTab,
    sessions: &'a [SessionTab],
    identity: Option<&'a AccessIdentityDto>,
    maximized: bool,
    minimize_to_tray: bool,
) -> Element<'a, Message> {
    let brand = mouse_area(
        row![
            portal_r_logo(20.0),
            text("RandyDesk")
                .font(FONT_SEMIBOLD)
                .size(13)
                .color(TEXT_PRIMARY),
        ]
        .spacing(10)
        .align_y(Alignment::Center)
        .padding(Padding::from([0, 12])),
    )
    .on_press(Message::DragWindow)
    .on_double_click(Message::ToggleMaximizeWindow);

    let home_active = *active_tab == ActiveTab::Home;
    let home_btn = button(
        row![
            icon(icons::home(), 13.0, if home_active { TEXT_PRIMARY } else { TEXT_MUTED }),
            text("Inicio").font(FONT_MEDIUM).size(12),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([5, 11]))
    .style(theme::btn_tab(home_active, false))
    .on_press(Message::SelectHome);

    let mut tabs_row = row![home_btn].spacing(4).align_y(Alignment::Center);

    for sess in sessions {
        let is_active = *active_tab == ActiveTab::Session(sess.session_id.clone());
        let dot_color = match sess.state.status.as_str() {
            "connected" => EMERALD,
            "disconnected" => DANGER,
            _ => AMBER,
        };
        let dot = container(space().width(7).height(7))
            .style(theme::pill_box(dot_color, dot_color, dot_color, 999.0));

        let sid_sel = sess.session_id.clone();
        let sid_close = sess.session_id.clone();

        let close_x = button(icon(icons::x_close(), 11.0, TEXT_DIM))
            .padding(Padding::from([2, 4]))
            .style(theme::btn_ghost)
            .on_press(Message::CloseSession(sid_close));

        let title_str = if sess.title.chars().count() > 22 {
            let truncated: String = sess.title.chars().take(21).collect();
            format!("{truncated}…")
        } else {
            sess.title.clone()
        };

        let tab_btn = button(
            row![
                dot,
                text(title_str).font(FONT_MEDIUM).size(12),
                close_x,
            ]
            .spacing(7)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([3, 8]))
        .style(theme::btn_tab(is_active, true))
        .on_press(Message::SelectSession(sid_sel));

        tabs_row = tabs_row.push(tab_btn);
    }

    let tabs_scroll = scrollable(tabs_row)
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::new().width(0).scroller_width(0),
        ))
        .width(Length::Shrink);

    // Región elástica para arrastrar / maximizar con doble clic
    let drag_spacer = mouse_area(container(space().width(Length::Fill).height(42.0)))
        .on_press(Message::DragWindow)
        .on_double_click(Message::ToggleMaximizeWindow);

    // Píldora de rol clicable
    let (role_label, role_icon, role_accent, role_text) = match identity {
        Some(id) if id.authenticated && !id.revoked && id.role.as_deref() == Some("senior") => {
            ("SENIOR", icons::shield_check(), COBALT, COBALT_LIGHT)
        }
        Some(id) if id.authenticated && !id.revoked && id.role.as_deref() == Some("junior") => {
            ("JUNIOR", icons::shield(), EMERALD, EMERALD_LIGHT)
        }
        Some(id) if id.revoked => ("REVOCADA", icons::key_round(), DANGER, DANGER_LIGHT),
        _ => ("SIN CLAVE", icons::key_round(), BORDER_SUBTLE, TEXT_SOFT),
    };

    let role_pill = button(
        row![
            icon(role_icon, 12.0, role_text),
            text(role_label).font(FONT_BOLD).size(11).color(role_text),
        ]
        .spacing(5)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([4, 10]))
    .style(theme::btn_tinted(
        if role_accent == BORDER_SUBTLE { BG_ELEVATED } else { role_accent },
        role_text,
        999.0,
    ))
    .on_press(Message::SelectSection(crate::state_ui::NavSection::Access));

    // Controles nativos Windows: Bandeja, Minimizar, Maximizar/Restaurar, Cerrar
    let tray_btn = button(icon(icons::arrow_down_tray(), 14.0, TEXT_MUTED))
        .width(40)
        .height(42)
        .padding(Padding::from([12, 13]))
        .style(theme::btn_titlebar_ctrl)
        .on_press(Message::HideToTray);

    let min_btn = button(icon(icons::minus(), 14.0, TEXT_MUTED))
        .width(42)
        .height(42)
        .padding(Padding::from([12, 14]))
        .style(theme::btn_titlebar_ctrl)
        .on_press(Message::MinimizeWindow);

    let max_btn = button(icon(
        if maximized { icons::copy() } else { icons::square() },
        12.0,
        TEXT_MUTED,
    ))
    .width(42)
    .height(42)
    .padding(Padding::from([13, 15]))
    .style(theme::btn_titlebar_ctrl)
    .on_press(Message::ToggleMaximizeWindow);

    let close_btn = button(icon(
        icons::x_close(),
        15.0,
        if minimize_to_tray { TEXT_SOFT } else { TEXT_MUTED },
    ))
    .width(46)
    .height(42)
    .padding(Padding::from([12, 15]))
    .style(theme::btn_titlebar_close)
    .on_press(Message::CloseOrHideWindow);

    container(
        row![
            brand,
            tabs_scroll,
            drag_spacer,
            container(role_pill).padding(Padding::from([0, 8])),
            tray_btn,
            min_btn,
            max_btn,
            close_btn,
        ]
        .align_y(Alignment::Center)
        .height(42.0),
    )
    .width(Length::Fill)
    .height(42.0)
    .style(theme::titlebar_box)
    .into()
}
