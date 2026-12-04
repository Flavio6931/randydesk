import React, { useCallback, useEffect, useState } from 'react';
import {
  ShieldCheck,
  Shield,
  KeyRound,
  Eye,
  EyeOff,
  Plus,
  Copy,
  Check,
  Trash2,
  RefreshCw,
  UserCheck,
  UserX,
  ArrowUpDown,
  Lock,
  AlertTriangle,
  X,
} from 'lucide-react';
import type {
  AccessIdentity,
  AccessPolicy,
  AccessRole,
  ManagedUser,
  ToastKind,
} from '../types/randydesk';
import {
  adminCreateUser,
  adminDeleteUser,
  adminListUsers,
  adminPatchUser,
  adminUpdatePolicy,
  clearAccessKey,
  copyText,
  saveAccessKey,
} from '../lib/tauri';
import { extractErrorMessage, formatRelativeTime } from '../lib/format';

interface AccessViewProps {
  identity: AccessIdentity | null;
  onIdentityChange: (next: AccessIdentity) => void;
  onToast: (kind: ToastKind, message: string) => void;
}

/** Interruptor animado estilo Obsidian Craft para políticas globales. */
const ToggleSwitch: React.FC<{
  checked: boolean;
  disabled?: boolean;
  onChange: (next: boolean) => void;
}> = ({ checked, disabled, onChange }) => (
  <button
    type="button"
    role="switch"
    aria-checked={checked}
    disabled={disabled}
    onClick={() => onChange(!checked)}
    className={`relative inline-flex h-6 w-11 shrink-0 cursor-pointer items-center rounded-full border transition-colors duration-200 disabled:opacity-50 ${
      checked
        ? 'bg-[#2F81F7] border-[#3B8CFF]'
        : 'bg-[#1B202C] border-[#2A3347]'
    }`}
  >
    <span
      className={`pointer-events-none inline-block h-4 w-4 transform rounded-full bg-white shadow transition-transform duration-200 ${
        checked ? 'translate-x-[22px]' : 'translate-x-[3px]'
      }`}
    />
  </button>
);

/** Vista de Roles y Accesos: clave activa, creación de usuarios, gestión Senior y políticas. */
export const AccessView: React.FC<AccessViewProps> = ({
  identity,
  onIdentityChange,
  onToast,
}) => {
  const [keyInput, setKeyInput] = useState('');
  const [showKey, setShowKey] = useState(false);
  const [validating, setValidating] = useState(false);

  // Panel Senior
  const [users, setUsers] = useState<ManagedUser[]>([]);
  const [policy, setPolicy] = useState<AccessPolicy>({
    require_client_auth: Boolean(identity?.require_client_auth),
    require_host_auth: Boolean(identity?.require_host_auth),
  });
  const [loadingAdmin, setLoadingAdmin] = useState(false);
  const [savingPolicy, setSavingPolicy] = useState(false);

  // Barra de creación
  const [newLabel, setNewLabel] = useState('');
  const [newCustomKey, setNewCustomKey] = useState('');
  const [newRole, setNewRole] = useState<AccessRole>('junior');
  const [creating, setCreating] = useState(false);
  const [createdBanner, setCreatedBanner] = useState<{
    label: string;
    role: AccessRole;
    accessKey: string;
  } | null>(null);
  const [copiedCreated, setCopiedCreated] = useState(false);

  // Confirmación en línea para eliminar usuario
  const [confirmDeleteId, setConfirmDeleteId] = useState<string | null>(null);
  const [busyUserId, setBusyUserId] = useState<string | null>(null);

  const loadAdminData = useCallback(async () => {
    if (!identity?.is_senior) return;
    setLoadingAdmin(true);
    try {
      const res = await adminListUsers();
      setUsers(res.users);
      setPolicy(res.policy);
    } catch (err) {
      onToast('error', `No se pudo cargar el panel Senior: ${extractErrorMessage(err)}`);
    } finally {
      setLoadingAdmin(false);
    }
  }, [identity?.is_senior, onToast]);

  useEffect(() => {
    if (identity?.is_senior) {
      loadAdminData();
    } else {
      setUsers([]);
    }
  }, [identity?.is_senior, loadAdminData]);

  const handleSaveKey = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!keyInput.trim()) {
      onToast('warning', 'Ingresa una clave de acceso antes de validar.');
      return;
    }
    setValidating(true);
    try {
      const next = await saveAccessKey(keyInput.trim());
      onIdentityChange(next);
      setKeyInput('');
      if (next.authenticated && !next.revoked) {
        onToast(
          'success',
          `Clave validada como ${next.role === 'senior' ? 'SENIOR' : 'JUNIOR'}${
            next.label ? ` (${next.label})` : ''
          }.`
        );
      } else if (next.revoked) {
        onToast('error', 'La clave ingresada está revocada.');
      } else {
        onToast('warning', 'La clave no fue reconocida por el servidor de accesos.');
      }
    } catch (err) {
      onToast('error', `Error al validar clave: ${extractErrorMessage(err)}`);
    } finally {
      setValidating(false);
    }
  };

  const handleClearKey = async () => {
    setValidating(true);
    try {
      const next = await clearAccessKey();
      onIdentityChange(next);
      setCreatedBanner(null);
      onToast('info', 'Clave de acceso eliminada de este equipo.');
    } catch (err) {
      onToast('error', extractErrorMessage(err));
    } finally {
      setValidating(false);
    }
  };

  const handleCreateUser = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!newLabel.trim()) {
      onToast('warning', 'Escribe un nombre o etiqueta para la nueva clave.');
      return;
    }
    setCreating(true);
    try {
      const res = await adminCreateUser({
        label: newLabel.trim(),
        role: newRole,
        custom_key: newCustomKey.trim() || null,
      });
      setUsers((prev) => [res.user, ...prev]);
      setCreatedBanner({
        label: res.user.label,
        role: res.user.role,
        accessKey: res.access_key,
      });
      setCopiedCreated(false);
      setNewLabel('');
      setNewCustomKey('');
      onToast('success', `Clave creada para "${res.user.label}".`);
    } catch (err) {
      onToast('error', `Error al crear usuario: ${extractErrorMessage(err)}`);
    } finally {
      setCreating(false);
    }
  };

  const handleCopyCreatedKey = async () => {
    if (!createdBanner) return;
    await copyText(createdBanner.accessKey);
    setCopiedCreated(true);
    onToast('success', 'Clave copiada al portapapeles.');
    window.setTimeout(() => setCopiedCreated(false), 2000);
  };

  const handleToggleActive = async (user: ManagedUser) => {
    setBusyUserId(user.id);
    try {
      const res = await adminPatchUser({ id: user.id, active: !user.active });
      setUsers((prev) => prev.map((u) => (u.id === user.id ? res.user : u)));
      onToast(
        res.user.active ? 'success' : 'warning',
        res.user.active
          ? `Acceso reactivado para ${res.user.label}.`
          : `Acceso revocado para ${res.user.label}.`
      );
    } catch (err) {
      onToast('error', extractErrorMessage(err));
    } finally {
      setBusyUserId(null);
    }
  };

  const handleSwitchRole = async (user: ManagedUser) => {
    const nextRole: AccessRole = user.role === 'senior' ? 'junior' : 'senior';
    setBusyUserId(user.id);
    try {
      const res = await adminPatchUser({ id: user.id, role: nextRole });
      setUsers((prev) => prev.map((u) => (u.id === user.id ? res.user : u)));
      onToast(
        'success',
        `${res.user.label} ahora tiene rol ${nextRole === 'senior' ? 'SENIOR' : 'JUNIOR'}.`
      );
    } catch (err) {
      onToast('error', extractErrorMessage(err));
    } finally {
      setBusyUserId(null);
    }
  };

  const handleDeleteUser = async (user: ManagedUser) => {
    setBusyUserId(user.id);
    try {
      await adminDeleteUser(user.id);
      setUsers((prev) => prev.filter((u) => u.id !== user.id));
      setConfirmDeleteId(null);
      onToast('info', `Usuario "${user.label}" eliminado permanentemente.`);
    } catch (err) {
      onToast('error', extractErrorMessage(err));
    } finally {
      setBusyUserId(null);
    }
  };

  const handleTogglePolicy = async (field: keyof AccessPolicy, value: boolean) => {
    const nextPolicy: AccessPolicy = { ...policy, [field]: value };
    setSavingPolicy(true);
    try {
      const saved = await adminUpdatePolicy(nextPolicy);
      setPolicy(saved);
      if (identity) {
        onIdentityChange({
          ...identity,
          require_client_auth: saved.require_client_auth,
          require_host_auth: saved.require_host_auth,
        });
      }
      onToast('success', 'Política global de acceso actualizada.');
    } catch (err) {
      onToast('error', `Error al actualizar política: ${extractErrorMessage(err)}`);
    } finally {
      setSavingPolicy(false);
    }
  };

  return (
    <div className="flex-1 overflow-y-auto p-6 space-y-5">
      {/* Encabezado */}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <div>
          <h1 className="text-[18px] font-semibold text-white tracking-tight">
            Roles y Accesos
          </h1>
          <p className="text-[12.5px] text-[#8B949E]">
            Control centralizado de llaves Senior y Junior respaldado por Cloudflare AccessControlDO.
          </p>
        </div>

        {identity?.is_senior && (
          <button
            type="button"
            onClick={loadAdminData}
            disabled={loadingAdmin}
            className="inline-flex items-center gap-1.5 h-8 px-3 rounded-lg bg-[#141821] hover:bg-[#1B202C] border border-[#1F2533] text-[12px] font-medium text-[#C9D1D9] transition-colors"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loadingAdmin ? 'animate-spin' : ''}`} />
            <span>Actualizar lista</span>
          </button>
        )}
      </div>

      {/* Tarjeta de clave activa */}
      <section className="bg-[#141821] border border-[#1F2533] rounded-2xl p-5 shadow-card space-y-4">
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="flex items-center gap-3">
            <div
              className={`w-10 h-10 rounded-xl flex items-center justify-center border ${
                identity?.is_senior
                  ? 'bg-[#2F81F7]/15 border-[#2F81F7]/30 text-[#79B8FF]'
                  : identity?.authenticated && !identity?.revoked
                  ? 'bg-[#10B981]/15 border-[#10B981]/30 text-[#6EE7B7]'
                  : identity?.revoked
                  ? 'bg-[#EF4444]/15 border-[#EF4444]/30 text-[#FCA5A5]'
                  : 'bg-[#1B202C] border-[#2A3347] text-[#8B949E]'
              }`}
            >
              {identity?.is_senior ? (
                <ShieldCheck className="w-5 h-5" />
              ) : identity?.authenticated ? (
                <Shield className="w-5 h-5" />
              ) : (
                <KeyRound className="w-5 h-5" />
              )}
            </div>
            <div>
              <div className="flex items-center gap-2">
                <h2 className="text-[14.5px] font-semibold text-white">Clave de acceso activa</h2>
                <span
                  className={`px-2 py-0.5 rounded-full text-[10.5px] font-semibold border ${
                    identity?.is_senior
                      ? 'bg-[#2F81F7]/15 text-[#79B8FF] border-[#2F81F7]/30'
                      : identity?.authenticated && !identity?.revoked
                      ? 'bg-[#10B981]/15 text-[#6EE7B7] border-[#10B981]/30'
                      : identity?.revoked
                      ? 'bg-[#EF4444]/15 text-[#FCA5A5] border-[#EF4444]/30'
                      : 'bg-[#1B202C] text-[#8B949E] border-[#2A3347]'
                  }`}
                >
                  {identity?.revoked
                    ? 'CLAVE REVOCADA'
                    : identity?.role === 'senior'
                    ? 'SENIOR'
                    : identity?.role === 'junior'
                    ? 'JUNIOR'
                    : 'SIN CLAVE'}
                </span>
              </div>
              <p className="text-[12px] text-[#8B949E] mt-0.5">
                {identity?.authenticated && !identity?.revoked
                  ? `Sesión autenticada como "${identity.label || 'Operador'}". ${
                      identity.is_senior
                        ? 'Tienes control total de usuarios y políticas globales.'
                        : 'Puedes controlar equipos autorizados según las políticas activas.'
                    }`
                  : identity?.revoked
                  ? 'Esta clave fue revocada por un administrador Senior. Ingresa una clave válida.'
                  : 'Ingresa tu clave personal para activar permisos Senior o Junior.'}
              </p>
            </div>
          </div>

          {identity?.has_saved_key && (
            <button
              type="button"
              disabled={validating}
              onClick={handleClearKey}
              className="h-8 px-3 rounded-lg bg-[#1B202C] hover:bg-[#EF4444]/15 border border-[#2A3347] hover:border-[#EF4444]/35 text-[12px] font-medium text-[#C9D1D9] hover:text-[#FCA5A5] transition-colors"
            >
              Limpiar clave
            </button>
          )}
        </div>

        <form onSubmit={handleSaveKey} className="flex flex-wrap items-center gap-2.5">
          <div className="relative flex-1 min-w-[260px]">
            <input
              type={showKey ? 'text' : 'password'}
              value={keyInput}
              onChange={(e) => setKeyInput(e.target.value)}
              placeholder="Pega aquí tu clave de acceso RandyDesk..."
              className="w-full h-10 pl-3.5 pr-10 rounded-lg bg-[#0B0D11] border border-[#1F2533] focus:border-[#2F81F7] font-mono text-[13px] text-white placeholder-[#6E7681] outline-none transition-colors"
            />
            <button
              type="button"
              onClick={() => setShowKey((v) => !v)}
              title={showKey ? 'Ocultar clave' : 'Mostrar clave'}
              className="absolute right-3 top-1/2 -translate-y-1/2 text-[#6E7681] hover:text-white"
            >
              {showKey ? <EyeOff className="w-4 h-4" /> : <Eye className="w-4 h-4" />}
            </button>
          </div>
          <button
            type="submit"
            disabled={validating || !keyInput.trim()}
            className="h-10 px-4 rounded-lg bg-[#2F81F7] hover:bg-[#3B8CFF] disabled:opacity-45 text-[13px] font-semibold text-white transition-colors"
          >
            {validating ? 'Validando...' : 'Guardar y validar'}
          </button>
        </form>
      </section>

      {/* Panel Senior completo */}
      {identity?.is_senior ? (
        <div className="space-y-5">
          {/* Barra de creación de nuevas claves */}
          <section className="bg-[#141821] border border-[#1F2533] rounded-2xl p-5 shadow-card space-y-4">
            <div>
              <h2 className="text-[14.5px] font-semibold text-white">
                Panel Senior — Emitir nueva clave
              </h2>
              <p className="text-[12px] text-[#8B949E]">
                Crea credenciales individuales para operadores Junior o administradores Senior.
              </p>
            </div>

            <form
              onSubmit={handleCreateUser}
              className="grid grid-cols-1 md:grid-cols-12 gap-2.5 items-center"
            >
              <input
                type="text"
                value={newLabel}
                onChange={(e) => setNewLabel(e.target.value)}
                placeholder="Nombre (ej. Soporte Técnico 2)"
                className="md:col-span-4 h-10 px-3 rounded-lg bg-[#0B0D11] border border-[#1F2533] focus:border-[#2F81F7] text-[13px] text-white placeholder-[#6E7681] outline-none"
              />
              <input
                type="text"
                value={newCustomKey}
                onChange={(e) => setNewCustomKey(e.target.value)}
                placeholder="Clave personalizada (opcional)"
                className="md:col-span-4 h-10 px-3 rounded-lg bg-[#0B0D11] border border-[#1F2533] focus:border-[#2F81F7] font-mono text-[12.5px] text-white placeholder-[#6E7681] outline-none"
              />
              <select
                value={newRole}
                onChange={(e) => setNewRole(e.target.value as AccessRole)}
                className="md:col-span-2 h-10 px-3 rounded-lg bg-[#1B202C] border border-[#252D3D] text-[13px] font-medium text-white outline-none focus:border-[#2F81F7]"
              >
                <option value="junior">Rol Junior</option>
                <option value="senior">Rol Senior</option>
              </select>
              <button
                type="submit"
                disabled={creating || !newLabel.trim()}
                className="md:col-span-2 inline-flex items-center justify-center gap-1.5 h-10 px-3 rounded-lg bg-[#2F81F7] hover:bg-[#3B8CFF] disabled:opacity-45 text-[12.5px] font-semibold text-white transition-colors"
              >
                <Plus className="w-4 h-4" />
                <span>{creating ? 'Creando...' : 'Crear clave'}</span>
              </button>
            </form>

            {/* Banner de copia única */}
            {createdBanner && (
              <div className="p-4 rounded-xl bg-[#10B981]/10 border border-[#10B981]/35 space-y-2.5">
                <div className="flex items-start justify-between gap-2">
                  <div className="flex items-center gap-2 text-[12.5px] font-semibold text-[#6EE7B7]">
                    <AlertTriangle className="w-4 h-4 shrink-0 text-[#F59E0B]" />
                    <span>
                      Clave generada para "{createdBanner.label}" ({createdBanner.role.toUpperCase()}) — cópiala ahora, solo se muestra una vez.
                    </span>
                  </div>
                  <button
                    type="button"
                    onClick={() => setCreatedBanner(null)}
                    className="text-[#8B949E] hover:text-white"
                  >
                    <X className="w-4 h-4" />
                  </button>
                </div>
                <div className="flex items-center gap-2 bg-[#0B0D11] border border-[#10B981]/30 rounded-lg px-3 py-2">
                  <code
                    data-selectable="true"
                    className="flex-1 font-mono text-[13px] text-white break-all"
                  >
                    {createdBanner.accessKey}
                  </code>
                  <button
                    type="button"
                    onClick={handleCopyCreatedKey}
                    className="inline-flex items-center gap-1.5 h-8 px-3 rounded-md bg-[#10B981] hover:bg-[#059669] text-[#051B14] text-[12px] font-semibold transition-colors shrink-0"
                  >
                    {copiedCreated ? <Check className="w-3.5 h-3.5" /> : <Copy className="w-3.5 h-3.5" />}
                    <span>{copiedCreated ? 'Copiada' : 'Copiar clave'}</span>
                  </button>
                </div>
              </div>
            )}
          </section>

          {/* Lista de usuarios registrados */}
          <section className="bg-[#141821] border border-[#1F2533] rounded-2xl overflow-hidden shadow-card">
            <div className="px-5 py-3.5 border-b border-[#1F2533] flex items-center justify-between">
              <h3 className="text-[13.5px] font-semibold text-white">
                Claves registradas ({users.length})
              </h3>
              <span className="text-[11.5px] text-[#8B949E]">
                Cambios aplicados en tiempo real en el Relay
              </span>
            </div>

            {loadingAdmin && users.length === 0 ? (
              <div className="p-8 text-center text-[13px] text-[#8B949E]">
                Cargando usuarios autorizados...
              </div>
            ) : users.length === 0 ? (
              <div className="p-8 text-center text-[13px] text-[#8B949E]">
                No hay usuarios registrados aún.
              </div>
            ) : (
              <div className="divide-y divide-[#1F2533]/80">
                {users.map((user) => {
                  const busy = busyUserId === user.id;
                  const confirmingDelete = confirmDeleteId === user.id;

                  return (
                    <div
                      key={user.id}
                      className="px-5 py-3.5 flex flex-wrap items-center justify-between gap-3 hover:bg-[#1B202C]/40 transition-colors"
                    >
                      <div className="flex items-center gap-3 min-w-[200px]">
                        <span
                          className={`w-2.5 h-2.5 rounded-full shrink-0 ${
                            user.active ? 'bg-[#10B981]' : 'bg-[#EF4444]'
                          }`}
                        />
                        <div>
                          <div className="flex items-center gap-2">
                            <span className="text-[13.5px] font-medium text-white">
                              {user.label}
                            </span>
                            <span
                              className={`px-2 py-0.5 rounded-full text-[10px] font-semibold border ${
                                user.role === 'senior'
                                  ? 'bg-[#2F81F7]/15 text-[#79B8FF] border-[#2F81F7]/30'
                                  : 'bg-[#10B981]/15 text-[#6EE7B7] border-[#10B981]/30'
                              }`}
                            >
                              {user.role.toUpperCase()}
                            </span>
                            {!user.active && (
                              <span className="px-2 py-0.5 rounded-full text-[10px] font-semibold bg-[#EF4444]/15 text-[#FCA5A5] border border-[#EF4444]/30">
                                REVOCADA
                              </span>
                            )}
                          </div>
                          <p className="text-[11.5px] text-[#8B949E] mt-0.5">
                            Último uso: {formatRelativeTime(user.last_used_at)}
                          </p>
                        </div>
                      </div>

                      <div className="flex flex-wrap items-center gap-1.5">
                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => handleToggleActive(user)}
                          className={`inline-flex items-center gap-1.5 h-8 px-2.5 rounded-lg border text-[11.5px] font-medium transition-colors disabled:opacity-50 ${
                            user.active
                              ? 'bg-[#1B202C] hover:bg-[#F59E0B]/15 border-[#252D3D] hover:border-[#F59E0B]/40 text-[#E6EDF3] hover:text-[#FCD34D]'
                              : 'bg-[#10B981]/15 hover:bg-[#10B981]/25 border-[#10B981]/35 text-[#6EE7B7]'
                          }`}
                        >
                          {user.active ? (
                            <>
                              <UserX className="w-3.5 h-3.5" />
                              <span>Revocar</span>
                            </>
                          ) : (
                            <>
                              <UserCheck className="w-3.5 h-3.5" />
                              <span>Reactivar</span>
                            </>
                          )}
                        </button>

                        <button
                          type="button"
                          disabled={busy}
                          onClick={() => handleSwitchRole(user)}
                          className="inline-flex items-center gap-1.5 h-8 px-2.5 rounded-lg bg-[#1B202C] hover:bg-[#232A3A] border border-[#252D3D] text-[11.5px] font-medium text-[#C9D1D9] hover:text-white transition-colors disabled:opacity-50"
                        >
                          <ArrowUpDown className="w-3 h-3" />
                          <span>
                            {user.role === 'senior' ? 'Pasar a Junior' : 'Pasar a Senior'}
                          </span>
                        </button>

                        {confirmingDelete ? (
                          <div className="inline-flex items-center gap-1 bg-[#EF4444]/15 border border-[#EF4444]/40 rounded-lg px-2 py-1">
                            <span className="text-[11px] text-[#FCA5A5] mr-1">¿Eliminar?</span>
                            <button
                              type="button"
                              disabled={busy}
                              onClick={() => handleDeleteUser(user)}
                              className="px-2 py-0.5 rounded bg-[#EF4444] text-white text-[11px] font-semibold"
                            >
                              Sí
                            </button>
                            <button
                              type="button"
                              onClick={() => setConfirmDeleteId(null)}
                              className="px-1.5 py-0.5 rounded text-[#C9D1D9] text-[11px] hover:text-white"
                            >
                              No
                            </button>
                          </div>
                        ) : (
                          <button
                            type="button"
                            disabled={busy}
                            onClick={() => setConfirmDeleteId(user.id)}
                            className="inline-flex items-center gap-1 h-8 px-2.5 rounded-lg bg-[#1B202C] hover:bg-[#EF4444]/15 border border-[#252D3D] hover:border-[#EF4444]/35 text-[11.5px] font-medium text-[#8B949E] hover:text-[#FCA5A5] transition-colors disabled:opacity-50"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                            <span>Eliminar</span>
                          </button>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            )}
          </section>

          {/* Políticas globales con switches animados */}
          <section className="bg-[#141821] border border-[#1F2533] rounded-2xl p-5 shadow-card space-y-4">
            <div className="flex items-center gap-2">
              <Lock className="w-4 h-4 text-[#2F81F7]" />
              <h3 className="text-[14px] font-semibold text-white">Políticas globales de red</h3>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-3.5">
              <div className="flex items-center justify-between gap-4 p-4 rounded-xl bg-[#0B0D11] border border-[#1F2533]">
                <div>
                  <div className="text-[13px] font-medium text-white">
                    Exigir clave en clientes
                  </div>
                  <p className="text-[11.5px] text-[#8B949E] mt-0.5">
                    Bloquea conexiones salientes si el operador no tiene clave activa.
                  </p>
                </div>
                <ToggleSwitch
                  checked={policy.require_client_auth}
                  disabled={savingPolicy}
                  onChange={(v) => handleTogglePolicy('require_client_auth', v)}
                />
              </div>

              <div className="flex items-center justify-between gap-4 p-4 rounded-xl bg-[#0B0D11] border border-[#1F2533]">
                <div>
                  <div className="text-[13px] font-medium text-white">
                    Exigir clave en anfitriones
                  </div>
                  <p className="text-[11.5px] text-[#8B949E] mt-0.5">
                    Solo permite publicar equipos en el Relay con una clave autorizada.
                  </p>
                </div>
                <ToggleSwitch
                  checked={policy.require_host_auth}
                  disabled={savingPolicy}
                  onChange={(v) => handleTogglePolicy('require_host_auth', v)}
                />
              </div>
            </div>
          </section>
        </div>
      ) : (
        <section className="bg-[#141821]/70 border border-dashed border-[#2A3347] rounded-2xl p-6 text-center space-y-2">
          <ShieldCheck className="w-7 h-7 text-[#6E7681] mx-auto" />
          <h3 className="text-[14px] font-semibold text-[#E6EDF3]">
            Panel de administración Senior restringido
          </h3>
          <p className="text-[12.5px] text-[#8B949E] max-w-[460px] mx-auto">
            Valida una clave con rol <span className="text-[#79B8FF] font-semibold">SENIOR</span> en la tarjeta superior para emitir llaves, revocar accesos y configurar políticas globales del Relay.
          </p>
        </section>
      )}
    </div>
  );
};
