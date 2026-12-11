//! Vista `Equipos` (conexión rápida, filtros, cuadrícula/lista con presencia y miniaturas) + modales `HostModal` y `PasswordModal`.

use crate::format::{codec_label, format_relative_time};
use crate::icons::{self, icon};
use crate::state_ui::{
    CodecOption, HostFilter, HostModalState, HostUiItem, HostViewMode, Message, NavSection,
    PasswordModalState, CODEC_OPTIONS,
};
use crate::theme::{
    self, AMBER, AMBER_LIGHT, BG_ELEVATED, BORDER_SUBTLE, CARD_PALETTES, COBALT, COBALT_LIGHT,
    DANGER, DANGER_LIGHT, EMERALD, EMERALD_LIGHT, FONT_BOLD, FONT_MEDIUM, FONT_MONO,
    FONT_SEMIBOLD, TEXT_BODY, TEXT_DIM, TEXT_MUTED, TEXT_PRIMARY, TEXT_SOFT,
};
use iced::border::Radius;
use iced::widget::{
    button, column, container, image, pick_list, responsive, row, scrollable, space, stack, text,
    text_input,
};
use iced::{Alignment, Color, ContentFit, Element, Length, Padding};
use randydesk_core::host_service::HostInfoDto;
use randydesk_core::installer::InstallStatusDto;
use std::collections::HashMap;

/// Renderiza la vista principal `Equipos` con barra de conexión rápida, aviso SYSTEM local y tarjetas/lista.
#[allow(clippy::too_many_arguments)]
pub fn view<'a>(
    hosts: &'a [HostUiItem],
    presence: &'a HashMap<String, bool>,
    host_info: Option<&'a HostInfoDto>,
    install_status: Option<&'a InstallStatusDto>,
    local_banner_dismissed: bool,
    quick_address: &'a str,
    quick_codec: CodecOption,
    filter: HostFilter,
    search: &'a str,
    view_mode: HostViewMode,
    open_host_menu_addr: Option<&'a str>,
) -> Element<'a, Message> {
    let online_count = presence.values().filter(|&&v| v).count();

    let header_row = row![
        column![
            text("Control remoto")
                .font(FONT_BOLD)
                .size(19)
                .color(TEXT_PRIMARY),
            text("Conéctate al instante por ID de 9 dígitos, IP LAN o Tailscale con cifrado E2E.")
                .size(12)
                .color(TEXT_MUTED),
        ]
        .spacing(3)
        .width(Length::Fill),
        container(
            row![
                icon(
                    icons::wifi(),
                    14.0,
                    if online_count > 0 { EMERALD } else { TEXT_DIM }
                ),
                text(format!("{online_count} equipo(s) en línea ahora"))
                    .font(FONT_MEDIUM)
                    .size(11)
                    .color(if online_count > 0 { EMERALD_LIGHT } else { TEXT_MUTED }),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([6, 12]))
        .style(theme::segment_box),
    ]
    .align_y(Alignment::Center);

    // Barra de conexión rápida (sin doble borde interior)
    let quick_can_connect = !quick_address.trim().is_empty();
    let quick_bar = container(
        row![
            container(icon(icons::monitor(), 16.0, TEXT_DIM)).padding(Padding {
                top: 0.0,
                right: 2.0,
                bottom: 0.0,
                left: 6.0,
            }),
            text_input(
                "ID de 9 dígitos o IP local (ej. 482 910 374 o 192.168.1.25)",
                quick_address,
            )
            .font(FONT_MONO)
            .size(13)
            .padding(Padding::from([8, 6]))
            .style(theme::input_ghost)
            .on_input(Message::QuickAddressChanged)
            .on_submit(Message::QuickConnectSubmit)
            .width(Length::Fill),
            container(space().width(1.0).height(22.0)).style(theme::divider_box),
            pick_list(
                CODEC_OPTIONS.as_slice(),
                Some(quick_codec),
                Message::QuickCodecChanged
            )
            .text_size(12)
            .padding(Padding::from([7, 11]))
            .style(theme::pick_list_dark)
            .menu_style(theme::menu_dark),
            button(
                row![
                    text("Conectar").font(FONT_SEMIBOLD).size(13),
                    icon(
                        icons::arrow_right(),
                        14.0,
                        if quick_can_connect {
                            TEXT_PRIMARY
                        } else {
                            theme::with_alpha(TEXT_PRIMARY, 0.5)
                        }
                    ),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([8, 16]))
            .style(theme::btn_primary)
            .on_press_maybe(quick_can_connect.then_some(Message::QuickConnectSubmit)),
            button(
                row![
                    icon(icons::plus(), 14.0, TEXT_BODY),
                    text("Agregar").font(FONT_MEDIUM).size(12),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([8, 13]))
            .style(theme::btn_secondary)
            .on_press(Message::OpenAddHostModal(quick_address.trim().to_string())),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([6, 8]))
    .width(Length::Fill)
    .style(theme::card_box);

    // Filtros + búsqueda (sin doble borde) + alternador Grid/Lista
    let filter_bar = row![
        container(
            row![
                filter_tab_btn("Recientes", filter == HostFilter::Recent, HostFilter::Recent),
                filter_tab_btn("Favoritos", filter == HostFilter::Favorites, HostFilter::Favorites),
                filter_tab_btn(
                    format!("Todos ({})", hosts.len()),
                    filter == HostFilter::All,
                    HostFilter::All,
                ),
            ]
            .spacing(2),
        )
        .padding(3)
        .style(theme::segment_box),
        space().width(Length::Fill),
        container(
            row![
                icon(icons::search(), 13.0, TEXT_DIM),
                text_input("Buscar equipo o ID...", search)
                    .size(12)
                    .padding(Padding::from([5, 4]))
                    .style(theme::input_ghost)
                    .on_input(Message::HostSearchChanged)
                    .width(196),
            ]
            .spacing(6)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([2, 10]))
        .style(theme::segment_box),
        container(
            row![
                button(icon(
                    icons::layout_grid(),
                    14.0,
                    if view_mode == HostViewMode::Grid { TEXT_PRIMARY } else { TEXT_DIM }
                ))
                .padding(Padding::from([6, 8]))
                .style(theme::btn_nav(view_mode == HostViewMode::Grid))
                .on_press(Message::HostViewModeChanged(HostViewMode::Grid)),
                button(icon(
                    icons::list_icon(),
                    14.0,
                    if view_mode == HostViewMode::List { TEXT_PRIMARY } else { TEXT_DIM }
                ))
                .padding(Padding::from([6, 8]))
                .style(theme::btn_nav(view_mode == HostViewMode::List))
                .on_press(Message::HostViewModeChanged(HostViewMode::List)),
            ]
            .spacing(2),
        )
        .padding(3)
        .style(theme::segment_box),
    ]
    .spacing(10)
    .align_y(Alignment::Center);

    let mut top_section = column![header_row, quick_bar, filter_bar].spacing(12);

    // Aviso no intrusivo cuando el equipo local aún no opera bajo servicio Windows SYSTEM
    let show_local_banner = !local_banner_dismissed
        && host_info.is_some_and(|h| !h.is_system && h.service_status != "running");
    if show_local_banner {
        let is_installed = install_status.is_some_and(|s| s.installed);
        let msg = if is_installed {
            "Este equipo no tiene el servicio SYSTEM activo. Inícialo en Ajustes para permitir control sobre ventanas de Administrador (UAC) y Administrador de tareas."
        } else {
            "Modo portable sin servicio SYSTEM: si alguien se conecta a esta PC, Windows bloqueará clics en ventanas de Administrador (UAC). Instala RandyDesk para permisos completos."
        };
        let banner = container(
            row![
                icon(icons::alert_triangle(), 16.0, AMBER),
                text(msg).size(11).color(AMBER_LIGHT).width(Length::Fill),
                button(text(if is_installed { "Ir a Ajustes" } else { "Instalar ahora" }).size(11))
                    .padding(Padding::from([5, 10]))
                    .style(theme::btn_tinted(AMBER, AMBER_LIGHT, 7.0))
                    .on_press(Message::SelectSection(NavSection::Settings)),
                button(icon(icons::x_close(), 13.0, AMBER_LIGHT))
                    .padding(Padding::from([4, 6]))
                    .style(theme::btn_ghost)
                    .on_press(Message::DismissLocalSystemBanner),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([9, 12]))
        .width(Length::Fill)
        .style(theme::alert_banner(AMBER, AMBER_LIGHT));
        top_section = top_section.push(banner);
    }

    // Filtrado y ordenamiento
    let q = search.trim().to_lowercase();
    let mut filtered: Vec<&HostUiItem> = hosts
        .iter()
        .filter(|h| match filter {
            HostFilter::Favorites => h.dto.favorite,
            HostFilter::Recent => h.dto.last_connected > 0,
            HostFilter::All => true,
        })
        .filter(|h| {
            if q.is_empty() {
                true
            } else {
                h.dto.name.to_lowercase().contains(&q)
                    || h.dto.address.to_lowercase().contains(&q)
                    || h.dto.display_address.to_lowercase().contains(&q)
            }
        })
        .collect();

    match filter {
        HostFilter::Recent => filtered.sort_by_key(|a| std::cmp::Reverse(a.dto.last_connected)),
        _ => filtered.sort_by(|a, b| {
            b.dto
                .favorite
                .cmp(&a.dto.favorite)
                .then_with(|| b.dto.last_connected.cmp(&a.dto.last_connected))
        }),
    }

    let body_area: Element<'a, Message> = if filtered.is_empty() {
        let empty = column![
            container(icon(icons::monitor(), 22.0, TEXT_DIM))
                .padding(12)
                .style(theme::card_box),
            text(if search.trim().is_empty() {
                "No hay equipos en esta vista"
            } else {
                "Sin resultados para tu búsqueda"
            })
            .font(FONT_SEMIBOLD)
            .size(14)
            .color(TEXT_BODY),
            text(if search.trim().is_empty() {
                "Agrega tus equipos frecuentes para ver su presencia en línea y conectarte en un clic."
            } else {
                "Prueba con otro nombre o borra el filtro de búsqueda."
            })
            .size(12)
            .color(TEXT_MUTED),
            button(
                row![
                    icon(icons::plus(), 14.0, TEXT_PRIMARY),
                    text("Agregar primer equipo").font(FONT_SEMIBOLD).size(12),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([8, 14]))
            .style(theme::btn_primary)
            .on_press(Message::OpenAddHostModal(String::new())),
        ]
        .spacing(10)
        .align_x(Alignment::Center);

        scrollable(
            container(
                container(empty)
                    .width(Length::Fill)
                    .padding(50)
                    .center_x(Length::Fill)
                    .style(theme::card_box),
            )
            .padding(22)
            .width(Length::Fill),
        )
        .direction(theme::slim_vertical())
        .style(theme::scrollable_dark)
        .height(Length::Fill)
        .into()
    } else if view_mode == HostViewMode::Grid {
        // Cuadrícula responsiva: 2 columnas amplias 16:9 a ancho estándar, 3 columnas en pantallas anchas (>= 1140 px)
        responsive(move |size| {
            let cols = if size.width >= 1140.0 {
                3
            } else if size.width >= 560.0 {
                2
            } else {
                1
            };
            let mut grid_col = column![].spacing(16);
            for chunk in filtered.chunks(cols) {
                let mut r = row![].spacing(16);
                for host in chunk {
                    let online = presence.get(&host.dto.address).copied().unwrap_or(false);
                    let menu_open = open_host_menu_addr == Some(host.dto.address.as_str());
                    r = r.push(host_grid_card(host, online, menu_open));
                }
                for _ in chunk.len()..cols {
                    r = r.push(space().width(Length::Fill));
                }
                grid_col = grid_col.push(r);
            }
            scrollable(container(grid_col).padding(22).width(Length::Fill))
                .direction(theme::slim_vertical())
                .style(theme::scrollable_dark)
                .height(Length::Fill)
                .into()
        })
        .width(Length::Fill)
        .height(Length::Fill)
        .into()
    } else {
        let mut list_col = column![].spacing(8);
        for host in filtered {
            let online = presence.get(&host.dto.address).copied().unwrap_or(false);
            list_col = list_col.push(host_list_row(host, online));
        }
        scrollable(container(list_col).padding(22).width(Length::Fill))
            .direction(theme::slim_vertical())
            .style(theme::scrollable_dark)
            .height(Length::Fill)
            .into()
    };

    column![
        container(top_section)
            .padding(Padding::from([18, 22]))
            .width(Length::Fill)
            .style(theme::canvas_box),
        container(space().height(1.0).width(Length::Fill)).style(theme::divider_box),
        body_area,
    ]
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

fn filter_tab_btn<'a>(
    label: impl Into<String>,
    active: bool,
    target: HostFilter,
) -> Element<'a, Message> {
    button(
        text(label.into())
            .font(if active { FONT_SEMIBOLD } else { FONT_MEDIUM })
            .size(12),
    )
    .padding(Padding::from([5, 12]))
    .style(theme::btn_nav(active))
    .on_press(Message::HostFilterChanged(target))
    .into()
}

fn host_grid_card<'a>(
    host: &'a HostUiItem,
    online: bool,
    menu_open: bool,
) -> Element<'a, Message> {
    let dto = &host.dto;
    let palette = theme::card_palette(dto.color_idx);
    let addr = dto.address.clone();
    let title = dto.name.clone();
    let codec = dto.codec;
    let top_radius = Radius {
        top_left: 11.0,
        top_right: 11.0,
        bottom_right: 0.0,
        bottom_left: 0.0,
    };

    let preview_visual: Element<'a, Message> = if let Some(ref handle) = host.thumb {
        image(handle.clone())
            .content_fit(ContentFit::Cover)
            .border_radius(top_radius)
            .width(Length::Fill)
            .height(152)
            .into()
    } else {
        container(
            column![
                icon(icons::monitor(), 30.0, theme::with_alpha(TEXT_PRIMARY, 0.24)),
                text(&dto.display_address)
                    .font(FONT_MONO)
                    .size(11)
                    .color(theme::with_alpha(TEXT_PRIMARY, 0.34)),
            ]
            .spacing(6)
            .align_x(Alignment::Center),
        )
        .width(Length::Fill)
        .height(152)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(theme::card_preview_gradient(palette))
        .into()
    };

    // Degradado inferior integrado en el botón para fundir capturas claras hacia #141821 sin bloquear clics
    let preview_with_scrim = stack![
        preview_visual,
        container(
            container(space().width(Length::Fill).height(62.0))
                .width(Length::Fill)
                .style(theme::preview_bottom_scrim),
        )
        .width(Length::Fill)
        .height(152)
        .align_y(Alignment::End),
    ];

    let connect_msg = Message::ConnectHost {
        address: addr.clone(),
        title: title.clone(),
        codec,
        quality: 100,
        fps: 30,
        password: String::new(),
    };

    let preview_btn = button(preview_with_scrim)
        .padding(0)
        .width(Length::Fill)
        .height(152)
        .style(theme::btn_card_surface)
        .on_press(connect_msg.clone());

    // Píldora flotante de presencia sobre la miniatura (arriba-izquierda)
    let online_pill = container(
        row![
            container(space().width(6).height(6)).style(theme::pill_box(
                if online { EMERALD } else { TEXT_MUTED },
                if online { EMERALD } else { TEXT_MUTED },
                if online { EMERALD } else { TEXT_MUTED },
                999.0,
            )),
            text(if online { "En línea" } else { "Desconectado" })
                .font(FONT_MEDIUM)
                .size(10.5),
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([3, 9]))
    .style(theme::pill_box(
        if online {
            Color::from_rgba(0.039, 0.145, 0.110, 0.86)
        } else {
            Color::from_rgba(0.043, 0.051, 0.067, 0.82)
        },
        if online {
            theme::with_alpha(EMERALD, 0.42)
        } else {
            theme::with_alpha(TEXT_PRIMARY, 0.10)
        },
        if online { EMERALD_LIGHT } else { TEXT_SOFT },
        999.0,
    ));

    // Botón estrella flotante sobre la miniatura (arriba-derecha)
    let star_btn = button(icon(
        icons::star(),
        13.0,
        if dto.favorite { AMBER } else { TEXT_SOFT },
    ))
    .padding(6)
    .style(theme::btn_overlay_icon)
    .on_press(Message::ToggleFavoriteHost(addr.clone()));

    let preview_overlay = container(
        row![online_pill, space().width(Length::Fill), star_btn].align_y(Alignment::Start),
    )
    .width(Length::Fill)
    .padding(10);

    let preview_area = stack![preview_btn, preview_overlay];

    // Bloque de título, ID, códec y último acceso (clicable para conectar directo)
    let info_block = button(
        column![
            text(&dto.name)
                .font(FONT_SEMIBOLD)
                .size(13.5)
                .color(TEXT_PRIMARY),
            row![
                text(&dto.display_address)
                    .font(FONT_MONO)
                    .size(11.5)
                    .color(TEXT_MUTED),
                container(
                    text(codec_label(codec))
                        .font(FONT_MONO)
                        .size(9.5)
                        .color(TEXT_SOFT)
                )
                .padding(Padding::from([2, 6]))
                .style(theme::pill_box(BG_ELEVATED, BORDER_SUBTLE, TEXT_SOFT, 4.0)),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                icon(icons::clock(), 11.0, TEXT_DIM),
                text(format_relative_time(Some(dto.last_connected)))
                    .size(11)
                    .color(TEXT_DIM),
            ]
            .spacing(5)
            .align_y(Alignment::Center),
        ]
        .spacing(5),
    )
    .padding(0)
    .width(Length::Fill)
    .style(theme::btn_card_surface)
    .on_press(connect_msg);

    let menu_btn = button(icon(
        icons::more_vertical(),
        15.0,
        if menu_open { TEXT_PRIMARY } else { TEXT_MUTED },
    ))
    .padding(Padding::from([5, 6]))
    .style(if menu_open {
        theme::btn_secondary
    } else {
        theme::btn_ghost
    })
    .on_press(Message::ToggleHostMenu(if menu_open {
        None
    } else {
        Some(addr.clone())
    }));

    let mut footer_col = column![
        row![info_block, menu_btn]
            .spacing(8)
            .align_y(Alignment::Start),
    ]
    .spacing(10)
    .padding(Padding {
        top: 11.0,
        right: 14.0,
        bottom: 13.0,
        left: 14.0,
    });

    if menu_open {
        let menu_strip = row![
            button(
                row![
                    icon(icons::lock(), 12.0, COBALT_LIGHT),
                    text("Con PIN").font(FONT_MEDIUM).size(11),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([5, 9]))
            .style(theme::btn_tinted(COBALT, COBALT_LIGHT, 7.0))
            .on_press(Message::OpenPasswordModal {
                address: addr.clone(),
                title,
                codec,
                quality: 100,
                fps: 30,
            }),
            button(
                row![
                    icon(icons::edit(), 12.0, TEXT_SOFT),
                    text("Editar").font(FONT_MEDIUM).size(11),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([5, 9]))
            .style(theme::btn_secondary)
            .on_press(Message::OpenEditHostModal(dto.id.clone())),
            space().width(Length::Fill),
            button(
                row![
                    icon(icons::trash(), 12.0, DANGER_LIGHT),
                    text("Eliminar").font(FONT_MEDIUM).size(11),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([5, 9]))
            .style(theme::btn_tinted(DANGER, DANGER_LIGHT, 7.0))
            .on_press(Message::DeleteHost(addr)),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        footer_col = footer_col
            .push(container(space().height(1.0).width(Length::Fill)).style(theme::divider_box))
            .push(menu_strip);
    }

    container(column![preview_area, footer_col])
        .clip(true)
        .width(Length::Fill)
        .style(theme::card_box)
        .into()
}

fn host_list_row<'a>(host: &'a HostUiItem, online: bool) -> Element<'a, Message> {
    let dto = &host.dto;
    let addr = dto.address.clone();
    let title = dto.name.clone();
    let codec = dto.codec;
    let dot_col = if online { EMERALD } else { TEXT_DIM };

    container(
        row![
            container(space().width(8).height(8))
                .style(theme::pill_box(dot_col, dot_col, dot_col, 999.0)),
            column![
                text(&dto.name)
                    .font(FONT_SEMIBOLD)
                    .size(13)
                    .color(TEXT_PRIMARY),
                text(&dto.display_address)
                    .font(FONT_MONO)
                    .size(11)
                    .color(TEXT_MUTED),
            ]
            .spacing(2)
            .width(Length::Fill),
            container(text(codec_label(codec)).font(FONT_MONO).size(10).color(TEXT_SOFT))
                .padding(Padding::from([3, 8]))
                .style(theme::pill_box(BG_ELEVATED, BORDER_SUBTLE, TEXT_SOFT, 6.0)),
            text(format_relative_time(Some(dto.last_connected)))
                .size(11)
                .color(TEXT_DIM),
            button(icon(
                icons::star(),
                13.0,
                if dto.favorite { AMBER } else { TEXT_DIM },
            ))
            .padding(6)
            .style(theme::btn_ghost)
            .on_press(Message::ToggleFavoriteHost(addr.clone())),
            button(
                row![
                    icon(icons::play(), 11.0, TEXT_PRIMARY),
                    text("Conectar").size(12),
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([6, 12]))
            .style(theme::btn_primary)
            .on_press(Message::ConnectHost {
                address: addr.clone(),
                title: title.clone(),
                codec,
                quality: 100,
                fps: 30,
                password: String::new(),
            }),
            button(icon(icons::lock(), 13.0, TEXT_SOFT))
                .padding(Padding::from([6, 8]))
                .style(theme::btn_secondary)
                .on_press(Message::OpenPasswordModal {
                    address: addr.clone(),
                    title,
                    codec,
                    quality: 100,
                    fps: 30,
                }),
            button(icon(icons::edit(), 13.0, TEXT_SOFT))
                .padding(Padding::from([6, 8]))
                .style(theme::btn_secondary)
                .on_press(Message::OpenEditHostModal(dto.id.clone())),
            button(icon(icons::trash(), 13.0, DANGER_LIGHT))
                .padding(Padding::from([6, 8]))
                .style(theme::btn_ghost)
                .on_press(Message::DeleteHost(addr)),
        ]
        .spacing(10)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([10, 14]))
    .width(Length::Fill)
    .style(theme::card_box)
    .into()
}

/// Modal para agregar o editar un equipo guardado (`HostModal`).
pub fn host_modal_overlay<'a>(modal: &'a HostModalState) -> Element<'a, Message> {
    let title = if modal.editing_id.is_some() {
        "Editar equipo"
    } else {
        "Agregar equipo"
    };

    let mut swatches = row![].spacing(8).align_y(Alignment::Center);
    let mut selected_name = CARD_PALETTES[0].name;
    for (idx, pal) in CARD_PALETTES.iter().enumerate() {
        let selected = (modal.color_idx as usize) % CARD_PALETTES.len() == idx;
        if selected {
            selected_name = pal.name;
        }
        swatches = swatches.push(
            button(
                container(space().width(22).height(22)).style(theme::pill_box(
                    pal.swatch,
                    if selected { TEXT_PRIMARY } else { Color::TRANSPARENT },
                    pal.swatch,
                    999.0,
                )),
            )
            .padding(if selected { 2 } else { 3 })
            .style(theme::btn_ghost)
            .on_press(Message::HostModalColorChanged(idx as u8)),
        );
    }
    swatches = swatches.push(text(selected_name).size(11).color(TEXT_MUTED));

    let dialog = container(
        column![
            row![
                text(title)
                    .font(FONT_SEMIBOLD)
                    .size(16)
                    .color(TEXT_PRIMARY)
                    .width(Length::Fill),
                button(icon(icons::x_close(), 15.0, TEXT_MUTED))
                    .padding(4)
                    .style(theme::btn_ghost)
                    .on_press(Message::HostModalCancel),
            ]
            .align_y(Alignment::Center),
            column![
                text("Nombre del equipo").size(12).color(TEXT_SOFT),
                text_input("Ej. PC Oficina, Servidor Ventas...", &modal.name)
                    .size(13)
                    .padding(Padding::from([8, 10]))
                    .style(theme::input_dark)
                    .on_input(Message::HostModalNameChanged)
                    .on_submit(Message::HostModalSave),
            ]
            .spacing(5),
            column![
                text("ID de 9 dígitos o IP LAN / Tailscale").size(12).color(TEXT_SOFT),
                text_input("Ej. 482 910 374 o 192.168.1.25", &modal.address)
                    .font(FONT_MONO)
                    .size(13)
                    .padding(Padding::from([8, 10]))
                    .style(theme::input_dark)
                    .on_input(Message::HostModalAddressChanged)
                    .on_submit(Message::HostModalSave),
            ]
            .spacing(5),
            column![
                text("Color de tarjeta").size(12).color(TEXT_SOFT),
                swatches,
            ]
            .spacing(6),
            row![
                space().width(Length::Fill),
                button(text("Cancelar").size(12))
                    .padding(Padding::from([8, 14]))
                    .style(theme::btn_secondary)
                    .on_press(Message::HostModalCancel),
                button(text("Guardar equipo").size(12))
                    .padding(Padding::from([8, 16]))
                    .style(theme::btn_primary)
                    .on_press_maybe(
                        (!modal.address.trim().is_empty()).then_some(Message::HostModalSave)
                    ),
            ]
            .spacing(8),
        ]
        .spacing(14),
    )
    .width(420)
    .padding(20)
    .style(theme::glass_panel);

    container(dialog)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(theme::modal_backdrop)
        .into()
}

/// Modal para ingresar contraseña / PIN local antes de conectar a un equipo.
pub fn password_modal_overlay<'a>(modal: &'a PasswordModalState) -> Element<'a, Message> {
    let dialog = container(
        column![
            row![
                icon(icons::lock(), 16.0, COBALT_LIGHT),
                text(format!("Conectar a {}", modal.title))
                    .font(FONT_SEMIBOLD)
                    .size(15)
                    .color(TEXT_PRIMARY)
                    .width(Length::Fill),
                button(icon(icons::x_close(), 15.0, TEXT_MUTED))
                    .padding(4)
                    .style(theme::btn_ghost)
                    .on_press(Message::PasswordModalCancel),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            text("Ingresa la contraseña o PIN configurado en el equipo remoto.")
                .size(12)
                .color(TEXT_MUTED),
            row![
                text_input("Contraseña o PIN...", &modal.password)
                    .secure(!modal.show_password)
                    .size(13)
                    .padding(Padding::from([8, 10]))
                    .style(theme::input_dark)
                    .on_input(Message::PasswordModalChanged)
                    .on_submit(Message::PasswordModalSubmit)
                    .width(Length::Fill),
                button(text(if modal.show_password { "Ocultar" } else { "Ver" }).size(11))
                    .padding(Padding::from([8, 10]))
                    .style(theme::btn_secondary)
                    .on_press(Message::PasswordModalToggleShow),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            row![
                space().width(Length::Fill),
                button(text("Cancelar").size(12))
                    .padding(Padding::from([8, 14]))
                    .style(theme::btn_secondary)
                    .on_press(Message::PasswordModalCancel),
                button(text("Conectar").size(12))
                    .padding(Padding::from([8, 16]))
                    .style(theme::btn_primary)
                    .on_press(Message::PasswordModalSubmit),
            ]
            .spacing(8),
        ]
        .spacing(12),
    )
    .width(400)
    .padding(20)
    .style(theme::glass_panel);

    container(dialog)
        .width(Length::Fill)
        .height(Length::Fill)
        .center_x(Length::Fill)
        .center_y(Length::Fill)
        .style(theme::modal_backdrop)
        .into()
}
