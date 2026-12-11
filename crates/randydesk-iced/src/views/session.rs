//! Vista de sesión remota con canvas GPU `wgpu`, barra flotante 2.0, banner UIPI, Drag & Drop, gestor de archivos y chat técnico.

use crate::format::{codec_label, format_bytes, format_chat_time, format_eta};
use crate::icons::{self, icon};
use crate::remote_canvas::{RemoteCanvasProgram, ZoomMode};
use crate::state_ui::{Message, SessionPopover, SessionTab};
use crate::theme::{
    self, AMBER, AMBER_LIGHT, BG_ELEVATED, BORDER_STRONG, COBALT, COBALT_LIGHT, DANGER,
    DANGER_LIGHT, EMERALD, EMERALD_LIGHT, FONT_MONO, TEXT_BODY, TEXT_DIM, TEXT_MUTED, TEXT_PRIMARY,
    TEXT_SOFT,
};
use iced::widget::{
    button, column, container, progress_bar, row, scrollable, shader, slider, space, stack, text,
    text_input,
};
use iced::{Alignment, Color, Element, Length, Padding};
use randydesk_proto::CodecKind;

const QUICK_SUPPORT_CHIPS: [&str; 3] = [
    "Acepta la ventana de permisos",
    "Un momento, estoy revisando",
    "Listo, ya puedes usar tu PC",
];

/// Renderiza la sesión remota completa (canvas GPU + HUD flotante + popovers + cajón de archivos + chat técnico).
pub fn view<'a>(sess: &'a SessionTab) -> Element<'a, Message> {
    let sid = sess.session_id.clone();
    let input_blocked = sess.file_drawer.open
        || sess.chat_open
        || sess.popover != SessionPopover::None
        || sess.state.status != "connected";

    let canvas_widget = shader(RemoteCanvasProgram {
        session_id: sid.clone(),
        shared: sess.shared.clone(),
        frame_w: sess.state.width,
        frame_h: sess.state.height,
        frame_seq: sess.frame_seq,
        cursor_css: sess.state.cursor.clone(),
        zoom_mode: sess.zoom_mode,
        view_only: sess.view_only,
        input_blocked,
    })
    .width(Length::Fill)
    .height(Length::Fill);

    let canvas_el: Element<'a, Message> = Element::from(canvas_widget).map({
        let sid_map = sid.clone();
        move |ev| Message::SessionCanvasEvent(sid_map.clone(), ev)
    });

    let mut layers = stack![container(canvas_el)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(theme::canvas_box)];

    // Overlay de estado cuando está conectando / desconectado / error de contraseña
    if sess.state.status != "connected" {
        layers = layers.push(status_overlay(sess));
    }

    // Barra flotante superior + banner UIPI + popovers
    layers = layers.push(floating_hud_layer(sess));

    // Tarjeta flotante de transferencias activas (abajo a la derecha cuando el drawer de archivos está cerrado)
    let active_transfers: Vec<_> = sess
        .state
        .transfers
        .iter()
        .filter(|t| t.status == "active" || t.status == "pending")
        .collect();
    if !sess.file_drawer.open && !sess.chat_open && !active_transfers.is_empty() {
        layers = layers.push(active_transfers_overlay(&sid, &active_transfers));
    }

    // Overlay de arrastrar y soltar archivos sobre la sesión
    if sess.drag_hover_files > 0 {
        let drop_msg = if sess.drag_hover_files == 1 {
            "Suelta el archivo para enviarlo justo bajo el cursor remoto"
        } else {
            "Suelta los archivos para enviarlos al equipo remoto"
        };
        let drop_card = container(
            column![
                icon(icons::upload(), 28.0, COBALT_LIGHT),
                text(drop_msg).size(15).color(TEXT_PRIMARY),
                text("Se copiarán automáticamente en la ventana, carpeta, Escritorio o Papelera destino.")
                    .size(12)
                    .color(TEXT_MUTED),
            ]
            .spacing(8)
            .align_x(Alignment::Center),
        )
        .padding(24)
        .style(theme::glass_panel);

        layers = layers.push(
            container(drop_card)
                .width(Length::Fill)
                .height(Length::Fill)
                .center_x(Length::Fill)
                .center_y(Length::Fill)
                .style(theme::modal_backdrop),
        );
    }

    // Cajón lateral de archivos (460 px derecha)
    if sess.file_drawer.open {
        layers = layers.push(file_manager_drawer(sess));
    }

    // Panel lateral de chat técnico (340 px derecha)
    if sess.chat_open {
        layers = layers.push(session_chat_panel(sess));
    }

    layers.width(Length::Fill).height(Length::Fill).into()
}

fn status_overlay<'a>(sess: &'a SessionTab) -> Element<'a, Message> {
    let sid = sess.session_id.clone();
    let is_auth_err = sess.state.error.as_deref().is_some_and(|e| {
        let low = e.to_lowercase();
        low.contains("contraseña") || low.contains("password") || low.contains("pin")
    });

    let mut card_col = column![
        icon(
            if sess.state.status == "disconnected" {
                icons::alert_triangle()
            } else {
                icons::wifi()
            },
            26.0,
            if sess.state.status == "disconnected" {
                DANGER
            } else {
                COBALT_LIGHT
            },
        ),
        text(if sess.state.status == "disconnected" {
            "Sesión finalizada"
        } else {
            "Conectando al equipo remoto..."
        })
        .size(16)
        .color(TEXT_PRIMARY),
        text(&sess.title).font(FONT_MONO).size(12).color(TEXT_MUTED),
    ]
    .spacing(8)
    .align_x(Alignment::Center);

    if let Some(ref err) = sess.state.error {
        card_col = card_col.push(
            container(text(err).size(12).color(DANGER_LIGHT))
                .padding(10)
                .width(Length::Fill)
                .style(theme::alert_banner(DANGER, DANGER_LIGHT)),
        );
    }

    if is_auth_err {
        let sid_in = sid.clone();
        let sid_sub = sid.clone();
        card_col = card_col.push(
            row![
                text_input("Ingresa contraseña / PIN...", &sess.inline_password)
                    .secure(true)
                    .size(12)
                    .padding(Padding::from([8, 10]))
                    .style(theme::input_dark)
                    .on_input(move |v| Message::SessionInlinePasswordChanged(sid_in.clone(), v))
                    .on_submit(Message::SessionReconnectWithInlinePassword(sid_sub.clone()))
                    .width(Length::Fill),
                button(text("Reintentar").size(12))
                    .padding(Padding::from([8, 14]))
                    .style(theme::btn_primary)
                    .on_press(Message::SessionReconnectWithInlinePassword(sid.clone())),
            ]
            .spacing(8)
            .width(Length::Fill),
        );
    }

    card_col = card_col.push(
        button(text("Cerrar pestaña").size(12))
            .padding(Padding::from([7, 14]))
            .style(theme::btn_secondary)
            .on_press(Message::CloseSession(sid)),
    );

    container(container(card_col).width(400).padding(22).style(theme::glass_panel))
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(theme::modal_backdrop)
        .into()
}

fn floating_hud_layer<'a>(sess: &'a SessionTab) -> Element<'a, Message> {
    let sid = sess.session_id.clone();

    let (trans_label, trans_accent, trans_fg) = if sess.state.transport.contains("P2P")
        || sess.state.transport.contains("LAN")
        || sess.state.transport.contains("QUIC")
    {
        (sess.state.transport.as_str(), EMERALD, EMERALD_LIGHT)
    } else if sess.state.transport.contains("Relay") {
        ("Relay E2E", COBALT, COBALT_LIGHT)
    } else {
        ("Conectando", AMBER, AMBER_LIGHT)
    };

    let transport_pill = container(text(trans_label).size(11).color(trans_fg))
        .padding(Padding::from([3, 9]))
        .style(theme::pill_box(
            theme::with_alpha(trans_accent, 0.16),
            theme::with_alpha(trans_accent, 0.34),
            trans_fg,
            999.0,
        ));

    let rtt_txt = sess
        .state
        .rtt_ms
        .map(|ms| format!("{ms} ms"))
        .unwrap_or_else(|| "— ms".to_string());
    let fps_txt = format!("{} FPS", sess.state.fps.round() as u32);
    let codec_badge = container(
        text(codec_label(sess.codec))
            .font(FONT_MONO)
            .size(10)
            .color(TEXT_PRIMARY),
    )
    .padding(Padding::from([2, 6]))
    .style(theme::pill_box(BG_ELEVATED, BORDER_STRONG, TEXT_PRIMARY, 5.0));

    let bar: Element<'a, Message> = if !sess.bar_expanded {
        container(
            row![
                transport_pill,
                text(rtt_txt).font(FONT_MONO).size(11).color(TEXT_SOFT),
                text(fps_txt).font(FONT_MONO).size(11).color(TEXT_SOFT),
                codec_badge,
                button(icon(icons::chevron_down(), 13.0, TEXT_SOFT))
                    .padding(Padding::from([3, 6]))
                    .style(theme::btn_ghost)
                    .on_press(Message::SessionToggleBar(sid.clone())),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([4, 10]))
        .style(theme::floating_bar_box)
        .into()
    } else {
        let mut bar_row = row![
            transport_pill,
            text(rtt_txt).font(FONT_MONO).size(11).color(TEXT_SOFT),
            text(fps_txt).font(FONT_MONO).size(11).color(TEXT_SOFT),
            codec_badge,
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        if sess.state.monitors.len() > 1 {
            let active = sess.popover == SessionPopover::Monitors;
            bar_row = bar_row.push(hud_btn(
                icons::monitor(),
                format!("Mon {}", sess.state.active_monitor + 1),
                active,
                COBALT,
                COBALT_LIGHT,
                Message::SessionSetPopover(
                    sid.clone(),
                    if active {
                        SessionPopover::None
                    } else {
                        SessionPopover::Monitors
                    },
                ),
            ));
        }

        let qual_active = sess.popover == SessionPopover::Quality;
        bar_row = bar_row.push(hud_btn(
            icons::sliders(),
            "Calidad",
            qual_active,
            COBALT,
            COBALT_LIGHT,
            Message::SessionSetPopover(
                sid.clone(),
                if qual_active {
                    SessionPopover::None
                } else {
                    SessionPopover::Quality
                },
            ),
        ));

        let act_active = sess.popover == SessionPopover::Actions;
        bar_row = bar_row.push(hud_btn(
            icons::zap(),
            "Acciones",
            act_active,
            COBALT,
            COBALT_LIGHT,
            Message::SessionSetPopover(
                sid.clone(),
                if act_active {
                    SessionPopover::None
                } else {
                    SessionPopover::Actions
                },
            ),
        ));

        bar_row = bar_row.push(hud_btn(
            icons::monitor(),
            if sess.zoom_mode == ZoomMode::Fit {
                "Adaptativa"
            } else {
                "1:1"
            },
            sess.zoom_mode == ZoomMode::Native,
            COBALT,
            COBALT_LIGHT,
            Message::SessionToggleZoom(sid.clone()),
        ));

        bar_row = bar_row.push(hud_btn(
            icons::ban(),
            if sess.block_remote_input {
                "PC Bloqueada"
            } else {
                "Bloquear PC"
            },
            sess.block_remote_input,
            AMBER,
            AMBER_LIGHT,
            Message::SessionToggleBlockRemoteInput(sid.clone()),
        ));

        bar_row = bar_row.push(hud_btn(
            icons::keyboard(),
            "Win / Alt+Tab",
            sess.keyboard_capture,
            EMERALD,
            EMERALD_LIGHT,
            Message::SessionToggleKeyboardCapture(sid.clone()),
        ));

        bar_row = bar_row.push(hud_btn(
            icons::folder(),
            "Archivos",
            sess.file_drawer.open,
            COBALT,
            COBALT_LIGHT,
            Message::SessionToggleFileDrawer(sid.clone()),
        ));

        let chat_lbl = if sess.chat_unread > 0 {
            format!("Chat ({})", sess.chat_unread)
        } else {
            "Chat".to_string()
        };
        bar_row = bar_row.push(hud_btn(
            icons::message_square(),
            chat_lbl,
            sess.chat_open || sess.chat_unread > 0,
            if sess.chat_unread > 0 { DANGER } else { COBALT },
            if sess.chat_unread > 0 { DANGER_LIGHT } else { COBALT_LIGHT },
            Message::SessionToggleChat(sid.clone()),
        ));

        bar_row = bar_row.push(
            button(icon(icons::maximize(), 13.0, if sess.fullscreen { COBALT_LIGHT } else { TEXT_SOFT }))
                .padding(Padding::from([5, 7]))
                .style(theme::btn_ghost)
                .on_press(Message::SessionToggleFullscreen(sid.clone())),
        );

        bar_row = bar_row.push(
            button(
                row![
                    icon(icons::phone_off(), 12.0, DANGER_LIGHT),
                    text("Desconectar").size(11),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([5, 10]))
            .style(theme::btn_tinted(DANGER, DANGER_LIGHT, 999.0))
            .on_press(Message::CloseSession(sid.clone())),
        );

        bar_row = bar_row.push(
            button(icon(icons::chevron_up(), 13.0, TEXT_MUTED))
                .padding(Padding::from([4, 6]))
                .style(theme::btn_ghost)
                .on_press(Message::SessionToggleBar(sid.clone())),
        );

        container(bar_row)
            .padding(Padding::from([5, 10]))
            .style(theme::floating_bar_box)
            .into()
    };

    let mut top_col = column![bar].spacing(8).align_x(Alignment::Center);

    // Popovers debajo de la barra flotante
    match sess.popover {
        SessionPopover::Quality => top_col = top_col.push(quality_popover(sess)),
        SessionPopover::Actions => top_col = top_col.push(actions_popover(sess)),
        SessionPopover::Monitors => top_col = top_col.push(monitors_popover(sess)),
        SessionPopover::None => {}
    }

    // Banner remoto de privilegios / bloqueo UIPI en vivo
    let show_uipi = sess.state.status == "connected"
        && (sess.state.remote_uipi_blocked
            || (!sess.uipi_banner_dismissed && sess.state.remote_is_system == Some(false)));
    if show_uipi {
        let is_blocking_now = sess.state.remote_uipi_blocked;
        let accent = if is_blocking_now { DANGER } else { AMBER };
        let fg = if is_blocking_now { DANGER_LIGHT } else { AMBER_LIGHT };
        let msg = if is_blocking_now {
            "Ventana de Administrador (UAC/TaskMgr) bloqueando clics: instala RandyDesk como servicio SYSTEM en el equipo remoto."
        } else {
            "El equipo remoto no ejecuta el servicio SYSTEM (modo portable): las ventanas de Administrador pueden bloquear clics."
        };
        let uipi_banner = container(
            row![
                icon(icons::alert_triangle(), 15.0, accent),
                text(msg).size(11).color(fg),
                button(
                    text(if sess.remote_install_busy {
                        "Solicitando..."
                    } else {
                        "Instalar en remoto"
                    })
                    .size(11),
                )
                .padding(Padding::from([5, 10]))
                .style(theme::btn_tinted(accent, fg, 7.0))
                .on_press_maybe(
                    (!sess.remote_install_busy)
                        .then_some(Message::SessionRequestRemoteInstall(sid.clone()))
                ),
                button(icon(icons::x_close(), 12.0, fg))
                    .padding(Padding::from([3, 5]))
                    .style(theme::btn_ghost)
                    .on_press(Message::SessionDismissUipiBanner(sid)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([7, 12]))
        .style(theme::alert_banner(accent, fg));
        top_col = top_col.push(uipi_banner);
    }

    container(top_col)
        .width(Length::Fill)
        .align_x(Alignment::Center)
        .padding(Padding {
            top: 10.0,
            right: 16.0,
            bottom: 0.0,
            left: 16.0,
        })
        .into()
}

fn hud_btn<'a>(
    handle: iced::widget::svg::Handle,
    label: impl Into<String>,
    active: bool,
    accent: Color,
    fg: Color,
    msg: Message,
) -> Element<'a, Message> {
    let content = row![
        icon(handle, 12.0, if active { fg } else { TEXT_SOFT }),
        text(label.into()).size(11),
    ]
    .spacing(5)
    .align_y(Alignment::Center);

    if active {
        button(content)
            .padding(Padding::from([5, 9]))
            .style(theme::btn_tinted(accent, fg, 999.0))
            .on_press(msg)
            .into()
    } else {
        button(content)
            .padding(Padding::from([5, 9]))
            .style(theme::btn_ghost)
            .on_press(msg)
            .into()
    }
}

fn quality_popover<'a>(sess: &'a SessionTab) -> Element<'a, Message> {
    let sid = sess.session_id.clone();

    let codec_row = row![
        codec_choice_btn(&sid, CodecKind::H264, "H.264", sess.codec == CodecKind::H264),
        codec_choice_btn(&sid, CodecKind::Jpeg, "JPEG", sess.codec == CodecKind::Jpeg),
        codec_choice_btn(&sid, CodecKind::Lz4Rgba, "LZ4", sess.codec == CodecKind::Lz4Rgba),
    ]
    .spacing(6);

    let fps_row = row![
        preset_btn("15 FPS", sess.fps == 15, Message::SessionSetFps(sid.clone(), 15)),
        preset_btn("24 FPS", sess.fps == 24, Message::SessionSetFps(sid.clone(), 24)),
        preset_btn("30 FPS", sess.fps == 30, Message::SessionSetFps(sid.clone(), 30)),
    ]
    .spacing(6);

    let scale_row = row![
        preset_btn("50%", sess.scale_pct == 50, Message::SessionSetScale(sid.clone(), 50)),
        preset_btn("75%", sess.scale_pct == 75, Message::SessionSetScale(sid.clone(), 75)),
        preset_btn("100%", sess.scale_pct == 100, Message::SessionSetScale(sid.clone(), 100)),
    ]
    .spacing(6);

    let sid_q = sid.clone();
    let sid_v = sid.clone();

    container(
        column![
            row![
                text("Calidad de imagen y audio").size(12).color(TEXT_PRIMARY).width(Length::Fill),
                button(icon(icons::x_close(), 12.0, TEXT_MUTED))
                    .padding(3)
                    .style(theme::btn_ghost)
                    .on_press(Message::SessionSetPopover(sid.clone(), SessionPopover::None)),
            ],
            text("Códec").size(11).color(TEXT_MUTED),
            codec_row,
            row![
                text("Calidad").size(11).color(TEXT_MUTED).width(Length::Fill),
                text(format!("{}%", sess.quality)).font(FONT_MONO).size(11).color(COBALT_LIGHT),
            ],
            slider(35..=100, sess.quality, move |v| {
                Message::SessionSetQuality(sid_q.clone(), v)
            })
            .style(theme::slider_obsidian),
            text("Fotogramas por segundo").size(11).color(TEXT_MUTED),
            fps_row,
            text("Escala de transmisión").size(11).color(TEXT_MUTED),
            scale_row,
            container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
            row![
                button(
                    row![
                        icon(
                            if sess.audio_enabled { icons::volume_on() } else { icons::volume_off() },
                            13.0,
                            if sess.audio_enabled { EMERALD_LIGHT } else { TEXT_MUTED }
                        ),
                        text(if sess.audio_enabled { "Audio activo" } else { "Silenciado" }).size(11),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([5, 10]))
                .style(theme::btn_secondary)
                .on_press(Message::SessionToggleAudio(sid.clone())),
                slider(0.0..=1.0, sess.audio_volume, move |v| {
                    Message::SessionSetVolume(sid_v.clone(), v)
                })
                .step(0.05_f32)
                .style(theme::slider_obsidian)
                .width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            button(
                text(if sess.view_only {
                    "Modo solo lectura: ACTIVO"
                } else {
                    "Modo solo lectura: inactivo"
                })
                .size(11),
            )
            .width(Length::Fill)
            .padding(Padding::from([6, 10]))
            .style({
                let vo = sess.view_only;
                move |t, st| {
                    if vo {
                        theme::btn_tinted(AMBER, AMBER_LIGHT, 8.0)(t, st)
                    } else {
                        theme::btn_secondary(t, st)
                    }
                }
            })
            .on_press(Message::SessionToggleViewOnly(sid)),
        ]
        .spacing(8),
    )
    .width(300)
    .padding(14)
    .style(theme::glass_panel)
    .into()
}

fn actions_popover<'a>(sess: &'a SessionTab) -> Element<'a, Message> {
    let sid = sess.session_id.clone();
    let act = |label: &'static str, code: &'static str| {
        button(text(label).size(12))
            .width(Length::Fill)
            .padding(Padding::from([7, 10]))
            .style(theme::btn_secondary)
            .on_press(Message::SessionSpecialAction(sid.clone(), code.to_string()))
    };

    container(
        column![
            row![
                text("Acciones rápidas remotas").size(12).color(TEXT_PRIMARY).width(Length::Fill),
                button(icon(icons::x_close(), 12.0, TEXT_MUTED))
                    .padding(3)
                    .style(theme::btn_ghost)
                    .on_press(Message::SessionSetPopover(sid.clone(), SessionPopover::None)),
            ],
            act("Enviar Ctrl + Alt + Supr", "sas"),
            act("Bloquear sesión Windows (Win + L)", "lock"),
            act("Abrir Administrador de tareas", "taskmgr"),
            act("Pulsar tecla Windows", "win"),
            container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
            act("Enviar portapapeles local → remoto", "clipboard_push"),
            act("Traer portapapeles remoto → local", "clipboard_pull"),
            act("Forzar actualización de imagen (Keyframe)", "keyframe"),
        ]
        .spacing(6),
    )
    .width(270)
    .padding(12)
    .style(theme::glass_panel)
    .into()
}

fn monitors_popover<'a>(sess: &'a SessionTab) -> Element<'a, Message> {
    let sid = sess.session_id.clone();
    let mut col = column![
        row![
            text("Seleccionar monitor remoto").size(12).color(TEXT_PRIMARY).width(Length::Fill),
            button(icon(icons::x_close(), 12.0, TEXT_MUTED))
                .padding(3)
                .style(theme::btn_ghost)
                .on_press(Message::SessionSetPopover(sid.clone(), SessionPopover::None)),
        ],
    ]
    .spacing(6);

    for m in &sess.state.monitors {
        let active = m.index == sess.state.active_monitor;
        let label = format!(
            "Monitor {} — {}×{}{}",
            m.index + 1,
            m.width,
            m.height,
            if m.primary { " (Principal)" } else { "" }
        );
        col = col.push(
            button(text(label).size(12))
                .width(Length::Fill)
                .padding(Padding::from([7, 10]))
                .style(if active { theme::btn_primary } else { theme::btn_secondary })
                .on_press(Message::SessionSelectMonitor(sid.clone(), m.index)),
        );
    }

    container(col)
        .width(260)
        .padding(12)
        .style(theme::glass_panel)
        .into()
}

fn codec_choice_btn<'a>(
    sid: &str,
    codec: CodecKind,
    label: &'static str,
    active: bool,
) -> Element<'a, Message> {
    button(text(label).font(FONT_MONO).size(11))
        .width(Length::Fill)
        .padding(Padding::from([6, 8]))
        .style(if active { theme::btn_primary } else { theme::btn_secondary })
        .on_press(Message::SessionSetCodec(sid.to_string(), codec))
        .into()
}

fn preset_btn<'a>(label: &'static str, active: bool, msg: Message) -> Element<'a, Message> {
    button(text(label).font(FONT_MONO).size(11))
        .width(Length::Fill)
        .padding(Padding::from([5, 8]))
        .style(if active { theme::btn_primary } else { theme::btn_secondary })
        .on_press(msg)
        .into()
}

fn active_transfers_overlay<'a>(
    sid: &str,
    transfers: &[&'a randydesk_core::file_transfer::FileTransferProgressDto],
) -> Element<'a, Message> {
    let mut col = column![].spacing(8).width(320);
    for t in transfers {
        let arrow = if t.direction == "upload" { "↑" } else { "↓" };
        let speed = if t.speed_bps >= 1024 * 1024 {
            format!("{:.1} MB/s", t.speed_bps as f64 / (1024.0 * 1024.0))
        } else if t.speed_bps >= 1024 {
            format!("{:.0} KB/s", t.speed_bps as f64 / 1024.0)
        } else {
            format!("{} B/s", t.speed_bps)
        };
        let eta = format_eta(t.eta_secs);
        let pct = t.percent.min(100);

        let card = container(
            column![
                row![
                    text(format!("{arrow} {}", t.file_name))
                        .size(11)
                        .color(TEXT_PRIMARY)
                        .width(Length::Fill),
                    text(format!("{pct}% · {speed}"))
                        .font(FONT_MONO)
                        .size(10)
                        .color(COBALT_LIGHT),
                    button(icon(icons::x_close(), 11.0, TEXT_MUTED))
                        .padding(2)
                        .style(theme::btn_ghost)
                        .on_press(Message::SessionCancelTransfer(sid.to_string(), t.transfer_id)),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
                progress_bar(0.0..=100.0, pct as f32)
                    .girth(5.0)
                    .style(theme::progress_bar_tone(COBALT)),
                row![
                    text(format!(
                        "{} / {}",
                        format_bytes(t.bytes_done),
                        format_bytes(t.total_bytes)
                    ))
                    .font(FONT_MONO)
                    .size(10)
                    .color(TEXT_MUTED)
                    .width(Length::Fill),
                    text(if eta.is_empty() {
                        if t.direction == "upload" {
                            "Subiendo".to_string()
                        } else {
                            "Descargando".to_string()
                        }
                    } else {
                        eta
                    })
                    .font(FONT_MONO)
                    .size(10)
                    .color(TEXT_SOFT),
                ],
            ]
            .spacing(6),
        )
        .padding(10)
        .width(320)
        .style(theme::glass_panel);

        col = col.push(card);
    }

    container(col)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .align_y(Alignment::End)
        .padding(16)
        .into()
}

fn file_manager_drawer<'a>(sess: &'a SessionTab) -> Element<'a, Message> {
    let sid = sess.session_id.clone();
    let fd = &sess.file_drawer;

    let header = row![
        container(icon(icons::folder(), 15.0, COBALT_LIGHT))
            .padding(7)
            .style(theme::pill_box(
                theme::with_alpha(COBALT, 0.14),
                theme::with_alpha(COBALT, 0.30),
                COBALT_LIGHT,
                8.0,
            )),
        column![
            text("Gestor de archivos").size(13).color(TEXT_PRIMARY),
            text(format!("Remoto: {}", sess.title)).size(11).color(TEXT_MUTED),
        ]
        .spacing(2)
        .width(Length::Fill),
        button(icon(icons::x_close(), 14.0, TEXT_MUTED))
            .padding(5)
            .style(theme::btn_ghost)
            .on_press(Message::SessionToggleFileDrawer(sid.clone())),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let sid_path = sid.clone();
    let sid_nav = sid.clone();
    let path_bar = row![
        button(icon(icons::arrow_up(), 13.0, TEXT_SOFT))
            .padding(Padding::from([7, 8]))
            .style(theme::btn_secondary)
            .on_press(Message::SessionFileGoParent(sid.clone())),
        text_input(r"Raíz / Unidades (ej. C:\Users)", &fd.path_input)
            .font(FONT_MONO)
            .size(11)
            .padding(Padding::from([7, 8]))
            .style(theme::input_dark)
            .on_input(move |v| Message::SessionFilePathInputChanged(sid_path.clone(), v))
            .on_submit(Message::SessionFileNavigate(
                sid_nav.clone(),
                fd.path_input.trim().to_string(),
            ))
            .width(Length::Fill),
        button(icon(icons::refresh(), 13.0, TEXT_SOFT))
            .padding(Padding::from([7, 8]))
            .style(theme::btn_secondary)
            .on_press(Message::SessionFileNavigate(sid.clone(), fd.current_path.clone())),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    let sub_bar = row![
        text(format!("{} elemento(s)", fd.entries.len()))
            .size(11)
            .color(TEXT_MUTED)
            .width(Length::Fill),
        button(
            row![
                icon(icons::upload(), 12.0, TEXT_PRIMARY),
                text(if fd.uploading { "Subiendo..." } else { "Subir archivo aquí" }).size(11),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([6, 11]))
        .style(theme::btn_primary)
        .on_press_maybe((!fd.uploading).then_some(Message::SessionFileUpload(sid.clone()))),
    ]
    .align_y(Alignment::Center);

    let mut list_col = column![].spacing(4).padding(8);

    // Transferencias activas inline dentro del drawer
    for t in sess
        .state
        .transfers
        .iter()
        .filter(|t| t.status == "active" || t.status == "pending")
    {
        let pct = t.percent.min(100);
        let eta = format_eta(t.eta_secs);
        list_col = list_col.push(
            container(
                column![
                    row![
                        text(format!(
                            "{} {}",
                            if t.direction == "upload" { "↑" } else { "↓" },
                            t.file_name
                        ))
                        .size(11)
                        .color(TEXT_PRIMARY)
                        .width(Length::Fill),
                        text(format!("{pct}% {eta}"))
                            .font(FONT_MONO)
                            .size(10)
                            .color(COBALT_LIGHT),
                        button(icon(icons::x_close(), 11.0, DANGER_LIGHT))
                            .padding(2)
                            .style(theme::btn_ghost)
                            .on_press(Message::SessionCancelTransfer(sid.clone(), t.transfer_id)),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                    progress_bar(0.0..=100.0, pct as f32)
                        .girth(5.0)
                        .style(theme::progress_bar_tone(COBALT)),
                ]
                .spacing(5),
            )
            .padding(8)
            .width(Length::Fill)
            .style(theme::inset_box),
        );
    }

    if fd.loading && fd.entries.is_empty() {
        list_col = list_col.push(
            container(text("Explorando directorio remoto...").size(12).color(TEXT_MUTED))
                .padding(30)
                .center_x(Length::Fill),
        );
    } else if fd.entries.is_empty() {
        list_col = list_col.push(
            container(text("Esta carpeta está vacía.").size(12).color(TEXT_MUTED))
                .padding(30)
                .center_x(Length::Fill),
        );
    } else {
        for entry in &fd.entries {
            let is_busy = fd.busy_path.as_deref() == Some(entry.path.as_str());
            let row_el: Element<'a, Message> = if entry.is_dir {
                button(
                    row![
                        icon(icons::folder(), 14.0, AMBER),
                        text(&entry.name).size(12).color(TEXT_BODY).width(Length::Fill),
                        text("Abrir →").size(10).color(TEXT_DIM),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding(Padding::from([7, 10]))
                .style(theme::btn_ghost)
                .on_press(Message::SessionFileNavigate(sid.clone(), entry.path.clone()))
                .into()
            } else {
                container(
                    row![
                        icon(icons::file_doc(), 14.0, TEXT_MUTED),
                        column![
                            text(&entry.name).size(12).color(TEXT_BODY),
                            text(format_bytes(entry.size))
                                .font(FONT_MONO)
                                .size(10)
                                .color(TEXT_DIM),
                        ]
                        .spacing(1)
                        .width(Length::Fill),
                        button(
                            row![
                                icon(icons::download(), 12.0, COBALT_LIGHT),
                                text(if is_busy { "..." } else { "Descargar" }).size(11),
                            ]
                            .spacing(5)
                            .align_y(Alignment::Center),
                        )
                        .padding(Padding::from([5, 9]))
                        .style(theme::btn_secondary)
                        .on_press_maybe((!is_busy).then_some(Message::SessionFileDownload(
                            sid.clone(),
                            entry.path.clone(),
                            entry.name.clone(),
                        ))),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([6, 10]))
                .width(Length::Fill)
                .style(theme::inset_box)
                .into()
            };
            list_col = list_col.push(row_el);
        }
    }

    let mut drawer_col = column![
        container(header).padding(Padding::from([12, 14])),
        container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
        container(column![path_bar, sub_bar].spacing(8)).padding(10),
        container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
        scrollable(list_col)
            .direction(theme::slim_vertical())
            .style(theme::scrollable_dark)
            .height(Length::Fill),
    ]
    .height(Length::Fill);

    if !fd.history.is_empty() {
        let mut hist_col = column![
            text("Transferencias recientes").size(10).color(TEXT_MUTED),
        ]
        .spacing(4);
        for item in fd.history.iter().take(4) {
            let arrow = if item.is_upload { "↑" } else { "↓" };
            hist_col = hist_col.push(
                row![
                    text(format!("{arrow} {}", item.name))
                        .size(11)
                        .color(TEXT_SOFT)
                        .width(Length::Fill),
                    text(&item.target).size(10).color(TEXT_DIM),
                    text(&item.time_label).font(FONT_MONO).size(10).color(TEXT_DIM),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            );
        }
        drawer_col = drawer_col
            .push(container(space().height(1.0).width(Length::Fill)).style(theme::divider_box))
            .push(container(hist_col).padding(Padding::from([8, 12])));
    }

    let drawer = container(drawer_col)
        .width(460)
        .height(Length::Fill)
        .style(theme::glass_panel);

    container(drawer)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .into()
}

fn session_chat_panel<'a>(sess: &'a SessionTab) -> Element<'a, Message> {
    let sid = sess.session_id.clone();

    let header = row![
        container(icon(icons::message_square(), 15.0, COBALT_LIGHT))
            .padding(7)
            .style(theme::pill_box(
                theme::with_alpha(COBALT, 0.14),
                theme::with_alpha(COBALT, 0.30),
                COBALT_LIGHT,
                8.0,
            )),
        column![
            text("Chat en vivo").size(13).color(TEXT_PRIMARY),
            text(&sess.title).size(11).color(TEXT_MUTED),
        ]
        .spacing(1)
        .width(Length::Fill),
        button(icon(icons::x_close(), 14.0, TEXT_MUTED))
            .padding(5)
            .style(theme::btn_ghost)
            .on_press(Message::SessionToggleChat(sid.clone())),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let mut chips_col = column![].spacing(5);
    for chip in QUICK_SUPPORT_CHIPS {
        chips_col = chips_col.push(
            button(text(chip).size(11))
                .width(Length::Fill)
                .padding(Padding::from([5, 10]))
                .style(theme::btn_secondary)
                .on_press(Message::SessionChatSend(sid.clone(), Some(chip.to_string()))),
        );
    }

    let mut msg_col = column![].spacing(10).padding(12);
    if !sess.state.peer_supports_chat {
        msg_col = msg_col.push(
            container(
                text("El equipo remoto necesita RandyDesk v1.0.17 o superior para usar el chat en vivo.")
                    .size(11)
                    .color(AMBER_LIGHT),
            )
            .padding(10)
            .width(Length::Fill)
            .style(theme::alert_banner(AMBER, AMBER_LIGHT)),
        );
    }
    if sess.state.chat_messages.is_empty() {
        msg_col = msg_col.push(
            container(
                text("Envía un mensaje o usa un chip rápido para escribirle al usuario local.")
                    .size(11)
                    .color(TEXT_MUTED),
            )
            .padding(24)
            .center_x(Length::Fill),
        );
    } else {
        for m in &sess.state.chat_messages {
            let sender = if m.from_self { "Tú" } else { m.sender.as_str() };
            let time = format_chat_time(m.timestamp_unix);
            let bubble = container(text(&m.text).size(12).color(if m.from_self {
                TEXT_PRIMARY
            } else {
                TEXT_BODY
            }))
            .padding(Padding::from([7, 11]))
            .max_width(250)
            .style(theme::pill_box(
                if m.from_self {
                    Color::from_rgb8(0x25, 0x63, 0xEB)
                } else {
                    Color::from_rgb8(0x1A, 0x20, 0x2E)
                },
                if m.from_self {
                    Color::TRANSPARENT
                } else {
                    BORDER_STRONG
                },
                TEXT_PRIMARY,
                12.0,
            ));

            let item = column![
                row![
                    text(sender).size(10).color(TEXT_SOFT),
                    text(time).font(FONT_MONO).size(10).color(TEXT_DIM),
                ]
                .spacing(6),
                bubble,
            ]
            .spacing(3)
            .align_x(if m.from_self {
                Alignment::End
            } else {
                Alignment::Start
            })
            .width(Length::Fill);

            msg_col = msg_col.push(item);
        }
    }

    let sid_in = sid.clone();
    let input_row = row![
        text_input("Escribir al equipo remoto...", &sess.chat_draft)
            .size(12)
            .padding(Padding::from([8, 10]))
            .style(theme::input_dark)
            .on_input(move |v| Message::SessionChatDraftChanged(sid_in.clone(), v))
            .on_submit(Message::SessionChatSend(sid.clone(), None))
            .width(Length::Fill),
        button(icon(icons::send(), 14.0, TEXT_PRIMARY))
            .padding(Padding::from([8, 10]))
            .style(theme::btn_primary)
            .on_press_maybe(
                (!sess.chat_draft.trim().is_empty())
                    .then_some(Message::SessionChatSend(sid, None))
            ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let panel = container(
        column![
            container(header).padding(Padding::from([12, 14])),
            container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
            container(chips_col).padding(Padding::from([8, 10])),
            container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
            scrollable(msg_col)
                .direction(theme::slim_vertical())
                .style(theme::scrollable_dark)
                .height(Length::Fill),
            container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
            container(input_row).padding(Padding::from([8, 10])),
        ]
        .height(Length::Fill),
    )
    .width(340)
    .height(Length::Fill)
    .style(theme::glass_panel);

    container(panel)
        .width(Length::Fill)
        .height(Length::Fill)
        .align_x(Alignment::End)
        .into()
}
