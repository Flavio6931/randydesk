//! Overlays globales: widget flotante de Chat local (`Chat con soporte`), Toasts y Pantalla de actualización obligatoria.

use crate::format::format_chat_time;
use crate::icons::{self, icon};
use crate::state_ui::{Message, ToastItem, ToastKind};
use crate::theme::{
    self, AMBER, AMBER_LIGHT, BORDER_STRONG, COBALT, COBALT_LIGHT, DANGER, DANGER_LIGHT, EMERALD,
    EMERALD_LIGHT, FONT_BOLD, FONT_MONO, FONT_SEMIBOLD, TEXT_BODY, TEXT_DIM, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SOFT,
};
use iced::widget::{button, column, container, progress_bar, row, scrollable, space, text, text_input};
use iced::{Alignment, Color, Element, Length, Padding};
use randydesk_core::updater::UpdateStateDto;
use randydesk_host::chat::ChatEntry;

/// Renderiza la pila de toasts flotante en la esquina superior derecha.
pub fn toast_overlay<'a>(toasts: &'a [ToastItem]) -> Element<'a, Message> {
    if toasts.is_empty() {
        return space().into();
    }

    let mut stack = column![].spacing(8).width(350);
    for t in toasts {
        let (accent, fg) = match t.kind {
            ToastKind::Success => (EMERALD, EMERALD_LIGHT),
            ToastKind::Error => (DANGER, DANGER_LIGHT),
            ToastKind::Warning => (AMBER, AMBER_LIGHT),
            ToastKind::Info => (COBALT, COBALT_LIGHT),
        };
        let card = container(
            row![
                container(space().width(4).height(24)).style(theme::pill_box(
                    accent, accent, accent, 999.0
                )),
                text(&t.message).size(12).color(fg).width(Length::Fill),
                button(icon(icons::x_close(), 12.0, TEXT_MUTED))
                    .padding(Padding::from([2, 4]))
                    .style(theme::btn_ghost)
                    .on_press(Message::DismissToast(t.id)),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([10, 12]))
        .width(350)
        .style(theme::glass_panel);

        stack = stack.push(card);
    }

    container(stack)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .align_y(Alignment::Start)
        .padding(Padding {
            top: 54.0,
            right: 16.0,
            bottom: 0.0,
            left: 0.0,
        })
        .into()
}

/// Widget flotante abajo a la derecha para el chat en vivo del equipo local que recibe soporte.
pub fn host_chat_overlay<'a>(
    messages: &'a [ChatEntry],
    open: bool,
    unread: usize,
    active_clients: usize,
    draft: &'a str,
    sending: bool,
) -> Element<'a, Message> {
    if messages.is_empty() && !open {
        return space().into();
    }

    let widget: Element<'a, Message> = if !open {
        let mut pill_row = row![
            icon(icons::message_square(), 15.0, COBALT_LIGHT),
            text(format!("Chat con soporte ({})", messages.len()))
                .size(12)
                .color(TEXT_BODY),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        if active_clients > 0 {
            pill_row = pill_row.push(
                container(space().width(7).height(7))
                    .style(theme::pill_box(EMERALD, EMERALD, EMERALD, 999.0)),
            );
        }
        if unread > 0 {
            let badge_txt = if unread > 99 {
                "99+".to_string()
            } else {
                unread.to_string()
            };
            pill_row = pill_row.push(
                container(text(badge_txt).font(FONT_MONO).size(10).color(TEXT_PRIMARY))
                    .padding(Padding::from([2, 6]))
                    .style(theme::pill_box(DANGER, DANGER, TEXT_PRIMARY, 999.0)),
            );
        }

        button(pill_row)
            .padding(Padding::from([9, 14]))
            .style(theme::btn_secondary)
            .on_press(Message::HostChatToggleOpen(true))
            .into()
    } else {
        let status_dot = if active_clients > 0 { EMERALD } else { TEXT_DIM };
        let status_txt = if active_clients > 0 {
            "Técnico en línea"
        } else {
            "Historial de mensajes"
        };

        let header = row![
            container(icon(icons::message_square(), 14.0, COBALT_LIGHT))
                .padding(6)
                .style(theme::pill_box(
                    theme::with_alpha(COBALT, 0.15),
                    theme::with_alpha(COBALT, 0.30),
                    COBALT_LIGHT,
                    8.0,
                )),
            column![
                text("Chat con soporte")
                    .font(FONT_SEMIBOLD)
                    .size(13)
                    .color(TEXT_PRIMARY),
                row![
                    container(space().width(6).height(6))
                        .style(theme::pill_box(status_dot, status_dot, status_dot, 999.0)),
                    text(status_txt)
                        .size(10)
                        .color(if active_clients > 0 { EMERALD_LIGHT } else { TEXT_MUTED }),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            ]
            .spacing(2)
            .width(Length::Fill),
            button(icon(icons::trash(), 13.0, TEXT_MUTED))
                .padding(6)
                .style(theme::btn_ghost)
                .on_press_maybe((!messages.is_empty()).then_some(Message::HostChatClear)),
            button(icon(icons::minus(), 14.0, TEXT_MUTED))
                .padding(6)
                .style(theme::btn_ghost)
                .on_press(Message::HostChatToggleOpen(false)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let mut list_col = column![].spacing(10).padding(Padding::from([10, 12]));
        if messages.is_empty() {
            list_col = list_col.push(
                container(
                    column![
                        text("Sin mensajes activos").size(12).color(TEXT_SOFT),
                        text("Los mensajes del técnico aparecerán aquí automáticamente.")
                            .size(11)
                            .color(TEXT_MUTED),
                    ]
                    .spacing(4)
                    .align_x(Alignment::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([40, 12]))
                .center_x(Length::Fill),
            );
        } else {
            for msg in messages {
                let is_self = !msg.from_remote;
                let sender = if is_self {
                    "Tú"
                } else if !msg.sender.trim().is_empty() {
                    msg.sender.trim()
                } else {
                    "Soporte"
                };
                let time_str = format_chat_time(msg.timestamp_unix);

                let bubble = container(text(&msg.text).size(12).color(if is_self {
                    TEXT_PRIMARY
                } else {
                    TEXT_BODY
                }))
                .padding(Padding::from([7, 11]))
                .max_width(250)
                .style(theme::pill_box(
                    if is_self {
                        Color::from_rgb8(0x25, 0x63, 0xEB)
                    } else {
                        Color::from_rgb8(0x1A, 0x20, 0x2E)
                    },
                    if is_self {
                        Color::TRANSPARENT
                    } else {
                        BORDER_STRONG
                    },
                    TEXT_PRIMARY,
                    12.0,
                ));

                let meta = row![
                    text(sender).size(10).color(TEXT_SOFT),
                    text(time_str).font(FONT_MONO).size(10).color(TEXT_DIM),
                ]
                .spacing(6);

                let entry_col = column![meta, bubble]
                    .spacing(3)
                    .align_x(if is_self { Alignment::End } else { Alignment::Start })
                    .width(Length::Fill);

                list_col = list_col.push(entry_col);
            }
        }

        let input_row = row![
            text_input("Responder a soporte...", draft)
                .on_input(Message::HostChatDraftChanged)
                .on_submit(Message::HostChatSendReply)
                .padding(Padding::from([8, 10]))
                .size(12)
                .style(theme::input_dark)
                .width(Length::Fill),
            button(icon(icons::send(), 14.0, TEXT_PRIMARY))
                .padding(Padding::from([8, 10]))
                .style(theme::btn_primary)
                .on_press_maybe((!sending && !draft.trim().is_empty()).then_some(Message::HostChatSendReply)),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        container(
            column![
                container(header).padding(Padding::from([10, 12])),
                container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
                scrollable(list_col)
                    .direction(theme::slim_vertical())
                    .style(theme::scrollable_dark)
                    .height(Length::Fill),
                container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
                container(input_row).padding(Padding::from([8, 10])),
            ]
            .height(Length::Fill),
        )
        .width(340)
        .height(420)
        .style(theme::glass_panel)
        .into()
    };

    container(widget)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .align_y(Alignment::End)
        .padding(16)
        .into()
}

/// Pantalla bloqueante de actualización obligatoria (descarga SHA-256 verificada).
pub fn mandatory_update_overlay<'a>(
    update: &'a UpdateStateDto,
    current_version: &'a str,
) -> Element<'a, Message> {
    let is_busy = matches!(update.kind.as_str(), "downloading" | "applying");
    let pct: f32 = if update.kind == "applying" {
        100.0
    } else {
        (update.percent.unwrap_or(0).min(100)) as f32
    };
    let next_ver = update.version.as_deref().unwrap_or("nueva");

    let mut card_col = column![
        container(icon(icons::shield_check(), 28.0, COBALT))
            .padding(14)
            .style(theme::pill_box(
                theme::with_alpha(COBALT, 0.14),
                theme::with_alpha(COBALT, 0.30),
                COBALT,
                14.0,
            )),
        text("Actualización obligatoria disponible")
            .font(FONT_BOLD)
            .size(18)
            .color(TEXT_PRIMARY),
        text("Para mantener compatibilidad con el protocolo E2E y la seguridad del sistema, es necesario actualizar RandyDesk antes de continuar.")
            .size(12)
            .color(TEXT_MUTED),
        container(
            row![
                text(format!("v{current_version}")).font(FONT_MONO).size(13).color(TEXT_MUTED),
                text("→").font(FONT_MONO).size(13).color(COBALT),
                text(format!("v{next_ver}")).font(FONT_MONO).size(13).color(EMERALD),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([8, 16]))
        .style(theme::inset_box),
    ]
    .spacing(12)
    .align_x(Alignment::Center);

    if is_busy {
        let status_label = if update.kind == "downloading" {
            "Descargando paquete oficial..."
        } else {
            "Aplicando actualización y reiniciando..."
        };
        card_col = card_col.push(
            column![
                row![
                    text(status_label).size(12).color(TEXT_SOFT),
                    space().width(Length::Fill),
                    text(format!("{}%", pct.round() as u32))
                        .font(FONT_MONO)
                        .size(12)
                        .color(COBALT_LIGHT),
                ],
                progress_bar(0.0..=100.0, pct)
                    .girth(8.0)
                    .style(theme::progress_bar_tone(COBALT)),
            ]
            .spacing(6)
            .width(Length::Fill),
        );
    }

    if update.kind == "error" {
        let err_msg = update
            .error
            .as_deref()
            .unwrap_or("No se pudo completar la descarga.");
        card_col = card_col.push(
            container(
                row![
                    icon(icons::alert_triangle(), 15.0, DANGER),
                    text(err_msg).size(12).color(DANGER_LIGHT),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding(10)
            .width(Length::Fill)
            .style(theme::alert_banner(DANGER, DANGER_LIGHT)),
        );
    }

    let mut actions_row = row![
        button(
            row![
                icon(icons::download(), 15.0, TEXT_PRIMARY),
                text(if is_busy { "Actualizando..." } else { "Actualizar ahora" }).size(13),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([10, 18]))
        .width(Length::Fill)
        .style(theme::btn_primary)
        .on_press_maybe((!is_busy).then_some(Message::ApplyUpdateNow)),
    ]
    .spacing(10)
    .width(Length::Fill);

    if update.kind == "error" {
        actions_row = actions_row.push(
            button(text("Reintentar").size(13))
                .padding(Padding::from([10, 14]))
                .style(theme::btn_secondary)
                .on_press(Message::CheckUpdateNow(false)),
        );
    }

    card_col = card_col.push(actions_row);

    let dialog = container(card_col)
        .width(460)
        .padding(26)
        .style(theme::glass_panel);

    container(dialog)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(theme::modal_backdrop)
        .into()
}
