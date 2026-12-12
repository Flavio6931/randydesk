import 'dart:convert';
import 'dart:typed_data';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import '../widgets/host_modals.dart';
import '../widgets/obsidian_primitives.dart';

enum _HostFilter { recent, favorites, all }

enum _ViewMode { grid, list }

/// Vista principal Equipos (Obsidian Pro 2.5): cabecera editorial, barra de conexión
/// rápida con foco luminoso, filtros, búsqueda y tarjetas/lista compacta.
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
    this.onOpenQuickConnect,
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
  final VoidCallback? onOpenQuickConnect;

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
  final FocusNode _quickAddrFocus = FocusNode();
  final TextEditingController _searchCtrl = TextEditingController();
  final Map<String, Uint8List?> _thumbCache = <String, Uint8List?>{};

  bool _quickAddrFocused = false;
  String _quickCodec = 'H264';
  _HostFilter _filter = _HostFilter.all;
  _ViewMode _viewMode = _ViewMode.grid;
  String _search = '';

  @override
  void initState() {
    super.initState();
    _quickAddrFocus.addListener(_handleQuickFocusChange);
  }

  @override
  void dispose() {
    _quickAddrFocus.removeListener(_handleQuickFocusChange);
    _quickAddrFocus.dispose();
    _quickAddrCtrl.dispose();
    _searchCtrl.dispose();
    super.dispose();
  }

  void _handleQuickFocusChange() {
    if (_quickAddrFocused != _quickAddrFocus.hasFocus && mounted) {
      setState(() => _quickAddrFocused = _quickAddrFocus.hasFocus);
    }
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

        // Cabecera compacta + barra de comandos + controles de vista
        Container(
          padding: const EdgeInsets.fromLTRB(24, 14, 24, 14),
          decoration: const BoxDecoration(
            color: Obsidian.canvas,
            border: Border(bottom: BorderSide(color: Obsidian.border)),
          ),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              _buildHeaderRow(onlineCount),
              const SizedBox(height: 12),
              _buildCommandBar(),
              const SizedBox(height: 12),
              _buildFilterBar(),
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

  /// Fila superior editorial: título, estado de presencia en vivo y atajo `Ctrl+K`.
  Widget _buildHeaderRow(int onlineCount) {
    final hasOnline = onlineCount > 0;
    return Row(
      children: [
        Text(
          'Control remoto',
          style: Obsidian.ui(
            size: 17,
            weight: FontWeight.w600,
            color: Obsidian.textStrong,
            letterSpacing: -0.25,
          ),
        ),
        const SizedBox(width: 12),
        Container(
          padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 4),
          decoration: BoxDecoration(
            color: hasOnline ? Obsidian.a(Obsidian.emerald, 0.10) : Obsidian.card,
            borderRadius: BorderRadius.circular(999),
            border: Border.all(
              color: hasOnline ? Obsidian.a(Obsidian.emerald, 0.28) : Obsidian.border,
            ),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              ObsidianPulseDot(
                color: hasOnline ? Obsidian.emerald : Obsidian.textDim,
                size: 6.5,
                animate: hasOnline,
              ),
              const SizedBox(width: 7),
              Text(
                hasOnline ? '$onlineCount en línea' : 'Sin equipos en línea',
                style: Obsidian.ui(
                  size: 11.5,
                  weight: FontWeight.w500,
                  color: hasOnline ? Obsidian.emeraldLight : Obsidian.textMuted,
                ),
              ),
            ],
          ),
        ),
        const Spacer(),
        if (widget.onOpenQuickConnect != null)
          Tooltip(
            message: 'Abrir conexión rápida (Ctrl+K)',
            child: ObsidianKeycap(
              label: 'Ctrl+K',
              onTap: widget.onOpenQuickConnect,
            ),
          ),
      ],
    );
  }

  /// Barra de conexión rápida con halo Cobalt animado al enfocar el campo.
  Widget _buildCommandBar() {
    return AnimatedContainer(
      duration: const Duration(milliseconds: 150),
      curve: Curves.easeOut,
      decoration: BoxDecoration(
        color: Obsidian.card,
        borderRadius: BorderRadius.circular(12),
        border: Border.all(
          color: _quickAddrFocused ? Obsidian.cobalt : Obsidian.border,
        ),
        boxShadow: _quickAddrFocused
            ? const [
                BoxShadow(color: Obsidian.cobaltGlow, blurRadius: 14),
                ...Obsidian.shadowCard,
              ]
            : Obsidian.shadowCard,
      ),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(11),
        child: CustomPaint(
          foregroundPainter: _TopRimHairlinePainter(
            radius: 12,
            color: _quickAddrFocused
                ? Obsidian.a(Obsidian.cobaltLight, 0.24)
                : Obsidian.surfaceRim,
          ),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 6),
            child: Row(
              children: [
                Expanded(
                  child: GestureDetector(
                    behavior: HitTestBehavior.translucent,
                    onTap: _quickAddrFocus.requestFocus,
                    child: Row(
                      children: [
                        const SizedBox(width: 9),
                        AnimatedSwitcher(
                          duration: const Duration(milliseconds: 150),
                          child: Icon(
                            LucideIcons.monitor,
                            key: ValueKey<bool>(_quickAddrFocused),
                            size: 15,
                            color: _quickAddrFocused
                                ? Obsidian.cobaltLight
                                : Obsidian.textDim,
                          ),
                        ),
                        const SizedBox(width: 10),
                        Expanded(
                          child: TextField(
                            controller: _quickAddrCtrl,
                            focusNode: _quickAddrFocus,
                            inputFormatters: const [RemoteIdInputFormatter()],
                            cursorColor: Obsidian.cobaltLight,
                            style: Obsidian.mono(
                              size: 13.5,
                              color: Obsidian.textStrong,
                            ),
                            decoration: InputDecoration(
                              border: InputBorder.none,
                              isDense: true,
                              contentPadding: const EdgeInsets.symmetric(vertical: 8),
                              hintText: 'ID de 9 dígitos o IP local (ej. 482 910 374)',
                              hintStyle: Obsidian.ui(
                                size: 12.5,
                                color: Obsidian.textDim,
                              ),
                            ),
                            onSubmitted: (_) => _handleQuickConnect(),
                          ),
                        ),
                        ValueListenableBuilder<TextEditingValue>(
                          valueListenable: _quickAddrCtrl,
                          builder: (_, val, _) {
                            if (val.text.isEmpty) return const SizedBox.shrink();
                            return _CompactIconBtn(
                              icon: LucideIcons.x,
                              size: 13,
                              tooltip: 'Limpiar dirección',
                              onTap: () {
                                _quickAddrCtrl.clear();
                                _quickAddrFocus.requestFocus();
                              },
                            );
                          },
                        ),
                        const SizedBox(width: 4),
                      ],
                    ),
                  ),
                ),
                Container(width: 1, height: 22, color: Obsidian.border),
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
                    return _ConnectPrimaryBtn(
                      enabled: enabled,
                      onPressed: enabled ? _handleQuickConnect : null,
                    );
                  },
                ),
                const SizedBox(width: 6),
                _AddSecondaryBtn(
                  onPressed: () => widget.onOpenAddModal(_quickAddrCtrl.text.trim()),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  /// Fila de filtros de lista, búsqueda local y alternador cuadrícula/lista.
  Widget _buildFilterBar() {
    return SizedBox(
      width: double.infinity,
      child: Wrap(
        alignment: WrapAlignment.spaceBetween,
        crossAxisAlignment: WrapCrossAlignment.center,
        spacing: 12,
        runSpacing: 8,
        children: [
          Container(
            padding: const EdgeInsets.all(3),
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
                width: 220,
                height: 32,
                child: TextField(
                  controller: _searchCtrl,
                  cursorColor: Obsidian.cobaltLight,
                  style: Obsidian.ui(size: 12, color: Obsidian.textStrong),
                  decoration: obsidianInputDecoration(
                    hint: 'Buscar equipo o ID...',
                    contentPadding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
                    prefixIcon: const Icon(
                      LucideIcons.search,
                      size: 13.5,
                      color: Obsidian.textDim,
                    ),
                    suffixIcon: _search.isNotEmpty
                        ? _CompactIconBtn(
                            icon: LucideIcons.x,
                            size: 12.5,
                            tooltip: 'Borrar búsqueda',
                            onTap: () {
                              _searchCtrl.clear();
                              setState(() => _search = '');
                            },
                          )
                        : null,
                  ).copyWith(
                    prefixIconConstraints: const BoxConstraints.tightFor(width: 32, height: 32),
                    suffixIconConstraints: const BoxConstraints.tightFor(width: 28, height: 28),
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
    );
  }

  Widget _buildLocalSystemBanner() {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 10),
      decoration: BoxDecoration(
        color: Obsidian.a(Obsidian.amber, 0.09),
        border: Border(bottom: BorderSide(color: Obsidian.a(Obsidian.amber, 0.28))),
      ),
      child: Row(
        children: [
          Container(
            width: 30,
            height: 30,
            decoration: BoxDecoration(
              color: Obsidian.a(Obsidian.amber, 0.14),
              borderRadius: BorderRadius.circular(8),
              border: Border.all(color: Obsidian.a(Obsidian.amber, 0.34)),
            ),
            child: const Icon(LucideIcons.shieldAlert, size: 15, color: Obsidian.amberLight),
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
              elevation: 0,
              minimumSize: const Size(0, 30),
              padding: const EdgeInsets.symmetric(horizontal: 12),
              shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(7)),
            ),
            child: Text(
              widget.localSystemBusy ? 'Aplicando...' : widget.localSystemActionLabel,
              style: Obsidian.ui(size: 12, weight: FontWeight.w600, color: Obsidian.canvas),
            ),
          ),
          const SizedBox(width: 6),
          _CompactIconBtn(
            icon: LucideIcons.x,
            size: 14,
            color: Obsidian.amberLight,
            hoverColor: Obsidian.amberPale,
            tooltip: 'Ocultar aviso por ahora',
            onTap: widget.onDismissLocalSystemBanner,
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
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 460, maxHeight: 280),
          child: ObsidianSurface(
            color: Obsidian.a(Obsidian.sidebar, 0.72),
            borderColor: Obsidian.border,
            radius: 14,
            padding: const EdgeInsets.all(28),
            child: Column(
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                Container(
                  width: 46,
                  height: 46,
                  decoration: BoxDecoration(
                    color: Obsidian.card,
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(color: Obsidian.borderSoft),
                  ),
                  child: Icon(
                    hasSearch ? LucideIcons.search : LucideIcons.monitor,
                    size: 19,
                    color: Obsidian.textDim,
                  ),
                ),
                const SizedBox(height: 12),
                Text(
                  hasSearch ? 'Sin resultados para tu búsqueda' : 'No hay equipos en esta vista',
                  style: Obsidian.ui(size: 14, weight: FontWeight.w600, color: Obsidian.textStrong),
                ),
                const SizedBox(height: 4),
                Text(
                  hasSearch
                      ? 'Prueba con otro nombre o borra el filtro de búsqueda.'
                      : 'Agrega tus equipos frecuentes para ver su presencia en línea y conectarte en un clic.',
                  textAlign: TextAlign.center,
                  style: Obsidian.ui(size: 12.5, color: Obsidian.textMuted),
                ),
                const SizedBox(height: 16),
                if (hasSearch)
                  TextButton(
                    onPressed: () {
                      _searchCtrl.clear();
                      setState(() => _search = '');
                    },
                    style: TextButton.styleFrom(
                      backgroundColor: Obsidian.elevated,
                      foregroundColor: Obsidian.text,
                      minimumSize: const Size(0, 34),
                      padding: const EdgeInsets.symmetric(horizontal: 14),
                      shape: RoundedRectangleBorder(
                        borderRadius: BorderRadius.circular(8),
                        side: const BorderSide(color: Obsidian.borderStrong),
                      ),
                    ),
                    child: Text(
                      'Limpiar búsqueda',
                      style: Obsidian.ui(size: 12.5, weight: FontWeight.w500),
                    ),
                  )
                else
                  ElevatedButton.icon(
                    onPressed: () => widget.onOpenAddModal(''),
                    style: ElevatedButton.styleFrom(
                      backgroundColor: Obsidian.cobalt,
                      foregroundColor: Obsidian.textStrong,
                      elevation: 0,
                      minimumSize: const Size(0, 34),
                      padding: const EdgeInsets.symmetric(horizontal: 16),
                      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                    ),
                    icon: const Icon(LucideIcons.plus, size: 14),
                    label: Text(
                      'Agregar primer equipo',
                      style: Obsidian.ui(
                        size: 12.5,
                        weight: FontWeight.w600,
                        color: Obsidian.textStrong,
                      ),
                    ),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildGrid(List<HostItemDto> filtered) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final w = constraints.maxWidth;
        final cols = w >= 1220 ? 4 : (w >= 820 ? 3 : (w >= 520 ? 2 : 1));
        const spacing = 14.0;
        final usableW = (w - 48 - spacing * (cols - 1)).clamp(200.0, 2400.0);
        final cardW = usableW / cols;
        // Proporción 16:9 acotada + 86 px pie compacto para 3×2 tarjetas completas en 1280×800.
        final thumbH = (cardW * 9 / 16).clamp(112.0, 160.0);
        final cardH = thumbH + 86.0;

        return GridView.builder(
          padding: const EdgeInsets.fromLTRB(24, 18, 24, 20),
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
    final headerStyle = Obsidian.ui(
      size: 11.5,
      weight: FontWeight.w500,
      color: Obsidian.textMuted,
    );

    return SingleChildScrollView(
      padding: const EdgeInsets.fromLTRB(24, 18, 24, 24),
      child: ObsidianSurface(
        padding: EdgeInsets.zero,
        radius: 12,
        color: Obsidian.card,
        borderColor: Obsidian.border,
        shadows: Obsidian.shadowCard,
        child: Column(
          children: [
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 11),
              decoration: BoxDecoration(
                color: Obsidian.a(Obsidian.sidebar, 0.78),
                border: const Border(bottom: BorderSide(color: Obsidian.border)),
              ),
              child: Row(
                children: [
                  Expanded(flex: 3, child: Text('Equipo', style: headerStyle)),
                  Expanded(flex: 2, child: Text('Dirección / ID', style: headerStyle)),
                  Expanded(flex: 2, child: Text('Estado', style: headerStyle)),
                  SizedBox(width: 82, child: Text('Códec', style: headerStyle)),
                  Expanded(flex: 2, child: Text('Última conexión', style: headerStyle)),
                  SizedBox(
                    width: 212,
                    child: Text('Acciones', textAlign: TextAlign.right, style: headerStyle),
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

/// Selector de códec de video en la barra de conexión rápida.
class _CodecSelect extends StatefulWidget {
  const _CodecSelect({required this.value, required this.onChanged});
  final String value;
  final ValueChanged<String> onChanged;

  @override
  State<_CodecSelect> createState() => _CodecSelectState();
}

class _CodecSelectState extends State<_CodecSelect> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 120),
        height: 34,
        padding: const EdgeInsets.symmetric(horizontal: 10),
        decoration: BoxDecoration(
          color: _hovered ? Obsidian.elevatedHover : Obsidian.elevated,
          borderRadius: BorderRadius.circular(8),
          border: Border.all(
            color: _hovered ? Obsidian.borderStrong : Obsidian.borderSoft,
          ),
        ),
        child: DropdownButtonHideUnderline(
          child: DropdownButton<String>(
            value: widget.value,
            isDense: true,
            dropdownColor: Obsidian.elevated,
            focusColor: const Color(0x00000000),
            borderRadius: BorderRadius.circular(8),
            icon: const Padding(
              padding: EdgeInsets.only(left: 6),
              child: Icon(LucideIcons.chevronDown, size: 13.5, color: Obsidian.textMuted),
            ),
            style: Obsidian.ui(size: 12, weight: FontWeight.w500, color: Obsidian.text),
            items: const [
              DropdownMenuItem(value: 'H264', child: Text('H.264 (GPU)')),
              DropdownMenuItem(value: 'Jpeg', child: Text('JPEG')),
              DropdownMenuItem(value: 'Lz4Rgba', child: Text('LZ4 LAN')),
            ],
            onChanged: (v) {
              if (v != null) widget.onChanged(v);
            },
          ),
        ),
      ),
    );
  }
}

/// Botón primario `Conectar` limpio (sin flechas decorativas) con hover Cobalt nítido.
class _ConnectPrimaryBtn extends StatefulWidget {
  const _ConnectPrimaryBtn({required this.enabled, required this.onPressed});
  final bool enabled;
  final VoidCallback? onPressed;

  @override
  State<_ConnectPrimaryBtn> createState() => _ConnectPrimaryBtnState();
}

class _ConnectPrimaryBtnState extends State<_ConnectPrimaryBtn> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final bg = !widget.enabled
        ? Obsidian.a(Obsidian.cobalt, 0.28)
        : (_hovered ? Obsidian.cobaltHover : Obsidian.cobalt);
    final fg = widget.enabled
        ? Obsidian.textStrong
        : Obsidian.a(Obsidian.textStrong, 0.45);

    return MouseRegion(
      cursor: widget.enabled ? SystemMouseCursors.click : SystemMouseCursors.basic,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.onPressed,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 120),
          height: 34,
          padding: const EdgeInsets.symmetric(horizontal: 16),
          alignment: Alignment.center,
          decoration: BoxDecoration(
            color: bg,
            borderRadius: BorderRadius.circular(8),
            border: Border.all(
              color: widget.enabled
                  ? Obsidian.a(Obsidian.cobaltLight, _hovered ? 0.35 : 0.18)
                  : Obsidian.a(Obsidian.cobalt, 0.18),
            ),
          ),
          child: Text(
            'Conectar',
            style: Obsidian.ui(
              size: 12.5,
              weight: FontWeight.w600,
              color: fg,
            ),
          ),
        ),
      ),
    );
  }
}

/// Botón secundario `Agregar` con transición suave de borde y superficie.
class _AddSecondaryBtn extends StatefulWidget {
  const _AddSecondaryBtn({required this.onPressed});
  final VoidCallback onPressed;

  @override
  State<_AddSecondaryBtn> createState() => _AddSecondaryBtnState();
}

class _AddSecondaryBtnState extends State<_AddSecondaryBtn> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.onPressed,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 120),
          height: 34,
          padding: const EdgeInsets.symmetric(horizontal: 12),
          decoration: BoxDecoration(
            color: _hovered ? Obsidian.elevatedHover : Obsidian.elevated,
            borderRadius: BorderRadius.circular(8),
            border: Border.all(
              color: _hovered ? Obsidian.borderStrong : Obsidian.borderSoft,
            ),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(
                LucideIcons.plus,
                size: 14,
                color: _hovered ? Obsidian.textStrong : Obsidian.textSoft,
              ),
              const SizedBox(width: 5),
              Text(
                'Agregar',
                style: Obsidian.ui(
                  size: 12.5,
                  weight: FontWeight.w500,
                  color: _hovered ? Obsidian.textStrong : Obsidian.text,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Botón compacto de icono sin padding excesivo de Material, con hover sutil.
class _CompactIconBtn extends StatefulWidget {
  const _CompactIconBtn({
    required this.icon,
    required this.tooltip,
    this.onTap,
    this.size = 14,
    this.dimension = 24,
    this.color = Obsidian.textMuted,
    this.hoverColor = Obsidian.textStrong,
  });

  final IconData icon;
  final String tooltip;
  final VoidCallback? onTap;
  final double size;
  final double dimension;
  final Color color;
  final Color hoverColor;

  @override
  State<_CompactIconBtn> createState() => _CompactIconBtnState();
}

class _CompactIconBtnState extends State<_CompactIconBtn> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: widget.tooltip,
      child: MouseRegion(
        cursor: widget.onTap != null ? SystemMouseCursors.click : SystemMouseCursors.basic,
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: widget.onTap,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 110),
            width: widget.dimension,
            height: widget.dimension,
            alignment: Alignment.center,
            decoration: BoxDecoration(
              color: _hovered ? Obsidian.elevated : const Color(0x00000000),
              borderRadius: BorderRadius.circular(6),
            ),
            child: Icon(
              widget.icon,
              size: widget.size,
              color: _hovered ? widget.hoverColor : widget.color,
            ),
          ),
        ),
      ),
    );
  }
}

class _FilterChipBtn extends StatefulWidget {
  const _FilterChipBtn({required this.label, required this.active, required this.onTap});
  final String label;
  final bool active;
  final VoidCallback onTap;

  @override
  State<_FilterChipBtn> createState() => _FilterChipBtnState();
}

class _FilterChipBtnState extends State<_FilterChipBtn> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 120),
          padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 5),
          decoration: BoxDecoration(
            color: widget.active
                ? Obsidian.elevated
                : (_hovered ? Obsidian.a(Obsidian.elevated, 0.45) : const Color(0x00000000)),
            borderRadius: BorderRadius.circular(6),
            border: Border.all(
              color: widget.active ? Obsidian.borderSoft : const Color(0x00000000),
            ),
          ),
          child: Text(
            widget.label,
            style: Obsidian.ui(
              size: 12,
              weight: widget.active ? FontWeight.w600 : FontWeight.w500,
              color: widget.active
                  ? Obsidian.textStrong
                  : (_hovered ? Obsidian.text : Obsidian.textMuted),
            ),
          ),
        ),
      ),
    );
  }
}

class _ViewToggleBtn extends StatefulWidget {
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
  State<_ViewToggleBtn> createState() => _ViewToggleBtnState();
}

class _ViewToggleBtnState extends State<_ViewToggleBtn> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: widget.tooltip,
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: GestureDetector(
          onTap: widget.onTap,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 120),
            padding: const EdgeInsets.all(6),
            decoration: BoxDecoration(
              color: widget.active
                  ? Obsidian.elevated
                  : (_hovered ? Obsidian.a(Obsidian.elevated, 0.45) : const Color(0x00000000)),
              borderRadius: BorderRadius.circular(6),
            ),
            child: Icon(
              widget.icon,
              size: 14,
              color: widget.active
                  ? Obsidian.textStrong
                  : (_hovered ? Obsidian.text : Obsidian.textDim),
            ),
          ),
        ),
      ),
    );
  }
}

/// Tarjeta de equipo en cuadrícula con highlight superior, borde Cobalt en hover y pie compacto.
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
  bool _menuHovered = false;

  @override
  Widget build(BuildContext context) {
    final palette = paletteFor(widget.host.colorIdx);

    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 140),
        curve: Curves.easeOut,
        decoration: BoxDecoration(
          color: Obsidian.card,
          borderRadius: BorderRadius.circular(12),
          border: Border.all(
            color: _hovered ? Obsidian.cobalt : Obsidian.border,
          ),
          boxShadow: _hovered
              ? [
                  BoxShadow(
                    color: Obsidian.a(Obsidian.cobalt, 0.16),
                    blurRadius: 16,
                    offset: const Offset(0, 6),
                  ),
                  ...Obsidian.shadowCard,
                ]
              : Obsidian.shadowCard,
        ),
        clipBehavior: Clip.antiAlias,
        child: CustomPaint(
          foregroundPainter: _TopRimHairlinePainter(
            radius: 12,
            color: _hovered ? Obsidian.a(Obsidian.cobaltLight, 0.24) : Obsidian.surfaceRim,
          ),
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
                            child: CustomPaint(
                              painter: _SubtleGridPatternPainter(accentColor: palette.swatch),
                              child: Center(
                                child: Column(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    Container(
                                      width: 36,
                                      height: 36,
                                      decoration: BoxDecoration(
                                        color: Obsidian.a(Obsidian.canvas, 0.36),
                                        borderRadius: BorderRadius.circular(9),
                                        border: Border.all(
                                          color: Obsidian.a(Obsidian.textStrong, 0.10),
                                        ),
                                      ),
                                      child: Icon(
                                        LucideIcons.monitor,
                                        size: 17,
                                        color: Obsidian.a(Obsidian.textStrong, 0.56),
                                      ),
                                    ),
                                    const SizedBox(height: 7),
                                    Text(
                                      widget.host.displayAddress,
                                      style: Obsidian.mono(
                                        size: 11,
                                        weight: FontWeight.w500,
                                        color: Obsidian.a(Obsidian.textStrong, 0.45),
                                        letterSpacing: 1.0,
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                            ),
                          ),

                        // Scrim inferior suave hacia Obsidian.card
                        Container(
                          decoration: BoxDecoration(
                            gradient: LinearGradient(
                              begin: Alignment.topCenter,
                              end: Alignment.bottomCenter,
                              colors: [
                                Obsidian.a(const Color(0xFF000000), 0.18),
                                const Color(0x00000000),
                                Obsidian.a(Obsidian.card, 0.65),
                                Obsidian.card,
                              ],
                              stops: const [0.0, 0.48, 0.84, 1.0],
                            ),
                          ),
                        ),

                        // Overlay hover limpio con botón "Conectar"
                        IgnorePointer(
                          ignoring: !_hovered,
                          child: AnimatedOpacity(
                            opacity: _hovered ? 1.0 : 0.0,
                            duration: const Duration(milliseconds: 140),
                            curve: Curves.easeOut,
                            child: Container(
                              color: Obsidian.a(Obsidian.canvas, 0.44),
                              alignment: Alignment.center,
                              child: Container(
                                padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 7),
                                decoration: BoxDecoration(
                                  color: Obsidian.cobalt,
                                  borderRadius: BorderRadius.circular(8),
                                  boxShadow: Obsidian.shadowFloating,
                                ),
                                child: Row(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    const Icon(
                                      LucideIcons.play,
                                      size: 13,
                                      color: Obsidian.textStrong,
                                    ),
                                    const SizedBox(width: 6),
                                    Text(
                                      'Conectar',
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
                          ),
                        ),

                        // Badge de presencia compacto
                        Positioned(
                          top: 9,
                          left: 9,
                          child: Container(
                            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3.5),
                            decoration: BoxDecoration(
                              color: widget.online
                                  ? Obsidian.a(Obsidian.canvas, 0.80)
                                  : Obsidian.a(Obsidian.canvas, 0.62),
                              borderRadius: BorderRadius.circular(999),
                              border: Border.all(
                                color: widget.online
                                    ? Obsidian.a(Obsidian.emerald, 0.36)
                                    : Obsidian.a(Obsidian.textStrong, 0.10),
                              ),
                            ),
                            child: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                ObsidianPulseDot(
                                  color: widget.online ? Obsidian.emerald : Obsidian.textDim,
                                  size: 6,
                                  animate: widget.online,
                                ),
                                const SizedBox(width: 6),
                                Text(
                                  widget.online ? 'En línea' : 'Desconectado',
                                  style: Obsidian.ui(
                                    size: 10.5,
                                    weight: widget.online ? FontWeight.w600 : FontWeight.w500,
                                    color: widget.online
                                        ? Obsidian.emeraldLight
                                        : Obsidian.textMuted,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),

              // Pie compacto de tarjeta (86 px): nombre, favorito, menú ⋮, ID + códec, última conexión
              Expanded(
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(13, 6, 8, 7),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    mainAxisAlignment: MainAxisAlignment.center,
                    children: [
                      Row(
                        children: [
                          Expanded(
                            child: Text(
                              widget.host.name,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: Obsidian.ui(
                                size: 13.5,
                                weight: FontWeight.w600,
                                color: Obsidian.textStrong,
                              ),
                            ),
                          ),
                          const SizedBox(width: 4),
                          _CompactIconBtn(
                            icon: LucideIcons.star,
                            size: 13.5,
                            dimension: 24,
                            color: widget.host.favorite
                                ? const Color(0xFFFBBF24)
                                : Obsidian.textDim,
                            hoverColor: Obsidian.amberLight,
                            tooltip: widget.host.favorite
                                ? 'Quitar de favoritos'
                                : 'Marcar favorito',
                            onTap: widget.onToggleFavorite,
                          ),
                          PopupMenuButton<String>(
                            tooltip: 'Opciones del equipo',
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
                                    const Icon(
                                      LucideIcons.lock,
                                      size: 14,
                                      color: Obsidian.amberLight,
                                    ),
                                    const SizedBox(width: 8),
                                    Text('Conectar con PIN', style: Obsidian.ui(size: 12)),
                                  ],
                                ),
                              ),
                              PopupMenuItem<String>(
                                value: 'edit',
                                child: Row(
                                  children: [
                                    const Icon(
                                      LucideIcons.pencil,
                                      size: 14,
                                      color: Obsidian.cobaltLight,
                                    ),
                                    const SizedBox(width: 8),
                                    Text('Editar', style: Obsidian.ui(size: 12)),
                                  ],
                                ),
                              ),
                              const PopupMenuDivider(height: 8),
                              PopupMenuItem<String>(
                                value: 'delete',
                                child: Row(
                                  children: [
                                    const Icon(
                                      LucideIcons.trash2,
                                      size: 14,
                                      color: Obsidian.dangerLight,
                                    ),
                                    const SizedBox(width: 8),
                                    Text(
                                      'Eliminar',
                                      style: Obsidian.ui(size: 12, color: Obsidian.dangerLight),
                                    ),
                                  ],
                                ),
                              ),
                            ],
                            child: MouseRegion(
                              cursor: SystemMouseCursors.click,
                              onEnter: (_) => setState(() => _menuHovered = true),
                              onExit: (_) => setState(() => _menuHovered = false),
                              child: AnimatedContainer(
                                duration: const Duration(milliseconds: 110),
                                width: 24,
                                height: 24,
                                alignment: Alignment.center,
                                decoration: BoxDecoration(
                                  color: _menuHovered
                                      ? Obsidian.elevated
                                      : const Color(0x00000000),
                                  borderRadius: BorderRadius.circular(6),
                                ),
                                child: Icon(
                                  LucideIcons.ellipsisVertical,
                                  size: 15,
                                  color: _menuHovered
                                      ? Obsidian.textStrong
                                      : Obsidian.textMuted,
                                ),
                              ),
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 2),
                      Row(
                        children: [
                          Flexible(
                            child: Text(
                              widget.host.displayAddress,
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: Obsidian.mono(
                                size: 11.5,
                                color: Obsidian.textCool,
                                height: 1.15,
                              ),
                            ),
                          ),
                          const SizedBox(width: 7),
                          Container(
                            padding: const EdgeInsets.symmetric(horizontal: 5.5, vertical: 1.5),
                            decoration: BoxDecoration(
                              color: Obsidian.a(Obsidian.elevated, 0.85),
                              borderRadius: BorderRadius.circular(4),
                              border: Border.all(color: Obsidian.border),
                            ),
                            child: Text(
                              codecShortLabel(widget.host.codec),
                              style: Obsidian.mono(
                                size: 10,
                                weight: FontWeight.w500,
                                color: Obsidian.textMuted,
                              ),
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 4),
                      Row(
                        children: [
                          const Icon(LucideIcons.clock, size: 11, color: Obsidian.textDim),
                          const SizedBox(width: 5),
                          Expanded(
                            child: Text(
                              formatRelativeTime(widget.host.lastConnected),
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: Obsidian.ui(size: 11, color: Obsidian.textDim),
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
      ),
    );
  }
}

/// Fila de equipo para la vista de lista compacta con hover suave y acciones rápidas.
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
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 120),
        color: _hovered ? Obsidian.a(Obsidian.elevated, 0.52) : const Color(0x00000000),
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
        child: Row(
          children: [
            Expanded(
              flex: 3,
              child: Row(
                children: [
                  _CompactIconBtn(
                    icon: LucideIcons.star,
                    size: 13.5,
                    dimension: 24,
                    color: widget.host.favorite
                        ? const Color(0xFFFBBF24)
                        : Obsidian.textDim,
                    hoverColor: Obsidian.amberLight,
                    tooltip: widget.host.favorite
                        ? 'Quitar de favoritos'
                        : 'Marcar favorito',
                    onTap: widget.onToggleFavorite,
                  ),
                  const SizedBox(width: 6),
                  Container(
                    width: 9,
                    height: 9,
                    decoration: BoxDecoration(color: palette.swatch, shape: BoxShape.circle),
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: Text(
                      widget.host.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Obsidian.ui(
                        size: 13,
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
                  ObsidianPulseDot(
                    color: widget.online ? Obsidian.emerald : Obsidian.textDim,
                    size: 6.5,
                    animate: widget.online,
                  ),
                  const SizedBox(width: 7),
                  Text(
                    widget.online ? 'En línea' : 'Desconectado',
                    style: Obsidian.ui(
                      size: 12,
                      weight: FontWeight.w500,
                      color: widget.online ? Obsidian.emeraldLight : Obsidian.textDim,
                    ),
                  ),
                ],
              ),
            ),
            SizedBox(
              width: 82,
              child: Align(
                alignment: Alignment.centerLeft,
                child: Container(
                  padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                  decoration: BoxDecoration(
                    color: Obsidian.a(Obsidian.elevated, 0.85),
                    borderRadius: BorderRadius.circular(4),
                    border: Border.all(color: Obsidian.border),
                  ),
                  child: Text(
                    codecShortLabel(widget.host.codec),
                    style: Obsidian.mono(
                      size: 10.5,
                      weight: FontWeight.w500,
                      color: Obsidian.textSoft,
                    ),
                  ),
                ),
              ),
            ),
            Expanded(
              flex: 2,
              child: Text(
                formatRelativeTime(widget.host.lastConnected),
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
              ),
            ),
            SizedBox(
              width: 212,
              child: Row(
                mainAxisAlignment: MainAxisAlignment.end,
                children: [
                  _ListConnectBtn(onPressed: widget.onConnect),
                  const SizedBox(width: 6),
                  _CompactIconBtn(
                    icon: LucideIcons.lock,
                    size: 14,
                    dimension: 28,
                    color: Obsidian.textMuted,
                    hoverColor: Obsidian.amberLight,
                    tooltip: 'Conectar con PIN',
                    onTap: widget.onConnectWithPin,
                  ),
                  const SizedBox(width: 2),
                  _CompactIconBtn(
                    icon: LucideIcons.pencil,
                    size: 14,
                    dimension: 28,
                    color: Obsidian.textMuted,
                    hoverColor: Obsidian.cobaltLight,
                    tooltip: 'Editar',
                    onTap: widget.onEdit,
                  ),
                  const SizedBox(width: 2),
                  _CompactIconBtn(
                    icon: LucideIcons.trash2,
                    size: 14,
                    dimension: 28,
                    color: Obsidian.textMuted,
                    hoverColor: Obsidian.dangerLight,
                    tooltip: 'Eliminar',
                    onTap: widget.onDelete,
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

/// Botón compacto `Conectar` en cada fila de la vista de lista.
class _ListConnectBtn extends StatefulWidget {
  const _ListConnectBtn({required this.onPressed});
  final VoidCallback onPressed;

  @override
  State<_ListConnectBtn> createState() => _ListConnectBtnState();
}

class _ListConnectBtnState extends State<_ListConnectBtn> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.onPressed,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 110),
          height: 28,
          padding: const EdgeInsets.symmetric(horizontal: 10),
          decoration: BoxDecoration(
            color: _hovered ? Obsidian.cobaltHover : Obsidian.cobalt,
            borderRadius: BorderRadius.circular(6),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Icon(LucideIcons.play, size: 11.5, color: Obsidian.textStrong),
              const SizedBox(width: 5),
              Text(
                'Conectar',
                style: Obsidian.ui(
                  size: 11.5,
                  weight: FontWeight.w600,
                  color: Obsidian.textStrong,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Pinta el borde luminoso superior sutil (1 px) coherente con `ObsidianSurface`.
class _TopRimHairlinePainter extends CustomPainter {
  const _TopRimHairlinePainter({required this.radius, required this.color});

  final double radius;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 4 || size.height <= 4) return;
    final inset = (radius * 0.45).clamp(2.0, size.width * 0.25);
    final rect = Rect.fromLTWH(inset, 0.5, size.width - inset * 2, 1.0);
    if (rect.width <= 0) return;
    final paint = Paint()
      ..shader = LinearGradient(
        colors: [
          const Color(0x00FFFFFF),
          color,
          color,
          const Color(0x00FFFFFF),
        ],
        stops: const [0.0, 0.14, 0.86, 1.0],
      ).createShader(rect);
    canvas.drawRect(rect, paint);
  }

  @override
  bool shouldRepaint(covariant _TopRimHairlinePainter oldDelegate) =>
      oldDelegate.radius != radius || oldDelegate.color != color;
}

/// Patrón de rejilla arquitectónica discreta para miniaturas sin captura previa.
class _SubtleGridPatternPainter extends CustomPainter {
  const _SubtleGridPatternPainter({required this.accentColor});

  final Color accentColor;

  @override
  void paint(Canvas canvas, Size size) {
    const step = 20.0;
    final linePaint = Paint()
      ..color = const Color(0x0BFFFFFF)
      ..strokeWidth = 0.75;

    for (var x = step; x < size.width; x += step) {
      canvas.drawLine(Offset(x, 0), Offset(x, size.height), linePaint);
    }
    for (var y = step; y < size.height; y += step) {
      canvas.drawLine(Offset(0, y), Offset(size.width, y), linePaint);
    }

    final glowRect = Rect.fromCircle(
      center: Offset(size.width * 0.15, size.height * 0.15),
      radius: size.width * 0.65,
    );
    final glowPaint = Paint()
      ..shader = RadialGradient(
        colors: [
          Obsidian.a(accentColor, 0.12),
          const Color(0x00000000),
        ],
      ).createShader(glowRect);
    canvas.drawRect(Offset.zero & size, glowPaint);
  }

  @override
  bool shouldRepaint(covariant _SubtleGridPatternPainter oldDelegate) =>
      oldDelegate.accentColor != accentColor;
}
