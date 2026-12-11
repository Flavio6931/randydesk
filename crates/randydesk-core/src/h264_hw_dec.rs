//! Decodificador H.264 acelerado por GPU (Windows Media Foundation DXVA/D3D11) y publicador
//! de superficies DXGI compartidas (`D3D11_RESOURCE_MISC_SHARED`) para Flutter ANGLE zero-copy.
//!
//! Si la GPU, el procesador de video D3D11 o el MFT H.264 no están disponibles o fallan en
//! ejecución, el consumidor desactiva limpiamente la ruta HW y cae a OpenH264 CPU sin interrumpir
//! la sesión.

use anyhow::{anyhow, Context, Result};
use std::ffi::c_void;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Mutex};
use tracing::{debug, info};
use windows::core::{Interface, VARIANT};
use windows::Win32::Foundation::{RECT, TRUE};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0,
    D3D_FEATURE_LEVEL_11_1,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Multithread, ID3D11Texture2D,
    ID3D11VideoContext, ID3D11VideoDevice, ID3D11VideoProcessor, ID3D11VideoProcessorEnumerator,
    ID3D11VideoProcessorInputView, ID3D11VideoProcessorOutputView, D3D11_BIND_RENDER_TARGET,
    D3D11_BIND_SHADER_RESOURCE, D3D11_CPU_ACCESS_READ, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_CREATE_DEVICE_FLAG, D3D11_CREATE_DEVICE_VIDEO_SUPPORT, D3D11_MAPPED_SUBRESOURCE,
    D3D11_MAP_READ, D3D11_RESOURCE_MISC_SHARED, D3D11_SDK_VERSION, D3D11_TEX2D_VPIV,
    D3D11_TEX2D_VPOV, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_STAGING,
    D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE, D3D11_VIDEO_PROCESSOR_COLOR_SPACE,
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC,
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0,
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC, D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0,
    D3D11_VIDEO_PROCESSOR_STREAM, D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
    D3D11_VPIV_DIMENSION_TEXTURE2D, D3D11_VPOV_DIMENSION_TEXTURE2D,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_RATIONAL, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter, IDXGIFactory1, IDXGIResource,
};
use windows::Win32::Media::MediaFoundation::{
    CLSID_MSH264DecoderMFT, CODECAPI_AVLowLatencyMode, ICodecAPI, IMFActivate, IMFMediaBuffer,
    IMFMediaType, IMFSample, IMFTransform, IMFDXGIBuffer, IMFDXGIDeviceManager,
    MFCreateDXGIDeviceManager, MFCreateMediaType, MFCreateMemoryBuffer, MFCreateSample,
    MFMediaType_Video, MFShutdown, MFStartup, MFTEnumEx, MFVideoArea, MFVideoFormat_H264,
    MFVideoFormat_NV12, MFVideoInterlace_Progressive, MFSTARTUP_NOSOCKET,
    MFT_CATEGORY_VIDEO_DECODER, MFT_ENUM_FLAG, MFT_ENUM_FLAG_HARDWARE,
    MFT_ENUM_FLAG_SORTANDFILTER, MFT_ENUM_FLAG_SYNCMFT, MFT_MESSAGE_COMMAND_FLUSH,
    MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, MFT_MESSAGE_NOTIFY_START_OF_STREAM,
    MFT_MESSAGE_SET_D3D_MANAGER, MFT_OUTPUT_DATA_BUFFER, MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES,
    MFT_OUTPUT_STREAM_PROVIDES_SAMPLES, MFT_REGISTER_TYPE_INFO, MF_E_NOTACCEPTING,
    MF_E_TRANSFORM_NEED_MORE_INPUT, MF_E_TRANSFORM_STREAM_CHANGE, MF_LOW_LATENCY,
    MF_MT_FRAME_SIZE, MF_MT_INTERLACE_MODE, MF_MT_MAJOR_TYPE, MF_MT_MINIMUM_DISPLAY_APERTURE,
    MF_MT_SUBTYPE, MF_SA_D3D11_AWARE, MF_VERSION,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoDecrementMTAUsage, CoIncrementMTAUsage, CoTaskMemFree, CLSCTX_INPROC_SERVER,
    CO_MTA_USAGE_COOKIE,
};

/// Límite defensivo de dimensión de textura D3D11 (coherente con el límite de `RgbaTextureRegistrar`).
const MAX_GPU_TEXTURE_DIM: u32 = 16_384;

/// Duración nominal por cuadro en unidades de 100 ns (~30 fps) para timestamps monotónicos del MFT.
const FRAME_DURATION_HNS: i64 = 333_333;

/// LUID del adaptador gráfico DXGI reportado por Flutter (`0` = adaptador por defecto).
static GRAPHICS_ADAPTER_LUID: AtomicI64 = AtomicI64::new(0);

/// Caché `(luid_evaluado, soportado)` para evitar recrear dispositivos D3D11 en consultas repetidas
/// y reevaluar automáticamente si Flutter fija su `AdapterLuid` después de un sondeo previo.
static GPU_SUPPORT_CACHE: Mutex<Option<(i64, bool)>> = Mutex::new(None);

/// Fija el LUID del adaptador DXGI empleado por Flutter ANGLE para compartir texturas en la misma GPU.
pub fn set_graphics_adapter_luid(luid: i64) {
    GRAPHICS_ADAPTER_LUID.store(luid, Ordering::Release);
}

/// Devuelve el LUID del adaptador DXGI configurado actualmente (`0` si aún no se especificó).
pub fn graphics_adapter_luid() -> i64 {
    GRAPHICS_ADAPTER_LUID.load(Ordering::Acquire)
}

/// Comprueba (con caché indexada por el LUID actual) si el adaptador soporta texturas BGRA8
/// compartidas mediante handle DXGI clásico (`D3D11_RESOURCE_MISC_SHARED`).
pub fn is_gpu_surface_supported() -> bool {
    let luid = graphics_adapter_luid();
    if let Ok(guard) = GPU_SUPPORT_CACHE.lock() {
        if let Some((cached_luid, supported)) = *guard {
            if cached_luid == luid {
                return supported;
            }
        }
    }

    let supported = probe_gpu_surface_support(luid);
    if let Ok(mut guard) = GPU_SUPPORT_CACHE.lock() {
        *guard = Some((luid, supported));
    }
    supported
}

fn probe_gpu_surface_support(luid: i64) -> bool {
    let res: Result<bool> = (|| unsafe {
        let (device, _context) = create_d3d11_device_for_luid(luid)?;
        let slot = SharedDxgiSlot::new(&device, 16, 16)?;
        Ok(!slot.shared_handle().is_null())
    })();
    match res {
        Ok(ok) => {
            debug!("Sondeo GPU DXGI compartido (LUID={luid:#x}): soportado={ok}");
            ok
        }
        Err(err) => {
            debug!("Superficies GPU DXGI no disponibles (LUID={luid:#x}): {err:#}");
            false
        }
    }
}

/// Empaqueta `(HighPart, LowPart)` de un `LUID` Win32 en un `i64` idéntico al lado C++.
#[inline]
fn pack_luid(high: i32, low: u32) -> i64 {
    ((high as i64) << 32) | (low as u64 as i64)
}

/// Busca el `IDXGIAdapter` correspondiente a `target_luid` vía `CreateDXGIFactory1` -> `EnumAdapters1`,
/// cayendo al adaptador 0 si `target_luid == 0` o no existe coincidencia exacta.
unsafe fn find_dxgi_adapter_for_luid(target_luid: i64) -> Option<IDXGIAdapter> {
    let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
    let mut first_adapter: Option<IDXGIAdapter> = None;
    let mut idx = 0u32;
    while let Ok(adapter1) = factory.EnumAdapters1(idx) {
        idx += 1;
        let Ok(desc) = adapter1.GetDesc1() else {
            continue;
        };
        let adapter_luid = pack_luid(desc.AdapterLuid.HighPart, desc.AdapterLuid.LowPart);
        let base: IDXGIAdapter = adapter1.into();
        if first_adapter.is_none() {
            first_adapter = Some(base.clone());
        }
        if target_luid != 0 && adapter_luid == target_luid {
            return Some(base);
        }
    }
    if target_luid != 0 {
        debug!("Adaptador DXGI con LUID {target_luid:#x} no encontrado; usando adaptador 0");
    }
    first_adapter
}

/// Crea `ID3D11Device` + `ID3D11DeviceContext` con soporte BGRA + Video y protección multihilo.
unsafe fn create_d3d11_device_for_luid(
    target_luid: i64,
) -> Result<(ID3D11Device, ID3D11DeviceContext)> {
    let adapter = find_dxgi_adapter_for_luid(target_luid);
    let driver_type = if adapter.is_some() {
        D3D_DRIVER_TYPE_UNKNOWN
    } else {
        D3D_DRIVER_TYPE_HARDWARE
    };
    let flags: D3D11_CREATE_DEVICE_FLAG =
        D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;

    let mut device: Option<ID3D11Device> = None;
    let mut context: Option<ID3D11DeviceContext> = None;
    let levels_11_1 = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0];
    let levels_11_0 = [D3D_FEATURE_LEVEL_11_0];

    let create_res = D3D11CreateDevice(
        adapter.as_ref(),
        driver_type,
        None,
        flags,
        Some(&levels_11_1),
        D3D11_SDK_VERSION,
        Some(&mut device),
        None,
        Some(&mut context),
    )
    .or_else(|_| {
        device = None;
        context = None;
        D3D11CreateDevice(
            adapter.as_ref(),
            driver_type,
            None,
            flags,
            Some(&levels_11_0),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut context),
        )
    });

    create_res.context("falló D3D11CreateDevice con soporte BGRA/Video")?;
    let device = device.ok_or_else(|| anyhow!("D3D11CreateDevice devolvió device nulo"))?;
    let context = context.ok_or_else(|| anyhow!("D3D11CreateDevice devolvió context nulo"))?;

    if let Ok(mt) = device
        .cast::<ID3D11Multithread>()
        .or_else(|_| context.cast::<ID3D11Multithread>())
    {
        let _ = mt.SetMultithreadProtected(true);
    }

    Ok((device, context))
}

/// Superficie D3D11 `BGRA8_UNORM` compartida por handle DXGI clásico (`D3D11_RESOURCE_MISC_SHARED`).
///
/// El orden de campos garantiza que `texture` se libere antes que `_device`.
/// Mientras exista algún `Arc<SharedDxgiSlot>` (en `SharedSessionState` o retenido por Flutter
/// ANGLE mediante `out_release_token`), el dispositivo y el handle DXGI permanecen válidos.
pub struct SharedDxgiSlot {
    shared_handle: usize,
    width: u32,
    height: u32,
    texture: ID3D11Texture2D,
    _device: ID3D11Device,
}

// SAFETY: El dispositivo D3D11 se crea con `ID3D11Multithread::SetMultithreadProtected(TRUE)`.
// `SharedDxgiSlot` no muta la textura tras su publicación y las referencias COM (`AddRef`/`Release`)
// son seguras entre hilos bajo MTA / multithread-protected.
unsafe impl Send for SharedDxgiSlot {}
unsafe impl Sync for SharedDxgiSlot {}

impl SharedDxgiSlot {
    /// Crea una textura D3D11 `DXGI_FORMAT_B8G8R8A8_UNORM` con `D3D11_RESOURCE_MISC_SHARED` clásico
    /// y obtiene su handle compartido mediante `IDXGIResource::GetSharedHandle`.
    pub(crate) unsafe fn new(device: &ID3D11Device, width: u32, height: u32) -> Result<Self> {
        if width == 0 || height == 0 || width > MAX_GPU_TEXTURE_DIM || height > MAX_GPU_TEXTURE_DIM
        {
            return Err(anyhow!(
                "dimensiones de textura GPU fuera de rango ({width}x{height})"
            ));
        }
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_SHADER_RESOURCE.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: D3D11_RESOURCE_MISC_SHARED.0 as u32,
        };
        let mut tex_opt: Option<ID3D11Texture2D> = None;
        device
            .CreateTexture2D(&desc, None, Some(&mut tex_opt))
            .context("falló CreateTexture2D para SharedDxgiSlot")?;
        let texture = tex_opt.ok_or_else(|| anyhow!("CreateTexture2D devolvió textura nula"))?;

        let dxgi_res: IDXGIResource = texture
            .cast()
            .context("textura D3D11 no expone IDXGIResource")?;
        let handle = dxgi_res
            .GetSharedHandle()
            .context("falló IDXGIResource::GetSharedHandle")?;
        if handle.is_invalid() || handle.0.is_null() {
            return Err(anyhow!("IDXGIResource::GetSharedHandle devolvió handle inválido"));
        }

        Ok(Self {
            shared_handle: handle.0 as usize,
            width,
            height,
            texture,
            _device: device.clone(),
        })
    }

    /// Devuelve el handle DXGI clásico (`HANDLE`) listo para `kFlutterDesktopGpuSurfaceTypeDxgiSharedHandle`.
    #[inline]
    pub fn shared_handle(&self) -> *mut c_void {
        self.shared_handle as *mut c_void
    }

    /// Ancho visible de la superficie en píxeles.
    #[inline]
    pub fn width(&self) -> u32 {
        self.width
    }

    /// Alto visible de la superficie en píxeles.
    #[inline]
    pub fn height(&self) -> u32 {
        self.height
    }

    /// Lectura puntual a CPU (`BGRA -> RGBA`) usada únicamente como respaldo al cerrar sesión
    /// si todavía no se había poblado `last_frame_rgba`.
    pub fn readback_rgba_oneshot(&self) -> Option<Vec<u8>> {
        unsafe {
            let context = self._device.GetImmediateContext().ok()?;
            let staging = create_staging_texture(&self._device, self.width, self.height).ok()?;
            readback_texture_to_rgba(&context, &staging, &self.texture, self.width, self.height)
        }
    }
}

/// Guardia RAII para `ID3D11DeviceContext::Unmap` sobre una textura staging.
struct MappedStagingGuard<'a> {
    context: &'a ID3D11DeviceContext,
    texture: &'a ID3D11Texture2D,
}

impl Drop for MappedStagingGuard<'_> {
    fn drop(&mut self) {
        unsafe {
            self.context.Unmap(self.texture, 0);
        }
    }
}

unsafe fn create_staging_texture(
    device: &ID3D11Device,
    width: u32,
    height: u32,
) -> Result<ID3D11Texture2D> {
    let desc = D3D11_TEXTURE2D_DESC {
        Width: width,
        Height: height,
        MipLevels: 1,
        ArraySize: 1,
        Format: DXGI_FORMAT_B8G8R8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        Usage: D3D11_USAGE_STAGING,
        BindFlags: 0,
        CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
        MiscFlags: 0,
    };
    let mut staging_opt: Option<ID3D11Texture2D> = None;
    device
        .CreateTexture2D(&desc, None, Some(&mut staging_opt))
        .context("falló CreateTexture2D staging para readback")?;
    staging_opt.ok_or_else(|| anyhow!("CreateTexture2D staging devolvió textura nula"))
}

unsafe fn readback_texture_to_rgba(
    context: &ID3D11DeviceContext,
    staging: &ID3D11Texture2D,
    src_texture: &ID3D11Texture2D,
    width: u32,
    height: u32,
) -> Option<Vec<u8>> {
    let total_bytes = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
    context.CopyResource(staging, src_texture);
    let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
    context
        .Map(staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
        .ok()?;
    let _unmap_guard = MappedStagingGuard {
        context,
        texture: staging,
    };

    if mapped.pData.is_null() {
        return None;
    }
    let row_bytes = (width as usize) * 4;
    let pitch = mapped.RowPitch as usize;
    if pitch < row_bytes {
        return None;
    }

    let mut rgba = vec![0u8; total_bytes];
    let base_ptr = mapped.pData.cast::<u8>();
    for row in 0..(height as usize) {
        let src_row = std::slice::from_raw_parts(base_ptr.add(row * pitch), row_bytes);
        let dst_row = &mut rgba[row * row_bytes..(row + 1) * row_bytes];
        for (src_px, dst_px) in src_row
            .as_chunks::<4>()
            .0
            .iter()
            .zip(dst_row.as_chunks_mut::<4>().0.iter_mut())
        {
            dst_px[0] = src_px[2];
            dst_px[1] = src_px[1];
            dst_px[2] = src_px[0];
            dst_px[3] = src_px[3];
        }
    }
    Some(rgba)
}

/// Estado del procesador de video D3D11 (`NV12 -> BGRA8` 100% en VRAM).
/// El orden de campos asegura liberar `output_views` -> `processor` -> `enumerator`.
struct VideoProcState {
    in_w: u32,
    in_h: u32,
    out_w: u32,
    out_h: u32,
    output_views: [Option<ID3D11VideoProcessorOutputView>; 2],
    processor: ID3D11VideoProcessor,
    enumerator: ID3D11VideoProcessorEnumerator,
}

/// Publicador GPU por sesión: administra un dispositivo D3D11 en el adaptador de Flutter,
/// doble búfer *ping-pong* de `SharedDxgiSlot`, conversión `NV12 -> BGRA8` por `ID3D11VideoProcessor`,
/// subida `RGBA -> BGRA` para códecs CPU y *readback* puntual para miniaturas.
///
/// Orden estricto de `Drop`: todos los recursos dependientes se declaran ANTES de `context` y `device`.
pub struct GpuFramePublisher {
    video_proc: Option<VideoProcState>,
    video_context: Option<ID3D11VideoContext>,
    video_device: Option<ID3D11VideoDevice>,
    slots: [Option<Arc<SharedDxgiSlot>>; 2],
    next_slot: usize,
    staging: Option<(u32, u32, ID3D11Texture2D)>,
    bgra_scratch: Vec<u8>,
    context: ID3D11DeviceContext,
    device: ID3D11Device,
}

// SAFETY: El dispositivo D3D11 está protegido con `ID3D11Multithread::SetMultithreadProtected(TRUE)`
// y `GpuFramePublisher` solo se accede con referencia exclusiva `&mut self`.
unsafe impl Send for GpuFramePublisher {}

impl GpuFramePublisher {
    /// Crea un publicador GPU sobre el adaptador DXGI indicado por `adapter_luid` (`0` = defecto).
    pub fn try_new(adapter_luid: i64) -> Option<Self> {
        let (device, context) = match unsafe { create_d3d11_device_for_luid(adapter_luid) } {
            Ok(pair) => pair,
            Err(err) => {
                debug!("GpuFramePublisher::try_new({adapter_luid:#x}) falló: {err:#}");
                return None;
            }
        };
        let video_device: Option<ID3D11VideoDevice> = device.cast().ok();
        let video_context: Option<ID3D11VideoContext> = context.cast().ok();
        Some(Self {
            video_proc: None,
            video_context,
            video_device,
            slots: [None, None],
            next_slot: 0,
            staging: None,
            bgra_scratch: Vec::new(),
            context,
            device,
        })
    }

    /// Devuelve referencia al `ID3D11Device` compartido con `MfH264Decoder`.
    pub(crate) fn device(&self) -> &ID3D11Device {
        &self.device
    }

    /// Indica si el dispositivo soporta `ID3D11VideoDevice` + `ID3D11VideoContext` (`NV12 -> BGRA8`).
    pub fn supports_video_processor(&self) -> bool {
        self.video_device.is_some() && self.video_context.is_some()
    }

    /// Selecciona el índice del slot ping-pong inactivo, prefiriendo uno libre (`strong_count == 1`).
    fn choose_slot_index(&self) -> usize {
        let primary = self.next_slot & 1;
        let alternate = 1 - primary;
        let primary_busy = self.slots[primary]
            .as_ref()
            .is_some_and(|s| Arc::strong_count(s) > 1);
        let alternate_busy = self.slots[alternate]
            .as_ref()
            .is_some_and(|s| Arc::strong_count(s) > 1);
        if primary_busy && !alternate_busy {
            alternate
        } else {
            primary
        }
    }

    /// Garantiza que `self.slots[slot_idx]` tenga dimensiones exactas `(width, height)`.
    unsafe fn ensure_slot(
        &mut self,
        slot_idx: usize,
        width: u32,
        height: u32,
    ) -> Result<Arc<SharedDxgiSlot>> {
        let needs_alloc = match &self.slots[slot_idx] {
            Some(existing) => existing.width != width || existing.height != height,
            None => true,
        };
        if needs_alloc {
            let fresh = Arc::new(SharedDxgiSlot::new(&self.device, width, height)?);
            self.slots[slot_idx] = Some(fresh);
            if let Some(vp) = self.video_proc.as_mut() {
                vp.output_views[slot_idx] = None;
            }
        }
        Ok(Arc::clone(
            self.slots[slot_idx].as_ref().expect("slot recién asignado"),
        ))
    }

    unsafe fn ensure_video_processor(
        &mut self,
        in_w: u32,
        in_h: u32,
        out_w: u32,
        out_h: u32,
    ) -> Result<()> {
        let needs_recreate = match &self.video_proc {
            Some(vp) => {
                vp.in_w != in_w || vp.in_h != in_h || vp.out_w != out_w || vp.out_h != out_h
            }
            None => true,
        };
        if !needs_recreate {
            return Ok(());
        }

        let vdev = self
            .video_device
            .as_ref()
            .ok_or_else(|| anyhow!("ID3D11VideoDevice no disponible"))?;
        let content_desc = D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: DXGI_RATIONAL {
                Numerator: 30,
                Denominator: 1,
            },
            InputWidth: in_w,
            InputHeight: in_h,
            OutputFrameRate: DXGI_RATIONAL {
                Numerator: 30,
                Denominator: 1,
            },
            OutputWidth: out_w,
            OutputHeight: out_h,
            Usage: D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
        };
        let enumerator = vdev
            .CreateVideoProcessorEnumerator(&content_desc)
            .context("falló CreateVideoProcessorEnumerator")?;
        let processor = vdev
            .CreateVideoProcessor(&enumerator, 0)
            .context("falló CreateVideoProcessor")?;
        self.video_proc = Some(VideoProcState {
            in_w,
            in_h,
            out_w,
            out_h,
            output_views: [None, None],
            processor,
            enumerator,
        });
        Ok(())
    }

    /// Convierte un subrecurso NV12 de VRAM a `BGRA8` directamente sobre el slot ping-pong inactivo
    /// recortando `src_rect` (p. ej. `1920x1088 -> 1920x1080`) y ejecutando `context.Flush()`.
    pub(crate) unsafe fn blit_nv12_to_slot(
        &mut self,
        src_tex: &ID3D11Texture2D,
        subresource_idx: u32,
        src_rect: RECT,
        out_w: u32,
        out_h: u32,
    ) -> Result<Arc<SharedDxgiSlot>> {
        let mut src_desc = D3D11_TEXTURE2D_DESC::default();
        src_tex.GetDesc(&mut src_desc);
        let in_w = src_desc.Width.max(1);
        let in_h = src_desc.Height.max(1);
        if out_w == 0 || out_h == 0 || out_w > MAX_GPU_TEXTURE_DIM || out_h > MAX_GPU_TEXTURE_DIM {
            return Err(anyhow!("resolución de salida inválida ({out_w}x{out_h})"));
        }

        let clamped_src = RECT {
            left: src_rect.left.clamp(0, (in_w as i32) - 1),
            top: src_rect.top.clamp(0, (in_h as i32) - 1),
            right: src_rect.right.clamp(1, in_w as i32),
            bottom: src_rect.bottom.clamp(1, in_h as i32),
        };
        if clamped_src.right <= clamped_src.left || clamped_src.bottom <= clamped_src.top {
            return Err(anyhow!("rectángulo origen NV12 vacío"));
        }

        let slot_idx = self.choose_slot_index();
        let slot = self.ensure_slot(slot_idx, out_w, out_h)?;
        self.ensure_video_processor(in_w, in_h, out_w, out_h)?;

        let vdev = self
            .video_device
            .as_ref()
            .ok_or_else(|| anyhow!("ID3D11VideoDevice no disponible"))?;
        let vctx = self
            .video_context
            .as_ref()
            .ok_or_else(|| anyhow!("ID3D11VideoContext no disponible"))?;
        let vp = self
            .video_proc
            .as_mut()
            .ok_or_else(|| anyhow!("VideoProcState no inicializado"))?;

        let in_view_desc = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC {
            FourCC: 0,
            ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D,
            Anonymous: D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC_0 {
                Texture2D: D3D11_TEX2D_VPIV {
                    MipSlice: 0,
                    ArraySlice: subresource_idx,
                },
            },
        };
        let mut in_view_opt: Option<ID3D11VideoProcessorInputView> = None;
        vdev.CreateVideoProcessorInputView(
            src_tex,
            &vp.enumerator,
            &in_view_desc,
            Some(&mut in_view_opt),
        )
        .context("falló CreateVideoProcessorInputView")?;
        let input_view =
            in_view_opt.ok_or_else(|| anyhow!("CreateVideoProcessorInputView devolvió nulo"))?;

        if vp.output_views[slot_idx].is_none() {
            let out_view_desc = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC {
                ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_VPOV { MipSlice: 0 },
                },
            };
            let mut out_view_opt: Option<ID3D11VideoProcessorOutputView> = None;
            vdev.CreateVideoProcessorOutputView(
                &slot.texture,
                &vp.enumerator,
                &out_view_desc,
                Some(&mut out_view_opt),
            )
            .context("falló CreateVideoProcessorOutputView")?;
            vp.output_views[slot_idx] = Some(
                out_view_opt
                    .ok_or_else(|| anyhow!("CreateVideoProcessorOutputView devolvió nulo"))?,
            );
        }
        let output_view = vp.output_views[slot_idx]
            .as_ref()
            .expect("output_view creada");

        let dst_rect = RECT {
            left: 0,
            top: 0,
            right: out_w as i32,
            bottom: out_h as i32,
        };
        vctx.VideoProcessorSetStreamSourceRect(&vp.processor, 0, true, Some(&clamped_src));
        vctx.VideoProcessorSetStreamDestRect(&vp.processor, 0, true, Some(&dst_rect));
        vctx.VideoProcessorSetOutputTargetRect(&vp.processor, true, Some(&dst_rect));
        // Host codifica BT.601 rango estudio (16-235): fijar explícitamente evita desvío BT.709 en >=720p.
        // Bitfield D3D11_VIDEO_PROCESSOR_COLOR_SPACE: Usage=0, RGB_Range=0(Full), YCbCr_Matrix=0(BT.601), Nominal_Range=1(16-235).
        let bt601_studio = D3D11_VIDEO_PROCESSOR_COLOR_SPACE { _bitfield: 1 << 4 };
        vctx.VideoProcessorSetStreamColorSpace(&vp.processor, 0, &bt601_studio);

        let mut stream = D3D11_VIDEO_PROCESSOR_STREAM {
            Enable: TRUE,
            OutputIndex: 0,
            InputFrameOrField: 0,
            PastFrames: 0,
            FutureFrames: 0,
            ppPastSurfaces: std::ptr::null_mut(),
            pInputSurface: ManuallyDrop::new(Some(input_view)),
            ppFutureSurfaces: std::ptr::null_mut(),
            ppPastSurfacesRight: std::ptr::null_mut(),
            pInputSurfaceRight: ManuallyDrop::new(None),
            ppFutureSurfacesRight: std::ptr::null_mut(),
        };
        let blt_res = vctx.VideoProcessorBlt(
            &vp.processor,
            output_view,
            0,
            std::slice::from_ref(&stream),
        );
        // Liberar determinísticamente las referencias COM dentro de ManuallyDrop.
        let _ = ManuallyDrop::take(&mut stream.pInputSurface);
        let _ = ManuallyDrop::take(&mut stream.pInputSurfaceRight);
        blt_res.context("falló VideoProcessorBlt NV12->BGRA8")?;

        self.context.Flush();
        self.next_slot = 1 - slot_idx;
        Ok(slot)
    }

    /// Convierte un framebuffer `RGBA8` a `BGRA8` en un búfer reutilizable y lo sube al slot
    /// ping-pong inactivo (`UpdateSubresource` + `Flush`) para que JPEG, LZ4 y OpenH264 CPU
    /// compartan la misma textura GPU sin parpadeo.
    pub fn upload_rgba(&mut self, width: u32, height: u32, rgba: &[u8]) -> Option<Arc<SharedDxgiSlot>> {
        if width == 0 || height == 0 || width > MAX_GPU_TEXTURE_DIM || height > MAX_GPU_TEXTURE_DIM
        {
            return None;
        }
        let needed = (width as usize).checked_mul(height as usize)?.checked_mul(4)?;
        if rgba.len() < needed {
            return None;
        }

        self.bgra_scratch.resize(needed, 0);
        for (src_px, dst_px) in rgba[..needed]
            .as_chunks::<4>()
            .0
            .iter()
            .zip(self.bgra_scratch.as_chunks_mut::<4>().0.iter_mut())
        {
            dst_px[0] = src_px[2];
            dst_px[1] = src_px[1];
            dst_px[2] = src_px[0];
            dst_px[3] = src_px[3];
        }

        let slot_idx = self.choose_slot_index();
        let slot = unsafe { self.ensure_slot(slot_idx, width, height).ok()? };
        unsafe {
            self.context.UpdateSubresource(
                &slot.texture,
                0,
                None,
                self.bgra_scratch.as_ptr().cast::<c_void>(),
                width * 4,
                0,
            );
            self.context.Flush();
        }
        self.next_slot = 1 - slot_idx;
        Some(slot)
    }

    /// Copia puntualmente una textura `SharedDxgiSlot` hacia memoria CPU (`BGRA -> RGBA`)
    /// usando una textura staging reutilizable. Solo debe llamarse cada ~30s para miniaturas.
    pub fn readback_rgba(&mut self, slot: &SharedDxgiSlot) -> Option<Vec<u8>> {
        if slot.width == 0 || slot.height == 0 {
            return None;
        }
        if slot._device.as_raw() != self.device.as_raw() {
            return slot.readback_rgba_oneshot();
        }
        let needs_staging = match &self.staging {
            Some((sw, sh, _)) => *sw != slot.width || *sh != slot.height,
            None => true,
        };
        if needs_staging {
            let tex = unsafe { create_staging_texture(&self.device, slot.width, slot.height).ok()? };
            self.staging = Some((slot.width, slot.height, tex));
        }
        let (_, _, staging_tex) = self.staging.as_ref()?;
        unsafe {
            readback_texture_to_rgba(
                &self.context,
                staging_tex,
                &slot.texture,
                slot.width,
                slot.height,
            )
        }
    }
}

/// Guardia de ciclo de vida Media Foundation + MTA multi-hilo seguro ante migraciones Tokio.
struct MfSessionGuard {
    mf_started: bool,
    mta_cookie: Option<CO_MTA_USAGE_COOKIE>,
}

// SAFETY: `MFShutdown` y `CoDecrementMTAUsage` son funciones refcounted a nivel de proceso
// (no ligadas a un único hilo del sistema operativo).
unsafe impl Send for MfSessionGuard {}

impl Drop for MfSessionGuard {
    fn drop(&mut self) {
        if self.mf_started {
            unsafe {
                let _ = MFShutdown();
            }
        }
        if let Some(cookie) = self.mta_cookie.take() {
            if !cookie.is_invalid() {
                unsafe {
                    let _ = CoDecrementMTAUsage(cookie);
                }
            }
        }
    }
}

/// Decodificador H.264 acelerado por GPU mediante Media Foundation (`CLSID_MSH264DecoderMFT`)
/// acoplado al `ID3D11Device` del `GpuFramePublisher` vía `IMFDXGIDeviceManager`.
///
/// **ORDEN DE `Drop` ESTRICTO:** `transform`, `dxgi_manager` y `_device` están declarados ANTES
/// de `_mf_guard` para liberarse completamente antes de `MFShutdown()` / `CoDecrementMTAUsage()`.
pub struct MfH264Decoder {
    transform: IMFTransform,
    dxgi_manager: IMFDXGIDeviceManager,
    _device: ID3D11Device,
    out_provides_samples: bool,
    frame_idx: u64,
    negotiated_w: u32,
    negotiated_h: u32,
    visible_rect: Option<RECT>,
    _mf_guard: MfSessionGuard,
}

// SAFETY: `IMFTransform` y `IMFDXGIDeviceManager` se inicializan bajo MTA (`CoIncrementMTAUsage`)
// con `ID3D11Multithread::SetMultithreadProtected(TRUE)` y solo se invocan mediante `&mut self`.
unsafe impl Send for MfH264Decoder {}

impl MfH264Decoder {
    /// Inicializa el decodificador H.264 hardware de Windows en modo D3D11 zero-copy y baja latencia.
    pub(crate) fn try_new(device: &ID3D11Device, width: u32, height: u32) -> Result<Self> {
        let dec = unsafe { Self::init_inner(device, width, height)? };
        info!(
            "Decodificador H.264 GPU Media Foundation DXVA/D3D11 activo ({}x{})",
            width.max(dec.negotiated_w),
            height.max(dec.negotiated_h)
        );
        Ok(dec)
    }

    unsafe fn init_inner(device: &ID3D11Device, width: u32, height: u32) -> Result<Self> {
        let mta_cookie = CoIncrementMTAUsage().ok();
        if let Err(err) = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) {
            if let Some(cookie) = mta_cookie {
                if !cookie.is_invalid() {
                    let _ = CoDecrementMTAUsage(cookie);
                }
            }
            return Err(anyhow!("MFStartup falló: {err}"));
        }
        let mf_guard = MfSessionGuard {
            mf_started: true,
            mta_cookie,
        };

        let mut reset_token = 0u32;
        let mut mgr_opt: Option<IMFDXGIDeviceManager> = None;
        MFCreateDXGIDeviceManager(&mut reset_token, &mut mgr_opt)
            .context("MFCreateDXGIDeviceManager falló")?;
        let dxgi_manager =
            mgr_opt.ok_or_else(|| anyhow!("MFCreateDXGIDeviceManager devolvió nulo"))?;
        dxgi_manager
            .ResetDevice(device, reset_token)
            .context("IMFDXGIDeviceManager::ResetDevice falló")?;

        let transform = Self::create_h264_decoder_mft()?;

        let attrs = transform
            .GetAttributes()
            .context("MFT decodificador sin IMFAttributes")?;
        let d3d11_aware = attrs.GetUINT32(&MF_SA_D3D11_AWARE).unwrap_or(0);
        if d3d11_aware == 0 {
            return Err(anyhow!(
                "decodificador H.264 MFT no reporta soporte D3D11 (MF_SA_D3D11_AWARE=0)"
            ));
        }

        // Activar baja latencia (0 cuadros de reordenamiento) antes de negociar tipos.
        let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);
        if let Ok(codec_api) = transform.cast::<ICodecAPI>() {
            let low_latency = VARIANT::from(true);
            let _ = codec_api.SetValue(&CODECAPI_AVLowLatencyMode, &low_latency);
        }

        // Enlazar IMFDXGIDeviceManager ANTES de configurar los tipos de entrada/salida.
        transform
            .ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, dxgi_manager.as_raw() as usize)
            .context("MFT_MESSAGE_SET_D3D_MANAGER falló")?;

        // Configurar entrada H.264 Annex-B.
        let in_type = MFCreateMediaType().context("MFCreateMediaType entrada H264 falló")?;
        in_type.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        in_type.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
        if width > 0 && height > 0 {
            in_type.SetUINT64(&MF_MT_FRAME_SIZE, ((width as u64) << 32) | (height as u64))?;
        }
        in_type.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        transform
            .SetInputType(0, &in_type, 0)
            .context("SetInputType MFVideoFormat_H264 falló")?;

        let (negotiated_w, negotiated_h, visible_rect) = Self::select_nv12_output_type(&transform)?;
        let out_provides_samples = Self::query_output_provides_samples(&transform)?;
        if !out_provides_samples {
            return Err(anyhow!(
                "MFT H.264 no provee muestras DXGI propias tras enlazar D3D11"
            ));
        }

        let _ = transform.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0);
        let _ = transform.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0);

        Ok(Self {
            transform,
            dxgi_manager,
            _device: device.clone(),
            out_provides_samples,
            frame_idx: 0,
            negotiated_w,
            negotiated_h,
            visible_rect,
            _mf_guard: mf_guard,
        })
    }

    unsafe fn create_h264_decoder_mft() -> Result<IMFTransform> {
        if let Ok(mft) =
            CoCreateInstance::<_, IMFTransform>(&CLSID_MSH264DecoderMFT, None, CLSCTX_INPROC_SERVER)
        {
            return Ok(mft);
        }

        let input_info = MFT_REGISTER_TYPE_INFO {
            guidMajorType: MFMediaType_Video,
            guidSubtype: MFVideoFormat_H264,
        };
        let mut activates_ptr: *mut Option<IMFActivate> = std::ptr::null_mut();
        let mut count: u32 = 0;
        let flags = (MFT_ENUM_FLAG_SYNCMFT.0
            | MFT_ENUM_FLAG_HARDWARE.0
            | MFT_ENUM_FLAG_SORTANDFILTER.0) as u32;
        MFTEnumEx(
            MFT_CATEGORY_VIDEO_DECODER,
            MFT_ENUM_FLAG(flags as i32),
            Some(&input_info),
            None,
            &mut activates_ptr,
            &mut count,
        )
        .context("MFTEnumEx para decodificador H.264 falló")?;

        let mut activates = Vec::with_capacity(count as usize);
        if !activates_ptr.is_null() {
            for i in 0..(count as usize) {
                if let Some(act) = std::ptr::read(activates_ptr.add(i)) {
                    activates.push(act);
                }
            }
            CoTaskMemFree(Some(activates_ptr.cast::<c_void>()));
        }

        for activate in activates {
            if let Ok(mft) = activate.ActivateObject::<IMFTransform>() {
                if mft
                    .GetAttributes()
                    .and_then(|a| a.GetUINT32(&MF_SA_D3D11_AWARE))
                    .unwrap_or(0)
                    != 0
                {
                    return Ok(mft);
                }
            }
        }
        Err(anyhow!(
            "no se encontró decodificador H.264 MFT compatible con D3D11"
        ))
    }

    unsafe fn select_nv12_output_type(
        transform: &IMFTransform,
    ) -> Result<(u32, u32, Option<RECT>)> {
        let mut selected: Option<IMFMediaType> = None;
        for idx in 0..32u32 {
            let Ok(candidate) = transform.GetOutputAvailableType(0, idx) else {
                break;
            };
            if candidate
                .GetGUID(&MF_MT_SUBTYPE)
                .is_ok_and(|sub| sub == MFVideoFormat_NV12)
            {
                selected = Some(candidate);
                break;
            }
        }
        let nv12_type = selected
            .ok_or_else(|| anyhow!("decodificador H.264 MFT no ofrece salida MFVideoFormat_NV12"))?;
        transform
            .SetOutputType(0, &nv12_type, 0)
            .context("SetOutputType MFVideoFormat_NV12 falló")?;

        let (mut w, mut h) = (0u32, 0u32);
        if let Ok(packed) = nv12_type.GetUINT64(&MF_MT_FRAME_SIZE) {
            w = (packed >> 32) as u32;
            h = (packed & 0xFFFF_FFFF) as u32;
        }
        let visible_rect = Self::read_display_aperture(&nv12_type);
        Ok((w, h, visible_rect))
    }

    unsafe fn read_display_aperture(mt: &IMFMediaType) -> Option<RECT> {
        let mut area = MFVideoArea::default();
        let bytes = std::slice::from_raw_parts_mut(
            (&mut area as *mut MFVideoArea).cast::<u8>(),
            std::mem::size_of::<MFVideoArea>(),
        );
        let mut blob_size = 0u32;
        mt.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, bytes, Some(&mut blob_size))
            .ok()?;
        if blob_size as usize != std::mem::size_of::<MFVideoArea>()
            || area.Area.cx <= 0
            || area.Area.cy <= 0
        {
            return None;
        }
        let left = i32::from(area.OffsetX.value).max(0);
        let top = i32::from(area.OffsetY.value).max(0);
        Some(RECT {
            left,
            top,
            right: left.saturating_add(area.Area.cx),
            bottom: top.saturating_add(area.Area.cy),
        })
    }

    unsafe fn query_output_provides_samples(transform: &IMFTransform) -> Result<bool> {
        let info = transform
            .GetOutputStreamInfo(0)
            .context("GetOutputStreamInfo falló")?;
        let mask = (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0
            | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32;
        Ok((info.dwFlags & mask) != 0)
    }

    unsafe fn create_annexb_sample(&mut self, annexb: &[u8]) -> Result<IMFSample> {
        let len_u32: u32 = annexb
            .len()
            .try_into()
            .map_err(|_| anyhow!("cuadro H.264 demasiado grande para IMFSample"))?;
        let buffer: IMFMediaBuffer =
            MFCreateMemoryBuffer(len_u32).context("MFCreateMemoryBuffer falló")?;
        let mut ptr: *mut u8 = std::ptr::null_mut();
        buffer.Lock(&mut ptr, None, None)?;
        std::ptr::copy_nonoverlapping(annexb.as_ptr(), ptr, annexb.len());
        let _ = buffer.Unlock();
        buffer.SetCurrentLength(len_u32)?;

        let sample = MFCreateSample().context("MFCreateSample falló")?;
        sample.AddBuffer(&buffer)?;
        let pts = (self.frame_idx as i64).saturating_mul(FRAME_DURATION_HNS);
        self.frame_idx = self.frame_idx.saturating_add(1);
        sample.SetSampleTime(pts)?;
        sample.SetSampleDuration(FRAME_DURATION_HNS)?;
        Ok(sample)
    }

    /// Alimenta un cuadro H.264 Annex-B completo en un único `IMFSample`, drena la salida DXVA
    /// manejando `MF_E_TRANSFORM_STREAM_CHANGE` y convierte `NV12 -> BGRA8` en VRAM hacia el
    /// siguiente `SharedDxgiSlot` del `publisher`.
    pub(crate) fn decode_annexb(
        &mut self,
        publisher: &mut GpuFramePublisher,
        annexb: &[u8],
        expected_w: u32,
        expected_h: u32,
    ) -> Result<Option<Arc<SharedDxgiSlot>>> {
        if annexb.is_empty() {
            return Ok(None);
        }
        unsafe {
            let sample = self.create_annexb_sample(annexb)?;
            let mut latest_slot: Option<Arc<SharedDxgiSlot>> = None;

            if let Err(err) = self.transform.ProcessInput(0, &sample, 0) {
                if err.code() == MF_E_NOTACCEPTING {
                    latest_slot = self.drain_outputs(publisher, expected_w, expected_h)?;
                    self.transform
                        .ProcessInput(0, &sample, 0)
                        .context("MFT ProcessInput falló tras drenar salida")?;
                } else {
                    return Err(anyhow!("MFT ProcessInput H.264 falló: {err}"));
                }
            }

            if let Some(slot) = self.drain_outputs(publisher, expected_w, expected_h)? {
                latest_slot = Some(slot);
            }
            Ok(latest_slot)
        }
    }

    unsafe fn drain_outputs(
        &mut self,
        publisher: &mut GpuFramePublisher,
        expected_w: u32,
        expected_h: u32,
    ) -> Result<Option<Arc<SharedDxgiSlot>>> {
        let mut latest_slot: Option<Arc<SharedDxgiSlot>> = None;
        for _ in 0..16 {
            if !self.out_provides_samples {
                return Err(anyhow!("MFT dejó de proveer muestras DXGI"));
            }
            let mut out_buf = MFT_OUTPUT_DATA_BUFFER {
                dwStreamID: 0,
                pSample: ManuallyDrop::new(None),
                dwStatus: 0,
                pEvents: ManuallyDrop::new(None),
            };
            let mut status = 0u32;
            let res =
                self.transform
                    .ProcessOutput(0, std::slice::from_mut(&mut out_buf), &mut status);

            let taken_sample = ManuallyDrop::take(&mut out_buf.pSample);
            let _taken_events = ManuallyDrop::take(&mut out_buf.pEvents);

            match res {
                Ok(()) => {
                    if let Some(out_sample) = taken_sample {
                        let slot =
                            self.extract_and_blit(&out_sample, publisher, expected_w, expected_h)?;
                        latest_slot = Some(slot);
                    }
                }
                Err(err) if err.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => break,
                Err(err) if err.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    let (w, h, rect) = Self::select_nv12_output_type(&self.transform)?;
                    self.negotiated_w = w;
                    self.negotiated_h = h;
                    self.visible_rect = rect;
                    self.out_provides_samples =
                        Self::query_output_provides_samples(&self.transform)?;
                    debug!(
                        "MFT H.264 renegoció salida NV12 ({w}x{h}, aperture={:?})",
                        self.visible_rect
                    );
                }
                Err(err) => return Err(anyhow!("MFT ProcessOutput H.264 falló: {err}")),
            }
        }
        Ok(latest_slot)
    }

    unsafe fn extract_and_blit(
        &self,
        sample: &IMFSample,
        publisher: &mut GpuFramePublisher,
        expected_w: u32,
        expected_h: u32,
    ) -> Result<Arc<SharedDxgiSlot>> {
        let media_buf = sample
            .GetBufferByIndex(0)
            .context("IMFSample sin buffer DXGI en índice 0")?;
        let dxgi_buf: IMFDXGIBuffer = media_buf
            .cast()
            .context("salida MFT H.264 no implementa IMFDXGIBuffer (sin DXVA D3D11)")?;

        let mut raw_tex: *mut c_void = std::ptr::null_mut();
        dxgi_buf
            .GetResource(&ID3D11Texture2D::IID, &mut raw_tex)
            .context("IMFDXGIBuffer::GetResource(ID3D11Texture2D) falló")?;
        if raw_tex.is_null() {
            return Err(anyhow!("IMFDXGIBuffer::GetResource devolvió textura nula"));
        }
        let tex = ID3D11Texture2D::from_raw(raw_tex);
        let subresource_idx = dxgi_buf
            .GetSubresourceIndex()
            .context("IMFDXGIBuffer::GetSubresourceIndex falló")?;

        let mut tex_desc = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut tex_desc);
        let tex_w = tex_desc.Width.max(1);
        let tex_h = tex_desc.Height.max(1);

        let src_rect = if let Some(ap) = self.visible_rect {
            if ap.right > ap.left
                && ap.bottom > ap.top
                && (ap.right as u32) <= tex_w
                && (ap.bottom as u32) <= tex_h
            {
                ap
            } else {
                let rw = if expected_w > 0 { expected_w.min(tex_w) } else { tex_w };
                let rh = if expected_h > 0 { expected_h.min(tex_h) } else { tex_h };
                RECT {
                    left: 0,
                    top: 0,
                    right: rw as i32,
                    bottom: rh as i32,
                }
            }
        } else {
            let rw = if expected_w > 0 {
                expected_w.min(tex_w)
            } else if self.negotiated_w > 0 {
                self.negotiated_w.min(tex_w)
            } else {
                tex_w
            };
            let rh = if expected_h > 0 {
                expected_h.min(tex_h)
            } else if self.negotiated_h > 0 {
                self.negotiated_h.min(tex_h)
            } else {
                tex_h
            };
            RECT {
                left: 0,
                top: 0,
                right: rw as i32,
                bottom: rh as i32,
            }
        };

        let out_w = (src_rect.right - src_rect.left).max(1) as u32;
        let out_h = (src_rect.bottom - src_rect.top).max(1) as u32;
        let _ = &self.dxgi_manager;
        publisher.blit_nv12_to_slot(&tex, subresource_idx, src_rect, out_w, out_h)
    }
}

impl Drop for MfH264Decoder {
    fn drop(&mut self) {
        unsafe {
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self.transform.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, 0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openh264::encoder::{Encoder as OpenH264Encoder, EncoderConfig};
    use openh264::formats::YUVBuffer;

    #[test]
    fn adapter_luid_roundtrip_and_support_probe() {
        let prev = graphics_adapter_luid();
        set_graphics_adapter_luid(0);
        assert_eq!(graphics_adapter_luid(), 0);
        let supported_default = is_gpu_surface_supported();

        // Cambiar a un LUID inexistente debe reevaluar y caer limpiamente al adaptador 0 sin pánico.
        set_graphics_adapter_luid(0x0000_0001_DEAD_BEEFi64);
        assert_eq!(graphics_adapter_luid(), 0x0000_0001_DEAD_BEEFi64);
        let supported_fallback = is_gpu_surface_supported();
        assert_eq!(supported_default, supported_fallback);

        set_graphics_adapter_luid(prev);
    }

    #[test]
    fn gpu_publisher_upload_and_readback_rgba_roundtrip_ping_pong() {
        let Some(mut publisher) = GpuFramePublisher::try_new(0) else {
            // Máquina sin D3D11 hardware (p. ej. CI sin GPU): validar ausencia sin pánico.
            return;
        };

        let w = 16u32;
        let h = 16u32;
        let mut frame_a = Vec::with_capacity((w * h * 4) as usize);
        let mut frame_b = Vec::with_capacity((w * h * 4) as usize);
        for idx in 0..(w * h) {
            frame_a.extend_from_slice(&[220, 40, 15, 255]); // Naranja RGBA
            frame_b.extend_from_slice(&[(idx % 251) as u8, 180, 90, 255]);
        }

        let slot1 = publisher
            .upload_rgba(w, h, &frame_a)
            .expect("upload_rgba slot 1 debe crear SharedDxgiSlot");
        assert!(!slot1.shared_handle().is_null());
        assert_eq!((slot1.width(), slot1.height()), (w, h));

        let read1 = publisher
            .readback_rgba(&slot1)
            .expect("readback_rgba slot 1 debe devolver píxeles");
        assert_eq!(read1, frame_a);

        let slot2 = publisher
            .upload_rgba(w, h, &frame_b)
            .expect("upload_rgba slot 2 debe usar ping-pong");
        assert!(!slot2.shared_handle().is_null());
        assert_ne!(
            slot1.shared_handle(),
            slot2.shared_handle(),
            "ping-pong debe alternar entre dos texturas compartidas distintas"
        );
        let read2 = publisher
            .readback_rgba(&slot2)
            .expect("readback_rgba slot 2 debe devolver píxeles");
        assert_eq!(read2, frame_b);

        // Verificar también readback_rgba_oneshot directo sobre el slot.
        let oneshot = slot1
            .readback_rgba_oneshot()
            .expect("readback_rgba_oneshot debe funcionar");
        assert_eq!(oneshot, frame_a);
    }

    #[test]
    fn mf_h264_decoder_decodes_real_openh264_frame_or_falls_back_cleanly() {
        let Some(mut publisher) = GpuFramePublisher::try_new(0) else {
            return;
        };
        if !publisher.supports_video_processor() {
            return;
        }

        // Generar un cuadro H.264 Annex-B real (160x120, rojo intenso) con OpenH264.
        let w = 160usize;
        let h = 120usize;
        let mut rgb = Vec::with_capacity(w * h * 3);
        for _ in 0..(w * h) {
            rgb.extend_from_slice(&[230u8, 30, 30]);
        }
        let yuv = YUVBuffer::from_rgb_source(openh264::formats::RgbSliceU8::new(&rgb, (w, h)));
        let cfg = EncoderConfig::new();
        let mut enc = OpenH264Encoder::with_api_config(openh264::OpenH264API::from_source(), cfg)
            .expect("OpenH264 encoder");
        let bitstream = enc.encode(&yuv).expect("encode IDR");
        let annexb = bitstream.to_vec();
        assert!(!annexb.is_empty());

        match MfH264Decoder::try_new(publisher.device(), w as u32, h as u32) {
            Ok(mut mf_dec) => {
                // Alimentar hasta 4 cuadros (algunos drivers necesitan 1-2 muestras antes de emitir salida).
                let mut decoded_slot = None;
                for frame_i in 0..4 {
                    let payload = if frame_i == 0 {
                        annexb.clone()
                    } else {
                        enc.encode(&yuv).expect("encode frame").to_vec()
                    };
                    match mf_dec.decode_annexb(&mut publisher, &payload, w as u32, h as u32) {
                        Ok(Some(slot)) => {
                            decoded_slot = Some(slot);
                            break;
                        }
                        Ok(None) => continue,
                        Err(err) => {
                            eprintln!("MfH264Decoder runtime fallback: {err:#}");
                            return;
                        }
                    }
                }
                let slot = decoded_slot.expect("MfH264Decoder debe emitir al menos un cuadro DXGI");
                assert!(!slot.shared_handle().is_null());
                assert_eq!((slot.width(), slot.height()), (w as u32, h as u32));
                let rgba = publisher
                    .readback_rgba(&slot)
                    .expect("readback del cuadro decodificado por MFT");
                assert_eq!(rgba.len(), w * h * 4);
                // Verificar píxel central: rojo dominante tras NV12 -> BGRA8 -> RGBA8.
                let center = ((h / 2) * w + (w / 2)) * 4;
                eprintln!(
                    "MfH264Decoder DXVA GPU OK: {}x{}, center RGBA={:?}",
                    slot.width(),
                    slot.height(),
                    &rgba[center..center + 4]
                );
                assert!(
                    rgba[center] > 180 && rgba[center + 1] < 80 && rgba[center + 2] < 80,
                    "píxel central esperado rojo dominante, obtenido RGBA={:?}",
                    &rgba[center..center + 4]
                );
            }
            Err(err) => {
                eprintln!("MfH264Decoder init fallback: {err:#}");
            }
        }
    }
}
