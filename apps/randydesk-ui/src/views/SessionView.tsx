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
  Upload,
  Ban,
  X,
  MessageSquare,
  Send,
} from 'lucide-react';
import type {
  CodecKind,
  SessionState,
  SessionTabItem,
  SpecialAction,
  ToastKind,
} from '../types/randydesk';
import {
  cancelFileTransfer,
  getSessionState,
  requestRemoteInstall,
  sendKeyEvent,
  sendMouseEvent,
  sendSessionChat,
  sendSpecialAction,
  sendWheelEvent,
  setH264Passthrough,
  setKeyboardCapture,
  setBlockRemoteInput,
  subscribeSessionPasteNotice,
  subscribeWindowFileDrop,
  updateSessionSettings,
  uploadDroppedFiles,
  windowApi,
  type FramePacket,
} from '../lib/tauri';
import { codecLabel, extractErrorMessage, formatBytes, formatEta } from '../lib/format';
import {
  H264_ANNEXB_MAGIC,
  H264WebCodecsPlayer,
  isWebCodecsH264Supported,
} from '../lib/h264WebCodecs';
import { FileManagerDrawer } from '../components/FileManagerDrawer';

const QUICK_SUPPORT_CHIPS = [
  'Acepta la ventana de permisos',
  'Un momento, estoy revisando',
  'Listo, ya puedes usar tu PC',
] as const;

/** Formatea una marca Unix (segundos o ms) a hora local HH:MM. */
function formatChatTime(timestampUnix: number): string {
  if (!timestampUnix || !Number.isFinite(timestampUnix)) return '';
  const ms = timestampUnix > 1e12 ? timestampUnix : timestampUnix * 1000;
  const date = new Date(ms);
  if (Number.isNaN(date.getTime())) return '';
  return date.toLocaleTimeString('es-ES', {
    hour: '2-digit',
    minute: '2-digit',
    hour12: false,
  });
}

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
  const lastDropPosRef = useRef<{ x: number; y: number } | null>(null);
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
    remote_is_system: null,
    remote_is_elevated: null,
    remote_uipi_blocked: false,
    chat_messages: [],
    peer_supports_chat: undefined,
  });

  // Barra flotante 2.0 y modos de sesión
  const [barExpanded, setBarExpanded] = useState(true);
  const [activePopover, setActivePopover] = useState<'none' | 'quality' | 'actions' | 'monitors'>(
    'none'
  );
  const [fileDrawerOpen, setFileDrawerOpen] = useState(false);
  const [chatOpen, setChatOpen] = useState(false);
  const [chatDraft, setChatDraft] = useState('');
  const [chatSending, setChatSending] = useState(false);
  const lastSeenChatIdRef = useRef<number>(0);
  const chatEndRef = useRef<HTMLDivElement | null>(null);
  const chatInputRef = useRef<HTMLInputElement | null>(null);
  const [remoteBrowseDir, setRemoteBrowseDir] = useState('');
  const [dragOverCount, setDragOverCount] = useState<number | null>(null);
  const [fullscreen, setFullscreen] = useState(false);
  const [gpuActive, setGpuActive] = useState(false);
  const [zoomMode, setZoomMode] = useState<'fit' | 'native'>('fit');
  const [viewOnly, setViewOnly] = useState(false);
  const [remoteInputBlocked, setRemoteInputBlocked] = useState(false);
  const [captureSystemKeys, setCaptureSystemKeys] = useState(true);
  const [uipiDismissed, setUipiDismissed] = useState(false);
  const [requestingRemoteInstall, setRequestingRemoteInstall] = useState(false);
  const [installRequestCooldown, setInstallRequestCooldown] = useState(false);
  const prevUipiBlockedRef = useRef<boolean>(false);
  const installCooldownTimerRef = useRef<number | null>(null);

  // Ajustes en vivo de transmisión (siempre 100% calidad, escala nativa y 30 FPS estables)
  const [codec, setCodec] = useState<CodecKind>(session.codec);
  const [fps, setFps] = useState<number>(30);
  const [audioEnabled, setAudioEnabled] = useState<boolean>(true);
  const [audioVolume, setAudioVolume] = useState<number>(85);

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

  /** Convierte la posición física del evento drop de Tauri v2 a coordenadas normalizadas [0, 1] del lienzo remoto. */
  const computeDropNorm = useCallback(
    (pos?: { x: number; y: number } | null): { x: number; y: number } | null => {
      if (!pos || !Number.isFinite(pos.x) || !Number.isFinite(pos.y)) return null;
      const canvas = canvasRef.current;
      if (!canvas) return null;
      const rect = canvas.getBoundingClientRect();
      if (rect.width <= 0 || rect.height <= 0) return null;
      const dpr = window.devicePixelRatio || 1;
      const logicalX = pos.x / dpr;
      const logicalY = pos.y / dpr;
      const x = Math.max(0, Math.min(1, (logicalX - rect.left) / rect.width));
      const y = Math.max(0, Math.min(1, (logicalY - rect.top) / rect.height));
      return { x, y };
    },
    []
  );

  // Arrastrar y soltar archivos locales directamente sobre la pantalla remota
  useEffect(() => {
    if (!visible || state.status !== 'connected' || viewOnly) {
      lastDropPosRef.current = null;
      setDragOverCount(null);
      return;
    }

    let disposed = false;
    let unlisten: (() => void) | null = null;
    const targetDir = fileDrawerOpen && remoteBrowseDir ? remoteBrowseDir : '';

    subscribeWindowFileDrop((ev) => {
      if (disposed) return;
      if (ev.type === 'enter') {
        lastDropPosRef.current = ev.position ?? null;
        setDragOverCount(ev.paths.length || 1);
      } else if (ev.type === 'over') {
        if (ev.position) {
          lastDropPosRef.current = ev.position;
        }
        setDragOverCount((prev) => prev ?? 1);
      } else if (ev.type === 'leave') {
        lastDropPosRef.current = null;
        setDragOverCount(null);
      } else if (ev.type === 'drop') {
        const dropPos = ev.position ?? lastDropPosRef.current;
        lastDropPosRef.current = null;
        setDragOverCount(null);
        if (ev.paths.length === 0) return;
        const dropNorm = !fileDrawerOpen ? computeDropNorm(dropPos) : null;
        const label =
          ev.paths.length === 1
            ? ev.paths[0].split(/[\\/]/).pop() || 'archivo'
            : `${ev.paths.length} archivos`;
        onToastRef.current(
          'info',
          targetDir
            ? `Enviando ${label} a ${targetDir}...`
            : `Enviando ${label} a la ubicación abierta en remoto...`
        );
        uploadDroppedFiles(session.sessionId, ev.paths, targetDir, dropNorm)
          .then((saved) => {
            if (saved.length === 1) {
              onToastRef.current('success', `Archivo enviado: ${saved[0]}`);
            } else {
              onToastRef.current(
                'success',
                `${saved.length} archivos enviados al equipo remoto.`
              );
            }
          })
          .catch((err) => {
            const msg = extractErrorMessage(err);
            if (!msg.toLowerCase().includes('cancel')) {
              onToastRef.current(
                'error',
                `Error al enviar archivo(s): ${msg}`
              );
            }
          });
      }
    })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {});

    return () => {
      disposed = true;
      lastDropPosRef.current = null;
      setDragOverCount(null);
      unlisten?.();
    };
  }, [
    visible,
    state.status,
    viewOnly,
    fileDrawerOpen,
    remoteBrowseDir,
    session.sessionId,
    computeDropNorm,
  ]);

  // Avisos toast al pegar archivos locales (CF_HDROP) mediante Ctrl+V en la sesión
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;

    subscribeSessionPasteNotice((ev) => {
      if (disposed) return;
      if (ev.session_id === session.sessionId) {
        onToastRef.current(ev.kind, ev.message);
      }
    })
      .then((fn) => {
        if (disposed) {
          fn();
        } else {
          unlisten = fn;
        }
      })
      .catch(() => {});

    return () => {
      disposed = true;
      unlisten?.();
    };
  }, [session.sessionId]);

  const chatMessages = state.chat_messages ?? [];
  const unreadChatCount = chatOpen
    ? 0
    : chatMessages.filter((m) => !m.from_self && m.id > lastSeenChatIdRef.current).length;

  useEffect(() => {
    if (!chatOpen) return;
    const maxId = chatMessages.reduce(
      (acc, m) => (m.id > acc ? m.id : acc),
      lastSeenChatIdRef.current
    );
    lastSeenChatIdRef.current = maxId;
  }, [chatOpen, chatMessages]);

  useEffect(() => {
    if (!chatOpen) return;
    chatEndRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [chatOpen, chatMessages.length]);

  useEffect(() => {
    if (!chatOpen) return;
    const timer = window.setTimeout(() => {
      chatInputRef.current?.focus();
    }, 30);
    return () => window.clearTimeout(timer);
  }, [chatOpen]);

  // Auto-enfocar el canvas al activar la pestaña
  useEffect(() => {
    if (visible && state.status === 'connected' && !fileDrawerOpen && !chatOpen) {
      stageRef.current?.focus();
    }
  }, [visible, state.status, fileDrawerOpen, chatOpen]);

  // Sincronización de captura nativa de atajos del SO (Win / Alt+Tab)
  const shouldCaptureSystemKeys =
    visible &&
    state.status === 'connected' &&
    captureSystemKeys &&
    !viewOnly &&
    !fileDrawerOpen &&
    !chatOpen;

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
    // Normaliza unidades DOM (píxeles/líneas/páginas) a escala nativa WHEEL_DELTA (120 por paso)
    const unitScale = e.deltaMode === 1 ? 40 : e.deltaMode === 2 ? 360 : 1.2;
    const scaleAxis = (raw: number) => {
      if (raw === 0) return 0;
      const scaled = Math.round(raw * unitScale);
      return scaled === 0 ? Math.sign(raw) : scaled;
    };
    sendWheelEvent({
      sessionId: session.sessionId,
      deltaX: scaleAxis(e.deltaX),
      deltaY: scaleAxis(e.deltaY),
    }).catch(() => {});
  };

  const handleKeyDown = (e: React.KeyboardEvent<HTMLDivElement>) => {
    if (state.status !== 'connected' || fileDrawerOpen || viewOnly) return;
    const tag = (e.target as HTMLElement | null)?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
    if (
      e.repeat &&
      (e.code === 'CapsLock' || e.code === 'NumLock' || e.code === 'ScrollLock')
    ) {
      e.preventDefault();
      return;
    }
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
      fps: number;
      monitor: number | null;
      audioEnabled: boolean;
      audioVolume: number;
    }>) => {
      const nextCodec = overrides?.codec ?? codec;
      const nextFps = overrides?.fps ?? fps;
      const nextAudio = overrides?.audioEnabled ?? audioEnabled;
      const nextVol = overrides?.audioVolume ?? audioVolume;

      try {
        await updateSessionSettings({
          sessionId: session.sessionId,
          codec: nextCodec,
          quality: 100,
          fps: nextFps,
          scalePct: 100,
          monitor: overrides?.monitor ?? null,
          audioEnabled: nextAudio,
          audioVolume: nextVol / 100,
        });
      } catch (err) {
        onToast('error', `Error al aplicar ajustes: ${extractErrorMessage(err)}`);
      }
    },
    [session.sessionId, codec, fps, audioEnabled, audioVolume, onToast]
  );

  const selectVideoMode = (mode: 'lz4' | 'h264') => {
    const nextCodec: CodecKind = mode === 'lz4' ? 'Lz4Rgba' : 'H264';
    const nextFps = 30;
    setCodec(nextCodec);
    setFps(nextFps);
    pushSettings({ codec: nextCodec, fps: nextFps });
    onToast(
      'info',
      mode === 'lz4'
        ? 'Nitidez nativa LZ4 (100% sin pérdida · 30 FPS estables) activada.'
        : 'Modo Fluido H.264 GPU (100% nativo · 30 FPS estables + ABR) activado.'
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

  // Al desconectarse o reconectarse, el host libera automáticamente el bloqueo físico (RAII)
  useEffect(() => {
    if (state.status !== 'connected') {
      setRemoteInputBlocked(false);
      setUipiDismissed(false);
      prevUipiBlockedRef.current = false;
    }
  }, [state.status]);

  // Reinicia el descarte del aviso UIPI cada vez que ocurre un nuevo episodio de bloqueo (false -> true)
  useEffect(() => {
    const blocked = Boolean(state.remote_uipi_blocked);
    if (blocked && !prevUipiBlockedRef.current) {
      setUipiDismissed(false);
    }
    prevUipiBlockedRef.current = blocked;
  }, [state.remote_uipi_blocked]);

  useEffect(() => {
    return () => {
      if (installCooldownTimerRef.current !== null) {
        window.clearTimeout(installCooldownTimerRef.current);
      }
    };
  }, []);

  const remoteInstallBusy = requestingRemoteInstall || installRequestCooldown;

  /** Solicita al equipo remoto lanzar la instalación de RandyDesk como servicio SYSTEM (UAC local). */
  const handleRequestRemoteInstall = useCallback(async () => {
    if (state.status !== 'connected' || requestingRemoteInstall || installRequestCooldown) {
      return;
    }
    setActivePopover('none');
    setRequestingRemoteInstall(true);
    try {
      await requestRemoteInstall(session.sessionId);
      onToast(
        'success',
        'Solicitud enviada al equipo remoto. Pide al usuario que pulse Sí en el aviso de Windows.'
      );
      setInstallRequestCooldown(true);
      if (installCooldownTimerRef.current !== null) {
        window.clearTimeout(installCooldownTimerRef.current);
      }
      installCooldownTimerRef.current = window.setTimeout(() => {
        setInstallRequestCooldown(false);
        installCooldownTimerRef.current = null;
      }, 6000);
    } catch (err) {
      onToast(
        'error',
        `No se pudo solicitar la instalación remota: ${extractErrorMessage(err)}`
      );
    } finally {
      setRequestingRemoteInstall(false);
    }
  }, [
    state.status,
    requestingRemoteInstall,
    installRequestCooldown,
    session.sessionId,
    onToast,
  ]);

  const handleToggleBlockRemoteInput = async () => {
    if (state.status !== 'connected') return;
    const next = !remoteInputBlocked;
    setRemoteInputBlocked(next);
    try {
      await setBlockRemoteInput(session.sessionId, next);
      onToast(
        next ? 'info' : 'success',
        next
          ? 'Teclado y ratón físico remoto bloqueados (solo tú controlas).'
          : 'Entrada física remota desbloqueada.'
      );
    } catch (err) {
      setRemoteInputBlocked(!next);
      onToast('error', `No se pudo cambiar el bloqueo remoto: ${extractErrorMessage(err)}`);
    }
  };

  /** Solicita cancelar una transferencia activa y notifica al usuario. */
  const handleCancelTransfer = useCallback(
    async (transferId: number) => {
      try {
        await cancelFileTransfer(session.sessionId, transferId);
        onToast('info', 'Transferencia cancelada.');
      } catch (err) {
        onToast(
          'error',
          `No se pudo cancelar la transferencia: ${extractErrorMessage(err)}`
        );
      }
    },
    [session.sessionId, onToast]
  );

  const chatUnsupported = state.status === 'connected' && state.peer_supports_chat === false;
  const chatDisabled = state.status !== 'connected' || chatUnsupported || chatSending;

  /** Abre o cierra el panel lateral de chat marcando los mensajes actuales como leídos. */
  const handleToggleChat = () => {
    setActivePopover('none');
    setChatOpen((prev) => {
      const next = !prev;
      if (next) {
        setFileDrawerOpen(false);
        const maxId = chatMessages.reduce(
          (acc, m) => (m.id > acc ? m.id : acc),
          lastSeenChatIdRef.current
        );
        lastSeenChatIdRef.current = maxId;
      }
      return next;
    });
  };

  /** Envía un mensaje de texto al equipo remoto y refresca inmediatamente el historial local. */
  const handleSendChatMessage = async (rawText: string, clearDraft = false) => {
    const clean = rawText.trim();
    if (!clean || chatSending || state.status !== 'connected' || chatUnsupported) return;
    setChatSending(true);
    try {
      await sendSessionChat(session.sessionId, clean);
      if (clearDraft) setChatDraft('');
      const refreshed = await getSessionState(session.sessionId).catch(() => null);
      if (refreshed) {
        setState(refreshed);
        onSessionStateSync(session.sessionId, refreshed);
        const maxId = (refreshed.chat_messages ?? []).reduce(
          (acc, m) => (m.id > acc ? m.id : acc),
          lastSeenChatIdRef.current
        );
        lastSeenChatIdRef.current = maxId;
      }
    } catch (err) {
      onToastRef.current('error', `No se pudo enviar el mensaje: ${extractErrorMessage(err)}`);
    } finally {
      setChatSending(false);
      window.setTimeout(() => chatInputRef.current?.focus(), 0);
    }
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
        <div className="relative z-20 flex flex-nowrap items-center gap-1.5 px-2.5 py-1 rounded-full bg-[#141821]/92 backdrop-blur-xl border border-[#2A3347] shadow-glass text-[12px] whitespace-nowrap">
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
            <span
              className="font-mono text-[11px] text-[#C9D1D9] whitespace-nowrap shrink-0"
              title={
                state.status === 'connected' && Math.round(state.fps) === 0
                  ? 'Pantalla sin cambios · ahorrando red (0 KB/s)'
                  : 'Cuadros recibidos por segundo'
              }
            >
              {state.status === 'connected' && Math.round(state.fps) === 0
                ? 'Estático'
                : `${Math.round(state.fps)} FPS`}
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
            {state.status === 'connected' &&
              state.remote_is_system === false &&
              !state.remote_is_elevated && (
                <button
                  type="button"
                  disabled={remoteInstallBusy}
                  onClick={handleRequestRemoteInstall}
                  title="El equipo remoto no tiene RandyDesk instalado como servicio SYSTEM — clic para solicitar instalación"
                  className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-[#F59E0B]/15 hover:bg-[#F59E0B]/25 border border-[#F59E0B]/40 text-[10.5px] font-semibold text-[#FCD34D] transition-colors whitespace-nowrap shrink-0 disabled:opacity-60 disabled:cursor-not-allowed"
                >
                  <ShieldAlert className="w-3 h-3 shrink-0" />
                  <span>
                    {requestingRemoteInstall
                      ? 'Enviando…'
                      : installRequestCooldown
                      ? 'Solicitado'
                      : 'Sin SYSTEM'}
                  </span>
                </button>
              )}
            {viewOnly && (
              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-[#F59E0B]/15 border border-[#F59E0B]/35 text-[10.5px] font-semibold text-[#FCD34D] whitespace-nowrap shrink-0">
                <Eye className="w-3 h-3 shrink-0" />
                Solo lectura
              </span>
            )}
            {remoteInputBlocked && !barExpanded && (
              <button
                type="button"
                onClick={handleToggleBlockRemoteInput}
                title="Entrada física remota bloqueada — clic para desbloquear"
                className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-[#EF4444]/20 border border-[#EF4444]/40 text-[10.5px] font-semibold text-[#FCA5A5] hover:bg-[#EF4444]/30 transition-colors whitespace-nowrap shrink-0"
              >
                <Ban className="w-3 h-3 shrink-0" />
                Bloqueado
              </button>
            )}
            {unreadChatCount > 0 && !barExpanded && !chatOpen && (
              <button
                type="button"
                onClick={handleToggleChat}
                title="Nuevo mensaje del equipo remoto — clic para abrir el chat"
                className="inline-flex items-center gap-1 px-2 py-0.5 rounded-full bg-[#EF4444]/20 border border-[#EF4444]/40 text-[10.5px] font-semibold text-[#FCA5A5] hover:bg-[#EF4444]/30 transition-colors whitespace-nowrap shrink-0"
              >
                <MessageSquare className="w-3 h-3 shrink-0" />
                <span>{unreadChatCount > 99 ? '99+' : unreadChatCount}</span>
              </button>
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
                  <div className="absolute left-1/2 -translate-x-1/2 top-10 w-[280px] p-3.5 rounded-2xl bg-[#141821] border border-[#2A3347] shadow-glass space-y-3 whitespace-normal">
                    <div className="flex items-center justify-between">
                      <span className="text-[11px] font-semibold uppercase tracking-wider text-[#8B949E]">
                        Modo de video
                      </span>
                      <span className="px-2 py-0.5 rounded-full bg-[#10B981]/15 border border-[#10B981]/30 font-mono text-[10px] font-semibold text-[#6EE7B7]">
                        100% Nativo
                      </span>
                    </div>

                    <div className="space-y-1.5">
                      <button
                        type="button"
                        onClick={() => selectVideoMode('h264')}
                        className={`w-full p-2.5 rounded-xl border text-left transition-colors ${
                          codec === 'H264'
                            ? 'bg-[#2F81F7]/18 border-[#2F81F7]/60 text-white'
                            : 'bg-[#0B0D11] border-[#1F2533] text-[#C9D1D9] hover:border-[#2A3347] hover:bg-[#1B202C]'
                        }`}
                      >
                        <div className="flex items-center justify-between text-[12px] font-semibold">
                          <span>Fluido GPU (H.264)</span>
                          <span className="font-mono text-[10px] text-[#6EE7B7]">30 FPS · ABR</span>
                        </div>
                        <p className="text-[10.5px] text-[#8B949E] mt-0.5">
                          30 FPS estables con bitrate adaptativo (recomendado en Internet y LAN)
                        </p>
                      </button>

                      <button
                        type="button"
                        onClick={() => selectVideoMode('lz4')}
                        className={`w-full p-2.5 rounded-xl border text-left transition-colors ${
                          codec === 'Lz4Rgba'
                            ? 'bg-[#2F81F7]/18 border-[#2F81F7]/60 text-white'
                            : 'bg-[#0B0D11] border-[#1F2533] text-[#C9D1D9] hover:border-[#2A3347] hover:bg-[#1B202C]'
                        }`}
                      >
                        <div className="flex items-center justify-between text-[12px] font-semibold">
                          <span>Nitidez nativa (LZ4)</span>
                          <span className="font-mono text-[10px] text-[#79B8FF]">30 FPS · Sin pérdida</span>
                        </div>
                        <p className="text-[10.5px] text-[#8B949E] mt-0.5">
                          Máxima nitidez pixel-perfect para texto y lectura en red rápida
                        </p>
                      </button>
                    </div>

                    <div className="pt-2.5 border-t border-[#1F2533] space-y-1.5">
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
                  <div className="absolute right-0 top-10 w-64 p-1.5 rounded-xl bg-[#141821] border border-[#2A3347] shadow-glass space-y-0.5 text-[12px] whitespace-normal">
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
                          <Icon className="w-3.5 h-3.5 text-[#79B8FF] shrink-0" />
                          <span>{item.label}</span>
                        </button>
                      );
                    })}
                    {state.remote_is_system === false && (
                      <>
                        <div className="my-1 border-t border-[#1F2533]" />
                        <button
                          type="button"
                          disabled={state.status !== 'connected' || remoteInstallBusy}
                          onClick={handleRequestRemoteInstall}
                          className="w-full flex items-center gap-2.5 px-2.5 py-2 rounded-lg text-left text-[#FCD34D] bg-[#F59E0B]/10 hover:bg-[#F59E0B]/20 border border-[#F59E0B]/30 transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
                        >
                          <ShieldAlert className="w-3.5 h-3.5 text-[#FCD34D] shrink-0" />
                          <span className="leading-snug font-medium">
                            {requestingRemoteInstall
                              ? 'Enviando solicitud...'
                              : installRequestCooldown
                              ? 'Solicitud enviada al equipo'
                              : 'Instalar servicio SYSTEM en PC remota'}
                          </span>
                        </button>
                      </>
                    )}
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
                    : 'Activar modo solo lectura (no enviar tus clics ni teclas)'
                }
                className={`h-7 w-7 rounded-full shrink-0 flex items-center justify-center transition-colors ${
                  viewOnly
                    ? 'bg-[#F59E0B]/20 text-[#FCD34D] border border-[#F59E0B]/40'
                    : 'text-[#C9D1D9] hover:text-white hover:bg-[#1B202C]'
                }`}
              >
                <Eye className="w-3.5 h-3.5" />
              </button>

              {/* Bloquear entrada física remota (1 clic, sin atajo de teclado) */}
              <button
                type="button"
                disabled={state.status !== 'connected'}
                onClick={handleToggleBlockRemoteInput}
                title={
                  remoteInputBlocked
                    ? 'Entrada física remota bloqueada — clic para desbloquear'
                    : 'Bloquear teclado y ratón físico del equipo remoto (solo tú controlas)'
                }
                className={`inline-flex items-center gap-1 h-7 px-2.5 rounded-full transition-colors whitespace-nowrap shrink-0 disabled:opacity-40 disabled:cursor-not-allowed ${
                  remoteInputBlocked
                    ? 'bg-[#EF4444]/20 text-[#FCA5A5] border border-[#EF4444]/45'
                    : 'text-[#C9D1D9] hover:text-white hover:bg-[#1B202C]'
                }`}
              >
                <Ban className="w-3.5 h-3.5 shrink-0" />
                <span className="hidden xl:inline text-[11.5px] font-medium">
                  {remoteInputBlocked ? 'Bloqueado' : 'Bloquear PC'}
                </span>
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
                  setFileDrawerOpen((v) => {
                    const next = !v;
                    if (next) setChatOpen(false);
                    return next;
                  });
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

              {/* Chat en vivo con el equipo remoto */}
              <button
                type="button"
                onClick={handleToggleChat}
                title="Chat en vivo con el equipo remoto"
                className={`relative inline-flex items-center gap-1 h-7 px-2.5 rounded-full transition-colors whitespace-nowrap shrink-0 ${
                  chatOpen
                    ? 'bg-[#2F81F7] text-white'
                    : 'text-[#C9D1D9] hover:text-white hover:bg-[#1B202C]'
                }`}
              >
                <MessageSquare className="w-3.5 h-3.5 shrink-0" />
                <span className="hidden lg:inline text-[11.5px] font-medium">Chat</span>
                {unreadChatCount > 0 && !chatOpen && (
                  <span className="min-w-[16px] h-4 px-1 rounded-full bg-[#EF4444] text-white font-mono text-[10px] font-bold inline-flex items-center justify-center leading-none">
                    {unreadChatCount > 99 ? '99+' : unreadChatCount}
                  </span>
                )}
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

        {/* Aviso flotante cuando una ventana elevada de Windows (UIPI) bloquea el control remoto */}
        {state.status === 'connected' &&
          Boolean(state.remote_uipi_blocked) &&
          !uipiDismissed && (
            <div className="relative z-10 mt-2 w-full max-w-[680px] px-3.5 py-2 rounded-xl bg-[#1A1610]/95 backdrop-blur-xl border border-[#F59E0B]/45 shadow-glass flex flex-wrap sm:flex-nowrap items-center justify-between gap-2.5 text-[11.5px]">
              <div className="flex items-center gap-2 min-w-0">
                <ShieldAlert className="w-4 h-4 text-[#FCD34D] shrink-0" />
                <span className="text-[#FEF3C7] leading-snug">
                  Ventana de Administrador bloqueada por Windows (UIPI) — este equipo remoto necesita RandyDesk instalado (SYSTEM) para controlar Administrador de tareas y UAC.
                </span>
              </div>
              <div className="flex items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  disabled={remoteInstallBusy}
                  onClick={handleRequestRemoteInstall}
                  className="h-7 px-2.5 rounded-lg bg-[#F59E0B] hover:bg-[#FBBF24] text-[#0B0D11] text-[11px] font-semibold whitespace-nowrap transition-colors disabled:opacity-60 disabled:cursor-not-allowed"
                >
                  {requestingRemoteInstall
                    ? 'Enviando...'
                    : installRequestCooldown
                    ? 'Solicitud enviada'
                    : 'Solicitar instalación en PC remota'}
                </button>
                <button
                  type="button"
                  onClick={() => setUipiDismissed(true)}
                  title="Ocultar aviso"
                  aria-label="Ocultar aviso"
                  className="h-6 w-6 rounded-md flex items-center justify-center text-[#FCD34D]/80 hover:text-[#FEF3C7] hover:bg-[#F59E0B]/20 transition-colors shrink-0"
                >
                  <X className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>
          )}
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

      {/* Overlay visual al arrastrar archivos desde Windows sobre la pantalla remota */}
      {dragOverCount !== null && state.status === 'connected' && !viewOnly && (
        <div className="pointer-events-none absolute inset-3 z-30 rounded-2xl border-2 border-dashed border-[#2F81F7] bg-[#0B0D11]/75 backdrop-blur-sm flex items-center justify-center">
          <div className="px-6 py-5 rounded-2xl bg-[#141821]/95 border border-[#2F81F7]/50 shadow-glass text-center space-y-2 max-w-[360px]">
            <div className="mx-auto w-11 h-11 rounded-xl bg-[#2F81F7]/15 border border-[#2F81F7]/40 flex items-center justify-center text-[#79B8FF]">
              <Upload className="w-5 h-5" />
            </div>
            <h3 className="text-[14.5px] font-semibold text-white">
              Suelta para enviar al equipo remoto
            </h3>
            <p className="text-[12px] text-[#8B949E]">
              {dragOverCount === 1
                ? '1 archivo'
                : `${dragOverCount} archivos`}{' '}
              →{' '}
              <span className="font-mono text-[#C9D1D9]">
                {fileDrawerOpen && remoteBrowseDir
                  ? remoteBrowseDir
                  : 'Carpeta abierta debajo o Escritorio remoto'}
              </span>
            </p>
          </div>
        </div>
      )}

      {/* Píldora flotante de progreso de archivos cuando el gestor está cerrado */}
      {!fileDrawerOpen && (state.transfers?.length ?? 0) > 0 && (
        <div
          className={`absolute bottom-4 ${
            chatOpen ? 'right-[364px]' : 'right-4'
          } z-20 w-[320px] space-y-1.5`}
        >
          {(state.transfers ?? []).map((tr) => {
            const etaText = tr.status === 'active' ? formatEta(tr.eta_secs) : '';
            const statusLabel =
              tr.status === 'done'
                ? 'Completado'
                : tr.status === 'error'
                ? 'Error'
                : tr.status === 'cancelled' || tr.status === 'canceled'
                ? 'Cancelado'
                : tr.direction === 'download'
                ? etaText
                  ? `Descargando · ${etaText}`
                  : 'Descargando'
                : etaText
                ? `Subiendo · ${etaText}`
                : 'Subiendo';

            return (
              <div
                key={`pill-${tr.transfer_id}`}
                className="px-3 py-2.5 rounded-xl bg-[#141821]/95 backdrop-blur-xl border border-[#2A3347] shadow-glass space-y-1.5"
              >
                <div className="flex items-center justify-between gap-2 text-[11.5px]">
                  <span className="font-medium text-white truncate min-w-0">
                    {tr.direction === 'download' ? '↓ ' : '↑ '}
                    {tr.file_name}
                  </span>
                  <div className="flex items-center gap-1.5 shrink-0">
                    <span className="font-mono text-[10.5px] text-[#79B8FF] whitespace-nowrap">
                      {tr.percent}% · {formatBytes(tr.speed_bps)}/s
                    </span>
                    {tr.status === 'active' && (
                      <button
                        type="button"
                        onClick={() => handleCancelTransfer(tr.transfer_id)}
                        title="Cancelar transferencia"
                        aria-label="Cancelar transferencia"
                        className="h-5 w-5 rounded-md flex items-center justify-center text-[#8B949E] hover:text-[#FCA5A5] hover:bg-[#EF4444]/15 transition-colors shrink-0"
                      >
                        <X className="w-3 h-3" />
                      </button>
                    )}
                  </div>
                </div>
                <div className="h-1.5 w-full rounded-full bg-[#0B0D11] overflow-hidden">
                  <div
                    className={`h-full rounded-full transition-all duration-150 ${
                      tr.status === 'error'
                        ? 'bg-[#EF4444]'
                        : tr.status === 'cancelled' || tr.status === 'canceled'
                        ? 'bg-[#F59E0B]'
                        : tr.status === 'done'
                        ? 'bg-[#10B981]'
                        : 'bg-[#2F81F7]'
                    }`}
                    style={{ width: `${Math.min(100, Math.max(2, tr.percent))}%` }}
                  />
                </div>
                <div className="flex items-center justify-between gap-2 font-mono text-[10px] text-[#8B949E]">
                  <span className="whitespace-nowrap">
                    {formatBytes(tr.bytes_done)} / {formatBytes(tr.total_bytes)}
                  </span>
                  <span className="whitespace-nowrap truncate">
                    {statusLabel}
                  </span>
                </div>
              </div>
            );
          })}
        </div>
      )}

      {/* Panel flotante de Chat en vivo con el equipo remoto */}
      {chatOpen && (
        <aside
          aria-label="Chat con remoto"
          onClick={(e) => e.stopPropagation()}
          onKeyDown={(e) => e.stopPropagation()}
          onKeyUp={(e) => e.stopPropagation()}
          className="absolute top-14 right-3 bottom-4 z-[25] w-[340px] max-w-[90vw] flex flex-col bg-[#0F131C]/95 backdrop-blur-xl border border-[#2A3347] rounded-2xl shadow-glass overflow-hidden"
        >
          {/* Cabecera */}
          <div className="px-3.5 py-3 border-b border-[#1F2533] flex items-center justify-between gap-2 shrink-0">
            <div className="flex items-center gap-2.5 min-w-0">
              <div className="w-7 h-7 rounded-lg bg-[#2F81F7]/15 border border-[#2F81F7]/30 flex items-center justify-center text-[#79B8FF] shrink-0">
                <MessageSquare className="w-3.5 h-3.5" />
              </div>
              <div className="min-w-0">
                <h3 className="text-[13px] font-semibold text-white leading-tight truncate">
                  Chat con remoto
                </h3>
                <div className="mt-0.5 flex items-center gap-1.5">
                  {chatUnsupported ? (
                    <span className="inline-flex items-center px-1.5 py-0.5 rounded-full bg-[#F59E0B]/15 border border-[#F59E0B]/35 text-[10px] font-medium text-[#FCD34D]">
                      Requiere v1.0.17 en remoto
                    </span>
                  ) : state.status === 'connected' ? (
                    <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded-full bg-[#10B981]/15 border border-[#10B981]/30 text-[10px] font-medium text-[#6EE7B7]">
                      <span className="w-1.5 h-1.5 rounded-full bg-[#10B981]" />
                      En vivo
                    </span>
                  ) : (
                    <span className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded-full bg-[#1B202C] border border-[#2A3347] text-[10px] font-medium text-[#9BA6B8]">
                      <span
                        className={`w-1.5 h-1.5 rounded-full ${
                          state.status === 'disconnected'
                            ? 'bg-[#EF4444]'
                            : 'bg-[#F59E0B] animate-pulse'
                        }`}
                      />
                      {state.status === 'disconnected' ? 'Desconectado' : 'Conectando...'}
                    </span>
                  )}
                </div>
              </div>
            </div>
            <button
              type="button"
              onClick={() => setChatOpen(false)}
              title="Cerrar chat"
              aria-label="Cerrar chat"
              className="h-7 w-7 rounded-lg flex items-center justify-center text-[#8B949E] hover:text-white hover:bg-[#1B202C] transition-colors shrink-0"
            >
              <X className="w-4 h-4" />
            </button>
          </div>

          {/* Lista de mensajes */}
          <div className="flex-1 min-h-0 overflow-y-auto px-3 py-3 space-y-2.5">
            {chatMessages.length === 0 ? (
              <div className="h-full flex flex-col items-center justify-center text-center px-4 py-8 text-[#8B949E] space-y-2">
                <div className="w-10 h-10 rounded-xl bg-[#1A202E] border border-[#252D3D] flex items-center justify-center text-[#79B8FF]">
                  <MessageSquare className="w-4 h-4" />
                </div>
                <p className="text-[12.5px] font-medium text-[#C9D1D9]">
                  Sin mensajes todavía
                </p>
                <p className="text-[11.5px] leading-relaxed">
                  {chatUnsupported
                    ? 'Actualiza RandyDesk a v1.0.17 en el equipo remoto para activar el chat en vivo.'
                    : 'Escribe abajo o elige un mensaje rápido para comunicarte con el cliente.'}
                </p>
              </div>
            ) : (
              chatMessages.map((msg) => {
                const timeStr = formatChatTime(msg.timestamp_unix);
                return (
                  <div
                    key={msg.id}
                    className={`flex flex-col ${msg.from_self ? 'items-end' : 'items-start'}`}
                  >
                    <div className="flex items-center gap-1.5 px-1 mb-0.5 text-[10px] text-[#8B949E]">
                      <span className="font-medium text-[#9BA6B8]">
                        {msg.from_self ? 'Tú' : msg.sender?.trim() || 'Cliente'}
                      </span>
                      {timeStr && <span className="font-mono">{timeStr}</span>}
                    </div>
                    <div
                      className={`max-w-[85%] px-3 py-2 rounded-2xl text-[12.5px] leading-snug whitespace-pre-wrap break-words ${
                        msg.from_self
                          ? 'bg-[#2563EB] text-white rounded-br-sm'
                          : 'bg-[#1A202E] text-[#E6EDF3] border border-[#263044] rounded-bl-sm'
                      }`}
                    >
                      {msg.text}
                    </div>
                  </div>
                );
              })
            )}
            <div ref={chatEndRef} />
          </div>

          {/* Chips rápidos de soporte */}
          <div className="px-3 pt-2 pb-1.5 border-t border-[#1F2533] flex flex-wrap gap-1.5 shrink-0">
            {QUICK_SUPPORT_CHIPS.map((chip) => (
              <button
                key={chip}
                type="button"
                disabled={chatDisabled}
                onClick={() => handleSendChatMessage(chip, false)}
                className="px-2 py-1 rounded-lg bg-[#161B26] hover:bg-[#1E2636] border border-[#263044] hover:border-[#2F81F7]/50 text-[10.5px] text-[#C9D1D9] hover:text-white transition-colors disabled:opacity-40 disabled:cursor-not-allowed text-left"
              >
                {chip}
              </button>
            ))}
          </div>

          {/* Entrada de texto */}
          <form
            onSubmit={(e) => {
              e.preventDefault();
              handleSendChatMessage(chatDraft, true);
            }}
            className="p-2.5 pt-1.5 flex items-center gap-2 shrink-0"
          >
            <input
              ref={chatInputRef}
              type="text"
              value={chatDraft}
              onChange={(e) => setChatDraft(e.target.value)}
              disabled={chatDisabled}
              placeholder={
                chatUnsupported
                  ? 'Requiere v1.0.17 en remoto...'
                  : 'Escribe un mensaje...'
              }
              className="flex-1 min-w-0 h-9 px-3 rounded-xl bg-[#0B0D11] border border-[#1F2533] focus:border-[#2F81F7] text-[12.5px] text-white placeholder-[#6E7681] outline-none disabled:opacity-50"
            />
            <button
              type="submit"
              disabled={chatDisabled || !chatDraft.trim()}
              title="Enviar mensaje"
              aria-label="Enviar mensaje"
              className="h-9 w-9 rounded-xl bg-[#2563EB] hover:bg-[#3B82F6] text-white flex items-center justify-center transition-colors disabled:opacity-40 disabled:cursor-not-allowed shrink-0"
            >
              <Send className="w-4 h-4" />
            </button>
          </form>
        </aside>
      )}

      {/* Gestor dual de archivos superpuesto */}
      <FileManagerDrawer
        open={fileDrawerOpen}
        sessionId={session.sessionId}
        hostTitle={session.title}
        activeTransfers={state.transfers ?? []}
        onCurrentPathChange={setRemoteBrowseDir}
        onClose={() => setFileDrawerOpen(false)}
        onToast={onToast}
      />
    </div>
  );
};
