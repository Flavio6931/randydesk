//! Framing binario asíncrono con prefijo de longitud de 32 bits y cota máxima anti-OOM.

use crate::MAX_FRAME_BYTES;
use serde::{de::DeserializeOwned, Serialize};
use thiserror::Error;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Errores posibles durante lectura o escritura de mensajes en el stream.
#[derive(Debug, Error)]
pub enum FramingError {
    /// Fallo de entrada/salida en el stream subyacente.
    #[error("error de E/S en stream: {0}")]
    Io(#[from] std::io::Error),
    /// Error de serialización o deserialización binaria.
    #[error("error de codificación bincode: {0}")]
    Codec(#[from] bincode::Error),
    /// El frame supera el límite máximo permitido por seguridad.
    #[error("mensaje excede el límite máximo ({size} bytes > {MAX_FRAME_BYTES} bytes)")]
    FrameTooLarge { size: usize },
}

/// Serializa y escribe un mensaje precedido por su longitud `u32` en little-endian en una única asignación contigua.
pub async fn write_msg<W, T>(writer: &mut W, msg: &T) -> Result<(), FramingError>
where
    W: AsyncWrite + Unpin,
    T: Serialize,
{
    let raw_size = bincode::serialized_size(msg)?;
    let size = usize::try_from(raw_size).unwrap_or(usize::MAX);
    if size > MAX_FRAME_BYTES {
        return Err(FramingError::FrameTooLarge { size });
    }
    let mut buf = Vec::with_capacity(4 + size);
    buf.extend_from_slice(&(size as u32).to_le_bytes());
    bincode::serialize_into(&mut buf, msg)?;
    writer.write_all(&buf).await?;
    Ok(())
}

/// Lee un mensaje con prefijo de longitud `u32` little-endian validando `MAX_FRAME_BYTES`.
///
/// Nota: esta función libre **no** es cancel-safe dentro de `tokio::select!`.
/// Para bucles con `tokio::select!`, usa [`FramedReader`].
pub async fn read_msg<R, T>(reader: &mut R) -> Result<T, FramingError>
where
    R: AsyncRead + Unpin,
    T: DeserializeOwned,
{
    let mut len_buf = [0u8; 4];
    reader.read_exact(&mut len_buf).await?;
    let size = u32::from_le_bytes(len_buf) as usize;
    if size > MAX_FRAME_BYTES {
        return Err(FramingError::FrameTooLarge { size });
    }
    let mut buf = vec![0u8; size];
    reader.read_exact(&mut buf).await?;
    let msg = bincode::deserialize(&buf)?;
    Ok(msg)
}

/// Lector binario cancel-safe con prefijo `u32` little-endian para uso seguro en `tokio::select!`.
///
/// Preserva los bytes ya consumidos de la cabecera y del payload cuando otra rama de `select!`
/// cancela el future en curso, evitando desincronizar el stream bajo alta concurrencia.
pub struct FramedReader<R> {
    reader: R,
    len_buf: [u8; 4],
    len_read: usize,
    payload: Vec<u8>,
    payload_read: usize,
    expected_len: Option<usize>,
}

impl<R: AsyncRead + Unpin> FramedReader<R> {
    /// Envuelve un stream `AsyncRead` en un lector cancel-safe reutilizando el buffer interno.
    pub fn new(reader: R) -> Self {
        Self {
            reader,
            len_buf: [0u8; 4],
            len_read: 0,
            payload: Vec::new(),
            payload_read: 0,
            expected_len: None,
        }
    }

    /// Lee un mensaje completo manteniendo el progreso parcial si el future es cancelado.
    pub async fn read_msg<T: DeserializeOwned>(&mut self) -> Result<T, FramingError> {
        loop {
            if let Some(size) = self.expected_len {
                while self.payload_read < size {
                    let n = self
                        .reader
                        .read(&mut self.payload[self.payload_read..size])
                        .await?;
                    if n == 0 {
                        return Err(FramingError::Io(std::io::Error::new(
                            std::io::ErrorKind::UnexpectedEof,
                            "fin de stream inesperado leyendo payload de mensaje",
                        )));
                    }
                    self.payload_read += n;
                }
                let decoded = bincode::deserialize(&self.payload[..size]);
                self.len_read = 0;
                self.payload_read = 0;
                self.expected_len = None;
                if self.payload.capacity() > 8 * 1024 * 1024 {
                    self.payload.clear();
                    self.payload.shrink_to(2 * 1024 * 1024);
                }
                return Ok(decoded?);
            }

            while self.len_read < 4 {
                let n = self
                    .reader
                    .read(&mut self.len_buf[self.len_read..4])
                    .await?;
                if n == 0 {
                    return Err(FramingError::Io(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "fin de stream inesperado leyendo longitud de mensaje",
                    )));
                }
                self.len_read += n;
            }

            let size = u32::from_le_bytes(self.len_buf) as usize;
            if size > MAX_FRAME_BYTES {
                self.len_read = 0;
                return Err(FramingError::FrameTooLarge { size });
            }
            if self.payload.len() < size {
                self.payload.resize(size, 0);
            }
            self.payload_read = 0;
            self.expected_len = Some(size);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ClientMsg, CodecKind, EncodedTile, HostMsg, PROTOCOL_VERSION};
    use tokio::io::duplex;

    #[tokio::test]
    async fn framing_roundtrip_async() {
        let (mut tx, mut rx) = duplex(4096);
        let original = ClientMsg::Hello {
            version: PROTOCOL_VERSION,
        };
        write_msg(&mut tx, &original).await.expect("write_msg");
        let parsed: ClientMsg = read_msg(&mut rx).await.expect("read_msg");
        assert_eq!(original, parsed);
    }

    #[tokio::test]
    async fn framing_rejects_oversized_frame() {
        let (mut tx, mut rx) = duplex(64);
        let invalid_len = (MAX_FRAME_BYTES as u32) + 1;
        tx.write_all(&invalid_len.to_le_bytes())
            .await
            .expect("write length");
        let err = read_msg::<_, ClientMsg>(&mut rx)
            .await
            .expect_err("debe rechazar tamaño excesivo");
        assert!(matches!(err, FramingError::FrameTooLarge { .. }));
    }

    #[tokio::test]
    async fn framed_reader_is_cancel_safe_under_heavy_select_preemption() {
        let (mut tx, rx) = duplex(256);
        let mut reader = FramedReader::new(rx);

        let expected: Vec<HostMsg> = (0u64..8)
            .map(|id| HostMsg::VideoFrame {
                frame_id: id,
                width: 1920,
                height: 1080,
                full_refresh: id == 0,
                tiles: vec![EncodedTile {
                    x: (id as u32) * 128,
                    y: 0,
                    width: 128,
                    height: 128,
                    codec: CodecKind::Lz4Rgba,
                    data: vec![(id as u8).wrapping_mul(37).wrapping_add(11); 48 * 1024],
                }],
            })
            .collect();

        let to_send = expected.clone();
        let writer_task = tokio::spawn(async move {
            for msg in to_send {
                let raw = bincode::serialize(&msg).expect("serialize");
                let mut framed = Vec::with_capacity(4 + raw.len());
                framed.extend_from_slice(&(raw.len() as u32).to_le_bytes());
                framed.extend_from_slice(&raw);
                // Escribe en trozos pequeños (incluyendo corte de cabecera de 4 bytes) simulando paquetes QUIC.
                for chunk in framed.chunks(37) {
                    tx.write_all(chunk).await.expect("write chunk");
                    tokio::task::yield_now().await;
                }
            }
        });

        let (preempt_tx, mut preempt_rx) = tokio::sync::mpsc::channel::<()>(64);
        let preempt_task = tokio::spawn(async move {
            for _ in 0..400 {
                if preempt_tx.send(()).await.is_err() {
                    break;
                }
                tokio::task::yield_now().await;
            }
        });

        let mut received = Vec::with_capacity(expected.len());
        let mut cancellations = 0usize;
        while received.len() < expected.len() {
            tokio::select! {
                biased;
                Some(()) = preempt_rx.recv() => {
                    cancellations += 1;
                }
                msg = reader.read_msg::<HostMsg>() => {
                    received.push(msg.expect("FramedReader debe sobrevivir cancelaciones de select!"));
                }
            }
        }

        writer_task.await.expect("writer");
        preempt_task.abort();
        assert!(cancellations > 0, "debió ocurrir al menos una cancelación durante las lecturas");
        assert_eq!(received, expected);
    }

    #[tokio::test]
    async fn framed_reader_rejects_oversized_frame() {
        let (mut tx, rx) = duplex(64);
        let mut reader = FramedReader::new(rx);
        let invalid_len = (MAX_FRAME_BYTES as u32) + 1;
        tx.write_all(&invalid_len.to_le_bytes())
            .await
            .expect("write length");
        let err = reader
            .read_msg::<ClientMsg>()
            .await
            .expect_err("FramedReader debe rechazar tamaño excesivo");
        assert!(matches!(err, FramingError::FrameTooLarge { .. }));
    }
}
