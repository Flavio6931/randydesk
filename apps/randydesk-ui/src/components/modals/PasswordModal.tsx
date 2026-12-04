import React, { useEffect, useState } from 'react';
import { Lock, Eye, EyeOff, X } from 'lucide-react';

interface PasswordModalProps {
  open: boolean;
  hostTitle: string;
  hostAddress: string;
  onClose: () => void;
  onConfirm: (password: string) => void;
}

/** Modal para ingresar contraseña o PIN opcional al iniciar una sesión remota. */
export const PasswordModal: React.FC<PasswordModalProps> = ({
  open,
  hostTitle,
  hostAddress,
  onClose,
  onConfirm,
}) => {
  const [password, setPassword] = useState('');
  const [showPassword, setShowPassword] = useState(false);

  useEffect(() => {
    if (open) {
      setPassword('');
      setShowPassword(false);
    }
  }, [open]);

  if (!open) return null;

  const handleSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    onConfirm(password);
    onClose();
  };

  return (
    <div
      className="fixed inset-0 z-[60] bg-black/70 backdrop-blur-sm flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        className="w-full max-w-[400px] bg-[#141821] border border-[#2A3347] rounded-2xl shadow-glass overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center justify-between px-5 py-4 border-b border-[#1F2533]">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-lg bg-[#F59E0B]/15 border border-[#F59E0B]/30 flex items-center justify-center text-[#FCD34D]">
              <Lock className="w-4 h-4" />
            </div>
            <div>
              <h3 className="text-[14px] font-semibold text-white">Conectar con contraseña</h3>
              <p className="text-[11.5px] text-[#8B949E] truncate max-w-[240px]">
                {hostTitle} · <span className="font-mono">{hostAddress}</span>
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
              Contraseña o PIN del anfitrión
            </label>
            <div className="relative">
              <input
                type={showPassword ? 'text' : 'password'}
                autoFocus
                value={password}
                onChange={(e) => setPassword(e.target.value)}
                placeholder="Déjalo vacío si el equipo no requiere PIN"
                className="w-full h-10 pl-3 pr-10 rounded-lg bg-[#0B0D11] border border-[#1F2533] focus:border-[#2F81F7] text-[13px] text-white placeholder-[#6E7681] outline-none transition-colors"
              />
              <button
                type="button"
                onClick={() => setShowPassword((v) => !v)}
                className="absolute right-2.5 top-1/2 -translate-y-1/2 text-[#6E7681] hover:text-[#E6EDF3]"
              >
                {showPassword ? <EyeOff className="w-4 h-4" /> : <Eye className="w-4 h-4" />}
              </button>
            </div>
          </div>

          <div className="flex items-center justify-end gap-2">
            <button
              type="button"
              onClick={onClose}
              className="h-9 px-4 rounded-lg bg-[#1B202C] hover:bg-[#232A3A] border border-[#1F2533] text-[12.5px] font-medium text-[#C9D1D9] transition-colors"
            >
              Cancelar
            </button>
            <button
              type="submit"
              className="h-9 px-4 rounded-lg bg-[#2F81F7] hover:bg-[#3B8CFF] text-[12.5px] font-semibold text-white transition-colors"
            >
              Conectar ahora
            </button>
          </div>
        </form>
      </div>
    </div>
  );
};
