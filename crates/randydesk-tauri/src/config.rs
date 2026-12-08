//! Persistencia atómica retrocompatible de equipos (`hosts.json`), ajustes (`settings.json`) y miniaturas.

use anyhow::{Context, Result};
use directories::ProjectDirs;
use randydesk_proto::{
    format_host_id, migrate_legacy_relay_url, normalize_relay_ws_url, parse_numeric_id, CodecKind,
    DEFAULT_PORT, DEFAULT_RELAY_URL, STABLE_TARGET_FPS,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

/// Preferencias globales de red, acceso y comportamiento de ventana del usuario.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    #[serde(default = "default_relay_url_string")]
    pub relay_url: String,
    #[serde(default)]
    pub relay_disabled: bool,
    /// Clave de acceso personal (`rd_sr_...` o `rd_jr_...`) para controlar equipos vía Relay.
    #[serde(default)]
    pub access_key: String,
    /// Si es `true`, pulsar cerrar (`X`) oculta la ventana en la bandeja en lugar de cerrar la app.
    #[serde(default)]
    pub minimize_to_tray: bool,
}

fn default_relay_url_string() -> String {
    DEFAULT_RELAY_URL.to_string()
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            relay_url: DEFAULT_RELAY_URL.to_string(),
            relay_disabled: false,
            access_key: String::new(),
            minimize_to_tray: false,
        }
    }
}

impl AppSettings {
    /// Devuelve la URL del Relay normalizada (`ws://` o `wss://`) si está habilitada.
    pub fn normalized_relay_url(&self) -> Option<String> {
        if self.relay_disabled {
            return None;
        }
        normalize_relay_ws_url(&self.relay_url)
    }

    /// Devuelve la clave de acceso limpia si el usuario configuró una.
    pub fn trimmed_access_key(&self) -> Option<String> {
        let trimmed = self.access_key.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    }
}

/// Equipo remoto guardado en la libreta o historial reciente (sin contraseñas en disco).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SavedHost {
    pub id: String,
    pub name: String,
    pub address: String,
    pub fingerprint_sha256: Option<String>,
    pub codec: CodecKind,
    pub quality: u8,
    pub fps: u8,
    #[serde(default)]
    pub favorite: bool,
    #[serde(default)]
    pub last_connected: u64,
    #[serde(default)]
    pub color_idx: u8,
}

impl SavedHost {
    /// Crea un nuevo registro con valores por defecto seguros.
    pub fn new(name: impl Into<String>, address: impl Into<String>) -> Self {
        Self {
            id: format!("pc-{}", now_millis()),
            name: name.into(),
            address: address.into(),
            fingerprint_sha256: None,
            codec: CodecKind::H264,
            quality: 100,
            fps: STABLE_TARGET_FPS,
            favorite: false,
            last_connected: 0,
            color_idx: 0,
        }
    }
}

/// Normaliza un destino: conserva IDs de 9 dígitos limpios o añade `:21118` a IPs sin puerto.
pub fn normalize_address(raw: &str) -> String {
    if let Some(id) = parse_numeric_id(raw) {
        return id;
    }
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return format!("127.0.0.1:{DEFAULT_PORT}");
    }
    if trimmed.starts_with('[') {
        if trimmed.contains("]:") {
            trimmed.to_string()
        } else {
            format!("{trimmed}:{DEFAULT_PORT}")
        }
    } else if trimmed.contains(':') {
        trimmed.to_string()
    } else {
        format!("{trimmed}:{DEFAULT_PORT}")
    }
}

/// Devuelve el destino legible: `482 910 331` para IDs o IP sin `:21118` cuando usa puerto por defecto.
pub fn display_address(addr: &str) -> String {
    if let Some(id) = parse_numeric_id(addr) {
        return format_host_id(&id);
    }
    let default_suffix = format!(":{DEFAULT_PORT}");
    if let Some(stripped) = addr.strip_suffix(&default_suffix) {
        stripped.to_string()
    } else {
        addr.to_string()
    }
}

/// Registra o actualiza un equipo en el historial reciente tras conectar exitosamente.
pub fn upsert_recent(
    hosts: &mut Vec<SavedHost>,
    address: &str,
    host_name: &str,
    fingerprint: Option<&str>,
    codec: CodecKind,
    quality: u8,
    fps: u8,
) {
    let normalized = normalize_address(address);
    let clamped_fps = fps.clamp(5, STABLE_TARGET_FPS);
    let now = now_secs();

    if let Some(existing) = hosts.iter_mut().find(|h| h.address == normalized) {
        existing.last_connected = now;
        existing.codec = codec;
        existing.quality = quality;
        existing.fps = clamped_fps;
        if existing.fingerprint_sha256.is_none() {
            existing.fingerprint_sha256 = fingerprint.map(ToOwned::to_owned);
        }
        if existing.name.trim().is_empty() && !host_name.trim().is_empty() {
            existing.name = host_name.trim().to_string();
        }
        return;
    }

    let label = if host_name.trim().is_empty() {
        display_address(&normalized)
    } else {
        host_name.trim().to_string()
    };
    let color_idx = (hosts.len() % 7) as u8;
    let mut host = SavedHost::new(label, normalized);
    host.fingerprint_sha256 = fingerprint.map(ToOwned::to_owned);
    host.codec = codec;
    host.quality = quality;
    host.fps = clamped_fps;
    host.last_connected = now;
    host.color_idx = color_idx;
    hosts.push(host);
}

/// Carga la configuración global (`settings.json`) aplicando `DEFAULT_RELAY_URL` si no fue desactivado.
pub fn load_settings() -> AppSettings {
    let mut settings = settings_file_path()
        .ok()
        .filter(|p| p.exists())
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|json| serde_json::from_str::<AppSettings>(&json).ok())
        .unwrap_or_default();

    if !settings.relay_disabled {
        let migrated = migrate_legacy_relay_url(&settings.relay_url);
        if migrated != settings.relay_url {
            settings.relay_url = migrated;
            let _ = save_settings(&settings);
        }
        if settings.relay_url.trim().is_empty() {
            if let Ok(env_url) = std::env::var("RANDYDESK_RELAY_URL") {
                if !env_url.trim().is_empty() {
                    settings.relay_url = env_url;
                    return settings;
                }
            }
            settings.relay_url = DEFAULT_RELAY_URL.to_string();
        }
    }
    settings
}

/// Guarda la configuración global de forma atómica.
pub fn save_settings(settings: &AppSettings) -> Result<()> {
    let path = settings_file_path()?;
    write_json_atomic(&path, settings)
}

/// Carga la lista de equipos guardados; devuelve lista vacía si aún no existe el archivo.
pub fn load_hosts() -> Vec<SavedHost> {
    let Ok(path) = hosts_file_path() else {
        return Vec::new();
    };
    if !path.exists() {
        return Vec::new();
    }
    match fs::read_to_string(&path) {
        Ok(json) => serde_json::from_str(&json).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// Guarda la lista de equipos de forma atómica escribiendo a un temporal y renombrando.
pub fn save_hosts(hosts: &[SavedHost]) -> Result<()> {
    let path = hosts_file_path()?;
    write_json_atomic(&path, hosts)
}

fn write_json_atomic<T: Serialize + ?Sized>(path: &PathBuf, data: &T) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .with_context(|| format!("no se pudo crear {}", parent.display()))?;
    }
    let tmp = path.with_extension("json.tmp");
    let json = serde_json::to_string_pretty(data)?;
    fs::write(&tmp, json).with_context(|| format!("error escribiendo {}", tmp.display()))?;
    fs::rename(&tmp, path).with_context(|| format!("error renombrando {}", path.display()))?;
    Ok(())
}

fn hosts_file_path() -> Result<PathBuf> {
    let proj = ProjectDirs::from("com", "RandyDesk", "RandyDesk")
        .context("no se pudo resolver directorio de configuración")?;
    Ok(proj.config_dir().join("hosts.json"))
}

fn settings_file_path() -> Result<PathBuf> {
    let proj = ProjectDirs::from("com", "RandyDesk", "RandyDesk")
        .context("no se pudo resolver directorio de configuración")?;
    Ok(proj.config_dir().join("settings.json"))
}

/// Ruta al archivo JPEG de miniatura guardada para un equipo (`%APPDATA%/RandyDesk/RandyDesk/config/thumbs/<id>.jpg`).
pub fn thumbnail_path(address: &str) -> Result<PathBuf> {
    let proj = ProjectDirs::from("com", "RandyDesk", "RandyDesk")
        .context("no se pudo resolver directorio de configuración")?;
    let safe: String = normalize_address(address)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    Ok(proj.config_dir().join("thumbs").join(format!("{safe}.jpg")))
}

/// Redimensiona un framebuffer RGBA y lo guarda como miniatura JPEG `272x152` para la tarjeta del equipo.
pub fn save_host_thumbnail(address: &str, rgba: &[u8], src_w: usize, src_h: usize) -> Result<PathBuf> {
    let dst_w = 272usize;
    let dst_h = 152usize;
    if src_w == 0 || src_h == 0 || rgba.len() < src_w * src_h * 4 {
        anyhow::bail!("framebuffer inválido para miniatura");
    }
    let mut rgb = Vec::with_capacity(dst_w * dst_h * 3);
    for dy in 0..dst_h {
        let sy = (dy * src_h) / dst_h;
        for dx in 0..dst_w {
            let sx = (dx * src_w) / dst_w;
            let idx = (sy * src_w + sx) * 4;
            rgb.push(rgba[idx]);
            rgb.push(rgba[idx + 1]);
            rgb.push(rgba[idx + 2]);
        }
    }
    let path = thumbnail_path(address)?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut jpeg_bytes = Vec::new();
    let enc = jpeg_encoder::Encoder::new(&mut jpeg_bytes, 76);
    enc.encode(&rgb, dst_w as u16, dst_h as u16, jpeg_encoder::ColorType::Rgb)?;
    let tmp = path.with_extension("jpg.tmp");
    fs::write(&tmp, &jpeg_bytes)?;
    let _ = fs::rename(&tmp, &path);
    Ok(path)
}

/// Lee la miniatura JPEG guardada y la devuelve como Data URL (`data:image/jpeg;base64,...`) para la UI web.
pub fn load_host_thumbnail_data_url(address: &str) -> Option<String> {
    let path = thumbnail_path(address).ok()?;
    let bytes = fs::read(path).ok()?;
    if bytes.len() < 4 {
        return None;
    }
    Some(format!("data:image/jpeg;base64,{}", encode_base64(&bytes)))
}

fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn now_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn now_millis() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_and_legacy_json_backward_compat() {
        let def = AppSettings::default();
        assert_eq!(
            def.normalized_relay_url().as_deref(),
            Some(DEFAULT_RELAY_URL)
        );
        assert!(!def.minimize_to_tray);

        let legacy_settings: AppSettings =
            serde_json::from_str(r#"{"relay_url":"wss://example.com","relay_disabled":false}"#)
                .expect("settings retrocompatible sin access_key ni minimize_to_tray");
        assert!(legacy_settings.access_key.is_empty());
        assert_eq!(legacy_settings.trimmed_access_key(), None);
        assert!(!legacy_settings.minimize_to_tray);

        let with_key = AppSettings {
            access_key: "  rd_jr_test123  ".to_string(),
            ..AppSettings::default()
        };
        assert_eq!(
            with_key.trimmed_access_key().as_deref(),
            Some("rd_jr_test123")
        );
    }

    #[test]
    fn minimize_to_tray_defaults_false_and_roundtrips_true() {
        let legacy_with_key: AppSettings = serde_json::from_str(
            r#"{"relay_url":"wss://example.com","relay_disabled":false,"access_key":"rd_sr_abc"}"#,
        )
        .expect("settings legado sin minimize_to_tray");
        assert!(!legacy_with_key.minimize_to_tray);

        let enabled = AppSettings {
            minimize_to_tray: true,
            ..AppSettings::default()
        };
        let serialized = serde_json::to_string(&enabled).expect("serializar AppSettings");
        let parsed: AppSettings =
            serde_json::from_str(&serialized).expect("deserializar AppSettings con minimize_to_tray");
        assert!(parsed.minimize_to_tray);
    }

    #[test]
    fn deserializes_v010_hosts_json_with_defaults() {
        let legacy_json = r#"[{
            "id": "pc-1",
            "name": "PC Compañero",
            "address": "100.80.12.4:21118",
            "fingerprint_sha256": null,
            "codec": "Jpeg",
            "quality": 75,
            "fps": 30
        }]"#;
        let parsed: Vec<SavedHost> =
            serde_json::from_str(legacy_json).expect("deserialización retrocompatible");
        assert_eq!(parsed.len(), 1);
        assert!(!parsed[0].favorite);
        assert_eq!(parsed[0].last_connected, 0);
        assert_eq!(parsed[0].color_idx, 0);
        assert_eq!(display_address(&parsed[0].address), "100.80.12.4");
    }

    #[test]
    fn normalizes_and_displays_numeric_ids_and_ips() {
        assert_eq!(normalize_address("482 910 331"), "482910331");
        assert_eq!(display_address("482910331"), "482 910 331");
        assert_eq!(normalize_address("192.168.1.50"), "192.168.1.50:21118");
        assert_eq!(display_address("192.168.1.50:21118"), "192.168.1.50");
    }

    #[test]
    fn thumbnail_save_and_data_url_roundtrip() {
        let mut rgba = Vec::with_capacity(16 * 16 * 4);
        for _ in 0..(16 * 16) {
            rgba.extend_from_slice(&[20, 120, 220, 255]);
        }
        let addr = "999888776";
        let path = save_host_thumbnail(addr, &rgba, 16, 16).expect("guardar miniatura");
        assert!(path.exists());
        let data_url = load_host_thumbnail_data_url(addr).expect("cargar data url");
        assert!(data_url.starts_with("data:image/jpeg;base64,/9j/"));
        let _ = fs::remove_file(path);
    }

    #[test]
    fn base64_encodes_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }
}
