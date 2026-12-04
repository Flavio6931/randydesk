import React, { useEffect, useState } from 'react';
import { X, Monitor, Check } from 'lucide-react';
import type { SavedHost } from '../../types/randydesk';
import { CARD_PALETTES } from '../../lib/format';

interface HostModalProps {
  open: boolean;
  editingHost: SavedHost | null;
  initialAddress?: string;
  onClose: () => void;
  onSave: (data: {
    id?: string | null;
    name: string;
    address: string;
    color_idx: number;
  }) => Promise<void>;
}

/** Modal para agregar o editar un equipo guardado con selector de acento visual. */
export const HostModal: React.FC<HostModalProps> = ({
  open,
  editingHost,
  initialAddress = '',
  onClose,
  onSave,
}) => {
  const [name, setName] = useState('');
  const [address, setAddress] = useState('');
  const [colorIdx, setColorIdx] = useState(0);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    if (editingHost) {
      setName(editingHost.name);
      setAddress(editingHost.display_address || editingHost.address);
      setColorIdx(editingHost.color_idx ?? 0);
    } else {
      setName('');
      setAddress(initialAddress);
      setColorIdx(Math.floor(Math.random() * CARD_PALETTES.length));
    }
    setError(null);
  }, [open, editingHost, initialAddress]);

  if (!open) return null;

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    const cleanAddr = address.trim();
    const cleanName = name.trim() || cleanAddr;
    if (!cleanAddr) {
      setError('Ingresa un ID de 9 dígitos o una dirección IP local.');
      return;
    }
    setSaving(true);
    setError(null);
    try {
      await onSave({
        id: editingHost?.id ?? null,
        name: cleanName,
        address: cleanAddr,
        color_idx: colorIdx,
      });
      onClose();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'No se pudo guardar el equipo.');
    } finally {
      setSaving(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-[60] bg-black/70 backdrop-blur-sm flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        className="w-full max-w-[440px] bg-[#141821] border border-[#2A3347] rounded-2xl shadow-glass overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between px-5 py-4 border-b border-[#1F2533]">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-lg bg-[#2F81F7]/15 border border-[#2F81F7]/30 flex items-center justify-center text-[#79B8FF]">
              <Monitor className="w-4 h-4" />
            </div>
            <div>
              <h3 className="text-[14px] font-semibold text-white">
                {editingHost ? 'Editar equipo' : 'Agregar equipo'}
              </h3>
              <p className="text-[11.5px] text-[#8B949E]">
                Guarda un acceso directo en tu panel de equipos.
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={onClose}
            className="p-1.5 rounded-lg text-[#8B949E] hover:text-white hover:bg-[#1B202C] transition-colors"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <form onSubmit={handleSubmit} className="p-5 space-y-4">
          <div className="space-y-1.5">
            <label className="block text-[12px] font-medium text-[#C9D1D9]">
              Nombre del equipo
            </label>
            <input
              type="text"
              autoFocus
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="Ej. PC Oficina, Servidor Principal"
              className="w-full h-10 px-3 rounded-lg bg-[#0B0D11] border border-[#1F2533] focus:border-[#2F81F7] text-[13px] text-white placeholder-[#6E7681] outline-none transition-colors"
            />
          </div>

          <div className="space-y-1.5">
            <label className="block text-[12px] font-medium text-[#C9D1D9]">
              ID de 9 dígitos o dirección IP
            </label>
            <input
              type="text"
              value={address}
              onChange={(e) => setAddress(e.target.value)}
              placeholder="Ej. 482 910 374 o 192.168.1.50"
              className="w-full h-10 px-3 rounded-lg bg-[#0B0D11] border border-[#1F2533] focus:border-[#2F81F7] font-mono text-[13px] text-white placeholder-[#6E7681] outline-none transition-colors"
            />
          </div>

          <div className="space-y-2">
            <label className="block text-[12px] font-medium text-[#C9D1D9]">
              Color de tarjeta
            </label>
            <div className="flex items-center gap-2.5">
              {CARD_PALETTES.map((palette, idx) => {
                const selected = idx === colorIdx;
                return (
                  <button
                    key={palette.name}
                    type="button"
                    title={palette.name}
                    onClick={() => setColorIdx(idx)}
                    className={`w-8 h-8 rounded-full flex items-center justify-center transition-transform ${
                      selected
                        ? 'ring-2 ring-white ring-offset-2 ring-offset-[#141821] scale-105'
                        : 'opacity-75 hover:opacity-100 hover:scale-105'
                    }`}
                    style={{ backgroundColor: palette.swatch }}
                  >
                    {selected && <Check className="w-4 h-4 text-white" />}
                  </button>
                );
              })}
            </div>
          </div>

          {error && (
            <div className="px-3 py-2 rounded-lg bg-[#EF4444]/10 border border-[#EF4444]/30 text-[12px] text-[#FCA5A5]">
              {error}
            </div>
          )}

          <div className="flex items-center justify-end gap-2 pt-2">
            <button
              type="button"
              onClick={onClose}
              className="h-9 px-4 rounded-lg bg-[#1B202C] hover:bg-[#232A3A] border border-[#1F2533] text-[12.5px] font-medium text-[#C9D1D9] transition-colors"
            >
              Cancelar
            </button>
            <button
              type="submit"
              disabled={saving}
              className="h-9 px-4 rounded-lg bg-[#2F81F7] hover:bg-[#3B8CFF] disabled:opacity-50 text-[12.5px] font-semibold text-white transition-colors"
            >
              {saving ? 'Guardando...' : editingHost ? 'Guardar cambios' : 'Guardar equipo'}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};
