import React from 'react';
import { ArrowDownCircle, RefreshCw, ShieldAlert, AlertCircle } from 'lucide-react';
import type { UpdateState } from '../types/randydesk';

interface MandatoryUpdateScreenProps {
  updateState: UpdateState;
  currentVersion: string;
  onApply: () => void;
  onRetryCheck: () => void;
}

/** Pantalla bloqueante cuando existe una actualización obligatoria del cliente. */
export const MandatoryUpdateScreen: React.FC<MandatoryUpdateScreenProps> = ({
  updateState,
  currentVersion,
  onApply,
  onRetryCheck,
}) => {
  const isBusy = updateState.kind === 'downloading' || updateState.kind === 'applying';
  const percent = Math.max(0, Math.min(100, Math.round(updateState.percent ?? 0)));

  return (
    <div className="fixed inset-0 top-[42px] z-[70] bg-[#0B0D11]/95 backdrop-blur-md flex items-center justify-center p-6">
      <div className="w-full max-w-[460px] bg-[#141821] border border-[#2A3347] rounded-2xl p-7 shadow-glass text-center space-y-5">
        <div className="mx-auto w-14 h-14 rounded-2xl bg-[#2F81F7]/15 border border-[#2F81F7]/30 flex items-center justify-center">
          <ShieldAlert className="w-7 h-7 text-[#2F81F7]" />
        </div>

        <div className="space-y-1.5">
          <h2 className="text-[19px] font-semibold text-white">
            Actualización obligatoria disponible
          </h2>
          <p className="text-[13px] text-[#8B949E] leading-relaxed">
            Para mantener compatibilidad con el protocolo E2E y la seguridad del sistema, es necesario actualizar RandyDesk antes de continuar.
          </p>
        </div>

        <div className="flex items-center justify-center gap-3 py-2.5 px-4 rounded-xl bg-[#0B0D11] border border-[#1F2533] font-mono text-[13px]">
          <span className="text-[#8B949E]">v{currentVersion}</span>
          <span className="text-[#2F81F7]">→</span>
          <span className="text-[#10B981] font-semibold">
            v{updateState.version || 'nueva'}
          </span>
        </div>

        {isBusy && (
          <div className="space-y-2 text-left">
            <div className="flex items-center justify-between text-[12px] text-[#C9D1D9]">
              <span className="flex items-center gap-2">
                <RefreshCw className="w-3.5 h-3.5 animate-spin text-[#2F81F7]" />
                {updateState.kind === 'downloading'
                  ? 'Descargando paquete oficial...'
                  : 'Aplicando actualización y reiniciando...'}
              </span>
              <span className="font-mono text-[#79B8FF]">{percent}%</span>
            </div>
            <div className="h-2 w-full rounded-full bg-[#0B0D11] border border-[#1F2533] overflow-hidden">
              <div
                className="h-full bg-gradient-to-r from-[#2F81F7] to-[#3B8CFF] transition-all duration-200"
                style={{ width: `${updateState.kind === 'applying' ? 100 : percent}%` }}
              />
            </div>
          </div>
        )}

        {updateState.kind === 'error' && (
          <div className="flex items-start gap-2.5 p-3 rounded-xl bg-[#EF4444]/10 border border-[#EF4444]/30 text-left text-[12px] text-[#FCA5A5]">
            <AlertCircle className="w-4 h-4 shrink-0 mt-0.5 text-[#EF4444]" />
            <span>{updateState.error || 'No se pudo completar la descarga.'}</span>
          </div>
        )}

        <div className="flex items-center justify-center gap-2.5 pt-1">
          <button
            type="button"
            disabled={isBusy}
            onClick={onApply}
            className="flex-1 inline-flex items-center justify-center gap-2 h-10 px-4 rounded-lg bg-[#2F81F7] hover:bg-[#3B8CFF] disabled:opacity-50 text-white text-[13px] font-semibold transition-colors"
          >
            <ArrowDownCircle className="w-4 h-4" />
            <span>{isBusy ? 'Actualizando...' : 'Actualizar ahora'}</span>
          </button>
          {updateState.kind === 'error' && (
            <button
              type="button"
              onClick={onRetryCheck}
              className="h-10 px-4 rounded-lg bg-[#1B202C] hover:bg-[#232A3A] border border-[#2A3347] text-[13px] font-medium text-[#E6EDF3] transition-colors"
            >
              Reintentar
            </button>
          )}
        </div>
      </div>
    </div>
  );
};
