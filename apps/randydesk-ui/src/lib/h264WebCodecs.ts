/**
 * Decodificador H.264 acelerado por GPU mediante WebCodecs (`VideoDecoder`)
 * para paquetes binarios Annex-B transmitidos por el canal `on_frame` de Tauri v2.
 */

/** Marcador mágico (u32 LE en offset 8) que distingue un paquete H.264 Annex-B de un parche RGBA. */
export const H264_ANNEXB_MAGIC = 0xfffffffe;

const DEFAULT_AVC_CODEC = 'avc1.42E01F';
const MAX_DECODE_QUEUE_FOR_DELTA = 3;

/** Comprueba si el WebView/navegador actual expone la API WebCodecs necesaria para H.264. */
export function isWebCodecsH264Supported(): boolean {
  return (
    typeof VideoDecoder !== 'undefined' &&
    typeof EncodedVideoChunk !== 'undefined'
  );
}

/**
 * Busca el primer NAL SPS (tipo 7) en un flujo H.264 Annex-B y construye la cadena
 * `avc1.PPCCLL` (profile_idc, constraint_set_flags, level_idc). Devuelve `'avc1.42E01F'` si no hay SPS.
 */
export function extractAvcCodecFromAnnexB(data: Uint8Array): string {
  const len = data.length;
  let i = 0;

  while (i + 4 < len) {
    let startCodeLen = 0;
    if (data[i] === 0 && data[i + 1] === 0) {
      if (data[i + 2] === 1) {
        startCodeLen = 3;
      } else if (data[i + 2] === 0 && data[i + 3] === 1) {
        startCodeLen = 4;
      }
    }

    if (startCodeLen > 0) {
      const nalStart = i + startCodeLen;
      if (nalStart + 3 < len) {
        const nalType = data[nalStart] & 0x1f;
        if (nalType === 7) {
          const pp = data[nalStart + 1].toString(16).toUpperCase().padStart(2, '0');
          const cc = data[nalStart + 2].toString(16).toUpperCase().padStart(2, '0');
          const ll = data[nalStart + 3].toString(16).toUpperCase().padStart(2, '0');
          return `avc1.${pp}${cc}${ll}`;
        }
      }
      i = nalStart;
    } else {
      i += 1;
    }
  }

  return DEFAULT_AVC_CODEC;
}

/**
 * Reproductor H.264 por hardware sobre `<canvas>` usando WebCodecs.
 * Garantiza cierre determinista de cada `VideoFrame` en `finally` y fallback único ante errores.
 */
export class H264WebCodecsPlayer {
  private readonly canvas: HTMLCanvasElement;
  private readonly onFallback: (reason: string) => void;
  private ctx: CanvasRenderingContext2D | null = null;
  private decoder: VideoDecoder | null = null;
  private configuredCodec: string | null = null;
  private waitingForKeyframe = true;
  private fallbackTriggered = false;
  private disposed = false;

  constructor(canvas: HTMLCanvasElement, onFallback: (reason: string) => void) {
    this.canvas = canvas;
    this.onFallback = onFallback;
  }

  /** Decodifica un frame H.264 Annex-B y lo dibuja en el canvas asociado. */
  public decode(annexB: Uint8Array, isKeyframe: boolean, timestampUs: number): void {
    if (this.disposed || this.fallbackTriggered || annexB.byteLength === 0) {
      return;
    }

    if (this.waitingForKeyframe) {
      if (!isKeyframe) {
        return;
      }
      const codec = extractAvcCodecFromAnnexB(annexB);
      if (!this.ensureConfigured(codec)) {
        return;
      }
      this.waitingForKeyframe = false;
    } else if (isKeyframe) {
      const nextCodec = extractAvcCodecFromAnnexB(annexB);
      if (
        nextCodec !== DEFAULT_AVC_CODEC &&
        this.configuredCodec !== nextCodec &&
        !this.ensureConfigured(nextCodec)
      ) {
        return;
      }
    }

    if (!this.decoder || this.decoder.state !== 'configured') {
      return;
    }

    // Descarta deltas si la cola supera el umbral para preservar latencia ultra baja.
    if (!isKeyframe && this.decoder.decodeQueueSize > MAX_DECODE_QUEUE_FOR_DELTA) {
      return;
    }

    try {
      const chunk = new EncodedVideoChunk({
        type: isKeyframe ? 'key' : 'delta',
        timestamp: timestampUs,
        data: annexB,
      });
      this.decoder.decode(chunk);
    } catch (err) {
      this.triggerFallback(
        err instanceof Error ? err.message : 'Error al enviar chunk H.264 a WebCodecs'
      );
    }
  }

  /** Cierra el `VideoDecoder` y libera referencias internas de manera determinista. */
  public dispose(): void {
    if (this.disposed) return;
    this.disposed = true;
    this.waitingForKeyframe = true;
    this.configuredCodec = null;
    this.ctx = null;

    if (this.decoder) {
      const dec = this.decoder;
      this.decoder = null;
      try {
        if (dec.state !== 'closed') {
          dec.close();
        }
      } catch {
        // Ignorar cierre redundante si WebCodecs ya finalizó el decodificador.
      }
    }
  }

  private ensureConfigured(codec: string): boolean {
    if (this.disposed || this.fallbackTriggered) return false;

    try {
      if (!this.decoder || this.decoder.state === 'closed') {
        this.decoder = new VideoDecoder({
          output: (frame) => this.handleOutputFrame(frame),
          error: (err) => {
            this.triggerFallback(
              err instanceof Error ? err.message : 'Error interno de VideoDecoder'
            );
          },
        });
      }

      this.decoder.configure({
        codec,
        hardwareAcceleration: 'prefer-hardware',
        optimizeForLatency: true,
      });
      this.configuredCodec = codec;
      return true;
    } catch (err) {
      this.triggerFallback(
        err instanceof Error ? err.message : 'No se pudo configurar VideoDecoder H.264'
      );
      return false;
    }
  }

  private handleOutputFrame(frame: VideoFrame): void {
    try {
      if (this.disposed) return;
      const targetW = frame.displayWidth || frame.codedWidth;
      const targetH = frame.displayHeight || frame.codedHeight;
      if (targetW <= 0 || targetH <= 0) return;

      if (this.canvas.width !== targetW || this.canvas.height !== targetH) {
        this.canvas.width = targetW;
        this.canvas.height = targetH;
      }

      const ctx = this.ctx ?? this.canvas.getContext('2d');
      if (!ctx) return;
      this.ctx = ctx;
      ctx.drawImage(frame, 0, 0, this.canvas.width, this.canvas.height);
    } finally {
      frame.close();
    }
  }

  private triggerFallback(reason: string): void {
    if (this.fallbackTriggered || this.disposed) return;
    this.fallbackTriggered = true;
    this.dispose();
    this.onFallback(reason);
  }
}
