//! Cuadrícula visual Obsidian Craft de tarjetas de equipos guardados y recientes.

use crate::config::{display_address, normalize_address, SavedHost};
use crate::theme::{
    draw_star, draw_windows_logo, paint_vertical_gradient_banner, ACCENT_BLUE, ACCENT_TEAL,
    BANNER_GRADIENTS, BG_CARD, BG_SURFACE_ELEVATED, BORDER_SUBTLE, PILL_BLUE_BG, PILL_BLUE_BORDER,
    PILL_BLUE_TEXT, PILL_GREEN_BG, PILL_GREEN_BORDER, PILL_GREEN_TEXT, STATUS_ORANGE, TEXT_MUTED,
    TEXT_PRIMARY, TEXT_SECONDARY,
};
use eframe::egui::{self, Align, Color32, Layout, Pos2, Rect, Rounding, Sense, Stroke, Vec2};
use randydesk_proto::parse_numeric_id;
use std::collections::HashMap;

/// Pestaña activa para filtrar la lista de tarjetas de equipos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostTab {
    Recent,
    Favorites,
    All,
}

/// Modo de visualización de la lista de equipos (Cuadrícula visual o Lista compacta).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HostViewMode {
    #[default]
    Grid,
    List,
}

/// Acción disparada por el usuario sobre una tarjeta de equipo (índice sobre `hosts`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardAction {
    Connect(usize),
    ToggleFavorite(usize),
    Edit(usize),
    Delete(usize),
}

/// Renderiza la lista de equipos en modo cuadrícula o lista compacta; devuelve la acción disparada.
pub fn render_host_cards(
    ui: &mut egui::Ui,
    hosts: &[SavedHost],
    tab: HostTab,
    view_mode: HostViewMode,
    search: &str,
    online_map: &HashMap<String, bool>,
    thumbnails: &HashMap<String, egui::TextureHandle>,
) -> Option<CardAction> {
    let query = search.trim().to_lowercase();
    let mut indices: Vec<usize> = hosts
        .iter()
        .enumerate()
        .filter(|(_, h)| match tab {
            HostTab::Recent => h.last_connected > 0 || hosts.len() <= 8,
            HostTab::Favorites => h.favorite,
            HostTab::All => true,
        })
        .filter(|(_, h)| {
            query.is_empty()
                || h.name.to_lowercase().contains(&query)
                || h.address.to_lowercase().contains(&query)
        })
        .map(|(idx, _)| idx)
        .collect();

    if tab == HostTab::Recent {
        indices.sort_by(|&a, &b| hosts[b].last_connected.cmp(&hosts[a].last_connected));
    }

    if indices.is_empty() {
        ui.add_space(28.0);
        ui.vertical_centered(|ui| {
            let empty_msg = match tab {
                HostTab::Favorites => "No hay equipos marcados como favoritos.",
                HostTab::Recent => {
                    "No hay conexiones recientes todavía. Conéctate arriba o pulsa + Agregar."
                }
                HostTab::All => {
                    "No hay equipos guardados todavía. Pulsa + Agregar para guardar tus PCs."
                }
            };
            ui.label(egui::RichText::new(empty_msg).color(TEXT_MUTED));
        });
        return None;
    }

    let mut action: Option<CardAction> = None;

    if view_mode == HostViewMode::List {
        return render_compact_list(ui, hosts, &indices, online_map);
    }

    let card_w = 276.0_f32;
    let gap = 14.0_f32;
    let avail = ui.available_width().max(card_w);
    let cols = (((avail + gap) / (card_w + gap)).floor() as usize).max(1);

    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.spacing_mut().item_spacing = Vec2::new(gap, gap);
        for row in indices.chunks(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = gap;
                for &idx in row {
                    if let Some(act) =
                        render_single_card(ui, idx, &hosts[idx], online_map, thumbnails)
                    {
                        action = Some(act);
                    }
                }
            });
        }
    });

    action
}

/// Renderiza la vista de tabla compacta de alta densidad Obsidian Craft 2.0.
fn render_compact_list(
    ui: &mut egui::Ui,
    hosts: &[SavedHost],
    indices: &[usize],
    online_map: &HashMap<String, bool>,
) -> Option<CardAction> {
    let mut action: Option<CardAction> = None;
    let full_w = ui.available_width().max(520.0);

    egui::Frame::none()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .rounding(Rounding::same(11.0))
        .show(ui, |ui| {
            ui.set_width(full_w);

            // Cabecera de tabla
            egui::Frame::none()
                .fill(Color32::from_rgb(0x10, 0x14, 0x1D))
                .inner_margin(egui::Margin::symmetric(14.0, 9.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let name_w = (full_w - 370.0).max(150.0);
                        ui.add_sized(
                            [name_w, 14.0],
                            egui::Label::new(
                                egui::RichText::new("EQUIPO")
                                    .size(10.5)
                                    .strong()
                                    .color(TEXT_MUTED),
                            ),
                        );
                        ui.add_sized(
                            [140.0, 14.0],
                            egui::Label::new(
                                egui::RichText::new("ID / DIRECCIÓN")
                                    .size(10.5)
                                    .strong()
                                    .color(TEXT_MUTED),
                            ),
                        );
                        ui.add_sized(
                            [72.0, 14.0],
                            egui::Label::new(
                                egui::RichText::new("RED")
                                    .size(10.5)
                                    .strong()
                                    .color(TEXT_MUTED),
                            ),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new("ACCIÓN")
                                    .size(10.5)
                                    .strong()
                                    .color(TEXT_MUTED),
                            );
                        });
                    });
                });

            egui::ScrollArea::vertical()
                .id_salt("compact_hosts_list")
                .show(ui, |ui| {
                    for (pos, &idx) in indices.iter().enumerate() {
                        let host = &hosts[idx];
                        let online_state = parse_numeric_id(&host.address)
                            .and_then(|id| online_map.get(&id).copied());
                        let is_direct_ip =
                            host.address.contains('.') || host.address.contains(':');
                        let dot_col = match online_state {
                            Some(true) => ACCENT_TEAL,
                            Some(false) => TEXT_MUTED,
                            None if is_direct_ip => ACCENT_BLUE,
                            None => STATUS_ORANGE,
                        };

                        if pos > 0 {
                            let (sep_r, _) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), 1.0),
                                Sense::hover(),
                            );
                            ui.painter().rect_filled(sep_r, Rounding::ZERO, BORDER_SUBTLE);
                        }

                        let row_bg = if pos % 2 == 1 {
                            Color32::from_rgb(0x12, 0x16, 0x1F)
                        } else {
                            BG_CARD
                        };
                        egui::Frame::none()
                            .fill(row_bg)
                            .inner_margin(egui::Margin::symmetric(14.0, 9.0))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let name_w = (full_w - 370.0).max(150.0);
                                    ui.allocate_ui_with_layout(
                                        Vec2::new(name_w, 24.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            let (dot_r, _) = ui.allocate_exact_size(
                                                Vec2::splat(10.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().circle_filled(dot_r.center(), 3.8, dot_col);

                                            let (star_r, star_resp) = ui.allocate_exact_size(
                                                Vec2::splat(18.0),
                                                Sense::click(),
                                            );
                                            draw_star(
                                                ui.painter(),
                                                star_r.center(),
                                                6.0,
                                                if host.favorite {
                                                    STATUS_ORANGE
                                                } else {
                                                    Color32::from_rgb(0x42, 0x4B, 0x5E)
                                                },
                                            );
                                            if star_resp.clicked() {
                                                action = Some(CardAction::ToggleFavorite(idx));
                                            }

                                            ui.label(
                                                egui::RichText::new(truncate_text(&host.name, 26))
                                                    .size(13.0)
                                                    .strong()
                                                    .color(TEXT_PRIMARY),
                                            );
                                        },
                                    );

                                    let clean_addr = display_address(&host.address);
                                    ui.add_sized(
                                        [140.0, 20.0],
                                        egui::Label::new(
                                            egui::RichText::new(truncate_text(&clean_addr, 20))
                                                .size(11.5)
                                                .monospace()
                                                .color(TEXT_SECONDARY),
                                        ),
                                    );

                                    ui.allocate_ui_with_layout(
                                        Vec2::new(72.0, 22.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            let (lbl, bg, bd, fg) = if is_direct_ip {
                                                ("LAN", PILL_BLUE_BG, PILL_BLUE_BORDER, PILL_BLUE_TEXT)
                                            } else if online_state == Some(true) {
                                                (
                                                    "Relay",
                                                    PILL_GREEN_BG,
                                                    PILL_GREEN_BORDER,
                                                    PILL_GREEN_TEXT,
                                                )
                                            } else {
                                                (
                                                    "Relay",
                                                    BG_SURFACE_ELEVATED,
                                                    BORDER_SUBTLE,
                                                    TEXT_SECONDARY,
                                                )
                                            };
                                            egui::Frame::none()
                                                .fill(bg)
                                                .stroke(Stroke::new(1.0_f32, bd))
                                                .rounding(Rounding::same(99.0))
                                                .inner_margin(egui::Margin::symmetric(8.0, 2.0))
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

                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.menu_button("...", |ui| {
                                            let fav_label = if host.favorite {
                                                "Quitar de favoritos"
                                            } else {
                                                "Añadir a favoritos"
                                            };
                                            if ui.button(fav_label).clicked() {
                                                action = Some(CardAction::ToggleFavorite(idx));
                                                ui.close_menu();
                                            }
                                            if ui.button("Editar").clicked() {
                                                action = Some(CardAction::Edit(idx));
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                            if ui
                                                .button(
                                                    egui::RichText::new("Eliminar")
                                                        .color(Color32::from_rgb(240, 100, 100)),
                                                )
                                                .clicked()
                                            {
                                                action = Some(CardAction::Delete(idx));
                                                ui.close_menu();
                                            }
                                        });

                                        let online_btn = online_state == Some(true) || is_direct_ip;
                                        let btn = egui::Button::new(
                                            egui::RichText::new("Conectar")
                                                .size(11.5)
                                                .strong()
                                                .color(if online_btn {
                                                    Color32::WHITE
                                                } else {
                                                    TEXT_SECONDARY
                                                }),
                                        )
                                        .fill(if online_btn {
                                            ACCENT_BLUE
                                        } else {
                                            BG_SURFACE_ELEVATED
                                        })
                                        .rounding(Rounding::same(6.0));
                                        if ui.add_sized([82.0, 26.0], btn).clicked() {
                                            action = Some(CardAction::Connect(idx));
                                        }
                                    });
                                });
                            });
                    }
                });
        });

    action
}

fn render_single_card(
    ui: &mut egui::Ui,
    idx: usize,
    host: &SavedHost,
    online_map: &HashMap<String, bool>,
    thumbnails: &HashMap<String, egui::TextureHandle>,
) -> Option<CardAction> {
    let card_size = Vec2::new(276.0, 162.0);
    let banner_h = 98.0;
    let footer_h = card_size.y - banner_h;
    let mut action: Option<CardAction> = None;

    let (card_rect, _) = ui.allocate_exact_size(card_size, Sense::hover());
    let banner_rect = Rect::from_min_size(card_rect.min, Vec2::new(card_size.x, banner_h));
    let footer_rect = Rect::from_min_size(
        Pos2::new(card_rect.min.x, card_rect.min.y + banner_h),
        Vec2::new(card_size.x, footer_h),
    );

    let click_area =
        Rect::from_min_size(card_rect.min, Vec2::new(card_size.x - 42.0, card_size.y));
    let click_resp = ui.interact(
        click_area,
        ui.id().with(("card_click", idx)),
        Sense::click(),
    );
    let banner_only_resp = ui.interact(
        banner_rect,
        ui.id().with(("card_banner", idx)),
        Sense::click(),
    );
    let hovered = click_resp.hovered() || banner_only_resp.hovered();

    let painter = ui.painter();
    let norm_addr = normalize_address(&host.address);
    if let Some(tex) = thumbnails.get(&norm_addr) {
        let inset_rect = banner_rect.shrink2(Vec2::new(1.0, 1.0));
        painter.rect_filled(
            banner_rect,
            Rounding {
                nw: 12.0,
                ne: 12.0,
                sw: 0.0,
                se: 0.0,
            },
            BG_CARD,
        );
        painter.image(
            tex.id(),
            inset_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        painter.rect_filled(
            inset_rect,
            Rounding::ZERO,
            Color32::from_rgba_unmultiplied(8, 12, 20, 56),
        );
    } else {
        let (top_col, bot_col) = BANNER_GRADIENTS[(host.color_idx as usize) % BANNER_GRADIENTS.len()];
        paint_vertical_gradient_banner(painter, banner_rect, 12.0, top_col, bot_col);
    }

    painter.rect_filled(
        footer_rect,
        Rounding {
            nw: 0.0,
            ne: 0.0,
            sw: 12.0,
            se: 12.0,
        },
        BG_CARD,
    );

    // Pill superior izquierda de estado (En línea / Sin conexión / LAN)
    let is_direct_ip = host.address.contains('.') || host.address.contains(':');
    let online_state = parse_numeric_id(&host.address).and_then(|id| online_map.get(&id).copied());
    let (status_txt, pill_bg, pill_bd, pill_fg, pill_dot) = match online_state {
        Some(true) => (
            "En línea",
            PILL_GREEN_BG,
            PILL_GREEN_BORDER,
            PILL_GREEN_TEXT,
            ACCENT_TEAL,
        ),
        Some(false) => (
            "Sin conexión",
            BG_SURFACE_ELEVATED,
            BORDER_SUBTLE,
            TEXT_SECONDARY,
            TEXT_MUTED,
        ),
        None if is_direct_ip => (
            "LAN Directo",
            PILL_BLUE_BG,
            PILL_BLUE_BORDER,
            PILL_BLUE_TEXT,
            ACCENT_BLUE,
        ),
        None => (
            "Relay E2E",
            Color32::from_rgb(0x0B, 0x10, 0x1A),
            Color32::from_rgb(0x2A, 0x35, 0x4A),
            TEXT_SECONDARY,
            STATUS_ORANGE,
        ),
    };
    let badge_w = if status_txt.len() > 9 { 86.0 } else { 70.0 };
    let badge_rect = Rect::from_min_size(
        Pos2::new(banner_rect.min.x + 10.0, banner_rect.min.y + 10.0),
        Vec2::new(badge_w, 20.0),
    );
    painter.rect_filled(badge_rect, Rounding::same(99.0), pill_bg);
    painter.rect_stroke(badge_rect, Rounding::same(99.0), Stroke::new(1.0_f32, pill_bd));
    painter.circle_filled(
        Pos2::new(badge_rect.min.x + 9.0, badge_rect.center().y),
        2.8,
        pill_dot,
    );
    painter.text(
        Pos2::new(badge_rect.min.x + 16.0, badge_rect.center().y),
        egui::Align2::LEFT_CENTER,
        status_txt,
        egui::FontId::proportional(10.0),
        pill_fg,
    );

    // Estrella vectorial superior derecha si es favorito
    if host.favorite {
        draw_star(
            painter,
            Pos2::new(banner_rect.max.x - 18.0, banner_rect.min.y + 19.0),
            7.0,
            STATUS_ORANGE,
        );
    }

    // Botón CTA flotante "Conectar ahora" al pasar el cursor, o logotipo Windows / transporte
    if hovered {
        let cta_rect = Rect::from_center_size(
            Pos2::new(banner_rect.center().x, banner_rect.center().y + 8.0),
            Vec2::new(112.0, 26.0),
        );
        painter.rect_filled(cta_rect, Rounding::same(7.0), ACCENT_BLUE);
        painter.text(
            cta_rect.center(),
            egui::Align2::CENTER_CENTER,
            "Conectar ahora",
            egui::FontId::proportional(11.5),
            Color32::WHITE,
        );
    } else if !thumbnails.contains_key(&norm_addr) {
        draw_windows_logo(
            painter,
            Pos2::new(banner_rect.center().x, banner_rect.min.y + 56.0),
            28.0,
        );
    }

    // Pie de tarjeta: nombre arriba con punto de estado + ID/IP en monoespaciada abajo
    let name_y = footer_rect.min.y + 21.0;
    let dot_color = match online_state {
        Some(true) => ACCENT_TEAL,
        Some(false) => TEXT_MUTED,
        None if is_direct_ip => ACCENT_BLUE,
        None => STATUS_ORANGE,
    };
    painter.circle_filled(
        Pos2::new(footer_rect.min.x + 16.0, name_y),
        3.5,
        dot_color,
    );
    painter.text(
        Pos2::new(footer_rect.min.x + 26.0, name_y),
        egui::Align2::LEFT_CENTER,
        truncate_text(&host.name, 22),
        egui::FontId::proportional(13.0),
        TEXT_PRIMARY,
    );

    let clean_addr = display_address(&host.address);
    painter.text(
        Pos2::new(footer_rect.min.x + 14.0, footer_rect.min.y + 44.0),
        egui::Align2::LEFT_CENTER,
        truncate_text(&clean_addr, 24),
        egui::FontId::monospace(11.5),
        TEXT_SECONDARY,
    );

    // Borde fino (cobalto al pasar el puntero)
    let stroke = if hovered {
        Stroke::new(1.2_f32, ACCENT_BLUE)
    } else {
        Stroke::new(1.0_f32, BORDER_SUBTLE)
    };
    painter.rect_stroke(card_rect, Rounding::same(12.0), stroke);

    // Botón menú "..." limpio sin doble recuadro detrás
    let menu_rect = Rect::from_min_size(
        Pos2::new(footer_rect.max.x - 40.0, footer_rect.min.y + 17.0),
        Vec2::new(28.0, 28.0),
    );
    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(menu_rect), |ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.menu_button("...", |ui| {
                if ui.button("Conectar").clicked() {
                    action = Some(CardAction::Connect(idx));
                    ui.close_menu();
                }
                let fav_label = if host.favorite {
                    "Quitar de favoritos"
                } else {
                    "Añadir a favoritos"
                };
                if ui.button(fav_label).clicked() {
                    action = Some(CardAction::ToggleFavorite(idx));
                    ui.close_menu();
                }
                if ui.button("Editar").clicked() {
                    action = Some(CardAction::Edit(idx));
                    ui.close_menu();
                }
                ui.separator();
                if ui
                    .button(
                        egui::RichText::new("Eliminar")
                            .color(Color32::from_rgb(240, 100, 100)),
                    )
                    .clicked()
                {
                    action = Some(CardAction::Delete(idx));
                    ui.close_menu();
                }
            });
        });
    });

    if action.is_none() && (click_resp.clicked() || banner_only_resp.clicked()) {
        action = Some(CardAction::Connect(idx));
    }

    action
}

fn truncate_text(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_string()
    } else {
        let head: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{head}...")
    }
}
