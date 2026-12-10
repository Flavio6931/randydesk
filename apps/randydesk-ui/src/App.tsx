import React, { useCallback, useEffect, useRef, useState } from 'react';
import { ShieldAlert, X } from 'lucide-react';
import type {
  AccessIdentity,
  AppSettings,
  CodecKind,
  HostChatMessage,
  HostInfo,
  InstallStatus,
  NavSection,
  SavedHost,
  SessionState,
  SessionTabItem,
  ToastItem,
  ToastKind,
  UpdateState,
} from './types/randydesk';
import {
  applyUpdateNow,
  checkUpdateNow,
  clearHostChat,
  closeSession,
  copyText,
  deleteHost,
  getAccessMe,
  getHostChatMessages,
  getHostInfo,
  getInstallStatus,
  getPresence,
  getSettings,
  getUpdateState,
  hideToTray,
  installAppToWindows,
  installOrUpdateService,
  listHosts,
  openSession,
  saveHost,
  sendHostChatReply,
  setMinimizeToTray,
  startSystemService,
  subscribeHostChatMessage,
  toggleFavorite,
  type FramePacket,
} from './lib/tauri';
import { extractErrorMessage } from './lib/format';
import { isWebCodecsH264Supported } from './lib/h264WebCodecs';
import { TitleBar } from './components/TitleBar';
import { Sidebar } from './components/Sidebar';
import { ToastContainer } from './components/ToastContainer';
import { HostChatWidget } from './components/HostChatWidget';
import { MandatoryUpdateScreen } from './components/MandatoryUpdateScreen';
import { HostModal } from './components/modals/HostModal';
import { PasswordModal } from './components/modals/PasswordModal';
import { HostsView } from './views/HostsView';
import { AccessView } from './views/AccessView';
import { SettingsView } from './views/SettingsView';
import { SessionView } from './views/SessionView';

/** Aplicación principal RandyDesk — Obsidian Craft 2.0. */
export const App: React.FC = () => {
  const [activeTab, setActiveTab] = useState<'home' | string>('home');
  const [activeSection, setActiveSection] = useState<NavSection>('hosts');

  const [hostInfo, setHostInfo] = useState<HostInfo | null>(null);
  const [installStatus, setInstallStatus] = useState<InstallStatus | null>(null);
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [identity, setIdentity] = useState<AccessIdentity | null>(null);
  const [hosts, setHosts] = useState<SavedHost[]>([]);
  const [presence, setPresence] = useState<Record<string, boolean>>({});
  const [updateState, setUpdateState] = useState<UpdateState | null>(null);

  const [sessions, setSessions] = useState<SessionTabItem[]>([]);
  const [copiedId, setCopiedId] = useState(false);
  const [toasts, setToasts] = useState<ToastItem[]>([]);
  const [systemNoticeDismissed, setSystemNoticeDismissed] = useState(false);
  const [systemNoticeBusy, setSystemNoticeBusy] = useState(false);

  // Chat flotante de soporte para el equipo local (anfitrión)
  const [hostChatMessages, setHostChatMessages] = useState<HostChatMessage[]>([]);
  const [hostChatOpen, setHostChatOpen] = useState(false);
  const lastSeenHostChatIdRef = useRef<number>(0);
  const lastProcessedRemoteIdRef = useRef<number>(0);
  const lastProcessedRemoteSigRef = useRef<string>('');
  const hostChatInitializedRef = useRef<boolean>(false);
  const hostChatEpochRef = useRef<number>(0);
  const accessRefreshInFlightRef = useRef<boolean>(false);
  const prevIdentityRef = useRef<AccessIdentity | null>(null);

  // Modales
  const [hostModalOpen, setHostModalOpen] = useState(false);
  const [editingHost, setEditingHost] = useState<SavedHost | null>(null);
  const [prefillAddress, setPrefillAddress] = useState('');

  const [passwordModalTarget, setPasswordModalTarget] = useState<{
    address: string;
    title: string;
    codec: CodecKind;
    quality: number;
    fps: number;
  } | null>(null);

  // Registro imperativo de handlers de frames binarios por sessionId (cero re-renders por frame)
  const frameHandlersRef = useRef<Map<string, (packet: FramePacket) => void>>(new Map());
  const pendingFramesRef = useRef<Map<string, FramePacket[]>>(new Map());
  const toastSeqRef = useRef<number>(1);

  const addToast = useCallback((kind: ToastKind, message: string) => {
    const id = toastSeqRef.current++;
    setToasts((prev) => [...prev.slice(-4), { id, kind, message }]);
    window.setTimeout(() => {
      setToasts((prev) => prev.filter((t) => t.id !== id));
    }, 4200);
  }, []);

  const dismissToast = useCallback((id: number) => {
    setToasts((prev) => prev.filter((t) => t.id !== id));
  }, []);

  const registerFrameHandler = useCallback(
    (sessionId: string, handler: (packet: FramePacket) => void) => {
      frameHandlersRef.current.set(sessionId, handler);
      const queued = pendingFramesRef.current.get(sessionId);
      if (queued && queued.length > 0) {
        queued.forEach((pkt) => handler(pkt));
        pendingFramesRef.current.delete(sessionId);
      }
      return () => {
        frameHandlersRef.current.delete(sessionId);
      };
    },
    []
  );

  // Carga inicial y refresco general
  const refreshAll = useCallback(async () => {
    const [infoRes, installRes, settingsRes, hostsRes, accessRes, updRes] =
      await Promise.allSettled([
        getHostInfo(),
        getInstallStatus(),
        getSettings(),
        listHosts(),
        getAccessMe(),
        getUpdateState(),
      ]);

    if (infoRes.status === 'fulfilled') setHostInfo(infoRes.value);
    if (installRes.status === 'fulfilled') setInstallStatus(installRes.value);
    if (settingsRes.status === 'fulfilled') setSettings(settingsRes.value);
    if (hostsRes.status === 'fulfilled') setHosts(hostsRes.value);
    if (accessRes.status === 'fulfilled') {
      prevIdentityRef.current = accessRes.value;
      setIdentity(accessRes.value);
    }
    if (updRes.status === 'fulfilled') setUpdateState(updRes.value);
  }, []);

  /** Refresca la identidad y rol en el Relay sin solapar peticiones y notifica cambios en vivo. */
  const refreshIdentity = useCallback(
    async (notifyTransition = true): Promise<AccessIdentity | null> => {
      if (accessRefreshInFlightRef.current) return null;
      accessRefreshInFlightRef.current = true;
      try {
        const next = await getAccessMe();
        const prev = prevIdentityRef.current;
        prevIdentityRef.current = next;
        setIdentity(next);

        if (notifyTransition && prev) {
          if (prev.revoked && next.authenticated && !next.revoked) {
            const roleLabel = next.role === 'senior' ? 'SENIOR' : 'JUNIOR';
            addToast('success', `Tu acceso ${roleLabel} fue reactivado automáticamente.`);
          } else if (prev.authenticated && !prev.revoked && next.revoked) {
            addToast(
              'warning',
              'Tu acceso fue revocado temporalmente por un administrador Senior.'
            );
          } else if (
            prev.authenticated &&
            next.authenticated &&
            !next.revoked &&
            prev.role !== next.role &&
            next.role
          ) {
            const roleLabel = next.role === 'senior' ? 'SENIOR' : 'JUNIOR';
            addToast('info', `Tu rol se actualizó a ${roleLabel}.`);
          }
        }
        return next;
      } catch {
        return null;
      } finally {
        accessRefreshInFlightRef.current = false;
      }
    },
    [addToast]
  );

  const handleIdentityChange = useCallback((next: AccessIdentity) => {
    prevIdentityRef.current = next;
    setIdentity(next);
  }, []);

  // Sincronización automática inteligente de rol/revocación (solo cuando existe sesión/clave guardada)
  const hasSavedAccessKey = Boolean(identity?.has_saved_key);
  const isAccessRevoked = Boolean(identity?.revoked);

  useEffect(() => {
    if (!hasSavedAccessKey) return;

    const fastMode = activeSection === 'access' || isAccessRevoked;
    const pollMs = fastMode ? 6000 : 25000;

    if (activeSection === 'access') {
      refreshIdentity(true).catch(() => {});
    }

    const handleWake = () => {
      if (document.visibilityState === 'visible') {
        refreshIdentity(true).catch(() => {});
      }
    };

    const timer = window.setInterval(() => {
      if (document.visibilityState === 'visible') {
        refreshIdentity(true).catch(() => {});
      }
    }, pollMs);

    window.addEventListener('focus', handleWake);
    document.addEventListener('visibilitychange', handleWake);
    return () => {
      window.clearInterval(timer);
      window.removeEventListener('focus', handleWake);
      document.removeEventListener('visibilitychange', handleWake);
    };
  }, [hasSavedAccessKey, isAccessRevoked, activeSection, refreshIdentity]);

  useEffect(() => {
    refreshAll();
    checkUpdateNow(true).catch(() => {});

    const hostPoll = window.setInterval(() => {
      getHostInfo().then(setHostInfo).catch(() => {});
      getUpdateState().then(setUpdateState).catch(() => {});
    }, 3500);

    return () => window.clearInterval(hostPoll);
  }, [refreshAll]);

  // Sondeo de presencia en línea para equipos guardados
  useEffect(() => {
    if (hosts.length === 0) return;
    let active = true;
    const addresses = hosts.map((h) => h.address);

    const pollPresence = async () => {
      try {
        const res = await getPresence(addresses);
        if (active) setPresence(res);
      } catch {
        // Ignorar fallo transitorio de red
      }
    };

    pollPresence();
    const timer = window.setInterval(pollPresence, 10000);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [hosts]);

  /** Aplica una instantánea del historial local de chat; solo auto-abre ante mensajes remotos nuevos en vivo. */
  const applyHostChatSnapshot = useCallback(
    (list: HostChatMessage[], autoOpenOnNewRemote: boolean) => {
      const sorted = [...list].sort((a, b) => a.id - b.id);
      const isInitialBaseline = !hostChatInitializedRef.current;
      hostChatInitializedRef.current = true;

      if (!autoOpenOnNewRemote && !isInitialBaseline) {
        setHostChatMessages((prev) => {
          const byId = new Map<number, HostChatMessage>();
          for (const m of sorted) byId.set(m.id, m);
          for (const m of prev) byId.set(m.id, m);
          return Array.from(byId.values()).sort((a, b) => a.id - b.id);
        });
      } else {
        setHostChatMessages(sorted);
      }

      if (sorted.length === 0) {
        lastProcessedRemoteIdRef.current = 0;
        lastProcessedRemoteSigRef.current = '';
        lastSeenHostChatIdRef.current = 0;
        return;
      }

      const maxAnyId = sorted[sorted.length - 1].id;
      let latestRemote: HostChatMessage | null = null;
      for (const m of sorted) {
        if (m.from_remote && (!latestRemote || m.id >= latestRemote.id)) {
          latestRemote = m;
        }
      }
      const maxRemoteId = latestRemote?.id ?? 0;
      const latestRemoteSig = latestRemote
        ? `${latestRemote.id}:${latestRemote.timestamp_unix}:${latestRemote.text}`
        : '';

      // Si el servicio/hub se reinició y los IDs volvieron a empezar desde 1, reiniciar marcas locales
      const idsReset =
        maxAnyId < lastProcessedRemoteIdRef.current ||
        maxAnyId < lastSeenHostChatIdRef.current ||
        (latestRemote !== null &&
          maxRemoteId === lastProcessedRemoteIdRef.current &&
          lastProcessedRemoteSigRef.current !== '' &&
          latestRemoteSig !== lastProcessedRemoteSigRef.current);
      if (idsReset) {
        lastProcessedRemoteIdRef.current = 0;
        lastProcessedRemoteSigRef.current = '';
        lastSeenHostChatIdRef.current = 0;
      }

      if (isInitialBaseline || !autoOpenOnNewRemote) {
        if (maxRemoteId >= lastProcessedRemoteIdRef.current) {
          lastProcessedRemoteIdRef.current = maxRemoteId;
          if (latestRemoteSig) lastProcessedRemoteSigRef.current = latestRemoteSig;
        }
        lastSeenHostChatIdRef.current = Math.max(
          lastSeenHostChatIdRef.current,
          maxAnyId
        );
        return;
      }

      if (latestRemote && maxRemoteId > lastProcessedRemoteIdRef.current) {
        lastProcessedRemoteIdRef.current = maxRemoteId;
        lastProcessedRemoteSigRef.current = latestRemoteSig;
        setHostChatOpen(true);
      }
    },
    []
  );

  // Carga inicial y suscripción en tiempo real al chat entrante de soporte (equipo local)
  useEffect(() => {
    let disposed = false;
    let unlisten: (() => void) | null = null;
    const epoch = hostChatEpochRef.current;

    getHostChatMessages()
      .then((list) => {
        if (!disposed && hostChatEpochRef.current === epoch) {
          applyHostChatSnapshot(list, false);
        }
      })
      .catch(() => {});

    subscribeHostChatMessage((msg) => {
      if (disposed) return;
      hostChatInitializedRef.current = true;
      const msgSig = `${msg.id}:${msg.timestamp_unix}:${msg.text}`;
      const isSameAsLastRemote =
        msg.from_remote &&
        msg.id === lastProcessedRemoteIdRef.current &&
        msgSig === lastProcessedRemoteSigRef.current;
      const idsReset =
        msg.id < lastProcessedRemoteIdRef.current ||
        (msg.from_remote &&
          msg.id === lastProcessedRemoteIdRef.current &&
          lastProcessedRemoteSigRef.current !== '' &&
          !isSameAsLastRemote);
      if (idsReset) {
        lastProcessedRemoteIdRef.current = 0;
        lastProcessedRemoteSigRef.current = '';
        lastSeenHostChatIdRef.current = 0;
      }
      setHostChatMessages((prev) => {
        if (idsReset) return [msg];
        const exists = prev.some((m) => m.id === msg.id);
        const next = exists
          ? prev.map((m) => (m.id === msg.id ? msg : m))
          : [...prev, msg];
        return next.sort((a, b) => a.id - b.id);
      });
      if (msg.from_remote && msg.id > lastProcessedRemoteIdRef.current) {
        lastProcessedRemoteIdRef.current = msg.id;
        lastProcessedRemoteSigRef.current = msgSig;
        setHostChatOpen(true);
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
  }, [applyHostChatSnapshot]);

  // Refresco de respaldo del chat de soporte mientras haya técnicos conectados al equipo local
  useEffect(() => {
    if (!hostInfo || hostInfo.active_clients <= 0) return;
    let active = true;

    const syncHostChat = async () => {
      const epoch = hostChatEpochRef.current;
      try {
        const list = await getHostChatMessages();
        if (active && hostChatEpochRef.current === epoch) {
          applyHostChatSnapshot(list, true);
        }
      } catch {
        // Ignorar errores transitorios
      }
    };

    syncHostChat();
    const timer = window.setInterval(syncHostChat, 2500);
    return () => {
      active = false;
      window.clearInterval(timer);
    };
  }, [hostInfo?.active_clients, applyHostChatSnapshot]);

  // Marca los mensajes como vistos mientras el widget esté abierto y visible
  useEffect(() => {
    if (!hostChatOpen || activeTab !== 'home') return;
    const maxId = hostChatMessages.reduce(
      (acc, m) => (m.id > acc ? m.id : acc),
      lastSeenHostChatIdRef.current
    );
    lastSeenHostChatIdRef.current = maxId;
  }, [hostChatOpen, activeTab, hostChatMessages]);

  const unreadHostChatCount =
    hostChatOpen && activeTab === 'home'
      ? 0
      : hostChatMessages.filter(
          (m) => m.from_remote && m.id > lastSeenHostChatIdRef.current
        ).length;

  const handleToggleHostChatOpen = useCallback(
    (nextOpen: boolean) => {
      if (nextOpen) {
        const maxId = hostChatMessages.reduce(
          (acc, m) => (m.id > acc ? m.id : acc),
          lastSeenHostChatIdRef.current
        );
        lastSeenHostChatIdRef.current = maxId;
      }
      setHostChatOpen(nextOpen);
    },
    [hostChatMessages]
  );

  const handleSendHostChatReply = useCallback(
    async (text: string) => {
      try {
        await sendHostChatReply(text);
        const epoch = hostChatEpochRef.current;
        const list = await getHostChatMessages().catch(() => null);
        if (list && hostChatEpochRef.current === epoch) {
          applyHostChatSnapshot(list, true);
        }
      } catch (err) {
        addToast('error', `No se pudo enviar tu respuesta: ${extractErrorMessage(err)}`);
        throw err;
      }
    },
    [applyHostChatSnapshot, addToast]
  );

  const handleClearHostChat = useCallback(async () => {
    try {
      hostChatEpochRef.current += 1;
      await clearHostChat();
      setHostChatMessages([]);
      setHostChatOpen(false);
      lastSeenHostChatIdRef.current = 0;
      lastProcessedRemoteIdRef.current = 0;
      lastProcessedRemoteSigRef.current = '';
      addToast('info', 'Historial de chat con soporte limpiado.');
    } catch (err) {
      addToast('error', `No se pudo limpiar el chat: ${extractErrorMessage(err)}`);
    }
  }, [addToast]);

  const handleCopyLocalId = async () => {
    const idText = hostInfo?.formatted_id || hostInfo?.host_id;
    if (!idText) return;
    await copyText(idText);
    setCopiedId(true);
    addToast('success', `ID ${idText} copiado al portapapeles.`);
    window.setTimeout(() => setCopiedId(false), 1800);
  };

  const handleConnect = useCallback(
    async (opts: {
      address: string;
      title: string;
      codec: CodecKind;
      quality: number;
      fps: number;
      password?: string;
    }) => {
      if (identity && identity.require_client_auth && !identity.can_control) {
        addToast(
          'warning',
          'La política activa exige una clave válida en Roles y Accesos para controlar equipos.'
        );
        setActiveTab('home');
        setActiveSection('access');
        return;
      }

      try {
        let assignedId = '';
        const preBuffer: FramePacket[] = [];

        const res = await openSession({
          address: opts.address,
          title: opts.title,
          password: opts.password ?? '',
          codec: opts.codec,
          quality: opts.quality,
          fps: opts.fps,
          h264Passthrough: isWebCodecsH264Supported(),
          onFrame: (packet) => {
            if (!assignedId) {
              if (preBuffer.length < 4) preBuffer.push(packet);
              return;
            }
            const handler = frameHandlersRef.current.get(assignedId);
            if (handler) {
              handler(packet);
            } else {
              const list = pendingFramesRef.current.get(assignedId) ?? [];
              if (list.length < 4) {
                list.push(packet);
                pendingFramesRef.current.set(assignedId, list);
              }
            }
          },
        });

        assignedId = res.session_id;
        if (preBuffer.length > 0) {
          pendingFramesRef.current.set(assignedId, preBuffer);
        }

        const newTab: SessionTabItem = {
          sessionId: assignedId,
          address: opts.address,
          title: opts.title,
          codec: opts.codec,
          quality: opts.quality,
          fps: opts.fps,
          status: 'connecting',
          transport: 'Conectando',
          rttMs: null,
        };

        setSessions((prev) => [...prev, newTab]);
        setActiveTab(assignedId);
        listHosts().then(setHosts).catch(() => {});
      } catch (err) {
        addToast('error', `No se pudo iniciar la sesión: ${extractErrorMessage(err)}`);
      }
    },
    [identity, addToast]
  );

  const handleCloseSession = useCallback(
    async (sessionId: string) => {
      frameHandlersRef.current.delete(sessionId);
      pendingFramesRef.current.delete(sessionId);
      setSessions((prev) => prev.filter((s) => s.sessionId !== sessionId));
      setActiveTab((curr) => (curr === sessionId ? 'home' : curr));
      await closeSession(sessionId).catch(() => {});
      listHosts().then(setHosts).catch(() => {});
    },
    []
  );

  const handleReconnectWithPassword = useCallback(
    async (session: SessionTabItem, password: string) => {
      await handleCloseSession(session.sessionId);
      await handleConnect({
        address: session.address,
        title: session.title,
        codec: session.codec,
        quality: session.quality,
        fps: session.fps,
        password,
      });
    },
    [handleCloseSession, handleConnect]
  );

  const handleSessionStateSync = useCallback((sessionId: string, state: SessionState) => {
    setSessions((prev) =>
      prev.map((s) =>
        s.sessionId === sessionId
          ? {
              ...s,
              status: state.status,
              transport: state.transport,
              rttMs: state.rtt_ms,
              title: state.host_name || s.title,
            }
          : s
      )
    );
  }, []);

  const handleSaveHost = async (data: {
    id?: string | null;
    name: string;
    address: string;
    color_idx: number;
  }) => {
    await saveHost(data);
    const updated = await listHosts();
    setHosts(updated);
    addToast('success', `Equipo "${data.name}" guardado correctamente.`);
  };

  const handleDeleteHost = async (host: SavedHost) => {
    try {
      await deleteHost(host.address);
      setHosts((prev) => prev.filter((h) => h.address !== host.address));
      addToast('info', `Equipo "${host.name}" eliminado.`);
    } catch (err) {
      addToast('error', extractErrorMessage(err));
    }
  };

  const handleToggleFavorite = async (host: SavedHost) => {
    try {
      await toggleFavorite(host.address);
      setHosts((prev) =>
        prev.map((h) =>
          h.address === host.address ? { ...h, favorite: !h.favorite } : h
        )
      );
    } catch (err) {
      addToast('error', extractErrorMessage(err));
    }
  };

  const handleCheckUpdate = async () => {
    try {
      await checkUpdateNow(false);
      const next = await getUpdateState();
      setUpdateState(next);
      if (next.kind === 'up_to_date') {
        addToast('success', 'RandyDesk ya se encuentra en la última versión.');
      }
    } catch (err) {
      addToast('error', extractErrorMessage(err));
    }
  };

  const handleApplyUpdate = async () => {
    try {
      await applyUpdateNow();
      const next = await getUpdateState();
      setUpdateState(next);
    } catch (err) {
      addToast('error', extractErrorMessage(err));
    }
  };

  /** Alterna si pulsar X oculta RandyDesk en la bandeja del sistema o lo cierra por completo. */
  const handleToggleMinimizeToTray = useCallback(
    async (enabled: boolean) => {
      const prevValue = Boolean(settings?.minimize_to_tray);
      setSettings((prev) => (prev ? { ...prev, minimize_to_tray: enabled } : prev));
      try {
        const saved = await setMinimizeToTray(enabled);
        setSettings((prev) => (prev ? { ...prev, minimize_to_tray: saved } : prev));
        if (!settings) {
          getSettings().then(setSettings).catch(() => {});
        }
        addToast(
          'success',
          saved
            ? 'Al pulsar X, RandyDesk se ocultará en la bandeja del sistema (ícono R).'
            : 'Al pulsar X, RandyDesk se cerrará por completo.'
        );
      } catch (err) {
        setSettings((prev) => (prev ? { ...prev, minimize_to_tray: prevValue } : prev));
        addToast('error', `No se pudo guardar el ajuste de bandeja: ${extractErrorMessage(err)}`);
      }
    },
    [settings, addToast]
  );

  /** Oculta inmediatamente la ventana principal en la bandeja del sistema (ícono R). */
  const handleHideToTray = useCallback(() => {
    hideToTray().catch((err) => {
      addToast('error', `No se pudo enviar a la bandeja: ${extractErrorMessage(err)}`);
    });
  }, [addToast]);

  const showLocalSystemNotice =
    activeTab === 'home' &&
    hostInfo !== null &&
    !hostInfo.is_system &&
    hostInfo.service_status !== 'running' &&
    hostInfo.service_status !== 'pending' &&
    !systemNoticeDismissed;

  const needsWindowsInstall =
    !installStatus?.installed || !installStatus?.running_from_installed;
  const localSystemActionLabel = needsWindowsInstall
    ? 'Instalar en Windows'
    : hostInfo?.service_status === 'stopped'
    ? 'Iniciar servicio SYSTEM'
    : 'Activar servicio SYSTEM';

  /** Ejecuta la acción de 1 clic para instalar RandyDesk o activar el servicio local SYSTEM. */
  const handleLocalSystemNoticeAction = useCallback(async () => {
    if (!hostInfo || systemNoticeBusy) return;
    setSystemNoticeBusy(true);
    try {
      if (!installStatus?.installed || !installStatus?.running_from_installed) {
        await installAppToWindows();
        addToast(
          'success',
          'Instalando RandyDesk en Windows... La versión instalada se abrirá en unos segundos.'
        );
      } else if (hostInfo.service_status === 'stopped') {
        await startSystemService();
        await refreshAll();
        addToast('success', 'Servicio Windows SYSTEM iniciado correctamente.');
      } else {
        await installOrUpdateService();
        await refreshAll();
        addToast('success', 'Servicio Windows SYSTEM activado correctamente.');
      }
    } catch (err) {
      addToast('error', extractErrorMessage(err));
    } finally {
      setSystemNoticeBusy(false);
    }
  }, [hostInfo, installStatus, systemNoticeBusy, addToast, refreshAll]);

  return (
    <div className="h-screen w-screen flex flex-col bg-[#0B0D11] text-[#E6EDF3] overflow-hidden">
      {/* Barra de título personalizada sin bordes (42px) */}
      <TitleBar
        activeTab={activeTab}
        sessions={sessions}
        identity={identity}
        minimizeToTray={Boolean(settings?.minimize_to_tray)}
        onSelectHome={() => setActiveTab('home')}
        onSelectSession={(id) => setActiveTab(id)}
        onCloseSession={handleCloseSession}
        onClickRolePill={() => {
          setActiveTab('home');
          setActiveSection('access');
        }}
        onHideToTray={handleHideToTray}
      />

      {/* Cuerpo principal */}
      <div className="flex-1 flex min-h-0 relative overflow-hidden">
        {/* Vista Inicio (Sidebar + contenido de sección) */}
        <div className={`flex-1 flex min-h-0 ${activeTab === 'home' ? 'flex' : 'hidden'}`}>
          <Sidebar
            activeSection={activeSection}
            onSelectSection={setActiveSection}
            hostInfo={hostInfo}
            installStatus={installStatus}
            settings={settings}
            identity={identity}
            updateState={updateState}
            onCopyId={handleCopyLocalId}
            copiedId={copiedId}
            onCheckUpdate={handleCheckUpdate}
            onApplyUpdate={handleApplyUpdate}
          />

          <main className="flex-1 flex flex-col min-w-0 bg-[#0B0D11] overflow-hidden">
            {showLocalSystemNotice && (
              <div className="shrink-0 px-4 py-2.5 bg-[#F59E0B]/10 border-b border-[#F59E0B]/30 flex flex-wrap items-center justify-between gap-3">
                <div className="flex items-center gap-2.5 min-w-0 flex-1">
                  <div className="w-8 h-8 rounded-lg bg-[#F59E0B]/15 border border-[#F59E0B]/35 flex items-center justify-center shrink-0">
                    <ShieldAlert className="w-4 h-4 text-[#FCD34D]" />
                  </div>
                  <div className="min-w-0">
                    <p className="text-[12.5px] font-semibold text-[#FEF3C7] leading-snug">
                      Permisos limitados — Instala RandyDesk para control completo (SYSTEM)
                    </p>
                    <p className="text-[11.5px] text-[#FCD34D]/80 leading-snug">
                      Sin el servicio instalado, Windows bloquea el Administrador de tareas, ventanas UAC y Ctrl+Alt+Supr.
                    </p>
                  </div>
                </div>
                <div className="flex items-center gap-2 shrink-0">
                  <button
                    type="button"
                    disabled={systemNoticeBusy}
                    onClick={handleLocalSystemNoticeAction}
                    className="h-8 px-3 rounded-lg bg-[#F59E0B] hover:bg-[#FBBF24] text-[#0B0D11] text-[12px] font-semibold inline-flex items-center gap-1.5 transition-colors disabled:opacity-50 disabled:cursor-not-allowed whitespace-nowrap"
                  >
                    <span>{systemNoticeBusy ? 'Aplicando...' : localSystemActionLabel}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => setSystemNoticeDismissed(true)}
                    title="Ocultar aviso por ahora"
                    aria-label="Ocultar aviso por ahora"
                    className="h-7 w-7 rounded-lg flex items-center justify-center text-[#FCD34D]/75 hover:text-[#FEF3C7] hover:bg-[#F59E0B]/20 transition-colors shrink-0"
                  >
                    <X className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>
            )}

            {activeSection === 'hosts' && (
              <HostsView
                hosts={hosts}
                presence={presence}
                onConnect={handleConnect}
                onConnectWithPassword={(target) => setPasswordModalTarget(target)}
                onOpenAddModal={(prefill) => {
                  setEditingHost(null);
                  setPrefillAddress(prefill || '');
                  setHostModalOpen(true);
                }}
                onOpenEditModal={(host) => {
                  setEditingHost(host);
                  setPrefillAddress('');
                  setHostModalOpen(true);
                }}
                onDeleteHost={handleDeleteHost}
                onToggleFavorite={handleToggleFavorite}
              />
            )}

            {activeSection === 'access' && (
              <AccessView
                identity={identity}
                minimizeToTray={Boolean(settings?.minimize_to_tray)}
                onIdentityChange={handleIdentityChange}
                onRefreshIdentity={() => refreshIdentity(false)}
                onToggleMinimizeToTray={handleToggleMinimizeToTray}
                onHideToTray={handleHideToTray}
                onToast={addToast}
              />
            )}

            {activeSection === 'settings' && (
              <SettingsView
                hostInfo={hostInfo}
                installStatus={installStatus}
                settings={settings}
                isSenior={Boolean(identity?.is_senior)}
                minimizeToTray={Boolean(settings?.minimize_to_tray)}
                onToggleMinimizeToTray={handleToggleMinimizeToTray}
                onHideToTray={handleHideToTray}
                onRefreshAll={refreshAll}
                onToast={addToast}
              />
            )}
          </main>
        </div>

        {/* Sesiones remotas mantenidas montadas para preservar el canvas al cambiar pestañas */}
        {sessions.map((sess) => (
          <SessionView
            key={sess.sessionId}
            session={sess}
            visible={activeTab === sess.sessionId}
            registerFrameHandler={registerFrameHandler}
            onSessionStateSync={handleSessionStateSync}
            onDisconnect={handleCloseSession}
            onReconnectWithPassword={handleReconnectWithPassword}
            onToast={addToast}
          />
        ))}
      </div>

      {/* Modales */}
      <HostModal
        open={hostModalOpen}
        editingHost={editingHost}
        initialAddress={prefillAddress}
        onClose={() => setHostModalOpen(false)}
        onSave={handleSaveHost}
      />

      <PasswordModal
        open={passwordModalTarget !== null}
        hostTitle={passwordModalTarget?.title || ''}
        hostAddress={passwordModalTarget?.address || ''}
        onClose={() => setPasswordModalTarget(null)}
        onConfirm={(password) => {
          if (!passwordModalTarget) return;
          handleConnect({ ...passwordModalTarget, password });
        }}
      />

      {/* Pantalla bloqueante de actualización obligatoria */}
      {updateState?.mandatory && (
        <MandatoryUpdateScreen
          updateState={updateState}
          currentVersion={settings?.version || '1.0.0'}
          onApply={handleApplyUpdate}
          onRetryCheck={handleCheckUpdate}
        />
      )}

      {/* Widget flotante de chat para el equipo que recibe soporte */}
      {activeTab === 'home' && (hostChatMessages.length > 0 || hostChatOpen) && (
        <HostChatWidget
          messages={hostChatMessages}
          open={hostChatOpen}
          unreadCount={unreadHostChatCount}
          activeClients={hostInfo?.active_clients ?? 0}
          onToggleOpen={handleToggleHostChatOpen}
          onSendReply={handleSendHostChatReply}
          onClearHistory={handleClearHostChat}
        />
      )}

      {/* Toasts */}
      <ToastContainer toasts={toasts} onDismiss={dismissToast} />
    </div>
  );
};

export default App;
