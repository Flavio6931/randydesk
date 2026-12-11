//! Funciones puras de formato en español para métricas, fechas, tamaños, ETA y rutas remotas.

use crate::theme::{AMBER, AMBER_LIGHT, DANGER, DANGER_LIGHT, EMERALD, EMERALD_LIGHT};
use iced::Color;
use randydesk_proto::CodecKind;
use std::time::{SystemTime, UNIX_EPOCH};

/// Devuelve los segundos Unix actuales.
pub fn now_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Formatea una marca Unix (segundos o milisegundos) como texto relativo en español.
pub fn format_relative_time(timestamp: Option<u64>) -> String {
    let Some(ts) = timestamp.filter(|&v| v > 0) else {
        return "Nunca".to_string();
    };
    let secs = if ts > 1_000_000_000_000 { ts / 1000 } else { ts };
    let now = now_unix_secs();
    let diff = now.saturating_sub(secs);
    if diff < 45 {
        return "Hace un momento".to_string();
    }
    let mins = diff / 60;
    if mins < 60 {
        return format!("Hace {mins} min");
    }
    let hrs = mins / 60;
    if hrs < 24 {
        return format!("Hace {hrs} h");
    }
    let days = hrs / 24;
    if days == 1 {
        return "Ayer".to_string();
    }
    if days < 30 {
        return format!("Hace {days} días");
    }
    let months = days / 30;
    if months < 12 {
        return format!("Hace {months} mes{}", if months > 1 { "es" } else { "" });
    }
    let years = months / 12;
    format!("Hace {years} año{}", if years > 1 { "s" } else { "" })
}

/// Formatea un timestamp Unix a hora local HH:MM usando la zona horaria de Windows.
pub fn format_chat_time(timestamp_unix: u64) -> String {
    if timestamp_unix == 0 {
        return String::new();
    }
    let secs = if timestamp_unix > 1_000_000_000_000 {
        timestamp_unix / 1000
    } else {
        timestamp_unix
    };
    let local_secs = (secs as i64).saturating_add(local_utc_offset_secs());
    let day_secs = local_secs.rem_euclid(86_400);
    let h = day_secs / 3600;
    let m = (day_secs % 3600) / 60;
    format!("{h:02}:{m:02}")
}

fn local_utc_offset_secs() -> i64 {
    use windows::Win32::System::Time::{GetTimeZoneInformation, TIME_ZONE_INFORMATION};
    let mut tzi = TIME_ZONE_INFORMATION::default();
    let mode = unsafe { GetTimeZoneInformation(&mut tzi) };
    let bias_mins = match mode {
        1 => tzi.Bias + tzi.StandardBias,
        2 => tzi.Bias + tzi.DaylightBias,
        _ => tzi.Bias,
    };
    -(bias_mins as i64) * 60
}

/// Formatea bytes a unidades legibles (`B`, `KB`, `MB`, `GB`, `TB`).
pub fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    let mut val = bytes as f64 / 1024.0;
    let mut idx = 0usize;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if val >= 100.0 {
        format!("{val:.0} {}", UNITS[idx])
    } else {
        format!("{val:.1} {}", UNITS[idx])
    }
}

/// Formatea segundos restantes de transferencia (`~45 s`, `~1m 20s`, `~2h 15m`).
pub fn format_eta(secs: Option<u64>) -> String {
    let Some(s) = secs.filter(|&v| v > 0) else {
        return String::new();
    };
    if s < 60 {
        format!("~{s} s")
    } else if s < 3600 {
        format!("~{}m {}s", s / 60, s % 60)
    } else {
        format!("~{}h {}m", s / 3600, (s % 3600) / 60)
    }
}

/// Formatea el contador de reinicio UTC diario (`en Xh Ym`).
pub fn format_reset_countdown(secs: u64) -> String {
    format!("en {}h {}m", secs / 3600, (secs % 3600) / 60)
}

/// Formatea enteros con separador de miles estilo español (`100.000`).
pub fn format_thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

/// Etiqueta corta del códec de video.
pub fn codec_label(codec: CodecKind) -> &'static str {
    match codec {
        CodecKind::H264 => "H.264",
        CodecKind::Jpeg => "JPEG",
        CodecKind::Lz4Rgba => "LZ4",
    }
}

/// Nombre del códec esperado por `randydesk_core::actions`.
pub fn codec_api_name(codec: CodecKind) -> &'static str {
    match codec {
        CodecKind::H264 => "H264",
        CodecKind::Jpeg => "Jpeg",
        CodecKind::Lz4Rgba => "Lz4Rgba",
    }
}

/// Calcula porcentaje de uso (`0..=100`), etiqueta formateada y colores semánticos.
pub fn usage_pct_and_tone(used: u64, limit: u64) -> (f32, String, Color, Color) {
    let pct = if limit == 0 {
        0.0
    } else {
        ((used as f64 / limit as f64) * 100.0).clamp(0.0, 100.0) as f32
    };
    let label = if pct <= 0.0 {
        "0%".to_string()
    } else if pct < 10.0 {
        format!("{pct:.1}%")
    } else {
        format!("{}%", pct.round() as u32)
    };
    let (bar, text) = if pct > 90.0 {
        (DANGER, DANGER_LIGHT)
    } else if pct >= 70.0 {
        (AMBER, AMBER_LIGHT)
    } else {
        (EMERALD, EMERALD_LIGHT)
    };
    (pct, label, bar, text)
}

/// Calcula la carpeta padre para navegación en el gestor de archivos remoto Windows.
pub fn parent_remote_path(current: &str) -> String {
    let trimmed = current.trim_end_matches(['\\', '/']);
    if trimmed.is_empty()
        || (trimmed.len() == 2
            && trimmed.as_bytes()[1] == b':'
            && trimmed.as_bytes()[0].is_ascii_alphabetic())
    {
        return String::new();
    }
    let Some(idx) = trimmed.rfind(['\\', '/']) else {
        return String::new();
    };
    if idx == 0 {
        return String::new();
    }
    let parent = &trimmed[..idx];
    if parent.len() == 2
        && parent.as_bytes()[1] == b':'
        && parent.as_bytes()[0].is_ascii_alphabetic()
    {
        format!("{parent}\\")
    } else {
        parent.to_string()
    }
}

/// Decodifica una miniatura `data:image/jpeg;base64,...` a bytes crudos para `iced::widget::image::Handle`.
pub fn decode_data_url_bytes(data_url: &str) -> Option<Vec<u8>> {
    let b64 = data_url.split_once(",")?.1;
    base64_decode(b64)
}

fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if !clean.len().is_multiple_of(4) {
        return None;
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.as_chunks::<4>().0 {
        let mut vals = [0u8; 4];
        let mut pad = 0usize;
        for (i, &c) in chunk.iter().enumerate() {
            vals[i] = match c {
                b'A'..=b'Z' => c - b'A',
                b'a'..=b'z' => c - b'a' + 26,
                b'0'..=b'9' => c - b'0' + 52,
                b'+' => 62,
                b'/' => 63,
                b'=' => {
                    pad += 1;
                    0
                }
                _ => return None,
            };
        }
        out.push((vals[0] << 2) | (vals[1] >> 4));
        if pad < 2 {
            out.push((vals[1] << 4) | (vals[2] >> 2));
        }
        if pad < 1 {
            out.push((vals[2] << 6) | vals[3]);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::{
        decode_data_url_bytes, format_bytes, format_eta, format_reset_countdown, format_thousands,
        parent_remote_path, usage_pct_and_tone,
    };

    #[test]
    fn formats_bytes_eta_thousands_and_reset_countdown() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(15 * 1024 * 1024), "15.0 MB");
        assert_eq!(format_eta(None), "");
        assert_eq!(format_eta(Some(45)), "~45 s");
        assert_eq!(format_eta(Some(125)), "~2m 5s");
        assert_eq!(format_eta(Some(3660)), "~1h 1m");
        assert_eq!(format_thousands(0), "0");
        assert_eq!(format_thousands(100_000), "100.000");
        assert_eq!(format_thousands(1_234_567), "1.234.567");
        assert_eq!(format_reset_countdown(7 * 3600 + 15 * 60), "en 7h 15m");
    }

    #[test]
    fn resolves_parent_remote_windows_paths_cleanly() {
        assert_eq!(parent_remote_path(r"C:\Users\Demo\Desktop"), r"C:\Users\Demo");
        assert_eq!(parent_remote_path(r"C:\Users"), r"C:\");
        assert_eq!(parent_remote_path(r"C:\"), "");
        assert_eq!(parent_remote_path(""), "");
    }

    #[test]
    fn computes_usage_percentage_and_decodes_base64_data_url() {
        let (pct, lbl, _, _) = usage_pct_and_tone(4_182, 100_000);
        assert!((pct - 4.182).abs() < 0.01);
        assert_eq!(lbl, "4.2%");

        let (pct2, lbl2, _, _) = usage_pct_and_tone(120_000, 100_000);
        assert_eq!(pct2, 100.0);
        assert_eq!(lbl2, "100%");

        assert_eq!(
            decode_data_url_bytes("data:image/jpeg;base64,SGVsbG8=").as_deref(),
            Some(b"Hello".as_slice())
        );
    }
}
