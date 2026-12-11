import 'dart:convert';
import 'dart:typed_data';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import '../widgets/host_modals.dart';

enum _HostFilter { recent, favorites, all }

enum _ViewMode { grid, list }

/// Vista principal Equipos: barra de conexión rápida, filtros, búsqueda y tarjetas/tabla.
class HostsView extends StatefulWidget {
  const HostsView({
    super.key,
    required this.hosts,
    required this.presence,
    required this.onConnect,
    required this.onConnectWithPassword,
    required this.onOpenAddModal,
    required this.onOpenEditModal,
    required this.onDeleteHost,
    required this.onToggleFavorite,
    this.showLocalSystemBanner = false,
    this.localSystemActionLabel = 'Instalar en Windows',
    this.localSystemBusy = false,
    this.onLocalSystemAction,
    this.onDismissLocalSystemBanner,
  });

  final List<HostItemDto> hosts;
  final Map<String, bool> presence;
  final void Function({
    required String address,
    required String title,
    required String codec,
    required int quality,
    required int fps,
  }) onConnect;
  final void Function({
    required String address,
    required String title,
    required String codec,
    required int quality,
    required int fps,
  }) onConnectWithPassword;
  final ValueChanged<String> onOpenAddModal;
  final ValueChanged<HostItemDto> onOpenEditModal;
  final ValueChanged<HostItemDto> onDeleteHost;
  final ValueChanged<HostItemDto> onToggleFavorite;

  final bool showLocalSystemBanner;
  final String localSystemActionLabel;
  final bool localSystemBusy;
  final VoidCallback? onLocalSystemAction;
  final VoidCallback? onDismissLocalSystemBanner;

  @override
  State<HostsView> createState() => _HostsViewState();
}

class _HostsViewState extends State<HostsView> {
  final TextEditingController _quickAddrCtrl = TextEditingController();
  final TextEditingController _searchCtrl = TextEditingController();
  final Map<String, Uint8List?> _thumbCache = <String, Uint8List?>{};

  String _quickCodec = 'H264';
  _HostFilter _filter = _HostFilter.all;
  _ViewMode _viewMode = _ViewMode.grid;
  String _search = '';

  @override
  void dispose() {
    _quickAddrCtrl.dispose();
    _searchCtrl.dispose();
    super.dispose();
  }

  Uint8List? _decodeThumb(String? dataUrl) {
    if (dataUrl == null || dataUrl.isEmpty) return null;
    if (_thumbCache.containsKey(dataUrl)) return _thumbCache[dataUrl];
    Uint8List? bytes;
    final comma = dataUrl.indexOf(',');
    if (comma != -1) {
      try {
        bytes = base64Decode(dataUrl.substring(comma + 1));
      } catch (_) {
        bytes = null;
      }
    }
    if (_thumbCache.length > 64) _thumbCache.clear();
    _thumbCache[dataUrl] = bytes;
    return bytes;
  }

  List<HostItemDto> _filteredHosts() {
    final q = _search.trim().toLowerCase();
    var list = List<HostItemDto>.from(widget.hosts);

    if (_filter == _HostFilter.favorites) {
      list = list.where((h) => h.favorite).toList();
    } else if (_filter == _HostFilter.recent) {
      list = list.where((h) => h.lastConnected > 0).toList()
        ..sort((a, b) => b.lastConnected.compareTo(a.lastConnected));
    } else {
      list.sort((a, b) {
        if (a.favorite != b.favorite) return a.favorite ? -1 : 1;
        return b.lastConnected.compareTo(a.lastConnected);
      });
    }

    if (q.isNotEmpty) {
      list = list
          .where((h) =>
              h.name.toLowerCase().contains(q) ||
              h.address.toLowerCase().contains(q) ||
              h.displayAddress.toLowerCase().contains(q))
          .toList();
    }
    return list;
  }

  void _handleQuickConnect() {
    final norm = normalizeHostAddress(_quickAddrCtrl.text);
    if (norm.isEmpty) return;
    final rawTrim = _quickAddrCtrl.text.trim();
    HostItemDto? saved;
    for (final h in widget.hosts) {
      if (h.address == norm || h.displayAddress == rawTrim) {
        saved = h;
        break;
      }
    }
    widget.onConnect(
      address: norm,
      title: saved?.name ?? formatHostAddress(norm),
      codec: _quickCodec,
      quality: 100,
      fps: 30,
    );
  }

  @override
  Widget build(BuildContext context) {
    final filtered = _filteredHosts();
    final onlineCount = widget.presence.values.where((v) => v).length;

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (widget.showLocalSystemBanner) _buildLocalSystemBanner(),

        // Cabecera + barra de comandos
        Container(
          padding: const EdgeInsets.fromLTRB(24, 20, 24, 16),
          decoration: const BoxDecoration(
            color: Obsidian.canvas,
            border: Border(bottom: BorderSide(color: Obsidian.border)),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          'Control remoto',
                          style: Obsidian.ui(
                            size: 18,
                            weight: FontWeight.w600,
                            color: Obsidian.textStrong,
                            letterSpacing: -0.2,
                          ),
                        ),
                        const SizedBox(height: 2),
                        Text(
                          'Conéctate al instante por ID de 9 dígitos, IP LAN o Tailscale con cifrado E2E.',
                          style: Obsidian.ui(size: 12.5, color: Obsidian.textMuted),
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(width: 12),
                  Container(
                    padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
                    decoration: BoxDecoration(
                      color: Obsidian.card,
                      borderRadius: BorderRadius.circular(8),
                      border: Border.all(color: Obsidian.border),
                    ),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        const Icon(LucideIcons.wifi, size: 14, color: Obsidian.emerald),
                        const SizedBox(width: 8),
                        Text(
                          '$onlineCount equipo(s) en línea ahora',
                          style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 16),

              // Seamless Command Bar
              Container(
                padding: const EdgeInsets.all(8),
                decoration: BoxDecoration(
                  color: Obsidian.card,
                  borderRadius: BorderRadius.circular(12),
                  border: Border.all(color: Obsidian.border),
                  boxShadow: Obsidian.shadowCard,
                ),
                child: Row(
                  children: [
                    Expanded(
                      child: Row(
                        children: [
                          const SizedBox(width: 10),
                          const Icon(LucideIcons.monitor, size: 16, color: Obsidian.textDim),
                          const SizedBox(width: 10),
                          Expanded(
                            child: TextField(
                              controller: _quickAddrCtrl,
                              style: Obsidian.mono(size: 13.5, color: Obsidian.textStrong),
                              decoration: InputDecoration(
                                border: InputBorder.none,
                                isDense: true,
                                contentPadding: const EdgeInsets.symmetric(vertical: 8),
                                hintText:
                                    'ID de 9 dígitos o IP local (ej. 482 910 374 o 192.168.1.25)',
                                hintStyle: Obsidian.ui(size: 13, color: Obsidian.textDim),
                              ),
                              onChanged: (_) => setState(() {}),
                              onSubmitted: (_) => _handleQuickConnect(),
                            ),
                          ),
                        ],
                      ),
                    ),
                    Container(width: 1, height: 24, color: Obsidian.border),
                    const SizedBox(width: 8),
                    _CodecSelect(
                      value: _quickCodec,
                      onChanged: (v) => setState(() => _quickCodec = v),
                    ),
                    const SizedBox(width: 8),
                    ValueListenableBuilder<TextEditingValue>(
                      valueListenable: _quickAddrCtrl,
                      builder: (_, val, _) {
                        final enabled = val.text.trim().isNotEmpty;
                        return ElevatedButton(
                          onPressed: enabled ? _handleQuickConnect : null,
                          style: ElevatedButton.styleFrom(
                            backgroundColor: Obsidian.cobalt,
                            foregroundColor: Obsidian.textStrong,
                            disabledBackgroundColor: Obsidian.a(Obsidian.cobalt, 0.40),
                            disabledForegroundColor: Obsidian.a(Obsidian.textStrong, 0.55),
                            minimumSize: const Size(0, 36),
                            padding: const EdgeInsets.symmetric(horizontal: 16),
                            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                          ),
                          child: Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Text(
                                'Conectar',
                                style: Obsidian.ui(
                                  size: 13,
                                  weight: FontWeight.w600,
                                  color: Obsidian.textStrong,
                                ),
                              ),
                              const SizedBox(width: 6),
                              const Icon(LucideIcons.arrowRight, size: 14),
                            ],
                          ),
                        );
                      },
                    ),
                    const SizedBox(width: 8),
                    TextButton.icon(
                      onPressed: () => widget.onOpenAddModal(_quickAddrCtrl.text.trim()),
                      style: TextButton.styleFrom(
                        backgroundColor: Obsidian.elevated,
                        foregroundColor: Obsidian.text,
                        minimumSize: const Size(0, 36),
                        padding: const EdgeInsets.symmetric(horizontal: 14),
                        shape: RoundedRectangleBorder(
                          borderRadius: BorderRadius.circular(8),
                          side: const BorderSide(color: Obsidian.borderStrong),
                        ),
                      ),
                      icon: const Icon(LucideIcons.plus, size: 14),
                      label: Text('Agregar', style: Obsidian.ui(size: 12.5, weight: FontWeight.w500)),
                    ),
                  ],
                ),
              ),
              const SizedBox(height: 14),

              // Filtros + búsqueda + Grid/List
              Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  Container(
                    padding: const EdgeInsets.all(4),
                    decoration: BoxDecoration(
                      color: Obsidian.card,
                      borderRadius: BorderRadius.circular(8),
                      border: Border.all(color: Obsidian.border),
                    ),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        _FilterChipBtn(
                          label: 'Recientes',
                          active: _filter == _HostFilter.recent,
                          onTap: () => setState(() => _filter = _HostFilter.recent),
                        ),
                        _FilterChipBtn(
                          label: 'Favoritos',
                          active: _filter == _HostFilter.favorites,
                          onTap: () => setState(() => _filter = _HostFilter.favorites),
                        ),
                        _FilterChipBtn(
                          label: 'Todos (${widget.hosts.length})',
                          active: _filter == _HostFilter.all,
                          onTap: () => setState(() => _filter = _HostFilter.all),
                        ),
                      ],
                    ),
                  ),

                  Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      SizedBox(
                        width: 210,
                        height: 32,
                        child: TextField(
                          controller: _searchCtrl,
                          style: Obsidian.ui(size: 12, color: Obsidian.textStrong),
                          decoration: obsidianInputDecoration(
                            hint: 'Buscar equipo o ID...',
                            contentPadding:
                                const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
                            prefixIcon: const Icon(
                              LucideIcons.search,
                              size: 14,
                              color: Obsidian.textDim,
                            ),
                          ),
                          onChanged: (v) => setState(() => _search = v),
                        ),
                      ),
                      const SizedBox(width: 8),
                      Container(
                        padding: const EdgeInsets.all(2),
                        decoration: BoxDecoration(
                          color: Obsidian.card,
                          borderRadius: BorderRadius.circular(8),
                          border: Border.all(color: Obsidian.border),
                        ),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            _ViewToggleBtn(
                              icon: LucideIcons.layoutGrid,
                              tooltip: 'Vista en cuadrícula',
                              active: _viewMode == _ViewMode.grid,
                              onTap: () => setState(() => _viewMode = _ViewMode.grid),
                            ),
                            _ViewToggleBtn(
                              icon: LucideIcons.list,
                              tooltip: 'Vista en lista compacta',
                              active: _viewMode == _ViewMode.list,
                              onTap: () => setState(() => _viewMode = _ViewMode.list),
                            ),
                          ],
                        ),
                      ),
                    ],
                  ),
                ],
              ),
            ],
          ),
        ),

        // Lista / Cuadrícula
        Expanded(
          child: filtered.isEmpty
              ? _buildEmptyState()
              : _viewMode == _ViewMode.grid
                  ? _buildGrid(filtered)
                  : _buildList(filtered),
        ),
      ],
    );
  }

  Widget _buildLocalSystemBanner() {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
      decoration: BoxDecoration(
        color: Obsidian.a(Obsidian.amber, 0.10),
        border: Border(bottom: BorderSide(color: Obsidian.a(Obsidian.amber, 0.30))),
      ),
      child: Row(
        children: [
          Container(
            width: 32,
            height: 32,
            decoration: BoxDecoration(
              color: Obsidian.a(Obsidian.amber, 0.15),
              borderRadius: BorderRadius.circular(8),
              border: Border.all(color: Obsidian.a(Obsidian.amber, 0.35)),
            ),
            child: const Icon(LucideIcons.shieldAlert, size: 16, color: Obsidian.amberLight),
          ),
          const SizedBox(width: 10),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  'Permisos limitados — Instala RandyDesk para control completo (SYSTEM)',
                  style: Obsidian.ui(size: 12.5, weight: FontWeight.w600, color: Obsidian.amberPale),
                ),
                Text(
                  'Sin el servicio instalado, Windows bloquea el Administrador de tareas, ventanas UAC y Ctrl+Alt+Supr.',
                  style: Obsidian.ui(size: 11.5, color: Obsidian.a(Obsidian.amberLight, 0.85)),
                ),
              ],
            ),
          ),
          const SizedBox(width: 12),
          ElevatedButton(
            onPressed: widget.localSystemBusy ? null : widget.onLocalSystemAction,
            style: ElevatedButton.styleFrom(
              backgroundColor: Obsidian.amber,
              foregroundColor: Obsidian.canvas,
              minimumSize: const Size(0, 32),
              padding: const EdgeInsets.symmetric(horizontal: 12),
              shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
            ),
            child: Text(
              widget.localSystemBusy ? 'Aplicando...' : widget.localSystemActionLabel,
              style: Obsidian.ui(size: 12, weight: FontWeight.w600, color: Obsidian.canvas),
            ),
          ),
          const SizedBox(width: 6),
          Tooltip(
            message: 'Ocultar aviso por ahora',
            child: IconButton(
              onPressed: widget.onDismissLocalSystemBanner,
              icon: const Icon(LucideIcons.x, size: 14, color: Obsidian.amberLight),
              padding: EdgeInsets.zero,
              constraints: const BoxConstraints.tightFor(width: 28, height: 28),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildEmptyState() {
    final hasSearch = _search.trim().isNotEmpty;
    return Center(
      child: Padding(
        padding: const EdgeInsets.all(24),
        child: Container(
          width: double.infinity,
          constraints: const BoxConstraints(maxHeight: 280),
          decoration: BoxDecoration(
            color: Obsidian.a(Obsidian.sidebar, 0.45),
            borderRadius: BorderRadius.circular(16),
            border: Border.all(color: Obsidian.border),
          ),
          padding: const EdgeInsets.all(32),
          child: Column(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              Container(
                width: 48,
                height: 48,
                decoration: BoxDecoration(
                  color: Obsidian.card,
                  borderRadius: BorderRadius.circular(14),
                  border: Border.all(color: Obsidian.border),
                ),
                child: const Icon(LucideIcons.monitor, size: 20, color: Obsidian.textDim),
              ),
              const SizedBox(height: 12),
              Text(
                hasSearch ? 'Sin resultados para tu búsqueda' : 'No hay equipos en esta vista',
                style: Obsidian.ui(size: 14, weight: FontWeight.w600, color: Obsidian.text),
              ),
              const SizedBox(height: 4),
              ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 340),
                child: Text(
                  hasSearch
                      ? 'Prueba con otro nombre o borra el filtro de búsqueda.'
                      : 'Agrega tus equipos frecuentes para ver su presencia en línea y conectarte en un clic.',
                  textAlign: TextAlign.center,
                  style: Obsidian.ui(size: 12.5, color: Obsidian.textMuted),
                ),
              ),
              if (!hasSearch) ...[
                const SizedBox(height: 16),
                ElevatedButton.icon(
                  onPressed: () => widget.onOpenAddModal(''),
                  style: ElevatedButton.styleFrom(
                    backgroundColor: Obsidian.cobalt,
                    foregroundColor: Obsidian.textStrong,
                    minimumSize: const Size(0, 36),
                    padding: const EdgeInsets.symmetric(horizontal: 16),
                    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                  ),
                  icon: const Icon(LucideIcons.plus, size: 14),
                  label: Text(
                    'Agregar primer equipo',
                    style: Obsidian.ui(size: 12.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildGrid(List<HostItemDto> filtered) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final w = constraints.maxWidth;
        final cols = w >= 1400 ? 4 : (w >= 1140 ? 3 : (w >= 540 ? 2 : 1));
        const spacing = 16.0;
        final usableW = (w - 48 - spacing * (cols - 1)).clamp(200.0, 2000.0);
        final cardW = usableW / cols;
        // 16:9 aproximado en miniatura + ~90px pie de tarjeta
        final thumbH = (cardW * 9 / 16).clamp(132.0, 190.0);
        final cardH = thumbH + 92;

        return GridView.builder(
          padding: const EdgeInsets.all(24),
          gridDelegate: SliverGridDelegateWithFixedCrossAxisCount(
            crossAxisCount: cols,
            crossAxisSpacing: spacing,
            mainAxisSpacing: spacing,
            mainAxisExtent: cardH,
          ),
          itemCount: filtered.length,
          itemBuilder: (_, idx) {
            final host = filtered[idx];
            final online = widget.presence[host.address] ?? false;
            return _HostGridCard(
              host: host,
              online: online,
              thumbBytes: _decodeThumb(host.thumbnailDataUrl),
              thumbHeight: thumbH,
              onConnect: () => widget.onConnect(
                address: host.address,
                title: host.name,
                codec: host.codec,
                quality: 100,
                fps: 30,
              ),
              onConnectWithPin: () => widget.onConnectWithPassword(
                address: host.address,
                title: host.name,
                codec: host.codec,
                quality: 100,
                fps: 30,
              ),
              onToggleFavorite: () => widget.onToggleFavorite(host),
              onEdit: () => widget.onOpenEditModal(host),
              onDelete: () => widget.onDeleteHost(host),
            );
          },
        );
      },
    );
  }

  Widget _buildList(List<HostItemDto> filtered) {
    return SingleChildScrollView(
      padding: const EdgeInsets.all(24),
      child: Container(
        decoration: BoxDecoration(
          color: Obsidian.card,
          borderRadius: BorderRadius.circular(12),
          border: Border.all(color: Obsidian.border),
          boxShadow: Obsidian.shadowCard,
        ),
        clipBehavior: Clip.antiAlias,
        child: Column(
          children: [
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
              decoration: BoxDecoration(
                color: Obsidian.a(Obsidian.sidebar, 0.7),
                border: const Border(bottom: BorderSide(color: Obsidian.border)),
              ),
              child: Row(
                children: [
                  Expanded(
                    flex: 3,
                    child: Text(
                      'EQUIPO',
                      style: Obsidian.ui(
                        size: 11,
                        weight: FontWeight.w600,
                        color: Obsidian.textDim,
                        letterSpacing: 0.6,
                      ),
                    ),
                  ),
                  Expanded(
                    flex: 2,
                    child: Text(
                      'DIRECCIÓN / ID',
                      style: Obsidian.ui(
                        size: 11,
                        weight: FontWeight.w600,
                        color: Obsidian.textDim,
                        letterSpacing: 0.6,
                      ),
                    ),
                  ),
                  Expanded(
                    flex: 2,
                    child: Text(
                      'ESTADO',
                      style: Obsidian.ui(
                        size: 11,
                        weight: FontWeight.w600,
                        color: Obsidian.textDim,
                        letterSpacing: 0.6,
                      ),
                    ),
                  ),
                  SizedBox(
                    width: 80,
                    child: Text(
                      'CÓDEC',
                      style: Obsidian.ui(
                        size: 11,
                        weight: FontWeight.w600,
                        color: Obsidian.textDim,
                        letterSpacing: 0.6,
                      ),
                    ),
                  ),
                  Expanded(
                    flex: 2,
                    child: Text(
                      'ÚLTIMA CONEXIÓN',
                      style: Obsidian.ui(
                        size: 11,
                        weight: FontWeight.w600,
                        color: Obsidian.textDim,
                        letterSpacing: 0.6,
                      ),
                    ),
                  ),
                  SizedBox(
                    width: 210,
                    child: Text(
                      'ACCIONES',
                      textAlign: TextAlign.right,
                      style: Obsidian.ui(
                        size: 11,
                        weight: FontWeight.w600,
                        color: Obsidian.textDim,
                        letterSpacing: 0.6,
                      ),
                    ),
                  ),
                ],
              ),
            ),
            for (var i = 0; i < filtered.length; i++) ...[
              if (i > 0) Container(height: 1, color: Obsidian.a(Obsidian.border, 0.7)),
              _HostListRow(
                host: filtered[i],
                online: widget.presence[filtered[i].address] ?? false,
                onConnect: () => widget.onConnect(
                  address: filtered[i].address,
                  title: filtered[i].name,
                  codec: filtered[i].codec,
                  quality: 100,
                  fps: 30,
                ),
                onConnectWithPin: () => widget.onConnectWithPassword(
                  address: filtered[i].address,
                  title: filtered[i].name,
                  codec: filtered[i].codec,
                  quality: 100,
                  fps: 30,
                ),
                onToggleFavorite: () => widget.onToggleFavorite(filtered[i]),
                onEdit: () => widget.onOpenEditModal(filtered[i]),
                onDelete: () => widget.onDeleteHost(filtered[i]),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

class _CodecSelect extends StatelessWidget {
  const _CodecSelect({required this.value, required this.onChanged});
  final String value;
  final ValueChanged<String> onChanged;

  @override
  Widget build(BuildContext context) {
    return Container(
      height: 36,
      padding: const EdgeInsets.symmetric(horizontal: 10),
      decoration: BoxDecoration(
        color: Obsidian.elevated,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: Obsidian.borderSoft),
      ),
      child: DropdownButtonHideUnderline(
        child: DropdownButton<String>(
          value: value,
          dropdownColor: Obsidian.elevated,
          icon: const Icon(LucideIcons.chevronDown, size: 14, color: Obsidian.textMuted),
          style: Obsidian.ui(size: 12, weight: FontWeight.w500, color: Obsidian.text),
          items: const [
            DropdownMenuItem(value: 'H264', child: Text('H.264 (GPU / Fluido)')),
            DropdownMenuItem(value: 'Jpeg', child: Text('JPEG (Equilibrado)')),
            DropdownMenuItem(value: 'Lz4Rgba', child: Text('LZ4 (LAN sin pérdida)')),
          ],
          onChanged: (v) {
            if (v != null) onChanged(v);
          },
        ),
      ),
    );
  }
}

class _FilterChipBtn extends StatelessWidget {
  const _FilterChipBtn({required this.label, required this.active, required this.onTap});
  final String label;
  final bool active;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      child: GestureDetector(
        onTap: onTap,
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 5),
          decoration: BoxDecoration(
            color: active ? Obsidian.elevated : const Color(0x00000000),
            borderRadius: BorderRadius.circular(6),
          ),
          child: Text(
            label,
            style: Obsidian.ui(
              size: 12,
              weight: FontWeight.w500,
              color: active ? Obsidian.textStrong : Obsidian.textMuted,
            ),
          ),
        ),
      ),
    );
  }
}

class _ViewToggleBtn extends StatelessWidget {
  const _ViewToggleBtn({
    required this.icon,
    required this.tooltip,
    required this.active,
    required this.onTap,
  });
  final IconData icon;
  final String tooltip;
  final bool active;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tooltip,
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        child: GestureDetector(
          onTap: onTap,
          child: Container(
            padding: const EdgeInsets.all(6),
            decoration: BoxDecoration(
              color: active ? Obsidian.elevated : const Color(0x00000000),
              borderRadius: BorderRadius.circular(6),
            ),
            child: Icon(icon, size: 14, color: active ? Obsidian.textStrong : Obsidian.textDim),
          ),
        ),
      ),
    );
  }
}

class _HostGridCard extends StatefulWidget {
  const _HostGridCard({
    required this.host,
    required this.online,
    required this.thumbBytes,
    required this.thumbHeight,
    required this.onConnect,
    required this.onConnectWithPin,
    required this.onToggleFavorite,
    required this.onEdit,
    required this.onDelete,
  });

  final HostItemDto host;
  final bool online;
  final Uint8List? thumbBytes;
  final double thumbHeight;
  final VoidCallback onConnect;
  final VoidCallback onConnectWithPin;
  final VoidCallback onToggleFavorite;
  final VoidCallback onEdit;
  final VoidCallback onDelete;

  @override
  State<_HostGridCard> createState() => _HostGridCardState();
}

class _HostGridCardState extends State<_HostGridCard> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final palette = paletteFor(widget.host.colorIdx);

    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 140),
        decoration: BoxDecoration(
          color: Obsidian.card,
          borderRadius: BorderRadius.circular(12),
          border: Border.all(
            color: _hovered ? Obsidian.a(Obsidian.cobalt, 0.55) : Obsidian.border,
          ),
          boxShadow: Obsidian.shadowCard,
        ),
        clipBehavior: Clip.antiAlias,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            // Miniatura 16:9 clickable
            MouseRegion(
              cursor: SystemMouseCursors.click,
              child: GestureDetector(
                onTap: widget.onConnect,
                child: SizedBox(
                  height: widget.thumbHeight,
                  child: Stack(
                    fit: StackFit.expand,
                    children: [
                      if (widget.thumbBytes != null)
                        Image.memory(
                          widget.thumbBytes!,
                          fit: BoxFit.cover,
                          gaplessPlayback: true,
                        )
                      else
                        Container(
                          decoration: BoxDecoration(
                            gradient: LinearGradient(
                              begin: Alignment.topLeft,
                              end: Alignment.bottomRight,
                              colors: palette.gradientColors,
                            ),
                          ),
                          child: Column(
                            mainAxisAlignment: MainAxisAlignment.center,
                            children: [
                              Icon(
                                LucideIcons.monitor,
                                size: 32,
                                color: Obsidian.a(Obsidian.textStrong, 0.25),
                              ),
                              const SizedBox(height: 6),
                              Text(
                                widget.host.displayAddress,
                                style: Obsidian.mono(
                                  size: 11,
                                  color: Obsidian.a(Obsidian.textStrong, 0.30),
                                  letterSpacing: 1.5,
                                ),
                              ),
                            ],
                          ),
                        ),

                      // Smooth bottom dark scrim gradient
                      Container(
                        decoration: BoxDecoration(
                          gradient: LinearGradient(
                            begin: Alignment.topCenter,
                            end: Alignment.bottomCenter,
                            colors: [
                              Obsidian.a(const Color(0xFF000000), 0.22),
                              const Color(0x00000000),
                              Obsidian.card,
                            ],
                            stops: const [0.0, 0.55, 1.0],
                          ),
                        ),
                      ),

                      // Hover "Conectar ahora"
                      if (_hovered)
                        Container(
                          color: Obsidian.a(Obsidian.canvas, 0.46),
                          alignment: Alignment.center,
                          child: Container(
                            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 7),
                            decoration: BoxDecoration(
                              color: Obsidian.cobalt,
                              borderRadius: BorderRadius.circular(8),
                              boxShadow: Obsidian.shadowGlass,
                            ),
                            child: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                const Icon(LucideIcons.play, size: 14, color: Obsidian.textStrong),
                                const SizedBox(width: 6),
                                Text(
                                  'Conectar ahora',
                                  style: Obsidian.ui(
                                    size: 12,
                                    weight: FontWeight.w600,
                                    color: Obsidian.textStrong,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ),

                      // Píldora En línea + Estrella favorito
                      Positioned(
                        top: 10,
                        left: 10,
                        right: 10,
                        child: Row(
                          mainAxisAlignment: MainAxisAlignment.spaceBetween,
                          children: [
                            Container(
                              padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
                              decoration: BoxDecoration(
                                color: Obsidian.a(Obsidian.canvas, 0.76),
                                borderRadius: BorderRadius.circular(999),
                                border: Border.all(
                                  color: widget.online
                                      ? Obsidian.a(Obsidian.emerald, 0.40)
                                      : Obsidian.a(Obsidian.textStrong, 0.12),
                                ),
                              ),
                              child: Row(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  Container(
                                    width: 6,
                                    height: 6,
                                    decoration: BoxDecoration(
                                      color: widget.online ? Obsidian.emerald : Obsidian.textDim,
                                      shape: BoxShape.circle,
                                    ),
                                  ),
                                  const SizedBox(width: 6),
                                  Text(
                                    widget.online ? 'En línea' : 'Desconectado',
                                    style: Obsidian.ui(
                                      size: 10.5,
                                      weight: FontWeight.w600,
                                      color: widget.online
                                          ? Obsidian.emeraldLight
                                          : Obsidian.textMuted,
                                    ),
                                  ),
                                ],
                              ),
                            ),
                            Tooltip(
                              message: widget.host.favorite
                                  ? 'Quitar de favoritos'
                                  : 'Marcar favorito',
                              child: GestureDetector(
                                onTap: widget.onToggleFavorite,
                                child: Container(
                                  padding: const EdgeInsets.all(6),
                                  decoration: BoxDecoration(
                                    color: widget.host.favorite
                                        ? Obsidian.a(Obsidian.amber, 0.20)
                                        : Obsidian.a(Obsidian.canvas, 0.65),
                                    borderRadius: BorderRadius.circular(8),
                                    border: Border.all(
                                      color: widget.host.favorite
                                          ? Obsidian.a(Obsidian.amber, 0.42)
                                          : Obsidian.a(Obsidian.textStrong, 0.12),
                                    ),
                                  ),
                                  child: Icon(
                                    LucideIcons.star,
                                    size: 14,
                                    color: widget.host.favorite
                                        ? const Color(0xFFFBBF24)
                                        : Obsidian.textMuted,
                                  ),
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),

            // Pie limpio de tarjeta + menú ⋮
            Expanded(
              child: Padding(
                padding: const EdgeInsets.fromLTRB(14, 10, 10, 10),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisAlignment: MainAxisAlignment.center,
                        children: [
                          Text(
                            widget.host.name,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: Obsidian.ui(
                              size: 13.5,
                              weight: FontWeight.w600,
                              color: Obsidian.textStrong,
                            ),
                          ),
                          const SizedBox(height: 3),
                          Row(
                            children: [
                              Flexible(
                                child: Text(
                                  widget.host.displayAddress,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: Obsidian.mono(size: 11.5, color: Obsidian.textCool),
                                ),
                              ),
                              const SizedBox(width: 8),
                              Container(
                                padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
                                decoration: BoxDecoration(
                                  color: Obsidian.elevated,
                                  borderRadius: BorderRadius.circular(4),
                                  border: Border.all(color: Obsidian.borderSoft),
                                ),
                                child: Text(
                                  codecShortLabel(widget.host.codec),
                                  style: Obsidian.mono(size: 10, color: Obsidian.textSoft),
                                ),
                              ),
                            ],
                          ),
                          const SizedBox(height: 6),
                          Row(
                            children: [
                              const Icon(LucideIcons.clock, size: 12, color: Obsidian.textDim),
                              const SizedBox(width: 5),
                              Text(
                                formatRelativeTime(widget.host.lastConnected),
                                style: Obsidian.ui(size: 11, color: Obsidian.textDim),
                              ),
                            ],
                          ),
                        ],
                      ),
                    ),
                    PopupMenuButton<String>(
                      tooltip: 'Opciones del equipo',
                      icon: const Icon(LucideIcons.ellipsisVertical, size: 16, color: Obsidian.textMuted),
                      padding: EdgeInsets.zero,
                      onSelected: (action) {
                        switch (action) {
                          case 'pin':
                            widget.onConnectWithPin();
                            break;
                          case 'edit':
                            widget.onEdit();
                            break;
                          case 'delete':
                            widget.onDelete();
                            break;
                        }
                      },
                      itemBuilder: (_) => [
                        PopupMenuItem<String>(
                          value: 'pin',
                          child: Row(
                            children: [
                              const Icon(LucideIcons.lock, size: 14, color: Obsidian.amber),
                              const SizedBox(width: 8),
                              Text('Conectar con PIN', style: Obsidian.ui(size: 12)),
                            ],
                          ),
                        ),
                        PopupMenuItem<String>(
                          value: 'edit',
                          child: Row(
                            children: [
                              const Icon(LucideIcons.pencil, size: 14, color: Obsidian.cobaltLight),
                              const SizedBox(width: 8),
                              Text('Editar equipo', style: Obsidian.ui(size: 12)),
                            ],
                          ),
                        ),
                        const PopupMenuDivider(),
                        PopupMenuItem<String>(
                          value: 'delete',
                          child: Row(
                            children: [
                              const Icon(LucideIcons.trash2, size: 14, color: Obsidian.dangerLight),
                              const SizedBox(width: 8),
                              Text('Eliminar', style: Obsidian.ui(size: 12, color: Obsidian.dangerLight)),
                            ],
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _HostListRow extends StatefulWidget {
  const _HostListRow({
    required this.host,
    required this.online,
    required this.onConnect,
    required this.onConnectWithPin,
    required this.onToggleFavorite,
    required this.onEdit,
    required this.onDelete,
  });

  final HostItemDto host;
  final bool online;
  final VoidCallback onConnect;
  final VoidCallback onConnectWithPin;
  final VoidCallback onToggleFavorite;
  final VoidCallback onEdit;
  final VoidCallback onDelete;

  @override
  State<_HostListRow> createState() => _HostListRowState();
}

class _HostListRowState extends State<_HostListRow> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final palette = paletteFor(widget.host.colorIdx);
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Container(
        color: _hovered ? Obsidian.a(Obsidian.elevated, 0.55) : const Color(0x00000000),
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
        child: Row(
          children: [
            Expanded(
              flex: 3,
              child: Row(
                children: [
                  MouseRegion(
                    cursor: SystemMouseCursors.click,
                    child: GestureDetector(
                      onTap: widget.onToggleFavorite,
                      child: Icon(
                        LucideIcons.star,
                        size: 14,
                        color: widget.host.favorite
                            ? const Color(0xFFFBBF24)
                            : const Color(0xFF484F58),
                      ),
                    ),
                  ),
                  const SizedBox(width: 10),
                  Container(
                    width: 10,
                    height: 10,
                    decoration: BoxDecoration(color: palette.swatch, shape: BoxShape.circle),
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: Text(
                      widget.host.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Obsidian.ui(
                        size: 12.5,
                        weight: FontWeight.w500,
                        color: Obsidian.textStrong,
                      ),
                    ),
                  ),
                ],
              ),
            ),
            Expanded(
              flex: 2,
              child: Text(
                widget.host.displayAddress,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: Obsidian.mono(size: 12.5, color: Obsidian.textCool),
              ),
            ),
            Expanded(
              flex: 2,
              child: Row(
                children: [
                  Container(
                    width: 6,
                    height: 6,
                    decoration: BoxDecoration(
                      color: widget.online ? Obsidian.emerald : const Color(0xFF484F58),
                      shape: BoxShape.circle,
                    ),
                  ),
                  const SizedBox(width: 6),
                  Text(
                    widget.online ? 'En línea' : 'Desconectado',
                    style: Obsidian.ui(
                      size: 11.5,
                      weight: FontWeight.w500,
                      color: widget.online ? Obsidian.emeraldLight : Obsidian.textDim,
                    ),
                  ),
                ],
              ),
            ),
            SizedBox(
              width: 80,
              child: Align(
                alignment: Alignment.centerLeft,
                child: Container(
                  padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                  decoration: BoxDecoration(
                    color: Obsidian.elevated,
                    borderRadius: BorderRadius.circular(4),
                    border: Border.all(color: Obsidian.borderSoft),
                  ),
                  child: Text(
                    codecShortLabel(widget.host.codec),
                    style: Obsidian.mono(size: 10.5, color: Obsidian.textSoft),
                  ),
                ),
              ),
            ),
            Expanded(
              flex: 2,
              child: Text(
                formatRelativeTime(widget.host.lastConnected),
                style: Obsidian.ui(size: 12.5, color: Obsidian.textMuted),
              ),
            ),
            SizedBox(
              width: 210,
              child: Row(
                mainAxisAlignment: MainAxisAlignment.end,
                children: [
                  ElevatedButton.icon(
                    onPressed: widget.onConnect,
                    style: ElevatedButton.styleFrom(
                      backgroundColor: Obsidian.cobalt,
                      foregroundColor: Obsidian.textStrong,
                      minimumSize: const Size(0, 28),
                      padding: const EdgeInsets.symmetric(horizontal: 10),
                      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
                    ),
                    icon: const Icon(LucideIcons.play, size: 12),
                    label: Text(
                      'Conectar',
                      style: Obsidian.ui(size: 11.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                    ),
                  ),
                  const SizedBox(width: 4),
                  Tooltip(
                    message: 'Conectar con PIN',
                    child: IconButton(
                      onPressed: widget.onConnectWithPin,
                      icon: const Icon(LucideIcons.lock, size: 14, color: Obsidian.textMuted),
                      padding: EdgeInsets.zero,
                      constraints: const BoxConstraints.tightFor(width: 28, height: 28),
                    ),
                  ),
                  Tooltip(
                    message: 'Editar',
                    child: IconButton(
                      onPressed: widget.onEdit,
                      icon: const Icon(LucideIcons.pencil, size: 14, color: Obsidian.textMuted),
                      padding: EdgeInsets.zero,
                      constraints: const BoxConstraints.tightFor(width: 28, height: 28),
                    ),
                  ),
                  Tooltip(
                    message: 'Eliminar',
                    child: IconButton(
                      onPressed: widget.onDelete,
                      icon: const Icon(LucideIcons.trash2, size: 14, color: Obsidian.textMuted),
                      padding: EdgeInsets.zero,
                      constraints: const BoxConstraints.tightFor(width: 28, height: 28),
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
