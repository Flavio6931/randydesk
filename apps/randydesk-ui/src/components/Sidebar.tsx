import React from 'react';
import {
  Monitor,
  ShieldCheck,
  Settings,
  Copy,
  Check,
  Lock,
  RefreshCw,
  ArrowUpCircle,
  Users,
  Wifi,
  Cpu,
  Download,
} from 'lucide-react';
import type {
  AccessIdentity,
  AppSettings,
  HostInfo,
  InstallStatus,
  NavSection,
  UpdateState,
} from '../types/randydesk';

interface SidebarProps {
  activeSection: NavSection;
  onSelectSection: (section: NavSection) => void;
  hostInfo: HostInfo | null;
  installStatus: InstallStatus | null;
  settings: AppSettings | null;
  identity: AccessIdentity | null;
  updateState: UpdateState | null;
  onCopyId: () => void;
  copiedId: boolean;
  onCheckUpdate: () => void;
  onApplyUpdate: () => void;
}

/** Barra lateral izquierda fija (264px): tarjeta Este equipo, navegación y pie con actualizador. */
export const Sidebar: React.FC<SidebarProps> = ({
  activeSection,
  onSelectSection,
  hostInfo,
  installStatus,
  settings,
  identity,
  updateState,
  onCopyId,
  copiedId,
  onCheckUpdate,
  onApplyUpdate,
}) => {
  const isOnline = Boolean(hostInfo?.running);
  const isSystem = Boolean(hostInfo?.is_system || hostInfo?.service_status === 'running');
  const relayOn = Boolean(hostInfo?.relay_connected);
  const hasPin = Boolean(hostInfo?.has_password);
  const activeClients = hostInfo?.active_clients ?? 0;

  const navRoleText = !identity || !identity.authenticated || identity.revoked || !identity.role
    ? 'SIN CLAVE'
    : identity.role === 'senior'
    ? 'SENIOR'
    : 'JUNIOR';

  const navRoleClass = !identity || !identity.authenticated || identity.revoked || !identity.role
    ? 'bg-[#1B202C] text-[#8B949E] border-[#252D3D]'
    : identity.role === 'senior'
    ? 'bg-[#2F81F7]/15 text-[#79B8FF] border-[#2F81F7]/30'
    : 'bg-[#10B981]/15 text-[#6EE7B7] border-[#10B981]/30';

  const navItems: Array<{
    id: NavSection;
    label: string;
    icon: React.ComponentType<{ className?: string }>;
    badge?: React.ReactNode;
  }> = [
    { id: 'hosts', label: 'Equipos', icon: Monitor },
    {
      id: 'access',
      label: 'Roles y Accesos',
      icon: ShieldCheck,
      badge: (
        <span
          className={`px-1.5 py-0.5 text-[10px] font-semibold rounded border tracking-wide ${navRoleClass}`}
        >
          {navRoleText}
        </span>
      ),
    },
    { id: 'settings', label: 'Ajustes', icon: Settings },
  ];

  const renderUpdateStatus = () => {
    if (!updateState || updateState.kind === 'idle' || updateState.kind === 'up_to_date') {
      return (
        <button
          type="button"
          onClick={onCheckUpdate}
          className="flex items-center gap-1.5 text-[11px] text-[#8B949E] hover:text-[#E6EDF3] transition-colors"
          title="Buscar actualizaciones en GitHub"
        >
          <RefreshCw className="w-3 h-3" />
          <span>{updateState?.kind === 'up_to_date' ? 'Al día' : 'Buscar act.'}</span>
        </button>
      );
    }

    if (updateState.kind === 'checking') {
      return (
        <span className="flex items-center gap-1.5 text-[11px] text-[#79B8FF]">
          <RefreshCw className="w-3 h-3 animate-spin" />
          <span>Buscando...</span>
        </span>
      );
    }

    if (updateState.kind === 'available') {
      return (
        <button
          type="button"
          onClick={onApplyUpdate}
          className="flex items-center gap-1.5 text-[11px] font-medium text-[#F59E0B] hover:text-[#FBBF24] transition-colors"
        >
          <ArrowUpCircle className="w-3.5 h-3.5" />
          <span>Actualizar a v{updateState.version}</span>
        </button>
      );
    }

    if (updateState.kind === 'downloading' || updateState.kind === 'applying') {
      return (
        <span className="flex items-center gap-1.5 text-[11px] text-[#2F81F7]">
          <RefreshCw className="w-3 h-3 animate-spin" />
          <span>
            {updateState.kind === 'downloading'
              ? `Descargando ${Math.round(updateState.percent ?? 0)}%`
              : 'Aplicando...'}
          </span>
        </span>
      );
    }

    return (
      <button
        type="button"
        onClick={onCheckUpdate}
        className="flex items-center gap-1.5 text-[11px] text-[#EF4444] hover:text-[#FCA5A5]"
        title={updateState.error || 'Error al comprobar actualizaciones'}
      >
        <RefreshCw className="w-3 h-3" />
        <span>Reintentar act.</span>
      </button>
    );
  };

  return (
    <aside className="w-[264px] shrink-0 bg-[#101319] border-r border-[#1F2533] flex flex-col justify-between p-3.5 select-none">
      <div className="space-y-4">
        {/* Tarjeta fija: Este equipo */}
        <div className="bg-[#141821] border border-[#1F2533] rounded-xl p-3.5 shadow-card relative overflow-hidden">
          <div className="absolute inset-x-0 top-0 h-[1px] bg-gradient-to-r from-transparent via-[#2F81F7]/40 to-transparent" />

          <div className="flex items-center justify-between mb-2">
            <span className="text-[11px] font-semibold uppercase tracking-wider text-[#8B949E]">
              Este equipo
            </span>
            <span
              className={`inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[11px] font-medium ${
                isOnline
                  ? 'bg-[#10B981]/15 text-[#6EE7B7] border border-[#10B981]/30'
                  : 'bg-[#1B202C] text-[#8B949E] border border-[#252D3D]'
              }`}
            >
              <span
                className={`w-1.5 h-1.5 rounded-full ${
                  isOnline ? 'bg-[#10B981]' : 'bg-[#6E7681]'
                }`}
              />
              {isOnline ? 'En línea' : 'Detenido'}
            </span>
          </div>

          {/* ID Monoespaciado + botón copiar */}
          <div className="flex items-center justify-between gap-2 bg-[#0B0D11] border border-[#1F2533] rounded-lg px-3 py-2 mb-3">
            <span
              data-selectable="true"
              className="font-mono text-[19px] font-bold tracking-[0.08em] text-white"
            >
              {hostInfo?.formatted_id || '--- --- ---'}
            </span>
            <button
              type="button"
              onClick={onCopyId}
              title="Copiar ID de este equipo"
              className="p-1.5 rounded-md bg-[#1B202C] hover:bg-[#2F81F7] text-[#C9D1D9] hover:text-white transition-all shrink-0"
            >
              {copiedId ? (
                <Check className="w-3.5 h-3.5 text-[#10B981]" />
              ) : (
                <Copy className="w-3.5 h-3.5" />
              )}
            </button>
          </div>

          {/* Insignias de estado del host */}
          <div className="flex flex-wrap gap-1.5">
            {isSystem && (
              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[10px] font-semibold bg-[#2F81F7]/15 text-[#79B8FF] border border-[#2F81F7]/25">
                <Cpu className="w-2.5 h-2.5" />
                SYSTEM
              </span>
            )}
            {relayOn && (
              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[10px] font-semibold bg-[#10B981]/12 text-[#6EE7B7] border border-[#10B981]/25">
                <Wifi className="w-2.5 h-2.5" />
                Relay E2E
              </span>
            )}
            {hasPin && (
              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[10px] font-semibold bg-[#F59E0B]/12 text-[#FCD34D] border border-[#F59E0B]/25">
                <Lock className="w-2.5 h-2.5" />
                PIN
              </span>
            )}
            {activeClients > 0 && (
              <span className="inline-flex items-center gap-1 px-2 py-0.5 rounded-md text-[10px] font-semibold bg-[#EF4444]/15 text-[#FCA5A5] border border-[#EF4444]/25">
                <Users className="w-2.5 h-2.5" />
                {activeClients} conectado{activeClients > 1 ? 's' : ''}
              </span>
            )}
          </div>

          {hostInfo?.service_needs_update && (
            <button
              type="button"
              onClick={() => onSelectSection('settings')}
              className="mt-2.5 w-full text-left px-2.5 py-1.5 rounded-md bg-[#F59E0B]/10 border border-[#F59E0B]/25 text-[11px] text-[#FCD34D] hover:bg-[#F59E0B]/15 transition-colors"
            >
              Servicio SYSTEM requiere actualización →
            </button>
          )}

          {installStatus && !installStatus.running_from_installed && (
            <button
              type="button"
              onClick={() => onSelectSection('settings')}
              className="mt-2.5 w-full flex items-center justify-between px-2.5 py-1.5 rounded-md bg-[#2F81F7]/12 border border-[#2F81F7]/30 text-[11px] font-medium text-[#79B8FF] hover:bg-[#2F81F7]/20 transition-colors"
            >
              <span className="inline-flex items-center gap-1.5">
                <Download className="w-3 h-3" />
                {installStatus.installed ? 'Abrir versión instalada' : 'Instalar en Windows'}
              </span>
              <span>→</span>
            </button>
          )}
        </div>

        {/* Navegación vertical */}
        <nav className="space-y-1">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = activeSection === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => onSelectSection(item.id)}
                className={`w-full flex items-center justify-between px-3 py-2.5 rounded-lg text-[13px] font-medium transition-all ${
                  active
                    ? 'bg-[#1B202C] text-white border border-[#2A3347] shadow-sm'
                    : 'text-[#8B949E] hover:text-[#E6EDF3] hover:bg-[#141821] border border-transparent'
                }`}
              >
                <span className="flex items-center gap-2.5">
                  <Icon
                    className={`w-4 h-4 ${active ? 'text-[#2F81F7]' : 'text-[#6E7681]'}`}
                  />
                  <span>{item.label}</span>
                </span>
                {item.badge}
              </button>
            );
          })}
        </nav>
      </div>

      {/* Pie de barra lateral: versión, actualizador y E2E */}
      <div className="pt-3 border-t border-[#1F2533] space-y-2">
        <div className="flex items-center justify-between">
          <span className="text-[12px] font-medium text-[#C9D1D9]">
            RandyDesk v{settings?.version || '1.0.0'}
          </span>
          <span
            title="Cifrado de extremo a extremo X25519 + ChaCha20-Poly1305"
            className="inline-flex items-center gap-1 px-1.5 py-0.5 rounded bg-[#10B981]/10 border border-[#10B981]/25 text-[10px] font-mono font-semibold text-[#6EE7B7]"
          >
            <Lock className="w-2.5 h-2.5" />
            E2E
          </span>
        </div>
        <div className="flex items-center justify-between">{renderUpdateStatus()}</div>
      </div>
    </aside>
  );
};
