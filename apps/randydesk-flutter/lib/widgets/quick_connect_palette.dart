import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import 'host_modals.dart';
import 'obsidian_primitives.dart';

/// Paleta de conexión rápida (`Ctrl+K`) para filtrar equipos guardados o conectar directo por ID/IP.
class QuickConnectPalette extends StatefulWidget {
  const QuickConnectPalette({
    super.key,
    required this.hosts,
    required this.presence,
    required this.onConnect,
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

  @override
  State<QuickConnectPalette> createState() => _QuickConnectPaletteState();
}

sealed class _PaletteItem {
  const _PaletteItem();
}

class _SavedHostItem extends _PaletteItem {
  const _SavedHostItem({required this.host, required this.online});
  final HostItemDto host;
  final bool online;
}

class _DirectTargetItem extends _PaletteItem {
  const _DirectTargetItem({
    required this.normalizedAddress,
    required this.displayLabel,
    required this.isNineDigitId,
  });
  final String normalizedAddress;
  final String displayLabel;
  final bool isNineDigitId;
}

class _QuickConnectPaletteState extends State<QuickConnectPalette> {
  final TextEditingController _queryCtrl = TextEditingController();
  final ScrollController _scrollCtrl = ScrollController();
  late final FocusNode _searchFocus;
  int _selectedIndex = 0;
  bool _submitted = false;

  static const double _itemExtent = 56.0;

  @override
  void initState() {
    super.initState();
    _searchFocus = FocusNode(onKeyEvent: _handleKeyEvent);
    _queryCtrl.addListener(_onQueryChanged);
  }

  @override
  void dispose() {
    _queryCtrl.removeListener(_onQueryChanged);
    _queryCtrl.dispose();
    _scrollCtrl.dispose();
    _searchFocus.dispose();
    super.dispose();
  }

  void _onQueryChanged() {
    if (!mounted) return;
    setState(() => _selectedIndex = 0);
    if (_scrollCtrl.hasClients) {
      _scrollCtrl.jumpTo(0);
    }
  }

  bool _looksLikeDirectTarget(String raw) {
    final trimmed = raw.trim();
    if (trimmed.isEmpty) return false;
    final digits = trimmed.replaceAll(RegExp(r'\s+'), '');
    if (RegExp(r'^\d{9}$').hasMatch(digits)) return true;
    if (RegExp(r'^\d{1,3}(\.\d{1,3}){3}(:\d{1,5})?$').hasMatch(trimmed)) return true;
    if (RegExp(r'^localhost(:\d{1,5})?$', caseSensitive: false).hasMatch(trimmed)) {
      return true;
    }
    if (!trimmed.contains(' ') &&
        RegExp(r'^[a-zA-Z0-9][a-zA-Z0-9.\-]*\.[a-zA-Z0-9\-]+(:\d{1,5})?$').hasMatch(trimmed)) {
      return true;
    }
    return false;
  }

  List<_PaletteItem> _buildItems() {
    final raw = _queryCtrl.text.trim();
    final qLower = raw.toLowerCase();
    final qCompact = raw.replaceAll(RegExp(r'\s+'), '').toLowerCase();

    final matched = widget.hosts.where((h) {
      if (qLower.isEmpty) return true;
      final nameLower = h.name.toLowerCase();
      final addrLower = h.address.toLowerCase();
      final dispLower = h.displayAddress.toLowerCase();
      final addrCompact = h.address.replaceAll(RegExp(r'\s+'), '').toLowerCase();
      return nameLower.contains(qLower) ||
          addrLower.contains(qLower) ||
          dispLower.contains(qLower) ||
          (qCompact.isNotEmpty && addrCompact.contains(qCompact));
    }).toList();

    matched.sort((a, b) {
      final aOnline = widget.presence[a.address] == true ? 1 : 0;
      final bOnline = widget.presence[b.address] == true ? 1 : 0;
      if (aOnline != bOnline) return bOnline.compareTo(aOnline);
      if (a.favorite != b.favorite) return a.favorite ? -1 : 1;
      if (a.lastConnected != b.lastConnected) {
        return b.lastConnected.compareTo(a.lastConnected);
      }
      return a.name.toLowerCase().compareTo(b.name.toLowerCase());
    });

    final items = <_PaletteItem>[
      for (final h in matched)
        _SavedHostItem(host: h, online: widget.presence[h.address] == true),
    ];

    if (_looksLikeDirectTarget(raw)) {
      final norm = normalizeHostAddress(raw);
      final alreadyListed = matched.any(
        (h) => normalizeHostAddress(h.address).toLowerCase() == norm.toLowerCase(),
      );
      if (!alreadyListed) {
        final digits = raw.replaceAll(RegExp(r'\s+'), '');
        final isId = RegExp(r'^\d{9}$').hasMatch(digits);
        items.add(
          _DirectTargetItem(
            normalizedAddress: norm,
            displayLabel: formatHostAddress(norm),
            isNineDigitId: isId,
          ),
        );
      }
    }

    return items;
  }

  KeyEventResult _handleKeyEvent(FocusNode node, KeyEvent event) {
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }

    if (event.logicalKey == LogicalKeyboardKey.escape) {
      if (event is KeyDownEvent) {
        Navigator.of(context).pop();
      }
      return KeyEventResult.handled;
    }

    final items = _buildItems();
    if (event.logicalKey == LogicalKeyboardKey.arrowDown) {
      if (items.isNotEmpty) {
        setState(() => _selectedIndex = (_selectedIndex + 1) % items.length);
        _ensureSelectedVisible();
      }
      return KeyEventResult.handled;
    }

    if (event.logicalKey == LogicalKeyboardKey.arrowUp) {
      if (items.isNotEmpty) {
        setState(() => _selectedIndex = (_selectedIndex - 1 + items.length) % items.length);
        _ensureSelectedVisible();
      }
      return KeyEventResult.handled;
    }

    if ((event.logicalKey == LogicalKeyboardKey.enter ||
            event.logicalKey == LogicalKeyboardKey.numpadEnter) &&
        event is KeyDownEvent) {
      if (items.isNotEmpty) {
        final safeIdx = _selectedIndex.clamp(0, items.length - 1);
        _activateItem(items[safeIdx]);
      }
      return KeyEventResult.handled;
    }

    return KeyEventResult.ignored;
  }

  void _ensureSelectedVisible() {
    if (!_scrollCtrl.hasClients) return;
    final targetTop = _selectedIndex * _itemExtent;
    final targetBottom = targetTop + _itemExtent;
    final viewport = _scrollCtrl.position.viewportDimension;
    final current = _scrollCtrl.offset;
    if (targetTop < current) {
      _scrollCtrl.animateTo(
        targetTop,
        duration: const Duration(milliseconds: 110),
        curve: Curves.easeOut,
      );
    } else if (targetBottom > current + viewport) {
      _scrollCtrl.animateTo(
        (targetBottom - viewport).clamp(0.0, _scrollCtrl.position.maxScrollExtent),
        duration: const Duration(milliseconds: 110),
        curve: Curves.easeOut,
      );
    }
  }

  void _activateItem(_PaletteItem item) {
    if (_submitted) return;
    _submitted = true;
    Navigator.of(context).pop();
    switch (item) {
      case _SavedHostItem(:final host):
        widget.onConnect(
          address: host.address,
          title: host.name,
          codec: host.codec,
          quality: host.quality,
          fps: host.fps,
        );
      case _DirectTargetItem(:final normalizedAddress, :final displayLabel):
        widget.onConnect(
          address: normalizedAddress,
          title: displayLabel,
          codec: 'H264',
          quality: 72,
          fps: 30,
        );
    }
  }

  @override
  Widget build(BuildContext context) {
    final items = _buildItems();
    final safeIndex = items.isEmpty ? -1 : _selectedIndex.clamp(0, items.length - 1);
    final onlineCount = widget.hosts.where((h) => widget.presence[h.address] == true).length;

    return Dialog(
      backgroundColor: const Color(0x00000000),
      surfaceTintColor: const Color(0x00000000),
      elevation: 0,
      insetPadding: const EdgeInsets.symmetric(horizontal: 24, vertical: 48),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 548, maxHeight: 468),
        child: ObsidianSurface(
          radius: 14,
          color: Obsidian.card,
          borderColor: Obsidian.borderStrong,
          shadows: Obsidian.shadowFloating,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              // Buscador superior autoenfocado
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
                decoration: const BoxDecoration(
                  border: Border(bottom: BorderSide(color: Obsidian.border)),
                ),
                child: Row(
                  children: [
                    const Icon(LucideIcons.search, size: 17, color: Obsidian.cobaltLight),
                    const SizedBox(width: 12),
                    Expanded(
                      child: TextField(
                        controller: _queryCtrl,
                        focusNode: _searchFocus,
                        autofocus: true,
                        style: Obsidian.ui(size: 14, color: Obsidian.textStrong),
                        cursorColor: Obsidian.cobalt,
                        decoration: InputDecoration(
                          isDense: true,
                          border: InputBorder.none,
                          enabledBorder: InputBorder.none,
                          focusedBorder: InputBorder.none,
                          contentPadding: const EdgeInsets.symmetric(vertical: 4),
                          hintText: 'Buscar equipo, ID de 9 dígitos o IP local...',
                          hintStyle: Obsidian.ui(size: 13.5, color: Obsidian.textDim),
                        ),
                        onSubmitted: (_) {
                          if (items.isNotEmpty) {
                            _activateItem(items[safeIndex.clamp(0, items.length - 1)]);
                          }
                        },
                      ),
                    ),
                    if (_queryCtrl.text.isNotEmpty) ...[
                      MouseRegion(
                        cursor: SystemMouseCursors.click,
                        child: GestureDetector(
                          onTap: () {
                            _queryCtrl.clear();
                            _searchFocus.requestFocus();
                          },
                          child: const Padding(
                            padding: EdgeInsets.all(4),
                            child: Icon(LucideIcons.x, size: 14, color: Obsidian.textMuted),
                          ),
                        ),
                      ),
                      const SizedBox(width: 6),
                    ],
                    ObsidianKeycap(
                      label: 'Esc',
                      onTap: () => Navigator.of(context).pop(),
                    ),
                  ],
                ),
              ),

              // Lista de resultados
              Flexible(
                child: items.isEmpty
                    ? _buildEmptyState()
                    : ListView.builder(
                        controller: _scrollCtrl,
                        shrinkWrap: true,
                        padding: const EdgeInsets.symmetric(vertical: 6, horizontal: 6),
                        itemCount: items.length,
                        itemExtent: _itemExtent,
                        itemBuilder: (context, idx) {
                          final item = items[idx];
                          final selected = idx == safeIndex;
                          return _PaletteRow(
                            item: item,
                            selected: selected,
                            onHover: () {
                              if (_selectedIndex != idx) {
                                setState(() => _selectedIndex = idx);
                              }
                            },
                            onTap: () => _activateItem(item),
                          );
                        },
                      ),
              ),

              // Pie con atajos de teclado y contador en línea
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 9),
                decoration: const BoxDecoration(
                  color: Obsidian.titlebar,
                  border: Border(top: BorderSide(color: Obsidian.border)),
                ),
                child: Row(
                  children: [
                    const ObsidianKeycap(label: '↑↓'),
                    const SizedBox(width: 6),
                    Text('Navegar', style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted)),
                    const SizedBox(width: 12),
                    const ObsidianKeycap(label: 'Enter'),
                    const SizedBox(width: 6),
                    Text('Conectar', style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted)),
                    const Spacer(),
                    ObsidianPulseDot(
                      color: onlineCount > 0 ? Obsidian.emerald : Obsidian.textDim,
                      size: 6,
                      animate: onlineCount > 0,
                    ),
                    const SizedBox(width: 6),
                    Text(
                      onlineCount > 0 ? '$onlineCount en línea' : 'Sin equipos en línea',
                      style: Obsidian.ui(
                        size: 11.5,
                        color: onlineCount > 0 ? Obsidian.textSoft : Obsidian.textDim,
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildEmptyState() {
    final hasQuery = _queryCtrl.text.trim().isNotEmpty;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 24, vertical: 34),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Container(
            width: 38,
            height: 38,
            decoration: BoxDecoration(
              color: Obsidian.elevated,
              borderRadius: BorderRadius.circular(10),
              border: Border.all(color: Obsidian.borderSoft),
            ),
            child: const Icon(LucideIcons.monitor, size: 18, color: Obsidian.textMuted),
          ),
          const SizedBox(height: 12),
          Text(
            hasQuery ? 'Sin equipos guardados que coincidan' : 'Aún no tienes equipos guardados',
            style: Obsidian.ui(size: 13.5, weight: FontWeight.w500, color: Obsidian.textSoft),
          ),
          const SizedBox(height: 4),
          Text(
            'Escribe un ID de 9 dígitos (ej. 482 910 374) o una IP local para conectar directo.',
            textAlign: TextAlign.center,
            style: Obsidian.ui(size: 12, color: Obsidian.textDim),
          ),
        ],
      ),
    );
  }
}

class _PaletteRow extends StatelessWidget {
  const _PaletteRow({
    required this.item,
    required this.selected,
    required this.onHover,
    required this.onTap,
  });

  final _PaletteItem item;
  final bool selected;
  final VoidCallback onHover;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => onHover(),
      child: GestureDetector(
        onTap: onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 100),
          margin: const EdgeInsets.symmetric(vertical: 2),
          padding: const EdgeInsets.symmetric(horizontal: 12),
          decoration: BoxDecoration(
            color: selected ? Obsidian.elevated : const Color(0x00000000),
            borderRadius: BorderRadius.circular(9),
            border: Border.all(
              color: selected ? Obsidian.a(Obsidian.cobalt, 0.45) : const Color(0x00000000),
            ),
          ),
          child: switch (item) {
            _SavedHostItem(:final host, :final online) => _buildHostRow(host, online),
            _DirectTargetItem(:final displayLabel, :final isNineDigitId) =>
              _buildDirectRow(displayLabel, isNineDigitId),
          },
        ),
      ),
    );
  }

  Widget _buildHostRow(HostItemDto host, bool online) {
    final palette = paletteFor(host.colorIdx);
    final addr = host.displayAddress.isNotEmpty
        ? host.displayAddress
        : formatHostAddress(host.address);

    return Row(
      children: [
        Container(
          width: 30,
          height: 30,
          decoration: BoxDecoration(
            color: Obsidian.a(palette.swatch, 0.16),
            borderRadius: BorderRadius.circular(8),
            border: Border.all(color: Obsidian.a(palette.swatch, 0.35)),
          ),
          child: Icon(LucideIcons.monitor, size: 14, color: palette.swatch),
        ),
        const SizedBox(width: 11),
        Expanded(
          child: Column(
            mainAxisAlignment: MainAxisAlignment.center,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  Flexible(
                    child: Text(
                      host.name,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Obsidian.ui(
                        size: 13,
                        weight: FontWeight.w500,
                        color: selected ? Obsidian.textStrong : Obsidian.text,
                      ),
                    ),
                  ),
                  if (host.favorite) ...[
                    const SizedBox(width: 6),
                    const Icon(LucideIcons.star, size: 12, color: Obsidian.amber),
                  ],
                ],
              ),
              const SizedBox(height: 2),
              Row(
                children: [
                  Text(
                    addr,
                    style: Obsidian.mono(size: 11.5, color: Obsidian.textMuted),
                  ),
                  const SizedBox(width: 8),
                  Text(
                    codecShortLabel(host.codec),
                    style: Obsidian.mono(size: 10.5, color: Obsidian.textDim),
                  ),
                ],
              ),
            ],
          ),
        ),
        const SizedBox(width: 8),
        ObsidianPulseDot(
          color: online ? Obsidian.emerald : Obsidian.textDim,
          size: 7,
          animate: online,
        ),
        const SizedBox(width: 8),
        Text(
          online ? 'En línea' : 'Sin conexión',
          style: Obsidian.ui(
            size: 11,
            weight: FontWeight.w500,
            color: online ? Obsidian.emeraldLight : Obsidian.textDim,
          ),
        ),
        if (selected) ...[
          const SizedBox(width: 10),
          const ObsidianKeycap(label: 'Enter'),
        ],
      ],
    );
  }

  Widget _buildDirectRow(String displayLabel, bool isNineDigitId) {
    return Row(
      children: [
        Container(
          width: 30,
          height: 30,
          decoration: BoxDecoration(
            color: Obsidian.a(Obsidian.cobalt, 0.18),
            borderRadius: BorderRadius.circular(8),
            border: Border.all(color: Obsidian.a(Obsidian.cobalt, 0.40)),
          ),
          child: const Icon(LucideIcons.zap, size: 14, color: Obsidian.cobaltLight),
        ),
        const SizedBox(width: 11),
        Expanded(
          child: Column(
            mainAxisAlignment: MainAxisAlignment.center,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                'Conectar directamente',
                style: Obsidian.ui(
                  size: 13,
                  weight: FontWeight.w600,
                  color: Obsidian.textStrong,
                ),
              ),
              const SizedBox(height: 2),
              Text(
                isNineDigitId ? 'ID $displayLabel · H.264' : '$displayLabel · Conexión directa',
                style: Obsidian.mono(size: 11.5, color: Obsidian.cobaltLight),
              ),
            ],
          ),
        ),
        if (selected) const ObsidianKeycap(label: 'Enter'),
      ],
    );
  }
}
