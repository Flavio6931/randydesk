import React, { useEffect, useRef, useState } from 'react';
import { MessageSquare, Minus, Send, Trash2 } from 'lucide-react';
import type { HostChatMessage } from '../types/randydesk';

interface HostChatWidgetProps {
  messages: HostChatMessage[];
  open: boolean;
  unreadCount: number;
  activeClients: number;
  onToggleOpen: (open: boolean) => void;
  onSendReply: (text: string) => Promise<void>;
  onClearHistory: () => Promise<void>;
}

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

/** Widget flotante de chat para el equipo que recibe soporte remoto. */
export const HostChatWidget: React.FC<HostChatWidgetProps> = ({
  messages,
  open,
  unreadCount,
  activeClients,
  onToggleOpen,
  onSendReply,
  onClearHistory,
}) => {
  const [draft, setDraft] = useState('');
  const [sending, setSending] = useState(false);
  const [clearing, setClearing] = useState(false);
  const listEndRef = useRef<HTMLDivElement | null>(null);
  const inputRef = useRef<HTMLInputElement | null>(null);

  useEffect(() => {
    if (!open) return;
    listEndRef.current?.scrollIntoView({ behavior: 'smooth' });
  }, [open, messages.length]);

  useEffect(() => {
    if (!open) return;
    const timer = window.setTimeout(() => {
      inputRef.current?.focus();
    }, 30);
    return () => window.clearTimeout(timer);
  }, [open]);

  if (messages.length === 0 && !open) {
    return null;
  }

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const clean = draft.trim();
    if (!clean || sending) return;
    setSending(true);
    try {
      await onSendReply(clean);
      setDraft('');
    } catch {
      // El toast de error ya se muestra en el contenedor padre
    } finally {
      setSending(false);
      window.setTimeout(() => inputRef.current?.focus(), 0);
    }
  };

  const handleClear = async () => {
    if (clearing || messages.length === 0) return;
    setClearing(true);
    try {
      await onClearHistory();
    } finally {
      setClearing(false);
    }
  };

  if (!open) {
    return (
      <button
        type="button"
        onClick={() => onToggleOpen(true)}
        className="fixed bottom-4 right-4 z-[45] inline-flex items-center gap-2 h-10 px-3.5 rounded-full bg-[#0F131C]/95 hover:bg-[#161C29] backdrop-blur-xl border border-[#2A3347] hover:border-[#2F81F7]/60 shadow-glass text-[12.5px] font-medium text-[#E6EDF3] transition-colors"
        title="Abrir chat con soporte"
      >
        <span className="relative flex items-center justify-center text-[#79B8FF]">
          <MessageSquare className="w-4 h-4" />
          {activeClients > 0 && (
            <span className="absolute -top-0.5 -right-0.5 w-2 h-2 rounded-full bg-[#10B981]" />
          )}
        </span>
        <span>Chat con soporte ({messages.length})</span>
        {unreadCount > 0 && (
          <span className="min-w-[18px] h-[18px] px-1 rounded-full bg-[#EF4444] text-white font-mono text-[10px] font-bold inline-flex items-center justify-center leading-none">
            {unreadCount > 99 ? '99+' : unreadCount}
          </span>
        )}
      </button>
    );
  }

  return (
    <aside
      aria-label="Chat con soporte"
      className="fixed bottom-4 right-4 z-[45] w-[340px] max-w-[calc(100vw-24px)] h-[430px] max-h-[calc(100vh-72px)] flex flex-col bg-[#0F131C]/95 backdrop-blur-xl border border-[#2A3347] rounded-2xl shadow-glass overflow-hidden"
    >
      {/* Cabecera */}
      <div className="px-3.5 py-3 border-b border-[#1F2533] flex items-center justify-between gap-2 shrink-0">
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="w-7 h-7 rounded-lg bg-[#2F81F7]/15 border border-[#2F81F7]/30 flex items-center justify-center text-[#79B8FF] shrink-0">
            <MessageSquare className="w-3.5 h-3.5" />
          </div>
          <div className="min-w-0">
            <h3 className="text-[13px] font-semibold text-white leading-tight truncate">
              Chat con soporte
            </h3>
            <div className="mt-0.5 flex items-center gap-1.5 text-[10.5px]">
              <span
                className={`w-1.5 h-1.5 rounded-full shrink-0 ${
                  activeClients > 0 ? 'bg-[#10B981]' : 'bg-[#6E7681]'
                }`}
              />
              <span className={activeClients > 0 ? 'text-[#6EE7B7]' : 'text-[#8B949E]'}>
                {activeClients > 0 ? 'Técnico en línea' : 'Historial de mensajes'}
              </span>
            </div>
          </div>
        </div>

        <div className="flex items-center gap-1 shrink-0">
          <button
            type="button"
            disabled={clearing || messages.length === 0}
            onClick={handleClear}
            title="Limpiar historial"
            aria-label="Limpiar historial"
            className="h-7 w-7 rounded-lg flex items-center justify-center text-[#8B949E] hover:text-[#FCA5A5] hover:bg-[#EF4444]/15 transition-colors disabled:opacity-40 disabled:cursor-not-allowed"
          >
            <Trash2 className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => onToggleOpen(false)}
            title="Minimizar chat"
            aria-label="Minimizar chat"
            className="h-7 w-7 rounded-lg flex items-center justify-center text-[#8B949E] hover:text-white hover:bg-[#1B202C] transition-colors"
          >
            <Minus className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* Lista de mensajes */}
      <div className="flex-1 min-h-0 overflow-y-auto px-3 py-3 space-y-2.5">
        {messages.length === 0 ? (
          <div className="h-full flex flex-col items-center justify-center text-center px-4 text-[#8B949E] space-y-1.5">
            <p className="text-[12.5px] font-medium text-[#C9D1D9]">
              Sin mensajes activos
            </p>
            <p className="text-[11.5px] leading-relaxed">
              Los mensajes del técnico aparecerán aquí automáticamente.
            </p>
          </div>
        ) : (
          messages.map((msg) => {
            const timeStr = formatChatTime(msg.timestamp_unix);
            const isSelf = !msg.from_remote;
            return (
              <div
                key={msg.id}
                className={`flex flex-col ${isSelf ? 'items-end' : 'items-start'}`}
              >
                <div className="flex items-center gap-1.5 px-1 mb-0.5 text-[10px] text-[#8B949E]">
                  <span className="font-medium text-[#9BA6B8]">
                    {isSelf ? 'Tú' : msg.sender?.trim() || 'Soporte'}
                  </span>
                  {timeStr && <span className="font-mono">{timeStr}</span>}
                </div>
                <div
                  className={`max-w-[85%] px-3 py-2 rounded-2xl text-[12.5px] leading-snug whitespace-pre-wrap break-words ${
                    isSelf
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
        <div ref={listEndRef} />
      </div>

      {/* Entrada de respuesta */}
      <form
        onSubmit={handleSubmit}
        className="p-2.5 border-t border-[#1F2533] flex items-center gap-2 shrink-0"
      >
        <input
          ref={inputRef}
          type="text"
          value={draft}
          onChange={(e) => setDraft(e.target.value)}
          disabled={sending}
          placeholder="Responder a soporte..."
          className="flex-1 min-w-0 h-9 px-3 rounded-xl bg-[#0B0D11] border border-[#1F2533] focus:border-[#2F81F7] text-[12.5px] text-white placeholder-[#6E7681] outline-none disabled:opacity-50"
        />
        <button
          type="submit"
          disabled={sending || !draft.trim()}
          title="Enviar respuesta"
          aria-label="Enviar respuesta"
          className="h-9 w-9 rounded-xl bg-[#2563EB] hover:bg-[#3B82F6] text-white flex items-center justify-center transition-colors disabled:opacity-40 disabled:cursor-not-allowed shrink-0"
        >
          <Send className="w-4 h-4" />
        </button>
      </form>
    </aside>
  );
};
