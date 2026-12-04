import React, { useCallback, useEffect, useRef, useState } from 'react';
import {
  ChevronDown,
  ChevronUp,
  Monitor,
  Sliders,
  Volume2,
  VolumeX,
  Zap,
  FolderOpen,
  Maximize2,
  Minimize2,
  PhoneOff,
  Lock,
  Eye,
  EyeOff,
  RefreshCw,
  Wifi,
  AlertCircle,
  KeyRound,
  ClipboardCopy,
  ClipboardPaste,
  Terminal,
  ShieldAlert,
  LayoutGrid,
  Keyboard,
  Scan,
} from 'lucide-react';
import type {
  CodecKind,
  SessionState,
  SessionTabItem,
  SpecialAction,
  ToastKind,
} from '../types/randydesk';
import {
  getSessionState,
  sendKeyEvent,
  sendMouseEvent,
  sendSpecialAction,
  sendWheelEvent,
  setH264Passthrough,
  setKeyboardCapture,
  updateSessionSettings,
  windowApi,
  type FramePacket,
} from '../lib/tauri';
import { codecLabel, extractErrorMessage } from '../lib/format';
import {
  H264_ANNEXB_MAGIC,
  H264WebCodecsPlayer,
  isWebCodecsH264Supported,
} from '../lib/h264WebCodecs';
import { FileManagerDrawer } from '../components/FileManagerDrawer';

interface SessionViewProps {
  session: SessionTabItem;
  visible: boolean;
  registerFrameHandler: (
    sessionId: string,
    handler: (packet: FramePacket) => void
  ) => () => void;
  onSessionStateSync: (sessionId: string, state: SessionState) => void;
  onDisconnect: (sessionId: string) => void;
  onReconnectWithPassword: (session: SessionTabItem, password: string) => void;
  onToast: (kind: ToastKind, message: string) => void;
}

/** Vista de sesión remota con canvas GPU/RGBA, reenvío de entrada, barra flotante 2.0 y gestor de archivos. */
export const SessionView: React.FC<SessionViewProps> = ({
  session,
  visible,
  registerFrameHandler,
  onSessionStateSync,
  onDisconnect,
  onReconnectWithPassword,
  onToast,
}) => {
  const canvasRef = useRef<HTMLCanvasElement | null>(null);
  const canvasWrapRef = useRef<HTMLDivElement | null>(null);
  const stageRef = useRef<HTMLDivElement | null>(null);
  const lastMoveSentRef = useRef<number>(0);
  const h264PlayerRef = useRef<H264WebCodecsPlayer | null>(null);
  const gpuActiveRef = useRef<boolean>(false);
  const gpuFailedRef = useRef<boolean>(false);
  const onToastRef = useRef(onToast);
  onToastRef.current = onToast;

  // Tamaño disponible del área de visualización para escalar el canvas de forma adaptativa y exacta
  const [stageBox, setStageBox] = useState<{ w: number; h: number }>({ w: 0, h: 0 });

  const [state, setState] = useState<SessionState>({
    status: session.status,
    host_name: session.title,
    error: null,
    transport: session.transport || 'Conectando',
    rtt_ms: session.rttMs,
    fps: 0,
    width: 0,
    height: 0,
    monitors: [],
    active_monitor: 0,
    cursor: 'default',
  });

  // Barra flotante 2.0 y modos de sesión
  const [barExpanded, setBarExpanded] = useState(true);
  const [activePopover, setActivePopover] = useState<'none' | 'quality' | 'actions' | 'monitors'>(
    'none'
  );
  const [fileDrawerOpen, setFileDrawerOpen] = useState(false);
  const [fullscreen, setFullscreen] = useState(false);
  const [gpuActive, setGpuActive] = useState(false);
  const [zoomMode, setZoomMode] = useState<'fit' | 'native'>('fit');
  const [viewOnly, setViewOnly] = useState(false);
  const [captureSystemKeys, setCaptureSystemKeys] = useState(true);
  // Calidad nativa (escala 100%) por defecto; calidad adaptativa queda opcional para redes muy lentas
  const [autoQuality, setAutoQuality] = useState(false);
  const [autoQualityDegraded, setAutoQualityDegraded] = useState(false);

  // Ajustes en vivo de transmisión
  const [codec, setCodec] = useState<CodecKind>(session.codec);
  const [quality, setQuality] = useState<number>(session.quality);
  const [fps, setFps] = useState<number>(session.fps);
  const [scalePct, setScalePct] = useState<number>(100);
  const [audioEnabled, setAudioEnabled] = useState<boolean>(true);
  const [audioVolume, setAudioVolume] = useState<number>(85);

  // Referencias para calidad adaptativa automática sin reiniciar intervalos
  const userBaseConfigRef = useRef({ quality: session.quality, scalePct: 100 });
  const adaptiveStateRef = useRef({ degraded: false, goodCycles: 0 });
  const latestMetricsRef = useRef({
    status: state.status,
    rttMs: state.rtt_ms,
    fps: state.fps,
    targetFps: fps,
    codec,
  });
  latestMetricsRef.current = {
    status: state.status,
    rttMs: state.rtt_ms,
    fps: state.fps,
    targetFps: fps,
    codec,
  };

  // Reautenticación inline si auth_required
  const [authPin, setAuthPin] = useState('');
  const [showAuthPin, setShowAuthPin] = useState(false);

  // Registro del decodificador binario directo al canvas (H.264 Annex-B GPU o parche RGBA)
  useEffect(() => {
    gpuFailedRef.current = false;
    gpuActiveRef.current = false;
    setGpuActive(false);

    const unregister = registerFrameHandler(session.sessionId, (packet) => {
      const canvas = canvasRef.current;
      if (!canvas) return;

      let bytes: Uint8Array;
      if (packet instanceof ArrayBuffer) {
        bytes = new Uint8Array(packet);
      } else if (packet instanceof Uint8Array) {
        bytes = packet;
      } else if (Array.isArray(packet)) {
        bytes = new Uint8Array(packet);
      } else {
        return;
      }

      if (bytes.byteLength < 24) return;
      const dv = new DataView(bytes.buffer, bytes.byteOffset, 24);
      const frameW = dv.getUint32(0, true);
      const frameH = dv.getUint32(4, true);
      const field2 = dv.getUint32(8, true);
      const field3 = dv.getUint32(12, true);
      const field4 = dv.getUint32(16, true);
      const field5 = dv.getUint32(20, true);

      // Paquete H.264 Annex-B para WebCodecs GPU
      if (field2 === H264_ANNEXB_MAGIC) {
        const isKeyframe = (field3 & 1) === 1;
        const tsUs = field4;
        const dataLen = field5;
        if (dataLen === 0 || bytes.byteLength < 24 + dataLen) {
          return;
        }
        if (gpuFailedRef.current) {
          return;
        }
        if (!isWebCodecsH264Supported()) {
          gpuFailedRef.current = true;
          gpuActiveRef.current = false;
          setGpuActive(false);
          setH264Passthrough(session.sessionId, false).catch(() => {});
          onToastRef.current(
            'info',
            'Decodificación GPU no disponible; cambiando a CPU.'
          );
          return;
        }

        if (!h264PlayerRef.current) {
          h264PlayerRef.current = new H264WebCodecsPlayer(canvas, () => {
            if (gpuFailedRef.current) return;
            gpuFailedRef.current = true;
            gpuActiveRef.current = false;
            setGpuActive(false);
            setH264Passthrough(session.sessionId, false).catch(() => {});
            onToastRef.current(
              'info',
              'Decodificación GPU H.264 interrumpida; cambiando a CPU.'
            );
          });
        }

        h264PlayerRef.current.decode(
          bytes.subarray(24, 24 + dataLen),
          isKeyframe,
          tsUs
        );

        if (!gpuActiveRef.current && !gpuFailedRef.current) {
          gpuActiveRef.current = true;
          setGpuActive(true);
        }
        return;
      }

      // Paquete RGBA tradicional (CPU / JPEG / LZ4)
      if (h264PlayerRef.current) {
        h264PlayerRef.current.dispose();
        h264PlayerRef.current = null;
      }
      if (gpuActiveRef.current) {
        gpuActiveRef.current = false;
        setGpuActive(false);
      }

      const x = field2;
      const y = field3;
      const w = field4;
      const h = field5;
      const expected = 24 + w * h * 4;
      if (
        frameW === 0 ||
        frameH === 0 ||
        w === 0 ||
        h === 0 ||
        bytes.byteLength < expected
      ) {
        return;
      }

      if (canvas.width !== frameW || canvas.height !== frameH) {
        canvas.width = frameW;
        canvas.height = frameH;
      }

      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      // Copia segura sobre Uint8ClampedArray (compatible con SharedArrayBuffer/ArrayBuffer)
      const rgba = new Uint8ClampedArray(w * h * 4);
      rgba.set(bytes.subarray(24, expected));
      ctx.putImageData(new ImageData(rgba, w, h), x, y);
    });

    return () => {
      unregister();
      h264PlayerRef.current?.dispose();
      h264PlayerRef.current = null;
      gpuActiveRef.current = false;
    };
  }, [session.sessionId, registerFrameHandler]);

  // Sondeo ligero del estado de la sesión (RTT, FPS, monitores, estado)
  useEffect(() => {
    let active = true;
    const poll = async () => {
      try {
        const next = await getSessionState(session.sessionId);
        if (!active) return;
        setState(next);
        onSessionStateSync(session.sessionId, next);
      } catch {
        // Ignorar errores transitorios al cerrar
      }
    };
    poll();
    const timer = window.setInterval(poll, 750);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [session.sessionId, onSessionStateSync]);

  // Observa el tamaño real del contenedor para ajustar el canvas de forma adaptativa sin márgenes ni desfase del mouse
  useEffect(() => {
    const el = canvasWrapRef.current;
    if (!el) return;
    const measure = () => {
      const rect = el.getBoundingClientRect();
      const w = Math.floor(rect.width);
      const h = Math.floor(rect.height);
      if (w > 0 && h > 0) {
        setStageBox((prev) => (prev.w === w && prev.h === h ? prev : { w, h }));
      }
    };
    measure();
    if (typeof ResizeObserver !== 'undefined') {
      const ro = new ResizeObserver(measure);
      ro.observe(el);
      return () => ro.disconnect();
    }
    window.addEventListener('resize', measure);
    return () => window.removeEventListener('resize', measure);
  }, [visible]);

  // Auto-enfocar el canvas al activar la pestaña
  useEffect(() => {
    if (visible && state.status === 'connected' && !fileDrawerOpen) {
      stageRef.current?.focus();
    }
  }, [visible, state.status, fileDrawerOpen]);

  // Sincronización de captura nativa de atajos del SO (Win / Alt+Tab)
  const shouldCaptureSystemKeys =
    visible &&
    state.status === 'connected' &&
    captureSystemKeys &&
    !viewOnly &&
    !fileDrawerOpen;

  useEffect(() => {
    setKeyboardCapture(session.sessionId, shouldCaptureSystemKeys).catch(() => {});

    const handleWindowBlur = () => {
      setKeyboardCapture(session.sessionId, false).catch(() => {});
    };
    const handleWindowFocus = () => {
      if (shouldCaptureSystemKeys) {
        setKeyboardCapture(session.sessionId, true).catch(() => {});
      }
    };

    window.addEventListener('blur', handleWindowBlur);
    window.addEventListener('focus', handleWindowFocus);
    return () => {
      window.removeEventListener('blur', handleWindowBlur);
      window.removeEventListener('focus', handleWindowFocus);
      setKeyboardCapture(session.sessionId, false).catch(() => {});
    };
  }, [session.sessionId, shouldCaptureSystemKeys]);

  // Calcula coordenadas normalizadas [0.0..1.0] respecto al rectángulo exacto del canvas
  const getNormalizedCoords = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current;
    if (!canvas) return { x: 0, y: 0 };
    const rect = canvas.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return { x: 0, y: 0 };
    const x = Math.max(0, Math.min(1, (e.clientX - rect.left) / rect.width));
    const y = Math.max(0, Math.min(1, (e.clientY - rect.top) / rect.height));
    return { x, y };
  };

  const handleMouseMove = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (state.status !== 'connected' || viewOnly) return;
    const now = performance.now();
    if (now - lastMoveSentRef.current < 16) return;
    lastMoveSentRef.current = now;
    const { x, y } = getNormalizedCoords(e);
    sendMouseEvent({
      sessionId: session.sessionId,
      kind: 'move',
      x,
      y,
      button: 0,
    }).catch(() => {});
  };

  const handleMouseDown = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (activePopover !== 'none') setActivePopover('none');
    stageRef.current?.focus();
    if (state.status !== 'connected' || viewOnly) return;
    e.preventDefault();
    const { x, y } = getNormalizedCoords(e);
    sendMouseEvent({
      sessionId: session.sessionId,
      kind: 'down',
      x,
      y,
      button: e.button,
    }).catch(() => {});
  };

  const handleMouseUp = (e: React.MouseEvent<HTMLCanvasElement>) => {
    if (state.status !== 'connected' || viewOnly) return;
    e.preventDefault();
    const { x, y } = getNormalizedCoords(e);
    sendMouseEvent({
      sessionId: session.sessionId,
      kind: 'up',
      x,
      y,
      button: e.button,
    }).catch(() => {});
  };

  const handleWheel = (e: React.WheelEvent<HTMLCanvasElement>) => {
    if (state.status !== 'connected' || viewOnly) return;
    e.preventDefault();
    sendWheelEvent({
      sessionId: session.sessionId,
      deltaX: Math.round(e.deltaX),
      deltaY: Math.round(e.deltaY),
    }).catch(() => {});
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (state.status !== 'connected' || fileDrawerOpen || viewOnly) return;
    const tag = (e.target as HTMLElement | null)?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
    e.preventDefault();
    sendKeyEvent({
      sessionId: session.sessionId,
      code: e.code,
      key: e.key,
      down: true,
    }).catch(() => {});
  };

  const handleKeyUp = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (state.status !== 'connected' || fileDrawerOpen || viewOnly) return;
    const tag = (e.target as HTMLElement | null)?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
    e.preventDefault();
    sendKeyEvent({
      sessionId: session.sessionId,
      code: e.code,
      key: e.key,
      down: false,
    }).catch(() => {});
  };

  const pushSettings = useCallback(
    async (overrides?: Partial<{
      codec: CodecKind;
      quality: number;
      fps: number;
      scalePct: number;
      monitor: number | null;
      audioEnabled: boolean;
      audioVolume: number;
    }>) => {
      const nextCodec = overrides?.codec ?? codec;
      const nextQuality = overrides?.quality ?? quality;
      const nextFps = overrides?.fps ?? fps;
      const nextScale = overrides?.scalePct ?? scalePct;
      const nextAudio = overrides?.audioEnabled ?? audioEnabled;
      const nextVol = overrides?.audioVolume ?? audioVolume;

      try {
        await updateSessionSettings({
          sessionId: session.sessionId,
          codec: nextCodec,
          quality: nextQuality,
          fps: nextFps,
          scalePct: nextScale,
          monitor: overrides?.monitor ?? null,
          audioEnabled: nextAudio,
          audioVolume: nextVol / 100,
        });
      } catch (err) {
        onToast('error', `Error al aplicar ajustes: ${extractErrorMessage(err)}`);
      }
    },
    [session.sessionId, codec, quality, fps, scalePct, audioEnabled, audioVolume, onToast]
  );

  const pushSettingsRef = useRef(pushSettings);
  pushSettingsRef.current = pushSettings;

  // Calidad adaptativa automática: evalúa RTT y FPS cada 3 s y restaura suavemente tras 2 ciclos estables
  useEffect(() => {
    if (!autoQuality) return;

    const timer = window.setInterval(() => {
      const { status, rttMs, fps: curFps, targetFps, codec: curCodec } =
        latestMetricsRef.current;
      if (status !== 'connected') {
        adaptiveStateRef.current.goodCycles = 0;
        return;
      }

      const highRtt = rttMs !== null && rttMs > 180;
      const lowFps = curFps > 0 && curFps < targetFps * 0.5;

      if (highRtt || lowFps) {
        adaptiveStateRef.current.goodCycles = 0;
        if (!adaptiveStateRef.current.degraded) {
          adaptiveStateRef.current.degraded = true;
          setAutoQualityDegraded(true);
          const base = userBaseConfigRef.current;

          if (curCodec === 'Jpeg') {
            const nextQuality = Math.max(50, base.quality - 15);
            if (nextQuality < base.quality) {
              setQuality(nextQuality);
              pushSettingsRef.current({ quality: nextQuality });
            } else if (base.scalePct > 75) {
              setScalePct(75);
              pushSettingsRef.current({ scalePct: 75 });
            }
          } else {
            const nextScale = Math.min(base.scalePct, 75);
            if (nextScale < base.scalePct) {
              setScalePct(nextScale);
              pushSettingsRef.current({ scalePct: nextScale });
            } else {
              const nextQuality = Math.max(50, base.quality - 15);
              if (nextQuality < base.quality) {
                setQuality(nextQuality);
                pushSettingsRef.current({ quality: nextQuality });
              }
            }
          }
        }
        return;
      }

      const goodRtt = rttMs !== null && rttMs < 100;
      const goodFps = curFps >= targetFps * 0.85;

      if (adaptiveStateRef.current.degraded && goodRtt && goodFps) {
        adaptiveStateRef.current.goodCycles += 1;
        if (adaptiveStateRef.current.goodCycles >= 2) {
          adaptiveStateRef.current.degraded = false;
          adaptiveStateRef.current.goodCycles = 0;
          setAutoQualityDegraded(false);
          const base = userBaseConfigRef.current;
          setScalePct(base.scalePct);
          setQuality(base.quality);
          pushSettingsRef.current({
            scalePct: base.scalePct,
            quality: base.quality,
          });
        }
      } else {
        adaptiveStateRef.current.goodCycles = 0;
      }
    }, 3000);

    return () => window.clearInterval(timer);
  }, [autoQuality]);

  const applyPreset = (preset: 'fluid' | 'balanced' | 'ultra') => {
    const cfg = {
      fluid: { codec: 'H264' as CodecKind, quality: 85, fps: 60, scalePct: 100 },
      balanced: { codec: 'H264' as CodecKind, quality: 95, fps: 60, scalePct: 100 },
      ultra: { codec: 'Lz4Rgba' as CodecKind, quality: 100, fps: 30, scalePct: 100 },
    }[preset];
    userBaseConfigRef.current = { quality: cfg.quality, scalePct: cfg.scalePct };
    adaptiveStateRef.current = { degraded: false, goodCycles: 0 };
    setAutoQualityDegraded(false);
    setCodec(cfg.codec);
    setQuality(cfg.quality);
    setFps(cfg.fps);
    setScalePct(cfg.scalePct);
    pushSettings(cfg);
    onToast(
      'info',
      preset === 'fluid'
        ? 'Perfil Fluido H.264 (60 FPS) aplicado.'
        : preset === 'balanced'
        ? 'Perfil Equilibrado aplicado.'
        : 'Perfil Ultra Nitidez aplicado.'
    );
  };

  const triggerAction = async (action: SpecialAction, label: string) => {
    setActivePopover('none');
    try {
      await sendSpecialAction(session.sessionId, action);
      onToast('success', `Acción enviada: ${label}`);
    } catch (err) {
      onToast('error', extractErrorMessage(err));
    }
  };

  const handleToggleFullscreen = async () => {
    const next = !fullscreen;
    setFullscreen(next);
    await windowApi.setFullscreen(next).catch(() => {});
  };

  const statusDotClass =
    state.status === 'connected'
      ? 'bg-[#10B981]'
      : state.status === 'disconnected'
      ? 'bg-[#EF4444]'
      : 'bg-[#F59E0B] animate-pulse';

  const transportText = state.transport || 'Conectando';
  const isP2P =
    transportText.toLowerCase().includes('p2p') ||
    transportText.toLowerCase().includes('lan') ||
    transportText.toLowerCase().includes('quic');

  // Rectángulo exacto en modo adaptativo: llena 100% del alto o ancho manteniendo proporción y precisión de ratón
  const canvasDisplayStyle: React.CSSProperties =
    zoomMode === 'native'
      ? {
          cursor: state.cursor || 'default',
          imageRendering: 'auto',
          width: state.width > 0 ? `${state.width}px` : undefined,
          height: state.height > 0 ? `${state.height}px` : undefined,
          maxWidth: 'none',
          maxHeight: 'none',
        }
      : state.width > 0 && state.height > 0 && stageBox.w > 0 && stageBox.h > 0
      ? (() => {
          const ratio = Math.min(stageBox.w / state.width, stageBox.h / state.height);
          return {
            cursor: state.cursor || 'default',
            imageRendering: 'auto',
            width: `${Math.max(1, Math.floor(state.width * ratio))}px`,
            height: `${Math.max(1, Math.floor(state.height * ratio))}px`,
          };
        })()
      : {
          cursor: state.cursor || 'default',
          imageRendering: 'auto',
        };

  return (
    <div
      ref={stageRef}
      tabIndex={0}
      onKeyDown={handleKeyDown}
      onKeyUp={handleKeyUp}
      className={`relative flex-1 w-full h-full bg-[#07090D] overflow-hidden outline-none ${
        visible ? 'flex' : 'hidden'
      }`}
    >
      {/* Lienzo remoto con ajuste adaptativo 100% por defecto o resolución nativa 1:1 scrollable */}
      <div
        ref={canvasWrapRef}
        className={`w-full h-full ${
          zoomMode === 'native'
            ? 'overflow-auto flex'
            : 'overflow-hidden flex items-center justify-center'
        }`}
      >
        <canvas
          ref={canvasRef}
          onMouseMove={handleMouseMove}
          onMouseDown={handleMouseDown}
          onMouseUp={handleMouseUp}
          onWheel={handleWheel}
          onContextMenu={(e) => e.preventDefault()}
          className={
            zoomMode === 'native'
              ? 'm-auto shrink-0 block select-none shadow-2xl'
              : 'shrink-0 block select-none shadow-2xl'
          }
          style={canvasDisplayStyle}
        />
      </div>

      {/* ================================================================= */}
      {/* Barra Flotante de Sesión 2.0 (siempre en 1 sola línea compacta)   */}
      {/* ================================================================= */}
      <div
        className="absolute top-2 left-1/2 -translate-x-1/2 z-20 flex flex-col items-center max-w-[calc(100%-16px)]"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex flex-nowrap items-center gap-1.5 px-2.5 py-1 rounded-full bg-[#141821]/92 backdrop-blur-xl border border-[#2A3347] shadow-glass text-[12px] whitespace-nowrap">
          {/* Telemetría compacta siempre visible */}
          <div className="flex items-center gap-1.5 pl-1 pr-1 shrink-0 whitespace-nowrap">
            <span className={`w-2 h-2 rounded-full shrink-0 ${statusDotClass}`} />
            <span
              className={`px-2 py-0.5 rounded-full text-[10.5px] font-semibold border whitespace-nowrap shrink-0 ${
                isP2P
                  ? 'bg-[#10B981]/15 text-[#6EE7B7] border-[#10B981]/30'
                  : 'bg-[#2F81F7]/15 text-[#79B8FF] border-[#2F81F7]/30'
              }`}
            >
              {transportText}
            </span>
            <span className="font-mono text-[11px] text-[#C9D1D9] whitespace-nowrap shrink-0">
              {state.rtt_ms !== null ? `${Math.round(state.rtt_ms)} ms` : '-- ms'}
            </span>
            <span className="text-[#30363D] shrink-0">·</span>
            <span className="font-mono text-[11px] text-[#C9D1D9] whitespace-nowrap shrink-0">
              {Math.round(state.fps)} FPS
            </span>
            <span className="hidden sm:inline px-1.5 py-0.5 rounded bg-[#1B202C] border border-[#252D3D] font-mono text-[10px] text-[#9BA6B8] whitespace-nowrap shrink-0">
              {codecLabel(codec)}
            </span>
            {gpuActive && (
              <span
                title="Decodificación H.264 acelerada por GPU (WebCodecs)"
                className="hidden sm:inline-flex items-center px-1.5 py-0.5 rounded bg-[#10B981]/15 border border-[#10B981]/35 font-mono text-[9.5px] font-semibold text-[#6EE7B7] tracking-wide whitespace-nowrap shrink-0"
              >
                GPU
              </span>
            )}
            {viewOnly && (
              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-[#F59E0B]/15 border border-[#F59E0B]/35 text-[10.5px] font-semibold text-[#FCD34D] whitespace-nowrap shrink-0">
                <Eye className="w-3 h-3 shrink-0" />
                Solo lectura
              </span>
            )}
          </div>

          {barExpanded && (
            <>
              <div className="h-4 w-[1px] bg-[#252D3D] mx-0.5 shrink-0" />

              {/* Selector de monitores */}
              {state.monitors.length > 1 && (
                <div className="relative">
                  <button
                    type="button"
                    onClick={() =>
                      setActivePopover(activePopover === 'monitors' ? 'none' : 'monitors')
                    }
                    className={`inline-flex items-center gap-1 h-7 px-2.5 rounded-full transition-colors ${
                      activePopover === 'monitors'
                        ? 'bg-[#2F81F7] text-white'
                        : 'text-[#C9D1D9] hover:text-white hover:bg-[#1B202C]'
                    }`}
                    title="Cambiar monitor remoto"
                  >
                    <Monitor className="w-3.5 h-3.5" />
                    <span className="text-[11.5px] font-medium">
                      M{state.active_monitor + 1}
                    </span>
                  </button>

                  {activePopover === 'monitors' && (
                    <div className="absolute left-0 top-10 w-52 p-1.5 rounded-xl bg-[#141821] border border-[#2A3347] shadow-glass space-y-1">
                      <div className="px-2.5 py-1 text-[10.5px] font-semibold uppercase tracking-wider text-[#6E7681]">
                        Monitores ({state.monitors.length})
                      </div>
                      {state.monitors.map((m) => (
                        <button
                          key={m.index}
                          type="button"
                          onClick={() => {
                            setActivePopover('none');
                            pushSettings({ monitor: m.index });
                          }}
                          className={`w-full flex items-center justify-between px-2.5 py-1.5 rounded-lg text-left text-[12px] ${
                            m.index === state.active_monitor
                              ? 'bg-[#2F81F7]/20 text-white border border-[#2F81F7]/40'
                              : 'text-[#C9D1D9] hover:bg-[#1B202C]'
                          }`}
                        >
                          <span className="truncate">
                            {m.name || `Monitor ${m.index + 1}`}
                          </span>
                          <span className="font-mono text-[10px] text-[#8B949E]">
                            {m.width}×{m.height}
                          </span>
                        </button>
                      ))}
                    </div>
                  )}
                </div>
              )}

              {/* Calidad y Video */}
              <div className="relative">
                <button
                  type="button"
                  onClick={() =>
                    setActivePopover(activePopover === 'quality' ? 'none' : 'quality')
                  }
                  className={`inline-flex items-center gap-1 h-7 px-2.5 rounded-full transition-colors whitespace-nowrap shrink-0 ${
                    activePopover === 'quality'
                      ? 'bg-[#2F81F7] text-white'
                      : 'text-[#C9D1D9] hover:text-white hover:bg-[#1B202C]'
                  }`}
                  title="Calidad, códec y audio"
                >
                  <Sliders className="w-3.5 h-3.5" />
                  <span className="hidden md:inline text-[11.5px] font-medium">Calidad</span>
                </button>

                {activePopover === 'quality' && (
                  <div className="absolute left-1/2 -translate-x-1/2 top-10 w-[300px] p-4 rounded-2xl bg-[#141821] border border-[#2A3347] shadow-glass space-y-3.5">
                    <div className="space-y-1.5">
                      <span className="text-[11px] font-semibold uppercase tracking-wider text-[#8B949E]">
                        Perfiles rápidos
                      </span>
                      <div className="grid grid-cols-3 gap-1.5">
                        <button
                          type="button"
                          onClick={() => applyPreset('fluid')}
                          className="py-1.5 rounded-lg bg-[#1B202C] hover:bg-[#2F81F7] text-[11px] font-medium text-white transition-colors"
                        >
                          Fluido
                        </button>
                        <button
                          type="button"
                          onClick={() => applyPreset('balanced')}
                          className="py-1.5 rounded-lg bg-[#1B202C] hover:bg-[#2F81F7] text-[11px] font-medium text-white transition-colors"
                        >
                          Equilibrado
                        </button>
                        <button
                          type="button"
                          onClick={() => applyPreset('ultra')}
                          className="py-1.5 rounded-lg bg-[#1B202C] hover:bg-[#2F81F7] text-[11px] font-medium text-white transition-colors"
                        >
                          Ultra
                        </button>
                      </div>
                    </div>

                    <div className="grid grid-cols-2 gap-2.5">
                      <div className="space-y-1">
                        <label className="text-[11px] text-[#8B949E]">Códec</label>
                        <select
                          value={codec}
                          onChange={(e) => {
                            const next = e.target.value as CodecKind;
                            setCodec(next);
                            pushSettings({ codec: next });
                          }}
                          className="w-full h-8 px-2 rounded-lg bg-[#0B0D11] border border-[#1F2533] text-[12px] text-white outline-none"
                        >
                          <option value="H264">H.264</option>
                          <option value="Jpeg">JPEG</option>
                          <option value="Lz4Rgba">LZ4 RGBA</option>
                        </select>
                      </div>
                      <div className="space-y-1">
                        <label className="text-[11px] text-[#8B949E]">FPS objetivo</label>
                        <select
                          value={fps}
                          onChange={(e) => {
                            const next = Number(e.target.value);
                            setFps(next);
                            pushSettings({ fps: next });
                          }}
                          className="w-full h-8 px-2 rounded-lg bg-[#0B0D11] border border-[#1F2533] text-[12px] text-white outline-none"
                        >
                          <option value={15}>15 FPS</option>
                          <option value={30}>30 FPS</option>
                          <option value={60}>60 FPS</option>
                        </select>
                      </div>
                    </div>

                    <div className="space-y-1">
                      <div className="flex justify-between text-[11px]">
                        <span className="text-[#8B949E]">Calidad visual</span>
                        <span className="font-mono text-[#E6EDF3]">{quality}%</span>
                      </div>
                      <input
                        type="range"
                        min={30}
                        max={100}
                        value={quality}
                        onChange={(e) => setQuality(Number(e.target.value))}
                        onMouseUp={() => {
                          userBaseConfigRef.current.quality = quality;
                          adaptiveStateRef.current = { degraded: false, goodCycles: 0 };
                          setAutoQualityDegraded(false);
                          pushSettings();
                        }}
                        className="w-full rd-slider"
                      />
                    </div>

                    <div className="space-y-1">
                      <div className="flex justify-between text-[11px]">
                        <span className="text-[#8B949E]">Escala de captura</span>
                        <span className="font-mono text-[#E6EDF3]">{scalePct}%</span>
                      </div>
                      <div className="grid grid-cols-3 gap-1.5">
                        {[50, 75, 100].map((pct) => (
                          <button
                            key={pct}
                            type="button"
                            onClick={() => {
                              userBaseConfigRef.current.scalePct = pct;
                              adaptiveStateRef.current = { degraded: false, goodCycles: 0 };
                              setAutoQualityDegraded(false);
                              setScalePct(pct);
                              pushSettings({ scalePct: pct });
                            }}
                            className={`py-1 rounded-md text-[11px] font-mono border ${
                              scalePct === pct
                                ? 'bg-[#2F81F7]/20 border-[#2F81F7]/50 text-white'
                                : 'bg-[#0B0D11] border-[#1F2533] text-[#8B949E]'
                            }`}
                          >
                            {pct}%
                          </button>
                        ))}
                      </div>
                    </div>

                    <div className="pt-2 border-t border-[#1F2533] flex items-center justify-between gap-2">
                      <div className="space-y-0.5">
                        <div className="flex items-center gap-1.5 text-[11.5px] font-medium text-[#E6EDF3]">
                          <span>Calidad adaptativa</span>
                          {autoQuality && autoQualityDegraded && (
                            <span className="px-1.5 py-0.2 rounded bg-[#F59E0B]/15 border border-[#F59E0B]/35 text-[9.5px] font-semibold text-[#FCD34D]">
                              Red lenta
                            </span>
                          )}
                        </div>
                        <p className="text-[10.5px] text-[#6E7681]">
                          Ajusta escala o calidad según RTT y FPS
                        </p>
                      </div>
                      <button
                        type="button"
                        role="switch"
                        aria-checked={autoQuality}
                        onClick={() => {
                          const next = !autoQuality;
                          setAutoQuality(next);
                          if (!next && adaptiveStateRef.current.degraded) {
                            const base = userBaseConfigRef.current;
                            adaptiveStateRef.current = { degraded: false, goodCycles: 0 };
                            setAutoQualityDegraded(false);
                            setScalePct(base.scalePct);
                            setQuality(base.quality);
                            pushSettings({
                              scalePct: base.scalePct,
                              quality: base.quality,
                            });
                          }
                        }}
                        className={`relative inline-flex h-5 w-9 shrink-0 items-center rounded-full border transition-colors ${
                          autoQuality
                            ? 'bg-[#2F81F7] border-[#3B8CFF]'
                            : 'bg-[#0B0D11] border-[#2A3347]'
                        }`}
                        title="Activar o desactivar calidad adaptativa automática"
                      >
                        <span
                          className={`inline-block h-3.5 w-3.5 rounded-full bg-white transition-transform ${
                            autoQuality ? 'translate-x-4' : 'translate-x-0.5'
                          }`}
                        />
                      </button>
                    </div>

                    <div className="pt-2 border-t border-[#1F2533] space-y-1.5">
                      <div className="flex items-center justify-between text-[11px]">
                        <span className="text-[#8B949E]">Volumen de audio remoto</span>
                        <span className="font-mono text-[#E6EDF3]">
                          {audioEnabled ? `${audioVolume}%` : 'Silenciado'}
                        </span>
                      </div>
                      <input
                        type="range"
                        min={0}
                        max={100}
                        value={audioVolume}
                        onChange={(e) => setAudioVolume(Number(e.target.value))}
                        onMouseUp={() => pushSettings()}
                        className="w-full rd-slider"
                      />
                    </div>
                  </div>
                )}
              </div>

              {/* Botón rápido de audio */}
              <button
                type="button"
                onClick={() => {
                  const next = !audioEnabled;
                  setAudioEnabled(next);
                  pushSettings({ audioEnabled: next });
                }}
                title={audioEnabled ? 'Silenciar audio remoto' : 'Activar audio remoto'}
                className={`h-7 w-7 rounded-full shrink-0 flex items-center justify-center transition-colors ${
                  audioEnabled
                    ? 'text-[#6EE7B7] hover:bg-[#1B202C]'
                    : 'text-[#8B949E] hover:text-white hover:bg-[#1B202C]'
                }`}
              >
                {audioEnabled ? (
                  <Volume2 className="w-3.5 h-3.5" />
                ) : (
                  <VolumeX className="w-3.5 h-3.5" />
                )}
              </button>

              {/* Menú de acciones especiales */}
              <div className="relative">
                <button
                  type="button"
                  onClick={() =>
                    setActivePopover(activePopover === 'actions' ? 'none' : 'actions')
                  }
                  className={`inline-flex items-center gap-1 h-7 px-2.5 rounded-full transition-colors whitespace-nowrap shrink-0 ${
                    activePopover === 'actions'
                      ? 'bg-[#2F81F7] text-white'
                      : 'text-[#C9D1D9] hover:text-white hover:bg-[#1B202C]'
                  }`}
                  title="Acciones rápidas del sistema remoto"
                >
                  <Zap className="w-3.5 h-3.5" />
                  <span className="hidden md:inline text-[11.5px] font-medium">Acciones</span>
                </button>

                {activePopover === 'actions' && (
                  <div className="absolute right-0 top-10 w-56 p-1.5 rounded-xl bg-[#141821] border border-[#2A3347] shadow-glass space-y-0.5 text-[12px]">
                    {[
                      { action: 'sas' as SpecialAction, label: 'Ctrl + Alt + Supr (SAS)', icon: ShieldAlert },
                      { action: 'lock' as SpecialAction, label: 'Bloquear equipo', icon: Lock },
                      { action: 'taskmgr' as SpecialAction, label: 'Admin. de tareas', icon: Terminal },
                      { action: 'win' as SpecialAction, label: 'Tecla Windows', icon: LayoutGrid },
                      { action: 'keyframe' as SpecialAction, label: 'Solicitar Keyframe', icon: RefreshCw },
                      { action: 'clipboard_send' as SpecialAction, label: 'Enviar portapapeles', icon: ClipboardCopy },
                      { action: 'clipboard_fetch' as SpecialAction, label: 'Traer portapapeles', icon: ClipboardPaste },
                    ].map((item) => {
                      const Icon = item.icon;
                      return (
                        <button
                          key={item.action}
                          type="button"
                          onClick={() => triggerAction(item.action, item.label)}
                          className="w-full flex items-center gap-2.5 px-2.5 py-2 rounded-lg text-left text-[#E6EDF3] hover:bg-[#1B202C] transition-colors"
                        >
                          <Icon className="w-3.5 h-3.5 text-[#79B8FF]" />
                          <span>{item.label}</span>
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>

              {/* Zoom Adaptativa / 1:1 */}
              <button
                type="button"
                onClick={() =>
                  setZoomMode((prev) => (prev === 'fit' ? 'native' : 'fit'))
                }
                title={
                  zoomMode === 'native'
                    ? 'Cambiar a pantalla adaptativa (ajusta al 100% de la ventana)'
                    : 'Ver a tamaño real 1:1 con desplazamiento'
                }
                className={`inline-flex items-center gap-1 h-7 px-2.5 rounded-full transition-colors whitespace-nowrap shrink-0 ${
                  zoomMode === 'native'
                    ? 'bg-[#2F81F7]/20 text-[#79B8FF] border border-[#2F81F7]/40'
                    : 'text-[#C9D1D9] hover:text-white hover:bg-[#1B202C]'
                }`}
              >
                <Scan className="w-3.5 h-3.5 shrink-0" />
                <span className="hidden lg:inline text-[11.5px] font-medium">
                  {zoomMode === 'native' ? '1:1' : 'Adaptativa'}
                </span>
              </button>

              {/* Modo Solo lectura */}
              <button
                type="button"
                onClick={() => setViewOnly((v) => !v)}
                title={
                  viewOnly
                    ? 'Desactivar modo solo lectura'
                    : 'Activar modo solo lectura (bloquear ratón y teclado)'
                }
                className={`h-7 w-7 rounded-full shrink-0 flex items-center justify-center transition-colors ${
                  viewOnly
                    ? 'bg-[#F59E0B]/20 text-[#FCD34D] border border-[#F59E0B]/40'
                    : 'text-[#C9D1D9] hover:text-white hover:bg-[#1B202C]'
                }`}
              >
                <Eye className="w-3.5 h-3.5" />
              </button>

              {/* Captura de atajos del sistema operativo (Win / Alt+Tab) */}
              <button
                type="button"
                onClick={() => setCaptureSystemKeys((v) => !v)}
                title={
                  captureSystemKeys
                    ? 'Captura de atajos del SO (Win / Alt+Tab) activa'
                    : 'Activar captura de atajos del SO (Win / Alt+Tab)'
                }
                className={`inline-flex items-center gap-1 h-7 px-2.5 rounded-full transition-colors whitespace-nowrap shrink-0 ${
                  captureSystemKeys && !viewOnly
                    ? 'bg-[#10B981]/15 text-[#6EE7B7] border border-[#10B981]/30'
                    : 'text-[#8B949E] hover:text-white hover:bg-[#1B202C]'
                }`}
              >
                <Keyboard className="w-3.5 h-3.5 shrink-0" />
                <span className="hidden xl:inline text-[11.5px] font-medium">
                  Win / Alt+Tab
                </span>
              </button>

              {/* Gestor de archivos */}
              <button
                type="button"
                onClick={() => {
                  setActivePopover('none');
                  setFileDrawerOpen((v) => !v);
                }}
                title="Gestor dual de archivos"
                className={`inline-flex items-center gap-1 h-7 px-2.5 rounded-full transition-colors whitespace-nowrap shrink-0 ${
                  fileDrawerOpen
                    ? 'bg-[#2F81F7] text-white'
                    : 'text-[#C9D1D9] hover:text-white hover:bg-[#1B202C]'
                }`}
              >
                <FolderOpen className="w-3.5 h-3.5 shrink-0" />
                <span className="hidden lg:inline text-[11.5px] font-medium">Archivos</span>
              </button>

              {/* Pantalla completa */}
              <button
                type="button"
                onClick={handleToggleFullscreen}
                title={fullscreen ? 'Salir de pantalla completa' : 'Pantalla completa'}
                className="h-7 w-7 rounded-full shrink-0 flex items-center justify-center text-[#C9D1D9] hover:text-white hover:bg-[#1B202C] transition-colors"
              >
                {fullscreen ? (
                  <Minimize2 className="w-3.5 h-3.5" />
                ) : (
                  <Maximize2 className="w-3.5 h-3.5" />
                )}
              </button>

              <div className="h-4 w-[1px] bg-[#252D3D] mx-0.5 shrink-0" />

              {/* Desconectar */}
              <button
                type="button"
                onClick={() => onDisconnect(session.sessionId)}
                title="Desconectar sesión"
                className="inline-flex items-center gap-1 h-7 px-2.5 rounded-full shrink-0 whitespace-nowrap bg-[#EF4444]/15 hover:bg-[#EF4444] text-[#FCA5A5] hover:text-white transition-colors text-[11.5px] font-semibold"
              >
                <PhoneOff className="w-3.5 h-3.5 shrink-0" />
                <span className="hidden sm:inline">Desconectar</span>
              </button>
            </>
          )}

          {/* Colapsar / Expandir barra */}
          <button
            type="button"
            onClick={() => {
              setActivePopover('none');
              setBarExpanded((v) => !v);
            }}
            title={barExpanded ? 'Contraer barra flotante' : 'Expandir barra flotante'}
            className="h-7 w-7 rounded-full shrink-0 flex items-center justify-center text-[#8B949E] hover:text-white hover:bg-[#1B202C] transition-colors"
          >
            {barExpanded ? (
              <ChevronUp className="w-3.5 h-3.5" />
            ) : (
              <ChevronDown className="w-3.5 h-3.5" />
            )}
          </button>
        </div>
      </div>

      {/* ================================================================= */}
      {/* Overlays de estado (Conectando / Auth requerida / Desconectado)   */}
      {/* ================================================================= */}
      {(state.status === 'connecting' || state.status === 'reconnecting') && (
        <div className="absolute inset-0 bg-[#0B0D11]/80 backdrop-blur-sm flex items-center justify-center p-4 z-10">
          <div className="bg-[#141821] border border-[#2A3347] rounded-2xl px-7 py-6 shadow-glass text-center space-y-3 max-w-[380px]">
            <div className="mx-auto w-11 h-11 rounded-xl bg-[#2F81F7]/15 border border-[#2F81F7]/30 flex items-center justify-center text-[#79B8FF]">
              <Wifi className="w-5 h-5 animate-pulse" />
            </div>
            <h3 className="text-[15px] font-semibold text-white">
              {state.status === 'reconnecting'
                ? 'Reconectando sesión...'
                : `Conectando con ${session.title}...`}
            </h3>
            <p className="text-[12px] text-[#8B949E]">
              Estableciendo túnel cifrado E2E ({transportText}) con{' '}
              <span className="font-mono text-[#C9D1D9]">{session.address}</span>.
            </p>
            <button
              type="button"
              onClick={() => onDisconnect(session.sessionId)}
              className="mt-1 h-8 px-4 rounded-lg bg-[#1B202C] hover:bg-[#232A3A] border border-[#2A3347] text-[12px] text-[#C9D1D9]"
            >
              Cancelar
            </button>
          </div>
        </div>
      )}

      {state.status === 'auth_required' && (
        <div
          className="absolute inset-0 bg-[#0B0D11]/85 backdrop-blur-md flex items-center justify-center p-4 z-10"
          onKeyDown={(e) => e.stopPropagation()}
        >
          <form
            onSubmit={(e) => {
              e.preventDefault();
              onReconnectWithPassword(session, authPin);
              setAuthPin('');
            }}
            className="w-full max-w-[380px] bg-[#141821] border border-[#2A3347] rounded-2xl p-6 shadow-glass space-y-4"
          >
            <div className="flex items-center gap-3">
              <div className="w-10 h-10 rounded-xl bg-[#F59E0B]/15 border border-[#F59E0B]/30 flex items-center justify-center text-[#FCD34D]">
                <KeyRound className="w-5 h-5" />
              </div>
              <div>
                <h3 className="text-[14.5px] font-semibold text-white">
                  Contraseña requerida
                </h3>
                <p className="text-[12px] text-[#8B949E]">
                  {session.title} solicita PIN de acceso.
                </p>
              </div>
            </div>

            {state.error && (
              <div className="px-3 py-2 rounded-lg bg-[#EF4444]/10 border border-[#EF4444]/30 text-[12px] text-[#FCA5A5]">
                {state.error}
              </div>
            )}

            <div className="relative">
              <input
                type={showAuthPin ? 'text' : 'password'}
                autoFocus
                value={authPin}
                onChange={(e) => setAuthPin(e.target.value)}
                placeholder="Ingresa la contraseña del anfitrión"
                className="w-full h-10 pl-3 pr-10 rounded-lg bg-[#0B0D11] border border-[#1F2533] focus:border-[#2F81F7] text-[13px] text-white outline-none"
              />
              <button
                type="button"
                onClick={() => setShowAuthPin((v) => !v)}
                className="absolute right-3 top-1/2 -translate-y-1/2 text-[#6E7681] hover:text-white"
              >
                {showAuthPin ? <EyeOff className="w-4 h-4" /> : <Eye className="w-4 h-4" />}
              </button>
            </div>

            <div className="flex justify-end gap-2">
              <button
                type="button"
                onClick={() => onDisconnect(session.sessionId)}
                className="h-9 px-3.5 rounded-lg bg-[#1B202C] border border-[#2A3347] text-[12px] text-[#C9D1D9]"
              >
                Cancelar
              </button>
              <button
                type="submit"
                className="h-9 px-4 rounded-lg bg-[#2F81F7] hover:bg-[#3B8CFF] text-[12.5px] font-semibold text-white"
              >
                Desbloquear y conectar
              </button>
            </div>
          </form>
        </div>
      )}

      {state.status === 'disconnected' && (
        <div className="absolute inset-0 bg-[#0B0D11]/85 backdrop-blur-sm flex items-center justify-center p-4 z-10">
          <div className="bg-[#141821] border border-[#2A3347] rounded-2xl p-6 shadow-glass text-center space-y-3.5 max-w-[400px]">
            <div className="mx-auto w-11 h-11 rounded-xl bg-[#EF4444]/15 border border-[#EF4444]/30 flex items-center justify-center text-[#FCA5A5]">
              <AlertCircle className="w-5 h-5" />
            </div>
            <h3 className="text-[15px] font-semibold text-white">Sesión desconectada</h3>
            <p className="text-[12px] text-[#8B949E]">
              {state.error || 'La conexión con el equipo remoto finalizó.'}
            </p>
            <div className="flex items-center justify-center gap-2 pt-1">
              <button
                type="button"
                onClick={() => onReconnectWithPassword(session, '')}
                className="inline-flex items-center gap-1.5 h-9 px-4 rounded-lg bg-[#2F81F7] hover:bg-[#3B8CFF] text-[12.5px] font-semibold text-white"
              >
                <RefreshCw className="w-3.5 h-3.5" />
                <span>Reconectar</span>
              </button>
              <button
                type="button"
                onClick={() => onDisconnect(session.sessionId)}
                className="h-9 px-4 rounded-lg bg-[#1B202C] hover:bg-[#232A3A] border border-[#2A3347] text-[12.5px] text-[#C9D1D9]"
              >
                Cerrar pestaña
              </button>
            </div>
          </div>
        </div>
      )}

      {/* Gestor dual de archivos superpuesto */}
      <FileManagerDrawer
        open={fileDrawerOpen}
        sessionId={session.sessionId}
        hostTitle={session.title}
        onClose={() => setFileDrawerOpen(false)}
        onToast={onToast}
      />
    </div>
  );
};
