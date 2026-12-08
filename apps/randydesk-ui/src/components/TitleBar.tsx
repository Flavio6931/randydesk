import React, { useEffect, useState } from 'react';
import {
  ArrowDownToLine,
  Home,
  Minus,
  Square,
  Copy,
  X,
  ShieldCheck,
  Shield,
  KeyRound,
} from 'lucide-react';
import type { AccessIdentity, SessionTabItem } from '../types/randydesk';
import { windowApi } from '../lib/tauri';

interface TitleBarProps {
  activeTab: 'home' | string;
  sessions: SessionTabItem[];
  identity: AccessIdentity | null;
  minimizeToTray: boolean;
  onSelectHome: () => void;
  onSelectSession: (sessionId: string) => void;
  onCloseSession: (sessionId: string) => void;
  onClickRolePill: () => void;
  onHideToTray: () => void;
}

/** Barra de título personalizada sin bordes (42px) con pestañas de sesión, rol y controles nativos. */
export const TitleBar: React.FC<TitleBarProps> = ({
  activeTab,
  sessions,
  identity,
  minimizeToTray,
  onSelectHome,
  onSelectSession,
  onCloseSession,
  onClickRolePill,
  onHideToTray,
}) => {
  const [maximized, setMaximized] = useState(false);

  useEffect(() => {
    windowApi.isMaximized().then(setMaximized).catch(() => {});
  }, []);

  const handleToggleMaximize = async () => {
    const next = await windowApi.toggleMaximize().catch(() => !maximized);
    setMaximized(next);
  };

  const roleBadge = (() => {
    if (!identity || !identity.authenticated || identity.revoked || !identity.role) {
      return {
        label: identity?.revoked ? 'REVOCADA' : 'SIN CLAVE',
        cls: identity?.revoked
          ? 'bg-[#EF4444]/15 text-[#FCA5A5] border-[#EF4444]/35 hover:bg-[#EF4444]/25'
          : 'bg-[#1B202C] text-[#9BA6B8] border-[#1F2533] hover:border-[#2F81F7]/40 hover:text-white',
        icon: KeyRound,
      };
    }
    if (identity.role === 'senior') {
      return {
        label: 'SENIOR',
        cls: 'bg-[#2F81F7]/15 text-[#79B8FF] border-[#2F81F7]/35 hover:bg-[#2F81F7]/25',
        icon: ShieldCheck,
      };
    }
    return {
      label: 'JUNIOR',
      cls: 'bg-[#10B981]/15 text-[#6EE7B7] border-[#10B981]/35 hover:bg-[#10B981]/25',
      icon: Shield,
    };
  })();

  const RoleIcon = roleBadge.icon;

  return (
    <header className="h-[42px] shrink-0 bg-[#0E1117] border-b border-[#1F2533] flex items-center select-none z-40">
      {/* Marca RandyDesk + área de arrastre */}
      <div
        data-tauri-drag-region
        onDoubleClick={handleToggleMaximize}
        className="flex items-center gap-2.5 pl-3.5 pr-3 h-full shrink-0"
      >
        <svg
          width="20"
          height="20"
          viewBox="0 0 28 28"
          fill="none"
          xmlns="http://www.w3.org/2000/svg"
          className="shrink-0 pointer-events-none"
        >
          <defs>
            <linearGradient id="rd-logo-grad" x1="2" y1="2" x2="26" y2="26" gradientUnits="userSpaceOnUse">
              <stop offset="0%" stopColor="#3B8CFF" />
              <stop offset="100%" stopColor="#1D4ED8" />
            </linearGradient>
          </defs>
          <rect x="1.5" y="1.5" width="25" height="25" rx="7" fill="url(#rd-logo-grad)" />
          <path
            d="M9 8.5H15.2C17.6 8.5 19.2 9.9 19.2 12.1C19.2 13.8 18.2 15.1 16.5 15.6L19.6 19.8H16.4L13.7 16H11.6V19.8H9V8.5ZM11.6 10.7V13.9H14.9C16 13.9 16.6 13.2 16.6 12.3C16.6 11.3 16 10.7 14.9 10.7H11.6Z"
            fill="#FFFFFF"
          />
          <circle cx="21" cy="7.5" r="2" fill="#10B981" />
        </svg>
        <span className="text-[13px] font-semibold tracking-tight text-white pointer-events-none">
          RandyDesk
        </span>
      </div>

      {/* Pestañas integradas: Inicio + Sesiones activas */}
      <div className="flex items-center gap-1 h-full px-1 overflow-x-auto no-scrollbar max-w-[58vw]">
        <button
          type="button"
          onClick={onSelectHome}
          className={`group flex items-center gap-1.5 h-[30px] px-3 rounded-md text-[12px] font-medium transition-all shrink-0 ${
            activeTab === 'home'
              ? 'bg-[#1B202C] text-white border border-[#2A3347] shadow-sm'
              : 'text-[#8B949E] hover:text-[#E6EDF3] hover:bg-[#141821] border border-transparent'
          }`}
        >
          <Home className="w-3.5 h-3.5" />
          <span>Inicio</span>
        </button>

        {sessions.map((sess) => {
          const isActive = activeTab === sess.sessionId;
          const dotColor =
            sess.status === 'connected'
              ? 'bg-[#10B981]'
              : sess.status === 'disconnected'
              ? 'bg-[#EF4444]'
              : 'bg-[#F59E0B] animate-pulse';

          return (
            <div
              key={sess.sessionId}
              onClick={() => onSelectSession(sess.sessionId)}
              role="tab"
              aria-selected={isActive}
              className={`group flex items-center gap-2 h-[30px] pl-2.5 pr-1.5 rounded-md text-[12px] font-medium cursor-pointer transition-all shrink-0 max-w-[200px] ${
                isActive
                  ? 'bg-[#1B202C] text-white border border-[#2F81F7]/45 shadow-sm'
                  : 'bg-[#141821]/60 text-[#8B949E] hover:text-[#E6EDF3] hover:bg-[#141821] border border-[#1F2533]/80'
              }`}
            >
              <span className={`w-2 h-2 rounded-full shrink-0 ${dotColor}`} />
              <span className="truncate">{sess.title}</span>
              <button
                type="button"
                title="Cerrar sesión"
                onClick={(e) => {
                  e.stopPropagation();
                  onCloseSession(sess.sessionId);
                }}
                className="p-0.5 rounded hover:bg-[#EF4444]/20 hover:text-[#FCA5A5] text-[#6E7681] transition-colors shrink-0"
              >
                <X className="w-3 h-3" />
              </button>
            </div>
          );
        })}
      </div>

      {/* Región elástica de arrastre de ventana */}
      <div
        data-tauri-drag-region
        onDoubleClick={handleToggleMaximize}
        className="flex-1 h-full min-w-[24px]"
      />

      {/* Píldora de rol clicable */}
      <button
        type="button"
        onClick={onClickRolePill}
        title="Gestionar clave y permisos de acceso"
        className={`mr-2 flex items-center gap-1.5 h-[26px] px-2.5 rounded-full border text-[11px] font-semibold tracking-wide transition-all shrink-0 ${roleBadge.cls}`}
      >
        <RoleIcon className="w-3 h-3" />
        <span>{roleBadge.label}</span>
      </button>

      {/* Controles de ventana nativos Windows */}
      <div className="flex items-center h-full shrink-0">
        <button
          type="button"
          onClick={onHideToTray}
          aria-label="Enviar a la bandeja"
          title="Enviar a la bandeja del sistema (ícono R)"
          className="w-[40px] h-full flex items-center justify-center text-[#8B949E] hover:text-[#79B8FF] hover:bg-[#1B202C] transition-colors"
        >
          <ArrowDownToLine className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          onClick={() => windowApi.minimize()}
          aria-label="Minimizar"
          className="w-[44px] h-full flex items-center justify-center text-[#8B949E] hover:text-white hover:bg-[#1B202C] transition-colors"
        >
          <Minus className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          onClick={handleToggleMaximize}
          aria-label={maximized ? 'Restaurar' : 'Maximizar'}
          className="w-[44px] h-full flex items-center justify-center text-[#8B949E] hover:text-white hover:bg-[#1B202C] transition-colors"
        >
          {maximized ? <Copy className="w-3 h-3" /> : <Square className="w-3 h-3" />}
        </button>
        <button
          type="button"
          onClick={() => windowApi.close()}
          aria-label="Cerrar"
          title={
            minimizeToTray
              ? 'Ocultar en bandeja (R → Salir para cerrar)'
              : 'Cerrar RandyDesk'
          }
          className="w-[46px] h-full flex items-center justify-center text-[#8B949E] hover:text-white hover:bg-[#EF4444] transition-colors"
        >
          <X className="w-4 h-4" />
        </button>
      </div>
    </header>
  );
};
