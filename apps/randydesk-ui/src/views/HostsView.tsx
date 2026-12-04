import React, { useMemo, useState } from 'react';
import {
  Search,
  Plus,
  LayoutGrid,
  List,
  Star,
  MoreVertical,
  Play,
  Edit3,
  Trash2,
  Lock,
  Monitor,
  Clock,
  ArrowRight,
  Wifi,
} from 'lucide-react';
import type { CodecKind, SavedHost } from '../types/randydesk';
import {
  codecLabel,
  formatAddress,
  formatRelativeTime,
  getCardPalette,
  normalizeAddress,
} from '../lib/format';

interface HostsViewProps {
  hosts: SavedHost[];
  presence: Record<string, boolean>;
  onConnect: (opts: {
    address: string;
    title: string;
    codec: CodecKind;
    quality: number;
    fps: number;
    password?: string;
  }) => void;
  onConnectWithPassword: (opts: {
    address: string;
    title: string;
    codec: CodecKind;
    quality: number;
    fps: number;
  }) => void;
  onOpenAddModal: (prefillAddress?: string) => void;
  onOpenEditModal: (host: SavedHost) => void;
  onDeleteHost: (host: SavedHost) => void;
  onToggleFavorite: (host: SavedHost) => void;
}

type FilterTab = 'recent' | 'favorites' | 'all';
type ViewMode = 'grid' | 'list';

/** Vista principal Equipos: barra de conexión rápida, filtros, búsqueda y tarjetas/tabla. */
export const HostsView: React.FC<HostsViewProps> = ({
  hosts,
  presence,
  onConnect,
  onConnectWithPassword,
  onOpenAddModal,
  onOpenEditModal,
  onDeleteHost,
  onToggleFavorite,
}) => {
  const [quickAddress, setQuickAddress] = useState('');
  const [quickCodec, setQuickCodec] = useState<CodecKind>('H264');
  const [filter, setFilter] = useState<FilterTab>('all');
  const [search, setSearch] = useState('');
  const [viewMode, setViewMode] = useState<ViewMode>('grid');
  const [openMenuAddr, setOpenMenuAddr] = useState<string | null>(null);

  const filteredHosts = useMemo(() => {
    const q = search.trim().toLowerCase();
    let list = [...hosts];

    if (filter === 'favorites') {
      list = list.filter((h) => h.favorite);
    } else if (filter === 'recent') {
      list = list
        .filter((h) => h.last_connected > 0)
        .sort((a, b) => b.last_connected - a.last_connected);
    } else {
      list.sort((a, b) => {
        if (a.favorite !== b.favorite) return a.favorite ? -1 : 1;
        return b.last_connected - a.last_connected;
      });
    }

    if (q) {
      list = list.filter(
        (h) =>
          h.name.toLowerCase().includes(q) ||
          h.address.toLowerCase().includes(q) ||
          h.display_address.toLowerCase().includes(q)
      );
    }

    return list;
  }, [hosts, filter, search]);

  const handleQuickConnect = (e: React.FormEvent) => {
    e.preventDefault();
    const norm = normalizeAddress(quickAddress);
    if (!norm) return;
    const saved = hosts.find((h) => h.address === norm || h.display_address === quickAddress.trim());
    onConnect({
      address: norm,
      title: saved?.name || formatAddress(norm),
      codec: quickCodec,
      quality: saved?.quality ?? 80,
      fps: saved?.fps ?? 60,
    });
  };

  return (
    <div
      className="flex-1 flex flex-col h-full overflow-hidden"
      onClick={() => openMenuAddr && setOpenMenuAddr(null)}
    >
      {/* Barra de comandos superior */}
      <div className="px-6 pt-5 pb-4 border-b border-[#1F2533] bg-[#0B0D11] shrink-0 space-y-4">
        <div className="flex items-center justify-between gap-4">
          <div>
            <h1 className="text-[18px] font-semibold text-white tracking-tight">
              Control remoto
            </h1>
            <p className="text-[12.5px] text-[#8B949E]">
              Conéctate al instante por ID de 9 dígitos, IP LAN o Tailscale con cifrado E2E.
            </p>
          </div>
          <div className="hidden lg:flex items-center gap-2 text-[11.5px] text-[#8B949E] bg-[#141821] border border-[#1F2533] rounded-lg px-3 py-1.5">
            <Wifi className="w-3.5 h-3.5 text-[#10B981]" />
            <span>
              {Object.values(presence).filter(Boolean).length} equipo(s) en línea ahora
            </span>
          </div>
        </div>

        {/* Command Bar de conexión rápida */}
        <form
          onSubmit={handleQuickConnect}
          className="flex flex-wrap items-center gap-2 p-2 rounded-xl bg-[#141821] border border-[#1F2533] focus-within:border-[#2F81F7]/60 transition-colors shadow-card"
        >
          <div className="flex-1 min-w-[220px] flex items-center gap-2.5 px-2.5">
            <Monitor className="w-4 h-4 text-[#6E7681] shrink-0" />
            <input
              type="text"
              value={quickAddress}
              onChange={(e) => setQuickAddress(e.target.value)}
              placeholder="ID de 9 dígitos o IP local (ej. 482 910 374 o 192.168.1.25)"
              className="w-full h-9 bg-transparent font-mono text-[13.5px] text-white placeholder-[#6E7681] outline-none"
            />
          </div>

          <div className="h-6 w-[1px] bg-[#1F2533] hidden sm:block" />

          <select
            value={quickCodec}
            onChange={(e) => setQuickCodec(e.target.value as CodecKind)}
            title="Códec de video preferido"
            className="h-9 px-2.5 rounded-lg bg-[#1B202C] border border-[#252D3D] text-[12px] font-medium text-[#E6EDF3] outline-none focus:border-[#2F81F7] cursor-pointer"
          >
            <option value="H264">H.264 (GPU / Fluido)</option>
            <option value="Jpeg">JPEG (Equilibrado)</option>
            <option value="Lz4Rgba">LZ4 (LAN sin pérdida)</option>
          </select>

          <button
            type="submit"
            disabled={!quickAddress.trim()}
            className="inline-flex items-center gap-1.5 h-9 px-4 rounded-lg bg-[#2F81F7] hover:bg-[#3B8CFF] disabled:opacity-45 disabled:hover:bg-[#2F81F7] text-[13px] font-semibold text-white transition-colors"
          >
            <span>Conectar</span>
            <ArrowRight className="w-3.5 h-3.5" />
          </button>

          <button
            type="button"
            onClick={() => onOpenAddModal(quickAddress.trim())}
            className="inline-flex items-center gap-1.5 h-9 px-3.5 rounded-lg bg-[#1B202C] hover:bg-[#232A3A] border border-[#2A3347] text-[12.5px] font-medium text-[#E6EDF3] transition-colors"
          >
            <Plus className="w-3.5 h-3.5" />
            <span>Agregar</span>
          </button>
        </form>

        {/* Filtros + búsqueda + alternador Grid/Lista */}
        <div className="flex flex-wrap items-center justify-between gap-3">
          <div className="inline-flex items-center p-1 rounded-lg bg-[#141821] border border-[#1F2533]">
            {(
              [
                { id: 'recent', label: 'Recientes' },
                { id: 'favorites', label: 'Favoritos' },
                { id: 'all', label: `Todos (${hosts.length})` },
              ] as Array<{ id: FilterTab; label: string }>
            ).map((tab) => (
              <button
                key={tab.id}
                type="button"
                onClick={() => setFilter(tab.id)}
                className={`px-3 py-1 rounded-md text-[12px] font-medium transition-all ${
                  filter === tab.id
                    ? 'bg-[#1B202C] text-white shadow-sm'
                    : 'text-[#8B949E] hover:text-[#E6EDF3]'
                }`}
              >
                {tab.label}
              </button>
            ))}
          </div>

          <div className="flex items-center gap-2">
            <div className="relative">
              <Search className="w-3.5 h-3.5 text-[#6E7681] absolute left-3 top-1/2 -translate-y-1/2" />
              <input
                type="text"
                value={search}
                onChange={(e) => setSearch(e.target.value)}
                placeholder="Buscar equipo o ID..."
                className="h-8 w-[210px] pl-8 pr-3 rounded-lg bg-[#141821] border border-[#1F2533] focus:border-[#2F81F7] text-[12px] text-white placeholder-[#6E7681] outline-none transition-colors"
              />
            </div>

            <div className="inline-flex items-center p-0.5 rounded-lg bg-[#141821] border border-[#1F2533]">
              <button
                type="button"
                title="Vista en cuadrícula"
                onClick={() => setViewMode('grid')}
                className={`p-1.5 rounded-md transition-colors ${
                  viewMode === 'grid'
                    ? 'bg-[#1B202C] text-white'
                    : 'text-[#6E7681] hover:text-[#C9D1D9]'
                }`}
              >
                <LayoutGrid className="w-3.5 h-3.5" />
              </button>
              <button
                type="button"
                title="Vista en lista compacta"
                onClick={() => setViewMode('list')}
                className={`p-1.5 rounded-md transition-colors ${
                  viewMode === 'list'
                    ? 'bg-[#1B202C] text-white'
                    : 'text-[#6E7681] hover:text-[#C9D1D9]'
                }`}
              >
                <List className="w-3.5 h-3.5" />
              </button>
            </div>
          </div>
        </div>
      </div>

      {/* Contenido de equipos */}
      <div className="flex-1 overflow-y-auto p-6">
        {filteredHosts.length === 0 ? (
          <div className="h-full min-h-[260px] flex flex-col items-center justify-center text-center border border-dashed border-[#1F2533] rounded-2xl bg-[#101319]/40 p-8">
            <div className="w-12 h-12 rounded-2xl bg-[#141821] border border-[#1F2533] flex items-center justify-center text-[#6E7681] mb-3">
              <Monitor className="w-5 h-5" />
            </div>
            <h3 className="text-[14px] font-semibold text-[#E6EDF3]">
              {search ? 'Sin resultados para tu búsqueda' : 'No hay equipos en esta vista'}
            </h3>
            <p className="text-[12.5px] text-[#8B949E] mt-1 max-w-[340px]">
              {search
                ? 'Prueba con otro nombre o borra el filtro de búsqueda.'
                : 'Agrega tus equipos frecuentes para ver su presencia en línea y conectarte en un clic.'}
            </p>
            {!search && (
              <button
                type="button"
                onClick={() => onOpenAddModal()}
                className="mt-4 inline-flex items-center gap-1.5 h-9 px-4 rounded-lg bg-[#2F81F7] hover:bg-[#3B8CFF] text-[12.5px] font-semibold text-white transition-colors"
              >
                <Plus className="w-3.5 h-3.5" />
                <span>Agregar primer equipo</span>
              </button>
            )}
          </div>
        ) : viewMode === 'grid' ? (
          <div className="grid grid-cols-1 sm:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4 gap-4">
            {filteredHosts.map((host) => {
              const online = Boolean(presence[host.address]);
              const palette = getCardPalette(host.color_idx);
              const menuOpen = openMenuAddr === host.address;

              return (
                <div
                  key={host.address}
                  className="group relative bg-[#141821] border border-[#1F2533] hover:border-[#2F81F7]/50 rounded-xl overflow-hidden shadow-card transition-all flex flex-col"
                >
                  {/* Área de vista previa */}
                  <div
                    onClick={() =>
                      onConnect({
                        address: host.address,
                        title: host.name,
                        codec: host.codec,
                        quality: host.quality,
                        fps: host.fps,
                      })
                    }
                    className={`relative h-[136px] cursor-pointer overflow-hidden bg-gradient-to-br ${palette.gradient}`}
                  >
                    {host.thumbnail_data_url ? (
                      <img
                        src={host.thumbnail_data_url}
                        alt={host.name}
                        className="w-full h-full object-cover opacity-90 group-hover:scale-[1.03] transition-transform duration-300"
                      />
                    ) : (
                      <div className="w-full h-full flex flex-col items-center justify-center relative">
                        <div
                          className="w-16 h-16 rounded-full blur-2xl opacity-25 absolute"
                          style={{ backgroundColor: palette.accent }}
                        />
                        <Monitor className="w-8 h-8 text-white/25 mb-1.5" />
                        <span className="font-mono text-[11px] tracking-widest text-white/30">
                          {host.display_address}
                        </span>
                      </div>
                    )}

                    {/* Gradiente inferior sutil */}
                    <div className="absolute inset-0 bg-gradient-to-t from-[#141821] via-transparent to-black/25 pointer-events-none" />

                    {/* Píldora En línea + Estrella de favorito */}
                    <div className="absolute top-2.5 left-2.5 right-2.5 flex items-center justify-between">
                      <span
                        className={`inline-flex items-center gap-1.5 px-2 py-0.5 rounded-full text-[10.5px] font-semibold backdrop-blur-md border ${
                          online
                            ? 'bg-[#0B0D11]/75 text-[#6EE7B7] border-[#10B981]/40'
                            : 'bg-[#0B0D11]/70 text-[#8B949E] border-white/10'
                        }`}
                      >
                        <span
                          className={`w-1.5 h-1.5 rounded-full ${
                            online ? 'bg-[#10B981]' : 'bg-[#6E7681]'
                          }`}
                        />
                        {online ? 'En línea' : 'Desconectado'}
                      </span>

                      <button
                        type="button"
                        title={host.favorite ? 'Quitar de favoritos' : 'Marcar favorito'}
                        onClick={(e) => {
                          e.stopPropagation();
                          onToggleFavorite(host);
                        }}
                        className={`p-1.5 rounded-lg backdrop-blur-md border transition-colors ${
                          host.favorite
                            ? 'bg-[#F59E0B]/20 border-[#F59E0B]/40 text-[#FBBF24]'
                            : 'bg-[#0B0D11]/60 border-white/10 text-[#8B949E] hover:text-white'
                        }`}
                      >
                        <Star
                          className="w-3.5 h-3.5"
                          fill={host.favorite ? 'currentColor' : 'none'}
                        />
                      </button>
                    </div>

                    {/* Botón hover Conectar ahora */}
                    <div className="absolute inset-0 flex items-center justify-center opacity-0 group-hover:opacity-100 bg-[#0B0D11]/45 backdrop-blur-[2px] transition-opacity">
                      <span className="inline-flex items-center gap-1.5 px-3.5 py-1.5 rounded-lg bg-[#2F81F7] text-white text-[12px] font-semibold shadow-lg">
                        <Play className="w-3.5 h-3.5 fill-current" />
                        Conectar ahora
                      </span>
                    </div>
                  </div>

                  {/* Pie de tarjeta */}
                  <div className="p-3.5 flex items-start justify-between gap-2">
                    <div className="min-w-0 flex-1">
                      <h3 className="text-[13.5px] font-semibold text-white truncate">
                        {host.name}
                      </h3>
                      <div className="mt-0.5 flex items-center gap-2 text-[11.5px] text-[#8B949E]">
                        <span className="font-mono text-[#9BA6B8] truncate">
                          {host.display_address}
                        </span>
                        <span className="px-1.5 py-0.2 rounded bg-[#1B202C] border border-[#252D3D] text-[10px] font-mono text-[#C9D1D9]">
                          {codecLabel(host.codec)}
                        </span>
                      </div>
                      <div className="mt-2 flex items-center gap-1 text-[11px] text-[#6E7681]">
                        <Clock className="w-3 h-3" />
                        <span>{formatRelativeTime(host.last_connected)}</span>
                      </div>
                    </div>

                    {/* Menú contextual */}
                    <div className="relative">
                      <button
                        type="button"
                        onClick={(e) => {
                          e.stopPropagation();
                          setOpenMenuAddr(menuOpen ? null : host.address);
                        }}
                        className="p-1.5 rounded-lg text-[#8B949E] hover:text-white hover:bg-[#1B202C] transition-colors"
                      >
                        <MoreVertical className="w-4 h-4" />
                      </button>

                      {menuOpen && (
                        <div
                          onClick={(e) => e.stopPropagation()}
                          className="absolute right-0 bottom-9 w-48 py-1 rounded-xl bg-[#1B202C] border border-[#2A3347] shadow-glass z-30 text-[12px]"
                        >
                          <button
                            type="button"
                            onClick={() => {
                              setOpenMenuAddr(null);
                              onConnectWithPassword({
                                address: host.address,
                                title: host.name,
                                codec: host.codec,
                                quality: host.quality,
                                fps: host.fps,
                              });
                            }}
                            className="w-full flex items-center gap-2 px-3 py-2 text-left text-[#E6EDF3] hover:bg-[#252D3D]"
                          >
                            <Lock className="w-3.5 h-3.5 text-[#F59E0B]" />
                            <span>Conectar con PIN</span>
                          </button>
                          <button
                            type="button"
                            onClick={() => {
                              setOpenMenuAddr(null);
                              onOpenEditModal(host);
                            }}
                            className="w-full flex items-center gap-2 px-3 py-2 text-left text-[#E6EDF3] hover:bg-[#252D3D]"
                          >
                            <Edit3 className="w-3.5 h-3.5 text-[#79B8FF]" />
                            <span>Editar equipo</span>
                          </button>
                          <div className="my-1 border-t border-[#2A3347]" />
                          <button
                            type="button"
                            onClick={() => {
                              setOpenMenuAddr(null);
                              onDeleteHost(host);
                            }}
                            className="w-full flex items-center gap-2 px-3 py-2 text-left text-[#FCA5A5] hover:bg-[#EF4444]/15"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                            <span>Eliminar</span>
                          </button>
                        </div>
                      )}
                    </div>
                  </div>
                </div>
              );
            })}
          </div>
        ) : (
          /* Vista de tabla compacta */
          <div className="bg-[#141821] border border-[#1F2533] rounded-xl overflow-hidden shadow-card">
            <table className="w-full text-left border-collapse">
              <thead>
                <tr className="border-b border-[#1F2533] text-[11px] uppercase tracking-wider text-[#6E7681] bg-[#101319]/60">
                  <th className="py-2.5 pl-4 pr-2 font-semibold">Equipo</th>
                  <th className="py-2.5 px-3 font-semibold">Dirección / ID</th>
                  <th className="py-2.5 px-3 font-semibold">Estado</th>
                  <th className="py-2.5 px-3 font-semibold">Códec</th>
                  <th className="py-2.5 px-3 font-semibold">Última conexión</th>
                  <th className="py-2.5 pl-3 pr-4 text-right font-semibold">Acciones</th>
                </tr>
              </thead>
              <tbody className="divide-y divide-[#1F2533]/70 text-[12.5px]">
                {filteredHosts.map((host) => {
                  const online = Boolean(presence[host.address]);
                  const palette = getCardPalette(host.color_idx);

                  return (
                    <tr
                      key={host.address}
                      className="hover:bg-[#1B202C]/55 transition-colors group"
                    >
                      <td className="py-2.5 pl-4 pr-2">
                        <div className="flex items-center gap-2.5">
                          <button
                            type="button"
                            onClick={() => onToggleFavorite(host)}
                            className={
                              host.favorite
                                ? 'text-[#FBBF24]'
                                : 'text-[#484F58] hover:text-[#8B949E]'
                            }
                          >
                            <Star
                              className="w-3.5 h-3.5"
                              fill={host.favorite ? 'currentColor' : 'none'}
                            />
                          </button>
                          <span
                            className="w-2.5 h-2.5 rounded-full shrink-0"
                            style={{ backgroundColor: palette.swatch }}
                          />
                          <span className="font-medium text-white truncate max-w-[200px]">
                            {host.name}
                          </span>
                        </div>
                      </td>
                      <td className="py-2.5 px-3 font-mono text-[#9BA6B8]">
                        {host.display_address}
                      </td>
                      <td className="py-2.5 px-3">
                        <span
                          className={`inline-flex items-center gap-1.5 text-[11.5px] font-medium ${
                            online ? 'text-[#6EE7B7]' : 'text-[#6E7681]'
                          }`}
                        >
                          <span
                            className={`w-1.5 h-1.5 rounded-full ${
                              online ? 'bg-[#10B981]' : 'bg-[#484F58]'
                            }`}
                          />
                          {online ? 'En línea' : 'Desconectado'}
                        </span>
                      </td>
                      <td className="py-2.5 px-3">
                        <span className="px-1.5 py-0.5 rounded bg-[#1B202C] border border-[#252D3D] font-mono text-[10.5px] text-[#C9D1D9]">
                          {codecLabel(host.codec)}
                        </span>
                      </td>
                      <td className="py-2.5 px-3 text-[#8B949E]">
                        {formatRelativeTime(host.last_connected)}
                      </td>
                      <td className="py-2.5 pl-3 pr-4">
                        <div className="flex items-center justify-end gap-1.5">
                          <button
                            type="button"
                            onClick={() =>
                              onConnect({
                                address: host.address,
                                title: host.name,
                                codec: host.codec,
                                quality: host.quality,
                                fps: host.fps,
                              })
                            }
                            className="inline-flex items-center gap-1 h-7 px-2.5 rounded-md bg-[#2F81F7] hover:bg-[#3B8CFF] text-white text-[11.5px] font-semibold transition-colors"
                          >
                            <Play className="w-3 h-3 fill-current" />
                            <span>Conectar</span>
                          </button>
                          <button
                            type="button"
                            title="Conectar con PIN"
                            onClick={() =>
                              onConnectWithPassword({
                                address: host.address,
                                title: host.name,
                                codec: host.codec,
                                quality: host.quality,
                                fps: host.fps,
                              })
                            }
                            className="p-1.5 rounded-md text-[#8B949E] hover:text-[#FCD34D] hover:bg-[#1B202C]"
                          >
                            <Lock className="w-3.5 h-3.5" />
                          </button>
                          <button
                            type="button"
                            title="Editar"
                            onClick={() => onOpenEditModal(host)}
                            className="p-1.5 rounded-md text-[#8B949E] hover:text-white hover:bg-[#1B202C]"
                          >
                            <Edit3 className="w-3.5 h-3.5" />
                          </button>
                          <button
                            type="button"
                            title="Eliminar"
                            onClick={() => onDeleteHost(host)}
                            className="p-1.5 rounded-md text-[#8B949E] hover:text-[#FCA5A5] hover:bg-[#EF4444]/15"
                          >
                            <Trash2 className="w-3.5 h-3.5" />
                          </button>
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </div>
    </div>
  );
};
