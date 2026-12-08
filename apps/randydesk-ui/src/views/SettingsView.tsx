import React, { useCallback, useEffect, useState } from 'react';
import {
  Globe,
  Server,
  Shield,
  Copy,
  Check,
  Eye,
  EyeOff,
  Power,
  Wrench,
  Play,
  Trash2,
  RotateCcw,
  KeyRound,
  Cpu,
  Wifi,
  BookOpen,
  Lock,
  Download,
  HardDrive,
  ChevronDown,
  ChevronUp,
  RefreshCw,
  Activity,
  ArrowDownToLine,
} from 'lucide-react';
import type {
  AppSettings,
  HostInfo,
  InstallStatus,
  ServerUsage,
  ToastKind,
} from '../types/randydesk';
import {
  adminGetServerUsage,
  copyText,
  installAppToWindows,
  installOrUpdateService,
  relaunchAsAdmin,
  saveRelayUrl,
  setHostPassword,
  setHostPort,
  startSystemService,
  toggleHostRunning,
  uninstallAppFromWindows,
  uninstallSystemService,
} from '../lib/tauri';
import { extractErrorMessage, formatBytes } from '../lib/format';

interface SettingsViewProps {
  hostInfo: HostInfo | null;
  installStatus: InstallStatus | null;
  settings: AppSettings | null;
  isSenior: boolean;
  minimizeToTray: boolean;
  onToggleMinimizeToTray: (enabled: boolean) => Promise<void> | void;
  onHideToTray: () => void;
  onRefreshAll: () => Promise<void>;
  onToast: (kind: ToastKind, message: string) => void;
}

/** Calcula porcentaje de cuota usado (0-100) y color semántico compacto. */
function usagePctAndClass(used: number, limit: number): { pctLabel: string; colorClass: string } {
  const pct =
    !Number.isFinite(limit) || limit <= 0
      ? 0
      : Math.min(100, Math.max(0, (Math.max(0, used) / limit) * 100));
  const pctLabel = pct <= 0 ? '0%' : pct < 10 ? `${pct.toFixed(1)}%` : `${Math.round(pct)}%`;
  const colorClass =
    pct > 90 ? 'text-[#FCA5A5]' : pct >= 70 ? 'text-[#FCD34D]' : 'text-[#6EE7B7]';
  return { pctLabel, colorClass };
}

/** Vista Ajustes: Instalación en Windows, Conexión en la nube (avanzado solo Senior), Servicio SYSTEM y Guía. */
export const SettingsView: React.FC<SettingsViewProps> = ({
  hostInfo,
  installStatus,
  settings,
  isSenior,
  minimizeToTray,
  onToggleMinimizeToTray,
  onHideToTray,
  onRefreshAll,
  onToast,
}) => {
  const [relayInput, setRelayInput] = useState('');
  const [savingRelay, setSavingRelay] = useState(false);
  const [relayFeedback, setRelayFeedback] = useState<string | null>(null);
  const [advancedNetOpen, setAdvancedNetOpen] = useState(false);
  const [serverUsage, setServerUsage] = useState<ServerUsage | null>(null);
  const [loadingUsage, setLoadingUsage] = useState(false);

  const [pinInput, setPinInput] = useState('');
  const [showPin, setShowPin] = useState(false);
  const [savingPin, setSavingPin] = useState(false);

  const [portInput, setPortInput] = useState('21118');
  const [savingPort, setSavingPort] = useState(false);

  const [busyAction, setBusyAction] = useState<string | null>(null);
  const [copiedField, setCopiedField] = useState<string | null>(null);
  const [savingTray, setSavingTray] = useState(false);

  const handleToggleTray = async () => {
    setSavingTray(true);
    try {
      await onToggleMinimizeToTray(!minimizeToTray);
    } finally {
      setSavingTray(false);
    }
  };

  const loadServerUsage = useCallback(async () => {
    if (!isSenior) return;
    setLoadingUsage(true);
    try {
      const usage = await adminGetServerUsage();
      setServerUsage(usage);
    } catch {
      // Fallo transitorio silencioso para no interrumpir la vista Ajustes
    } finally {
      setLoadingUsage(false);
    }
  }, [isSenior]);

  useEffect(() => {
    if (isSenior) {
      loadServerUsage();
    } else {
      setServerUsage(null);
      setAdvancedNetOpen(false);
    }
  }, [isSenior, loadServerUsage]);

  useEffect(() => {
    if (settings) {
      setRelayInput(settings.relay_url || '');
    }
  }, [settings]);

  useEffect(() => {
    if (hostInfo?.port) {
      setPortInput(String(hostInfo.port));
    }
  }, [hostInfo?.port]);

  const handleCopyValue = async (key: string, value: string | null | undefined, label: string) => {
    if (!value) return;
    await copyText(value);
    setCopiedField(key);
    onToast('success', `${label} copiado al portapapeles.`);
    window.setTimeout(() => setCopiedField(null), 1800);
  };

  const handleSaveRelay = async (e: React.FormEvent) => {
    e.preventDefault();
    setSavingRelay(true);
    setRelayFeedback(null);
    try {
      const res = await saveRelayUrl(relayInput.trim());
      setRelayFeedback(res.message);
      onToast('success', res.message);
      await onRefreshAll();
    } catch (err) {
      onToast('error', `Error al guardar Relay: ${extractErrorMessage(err)}`);
    } finally {
      setSavingRelay(false);
    }
  };

  const handleSavePin = async (e: React.FormEvent) => {
    e.preventDefault();
    setSavingPin(true);
    try {
      await setHostPassword(pinInput);
      setPinInput('');
      onToast(
        'success',
        pinInput.trim()
          ? 'Contraseña / PIN de recepción actualizado.'
          : 'PIN eliminado: este equipo acepta conexiones sin contraseña local.'
      );
      await onRefreshAll();
    } catch (err) {
      onToast('error', extractErrorMessage(err));
    } finally {
      setSavingPin(false);
    }
  };

  const handleClearPin = async () => {
    setSavingPin(true);
    try {
      await setHostPassword('');
      setPinInput('');
      onToast('info', 'PIN eliminado de este equipo.');
      await onRefreshAll();
    } catch (err) {
      onToast('error', extractErrorMessage(err));
    } finally {
      setSavingPin(false);
    }
  };

  const handleSavePort = async (e: React.FormEvent) => {
    e.preventDefault();
    const parsed = Number(portInput);
    if (!Number.isInteger(parsed) || parsed < 1024 || parsed > 65535) {
      onToast('warning', 'Ingresa un puerto válido entre 1024 y 65535.');
      return;
    }
    setSavingPort(true);
    try {
      await setHostPort(parsed);
      onToast('success', `Puerto local QUIC actualizado a ${parsed}.`);
      await onRefreshAll();
    } catch (err) {
      onToast('error', extractErrorMessage(err));
    } finally {
      setSavingPort(false);
    }
  };

  const runServiceAction = async (
    key: string,
    fn: () => Promise<void>,
    successMsg: string
  ) => {
    setBusyAction(key);
    try {
      await fn();
      onToast('success', successMsg);
      await onRefreshAll();
    } catch (err) {
      onToast('error', extractErrorMessage(err));
    } finally {
      setBusyAction(null);
    }
  };

  const serviceStatusBadge = (() => {
    switch (hostInfo?.service_status) {
      case 'running':
        return {
          text: 'En ejecución',
          cls: 'bg-[#10B981]/15 text-[#6EE7B7] border-[#10B981]/30',
        };
      case 'pending':
        return {
          text: 'Pendiente',
          cls: 'bg-[#F59E0B]/15 text-[#FCD34D] border-[#F59E0B]/30',
        };
      case 'stopped':
        return {
          text: 'Detenido',
          cls: 'bg-[#1B202C] text-[#9BA6B8] border-[#2A3347]',
        };
      default:
        return {
          text: 'No instalado',
          cls: 'bg-[#EF4444]/10 text-[#FCA5A5] border-[#EF4444]/25',
        };
    }
  })();

  return (
    <div className="flex-1 overflow-y-auto p-5 space-y-4">
      <div>
        <h1 className="text-[18px] font-semibold text-white tracking-tight">Ajustes</h1>
        <p className="text-[12px] text-[#8B949E]">
          Instala RandyDesk en Windows, protege el acceso a este equipo y gestiona el servicio SYSTEM.
        </p>
      </div>

      {/* Tarjeta destacada: Instalación en Windows */}
      <section className="bg-[#141821] border border-[#1F2533] rounded-2xl p-4 shadow-card">
        <div className="flex flex-wrap items-start justify-between gap-3.5">
          <div className="flex items-start gap-3">
            <div
              className={`w-9 h-9 rounded-xl border flex items-center justify-center shrink-0 ${
                installStatus?.running_from_installed
                  ? 'bg-[#10B981]/15 border-[#10B981]/30 text-[#6EE7B7]'
                  : 'bg-[#2F81F7]/15 border-[#2F81F7]/30 text-[#79B8FF]'
              }`}
            >
              <HardDrive className="w-4 h-4" />
            </div>
            <div className="space-y-1">
              <div className="flex flex-wrap items-center gap-2">
                <h2 className="text-[14px] font-semibold text-white">
                  Instalación en Windows
                </h2>
                <span
                  className={`px-2 py-0.5 rounded-full text-[10.5px] font-semibold border ${
                    installStatus?.running_from_installed
                      ? 'bg-[#10B981]/15 text-[#6EE7B7] border-[#10B981]/30'
                      : installStatus?.installed
                      ? 'bg-[#F59E0B]/15 text-[#FCD34D] border-[#F59E0B]/30'
                      : 'bg-[#2F81F7]/15 text-[#79B8FF] border-[#2F81F7]/30'
                  }`}
                >
                  {installStatus?.running_from_installed
                    ? 'Instalado en Windows'
                    : installStatus?.installed
                    ? 'Ejecutando copia portable'
                    : 'Modo portable'}
                </span>
              </div>
              <p className="text-[12px] text-[#8B949E] max-w-2xl">
                {installStatus?.running_from_installed
                  ? 'RandyDesk está instalado en Program Files con Menú Inicio, Escritorio, Aplicaciones instaladas y actualización automática desde GitHub.'
                  : 'Instala RandyDesk fijo en Windows (Program Files, Menú Inicio, Escritorio, Aplicaciones instaladas y servicio SYSTEM) conservando las actualizaciones automáticas.'}
              </p>
              <div className="flex flex-wrap items-center gap-1.5 pt-0.5 text-[11px] text-[#8B949E]">
                <span className="font-mono px-2 py-0.5 rounded bg-[#0B0D11] border border-[#1F2533] text-[#C9D1D9]">
                  {installStatus?.install_path || 'C:\\Program Files\\RandyDesk\\RandyDesk.exe'}
                </span>
                {installStatus?.start_menu_shortcut && (
                  <span className="px-2 py-0.5 rounded bg-[#10B981]/10 border border-[#10B981]/25 text-[#6EE7B7]">
                    Menú Inicio ✓
                  </span>
                )}
                {installStatus?.desktop_shortcut && (
                  <span className="px-2 py-0.5 rounded bg-[#10B981]/10 border border-[#10B981]/25 text-[#6EE7B7]">
                    Escritorio ✓
                  </span>
                )}
                <span className="px-2 py-0.5 rounded bg-[#2F81F7]/10 border border-[#2F81F7]/25 text-[#79B8FF]">
                  Auto-actualización activa
                </span>
              </div>
            </div>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <button
              type="button"
              disabled={busyAction !== null}
              onClick={() =>
                runServiceAction(
                  'install-app',
                  installAppToWindows,
                  'Instalando RandyDesk en Windows... La versión instalada se abrirá en unos segundos.'
                )
              }
              className="h-9 px-3.5 rounded-lg bg-[#2F81F7] hover:bg-[#388BFD] text-white text-[12px] font-semibold inline-flex items-center gap-2 transition-colors disabled:opacity-50"
            >
              <Download className="w-3.5 h-3.5" />
              <span>
                {installStatus?.running_from_installed
                  ? 'Reparar / Actualizar accesos'
                  : installStatus?.installed
                  ? 'Actualizar instalación en Windows'
                  : 'Instalar en Windows'}
              </span>
            </button>

            {installStatus?.installed && (
              <button
                type="button"
                disabled={busyAction !== null}
                onClick={() =>
                  runServiceAction(
                    'uninstall-app',
                    uninstallAppFromWindows,
                    'Desinstalando RandyDesk de Windows...'
                  )
                }
                className="h-9 px-3 rounded-lg bg-[#EF4444]/10 hover:bg-[#EF4444]/20 border border-[#EF4444]/30 text-[#FCA5A5] text-[12px] font-medium inline-flex items-center gap-1.5 transition-colors disabled:opacity-50"
              >
                <Trash2 className="w-3.5 h-3.5" />
                <span>Desinstalar de Windows</span>
              </button>
            )}
          </div>
        </div>
      </section>

      {/* Conexión en la nube compacta (Relay E2E — consumo y ajustes avanzados solo Senior) */}
      <section className="bg-[#141821] border border-[#1F2533] rounded-2xl px-4 py-3 shadow-card space-y-2.5">
        <div className="flex flex-wrap items-center justify-between gap-2.5">
          <div className="flex items-center gap-2.5 min-w-0">
            <div className="w-8 h-8 rounded-lg bg-[#2F81F7]/15 border border-[#2F81F7]/30 flex items-center justify-center text-[#79B8FF] shrink-0">
              <Globe className="w-4 h-4" />
            </div>
            <div className="flex flex-wrap items-center gap-x-2 gap-y-0.5 min-w-0">
              <h2 className="text-[13.5px] font-semibold text-white">Conexión en la nube</h2>
              <span className="text-[#484F58] hidden sm:inline">·</span>
              <span className="text-[12px] text-[#8B949E]">
                Relay cifrado E2E automático
              </span>
            </div>
          </div>

          <span
            className={`px-2.5 py-0.5 rounded-full text-[11px] font-semibold border shrink-0 ${
              settings?.relay_disabled
                ? 'bg-[#1B202C] text-[#8B949E] border-[#2A3347]'
                : hostInfo?.relay_connected
                ? 'bg-[#10B981]/15 text-[#6EE7B7] border-[#10B981]/30'
                : 'bg-[#F59E0B]/15 text-[#FCD34D] border-[#F59E0B]/30'
            }`}
          >
            {settings?.relay_disabled
              ? 'Desactivado'
              : hostInfo?.relay_connected
              ? 'Conectado'
              : 'Reconectando'}
          </span>
        </div>

        {isSenior && (
          <div className="space-y-2.5 pt-0.5">
            {/* Tira compacta de 1 fila con consumo diario Cloudflare (solo Senior) */}
            <div className="flex flex-wrap items-center justify-between gap-2 px-3 py-2 rounded-xl bg-[#0B0D11] border border-[#1F2533] text-[11.5px]">
              <div className="flex flex-wrap items-center gap-x-3.5 gap-y-1 text-[#C9D1D9]">
                <span className="inline-flex items-center gap-1.5 text-[#8B949E]">
                  <Activity className="w-3.5 h-3.5 text-[#79B8FF]" />
                  <span className="font-medium text-[#E6EDF3]">Servidor hoy:</span>
                </span>
                {serverUsage ? (
                  (() => {
                    const wk = usagePctAndClass(
                      serverUsage.worker_requests_used,
                      serverUsage.worker_requests_limit
                    );
                    const dobj = usagePctAndClass(
                      serverUsage.do_requests_used,
                      serverUsage.do_requests_limit
                    );
                    return (
                      <>
                        <span>
                          Workers:{' '}
                          <strong className={`font-mono ${wk.colorClass}`}>{wk.pctLabel}</strong>
                          <span className="text-[#8B949E]">
                            {' '}
                            · Quedan {serverUsage.worker_requests_remaining.toLocaleString()}
                          </span>
                        </span>
                        <span className="text-[#30363D]">|</span>
                        <span>
                          DO:{' '}
                          <strong className={`font-mono ${dobj.colorClass}`}>
                            {dobj.pctLabel}
                          </strong>
                          <span className="text-[#8B949E]">
                            {' '}
                            · Quedan {serverUsage.do_requests_remaining.toLocaleString()}
                          </span>
                        </span>
                        <span className="text-[#30363D]">|</span>
                        <span>
                          Tráfico hoy:{' '}
                          <strong className="font-mono text-white">
                            {formatBytes(serverUsage.relay_bytes_today)}
                          </strong>
                        </span>
                      </>
                    );
                  })()
                ) : (
                  <span className="text-[#8B949E]">
                    {loadingUsage ? 'Consultando consumo...' : 'Sin datos de consumo disponibles'}
                  </span>
                )}
              </div>

              <button
                type="button"
                disabled={loadingUsage}
                onClick={loadServerUsage}
                title="Actualizar consumo del servidor"
                className="p-1 rounded-md bg-[#1B202C] hover:bg-[#232A3A] border border-[#252D3D] text-[#8B949E] hover:text-white transition-colors disabled:opacity-50 shrink-0"
              >
                <RefreshCw className={`w-3.5 h-3.5 ${loadingUsage ? 'animate-spin' : ''}`} />
              </button>
            </div>

            {/* Acordeón colapsado: Red y Relay avanzado [SENIOR] (incluye Puerto QUIC UDP) */}
            <button
              type="button"
              onClick={() => setAdvancedNetOpen((v) => !v)}
              className="w-full flex items-center justify-between gap-2 px-3 py-2 rounded-xl bg-[#0B0D11] hover:bg-[#10141D] border border-[#1F2533] text-[12px] font-medium text-[#C9D1D9] transition-colors"
            >
              <span className="inline-flex items-center gap-2">
                <span>Red y Relay avanzado</span>
                <span className="px-1.5 py-0.5 rounded bg-[#2F81F7]/15 border border-[#2F81F7]/30 text-[10px] font-semibold text-[#79B8FF]">
                  SENIOR
                </span>
              </span>
              {advancedNetOpen ? (
                <ChevronUp className="w-4 h-4 text-[#8B949E]" />
              ) : (
                <ChevronDown className="w-4 h-4 text-[#8B949E]" />
              )}
            </button>

            {advancedNetOpen && (
              <div className="space-y-4 pt-1">
                <form onSubmit={handleSaveRelay} className="space-y-2.5">
                  <div className="space-y-1">
                    <label className="block text-[12px] font-medium text-[#C9D1D9]">
                      URL del servidor WebSocket (wss://)
                    </label>
                    <input
                      type="text"
                      value={relayInput}
                      onChange={(e) => setRelayInput(e.target.value)}
                      placeholder="wss://randydesk-relay... (vacío para solo LAN/P2P)"
                      className="w-full h-9 px-3 rounded-lg bg-[#0B0D11] border border-[#1F2533] focus:border-[#2F81F7] font-mono text-[12.5px] text-white placeholder-[#6E7681] outline-none"
                    />
                  </div>

                  <div className="flex flex-wrap items-center justify-between gap-2">
                    <div className="flex items-center gap-2">
                      {settings?.default_relay_url && (
                        <button
                          type="button"
                          onClick={() => setRelayInput(settings.default_relay_url)}
                          className="inline-flex items-center gap-1 h-8 px-2.5 rounded-lg bg-[#1B202C] hover:bg-[#232A3A] border border-[#252D3D] text-[11.5px] text-[#C9D1D9]"
                        >
                          <RotateCcw className="w-3 h-3" />
                          <span>Usar oficial</span>
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={() => setRelayInput('')}
                        className="h-8 px-2.5 rounded-lg bg-[#1B202C] hover:bg-[#232A3A] border border-[#252D3D] text-[11.5px] text-[#8B949E] hover:text-white"
                      >
                        Solo LAN
                      </button>
                    </div>

                    <button
                      type="submit"
                      disabled={savingRelay}
                      className="h-8 px-3.5 rounded-lg bg-[#2F81F7] hover:bg-[#3B8CFF] disabled:opacity-45 text-[12px] font-semibold text-white transition-colors"
                    >
                      {savingRelay ? 'Guardando...' : 'Guardar Relay'}
                    </button>
                  </div>
                </form>

                {relayFeedback && (
                  <div className="px-3 py-2 rounded-lg bg-[#10B981]/10 border border-[#10B981]/25 text-[12px] text-[#6EE7B7]">
                    {relayFeedback}
                  </div>
                )}

                {/* Puerto local QUIC (UDP) — restringido al acordeón avanzado Senior */}
                <form
                  onSubmit={handleSavePort}
                  className="pt-3 border-t border-[#1F2533] flex flex-wrap items-end justify-between gap-3"
                >
                  <div className="space-y-1 flex-1 min-w-[180px]">
                    <label className="block text-[12px] font-medium text-[#C9D1D9]">
                      Puerto local QUIC (UDP)
                    </label>
                    <input
                      type="number"
                      min={1024}
                      max={65535}
                      value={portInput}
                      onChange={(e) => setPortInput(e.target.value)}
                      className="w-full h-9 px-3 rounded-lg bg-[#0B0D11] border border-[#1F2533] focus:border-[#2F81F7] font-mono text-[12.5px] text-white outline-none"
                    />
                  </div>
                  <button
                    type="submit"
                    disabled={savingPort}
                    className="h-9 px-4 rounded-lg bg-[#1B202C] hover:bg-[#232A3A] border border-[#2A3347] text-[12px] font-semibold text-[#E6EDF3] transition-colors"
                  >
                    {savingPort ? 'Aplicando...' : 'Aplicar puerto'}
                  </button>
                </form>

                {/* Datos de red e identidad TLS */}
                <div className="pt-3 border-t border-[#1F2533] space-y-2">
                  <h3 className="text-[11.5px] font-semibold uppercase tracking-wider text-[#8B949E]">
                    Identidad de red de este equipo
                  </h3>

                  <div className="grid grid-cols-1 md:grid-cols-3 gap-2">
                    {[
                      {
                        key: 'lan',
                        label: 'IP LAN local',
                        value: hostInfo?.lan_ip || 'No detectada',
                      },
                      {
                        key: 'ts',
                        label: 'IP Tailscale',
                        value: hostInfo?.tailscale_ip || 'No detectada',
                      },
                      {
                        key: 'tls',
                        label: 'Huella TLS (SHA-256)',
                        value: hostInfo?.fingerprint_sha256 || 'No disponible',
                      },
                    ].map((row) => {
                      const hasValue =
                        row.value !== 'No detectada' && row.value !== 'No disponible';
                      return (
                        <div
                          key={row.key}
                          className="flex items-center justify-between gap-2 px-3 py-2 rounded-lg bg-[#0B0D11] border border-[#1F2533]"
                        >
                          <div className="min-w-0">
                            <div className="text-[11px] text-[#6E7681]">{row.label}</div>
                            <div
                              data-selectable="true"
                              className="font-mono text-[12px] text-[#E6EDF3] truncate"
                            >
                              {row.value}
                            </div>
                          </div>
                          {hasValue && (
                            <button
                              type="button"
                              onClick={() => handleCopyValue(row.key, row.value, row.label)}
                              className="p-1.5 rounded-md bg-[#1B202C] hover:bg-[#2F81F7] text-[#C9D1D9] hover:text-white transition-colors shrink-0"
                              title={`Copiar ${row.label}`}
                            >
                              {copiedField === row.key ? (
                                <Check className="w-3.5 h-3.5 text-[#10B981]" />
                              ) : (
                                <Copy className="w-3.5 h-3.5" />
                              )}
                            </button>
                          )}
                        </div>
                      );
                    })}
                  </div>
                </div>
              </div>
            )}
          </div>
        )}
      </section>

      {/* Servicio Windows SYSTEM + PIN local (compacto, sin puerto UDP) */}
      <section className="bg-[#141821] border border-[#1F2533] rounded-2xl p-4 shadow-card space-y-3.5">
        <div className="flex items-start justify-between gap-3">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-xl bg-[#10B981]/15 border border-[#10B981]/30 flex items-center justify-center text-[#6EE7B7] shrink-0">
              <Server className="w-4 h-4" />
            </div>
            <div>
              <h2 className="text-[14px] font-semibold text-white">Servicio Windows SYSTEM</h2>
              <p className="text-[12px] text-[#8B949E]">
                Permite controlar ventanas UAC, pantalla de bloqueo y Ctrl+Alt+Supr.
              </p>
            </div>
          </div>
          <span
            className={`px-2.5 py-0.5 rounded-full text-[11px] font-semibold border shrink-0 ${serviceStatusBadge.cls}`}
          >
            {serviceStatusBadge.text}
          </span>
        </div>

        {/* Estado de recepción y controles principales */}
        <div className="p-3 rounded-xl bg-[#0B0D11] border border-[#1F2533] flex flex-wrap items-center justify-between gap-3">
          <div className="space-y-0.5">
            <div className="flex items-center gap-2 text-[13px] font-medium text-white">
              <span>Recepción remota</span>
              {hostInfo?.service_on_demand && (
                <span className="px-1.5 py-0.5 rounded bg-[#1B202C] border border-[#252D3D] text-[10px] font-mono text-[#9BA6B8]">
                  Bajo demanda
                </span>
              )}
            </div>
            <p className="text-[11.5px] text-[#8B949E]">
              {hostInfo?.status_msg ||
                (hostInfo?.running
                  ? 'Escuchando conexiones entrantes en segundo plano.'
                  : 'Recepción pausada en este equipo.')}
            </p>
          </div>
          <button
            type="button"
            disabled={busyAction !== null}
            onClick={() =>
              runServiceAction(
                'toggle',
                () => toggleHostRunning(!hostInfo?.running),
                hostInfo?.running
                  ? 'Recepción detenida en este equipo.'
                  : 'Recepción activada y lista para conexiones.'
              )
            }
            className={`inline-flex items-center gap-1.5 h-8 px-3 rounded-lg text-[12px] font-semibold transition-colors disabled:opacity-50 ${
              hostInfo?.running
                ? 'bg-[#EF4444]/15 hover:bg-[#EF4444]/25 border border-[#EF4444]/35 text-[#FCA5A5]'
                : 'bg-[#10B981] hover:bg-[#059669] text-[#051B14]'
            }`}
          >
            <Power className="w-3.5 h-3.5" />
            <span>{hostInfo?.running ? 'Detener recepción' : 'Activar recepción'}</span>
          </button>
        </div>

        {/* Comportamiento en bandeja del sistema al cerrar (X) */}
        <div className="p-3 rounded-xl bg-[#0B0D11] border border-[#1F2533] flex flex-wrap items-center justify-between gap-3">
          <div className="space-y-0.5 min-w-[200px] flex-1">
            <div className="text-[13px] font-medium text-white">
              Mantener en bandeja al cerrar (X)
            </div>
            <p className="text-[11.5px] text-[#8B949E]">
              Deja RandyDesk activo en el ícono R (clic derecho en R → Salir para cerrar).
            </p>
          </div>
          <div className="flex items-center gap-2.5 shrink-0">
            <button
              type="button"
              onClick={onHideToTray}
              className="inline-flex items-center gap-1.5 h-7 px-2.5 rounded-lg bg-[#1B202C] hover:bg-[#232A3A] border border-[#252D3D] hover:border-[#2F81F7]/45 text-[11.5px] font-medium text-[#C9D1D9] hover:text-white transition-colors"
            >
              <ArrowDownToLine className="w-3 h-3 text-[#79B8FF]" />
              <span>Enviar a bandeja</span>
            </button>
            <button
              type="button"
              role="switch"
              aria-checked={minimizeToTray}
              aria-label="Mantener en bandeja al cerrar (X)"
              disabled={savingTray}
              onClick={handleToggleTray}
              className={`relative inline-flex h-6 w-11 shrink-0 cursor-pointer items-center rounded-full border transition-colors duration-200 disabled:opacity-50 ${
                minimizeToTray
                  ? 'bg-[#2F81F7] border-[#3B8CFF]'
                  : 'bg-[#1B202C] border-[#2A3347]'
              }`}
            >
              <span
                className={`pointer-events-none inline-block h-4 w-4 transform rounded-full bg-white shadow transition-transform duration-200 ${
                  minimizeToTray ? 'translate-x-[22px]' : 'translate-x-[3px]'
                }`}
              />
            </button>
          </div>
        </div>

        {/* Botonera del servicio SYSTEM */}
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            disabled={busyAction !== null}
            onClick={() =>
              runServiceAction(
                'install',
                installOrUpdateService,
                'Servicio RandyDeskService instalado/actualizado.'
              )
            }
            className="inline-flex items-center gap-1.5 h-8 px-3 rounded-lg bg-[#2F81F7] hover:bg-[#3B8CFF] disabled:opacity-50 text-[12px] font-semibold text-white transition-colors"
          >
            <Wrench className="w-3.5 h-3.5" />
            <span>
              {hostInfo?.service_needs_update
                ? 'Actualizar servicio'
                : 'Instalar / Actualizar servicio'}
            </span>
          </button>

          {hostInfo?.service_status !== 'not_installed' &&
            hostInfo?.service_status !== 'running' && (
              <button
                type="button"
                disabled={busyAction !== null}
                onClick={() =>
                  runServiceAction('start', startSystemService, 'Servicio SYSTEM iniciado.')
                }
                className="inline-flex items-center gap-1.5 h-8 px-3 rounded-lg bg-[#10B981]/15 hover:bg-[#10B981]/25 border border-[#10B981]/35 text-[12px] font-semibold text-[#6EE7B7] transition-colors disabled:opacity-50"
              >
                <Play className="w-3.5 h-3.5" />
                <span>Iniciar servicio</span>
              </button>
            )}

          {hostInfo?.service_status !== 'not_installed' && (
            <button
              type="button"
              disabled={busyAction !== null}
              onClick={() =>
                runServiceAction(
                  'uninstall',
                  uninstallSystemService,
                  'Servicio SYSTEM desinstalado.'
                )
              }
              className="inline-flex items-center gap-1.5 h-8 px-3 rounded-lg bg-[#1B202C] hover:bg-[#EF4444]/15 border border-[#2A3347] hover:border-[#EF4444]/35 text-[12px] font-medium text-[#C9D1D9] hover:text-[#FCA5A5] transition-colors disabled:opacity-50"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>Desinstalar</span>
            </button>
          )}

          {hostInfo && !hostInfo.is_elevated && (
            <button
              type="button"
              disabled={busyAction !== null}
              onClick={() =>
                runServiceAction(
                  'admin',
                  relaunchAsAdmin,
                  'Solicitando elevación de Administrador...'
                )
              }
              className="inline-flex items-center gap-1.5 h-8 px-3 rounded-lg bg-[#F59E0B]/15 hover:bg-[#F59E0B]/25 border border-[#F59E0B]/35 text-[12px] font-semibold text-[#FCD34D] transition-colors disabled:opacity-50"
            >
              <Shield className="w-3.5 h-3.5" />
              <span>Reiniciar como Administrador</span>
            </button>
          )}
        </div>

        {/* Editor de PIN / Contraseña local */}
        <form onSubmit={handleSavePin} className="pt-3 border-t border-[#1F2533] space-y-2">
          <div className="flex items-center justify-between">
            <label className="text-[12px] font-medium text-[#C9D1D9] flex items-center gap-1.5">
              <KeyRound className="w-3.5 h-3.5 text-[#F59E0B]" />
              <span>Contraseña / PIN de acceso local</span>
            </label>
            <span className="text-[11px] text-[#8B949E]">
              {hostInfo?.has_password ? 'PIN configurado' : 'Sin PIN activo'}
            </span>
          </div>
          <div className="flex items-center gap-2">
            <div className="relative flex-1">
              <input
                type={showPin ? 'text' : 'password'}
                value={pinInput}
                onChange={(e) => setPinInput(e.target.value)}
                placeholder="Nueva contraseña o PIN para este equipo"
                className="w-full h-9 pl-3 pr-9 rounded-lg bg-[#0B0D11] border border-[#1F2533] focus:border-[#2F81F7] text-[12.5px] text-white placeholder-[#6E7681] outline-none"
              />
              <button
                type="button"
                onClick={() => setShowPin((v) => !v)}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 text-[#6E7681] hover:text-white"
              >
                {showPin ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />}
              </button>
            </div>
            <button
              type="submit"
              disabled={savingPin || !pinInput.trim()}
              className="h-9 px-3.5 rounded-lg bg-[#1B202C] hover:bg-[#2F81F7] disabled:opacity-45 border border-[#2A3347] text-[12px] font-semibold text-white transition-colors"
            >
              Guardar PIN
            </button>
            {hostInfo?.has_password && (
              <button
                type="button"
                disabled={savingPin}
                onClick={handleClearPin}
                className="h-9 px-2.5 rounded-lg bg-[#1B202C] hover:bg-[#EF4444]/15 border border-[#2A3347] text-[12px] text-[#8B949E] hover:text-[#FCA5A5] transition-colors"
              >
                Quitar
              </button>
            )}
          </div>
        </form>
      </section>

      {/* Guía rápida */}
      <section className="bg-[#141821] border border-[#1F2533] rounded-2xl p-4 shadow-card space-y-3">
        <div className="flex items-center gap-2">
          <BookOpen className="w-4 h-4 text-[#2F81F7]" />
          <h2 className="text-[14px] font-semibold text-white">Guía rápida</h2>
        </div>

        <div className="grid grid-cols-1 md:grid-cols-2 xl:grid-cols-4 gap-3">
          {[
            {
              icon: Wifi,
              title: 'Promoción automática P2P',
              body: 'Las sesiones por ID intentan conexión directa QUIC/STUN y caen automáticamente a Relay E2E si hay NAT estricto.',
            },
            {
              icon: Cpu,
              title: 'Servicio SYSTEM bajo demanda',
              body: 'Al instalar el servicio Windows, RandyDesk lo enciende al abrir la app y lo detiene al cerrar para consumir cero recursos.',
            },
            {
              icon: Lock,
              title: 'Privacidad E2E real',
              body: 'Video, audio, teclado y archivos viajan cifrados con X25519 + ChaCha20-Poly1305; el Relay nunca ve tus datos.',
            },
            {
              icon: Shield,
              title: 'Control de accesos Senior',
              body: 'Desde Roles y Accesos puedes emitir llaves Junior o Senior, revocarlas al instante y auditar su último uso.',
            },
          ].map((tip) => {
            const Icon = tip.icon;
            return (
              <div
                key={tip.title}
                className="p-3.5 rounded-xl bg-[#0B0D11] border border-[#1F2533] space-y-1.5"
              >
                <div className="flex items-center gap-2 text-[12.5px] font-semibold text-[#E6EDF3]">
                  <Icon className="w-3.5 h-3.5 text-[#79B8FF] shrink-0" />
                  <span>{tip.title}</span>
                </div>
                <p className="text-[11.5px] text-[#8B949E] leading-relaxed">{tip.body}</p>
              </div>
            );
          })}
        </div>
      </section>
    </div>
  );
};
