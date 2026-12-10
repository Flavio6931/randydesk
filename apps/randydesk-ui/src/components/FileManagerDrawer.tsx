import React, { useCallback, useEffect, useState } from 'react';
import {
  Folder,
  File,
  ArrowUp,
  RefreshCw,
  Upload,
  Download,
  X,
  HardDrive,
  CheckCircle2,
  FolderOpen,
} from 'lucide-react';
import type { FileTransferProgress, RemoteFileEntry, ToastKind } from '../types/randydesk';
import {
  cancelFileTransfer,
  downloadRemoteFile,
  listRemoteFiles,
  uploadRemoteFile,
} from '../lib/tauri';
import { extractErrorMessage, formatBytes, formatEta } from '../lib/format';

interface FileManagerDrawerProps {
  open: boolean;
  sessionId: string;
  hostTitle: string;
  activeTransfers?: FileTransferProgress[];
  onCurrentPathChange?: (path: string) => void;
  onClose: () => void;
  onToast: (kind: ToastKind, message: string) => void;
}

interface TransferRecord {
  id: number;
  direction: 'download' | 'upload';
  name: string;
  target: string;
  time: string;
}

function getParentPath(current: string): string {
  const trimmed = current.replace(/[\\/]+$/, '');
  if (!trimmed || /^[A-Za-z]:$/.test(trimmed)) return '';
  const sepIdx = Math.max(trimmed.lastIndexOf('\\'), trimmed.lastIndexOf('/'));
  if (sepIdx <= 0) return '';
  const parent = trimmed.slice(0, sepIdx);
  if (/^[A-Za-z]:$/.test(parent)) return `${parent}\\`;
  return parent;
}

/** Gestor dual de archivos remoto/local superpuesto sobre la sesión activa. */
export const FileManagerDrawer: React.FC<FileManagerDrawerProps> = ({
  open,
  sessionId,
  hostTitle,
  activeTransfers = [],
  onCurrentPathChange,
  onClose,
  onToast,
}) => {
  const [currentPath, setCurrentPath] = useState('');
  const [pathInput, setPathInput] = useState('');
  const [entries, setEntries] = useState<RemoteFileEntry[]>([]);
  const [loading, setLoading] = useState(false);
  const [busyPath, setBusyPath] = useState<string | null>(null);
  const [uploading, setUploading] = useState(false);
  const [transfers, setTransfers] = useState<TransferRecord[]>([]);

  const loadDir = useCallback(
    async (targetPath: string) => {
      setLoading(true);
      try {
        const list = await listRemoteFiles(sessionId, targetPath);
        const sorted = [...list].sort((a, b) => {
          if (a.is_dir !== b.is_dir) return a.is_dir ? -1 : 1;
          return a.name.localeCompare(b.name, 'es');
        });
        setEntries(sorted);
        setCurrentPath(targetPath);
        setPathInput(targetPath);
        onCurrentPathChange?.(targetPath);
      } catch (err) {
        onToast('error', `Error al listar archivos: ${extractErrorMessage(err)}`);
      } finally {
        setLoading(false);
      }
    },
    [sessionId, onToast, onCurrentPathChange]
  );

  useEffect(() => {
    if (open) {
      loadDir(currentPath);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  if (!open) return null;

  const handleGoPath = (e: React.FormEvent) => {
    e.preventDefault();
    loadDir(pathInput.trim());
  };

  const handleDownload = async (entry: RemoteFileEntry) => {
    setBusyPath(entry.path);
    try {
      const res = await downloadRemoteFile(sessionId, entry.path);
      setTransfers((prev) => [
        {
          id: Date.now(),
          direction: 'download',
          name: entry.name,
          target: res.saved_to,
          time: new Date().toLocaleTimeString('es-ES', { hour: '2-digit', minute: '2-digit' }),
        },
        ...prev.slice(0, 14),
      ]);
      onToast('success', `Descargado en: ${res.saved_to}`);
    } catch (err) {
      const msg = extractErrorMessage(err);
      if (!msg.toLowerCase().includes('cancel')) {
        onToast('error', `Error al descargar: ${msg}`);
      }
    } finally {
      setBusyPath(null);
    }
  };

  /** Solicita cancelar una transferencia activa desde el gestor de archivos. */
  const handleCancelTransfer = async (transferId: number) => {
    try {
      await cancelFileTransfer(sessionId, transferId);
      onToast('info', 'Transferencia cancelada.');
    } catch (err) {
      onToast(
        'error',
        `No se pudo cancelar la transferencia: ${extractErrorMessage(err)}`
      );
    }
  };

  const handleUpload = async () => {
    setUploading(true);
    try {
      const res = await uploadRemoteFile(sessionId, currentPath);
      const uploadedName = res.uploaded.split(/[\\/]/).pop() || res.uploaded;
      setTransfers((prev) => [
        {
          id: Date.now(),
          direction: 'upload',
          name: uploadedName,
          target: res.uploaded,
          time: new Date().toLocaleTimeString('es-ES', { hour: '2-digit', minute: '2-digit' }),
        },
        ...prev.slice(0, 14),
      ]);
      onToast('success', `Archivo subido: ${res.uploaded}`);
      loadDir(currentPath);
    } catch (err) {
      const msg = extractErrorMessage(err);
      if (!msg.toLowerCase().includes('cancel')) {
        onToast('error', `Error al subir archivo: ${msg}`);
      }
    } finally {
      setUploading(false);
    }
  };

  return (
    <div
      className="absolute top-0 right-0 bottom-0 w-[460px] max-w-[92vw] z-30 bg-[#101319]/98 backdrop-blur-xl border-l border-[#2A3347] shadow-glass flex flex-col"
      onClick={(e) => e.stopPropagation()}
      onKeyDown={(e) => e.stopPropagation()}
    >
      {/* Cabecera */}
      <div className="px-4 py-3.5 border-b border-[#1F2533] flex items-center justify-between gap-2">
        <div className="flex items-center gap-2.5 min-w-0">
          <div className="w-8 h-8 rounded-lg bg-[#2F81F7]/15 border border-[#2F81F7]/30 flex items-center justify-center text-[#79B8FF] shrink-0">
            <FolderOpen className="w-4 h-4" />
          </div>
          <div className="min-w-0">
            <h3 className="text-[13.5px] font-semibold text-white truncate">
              Gestor de archivos
            </h3>
            <p className="text-[11px] text-[#8B949E] truncate">
              Remoto: {hostTitle}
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

      {/* Barra de ruta + acciones */}
      <div className="p-3 border-b border-[#1F2533] space-y-2.5 bg-[#141821]/60">
        <form onSubmit={handleGoPath} className="flex items-center gap-1.5">
          <button
            type="button"
            title="Subir un nivel"
            onClick={() => loadDir(getParentPath(currentPath))}
            className="h-8 w-8 rounded-lg bg-[#1B202C] hover:bg-[#232A3A] border border-[#252D3D] flex items-center justify-center text-[#C9D1D9] shrink-0"
          >
            <ArrowUp className="w-3.5 h-3.5" />
          </button>
          <input
            type="text"
            value={pathInput}
            onChange={(e) => setPathInput(e.target.value)}
            placeholder="Raíz / Unidades (ej. C:\Users)"
            className="flex-1 h-8 px-2.5 rounded-lg bg-[#0B0D11] border border-[#1F2533] focus:border-[#2F81F7] font-mono text-[11.5px] text-white placeholder-[#6E7681] outline-none"
          />
          <button
            type="button"
            title="Recargar carpeta"
            onClick={() => loadDir(currentPath)}
            className="h-8 w-8 rounded-lg bg-[#1B202C] hover:bg-[#232A3A] border border-[#252D3D] flex items-center justify-center text-[#C9D1D9] shrink-0"
          >
            <RefreshCw className={`w-3.5 h-3.5 ${loading ? 'animate-spin' : ''}`} />
          </button>
        </form>

        <div className="flex items-center justify-between gap-2">
          <span className="text-[11px] text-[#8B949E] flex items-center gap-1.5">
            <HardDrive className="w-3 h-3 text-[#6E7681]" />
            <span>{entries.length} elemento(s)</span>
          </span>
          <button
            type="button"
            disabled={uploading}
            onClick={handleUpload}
            className="inline-flex items-center gap-1.5 h-8 px-3 rounded-lg bg-[#2F81F7] hover:bg-[#3B8CFF] disabled:opacity-50 text-[12px] font-semibold text-white transition-colors"
          >
            <Upload className="w-3.5 h-3.5" />
            <span>{uploading ? 'Subiendo...' : 'Subir archivo aquí'}</span>
          </button>
        </div>
      </div>

      {/* Lista de archivos remotos */}
      <div className="flex-1 overflow-y-auto divide-y divide-[#1F2533]/60">
        {loading && entries.length === 0 ? (
          <div className="p-8 text-center text-[12.5px] text-[#8B949E]">
            Explorando directorio remoto...
          </div>
        ) : entries.length === 0 ? (
          <div className="p-8 text-center text-[12.5px] text-[#8B949E]">
            Esta carpeta está vacía.
          </div>
        ) : (
          entries.map((entry) => {
            const downloading = busyPath === entry.path;
            return (
              <div
                key={entry.path}
                onDoubleClick={() => {
                  if (entry.is_dir) loadDir(entry.path);
                }}
                className="px-3.5 py-2.5 flex items-center justify-between gap-2.5 hover:bg-[#1B202C]/55 transition-colors group"
              >
                <button
                  type="button"
                  onClick={() => {
                    if (entry.is_dir) loadDir(entry.path);
                  }}
                  className={`flex items-center gap-2.5 min-w-0 flex-1 text-left ${
                    entry.is_dir ? 'cursor-pointer' : 'cursor-default'
                  }`}
                >
                  {entry.is_dir ? (
                    <Folder className="w-4 h-4 text-[#F59E0B] shrink-0" />
                  ) : (
                    <File className="w-4 h-4 text-[#79B8FF] shrink-0" />
                  )}
                  <div className="min-w-0 flex-1">
                    <div className="text-[12.5px] font-medium text-[#E6EDF3] truncate">
                      {entry.name}
                    </div>
                    {!entry.is_dir && (
                      <div className="text-[10.5px] font-mono text-[#6E7681]">
                        {formatBytes(entry.size)}
                      </div>
                    )}
                  </div>
                </button>

                {!entry.is_dir && (
                  <button
                    type="button"
                    disabled={downloading}
                    onClick={() => handleDownload(entry)}
                    className="inline-flex items-center gap-1 h-7 px-2.5 rounded-md bg-[#1B202C] hover:bg-[#2F81F7] border border-[#252D3D] hover:border-[#2F81F7] text-[11px] font-medium text-[#E6EDF3] hover:text-white transition-colors shrink-0 disabled:opacity-50"
                  >
                    <Download className="w-3 h-3" />
                    <span>{downloading ? '...' : 'Descargar'}</span>
                  </button>
                )}
              </div>
            );
          })
        )}
      </div>

      {/* Panel inferior: Progreso en vivo + historial de transferencias */}
      <div className="border-t border-[#1F2533] bg-[#0B0D11]/90 max-h-[210px] flex flex-col">
        <div className="px-3.5 py-2 border-b border-[#1F2533]/80 flex items-center justify-between">
          <span className="text-[11px] font-semibold uppercase tracking-wider text-[#8B949E]">
            Transferencias (Local ⇄ Remoto)
          </span>
          <span className="text-[10.5px] font-mono text-[#6E7681]">
            {activeTransfers.length > 0
              ? `${activeTransfers.length} en curso`
              : `${transfers.length}`}
          </span>
        </div>
        <div className="overflow-y-auto p-2 space-y-1.5">
          {activeTransfers.map((tr) => {
            const etaText = tr.status === 'active' ? formatEta(tr.eta_secs) : '';
            const statusLabel =
              tr.status === 'done'
                ? 'Completado'
                : tr.status === 'error'
                ? 'Error'
                : tr.status === 'cancelled' || tr.status === 'canceled'
                ? 'Cancelado'
                : tr.direction === 'download'
                ? etaText
                  ? `Descargando · ${etaText}`
                  : 'Descargando...'
                : etaText
                ? `Subiendo · ${etaText}`
                : 'Subiendo...';

            return (
              <div
                key={`live-${tr.transfer_id}`}
                className={`px-2.5 py-2 rounded-lg bg-[#141821] border text-[11px] space-y-1.5 ${
                  tr.status === 'error'
                    ? 'border-[#EF4444]/40'
                    : tr.status === 'cancelled' || tr.status === 'canceled'
                    ? 'border-[#F59E0B]/40'
                    : tr.status === 'done'
                    ? 'border-[#10B981]/40'
                    : 'border-[#2F81F7]/40'
                }`}
              >
                <div className="flex items-center justify-between gap-2">
                  <span className="font-medium text-white truncate min-w-0">
                    {tr.direction === 'download' ? '↓ ' : '↑ '}
                    {tr.file_name}
                  </span>
                  <div className="flex items-center gap-1.5 shrink-0">
                    <span className="font-mono text-[10px] text-[#79B8FF] whitespace-nowrap">
                      {tr.percent}% · {formatBytes(tr.speed_bps)}/s
                    </span>
                    {tr.status === 'active' && (
                      <button
                        type="button"
                        onClick={() => handleCancelTransfer(tr.transfer_id)}
                        title="Cancelar transferencia"
                        aria-label="Cancelar transferencia"
                        className="h-5 w-5 rounded-md flex items-center justify-center text-[#8B949E] hover:text-[#FCA5A5] hover:bg-[#EF4444]/15 transition-colors shrink-0"
                      >
                        <X className="w-3 h-3" />
                      </button>
                    )}
                  </div>
                </div>
                <div className="h-1.5 w-full rounded-full bg-[#0B0D11] overflow-hidden">
                  <div
                    className={`h-full rounded-full transition-all duration-150 ${
                      tr.status === 'error'
                        ? 'bg-[#EF4444]'
                        : tr.status === 'cancelled' || tr.status === 'canceled'
                        ? 'bg-[#F59E0B]'
                        : tr.status === 'done'
                        ? 'bg-[#10B981]'
                        : 'bg-[#2F81F7]'
                    }`}
                    style={{ width: `${Math.min(100, Math.max(2, tr.percent))}%` }}
                  />
                </div>
                <div className="flex items-center justify-between gap-2 font-mono text-[10px] text-[#8B949E]">
                  <span className="whitespace-nowrap">
                    {formatBytes(tr.bytes_done)} / {formatBytes(tr.total_bytes)}
                  </span>
                  <span className="whitespace-nowrap truncate">
                    {statusLabel}
                  </span>
                </div>
              </div>
            );
          })}

          {activeTransfers.length === 0 && transfers.length === 0 ? (
            <p className="text-[11.5px] text-[#6E7681] px-2 py-2 text-center">
              Sin transferencias. Arrastra archivos sobre la pantalla para enviarlos.
            </p>
          ) : (
            transfers.map((tr) => (
              <div
                key={tr.id}
                className="flex items-start gap-2 px-2.5 py-1.5 rounded-lg bg-[#141821] border border-[#1F2533] text-[11px]"
              >
                <CheckCircle2 className="w-3.5 h-3.5 text-[#10B981] shrink-0 mt-0.5" />
                <div className="min-w-0 flex-1">
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-medium text-[#E6EDF3] truncate">
                      {tr.direction === 'download' ? '↓ ' : '↑ '}
                      {tr.name}
                    </span>
                    <span className="font-mono text-[10px] text-[#6E7681] shrink-0">
                      {tr.time}
                    </span>
                  </div>
                  <div className="font-mono text-[10px] text-[#8B949E] truncate">
                    {tr.target}
                  </div>
                </div>
              </div>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
