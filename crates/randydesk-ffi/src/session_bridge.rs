//! Puente de ruta rápida para sesiones remotas: framebuffer RGBA sin JSON, callback C++ con coalescing e entrada directa.

use randydesk_core::actions::{self, PasteNoticeSink};
use randydesk_core::config::{display_address, normalize_address};
use randydesk_core::h264_hw_dec::SharedDxgiSlot;
use randydesk_core::keymap::map_js_mouse_button;
use randydesk_core::session::{parse_codec, SessionCmd};
use randydesk_core::state::AppState;
use randydesk_core::NativeFrameSink;
use randydesk_proto::{InputEvent, StreamSettings, STABLE_TARGET_FPS};
use std::collections::HashMap;
use std::ffi::{c_void, CString};
use std::os::raw::c_char;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

/// Firma C del callback nativo invocado cuando llega un nuevo cuadro RGBA decodificado.
pub type FrameNotifyCallback = extern "C" fn(*const c_char);

/// Ventana de seguridad (ms) para re-notificar si la capa C++ descartó un callback previo (p. ej. textura aún no registrada).
const STALE_COALESCE_MS: u64 = 250;

static FRAME_CALLBACK: Mutex<Option<FrameNotifyCallback>> = Mutex::new(None);
static MONOTONIC_EPOCH: OnceLock<Instant> = OnceLock::new();

fn monotonic_ms() -> u64 {
    MONOTONIC_EPOCH
        .get_or_init(Instant::now)
        .elapsed()
        .as_millis() as u64
}

/// Registra o limpia el callback nativo C++ para notificar disponibilidad de cuadros RGBA.
pub(crate) fn set_frame_callback(cb: Option<FrameNotifyCallback>) {
    if let Ok(mut guard) = FRAME_CALLBACK.lock() {
        *guard = cb;
    }
}

fn current_frame_callback() -> Option<FrameNotifyCallback> {
    FRAME_CALLBACK.lock().ok().and_then(|g| *g)
}

fn invoke_frame_callback(cstr: &CString) {
    if let Some(cb) = current_frame_callback() {
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            cb(cstr.as_ptr());
        }));
    }
}

#[derive(Debug, Clone)]
struct SessionMediaPrefs {
    codec: String,
    quality: u8,
    fps: u8,
    scale_pct: u8,
    audio_volume: f32,
}

struct SessionSlot {
    notify_pending: Arc<AtomicBool>,
    last_notify_ms: Arc<AtomicU64>,
    sid_cstr: Arc<OnceLock<CString>>,
    prefs: SessionMediaPrefs,
}

/// Estado auxiliar por sesión activa para coalescing de video y preferencias incrementales.
pub(crate) struct SessionBridge {
    slots: Mutex<HashMap<String, SessionSlot>>,
}

impl SessionBridge {
    /// Crea un puente de sesiones vacío.
    pub(crate) fn new() -> Self {
        Self {
            slots: Mutex::new(HashMap::new()),
        }
    }

    /// Abre una sesión remota conectando un `NativeFrameSink` con coalescing `O(1)` hacia el callback C++.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn connect_session(
        &self,
        state: &AppState,
        address: String,
        title: Option<String>,
        password: String,
        codec: String,
        quality: u8,
        fps: u8,
    ) -> Result<String, String> {
        let norm = normalize_address(&address);
        if norm.is_empty() {
            return Err("Ingresa un ID de 9 dígitos o una IP local válida.".to_string());
        }
        let clean_title = title
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToOwned::to_owned)
            .unwrap_or_else(|| display_address(&norm));

        let clamped_q = quality.clamp(35, 100);
        let clamped_fps = fps.clamp(5, STABLE_TARGET_FPS);

        let notify_pending = Arc::new(AtomicBool::new(false));
        let last_notify_ms = Arc::new(AtomicU64::new(0));
        let sid_cstr: Arc<OnceLock<CString>> = Arc::new(OnceLock::new());

        let pending_cb = Arc::clone(&notify_pending);
        let last_ms_cb = Arc::clone(&last_notify_ms);
        let sid_cb = Arc::clone(&sid_cstr);

        let sink = Arc::new(NativeFrameSink::new(move |_w, _h, _seq| {
            let now_ms = monotonic_ms();
            let was_pending = pending_cb.swap(true, Ordering::AcqRel);
            let stale = was_pending
                && now_ms.saturating_sub(last_ms_cb.load(Ordering::Acquire)) >= STALE_COALESCE_MS;
            if !was_pending || stale {
                if let (Some(cb), Some(cstr)) = (current_frame_callback(), sid_cb.get()) {
                    last_ms_cb.store(now_ms, Ordering::Release);
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        cb(cstr.as_ptr());
                    }));
                } else {
                    pending_cb.store(false, Ordering::Release);
                }
            }
        }));

        let session_id = actions::open_session(
            state,
            norm,
            clean_title,
            password,
            &codec,
            clamped_q,
            clamped_fps,
            sink,
            false,
        )?;

        if let Ok(cstr) = CString::new(session_id.as_str()) {
            let _ = sid_cstr.set(cstr);
        }

        let slot = SessionSlot {
            notify_pending: Arc::clone(&notify_pending),
            last_notify_ms: Arc::clone(&last_notify_ms),
            sid_cstr: Arc::clone(&sid_cstr),
            prefs: SessionMediaPrefs {
                codec,
                quality: clamped_q,
                fps: clamped_fps,
                scale_pct: 100,
                audio_volume: 1.0,
            },
        };
        if let Ok(mut map) = self.slots.lock() {
            map.insert(session_id.clone(), slot);
        }

        // Si un primer cuadro llegó antes de poblar `sid_cstr`, disparamos una notificación inicial.
        let has_early_frame = state
            .sessions
            .shared_state(&session_id)
            .and_then(|sh| sh.lock().ok().map(|g| g.frame_seq > 0))
            .unwrap_or(false);
        if has_early_frame {
            if let Some(cstr) = sid_cstr.get() {
                if !notify_pending.swap(true, Ordering::AcqRel) {
                    last_notify_ms.store(monotonic_ms(), Ordering::Release);
                    invoke_frame_callback(cstr);
                }
            }
        }

        Ok(session_id)
    }

    /// Cierra una sesión remota y libera su estado auxiliar en el puente.
    pub(crate) fn disconnect_session(&self, state: &AppState, session_id: &str) {
        if let Ok(mut map) = self.slots.lock() {
            map.remove(session_id);
        }
        actions::close_session(state, session_id);
    }

    /// Actualiza parámetros de video de la sesión sin alterar audio ni monitor activo.
    pub(crate) fn set_session_video(
        &self,
        state: &AppState,
        session_id: &str,
        codec: Option<String>,
        quality: Option<u8>,
        fps: Option<u8>,
        scale_pct: Option<u8>,
    ) -> Result<(), String> {
        let tx = state.sessions.cmd_sender(session_id)?;
        let send_stream = codec.is_some() || quality.is_some() || fps.is_some();
        let send_scale = scale_pct.is_some();

        let merged = {
            let mut map = self
                .slots
                .lock()
                .map_err(|_| "Puente de sesiones bloqueado".to_string())?;
            let prefs = map
                .get_mut(session_id)
                .map(|s| &mut s.prefs);
            if let Some(p) = prefs {
                if let Some(c) = codec {
                    p.codec = c;
                }
                if let Some(q) = quality {
                    p.quality = q.clamp(35, 100);
                }
                if let Some(f) = fps {
                    p.fps = f.clamp(5, STABLE_TARGET_FPS);
                }
                if let Some(sc) = scale_pct {
                    p.scale_pct = sc.clamp(50, 100);
                }
                p.clone()
            } else {
                SessionMediaPrefs {
                    codec: codec.unwrap_or_else(|| "h264".to_string()),
                    quality: quality.unwrap_or(72).clamp(35, 100),
                    fps: fps.unwrap_or(STABLE_TARGET_FPS).clamp(5, STABLE_TARGET_FPS),
                    scale_pct: scale_pct.unwrap_or(100).clamp(50, 100),
                    audio_volume: 1.0,
                }
            }
        };

        if send_stream {
            let _ = tx.try_send(SessionCmd::UpdateSettings(StreamSettings {
                codec: parse_codec(&merged.codec),
                jpeg_quality: merged.quality,
                target_fps: merged.fps,
            }));
        }
        if send_scale {
            let _ = tx.try_send(SessionCmd::SetStreamScale(merged.scale_pct));
        }
        Ok(())
    }

    /// Actualiza estado y volumen del audio local y notifica al host sin tocar video ni monitor.
    pub(crate) fn set_session_audio(
        &self,
        state: &AppState,
        session_id: &str,
        enabled: bool,
        volume: Option<f32>,
    ) -> Result<(), String> {
        let tx = state.sessions.cmd_sender(session_id)?;
        let effective_vol = {
            let mut map = self
                .slots
                .lock()
                .map_err(|_| "Puente de sesiones bloqueado".to_string())?;
            if let Some(slot) = map.get_mut(session_id) {
                if let Some(v) = volume {
                    if v.is_finite() {
                        slot.prefs.audio_volume = v;
                    }
                }
                slot.prefs.audio_volume
            } else {
                volume.filter(|v| v.is_finite()).unwrap_or(1.0)
            }
        };

        let vol_pct = if effective_vol <= 1.0 {
            (effective_vol.clamp(0.0, 1.0) * 100.0).round() as u8
        } else {
            effective_vol.clamp(0.0, 100.0).round() as u8
        };
        state
            .sessions
            .set_audio_local(session_id, enabled, vol_pct);
        let _ = tx.try_send(SessionCmd::SetAudioEnabled(enabled));
        Ok(())
    }

    /// Selecciona el monitor remoto activo sin modificar video ni audio.
    pub(crate) fn set_session_monitor(
        &self,
        state: &AppState,
        session_id: &str,
        monitor_index: u8,
    ) -> Result<(), String> {
        let tx = state.sessions.cmd_sender(session_id)?;
        let _ = tx.try_send(SessionCmd::SelectMonitor(monitor_index));
        Ok(())
    }

    /// Limpia todos los slots de sesiones durante `randydesk_shutdown`.
    pub(crate) fn clear_all(&self) {
        if let Ok(mut map) = self.slots.lock() {
            map.clear();
        }
    }

    /// Copia el framebuffer RGBA actual de `session_id` hacia `dst` reiniciando la bandera de coalescing antes de leer.
    ///
    /// # Safety
    /// Los punteros `dst`, `out_width`, `out_height` y `out_seq` deben respetar el contrato C de `randydesk_session_copy_rgba`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn copy_rgba_for_session(
        &self,
        state: &AppState,
        session_id: &str,
        dst: *mut u8,
        dst_cap: usize,
        out_width: *mut u32,
        out_height: *mut u32,
        out_seq: *mut u64,
    ) -> i32 {
        if out_width.is_null() || out_height.is_null() || out_seq.is_null() {
            return -1;
        }
        if dst.is_null() && dst_cap > 0 {
            return -1;
        }

        // Limpiar el coalescing ANTES de leer `shared` evita perder un cuadro que llegue justo después del lock.
        if let Ok(map) = self.slots.lock() {
            if let Some(slot) = map.get(session_id) {
                slot.notify_pending.store(false, Ordering::Release);
                let _ = (&slot.last_notify_ms, &slot.sid_cstr);
            }
        }

        let Some(shared) = state.sessions.shared_state(session_id) else {
            return 0;
        };
        let Ok(guard) = shared.lock() else {
            return -1;
        };
        copy_rgba_bytes(
            &guard.last_frame_rgba,
            guard.last_frame_w,
            guard.last_frame_h,
            guard.frame_seq,
            dst,
            dst_cap,
            out_width,
            out_height,
            out_seq,
        )
    }

    /// Adquiere la última superficie GPU DXGI de `session_id` reiniciando el coalescing antes de leer `shared`.
    ///
    /// # Safety
    /// Todos los punteros de salida deben ser válidos, alineados y no nulos conforme al contrato C de
    /// `randydesk_session_acquire_gpu_surface`.
    #[allow(clippy::too_many_arguments)]
    pub(crate) unsafe fn acquire_gpu_surface_for_session(
        &self,
        state: &AppState,
        session_id: &str,
        out_handle: *mut *mut c_void,
        out_width: *mut u32,
        out_height: *mut u32,
        out_seq: *mut u64,
        out_release_token: *mut *mut c_void,
    ) -> i32 {
        if out_handle.is_null()
            || out_width.is_null()
            || out_height.is_null()
            || out_seq.is_null()
            || out_release_token.is_null()
        {
            return -1;
        }
        *out_handle = std::ptr::null_mut();
        *out_release_token = std::ptr::null_mut();

        // Limpiar coalescing ANTES de leer `shared` evita perder un cuadro que llegue durante el lock.
        if let Ok(map) = self.slots.lock() {
            if let Some(slot) = map.get(session_id) {
                slot.notify_pending.store(false, Ordering::Release);
                let _ = (&slot.last_notify_ms, &slot.sid_cstr);
            }
        }

        let Some(shared) = state.sessions.shared_state(session_id) else {
            return 0;
        };
        let (slot_opt, seq) = {
            let Ok(guard) = shared.lock() else {
                return -1;
            };
            (
                guard.last_gpu_surface.as_ref().map(Arc::clone),
                guard.gpu_surface_seq,
            )
        };

        acquire_gpu_surface_slot(
            slot_opt,
            seq,
            out_handle,
            out_width,
            out_height,
            out_seq,
            out_release_token,
        )
    }
}

/// Rellena los punteros de salida para una superficie GPU DXGI reteniendo un clon `Arc` en `*out_release_token`.
///
/// Retorno: `1` (nueva secuencia, `*out_seq` actualizado), `2` (misma secuencia válida para redibujado),
/// `0` (sin superficie disponible), `-1` (argumentos inválidos).
///
/// # Safety
/// Todos los punteros de salida deben ser no nulos, válidos y alineados; cuando retorna `1` o `2`,
/// el invocador DEBE pasar `*out_release_token` a `release_gpu_surface_token` exactamente una vez.
pub(crate) unsafe fn acquire_gpu_surface_slot(
    slot_opt: Option<Arc<SharedDxgiSlot>>,
    seq: u64,
    out_handle: *mut *mut c_void,
    out_width: *mut u32,
    out_height: *mut u32,
    out_seq: *mut u64,
    out_release_token: *mut *mut c_void,
) -> i32 {
    if out_handle.is_null()
        || out_width.is_null()
        || out_height.is_null()
        || out_seq.is_null()
        || out_release_token.is_null()
    {
        return -1;
    }
    *out_handle = std::ptr::null_mut();
    *out_release_token = std::ptr::null_mut();

    let Some(slot_arc) = slot_opt else {
        return 0;
    };
    let handle = slot_arc.shared_handle();
    let width = slot_arc.width();
    let height = slot_arc.height();
    if seq == 0 || handle.is_null() || width == 0 || height == 0 {
        return 0;
    }

    *out_handle = handle;
    *out_width = width;
    *out_height = height;
    *out_release_token = Arc::into_raw(slot_arc) as *mut c_void;

    if *out_seq == seq {
        2
    } else {
        *out_seq = seq;
        1
    }
}

/// Libera el `Arc<SharedDxgiSlot>` empaquetado previamente mediante `Arc::into_raw`.
///
/// # Safety
/// `release_token` debe ser nulo o provenir de una llamada exitosa (`1` o `2`) a
/// `acquire_gpu_surface_slot` / `randydesk_session_acquire_gpu_surface` y no haberse liberado antes.
pub(crate) unsafe fn release_gpu_surface_token(release_token: *mut c_void) {
    if !release_token.is_null() {
        drop(Arc::from_raw(release_token as *const SharedDxgiSlot));
    }
}

/// Copia un búfer RGBA8 (`width * height * 4` bytes) validando límites, punteros y secuencia `[in,out]`.
///
/// Retorno: `1` si copió un cuadro nuevo, `0` si no hay cuadro o `*out_seq == seq`,
/// `-1` en argumentos inválidos, `-2` si `dst_cap < width * height * 4` (escribiendo `out_width`/`out_height`).
///
/// # Safety
/// Cuando `dst` no es nulo debe tener al menos `dst_cap` bytes escribibles; `out_width`, `out_height` y `out_seq`
/// deben ser punteros alineados y válidos para escritura (y lectura en `out_seq`).
#[allow(clippy::too_many_arguments)]
pub(crate) unsafe fn copy_rgba_bytes(
    src: &[u8],
    width: u32,
    height: u32,
    seq: u64,
    dst: *mut u8,
    dst_cap: usize,
    out_width: *mut u32,
    out_height: *mut u32,
    out_seq: *mut u64,
) -> i32 {
    if out_width.is_null() || out_height.is_null() || out_seq.is_null() {
        return -1;
    }
    if dst.is_null() && dst_cap > 0 {
        return -1;
    }
    if seq == 0 || width == 0 || height == 0 {
        return 0;
    }
    let Some(needed) = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
    else {
        return -1;
    };
    if needed == 0 || src.len() < needed {
        return 0;
    }
    if *out_seq == seq {
        return 0;
    }
    *out_width = width;
    *out_height = height;
    if dst.is_null() || dst_cap < needed {
        return -2;
    }
    std::ptr::copy_nonoverlapping(src.as_ptr(), dst, needed);
    *out_seq = seq;
    1
}

/// Inyecta movimiento de ratón normalizado `[0.0, 1.0]` en la sesión indicada.
pub(crate) fn mouse_move(state: &AppState, session_id: &str, x_norm: f64, y_norm: f64) -> i32 {
    if !x_norm.is_finite() || !y_norm.is_finite() {
        return -1;
    }
    match actions::send_mouse_event(state, session_id, "move", x_norm as f32, y_norm as f32, 0) {
        Ok(()) => 0,
        Err(_) => -1,
    }
}

/// Inyecta botón de ratón (`0=izq, 1=medio, 2=der, 3=extra1, 4=extra2`) sin sobrescribir coordenadas.
pub(crate) fn mouse_button(state: &AppState, session_id: &str, button: u8, pressed: bool) -> i32 {
    let Some(btn) = map_js_mouse_button(button) else {
        return -1;
    };
    match state.sessions.send_input(
        session_id,
        InputEvent::MouseButton {
            button: btn,
            down: pressed,
        },
    ) {
        Ok(()) => 0,
        Err(_) => -1,
    }
}

/// Inyecta rueda del ratón en convención Flutter/DOM (`dy > 0` bajar, `dx > 0` derecha).
pub(crate) fn mouse_wheel(state: &AppState, session_id: &str, dx: f64, dy: f64) -> i32 {
    if !dx.is_finite() || !dy.is_finite() {
        return -1;
    }
    match actions::send_dom_wheel_event(state, session_id, dx as f32, dy as f32) {
        Ok(()) => 0,
        Err(_) => -1,
    }
}

/// Inyecta tecla física/Unicode respetando exclusión de `PrintScreen`/`Win+Shift+S`, `LockStates` y portapapeles bajo demanda.
#[allow(clippy::too_many_arguments)]
pub(crate) fn key_event(
    state: &AppState,
    session_id: &str,
    dom_code: &str,
    key_str: &str,
    pressed: bool,
    _ctrl: bool,
    _alt: bool,
    shift: bool,
    meta: bool,
    notice_sink: PasteNoticeSink,
) -> i32 {
    if dom_code.is_empty() && key_str.is_empty() {
        return 0;
    }
    // Bloquear siempre la captura local de recortes de Windows (`Win+Shift+S`).
    if pressed && meta && shift && dom_code == "KeyS" {
        return 0;
    }
    match actions::send_key_event(
        state,
        session_id,
        dom_code,
        key_str,
        pressed,
        Some(notice_sink),
    ) {
        Ok(()) => 0,
        Err(_) => -1,
    }
}
