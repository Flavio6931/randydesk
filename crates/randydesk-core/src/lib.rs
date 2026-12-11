//! Motor compartido de RandyDesk (independiente del framework de interfaz: Tauri o Iced).
//!
//! Agrupa red QUIC/STUN/Relay E2E, decodificación de video, audio WASAPI, transferencias de archivos,
//! portapapeles privado bajo demanda, hook `WH_KEYBOARD_LL`, chat local/remoto, servicio Windows `SYSTEM`,
//! instalador integrado, control de accesos Cloudflare y actualizador verificado por SHA-256.

pub mod access;
pub mod actions;
pub mod audio;
pub mod config;
pub mod decoder;
pub mod file_transfer;
pub mod h264_hw_dec;
pub mod host_chat;
pub mod host_service;
pub mod installer;
pub mod keymap;
pub mod presence;
pub mod relay_session;
pub mod session;
pub mod single_instance;
pub mod state;
pub mod updater;
pub mod win_hook;

/// Destino agnóstico de UI para cuadros de video decodificados o passthrough H.264.
pub trait FrameSink: Send + Sync + 'static {
    /// Envía un paquete binario crudo (tile RGBA o H.264 Annex-B) a consumidores IPC como Tauri.
    fn send_raw(&self, _packet: Vec<u8>) {}

    /// Devuelve `true` cuando el consumidor requiere paquetes serializados por tile (`Tauri`),
    /// o `false` cuando lee directamente `SharedSessionState::last_frame_rgba` (`Iced`).
    fn wants_raw_packets(&self) -> bool {
        true
    }

    /// Notifica a la UI nativa que el framebuffer compartido fue actualizado con un nuevo `frame_seq`.
    fn on_framebuffer_updated(&self, _width: u32, _height: u32, _frame_seq: u64) {}
}

/// Sink ligero para clientes nativos que leen directamente el framebuffer compartido y solo necesitan señalización.
pub struct NativeFrameSink<F>
where
    F: Fn(u32, u32, u64) + Send + Sync + 'static,
{
    notify: F,
}

impl<F> NativeFrameSink<F>
where
    F: Fn(u32, u32, u64) + Send + Sync + 'static,
{
    /// Crea un sink nativo que omite el empaquetado binario por tile y solo dispara `notify`.
    pub fn new(notify: F) -> Self {
        Self { notify }
    }
}

impl<F> FrameSink for NativeFrameSink<F>
where
    F: Fn(u32, u32, u64) + Send + Sync + 'static,
{
    fn wants_raw_packets(&self) -> bool {
        false
    }

    fn on_framebuffer_updated(&self, width: u32, height: u32, frame_seq: u64) {
        (self.notify)(width, height, frame_seq);
    }
}
