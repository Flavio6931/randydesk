//! Decodificación incremental de bloques JPEG/LZ4 y stream H.264 (GPU Media Foundation DXVA/D3D11
//! con fallback automático a OpenH264 CPU) + empaquetado binario IPC.

use crate::h264_hw_dec::{
    graphics_adapter_luid, is_gpu_surface_supported, GpuFramePublisher, MfH264Decoder,
    SharedDxgiSlot,
};
use anyhow::{anyhow, Context, Result};
use openh264::decoder::Decoder as OpenH264Decoder;
use openh264::formats::YUVSource;
use openh264::nal_units;
use randydesk_proto::{CodecKind, EncodedTile, HostMsg};
use std::sync::Arc;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::JpegDecoder;

/// Bloque decodificado en RGBA8 listo para transmitirse al `<canvas>` de WebView2.
#[derive(Debug, Clone)]
pub struct DecodedTilePatch {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Actualización de video decodificada para aplicarse incrementalmente sobre el framebuffer.
#[derive(Debug, Clone)]
pub struct FrameUpdate {
    pub width: u32,
    pub height: u32,
    pub tiles: Vec<DecodedTilePatch>,
}

/// Decodificador con estado de sesión que soporta JPEG, LZ4, H.264 GPU (Media Foundation DXVA)
/// y fallback H.264 CPU (OpenH264) compartiendo la misma superficie DXGI con Flutter ANGLE.
///
/// Orden de `Drop`: `hw_h264` se declara ANTES de `gpu_publisher` para liberar el MFT y su
/// `IMFDXGIDeviceManager` antes de destruir el dispositivo D3D11 del publicador.
pub struct FrameDecoder {
    h264: Option<OpenH264Decoder>,
    hw_h264: Option<MfH264Decoder>,
    hw_h264_disabled: bool,
    gpu_publisher: Option<GpuFramePublisher>,
    gpu_publisher_attempted: bool,
}

impl Default for FrameDecoder {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameDecoder {
    /// Crea un decodificador nuevo inicializando GPU/OpenH264 bajo demanda.
    pub fn new() -> Self {
        Self {
            h264: None,
            hw_h264: None,
            hw_h264_disabled: false,
            gpu_publisher: None,
            gpu_publisher_attempted: false,
        }
    }

    /// Indica si todavía está habilitado intentar la ruta H.264 GPU Media Foundation en esta sesión.
    pub fn hw_h264_enabled(&self) -> bool {
        !self.hw_h264_disabled
    }

    /// Desactiva permanentemente el decodificador H.264 HW en esta sesión y libera sus recursos COM/MFT.
    pub fn disable_hw_h264(&mut self) {
        self.hw_h264 = None;
        self.hw_h264_disabled = true;
    }

    /// Inicializa bajo demanda el `GpuFramePublisher` sobre el adaptador DXGI actual de Flutter.
    fn ensure_gpu_publisher(&mut self) -> Option<&mut GpuFramePublisher> {
        if !self.gpu_publisher_attempted {
            self.gpu_publisher_attempted = true;
            if is_gpu_surface_supported() {
                self.gpu_publisher = GpuFramePublisher::try_new(graphics_adapter_luid());
            }
        }
        self.gpu_publisher.as_mut()
    }

    /// Decodifica un cuadro H.264 Annex-B completo 100% en VRAM (`NV12 -> BGRA8` DXGI compartido).
    /// Devuelve `Ok(None)` mientras el MFT acumula cuadros previos al primer IDR.
    pub fn decode_h264_gpu(
        &mut self,
        annexb: &[u8],
        expected_w: u32,
        expected_h: u32,
    ) -> Result<Option<Arc<SharedDxgiSlot>>> {
        if self.hw_h264_disabled {
            return Err(anyhow!("decodificador H.264 GPU desactivado en esta sesión"));
        }
        if self.ensure_gpu_publisher().is_none() {
            return Err(anyhow!("GpuFramePublisher no disponible en este adaptador"));
        }
        let publisher = self
            .gpu_publisher
            .as_mut()
            .expect("gpu_publisher inicializado");
        if !publisher.supports_video_processor() {
            return Err(anyhow!("ID3D11VideoProcessor no disponible en este dispositivo"));
        }
        if self.hw_h264.is_none() {
            let dec = MfH264Decoder::try_new(publisher.device(), expected_w, expected_h)?;
            self.hw_h264 = Some(dec);
        }
        let hw = self.hw_h264.as_mut().expect("MfH264Decoder inicializado");
        hw.decode_annexb(publisher, annexb, expected_w, expected_h)
    }

    /// Sube un framebuffer RGBA8 decodificado en CPU (JPEG, LZ4 o fallback OpenH264) al slot
    /// ping-pong compartido para evitar parpadeos al alternar códecs en vivo.
    pub fn upload_rgba_to_gpu(
        &mut self,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Option<Arc<SharedDxgiSlot>> {
        self.ensure_gpu_publisher()?.upload_rgba(width, height, rgba)
    }

    /// Lee puntualmente los píxeles RGBA de un `SharedDxgiSlot` para refrescar miniaturas cada ~30s.
    pub fn readback_gpu_rgba(&mut self, slot: &SharedDxgiSlot) -> Option<Vec<u8>> {
        if let Some(publisher) = self.gpu_publisher.as_mut() {
            publisher.readback_rgba(slot)
        } else {
            slot.readback_rgba_oneshot()
        }
    }

    /// Decodifica cualquier `HostMsg::VideoFrame` (JPEG, LZ4 o H.264 Annex-B) en CPU.
    pub fn decode(&mut self, msg: &HostMsg) -> Result<FrameUpdate> {
        decode_frame_with(msg, Some(&mut self.h264))
    }
}

/// Número mágico en el campo `x` (offset 8) de la cabecera IPC que identifica un paquete H.264 Annex-B.
pub const H264_ANNEXB_MAGIC: u32 = 0xFFFF_FFFE;

/// Empaqueta un bloque decodificado en el formato binario IPC:
/// cabecera de 24 bytes little-endian `[frame_w, frame_h, x, y, w, h]` (`u32`) + `w*h*4` bytes RGBA.
pub fn pack_tile_patch_bytes(frame_w: u32, frame_h: u32, patch: &DecodedTilePatch) -> Vec<u8> {
    let mut out = Vec::with_capacity(24 + patch.rgba.len());
    out.extend_from_slice(&frame_w.to_le_bytes());
    out.extend_from_slice(&frame_h.to_le_bytes());
    out.extend_from_slice(&patch.x.to_le_bytes());
    out.extend_from_slice(&patch.y.to_le_bytes());
    out.extend_from_slice(&patch.width.to_le_bytes());
    out.extend_from_slice(&patch.height.to_le_bytes());
    out.extend_from_slice(&patch.rgba);
    out
}

/// Empaqueta un frame H.264 Annex-B para passthrough GPU (WebCodecs):
/// cabecera de 24 bytes little-endian `[frame_w, frame_h, H264_ANNEXB_MAGIC, flags, ts_us, data_len]` + `annexb`.
pub fn pack_h264_annexb_bytes(
    frame_w: u32,
    frame_h: u32,
    is_keyframe: bool,
    ts_us: u32,
    annexb: &[u8],
) -> Vec<u8> {
    let flags: u32 = if is_keyframe { 1 } else { 0 };
    let data_len: u32 = annexb.len() as u32;
    let mut out = Vec::with_capacity(24 + annexb.len());
    out.extend_from_slice(&frame_w.to_le_bytes());
    out.extend_from_slice(&frame_h.to_le_bytes());
    out.extend_from_slice(&H264_ANNEXB_MAGIC.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&ts_us.to_le_bytes());
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(annexb);
    out
}

/// Detecta si un stream H.264 Annex-B contiene un NAL IDR (tipo 5) o SPS (tipo 7).
pub fn annexb_contains_keyframe(data: &[u8]) -> bool {
    let len = data.len();
    let mut i = 0;
    while i + 3 < len {
        let nal_start = if data[i] == 0 && data[i + 1] == 0 {
            if data[i + 2] == 1 {
                Some(i + 3)
            } else if i + 4 < len && data[i + 2] == 0 && data[i + 3] == 1 {
                Some(i + 4)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(pos) = nal_start {
            let nal_type = data[pos] & 0x1F;
            if nal_type == 5 || nal_type == 7 {
                return true;
            }
            i = pos + 1;
            continue;
        }
        i += 1;
    }
    false
}

fn decode_frame_with(
    msg: &HostMsg,
    mut h264_state: Option<&mut Option<OpenH264Decoder>>,
) -> Result<FrameUpdate> {
    let HostMsg::VideoFrame {
        width,
        height,
        tiles,
        ..
    } = msg
    else {
        return Err(anyhow!("mensaje recibido no es VideoFrame"));
    };

    if *width == 0 || *height == 0 {
        return Err(anyhow!("dimensiones de video inválidas ({width}x{height})"));
    }

    let mut decoded_tiles = Vec::with_capacity(tiles.len());
    for tile in tiles {
        if let Some(patch) = decode_tile(tile, *width, *height, h264_state.as_deref_mut())? {
            decoded_tiles.push(patch);
        }
    }

    Ok(FrameUpdate {
        width: *width,
        height: *height,
        tiles: decoded_tiles,
    })
}

fn decode_tile(
    tile: &EncodedTile,
    frame_width: u32,
    frame_height: u32,
    h264_state: Option<&mut Option<OpenH264Decoder>>,
) -> Result<Option<DecodedTilePatch>> {
    if tile.width == 0 || tile.height == 0 {
        return Ok(None);
    }
    if tile.x >= frame_width || tile.y >= frame_height {
        return Err(anyhow!(
            "tile fuera de límites ({},{} en {}x{})",
            tile.x,
            tile.y,
            frame_width,
            frame_height
        ));
    }

    if tile.codec == CodecKind::H264 {
        let holder = h264_state.ok_or_else(|| anyhow!("decodificador H.264 no disponible"))?;
        if holder.is_none() {
            let dec = OpenH264Decoder::new()
                .map_err(|e| anyhow!("no se pudo inicializar OpenH264 decoder: {e}"))?;
            *holder = Some(dec);
        }
        let dec = holder.as_mut().expect("decoder H.264 inicializado");
        let mut last_img: Option<(u32, u32, Vec<u8>)> = None;
        for nal in nal_units(&tile.data) {
            if let Ok(Some(yuv)) = dec.decode(nal) {
                let (w, h) = yuv.dimensions();
                let mut rgba = vec![255u8; yuv.rgba8_len()];
                yuv.write_rgba8(&mut rgba);
                last_img = Some((w as u32, h as u32, rgba));
            }
        }
        return Ok(last_img.map(|(w, h, rgba)| DecodedTilePatch {
            x: tile.x,
            y: tile.y,
            width: w,
            height: h,
            rgba,
        }));
    }

    let mut rgba = match tile.codec {
        CodecKind::Jpeg => {
            let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
            let mut decoder = JpegDecoder::new_with_options(&tile.data, options);
            decoder
                .decode()
                .context("falló decodificación JPEG de tile")?
        }
        CodecKind::Lz4Rgba => lz4_flex::decompress_size_prepended(&tile.data)
            .context("falló descompresión LZ4 de tile")?,
        CodecKind::H264 => unreachable!(),
    };

    let expected_tile_bytes = (tile.width as usize) * (tile.height as usize) * 4;
    if rgba.len() < expected_tile_bytes {
        return Err(anyhow!(
            "tile decodificado incompleto ({} < {expected_tile_bytes})",
            rgba.len()
        ));
    }

    let copy_w = tile.width.min(frame_width - tile.x);
    let copy_h = tile.height.min(frame_height - tile.y);
    if copy_w != tile.width || copy_h != tile.height {
        let mut cropped = vec![0u8; (copy_w as usize) * (copy_h as usize) * 4];
        let src_stride = (tile.width as usize) * 4;
        let dst_stride = (copy_w as usize) * 4;
        for row in 0..(copy_h as usize) {
            let src_start = row * src_stride;
            let dst_start = row * dst_stride;
            cropped[dst_start..dst_start + dst_stride]
                .copy_from_slice(&rgba[src_start..src_start + dst_stride]);
        }
        rgba = cropped;
    } else {
        rgba.truncate(expected_tile_bytes);
    }

    Ok(Some(DecodedTilePatch {
        x: tile.x,
        y: tile.y,
        width: copy_w,
        height: copy_h,
        rgba,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_24_byte_little_endian_header_plus_rgba() {
        let patch = DecodedTilePatch {
            x: 64,
            y: 128,
            width: 2,
            height: 2,
            rgba: vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255],
        };
        let bytes = pack_tile_patch_bytes(1920, 1080, &patch);
        assert_eq!(bytes.len(), 24 + 16);
        let u32_at = |off: usize| -> u32 {
            u32::from_le_bytes(bytes[off..off + 4].try_into().unwrap())
        };
        assert_eq!(u32_at(0), 1920);
        assert_eq!(u32_at(4), 1080);
        assert_eq!(u32_at(8), 64);
        assert_eq!(u32_at(12), 128);
        assert_eq!(u32_at(16), 2);
        assert_eq!(u32_at(20), 2);
        assert_eq!(&bytes[24..28], &[1, 2, 3, 255]);
    }

    #[test]
    fn decodes_lz4_patch_correctly() {
        let raw_tile = vec![42u8; 8 * 8 * 4];
        let compressed = lz4_flex::compress_prepend_size(&raw_tile);
        let msg = HostMsg::VideoFrame {
            frame_id: 1,
            width: 1920,
            height: 1080,
            full_refresh: false,
            tiles: vec![EncodedTile {
                x: 16,
                y: 32,
                width: 8,
                height: 8,
                codec: CodecKind::Lz4Rgba,
                data: compressed,
            }],
        };
        let mut dec = FrameDecoder::new();
        let update = dec.decode(&msg).expect("decode lz4");
        assert_eq!((update.width, update.height), (1920, 1080));
        assert_eq!(update.tiles.len(), 1);
        assert_eq!(update.tiles[0].rgba.len(), 8 * 8 * 4);
    }

    #[test]
    fn packs_h264_annexb_header_for_keyframe_and_delta() {
        let payload = [0u8, 0, 0, 1, 0x67, 0x42, 0xE0, 0x1F];
        let key_pkt = pack_h264_annexb_bytes(1920, 1080, true, 123_456, &payload);
        assert_eq!(key_pkt.len(), 24 + payload.len());
        let u32_at = |buf: &[u8], off: usize| -> u32 {
            u32::from_le_bytes(buf[off..off + 4].try_into().unwrap())
        };
        assert_eq!(u32_at(&key_pkt, 0), 1920);
        assert_eq!(u32_at(&key_pkt, 4), 1080);
        assert_eq!(u32_at(&key_pkt, 8), H264_ANNEXB_MAGIC);
        assert_eq!(u32_at(&key_pkt, 12), 1);
        assert_eq!(u32_at(&key_pkt, 16), 123_456);
        assert_eq!(u32_at(&key_pkt, 20), payload.len() as u32);
        assert_eq!(&key_pkt[24..], &payload);

        let delta_pkt = pack_h264_annexb_bytes(1280, 720, false, 654_321, &[0, 0, 1, 0x41]);
        assert_eq!(u32_at(&delta_pkt, 8), H264_ANNEXB_MAGIC);
        assert_eq!(u32_at(&delta_pkt, 12), 0);
        assert_eq!(u32_at(&delta_pkt, 16), 654_321);
        assert_eq!(u32_at(&delta_pkt, 20), 4);
    }

    #[test]
    fn detects_sps_and_idr_nals_in_annexb() {
        // SPS (type 7) con start code de 4 bytes
        assert!(annexb_contains_keyframe(&[0, 0, 0, 1, 0x67, 0x42, 0x00, 0x1E]));
        // IDR (type 5) con start code de 3 bytes
        assert!(annexb_contains_keyframe(&[0, 0, 1, 0x65, 0x88, 0x84]));
        // PPS + IDR combinado
        assert!(annexb_contains_keyframe(&[0, 0, 0, 1, 0x68, 0xCE, 0, 0, 1, 0x65, 0x10]));
        // Solo P-slice (type 1) y SEI (type 6) -> no es keyframe
        assert!(!annexb_contains_keyframe(&[0, 0, 0, 1, 0x06, 0x05, 0, 0, 0, 1, 0x41, 0x9A]));
        // Buffers vacíos o truncados
        assert!(!annexb_contains_keyframe(&[]));
        assert!(!annexb_contains_keyframe(&[0, 0, 1]));
        assert!(!annexb_contains_keyframe(&[0, 0, 0, 1]));
    }
}
