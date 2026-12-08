//! Control de cadencia de 30 FPS sin deriva (`FramePacer`), temporizador multimedia Windows (1 ms)
//! y controlador adaptativo de bitrate (`VideoQoS` ABR inspirado en `video_qos.rs` de RustDesk).

use randydesk_proto::STABLE_TARGET_FPS;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// FPS mínimo permitido ante congestión severa sostenida.
pub const MIN_FPS: u8 = 12;
/// Tope estable universal de FPS en cualquier ajuste o códec.
pub const MAX_FPS: u8 = STABLE_TARGET_FPS;

const MIN_BITRATE_RATIO: f32 = 0.25;
const MAX_BITRATE_RATIO: f32 = 1.0;
const RATIO_STEP_DOWN: f32 = 0.72;
const RATIO_STEP_UP: f32 = 0.08;
const QOS_EVAL_INTERVAL: Duration = Duration::from_secs(2);
const CONGESTION_SEND_MS: u64 = 45;
const SEVERE_SEND_MS: u64 = 110;
const CLEAR_SEND_MS: u64 = 22;

#[cfg(windows)]
#[link(name = "winmm")]
extern "system" {
    fn timeBeginPeriod(u_period: u32) -> u32;
    fn timeEndPeriod(u_period: u32) -> u32;
}

/// Guardia RAII que eleva la precisión del reloj de espera de Windows a `1 ms` durante la sesión
/// para evitar el redondeo por defecto de `15.6 ms` que degrada 30 FPS a ~22 FPS.
pub(crate) struct WinTimerResolutionGuard {
    active: bool,
}

impl WinTimerResolutionGuard {
    /// Solicita resolución de temporizador de `1 ms` al sistema operativo.
    pub(crate) fn acquire_1ms() -> Self {
        #[cfg(windows)]
        let active = unsafe { timeBeginPeriod(1) == 0 };
        #[cfg(not(windows))]
        let active = false;
        Self { active }
    }
}

impl Drop for WinTimerResolutionGuard {
    fn drop(&mut self) {
        #[cfg(windows)]
        if self.active {
            unsafe {
                let _ = timeEndPeriod(1);
            }
        }
    }
}

/// Convierte una tasa de FPS a su intervalo exacto en microsegundos (`spf = 1 / fps`).
pub fn spf_for_fps(fps: u8) -> Duration {
    let clamped = fps.clamp(5, MAX_FPS) as u64;
    Duration::from_micros(1_000_000 / clamped)
}

/// Temporizador de cadencia sin deriva acumulada (`next_frame_at += spf`).
///
/// Re-ancla el reloj automáticamente si una pausa o cuadro lento supera el intervalo,
/// evitando ráfagas artificiales al reanudar la actividad.
pub(crate) struct FramePacer {
    next_frame_at: Instant,
}

impl FramePacer {
    /// Crea un pacer anclado en `now`.
    pub(crate) fn new(now: Instant) -> Self {
        Self { next_frame_at: now }
    }

    /// Calcula el tiempo exacto a dormir para sostener `fps` estables sin deriva.
    pub(crate) fn next_sleep_at(&mut self, now: Instant, fps: u8) -> Option<Duration> {
        let spf = spf_for_fps(fps);
        self.next_frame_at += spf;
        if now >= self.next_frame_at {
            // Re-ancla para no acumular deuda ni lanzar ráfagas tras pantallas estáticas.
            self.next_frame_at = now;
            None
        } else {
            let remaining = self.next_frame_at.saturating_duration_since(now);
            Some(remaining.min(spf))
        }
    }
}

struct QosInner {
    ratio: f32,
    effective_fps: u8,
    send_count: u32,
    send_total_ms: u64,
    backpressure_hits: u32,
    last_eval: Instant,
}

/// Controlador `VideoQoS` compartido entre el hilo de captura y el escritor de red (QUIC/Relay).
///
/// Prioriza reducir el bitrate (`ratio` `1.0 → 0.25`) manteniendo `30 FPS` y resolución `100%`
/// nativa; solo recorta FPS temporalmente si la congestión persiste al bitrate mínimo.
pub(crate) struct VideoQoS {
    inner: Mutex<QosInner>,
}

impl VideoQoS {
    /// Inicializa QoS a calidad máxima (`ratio = 1.0`) y `30 FPS`.
    pub(crate) fn new() -> Self {
        Self::new_at(Instant::now())
    }

    pub(crate) fn new_at(now: Instant) -> Self {
        Self {
            inner: Mutex::new(QosInner {
                ratio: MAX_BITRATE_RATIO,
                effective_fps: MAX_FPS,
                send_count: 0,
                send_total_ms: 0,
                backpressure_hits: 0,
                last_eval: now,
            }),
        }
    }

    /// Registra el tiempo real que tardó la red en aceptar un cuadro de video.
    pub(crate) fn record_send_duration(&self, elapsed: Duration) {
        if let Ok(mut g) = self.inner.lock() {
            g.send_count = g.send_count.saturating_add(1);
            g.send_total_ms = g.send_total_ms.saturating_add(elapsed.as_millis() as u64);
        }
    }

    /// Registra que la captura encontró un cuadro previo aún pendiente en la red.
    pub(crate) fn record_backpressure(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.backpressure_hits = g.backpressure_hits.saturating_add(1);
        }
    }

    /// Evalúa la ventana QoS y devuelve `(fps_efectivo, bitrate_ratio)` acotado a `requested_fps`.
    pub(crate) fn evaluate(&self, requested_fps: u8) -> (u8, f32) {
        self.evaluate_at(Instant::now(), requested_fps)
    }

    pub(crate) fn evaluate_at(&self, now: Instant, requested_fps: u8) -> (u8, f32) {
        let cap_fps = requested_fps.clamp(5, MAX_FPS);
        let Ok(mut g) = self.inner.lock() else {
            return (cap_fps, MAX_BITRATE_RATIO);
        };

        if now.duration_since(g.last_eval) >= QOS_EVAL_INTERVAL {
            let avg_send_ms = if g.send_count > 0 {
                g.send_total_ms / (g.send_count as u64)
            } else {
                0
            };
            let congested = avg_send_ms >= CONGESTION_SEND_MS || g.backpressure_hits >= 3;
            let severe = avg_send_ms >= SEVERE_SEND_MS || g.backpressure_hits >= 10;

            if congested {
                // Política RustDesk: primero baja bitrate para sostener los 30 FPS estables.
                g.ratio = (g.ratio * RATIO_STEP_DOWN).max(MIN_BITRATE_RATIO);
                if severe && g.ratio <= MIN_BITRATE_RATIO + 0.05 {
                    g.effective_fps = g.effective_fps.saturating_sub(5).max(MIN_FPS);
                }
            } else if g.send_count > 0 && avg_send_ms <= CLEAR_SEND_MS && g.backpressure_hits == 0 {
                // Red despejada: recupera FPS a 30 primero, luego sube suavemente el bitrate.
                if g.effective_fps < cap_fps {
                    g.effective_fps = g.effective_fps.saturating_add(5).min(cap_fps);
                } else {
                    g.ratio = (g.ratio + RATIO_STEP_UP).min(MAX_BITRATE_RATIO);
                }
            }

            g.send_count = 0;
            g.send_total_ms = 0;
            g.backpressure_hits = 0;
            g.last_eval = now;
        }

        let out_fps = g.effective_fps.min(cap_fps).max(5);
        (out_fps, g.ratio)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spf_for_fps_clamps_to_stable_30_fps() {
        assert_eq!(spf_for_fps(30), Duration::from_micros(33_333));
        assert_eq!(spf_for_fps(60), Duration::from_micros(33_333));
        assert_eq!(spf_for_fps(120), Duration::from_micros(33_333));
        assert_eq!(spf_for_fps(15), Duration::from_micros(66_666));
    }

    #[test]
    fn frame_pacer_maintains_exact_30_fps_cadence_and_reanchors_after_stall() {
        let t0 = Instant::now();
        let mut pacer = FramePacer::new(t0);

        // Trabajo de 10 ms dentro de un presupuesto de 33.333 ms -> duerme 23.333 ms
        let sleep1 = pacer
            .next_sleep_at(t0 + Duration::from_millis(10), 30)
            .expect("debe dormir remanente");
        assert_eq!(sleep1, Duration::from_micros(23_333));

        // Pausa larga de 500 ms -> no acumula deuda, re-ancla limpiamente
        let stall_at = t0 + Duration::from_millis(500);
        assert!(pacer.next_sleep_at(stall_at, 30).is_none());

        // Siguiente ciclo tras re-anclaje respeta exactamente 33.333 ms
        let sleep2 = pacer
            .next_sleep_at(stall_at + Duration::from_millis(5), 30)
            .expect("debe retomar cadencia exacta");
        assert_eq!(sleep2, Duration::from_micros(28_333));
    }

    #[test]
    fn video_qos_reduces_bitrate_before_fps_and_recovers_on_clear_network() {
        let t0 = Instant::now();
        let qos = VideoQoS::new_at(t0);

        // Congestión moderada (60 ms/frame): baja bitrate pero mantiene 30 FPS estables
        for _ in 0..10 {
            qos.record_send_duration(Duration::from_millis(60));
        }
        let (fps1, ratio1) = qos.evaluate_at(t0 + Duration::from_secs(2), 30);
        assert_eq!(fps1, 30, "debe sostener 30 FPS antes de recortar tasa");
        assert!((MIN_BITRATE_RATIO..0.8).contains(&ratio1));

        // Congestión severa repetida hasta piso de bitrate -> entonces recorta FPS suavemente
        let mut t = t0 + Duration::from_secs(2);
        let mut last_fps = fps1;
        let mut last_ratio = ratio1;
        for _ in 0..5 {
            t += Duration::from_secs(2);
            for _ in 0..10 {
                qos.record_send_duration(Duration::from_millis(140));
            }
            let (f, r) = qos.evaluate_at(t, 30);
            last_fps = f;
            last_ratio = r;
        }
        assert!((last_ratio - MIN_BITRATE_RATIO).abs() < 0.01);
        assert!((MIN_FPS..30).contains(&last_fps));

        // Red despejada (8 ms/frame, sin backpressure): recupera 30 FPS primero y luego bitrate
        for _ in 0..12 {
            t += Duration::from_secs(2);
            for _ in 0..10 {
                qos.record_send_duration(Duration::from_millis(8));
            }
            let (f, r) = qos.evaluate_at(t, 30);
            last_fps = f;
            last_ratio = r;
        }
        assert_eq!(last_fps, 30);
        assert!(last_ratio > 0.7);
    }
}
