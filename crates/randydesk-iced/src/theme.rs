//! Sistema de diseño **Obsidian Craft 2.0** para Iced 0.14 (paleta exacta, tipografías y estilos de widgets).

use iced::border::Radius;
use iced::font::{Family, Weight};
use iced::gradient::Linear;
use iced::overlay::menu;
use iced::widget::{
    button, container, pick_list, progress_bar, scrollable, slider, text_input, toggler,
};
use iced::{color, Background, Border, Color, Font, Gradient, Radians, Shadow, Theme, Vector};

// ========================= Paleta Obsidian Craft 2.0 =========================

pub const BG_CANVAS: Color = color!(0x0B0D11);
pub const BG_TITLEBAR: Color = color!(0x0E1117);
pub const BG_SIDEBAR: Color = color!(0x101319);
pub const BG_CARD: Color = color!(0x141821);
pub const BG_ELEVATED: Color = color!(0x1B202C);
pub const BG_ELEVATED_HOVER: Color = color!(0x232A3A);
pub const BG_GLASS: Color = Color::from_rgba(0.059, 0.075, 0.110, 0.96);

pub const BORDER_SUBTLE: Color = color!(0x1F2533);
pub const BORDER_STRONG: Color = color!(0x2A3347);

pub const TEXT_PRIMARY: Color = color!(0xFFFFFF);
pub const TEXT_BODY: Color = color!(0xE6EDF3);
pub const TEXT_SOFT: Color = color!(0xC9D1D9);
pub const TEXT_MUTED: Color = color!(0x8B949E);
pub const TEXT_DIM: Color = color!(0x6E7681);

pub const COBALT: Color = color!(0x2F81F7);
pub const COBALT_HOVER: Color = color!(0x3B8CFF);
pub const COBALT_LIGHT: Color = color!(0x79B8FF);

pub const EMERALD: Color = color!(0x10B981);
pub const EMERALD_LIGHT: Color = color!(0x6EE7B7);

pub const AMBER: Color = color!(0xF59E0B);
pub const AMBER_LIGHT: Color = color!(0xFCD34D);

pub const DANGER: Color = color!(0xEF4444);
pub const DANGER_LIGHT: Color = color!(0xFCA5A5);

pub const FONT_MEDIUM: Font = Font {
    family: Family::SansSerif,
    weight: Weight::Medium,
    ..Font::DEFAULT
};

pub const FONT_SEMIBOLD: Font = Font {
    family: Family::SansSerif,
    weight: Weight::Semibold,
    ..Font::DEFAULT
};

pub const FONT_BOLD: Font = Font {
    family: Family::SansSerif,
    weight: Weight::Bold,
    ..Font::DEFAULT
};

pub const FONT_MONO: Font = Font::MONOSPACE;

pub const FONT_MONO_BOLD: Font = Font {
    family: Family::Monospace,
    weight: Weight::Bold,
    ..Font::MONOSPACE
};

/// Devuelve un color con canal alfa personalizado.
pub const fn with_alpha(c: Color, a: f32) -> Color {
    Color { a, ..c }
}

/// Tema global de Iced calibrado a Obsidian Craft 2.0.
pub fn obsidian_theme() -> Theme {
    Theme::custom(
        "Obsidian Craft 2.0".to_string(),
        iced::theme::Palette {
            background: BG_CANVAS,
            text: TEXT_BODY,
            primary: COBALT,
            success: EMERALD,
            warning: AMBER,
            danger: DANGER,
        },
    )
}

/// Paleta de acento para tarjetas de equipos sin miniatura.
#[derive(Debug, Clone, Copy)]
pub struct CardPalette {
    pub name: &'static str,
    pub swatch: Color,
    pub grad_start: Color,
    pub grad_mid: Color,
    pub grad_end: Color,
}

pub const CARD_PALETTES: [CardPalette; 6] = [
    CardPalette {
        name: "Cobalto",
        swatch: color!(0x2F81F7),
        grad_start: color!(0x17284A),
        grad_mid: color!(0x131C30),
        grad_end: color!(0x0E131D),
    },
    CardPalette {
        name: "Esmeralda",
        swatch: color!(0x10B981),
        grad_start: color!(0x0E332B),
        grad_mid: color!(0x102022),
        grad_end: color!(0x0E131D),
    },
    CardPalette {
        name: "Índigo",
        swatch: color!(0x6366F1),
        grad_start: color!(0x221F4B),
        grad_mid: color!(0x171832),
        grad_end: color!(0x0E131D),
    },
    CardPalette {
        name: "Ámbar",
        swatch: color!(0xF59E0B),
        grad_start: color!(0x3A2812),
        grad_mid: color!(0x211B16),
        grad_end: color!(0x0E131D),
    },
    CardPalette {
        name: "Cian",
        swatch: color!(0x06B6D4),
        grad_start: color!(0x0F313D),
        grad_mid: color!(0x121F2B),
        grad_end: color!(0x0E131D),
    },
    CardPalette {
        name: "Carmesí",
        swatch: color!(0xF43F5E),
        grad_start: color!(0x3D1623),
        grad_mid: color!(0x221520),
        grad_end: color!(0x0E131D),
    },
];

pub fn card_palette(idx: u8) -> CardPalette {
    CARD_PALETTES[(idx as usize) % CARD_PALETTES.len()]
}

// ========================= Estilos de Contenedores =========================

pub fn canvas_box(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_CANVAS)),
        text_color: Some(TEXT_BODY),
        ..Default::default()
    }
}

pub fn titlebar_box(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_TITLEBAR)),
        text_color: Some(TEXT_BODY),
        ..Default::default()
    }
}

pub fn sidebar_box(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_SIDEBAR)),
        text_color: Some(TEXT_BODY),
        ..Default::default()
    }
}

/// Contenedor segmentado compacto (`#0F1219`) para pestañas de filtro, buscador y alternador de vista.
pub fn segment_box(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(color!(0x0F1219))),
        border: Border {
            color: BORDER_SUBTLE,
            width: 1.0,
            radius: Radius::new(9.0),
        },
        text_color: Some(TEXT_BODY),
        ..Default::default()
    }
}

/// Barra sutil superior con resplandor cobalto (`1.5 px`) para resaltar tarjetas clave como `Este equipo`.
pub fn card_top_accent_bar(_theme: &Theme) -> container::Style {
    let grad = Linear::new(Radians(std::f32::consts::FRAC_PI_2))
        .add_stop(0.0, Color::TRANSPARENT)
        .add_stop(0.5, with_alpha(COBALT, 0.55))
        .add_stop(1.0, Color::TRANSPARENT);
    container::Style {
        background: Some(Background::Gradient(Gradient::Linear(grad))),
        ..Default::default()
    }
}

/// Degradado oscuro inferior sobre miniaturas para fundir capturas claras contra el fondo `#141821`.
pub fn preview_bottom_scrim(_theme: &Theme) -> container::Style {
    let grad = Linear::new(Radians(std::f32::consts::PI))
        .add_stop(0.0, Color::TRANSPARENT)
        .add_stop(0.52, with_alpha(BG_CARD, 0.25))
        .add_stop(1.0, with_alpha(BG_CARD, 0.96));
    container::Style {
        background: Some(Background::Gradient(Gradient::Linear(grad))),
        ..Default::default()
    }
}

pub fn card_box(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_CARD)),
        border: Border {
            color: BORDER_SUBTLE,
            width: 1.0,
            radius: Radius::new(12.0),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
            offset: Vector::new(0.0, 4.0),
            blur_radius: 14.0,
        },
        text_color: Some(TEXT_BODY),
        ..Default::default()
    }
}

pub fn inset_box(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_CANVAS)),
        border: Border {
            color: BORDER_SUBTLE,
            width: 1.0,
            radius: Radius::new(8.0),
        },
        text_color: Some(TEXT_BODY),
        ..Default::default()
    }
}

pub fn glass_panel(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BG_GLASS)),
        border: Border {
            color: BORDER_STRONG,
            width: 1.0,
            radius: Radius::new(14.0),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.65),
            offset: Vector::new(0.0, 10.0),
            blur_radius: 28.0,
        },
        text_color: Some(TEXT_BODY),
        ..Default::default()
    }
}

pub fn floating_bar_box(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(0.055, 0.067, 0.090, 0.94))),
        border: Border {
            color: BORDER_STRONG,
            width: 1.0,
            radius: Radius::new(999.0),
        },
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.65),
            offset: Vector::new(0.0, 8.0),
            blur_radius: 24.0,
        },
        text_color: Some(TEXT_BODY),
        ..Default::default()
    }
}

pub fn modal_backdrop(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::from_rgba(0.02, 0.03, 0.05, 0.78))),
        ..Default::default()
    }
}

pub fn card_preview_gradient(palette: CardPalette) -> impl Fn(&Theme) -> container::Style {
    move |_theme| {
        let grad = Linear::new(Radians(std::f32::consts::FRAC_PI_4 * 3.0))
            .add_stop(0.0, palette.grad_start)
            .add_stop(0.55, palette.grad_mid)
            .add_stop(1.0, palette.grad_end);
        container::Style {
            background: Some(Background::Gradient(Gradient::Linear(grad))),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius {
                    top_left: 11.0,
                    top_right: 11.0,
                    bottom_right: 0.0,
                    bottom_left: 0.0,
                },
            },
            ..Default::default()
        }
    }
}

/// Contenedor tipo píldora/insignia con tono semántico.
pub fn pill_box(
    bg: Color,
    border: Color,
    text: Color,
    radius: f32,
) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(bg)),
        border: Border {
            color: border,
            width: 1.0,
            radius: Radius::new(radius),
        },
        text_color: Some(text),
        ..Default::default()
    }
}

/// Divisor horizontal fino (`1px`).
pub fn divider_box(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BORDER_SUBTLE)),
        ..Default::default()
    }
}

/// Banner de alerta con tono semántico (ámbar, rojo, azul, verde).
pub fn alert_banner(accent: Color, text: Color) -> impl Fn(&Theme) -> container::Style {
    move |_theme| container::Style {
        background: Some(Background::Color(with_alpha(accent, 0.12))),
        border: Border {
            color: with_alpha(accent, 0.35),
            width: 1.0,
            radius: Radius::new(12.0),
        },
        text_color: Some(text),
        ..Default::default()
    }
}

// ========================= Estilos de Botones =========================

pub fn btn_primary(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, tc) = match status {
        button::Status::Active => (COBALT, TEXT_PRIMARY),
        button::Status::Hovered => (COBALT_HOVER, TEXT_PRIMARY),
        button::Status::Pressed => (color!(0x2563EB), TEXT_PRIMARY),
        button::Status::Disabled => (with_alpha(COBALT, 0.30), with_alpha(TEXT_PRIMARY, 0.48)),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: tc,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: Radius::new(8.0),
        },
        ..Default::default()
    }
}

/// Botón flotante oscuro translúcido para superponer sobre miniaturas (ej. estrella de favorito).
pub fn btn_overlay_icon(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, border) = match status {
        button::Status::Hovered => (
            Color::from_rgba(0.043, 0.051, 0.067, 0.92),
            with_alpha(TEXT_PRIMARY, 0.24),
        ),
        button::Status::Pressed => (
            Color::from_rgba(0.043, 0.051, 0.067, 0.98),
            with_alpha(COBALT, 0.65),
        ),
        _ => (
            Color::from_rgba(0.043, 0.051, 0.067, 0.76),
            with_alpha(TEXT_PRIMARY, 0.12),
        ),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: TEXT_PRIMARY,
        border: Border {
            color: border,
            width: 1.0,
            radius: Radius::new(7.0),
        },
        ..Default::default()
    }
}

/// Botón invisible de superficie completa para el área clicable de tarjeta sin duplicar bordes.
pub fn btn_card_surface(_theme: &Theme, status: button::Status) -> button::Style {
    let bg = match status {
        button::Status::Hovered => with_alpha(TEXT_PRIMARY, 0.03),
        button::Status::Pressed => with_alpha(COBALT, 0.06),
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: TEXT_BODY,
        border: Border::default(),
        ..Default::default()
    }
}

pub fn btn_secondary(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, border, tc) = match status {
        button::Status::Active => (BG_ELEVATED, BORDER_STRONG, TEXT_BODY),
        button::Status::Hovered => (BG_ELEVATED_HOVER, with_alpha(COBALT, 0.5), TEXT_PRIMARY),
        button::Status::Pressed => (BG_CARD, COBALT, TEXT_PRIMARY),
        button::Status::Disabled => (
            with_alpha(BG_ELEVATED, 0.5),
            with_alpha(BORDER_SUBTLE, 0.5),
            TEXT_DIM,
        ),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: tc,
        border: Border {
            color: border,
            width: 1.0,
            radius: Radius::new(8.0),
        },
        ..Default::default()
    }
}

pub fn btn_ghost(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, tc) = match status {
        button::Status::Active => (Color::TRANSPARENT, TEXT_MUTED),
        button::Status::Hovered => (BG_ELEVATED, TEXT_PRIMARY),
        button::Status::Pressed => (BG_CARD, TEXT_PRIMARY),
        button::Status::Disabled => (Color::TRANSPARENT, with_alpha(TEXT_DIM, 0.5)),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: tc,
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: Radius::new(7.0),
        },
        ..Default::default()
    }
}

pub fn btn_tinted(
    accent: Color,
    text: Color,
    radius: f32,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let alpha = match status {
            button::Status::Active => 0.14,
            button::Status::Hovered => 0.24,
            button::Status::Pressed => 0.30,
            button::Status::Disabled => 0.06,
        };
        let tc = if matches!(status, button::Status::Disabled) {
            with_alpha(text, 0.45)
        } else {
            text
        };
        button::Style {
            background: Some(Background::Color(with_alpha(accent, alpha))),
            text_color: tc,
            border: Border {
                color: with_alpha(accent, 0.35),
                width: 1.0,
                radius: Radius::new(radius),
            },
            ..Default::default()
        }
    }
}

pub fn btn_nav(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border, tc) = if active {
            (BG_ELEVATED, BORDER_STRONG, TEXT_PRIMARY)
        } else {
            match status {
                button::Status::Hovered => (BG_CARD, Color::TRANSPARENT, TEXT_BODY),
                button::Status::Pressed => (BG_ELEVATED, Color::TRANSPARENT, TEXT_PRIMARY),
                _ => (Color::TRANSPARENT, Color::TRANSPARENT, TEXT_MUTED),
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: tc,
            border: Border {
                color: border,
                width: if active { 1.0 } else { 0.0 },
                radius: Radius::new(8.0),
            },
            ..Default::default()
        }
    }
}

pub fn btn_tab(active: bool, is_session: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let (bg, border, tc) = if active {
            (
                BG_ELEVATED,
                if is_session {
                    with_alpha(COBALT, 0.5)
                } else {
                    BORDER_STRONG
                },
                TEXT_PRIMARY,
            )
        } else {
            match status {
                button::Status::Hovered => (BG_CARD, BORDER_SUBTLE, TEXT_BODY),
                _ => (
                    if is_session {
                        with_alpha(BG_CARD, 0.65)
                    } else {
                        Color::TRANSPARENT
                    },
                    if is_session {
                        with_alpha(BORDER_SUBTLE, 0.8)
                    } else {
                        Color::TRANSPARENT
                    },
                    TEXT_MUTED,
                ),
            }
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: tc,
            border: Border {
                color: border,
                width: 1.0,
                radius: Radius::new(6.0),
            },
            ..Default::default()
        }
    }
}

pub fn btn_titlebar_ctrl(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, tc) = match status {
        button::Status::Hovered => (BG_ELEVATED, TEXT_PRIMARY),
        button::Status::Pressed => (BG_CARD, TEXT_PRIMARY),
        _ => (Color::TRANSPARENT, TEXT_MUTED),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: tc,
        border: Border::default(),
        ..Default::default()
    }
}

pub fn btn_titlebar_close(_theme: &Theme, status: button::Status) -> button::Style {
    let (bg, tc) = match status {
        button::Status::Hovered => (DANGER, TEXT_PRIMARY),
        button::Status::Pressed => (color!(0xDC2626), TEXT_PRIMARY),
        _ => (Color::TRANSPARENT, TEXT_MUTED),
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: tc,
        border: Border::default(),
        ..Default::default()
    }
}

// ========================= Inputs, PickList, Toggler, Progress =========================

pub fn input_dark(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Focused { .. } => COBALT,
        text_input::Status::Hovered => BORDER_STRONG,
        _ => BORDER_SUBTLE,
    };
    text_input::Style {
        background: Background::Color(BG_CANVAS),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: Radius::new(8.0),
        },
        icon: TEXT_DIM,
        placeholder: TEXT_DIM,
        value: TEXT_PRIMARY,
        selection: with_alpha(COBALT, 0.35),
    }
}

pub fn pick_list_dark(_theme: &Theme, status: pick_list::Status) -> pick_list::Style {
    let border_color = match status {
        pick_list::Status::Opened { .. } => COBALT,
        pick_list::Status::Hovered => BORDER_STRONG,
        pick_list::Status::Active => color!(0x252D3D),
    };
    pick_list::Style {
        text_color: TEXT_BODY,
        placeholder_color: TEXT_DIM,
        handle_color: TEXT_MUTED,
        background: Background::Color(BG_ELEVATED),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: Radius::new(8.0),
        },
    }
}

pub fn toggler_obsidian(_theme: &Theme, status: toggler::Status) -> toggler::Style {
    let is_toggled = match status {
        toggler::Status::Active { is_toggled }
        | toggler::Status::Hovered { is_toggled }
        | toggler::Status::Disabled { is_toggled } => is_toggled,
    };
    let bg = if is_toggled { COBALT } else { BG_ELEVATED };
    let border = if is_toggled { COBALT_HOVER } else { BORDER_STRONG };
    toggler::Style {
        background: Background::Color(bg),
        background_border_width: 1.0,
        background_border_color: border,
        foreground: Background::Color(TEXT_PRIMARY),
        foreground_border_width: 0.0,
        foreground_border_color: Color::TRANSPARENT,
        text_color: Some(TEXT_BODY),
        border_radius: Some(Radius::new(999.0)),
        padding_ratio: 0.16,
    }
}

/// Input transparente sin bordes para integrarse dentro de contenedores Obsidian (Command Bar y Buscador).
pub fn input_ghost(_theme: &Theme, _status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: Radius::new(0.0),
        },
        icon: TEXT_DIM,
        placeholder: TEXT_DIM,
        value: TEXT_PRIMARY,
        selection: with_alpha(COBALT, 0.35),
    }
}

/// Estilo de menú desplegable oscuro para todos los `pick_list`.
pub fn menu_dark(_theme: &Theme) -> menu::Style {
    menu::Style {
        background: Background::Color(BG_CARD),
        border: Border {
            color: BORDER_STRONG,
            width: 1.0,
            radius: Radius::new(10.0),
        },
        text_color: TEXT_SOFT,
        selected_text_color: TEXT_PRIMARY,
        selected_background: Background::Color(with_alpha(COBALT, 0.24)),
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.55),
            offset: Vector::new(0.0, 8.0),
            blur_radius: 20.0,
        },
    }
}

/// Dirección vertical estándar con barra de desplazamiento fina de 5 px (estética Obsidian Craft).
pub fn slim_vertical() -> scrollable::Direction {
    scrollable::Direction::Vertical(
        scrollable::Scrollbar::new()
            .width(6)
            .scroller_width(5)
            .margin(2),
    )
}

/// Estilo de `scrollable` oscuro con barra delgada redondeada y riel transparente.
pub fn scrollable_dark(_theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let base_thumb = color!(0x222938);
    let hover_thumb = color!(0x354058);
    let active_thumb = with_alpha(COBALT, 0.85);

    let (v_thumb, h_thumb) = match status {
        scrollable::Status::Active { .. } => (base_thumb, base_thumb),
        scrollable::Status::Hovered {
            is_vertical_scrollbar_hovered,
            is_horizontal_scrollbar_hovered,
            ..
        } => (
            if is_vertical_scrollbar_hovered {
                hover_thumb
            } else {
                base_thumb
            },
            if is_horizontal_scrollbar_hovered {
                hover_thumb
            } else {
                base_thumb
            },
        ),
        scrollable::Status::Dragged {
            is_vertical_scrollbar_dragged,
            is_horizontal_scrollbar_dragged,
            ..
        } => (
            if is_vertical_scrollbar_dragged {
                active_thumb
            } else {
                base_thumb
            },
            if is_horizontal_scrollbar_dragged {
                active_thumb
            } else {
                base_thumb
            },
        ),
    };

    let rail = |thumb: Color| scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller {
            background: Background::Color(thumb),
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::new(999.0),
            },
        },
    };

    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: rail(v_thumb),
        horizontal_rail: rail(h_thumb),
        gap: None,
        auto_scroll: scrollable::AutoScroll {
            background: Background::Color(BG_GLASS),
            border: Border {
                color: BORDER_STRONG,
                width: 1.0,
                radius: Radius::new(999.0),
            },
            shadow: Shadow::default(),
            icon: TEXT_SOFT,
        },
    }
}

/// Estilo de deslizador (`slider`) cobalto minimalista para calidad y volumen en sesión remota.
pub fn slider_obsidian(_theme: &Theme, status: slider::Status) -> slider::Style {
    let (handle_bg, border_col) = match status {
        slider::Status::Active => (TEXT_PRIMARY, COBALT),
        slider::Status::Hovered => (TEXT_PRIMARY, COBALT_HOVER),
        slider::Status::Dragged => (COBALT_LIGHT, COBALT_HOVER),
    };
    slider::Style {
        rail: slider::Rail {
            backgrounds: (
                Background::Color(COBALT),
                Background::Color(BG_ELEVATED),
            ),
            width: 4.0,
            border: Border {
                color: Color::TRANSPARENT,
                width: 0.0,
                radius: Radius::new(999.0),
            },
        },
        handle: slider::Handle {
            shape: slider::HandleShape::Circle { radius: 6.5 },
            background: Background::Color(handle_bg),
            border_width: 2.0,
            border_color: border_col,
        },
    }
}

pub fn progress_bar_tone(bar_color: Color) -> impl Fn(&Theme) -> progress_bar::Style {
    move |_theme| progress_bar::Style {
        background: Background::Color(BG_CANVAS),
        bar: Background::Color(bar_color),
        border: Border {
            color: BORDER_SUBTLE,
            width: 1.0,
            radius: Radius::new(999.0),
        },
    }
}
