//! Protocolo binario, framing seguro, cifrado E2E y autenticación de RandyDesk.

pub mod audio_codec;
pub mod auth;
pub mod e2e;
pub mod framing;
pub mod message;
pub mod stun;

pub use audio_codec::{decode_stereo_ima_adpcm, encode_stereo_ima_adpcm};
pub use stun::{discover_public_addr_sync, is_private_or_cgnat, P2P_PUNCH_MAGIC};
pub use auth::{
    compute_proof, format_host_id, generate_host_id, generate_nonce, generate_session_pin,
    parse_numeric_id, verify_proof,
};
pub use e2e::{E2eCipher, E2eDecryptor, E2eEncryptor, E2eError, E2eKeypair};
pub use framing::{read_msg, write_msg, FramedReader, FramingError};
pub use message::{
    AudioCodec, AudioFrame, ClientMsg, ClipboardImageFormat, ClipboardImagePayload, CodecKind,
    CursorKind, EncodedTile, FileEntry, HostMsg, InputEvent, MonitorInfo, MouseButton,
    StreamSettings, STABLE_TARGET_FPS,
};

/// Puerto UDP/QUIC por defecto para conexiones directas del agente host.
pub const DEFAULT_PORT: u16 = 21118;

/// Puerto TCP/WebSocket por defecto para el servidor Relay.
pub const DEFAULT_RELAY_PORT: u16 = 21119;

/// Servidor Relay público gratuito por defecto del proyecto (Cloudflare Workers Edge).
pub const DEFAULT_RELAY_URL: &str = "wss://randydesk-relay.copiaste2024.workers.dev";

/// URL legada del Relay anterior en Render, migrada automáticamente a `DEFAULT_RELAY_URL`.
pub const LEGACY_RELAY_URL: &str = "wss://randydesk-relay.onrender.com";

/// Versión actual del protocolo de comunicación.
pub const PROTOCOL_VERSION: u16 = 9;

/// Prefijo especial en `FileUploadStart.remote_dir` para resolver destino según punto de soltado `(x_norm, y_norm)`.
pub const DROP_AT_PREFIX: &str = "__DROP_AT__:";

/// Tamaño de bloque usado en transferencias de archivos cifradas sobre Relay (128 KiB).
pub const FILE_CHUNK_SIZE: usize = 128 * 1024;

/// Tamaño de bloque usado en transferencias directas QUIC/P2P de alta velocidad (1 MiB).
pub const FILE_CHUNK_SIZE_DIRECT: usize = 1024 * 1024;

/// Capacidad del búfer de E/S en disco (`BufReader`/`BufWriter`) para transferencias (4 MiB).
pub const FILE_IO_BUFFER_BYTES: usize = 4 * 1024 * 1024;

/// Versión mínima compatible del protocolo para interoperar con versiones `v0.4.x`.
pub const MIN_PROTOCOL_VERSION: u16 = 1;

/// Límite máximo permitido por mensaje serializado (32 MiB) para evitar ataques OOM.
pub const MAX_FRAME_BYTES: usize = 32 * 1024 * 1024;

/// Tamaño cuadrado en píxeles de cada bloque (tile) de pantalla.
pub const TILE_SIZE: u32 = 128;

/// Normaliza una URL de servidor Relay convirtiendo `http(s)` a `ws(s)` y quitando `/` final.
pub fn normalize_relay_ws_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        return None;
    }
    let converted = if let Some(rest) = trimmed.strip_prefix("https://") {
        format!("wss://{rest}")
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        format!("ws://{rest}")
    } else if trimmed.starts_with("wss://") || trimmed.starts_with("ws://") {
        trimmed.to_string()
    } else {
        format!("wss://{trimmed}")
    };
    Some(converted)
}

/// Migra automáticamente la URL legada de Render (`LEGACY_RELAY_URL`) hacia `DEFAULT_RELAY_URL`.
pub fn migrate_legacy_relay_url(raw: &str) -> String {
    if normalize_relay_ws_url(raw)
        .as_deref()
        .is_some_and(|u| u.eq_ignore_ascii_case(LEGACY_RELAY_URL))
    {
        return DEFAULT_RELAY_URL.to_string();
    }
    raw.to_string()
}

/// Codifica coordenadas normalizadas `(0.0..=1.0)` como marcador de destino para soltar archivos en la pantalla remota.
/// Si alguna coordenada es `NaN`, utiliza el centro (`0.5`); valores finitos fuera de rango se ajustan a `0.0..=1.0`.
pub fn encode_drop_at_dir(x_norm: f32, y_norm: f32) -> String {
    let x = if x_norm.is_nan() {
        0.5
    } else {
        x_norm.clamp(0.0, 1.0)
    };
    let y = if y_norm.is_nan() {
        0.5
    } else {
        y_norm.clamp(0.0, 1.0)
    };
    format!("{DROP_AT_PREFIX}{x:.4},{y:.4}")
}

/// Decodifica un marcador `__DROP_AT__:x,y` devolviendo coordenadas normalizadas finitas en `0.0..=1.0`.
pub fn parse_drop_at_dir(raw: &str) -> Option<(f32, f32)> {
    let rest = raw.trim().strip_prefix(DROP_AT_PREFIX)?;
    let (xs, ys) = rest.split_once(',')?;
    let x = xs.trim().parse::<f32>().ok()?;
    let y = ys.trim().parse::<f32>().ok()?;
    if !x.is_finite() || !y.is_finite() {
        return None;
    }
    Some((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)))
}

#[cfg(test)]
mod relay_url_tests {
    use super::*;

    #[test]
    fn migrates_legacy_render_url_to_cloudflare_default() {
        assert_eq!(
            migrate_legacy_relay_url("wss://randydesk-relay.onrender.com/"),
            DEFAULT_RELAY_URL
        );
        assert_eq!(
            migrate_legacy_relay_url("https://randydesk-relay.onrender.com"),
            DEFAULT_RELAY_URL
        );
        assert_eq!(
            migrate_legacy_relay_url("wss://mi-relay-propio.example.com"),
            "wss://mi-relay-propio.example.com"
        );
    }

    #[test]
    fn protocol_version_is_v9_and_backwards_compatible() {
        assert_eq!(PROTOCOL_VERSION, 9);
        assert_eq!(MIN_PROTOCOL_VERSION, 1);
    }

    #[test]
    fn drop_at_dir_encodes_parses_clamps_and_rejects_invalid() {
        let encoded = encode_drop_at_dir(0.25, 0.75321);
        assert_eq!(encoded, "__DROP_AT__:0.2500,0.7532");
        let (x, y) = parse_drop_at_dir(&encoded).expect("debe parsear marcador válido");
        assert!((x - 0.25).abs() < 1e-4);
        assert!((y - 0.7532).abs() < 1e-4);

        // NaN usa centro (0.5) y valores fuera de rango se ajustan a [0.0, 1.0].
        assert_eq!(
            encode_drop_at_dir(f32::NAN, -2.0),
            "__DROP_AT__:0.5000,0.0000"
        );
        assert_eq!(
            encode_drop_at_dir(1.9, f32::NAN),
            "__DROP_AT__:1.0000,0.5000"
        );

        // parse_drop_at_dir ajusta valores finitos fuera de rango y rechaza no finitos o malformados.
        assert_eq!(parse_drop_at_dir("__DROP_AT__:-0.4,1.8"), Some((0.0, 1.0)));
        assert_eq!(parse_drop_at_dir("  __DROP_AT__:0.1, 0.9  "), Some((0.1, 0.9)));
        assert_eq!(parse_drop_at_dir(r"C:\Users\Flavio\Desktop"), None);
        assert_eq!(parse_drop_at_dir("__DROP_AT__:"), None);
        assert_eq!(parse_drop_at_dir("__DROP_AT__:0.5"), None);
        assert_eq!(parse_drop_at_dir("__DROP_AT__:NaN,0.5"), None);
        assert_eq!(parse_drop_at_dir("__DROP_AT__:inf,0.5"), None);
        assert_eq!(parse_drop_at_dir("__DROP_AT__:0.5,-inf"), None);
        assert_eq!(parse_drop_at_dir("__DROP_AT__:0.5,0.5,0.5"), None);
        assert_eq!(parse_drop_at_dir("__DROP_AT__:abc,0.5"), None);
    }
}
