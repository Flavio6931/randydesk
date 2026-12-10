//! Acceso seguro al portapapeles universal (texto, imágenes y archivos `CF_HDROP`) y vigilancia sin eco.

use arboard::{Clipboard, ImageData};
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use randydesk_proto::{ClipboardImageFormat, ClipboardImagePayload};
use std::borrow::Cow;
use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tracing::warn;
use windows::Win32::Foundation::{HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, GetClipboardSequenceNumber, IsClipboardFormatAvailable,
    OpenClipboard,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

/// Tamaño máximo permitido para sincronización de texto del portapapeles en LAN/QUIC (2 MiB).
pub const MAX_CLIPBOARD_TEXT_BYTES: usize = 2 * 1024 * 1024;

/// Tamaño máximo permitido para texto del portapapeles sobre Relay Cloudflare WebSocket (700 KiB < límite 1 MiB).
pub const MAX_CLIPBOARD_TEXT_RELAY_BYTES: usize = 700 * 1024;

/// Dimensión máxima permitida por eje para imágenes del portapapeles (4096 px).
pub const MAX_CLIPBOARD_IMAGE_DIM: u32 = 4096;

/// Tamaño máximo de carga útil de imagen por conexión directa LAN/QUIC (8 MiB).
pub const MAX_CLIPBOARD_IMAGE_LAN_BYTES: usize = 8 * 1024 * 1024;

/// Tamaño máximo de carga útil de imagen sobre Relay Cloudflare WebSocket (700 KiB < límite 1 MiB).
pub const MAX_CLIPBOARD_IMAGE_RELAY_BYTES: usize = 700 * 1024;

const CF_HDROP: u32 = 15;
const MAX_CLIPBOARD_FILES: usize = 200;
const MAX_CLIPBOARD_HDROP_SCAN: u32 = 4096;
const MAX_CLIPBOARD_LZ4_LAN_BYTES: usize = 4 * 1024 * 1024;
const MAX_CLIPBOARD_LZ4_RELAY_BYTES: usize = 600 * 1024;
const IMAGE_ECHO_GRACE: Duration = Duration::from_millis(350);

/// Imagen RGBA cruda leída o decodificada desde/hacia el portapapeles del sistema.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawClipboardImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Cambio detectado en el portapapeles local listo para sincronización universal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardChange {
    Text(String),
    Image(RawClipboardImage),
    Files(Vec<PathBuf>),
}

/// Serializa todos los accesos Win32 (`OpenClipboard`/`CloseClipboard`) dentro del mismo proceso.
/// Evita corrupción de heap (`0xc0000374`) cuando varios hilos/sesiones leen el portapapeles simultáneamente.
static CLIPBOARD_OS_LOCK: Mutex<()> = Mutex::new(());

struct ClipboardOpenGuard;

impl Drop for ClipboardOpenGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseClipboard();
        }
    }
}

struct GlobalLockGuard(HGLOBAL);

impl Drop for GlobalLockGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = GlobalUnlock(self.0);
        }
    }
}

fn open_arboard_clipboard() -> Result<Clipboard, arboard::Error> {
    match Clipboard::new() {
        Ok(cb) => Ok(cb),
        Err(_) => {
            let _ = crate::input::sync_thread_to_input_desktop();
            Clipboard::new()
        }
    }
}

/// Lee el texto actual del portapapeles del sistema, o devuelve cadena vacía si no hay texto.
pub fn get_text() -> String {
    let _os_guard = CLIPBOARD_OS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match open_arboard_clipboard().and_then(|mut cb| cb.get_text()) {
        Ok(text) => text,
        Err(arboard::Error::ContentNotAvailable) => String::new(),
        Err(err) => {
            warn!("No se pudo leer texto del portapapeles del host: {err}");
            String::new()
        }
    }
}

/// Escribe texto UTF-8 en el portapapeles del sistema devolviendo el error si falla.
pub fn set_text_checked(text: &str) -> Result<(), String> {
    let _os_guard = CLIPBOARD_OS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut cb = open_arboard_clipboard()
        .map_err(|e| format!("No se pudo abrir el portapapeles: {e}"))?;
    cb.set_text(text.to_owned())
        .map_err(|e| format!("No se pudo copiar al portapapeles: {e}"))
}

/// Escribe texto UTF-8 en el portapapeles del sistema.
pub fn set_text(text: &str) {
    if let Err(err) = set_text_checked(text) {
        warn!("No se pudo escribir texto en portapapeles del host: {err}");
    }
}

/// Lee una imagen RGBA del portapapeles del sistema si existe y respeta los límites de dimensión.
pub fn get_image_rgba() -> Option<RawClipboardImage> {
    let img = {
        let _os_guard = CLIPBOARD_OS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        match open_arboard_clipboard().and_then(|mut cb| cb.get_image()) {
            Ok(img) => img,
            Err(arboard::Error::ContentNotAvailable) => return None,
            Err(err) => {
                warn!("No se pudo leer imagen del portapapeles del host: {err}");
                return None;
            }
        }
    };
    let width = u32::try_from(img.width).ok()?;
    let height = u32::try_from(img.height).ok()?;
    if width == 0
        || height == 0
        || width > MAX_CLIPBOARD_IMAGE_DIM
        || height > MAX_CLIPBOARD_IMAGE_DIM
    {
        return None;
    }
    let expected_len = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    let rgba = img.bytes.into_owned();
    if rgba.len() != expected_len {
        return None;
    }
    Some(RawClipboardImage {
        width,
        height,
        rgba,
    })
}

/// Escribe una imagen RGBA en el portapapeles del sistema validando sus dimensiones y tamaño.
pub fn set_image_rgba(width: u32, height: u32, rgba: &[u8]) -> bool {
    if width == 0
        || height == 0
        || width > MAX_CLIPBOARD_IMAGE_DIM
        || height > MAX_CLIPBOARD_IMAGE_DIM
    {
        return false;
    }
    let Some(expected_len) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        return false;
    };
    if rgba.len() != expected_len {
        return false;
    }
    let data = ImageData {
        width: width as usize,
        height: height as usize,
        bytes: Cow::Borrowed(rgba),
    };
    let _os_guard = CLIPBOARD_OS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    match open_arboard_clipboard().and_then(|mut cb| cb.set_image(data)) {
        Ok(()) => true,
        Err(err) => {
            warn!("No se pudo escribir imagen en portapapeles del host: {err}");
            false
        }
    }
}

/// Calcula un hash FNV-1a de 64 bits determinista sobre dimensiones y píxeles RGBA de una imagen.
pub fn hash_image(width: u32, height: u32, rgba: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in width
        .to_le_bytes()
        .into_iter()
        .chain(height.to_le_bytes())
        .chain(rgba.iter().copied())
    {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn rgba_to_rgb_on_white(rgba: &[u8]) -> Vec<u8> {
    let mut rgb = Vec::with_capacity((rgba.len() / 4) * 3);
    for px in rgba.as_chunks::<4>().0 {
        let a = px[3] as u32;
        if a == 255 {
            rgb.push(px[0]);
            rgb.push(px[1]);
            rgb.push(px[2]);
        } else if a == 0 {
            rgb.extend_from_slice(&[255, 255, 255]);
        } else {
            let inv = 255 - a;
            rgb.push(((px[0] as u32 * a + 255 * inv + 127) / 255) as u8);
            rgb.push(((px[1] as u32 * a + 255 * inv + 127) / 255) as u8);
            rgb.push(((px[2] as u32 * a + 255 * inv + 127) / 255) as u8);
        }
    }
    rgb
}

fn downsample_rgb_box_2x2(src: &[u8], w: u32, h: u32) -> (u32, u32, Vec<u8>) {
    let dst_w = (w / 2).max(1);
    let dst_h = (h / 2).max(1);
    let src_stride = (w as usize) * 3;
    let mut out = Vec::with_capacity((dst_w as usize) * (dst_h as usize) * 3);

    for dy in 0..dst_h {
        let sy0 = (dy * 2) as usize;
        let sy1 = ((dy * 2 + 1).min(h - 1)) as usize;
        let row0 = &src[sy0 * src_stride..(sy0 + 1) * src_stride];
        let row1 = &src[sy1 * src_stride..(sy1 + 1) * src_stride];
        for dx in 0..dst_w {
            let sx0 = (dx * 2) as usize * 3;
            let sx1 = ((dx * 2 + 1).min(w - 1)) as usize * 3;
            for c in 0..3 {
                let sum = row0[sx0 + c] as u16
                    + row0[sx1 + c] as u16
                    + row1[sx0 + c] as u16
                    + row1[sx1 + c] as u16;
                out.push(((sum + 2) >> 2) as u8);
            }
        }
    }
    (dst_w, dst_h, out)
}

fn encode_rgb_jpeg(rgb: &[u8], width: u32, height: u32, quality: u8) -> Option<Vec<u8>> {
    let w = u16::try_from(width).ok()?;
    let h = u16::try_from(height).ok()?;
    let mut out = Vec::with_capacity(((width as usize) * (height as usize)).min(256 * 1024));
    let mut enc = Encoder::new(&mut out, quality);
    enc.set_sampling_factor(if quality < 85 {
        SamplingFactor::F_2_2
    } else {
        SamplingFactor::R_4_4_4
    });
    enc.encode(rgb, w, h, ColorType::Rgb).ok()?;
    Some(out)
}

/// Comprime una imagen RGBA del portapapeles priorizando LZ4 sin pérdida y cayendo a JPEG adaptativo `<= max_bytes`.
pub fn encode_clipboard_image(
    img: &RawClipboardImage,
    max_bytes: usize,
) -> Option<ClipboardImagePayload> {
    if img.width == 0
        || img.height == 0
        || img.width > MAX_CLIPBOARD_IMAGE_DIM
        || img.height > MAX_CLIPBOARD_IMAGE_DIM
        || max_bytes == 0
    {
        return None;
    }
    let expected_len = (img.width as usize)
        .checked_mul(img.height as usize)?
        .checked_mul(4)?;
    if img.rgba.len() != expected_len {
        return None;
    }

    let lz4_limit = if max_bytes <= MAX_CLIPBOARD_IMAGE_RELAY_BYTES {
        max_bytes.min(MAX_CLIPBOARD_LZ4_RELAY_BYTES)
    } else {
        max_bytes.min(MAX_CLIPBOARD_LZ4_LAN_BYTES)
    };
    let lz4_data = lz4_flex::compress_prepend_size(&img.rgba);
    if lz4_data.len() <= lz4_limit {
        return Some(ClipboardImagePayload {
            width: img.width,
            height: img.height,
            format: ClipboardImageFormat::Lz4Rgba,
            data: lz4_data,
        });
    }

    let mut cur_w = img.width;
    let mut cur_h = img.height;
    let mut cur_rgb = rgba_to_rgb_on_white(&img.rgba);

    for _ in 0..13 {
        for quality in [90u8, 82, 70, 55] {
            if let Some(jpeg) = encode_rgb_jpeg(&cur_rgb, cur_w, cur_h, quality) {
                if jpeg.len() <= max_bytes {
                    return Some(ClipboardImagePayload {
                        width: cur_w,
                        height: cur_h,
                        format: ClipboardImageFormat::Jpeg,
                        data: jpeg,
                    });
                }
            }
        }
        if cur_w <= 1 && cur_h <= 1 {
            break;
        }
        let (next_w, next_h, next_rgb) = downsample_rgb_box_2x2(&cur_rgb, cur_w, cur_h);
        cur_w = next_w;
        cur_h = next_h;
        cur_rgb = next_rgb;
    }

    None
}

/// Decodifica una carga útil `ClipboardImagePayload` validando dimensiones, techo de bytes y tamaño RGBA exacto.
pub fn decode_clipboard_image(payload: &ClipboardImagePayload) -> Option<RawClipboardImage> {
    if payload.width == 0
        || payload.height == 0
        || payload.width > MAX_CLIPBOARD_IMAGE_DIM
        || payload.height > MAX_CLIPBOARD_IMAGE_DIM
        || payload.data.is_empty()
        || payload.data.len() > MAX_CLIPBOARD_IMAGE_LAN_BYTES
    {
        return None;
    }
    let expected_len = (payload.width as usize)
        .checked_mul(payload.height as usize)?
        .checked_mul(4)?;

    match payload.format {
        ClipboardImageFormat::Lz4Rgba => {
            if payload.data.len() < 4 {
                return None;
            }
            let declared_len = u32::from_le_bytes([
                payload.data[0],
                payload.data[1],
                payload.data[2],
                payload.data[3],
            ]) as usize;
            if declared_len != expected_len {
                return None;
            }
            let rgba = lz4_flex::decompress_size_prepended(&payload.data).ok()?;
            if rgba.len() != expected_len {
                return None;
            }
            Some(RawClipboardImage {
                width: payload.width,
                height: payload.height,
                rgba,
            })
        }
        ClipboardImageFormat::Jpeg => {
            let options = DecoderOptions::default()
                .jpeg_set_out_colorspace(ColorSpace::RGBA)
                .set_max_width(MAX_CLIPBOARD_IMAGE_DIM as usize)
                .set_max_height(MAX_CLIPBOARD_IMAGE_DIM as usize);
            let mut decoder = JpegDecoder::new_with_options(&payload.data, options);
            let rgba = decoder.decode().ok()?;
            let (dec_w, dec_h) = decoder.dimensions()?;
            let dec_w = u32::try_from(dec_w).ok()?;
            let dec_h = u32::try_from(dec_h).ok()?;
            if dec_w != payload.width || dec_h != payload.height || rgba.len() != expected_len {
                return None;
            }
            Some(RawClipboardImage {
                width: dec_w,
                height: dec_h,
                rgba,
            })
        }
    }
}

/// Decodifica una imagen remota, la aplica al portapapeles local y devuelve su hash FNV-1a si tuvo éxito.
pub fn apply_clipboard_image(payload: &ClipboardImagePayload) -> Option<u64> {
    let raw = decode_clipboard_image(payload)?;
    if !set_image_rgba(raw.width, raw.height, &raw.rgba) {
        return None;
    }
    Some(hash_image(raw.width, raw.height, &raw.rgba))
}

/// Lee las rutas de archivos existentes copiadas en Windows (`CF_HDROP`), hasta 200 archivos máximo.
pub fn read_clipboard_files() -> Vec<PathBuf> {
    let _os_guard = CLIPBOARD_OS_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if unsafe { IsClipboardFormatAvailable(CF_HDROP) }.is_err() {
        return Vec::new();
    }

    let opened = unsafe { OpenClipboard(HWND::default()) }.is_ok() || {
        let _ = crate::input::sync_thread_to_input_desktop();
        unsafe { OpenClipboard(HWND::default()) }.is_ok()
    };
    if !opened {
        return Vec::new();
    }
    let _cb_guard = ClipboardOpenGuard;

    if unsafe { IsClipboardFormatAvailable(CF_HDROP) }.is_err() {
        return Vec::new();
    }

    let Ok(handle) = (unsafe { GetClipboardData(CF_HDROP) }) else {
        return Vec::new();
    };
    let hglobal = HGLOBAL(handle.0);
    let locked = unsafe { GlobalLock(hglobal) };
    if locked.is_null() {
        return Vec::new();
    }
    let _lock_guard = GlobalLockGuard(hglobal);

    let hdrop = HDROP(handle.0);
    let total = unsafe { DragQueryFileW(hdrop, 0xFFFF_FFFF, None) };
    if total == 0 {
        return Vec::new();
    }

    let scan_limit = total.min(MAX_CLIPBOARD_HDROP_SCAN);
    let mut files = Vec::with_capacity((scan_limit as usize).min(MAX_CLIPBOARD_FILES));
    for idx in 0..scan_limit {
        let chars_needed = unsafe { DragQueryFileW(hdrop, idx, None) };
        if chars_needed == 0 || chars_needed > 32_768 {
            continue;
        }
        let mut buf = vec![0u16; (chars_needed as usize) + 1];
        let written = unsafe { DragQueryFileW(hdrop, idx, Some(&mut buf)) } as usize;
        if written == 0 {
            continue;
        }
        let path = PathBuf::from(OsString::from_wide(&buf[..written.min(buf.len())]));
        if path.is_file() {
            files.push(path);
            if files.len() >= MAX_CLIPBOARD_FILES {
                break;
            }
        }
    }
    files
}

/// Calcula un hash FNV-1a de 64 bits determinista sobre una lista de rutas de archivos.
pub fn hash_files(paths: &[PathBuf]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in (paths.len() as u64).to_le_bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    for path in paths {
        for b in path.as_os_str().as_encoded_bytes() {
            hash ^= *b as u64;
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash ^= 0xFF;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Devuelve el número de secuencia nativo del portapapeles Win32 sin abrirlo ni bloquearlo.
pub fn sequence_number() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// Calcula un hash FNV-1a de 64 bits determinista para detectar cambios reales y evitar bucles eco.
pub fn hash_text(s: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

/// Vigila el portapapeles local (texto, imágenes y archivos) evitando reenviar contenido antiguo o ecos.
pub struct ClipboardWatcher {
    last_seq: u32,
    last_hash: u64,
    last_image_hash: u64,
    last_files_hash: u64,
    max_bytes: usize,
    echo_grace_until: Option<Instant>,
}

impl Default for ClipboardWatcher {
    fn default() -> Self {
        Self::new()
    }
}

impl ClipboardWatcher {
    /// Inicializa el vigilante sincronizado con el contenido actual para no emitir contenido previo.
    pub fn new() -> Self {
        Self::with_max_text_bytes(MAX_CLIPBOARD_TEXT_BYTES)
    }

    /// Inicializa el vigilante con un límite máximo personalizado de bytes para texto UTF-8 (p. ej. 700 KiB en Relay).
    pub fn with_max_text_bytes(max_bytes: usize) -> Self {
        let mut w = Self {
            last_seq: 0,
            last_hash: 0,
            last_image_hash: 0,
            last_files_hash: 0,
            max_bytes: max_bytes.clamp(1, MAX_CLIPBOARD_TEXT_BYTES),
            echo_grace_until: None,
        };
        w.reset();
        w
    }

    /// Ajusta dinámicamente el límite máximo de bytes permitido para emitir texto.
    pub fn set_max_text_bytes(&mut self, max_bytes: usize) {
        self.max_bytes = max_bytes.clamp(1, MAX_CLIPBOARD_TEXT_BYTES);
    }

    /// Re-sincroniza el número de secuencia y hashes con el estado presente del portapapeles.
    pub fn reset(&mut self) {
        self.last_seq = sequence_number();
        self.last_hash = hash_text(&get_text());
        self.last_image_hash = 0;
        let files = read_clipboard_files();
        self.last_files_hash = if files.is_empty() {
            0
        } else {
            hash_files(&files)
        };
        self.echo_grace_until = None;
    }

    /// Indica de forma rápida (sin abrir el portapapeles) si el contador Win32 cambió desde el último sondeo.
    pub(crate) fn has_pending_seq_change(&self) -> bool {
        sequence_number() != self.last_seq
    }

    /// Marca un texto recibido desde el extremo remoto para impedir eco al volver a sondear.
    pub fn mark_applied(&mut self, text: &str) {
        self.last_hash = hash_text(text);
        self.last_image_hash = 0;
        self.last_files_hash = 0;
        self.last_seq = sequence_number();
        self.echo_grace_until = None;
    }

    /// Marca el hash de una imagen remota aplicada y activa una ventana anti-eco de 350 ms para Win11 Clipboard History.
    pub fn mark_applied_image_hash(&mut self, hash: u64) {
        self.last_image_hash = hash;
        self.last_hash = 0;
        self.last_files_hash = 0;
        self.last_seq = sequence_number();
        self.echo_grace_until = Some(Instant::now() + IMAGE_ECHO_GRACE);
    }

    /// Sondea si cambió el portapapeles local de texto; devuelve `Some(texto)` solo ante cambios nuevos válidos.
    pub fn poll_changed(&mut self) -> Option<String> {
        let seq = sequence_number();
        if seq == self.last_seq {
            return None;
        }
        self.last_seq = seq;
        if self.in_echo_grace_at(Instant::now()) {
            return None;
        }
        let text = get_text();
        if self.should_emit_text(&text) {
            Some(text)
        } else {
            None
        }
    }

    /// Sondea cambios ricos en el portapapeles (archivos `CF_HDROP`, texto UTF-8 o imagen RGBA) sin abrirlo si no cambió `seq`.
    pub fn poll_change_rich(&mut self, include_files: bool) -> Option<ClipboardChange> {
        let seq = sequence_number();
        if seq == self.last_seq {
            return None;
        }
        self.last_seq = seq;
        if self.in_echo_grace_at(Instant::now()) {
            return None;
        }

        if include_files {
            let files = read_clipboard_files();
            if !files.is_empty() {
                if self.should_emit_files(&files) {
                    return Some(ClipboardChange::Files(files));
                }
                return None;
            }
        }

        let text = get_text();
        if !text.is_empty() {
            if self.should_emit_text(&text) {
                return Some(ClipboardChange::Text(text));
            }
            return None;
        }

        if let Some(img) = get_image_rgba() {
            if self.should_emit_image(&img) {
                return Some(ClipboardChange::Image(img));
            }
        }

        None
    }

    pub(crate) fn in_echo_grace_at(&mut self, now: Instant) -> bool {
        if let Some(until) = self.echo_grace_until {
            if now < until {
                return true;
            }
            self.echo_grace_until = None;
        }
        false
    }

    pub(crate) fn should_emit_text(&mut self, text: &str) -> bool {
        if text.is_empty() || text.len() > self.max_bytes {
            return false;
        }
        let h = hash_text(text);
        if h == self.last_hash {
            return false;
        }
        self.last_hash = h;
        self.last_image_hash = 0;
        self.last_files_hash = 0;
        true
    }

    pub(crate) fn should_emit_image(&mut self, img: &RawClipboardImage) -> bool {
        if img.width == 0
            || img.height == 0
            || img.width > MAX_CLIPBOARD_IMAGE_DIM
            || img.height > MAX_CLIPBOARD_IMAGE_DIM
        {
            return false;
        }
        let h = hash_image(img.width, img.height, &img.rgba);
        if h == self.last_image_hash {
            return false;
        }
        self.last_image_hash = h;
        self.last_hash = 0;
        self.last_files_hash = 0;
        true
    }

    pub(crate) fn should_emit_files(&mut self, files: &[PathBuf]) -> bool {
        if files.is_empty() {
            return false;
        }
        let h = hash_files(files);
        if h == self.last_files_hash {
            return false;
        }
        self.last_files_hash = h;
        self.last_hash = 0;
        self.last_image_hash = 0;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_noisy_rgba(width: u32, height: u32) -> RawClipboardImage {
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        let mut state: u64 = 0x9E37_79B9_7F4A_7C15;
        for y in 0..height {
            for x in 0..width {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let r = ((state >> 24) as u8).wrapping_add((x & 0xFF) as u8);
                let g = ((state >> 32) as u8).wrapping_add((y & 0xFF) as u8);
                let b = (state >> 40) as u8;
                rgba.extend_from_slice(&[r, g, b, 255]);
            }
        }
        RawClipboardImage {
            width,
            height,
            rgba,
        }
    }

    #[test]
    fn watcher_blocks_echo_duplicates_and_oversized_text() {
        let mut w = ClipboardWatcher {
            last_seq: 1,
            last_hash: hash_text("inicial"),
            last_image_hash: 0,
            last_files_hash: 0,
            max_bytes: 32,
            echo_grace_until: None,
        };

        assert!(!w.should_emit_text(""));
        assert!(!w.should_emit_text("inicial"));
        assert!(w.should_emit_text("hola mundo"));
        assert!(!w.should_emit_text("hola mundo"));

        w.mark_applied("remoto");
        assert!(!w.should_emit_text("remoto"));

        let oversized = "x".repeat(33);
        assert!(!w.should_emit_text(&oversized));
    }

    #[test]
    fn watcher_respects_relay_text_limit_under_cloudflare_1mib_cap() {
        let mut w = ClipboardWatcher::with_max_text_bytes(MAX_CLIPBOARD_TEXT_RELAY_BYTES);
        w.last_hash = 0;

        let at_limit = "a".repeat(MAX_CLIPBOARD_TEXT_RELAY_BYTES);
        assert!(w.should_emit_text(&at_limit));

        let over_limit = "b".repeat(MAX_CLIPBOARD_TEXT_RELAY_BYTES + 1);
        assert!(!w.should_emit_text(&over_limit));

        w.set_max_text_bytes(16);
        assert!(w.should_emit_text("0123456789abcdef"));
        assert!(!w.should_emit_text("0123456789abcdef!"));
    }

    #[test]
    fn watcher_blocks_image_echo_and_honors_grace_window() {
        let mut w = ClipboardWatcher {
            last_seq: 1,
            last_hash: 0,
            last_image_hash: 0,
            last_files_hash: 0,
            max_bytes: MAX_CLIPBOARD_TEXT_BYTES,
            echo_grace_until: None,
        };
        let img = RawClipboardImage {
            width: 4,
            height: 4,
            rgba: vec![0xAA; 4 * 4 * 4],
        };
        let h = hash_image(img.width, img.height, &img.rgba);

        w.mark_applied_image_hash(h);
        assert!(!w.should_emit_image(&img));
        let now = Instant::now();
        assert!(w.in_echo_grace_at(now + Duration::from_millis(50)));
        assert!(!w.in_echo_grace_at(now + Duration::from_millis(500)));

        let img2 = RawClipboardImage {
            width: 4,
            height: 4,
            rgba: vec![0xBB; 4 * 4 * 4],
        };
        assert!(w.should_emit_image(&img2));
        assert!(!w.should_emit_image(&img2));

        // Volver a la primera imagen tras haber cambiado a otra vuelve a emitirse.
        assert!(w.should_emit_image(&img));
    }

    #[test]
    fn clipboard_image_lz4_roundtrip_is_lossless() {
        let mut rgba = Vec::with_capacity(64 * 32 * 4);
        for y in 0..32u32 {
            for x in 0..64u32 {
                rgba.extend_from_slice(&[(x * 4) as u8, (y * 8) as u8, 128, 200]);
            }
        }
        let img = RawClipboardImage {
            width: 64,
            height: 32,
            rgba,
        };
        let payload = encode_clipboard_image(&img, MAX_CLIPBOARD_IMAGE_LAN_BYTES)
            .expect("debe codificar en LZ4");
        assert_eq!(payload.format, ClipboardImageFormat::Lz4Rgba);
        assert_eq!((payload.width, payload.height), (64, 32));

        let decoded = decode_clipboard_image(&payload).expect("debe decodificar LZ4");
        assert_eq!(decoded, img);
    }

    #[test]
    fn clipboard_image_falls_back_to_jpeg_and_respects_relay_cap() {
        // Imagen ruidosa grande que excede LZ4 (600 KiB) y obliga a caer en JPEG <= 700 KiB.
        let big = make_noisy_rgba(900, 700);
        let relay_payload = encode_clipboard_image(&big, MAX_CLIPBOARD_IMAGE_RELAY_BYTES)
            .expect("debe comprimir a JPEG dentro del techo Relay");
        assert_eq!(relay_payload.format, ClipboardImageFormat::Jpeg);
        assert!(
            relay_payload.data.len() <= MAX_CLIPBOARD_IMAGE_RELAY_BYTES,
            "payload JPEG {} > {}",
            relay_payload.data.len(),
            MAX_CLIPBOARD_IMAGE_RELAY_BYTES
        );
        let decoded = decode_clipboard_image(&relay_payload).expect("debe decodificar JPEG");
        assert_eq!((decoded.width, decoded.height), (relay_payload.width, relay_payload.height));
        assert_eq!(
            decoded.rgba.len(),
            (decoded.width as usize) * (decoded.height as usize) * 4
        );

        // Con un techo estricto (40 KiB) debe activar downsample 2x2 y seguir cumpliendo <= max_bytes.
        let tight_cap = 40 * 1024;
        let tight = encode_clipboard_image(&big, tight_cap)
            .expect("debe reducir resolución y cumplir 40 KiB");
        assert_eq!(tight.format, ClipboardImageFormat::Jpeg);
        assert!(tight.data.len() <= tight_cap);
        assert!(tight.width < big.width && tight.height < big.height);
        let decoded_tight = decode_clipboard_image(&tight).expect("debe decodificar JPEG reducido");
        assert_eq!((decoded_tight.width, decoded_tight.height), (tight.width, tight.height));
    }

    #[test]
    fn clipboard_image_rejects_invalid_dimensions_and_corrupted_payloads() {
        assert!(encode_clipboard_image(
            &RawClipboardImage {
                width: 0,
                height: 16,
                rgba: vec![],
            },
            MAX_CLIPBOARD_IMAGE_LAN_BYTES
        )
        .is_none());

        assert!(encode_clipboard_image(
            &RawClipboardImage {
                width: MAX_CLIPBOARD_IMAGE_DIM + 1,
                height: 1,
                rgba: vec![0; (MAX_CLIPBOARD_IMAGE_DIM as usize + 1) * 4],
            },
            MAX_CLIPBOARD_IMAGE_LAN_BYTES
        )
        .is_none());

        assert!(encode_clipboard_image(
            &RawClipboardImage {
                width: 4,
                height: 4,
                rgba: vec![0; 10],
            },
            MAX_CLIPBOARD_IMAGE_LAN_BYTES
        )
        .is_none());

        // Rechaza cabecera LZ4 manipulada que declara tamaño inconsistente.
        let forged_lz4 = ClipboardImagePayload {
            width: 4,
            height: 4,
            format: ClipboardImageFormat::Lz4Rgba,
            data: vec![0xFF, 0xFF, 0xFF, 0x0F, 0x00, 0x01],
        };
        assert!(decode_clipboard_image(&forged_lz4).is_none());

        // Rechaza JPEG corrupto y dimensiones excesivas.
        assert!(decode_clipboard_image(&ClipboardImagePayload {
            width: 16,
            height: 16,
            format: ClipboardImageFormat::Jpeg,
            data: vec![0xDE, 0xAD, 0xBE, 0xEF],
        })
        .is_none());

        assert!(decode_clipboard_image(&ClipboardImagePayload {
            width: MAX_CLIPBOARD_IMAGE_DIM + 1,
            height: 16,
            format: ClipboardImageFormat::Lz4Rgba,
            data: vec![0, 0, 0, 0],
        })
        .is_none());
    }

    #[test]
    fn hash_files_is_deterministic_and_sensitive_to_order_and_paths() {
        let a = vec![PathBuf::from(r"C:\tmp\a.txt"), PathBuf::from(r"C:\tmp\b.txt")];
        let b = vec![PathBuf::from(r"C:\tmp\b.txt"), PathBuf::from(r"C:\tmp\a.txt")];
        assert_eq!(hash_files(&a), hash_files(&a));
        assert_ne!(hash_files(&a), hash_files(&b));
    }

    #[test]
    fn concurrent_os_clipboard_reads_never_corrupt_process_heap() {
        let handles: Vec<_> = (0..8)
            .map(|_| {
                std::thread::spawn(|| {
                    for _ in 0..8 {
                        let _ = ClipboardWatcher::new();
                        let _ = get_text();
                        let _ = read_clipboard_files();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().expect("hilo de lectura concurrente de portapapeles sin crash");
        }
    }
}
