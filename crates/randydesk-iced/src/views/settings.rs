//! Vista `Ajustes`: Instalación en Windows, Servicio SYSTEM bajo demanda, PIN local, Bandeja y acordeón avanzado Senior.

use crate::icons::{self, icon};
use crate::state_ui::{Message, SettingsUiState};
use crate::theme::{
    self, AMBER, AMBER_LIGHT, BG_ELEVATED, BORDER_SUBTLE, COBALT, COBALT_LIGHT, DANGER,
    DANGER_LIGHT, EMERALD, EMERALD_LIGHT, FONT_BOLD, FONT_MONO, FONT_SEMIBOLD, TEXT_BODY, TEXT_DIM,
    TEXT_MUTED, TEXT_PRIMARY, TEXT_SOFT,
};
use iced::widget::{button, column, container, row, scrollable, space, text, text_input, toggler};
use iced::{Alignment, Element, Length, Padding};
use randydesk_core::actions::SettingsDto;
use randydesk_core::host_service::HostInfoDto;
use randydesk_core::installer::InstallStatusDto;

/// Renderiza la vista `Ajustes` fiel al diseño compacto Obsidian Craft 2.0.
#[allow(clippy::too_many_arguments)]
pub fn view<'a>(
    host_info: Option<&'a HostInfoDto>,
    install_status: Option<&'a InstallStatusDto>,
    settings: Option<&'a SettingsDto>,
    ui: &'a SettingsUiState,
    is_senior: bool,
    minimize_to_tray: bool,
) -> Element<'a, Message> {
    let busy = ui.busy_action.is_some();

    // 1. Instalación en Windows
    let running_installed = install_status.is_some_and(|s| s.running_from_installed);
    let is_installed = install_status.is_some_and(|s| s.installed);
    let install_path = install_status
        .map(|s| s.install_path.as_str())
        .unwrap_or(r"C:\Program Files\RandyDesk\RandyDesk.exe");

    let (inst_badge, inst_accent, inst_fg) = if running_installed {
        ("Instalado en Windows", EMERALD, EMERALD_LIGHT)
    } else if is_installed {
        ("Ejecutando copia portable", AMBER, AMBER_LIGHT)
    } else {
        ("Modo portable", COBALT, COBALT_LIGHT)
    };

    let mut install_actions = row![
        button(
            row![
                icon(icons::download(), 13.0, TEXT_PRIMARY),
                text(if running_installed {
                    "Reparar / Actualizar instalación"
                } else {
                    "Instalar en Windows"
                })
                .size(12),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([8, 14]))
        .style(theme::btn_primary)
        .on_press_maybe((!busy).then_some(Message::SettingsInstallApp)),
    ]
    .spacing(8);

    if is_installed {
        install_actions = install_actions.push(
            button(
                row![
                    icon(icons::trash(), 13.0, DANGER_LIGHT),
                    text("Desinstalar").size(12),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([8, 12]))
            .style(theme::btn_tinted(DANGER, DANGER_LIGHT, 8.0))
            .on_press_maybe((!busy).then_some(Message::SettingsUninstallApp)),
        );
    }

    let install_card = container(
        column![
            row![
                container(icon(icons::hard_drive(), 18.0, inst_fg))
                    .padding(9)
                    .style(theme::pill_box(
                        theme::with_alpha(inst_accent, 0.14),
                        theme::with_alpha(inst_accent, 0.32),
                        inst_fg,
                        10.0,
                    )),
                column![
                    row![
                        text("Instalación en Windows")
                            .font(FONT_SEMIBOLD)
                            .size(14)
                            .color(TEXT_PRIMARY),
                        container(text(inst_badge).size(10).color(inst_fg))
                            .padding(Padding::from([2, 8]))
                            .style(theme::pill_box(
                                theme::with_alpha(inst_accent, 0.14),
                                theme::with_alpha(inst_accent, 0.32),
                                inst_fg,
                                999.0,
                            )),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                    text(if running_installed {
                        "RandyDesk está instalado en Program Files con Menú Inicio, Escritorio y actualización automática desde GitHub."
                    } else {
                        "Instala RandyDesk fijo en Windows (Program Files, accesos directos y servicio SYSTEM) para control UAC completo."
                    })
                    .size(11)
                    .color(TEXT_MUTED),
                ]
                .spacing(3)
                .width(Length::Fill),
                install_actions,
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            row![
                container(text(install_path).font(FONT_MONO).size(11).color(TEXT_SOFT))
                    .padding(Padding::from([3, 8]))
                    .style(theme::inset_box),
                if install_status.is_some_and(|s| s.start_menu_shortcut) {
                    container(text("Menú Inicio ✓").size(10).color(EMERALD_LIGHT))
                        .padding(Padding::from([3, 8]))
                        .style(theme::pill_box(
                            theme::with_alpha(EMERALD, 0.11),
                            theme::with_alpha(EMERALD, 0.25),
                            EMERALD_LIGHT,
                            6.0,
                        ))
                } else {
                    container(space())
                },
                if install_status.is_some_and(|s| s.desktop_shortcut) {
                    container(text("Escritorio ✓").size(10).color(EMERALD_LIGHT))
                        .padding(Padding::from([3, 8]))
                        .style(theme::pill_box(
                            theme::with_alpha(EMERALD, 0.11),
                            theme::with_alpha(EMERALD, 0.25),
                            EMERALD_LIGHT,
                            6.0,
                        ))
                } else {
                    container(space())
                },
                container(text("Auto-actualización activa").size(10).color(COBALT_LIGHT))
                    .padding(Padding::from([3, 8]))
                    .style(theme::pill_box(
                        theme::with_alpha(COBALT, 0.11),
                        theme::with_alpha(COBALT, 0.25),
                        COBALT_LIGHT,
                        6.0,
                    )),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        ]
        .spacing(10),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::card_box);

    // 2. Servicio Windows SYSTEM + Recepción + PIN + Bandeja
    let svc_status = host_info.map(|h| h.service_status.as_str()).unwrap_or("not_installed");
    let (svc_lbl, svc_accent, svc_fg) = match svc_status {
        "running" => ("En ejecución", EMERALD, EMERALD_LIGHT),
        "pending" => ("Pendiente", AMBER, AMBER_LIGHT),
        "stopped" => ("Detenido", BORDER_SUBTLE, TEXT_SOFT),
        _ => ("No instalado", DANGER, DANGER_LIGHT),
    };
    let host_running = host_info.is_some_and(|h| h.running);
    let has_pin = host_info.is_some_and(|h| h.has_password);

    let mut svc_btns = row![
        button(text("Instalar / Actualizar servicio").size(12))
            .padding(Padding::from([7, 13]))
            .style(theme::btn_primary)
            .on_press_maybe((!busy).then_some(Message::SettingsInstallService)),
    ]
    .spacing(8);

    if svc_status == "stopped" {
        svc_btns = svc_btns.push(
            button(text("Iniciar servicio").size(12))
                .padding(Padding::from([7, 12]))
                .style(theme::btn_tinted(EMERALD, EMERALD_LIGHT, 8.0))
                .on_press_maybe((!busy).then_some(Message::SettingsStartService)),
        );
    }
    if svc_status != "not_installed" {
        svc_btns = svc_btns.push(
            button(text("Desinstalar servicio").size(12))
                .padding(Padding::from([7, 12]))
                .style(theme::btn_secondary)
                .on_press_maybe((!busy).then_some(Message::SettingsUninstallService)),
        );
    }
    if host_info.is_some_and(|h| !h.is_elevated && !h.is_system) {
        svc_btns = svc_btns.push(
            button(text("Relanzar como Administrador").size(12))
                .padding(Padding::from([7, 12]))
                .style(theme::btn_secondary)
                .on_press_maybe((!busy).then_some(Message::SettingsRelaunchAdmin)),
        );
    }

    let pin_row = row![
        text_input("Nueva contraseña o PIN para este equipo", &ui.pin_input)
            .secure(!ui.show_pin)
            .size(12)
            .padding(Padding::from([8, 10]))
            .style(theme::input_dark)
            .on_input(Message::SettingsPinChanged)
            .on_submit(Message::SettingsSavePin)
            .width(Length::Fill),
        button(text(if ui.show_pin { "Ocultar" } else { "Ver" }).size(11))
            .padding(Padding::from([8, 10]))
            .style(theme::btn_secondary)
            .on_press(Message::SettingsToggleShowPin),
        button(text(if ui.saving_pin { "Guardando..." } else { "Guardar PIN" }).size(12))
            .padding(Padding::from([8, 14]))
            .style(theme::btn_primary)
            .on_press_maybe((!ui.saving_pin).then_some(Message::SettingsSavePin)),
        if has_pin {
            button(text("Quitar PIN").size(12))
                .padding(Padding::from([8, 12]))
                .style(theme::btn_tinted(DANGER, DANGER_LIGHT, 8.0))
                .on_press_maybe((!ui.saving_pin).then_some(Message::SettingsClearPin))
        } else {
            button(space()).width(0).height(0).style(theme::btn_ghost)
        },
    ]
    .spacing(8)
    .align_y(Alignment::Center);

    let service_card = container(
        column![
            row![
                container(icon(icons::cpu(), 18.0, svc_fg))
                    .padding(9)
                    .style(theme::pill_box(
                        if svc_accent == BORDER_SUBTLE {
                            BG_ELEVATED
                        } else {
                            theme::with_alpha(svc_accent, 0.14)
                        },
                        if svc_accent == BORDER_SUBTLE {
                            BORDER_SUBTLE
                        } else {
                            theme::with_alpha(svc_accent, 0.32)
                        },
                        svc_fg,
                        10.0,
                    )),
                column![
                    text("Servicio Windows SYSTEM")
                        .font(FONT_SEMIBOLD)
                        .size(14)
                        .color(TEXT_PRIMARY),
                    text("Permite controlar ventanas UAC, Administrador de tareas, pantalla de bloqueo y Ctrl+Alt+Supr.")
                        .size(11)
                        .color(TEXT_MUTED),
                ]
                .spacing(2)
                .width(Length::Fill),
                container(text(svc_lbl).size(11).color(svc_fg))
                    .padding(Padding::from([3, 10]))
                    .style(theme::pill_box(
                        if svc_accent == BORDER_SUBTLE {
                            BG_ELEVATED
                        } else {
                            theme::with_alpha(svc_accent, 0.14)
                        },
                        if svc_accent == BORDER_SUBTLE {
                            BORDER_SUBTLE
                        } else {
                            theme::with_alpha(svc_accent, 0.32)
                        },
                        svc_fg,
                        999.0,
                    )),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
            // Barra de recepción remota bajo demanda
            container(
                row![
                    column![
                        text("Recepción remota (Bajo demanda)").size(12).color(TEXT_PRIMARY),
                        text(if host_running {
                            "Escuchando conexiones entrantes en segundo plano."
                        } else {
                            "Recepción en pausa: nadie puede conectarse a este equipo."
                        })
                        .size(11)
                        .color(TEXT_MUTED),
                    ]
                    .spacing(2)
                    .width(Length::Fill),
                    button(
                        row![
                            icon(icons::power(), 13.0, if host_running { DANGER_LIGHT } else { EMERALD_LIGHT }),
                            text(if host_running { "Detener recepción" } else { "Iniciar recepción" }).size(12),
                        ]
                        .spacing(6)
                        .align_y(Alignment::Center),
                    )
                    .padding(Padding::from([7, 12]))
                    .style(if host_running {
                        theme::btn_tinted(DANGER, DANGER_LIGHT, 8.0)
                    } else {
                        theme::btn_tinted(EMERALD, EMERALD_LIGHT, 8.0)
                    })
                    .on_press(Message::SettingsToggleHostRunning(!host_running)),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::inset_box),
            svc_btns,
            container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
            row![
                icon(icons::key_round(), 14.0, AMBER),
                text("Contraseña / PIN de acceso local")
                    .size(12)
                    .color(TEXT_BODY)
                    .width(Length::Fill),
                text(if has_pin { "PIN activo" } else { "Sin PIN activo" })
                    .size(11)
                    .color(if has_pin { EMERALD_LIGHT } else { TEXT_DIM }),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
            pin_row,
            container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
            row![
                column![
                    text("Minimizar en la bandeja del sistema").size(12).color(TEXT_BODY),
                    text("Al pulsar cerrar (X), oculta la ventana GPU y mantiene el icono R en la bandeja (~15 MB RAM).")
                        .size(11)
                        .color(TEXT_MUTED),
                ]
                .spacing(2)
                .width(Length::Fill),
                toggler(minimize_to_tray)
                    .style(theme::toggler_obsidian)
                    .on_toggle(Message::ToggleMinimizeToTray),
                button(text("Ocultar ahora").size(11))
                    .padding(Padding::from([6, 10]))
                    .style(theme::btn_secondary)
                    .on_press(Message::HideToTray),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        ]
        .spacing(12),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::card_box);

    let mut page = column![
        column![
            text("Ajustes")
                .font(FONT_BOLD)
                .size(19)
                .color(TEXT_PRIMARY),
            text("Instala RandyDesk en Windows, protege el acceso a este equipo y gestiona el servicio SYSTEM.")
                .size(12)
                .color(TEXT_MUTED),
        ]
        .spacing(2),
        install_card,
        service_card,
    ]
    .spacing(14);

    // 3. Red en la nube (compacto para usuarios normales; acordeón avanzado para Senior)
    let relay_connected = host_info.is_some_and(|h| h.relay_connected);
    let mut net_col = column![
        row![
            container(icon(icons::globe(), 17.0, COBALT_LIGHT))
                .padding(8)
                .style(theme::pill_box(
                    theme::with_alpha(COBALT, 0.14),
                    theme::with_alpha(COBALT, 0.30),
                    COBALT_LIGHT,
                    10.0,
                )),
            column![
                text("Conexión en la nube (Relay E2E)")
                    .font(FONT_SEMIBOLD)
                    .size(14)
                    .color(TEXT_PRIMARY),
                text("Puente cifrado extremo a extremo gestionado automáticamente.")
                    .size(11)
                    .color(TEXT_MUTED),
            ]
            .spacing(2)
            .width(Length::Fill),
            container(text(if relay_connected { "Conectado" } else { "Solo LAN" }).size(11).color(
                if relay_connected { EMERALD_LIGHT } else { TEXT_MUTED }
            ))
            .padding(Padding::from([3, 10]))
            .style(theme::pill_box(
                if relay_connected {
                    theme::with_alpha(EMERALD, 0.14)
                } else {
                    BG_ELEVATED
                },
                if relay_connected {
                    theme::with_alpha(EMERALD, 0.32)
                } else {
                    BORDER_SUBTLE
                },
                if relay_connected { EMERALD_LIGHT } else { TEXT_MUTED },
                999.0,
            )),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    ]
    .spacing(10);

    if is_senior {
        let toggle_adv = button(
            row![
                text("Configuración avanzada de red y puerto local (Senior)")
                    .size(12)
                    .color(COBALT_LIGHT)
                    .width(Length::Fill),
                icon(
                    if ui.advanced_net_open {
                        icons::chevron_up()
                    } else {
                        icons::chevron_down()
                    },
                    14.0,
                    COBALT_LIGHT,
                ),
            ]
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(Padding::from([8, 12]))
        .style(theme::btn_secondary)
        .on_press(Message::SettingsToggleAdvancedNet);

        net_col = net_col.push(toggle_adv);

        if ui.advanced_net_open {
            let lan_ip = host_info
                .and_then(|h| h.lan_ip.as_deref())
                .unwrap_or("No detectada");
            let ts_ip = host_info
                .and_then(|h| h.tailscale_ip.as_deref())
                .unwrap_or("No detectada");
            let fp = host_info
                .map(|h| h.fingerprint_sha256.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("—");
            let default_url = settings
                .map(|s| s.default_relay_url.as_str())
                .unwrap_or("wss://randydesk-relay.copiaste2024.workers.dev");

            net_col = net_col.push(
                column![
                    text("URL del servidor WebSocket (wss://)").size(11).color(TEXT_SOFT),
                    row![
                        text_input(default_url, &ui.relay_input)
                            .font(FONT_MONO)
                            .size(12)
                            .padding(Padding::from([8, 10]))
                            .style(theme::input_dark)
                            .on_input(Message::SettingsRelayChanged)
                            .on_submit(Message::SettingsSaveRelay)
                            .width(Length::Fill),
                        button(text("Oficial").size(11))
                            .padding(Padding::from([8, 10]))
                            .style(theme::btn_secondary)
                            .on_press(Message::SettingsUseOfficialRelay),
                        button(text("Solo LAN").size(11))
                            .padding(Padding::from([8, 10]))
                            .style(theme::btn_secondary)
                            .on_press(Message::SettingsUseLanOnlyRelay),
                        button(text(if ui.saving_relay { "..." } else { "Guardar Relay" }).size(12))
                            .padding(Padding::from([8, 14]))
                            .style(theme::btn_primary)
                            .on_press_maybe((!ui.saving_relay).then_some(Message::SettingsSaveRelay)),
                    ]
                    .spacing(8),
                    text("Puerto local QUIC (UDP)").size(11).color(TEXT_SOFT),
                    row![
                        text_input("21118", &ui.port_input)
                            .font(FONT_MONO)
                            .size(12)
                            .padding(Padding::from([8, 10]))
                            .style(theme::input_dark)
                            .on_input(Message::SettingsPortChanged)
                            .on_submit(Message::SettingsSavePort)
                            .width(140),
                        button(text(if ui.saving_port { "..." } else { "Aplicar puerto" }).size(12))
                            .padding(Padding::from([8, 14]))
                            .style(theme::btn_secondary)
                            .on_press_maybe((!ui.saving_port).then_some(Message::SettingsSavePort)),
                    ]
                    .spacing(8),
                    copyable_info_row("IP LAN local", lan_ip),
                    copyable_info_row("IP Tailscale", ts_ip),
                    copyable_info_row("Huella TLS (SHA-256)", fp),
                ]
                .spacing(8),
            );
        }
    } else {
        net_col = net_col.push(
            container(
                text("Este equipo utiliza automáticamente el servidor cifrado oficial de RandyDesk para recibir soporte remoto seguro por Internet y red local (sin configuración manual).")
                    .size(12)
                    .color(TEXT_SOFT),
            )
            .padding(12)
            .width(Length::Fill)
            .style(theme::inset_box),
        );
    }

    page = page.push(
        container(net_col)
            .padding(16)
            .width(Length::Fill)
            .style(theme::card_box),
    );

    // 4. Guía rápida compacta 2x2
    let guide_card = container(
        column![
            text("Guía rápida")
                .font(FONT_SEMIBOLD)
                .size(14)
                .color(TEXT_PRIMARY),
            row![
                guide_tile(
                    "Promoción automática P2P",
                    "Las sesiones por ID intentan conexión directa QUIC/STUN y caen automáticamente a Relay E2E si hay NAT estricto."
                ),
                guide_tile(
                    "Motor nativo Rust + Iced",
                    "Sin WebView2 ni Chromium: renderizado directo por GPU y modo daemon de bajo consumo en la bandeja del sistema."
                ),
            ]
            .spacing(10),
            row![
                guide_tile(
                    "Privacidad E2E real",
                    "Video, audio, teclado, portapapeles bajo demanda y archivos viajan cifrados con X25519 + ChaCha20-Poly1305."
                ),
                guide_tile(
                    "Control de accesos Senior",
                    "Emite llaves Junior o Senior, revócalas o reactívalas al instante sin crear nuevas claves y supervisa cuotas UTC."
                ),
            ]
            .spacing(10),
        ]
        .spacing(10),
    )
    .padding(16)
    .width(Length::Fill)
    .style(theme::card_box);

    page = page.push(guide_card);

    scrollable(container(page).padding(22).width(Length::Fill))
        .direction(theme::slim_vertical())
        .style(theme::scrollable_dark)
        .height(Length::Fill)
        .into()
}

fn copyable_info_row<'a>(label: &'a str, value: &'a str) -> Element<'a, Message> {
    let val_owned = value.to_string();
    let lbl_owned = label.to_string();
    container(
        row![
            column![
                text(label).size(10).color(TEXT_MUTED),
                text(value).font(FONT_MONO).size(11).color(TEXT_PRIMARY),
            ]
            .spacing(2)
            .width(Length::Fill),
            button(icon(icons::copy(), 13.0, TEXT_SOFT))
                .padding(6)
                .style(theme::btn_secondary)
                .on_press(Message::SettingsCopyText(lbl_owned, val_owned)),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([8, 10]))
    .width(Length::Fill)
    .style(theme::inset_box)
    .into()
}

fn guide_tile<'a>(title: &'a str, body: &'a str) -> Element<'a, Message> {
    container(
        column![
            text(title).size(12).color(TEXT_PRIMARY),
            text(body).size(11).color(TEXT_MUTED),
        ]
        .spacing(4),
    )
    .padding(12)
    .width(Length::Fill)
    .style(theme::inset_box)
    .into()
}
