import React from 'react';
import { CheckCircle2, AlertTriangle, XCircle, Info, X } from 'lucide-react';
import type { ToastItem } from '../types/randydesk';

interface ToastContainerProps {
  toasts: ToastItem[];
  onDismiss: (id: number) => void;
}

/** Notificaciones flotantes estilo Obsidian Craft en la esquina inferior derecha. */
export const ToastContainer: React.FC<ToastContainerProps> = ({ toasts, onDismiss }) => {
  if (toasts.length === 0) return null;

  return (
    <div className="fixed bottom-4 right-4 z-[80] flex flex-col gap-2 max-w-[360px] pointer-events-none">
      {toasts.map((toast) => {
        const config = {
          success: {
            icon: CheckCircle2,
            border: 'border-[#10B981]/35',
            iconColor: 'text-[#10B981]',
          },
          warning: {
            icon: AlertTriangle,
            border: 'border-[#F59E0B]/35',
            iconColor: 'text-[#F59E0B]',
          },
          error: {
            icon: XCircle,
            border: 'border-[#EF4444]/40',
            iconColor: 'text-[#EF4444]',
          },
          info: {
            icon: Info,
            border: 'border-[#2F81F7]/35',
            iconColor: 'text-[#2F81F7]',
          },
        }[toast.kind];

        const Icon = config.icon;
        return (
          <div
            key={toast.id}
            className={`pointer-events-auto flex items-start gap-2.5 px-3.5 py-2.5 rounded-xl bg-[#141821]/95 backdrop-blur-md border ${config.border} shadow-glass text-[12.5px] text-[#E6EDF3]`}
          >
            <Icon className={`w-4 h-4 shrink-0 mt-0.5 ${config.iconColor}`} />
            <span className="flex-1 leading-snug">{toast.message}</span>
            <button
              type="button"
              onClick={() => onDismiss(toast.id)}
              className="text-[#6E7681] hover:text-white transition-colors shrink-0"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        );
      })}
    </div>
  );
};
