import 'dart:ui' show ImageFilter;

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import 'host_modals.dart';
import 'obsidian_primitives.dart';

/// Widget flotante de chat para el equipo local que recibe soporte (`HostChatWidget.tsx`).
class HostChatWidget extends StatefulWidget {
  const HostChatWidget({
    super.key,
    required this.messages,
    required this.open,
    required this.unreadCount,
    required this.activeClients,
    required this.onToggleOpen,
    required this.onSendReply,
    required this.onClearHistory,
  });

  final List<ChatEntryDto> messages;
  final bool open;
  final int unreadCount;
  final int activeClients;
  final ValueChanged<bool> onToggleOpen;
  final Future<void> Function(String text) onSendReply;
  final Future<void> Function() onClearHistory;

  @override
  State<HostChatWidget> createState() => _HostChatWidgetState();
}

class _HostChatWidgetState extends State<HostChatWidget> {
  final TextEditingController _draftCtrl = TextEditingController();
  final ScrollController _scrollCtrl = ScrollController();
  final FocusNode _inputFocus = FocusNode();
  bool _sending = false;
  bool _clearing = false;
  bool _pillHovered = false;

  @override
  void didUpdateWidget(covariant HostChatWidget oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.open && (!oldWidget.open || widget.messages.length != oldWidget.messages.length)) {
      _scrollToBottom();
    }
    if (widget.open && !oldWidget.open) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) _inputFocus.requestFocus();
      });
    }
  }

  @override
  void dispose() {
    _draftCtrl.dispose();
    _scrollCtrl.dispose();
    _inputFocus.dispose();
    super.dispose();
  }

  void _scrollToBottom() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_scrollCtrl.hasClients) {
        _scrollCtrl.animateTo(
          _scrollCtrl.position.maxScrollExtent,
          duration: const Duration(milliseconds: 180),
          curve: Curves.easeOut,
        );
      }
    });
  }

  Future<void> _submit() async {
    final clean = _draftCtrl.text.trim();
    if (clean.isEmpty || _sending) return;
    setState(() => _sending = true);
    try {
      await widget.onSendReply(clean);
      _draftCtrl.clear();
    } catch (_) {
      // El toast de error ya lo muestra el padre
    } finally {
      if (mounted) {
        setState(() => _sending = false);
        _inputFocus.requestFocus();
      }
    }
  }

  Future<void> _clear() async {
    if (_clearing || widget.messages.isEmpty) return;
    setState(() => _clearing = true);
    try {
      await widget.onClearHistory();
    } finally {
      if (mounted) setState(() => _clearing = false);
    }
  }

  String _formatChatTime(int ts) {
    if (ts <= 0) return '';
    final ms = ts > 1000000000000 ? ts : ts * 1000;
    final dt = DateTime.fromMillisecondsSinceEpoch(ms);
    final hh = dt.hour.toString().padLeft(2, '0');
    final mm = dt.minute.toString().padLeft(2, '0');
    return '$hh:$mm';
  }

  @override
  Widget build(BuildContext context) {
    if (widget.messages.isEmpty && !widget.open) {
      return const SizedBox.shrink();
    }

    if (!widget.open) {
      final hasUnread = widget.unreadCount > 0;
      return Positioned(
        right: 16,
        bottom: 16,
        child: Tooltip(
          message: 'Abrir chat con soporte',
          child: MouseRegion(
            cursor: SystemMouseCursors.click,
            onEnter: (_) => setState(() => _pillHovered = true),
            onExit: (_) => setState(() => _pillHovered = false),
            child: GestureDetector(
              onTap: () => widget.onToggleOpen(true),
              child: DecoratedBox(
                decoration: BoxDecoration(
                  borderRadius: BorderRadius.circular(999),
                  boxShadow: hasUnread
                      ? [
                          ...Obsidian.shadowFloating,
                          const BoxShadow(color: Obsidian.cobaltGlow, blurRadius: 16),
                        ]
                      : Obsidian.shadowFloating,
                ),
                child: ClipRRect(
                  borderRadius: BorderRadius.circular(999),
                  child: BackdropFilter(
                    filter: ImageFilter.blur(sigmaX: 14, sigmaY: 14),
                    child: AnimatedContainer(
                      duration: const Duration(milliseconds: 140),
                      height: 42,
                      decoration: BoxDecoration(
                        color: Obsidian.a(
                          _pillHovered ? Obsidian.elevated : Obsidian.glass,
                          _pillHovered ? 0.94 : 0.88,
                        ),
                        borderRadius: BorderRadius.circular(999),
                        border: Border.all(
                          color: hasUnread
                              ? Obsidian.a(Obsidian.cobalt, 0.55)
                              : (_pillHovered ? Obsidian.borderStrong : Obsidian.borderSoft),
                        ),
                      ),
                      child: Stack(
                        alignment: Alignment.center,
                        children: [
                          const Positioned(
                            top: 0,
                            left: 18,
                            right: 18,
                            height: 1,
                            child: ColoredBox(color: Obsidian.surfaceRim),
                          ),
                          Padding(
                            padding: const EdgeInsets.symmetric(horizontal: 14),
                            child: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                Stack(
                                  clipBehavior: Clip.none,
                                  children: [
                                    Container(
                                      width: 24,
                                      height: 24,
                                      decoration: BoxDecoration(
                                        color: Obsidian.a(Obsidian.cobalt, 0.16),
                                        borderRadius: BorderRadius.circular(999),
                                        border: Border.all(
                                          color: Obsidian.a(Obsidian.cobalt, 0.30),
                                        ),
                                      ),
                                      child: const Icon(
                                        LucideIcons.messageSquare,
                                        size: 13,
                                        color: Obsidian.cobaltLight,
                                      ),
                                    ),
                                    if (widget.activeClients > 0)
                                      const Positioned(
                                        top: -2,
                                        right: -2,
                                        child: ObsidianPulseDot(
                                          color: Obsidian.emerald,
                                          size: 7,
                                          animate: true,
                                        ),
                                      ),
                                  ],
                                ),
                                const SizedBox(width: 9),
                                Text(
                                  'Chat con soporte',
                                  style: Obsidian.ui(
                                    size: 12.5,
                                    weight: FontWeight.w500,
                                    color: Obsidian.textStrong,
                                  ),
                                ),
                                const SizedBox(width: 6),
                                Text(
                                  '${widget.messages.length}',
                                  style: Obsidian.mono(
                                    size: 11,
                                    color: Obsidian.textMuted,
                                  ),
                                ),
                                if (hasUnread) ...[
                                  const SizedBox(width: 8),
                                  Container(
                                    height: 20,
                                    padding: const EdgeInsets.symmetric(horizontal: 7),
                                    decoration: BoxDecoration(
                                      color: Obsidian.a(Obsidian.danger, 0.18),
                                      borderRadius: BorderRadius.circular(999),
                                      border: Border.all(
                                        color: Obsidian.a(Obsidian.danger, 0.48),
                                      ),
                                    ),
                                    child: Row(
                                      mainAxisSize: MainAxisSize.min,
                                      children: [
                                        const ObsidianPulseDot(
                                          color: Obsidian.danger,
                                          size: 6,
                                          animate: true,
                                        ),
                                        const SizedBox(width: 5),
                                        Text(
                                          widget.unreadCount > 99
                                              ? '99+'
                                              : '${widget.unreadCount}',
                                          style: Obsidian.mono(
                                            size: 10.5,
                                            weight: FontWeight.w700,
                                            color: Obsidian.dangerLight,
                                          ),
                                        ),
                                      ],
                                    ),
                                  ),
                                ],
                              ],
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
    }

    final maxH = (MediaQuery.sizeOf(context).height - 72).clamp(240.0, 440.0);
    return Positioned(
      right: 16,
      bottom: 16,
      child: DecoratedBox(
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(16),
          boxShadow: Obsidian.shadowFloating,
        ),
        child: ClipRRect(
          borderRadius: BorderRadius.circular(16),
          child: BackdropFilter(
            filter: ImageFilter.blur(sigmaX: 14, sigmaY: 14),
            child: Container(
              width: 344,
              height: maxH,
              decoration: BoxDecoration(
                color: Obsidian.a(Obsidian.glass, 0.93),
                borderRadius: BorderRadius.circular(16),
                border: Border.all(color: Obsidian.borderSoft),
              ),
              child: Stack(
                children: [
                  const Positioned(
                    top: 0,
                    left: 16,
                    right: 16,
                    height: 1,
                    child: ColoredBox(color: Obsidian.surfaceRim),
                  ),
                  Column(
                    children: [
                      // Cabecera
                      Container(
                        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
                        decoration: BoxDecoration(
                          color: Obsidian.a(Obsidian.titlebar, 0.55),
                          border: const Border(bottom: BorderSide(color: Obsidian.border)),
                        ),
                        child: Row(
                          children: [
                            Container(
                              width: 30,
                              height: 30,
                              decoration: BoxDecoration(
                                color: Obsidian.a(Obsidian.cobalt, 0.16),
                                borderRadius: BorderRadius.circular(9),
                                border: Border.all(color: Obsidian.a(Obsidian.cobalt, 0.32)),
                              ),
                              child: const Icon(
                                LucideIcons.messageSquare,
                                size: 14,
                                color: Obsidian.cobaltLight,
                              ),
                            ),
                            const SizedBox(width: 10),
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Text(
                                    'Chat con soporte',
                                    style: Obsidian.ui(
                                      size: 13,
                                      weight: FontWeight.w600,
                                      color: Obsidian.textStrong,
                                    ),
                                  ),
                                  const SizedBox(height: 2),
                                  Row(
                                    children: [
                                      ObsidianPulseDot(
                                        color: widget.activeClients > 0
                                            ? Obsidian.emerald
                                            : Obsidian.textDim,
                                        size: 6,
                                        animate: widget.activeClients > 0,
                                      ),
                                      const SizedBox(width: 6),
                                      Text(
                                        widget.activeClients > 0
                                            ? 'Técnico en línea'
                                            : 'Historial de mensajes',
                                        style: Obsidian.ui(
                                          size: 10.5,
                                          weight: FontWeight.w500,
                                          color: widget.activeClients > 0
                                              ? Obsidian.emeraldLight
                                              : Obsidian.textMuted,
                                        ),
                                      ),
                                    ],
                                  ),
                                ],
                              ),
                            ),
                            Tooltip(
                              message: 'Limpiar historial',
                              child: IconButton(
                                onPressed:
                                    (_clearing || widget.messages.isEmpty) ? null : _clear,
                                icon: const Icon(
                                  LucideIcons.trash2,
                                  size: 14,
                                  color: Obsidian.textMuted,
                                ),
                                padding: EdgeInsets.zero,
                                constraints: const BoxConstraints.tightFor(width: 28, height: 28),
                                style: IconButton.styleFrom(
                                  hoverColor: Obsidian.a(Obsidian.elevated, 0.8),
                                  shape: RoundedRectangleBorder(
                                    borderRadius: BorderRadius.circular(8),
                                  ),
                                ),
                              ),
                            ),
                            const SizedBox(width: 2),
                            Tooltip(
                              message: 'Minimizar chat',
                              child: IconButton(
                                onPressed: () => widget.onToggleOpen(false),
                                icon: const Icon(
                                  LucideIcons.minus,
                                  size: 15,
                                  color: Obsidian.textMuted,
                                ),
                                padding: EdgeInsets.zero,
                                constraints: const BoxConstraints.tightFor(width: 28, height: 28),
                                style: IconButton.styleFrom(
                                  hoverColor: Obsidian.a(Obsidian.elevated, 0.8),
                                  shape: RoundedRectangleBorder(
                                    borderRadius: BorderRadius.circular(8),
                                  ),
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),

                      // Mensajes
                      Expanded(
                        child: widget.messages.isEmpty
                            ? Center(
                                child: Padding(
                                  padding: const EdgeInsets.all(22),
                                  child: Column(
                                    mainAxisSize: MainAxisSize.min,
                                    children: [
                                      Container(
                                        width: 40,
                                        height: 40,
                                        decoration: BoxDecoration(
                                          color: Obsidian.a(Obsidian.elevated, 0.85),
                                          borderRadius: BorderRadius.circular(12),
                                          border: Border.all(color: Obsidian.borderSoft),
                                        ),
                                        child: const Icon(
                                          LucideIcons.messageSquare,
                                          size: 16,
                                          color: Obsidian.cobaltLight,
                                        ),
                                      ),
                                      const SizedBox(height: 10),
                                      Text(
                                        'Sin mensajes activos',
                                        style: Obsidian.ui(
                                          size: 12.5,
                                          weight: FontWeight.w600,
                                          color: Obsidian.textSoft,
                                        ),
                                      ),
                                      const SizedBox(height: 6),
                                      Text(
                                        'Los mensajes del técnico aparecerán aquí automáticamente.',
                                        textAlign: TextAlign.center,
                                        style: Obsidian.ui(
                                          size: 11.5,
                                          height: 1.45,
                                          color: Obsidian.textMuted,
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                              )
                            : ListView.builder(
                                controller: _scrollCtrl,
                                padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 14),
                                itemCount: widget.messages.length,
                                itemBuilder: (_, idx) {
                                  final msg = widget.messages[idx];
                                  final isSelf = !msg.fromRemote;
                                  final timeStr = _formatChatTime(msg.timestampUnix);
                                  return Padding(
                                    padding: const EdgeInsets.only(bottom: 12),
                                    child: Column(
                                      crossAxisAlignment: isSelf
                                          ? CrossAxisAlignment.end
                                          : CrossAxisAlignment.start,
                                      children: [
                                        Padding(
                                          padding: const EdgeInsets.symmetric(horizontal: 4),
                                          child: Row(
                                            mainAxisSize: MainAxisSize.min,
                                            children: [
                                              Text(
                                                isSelf
                                                    ? 'Tú'
                                                    : (msg.sender.trim().isNotEmpty
                                                        ? msg.sender
                                                        : 'Soporte'),
                                                style: Obsidian.ui(
                                                  size: 10.5,
                                                  weight: FontWeight.w600,
                                                  color: isSelf
                                                      ? Obsidian.cobaltLight
                                                      : Obsidian.textCool,
                                                ),
                                              ),
                                              if (timeStr.isNotEmpty) ...[
                                                const SizedBox(width: 6),
                                                Text(
                                                  timeStr,
                                                  style: Obsidian.mono(
                                                    size: 10,
                                                    color: Obsidian.textDim,
                                                  ),
                                                ),
                                              ],
                                            ],
                                          ),
                                        ),
                                        const SizedBox(height: 4),
                                        ConstrainedBox(
                                          constraints: const BoxConstraints(maxWidth: 272),
                                          child: Container(
                                            padding: const EdgeInsets.symmetric(
                                              horizontal: 12,
                                              vertical: 9,
                                            ),
                                            decoration: BoxDecoration(
                                              color: isSelf
                                                  ? Obsidian.cobalt
                                                  : Obsidian.elevated,
                                              borderRadius: BorderRadius.only(
                                                topLeft: const Radius.circular(14),
                                                topRight: const Radius.circular(14),
                                                bottomLeft: Radius.circular(isSelf ? 14 : 5),
                                                bottomRight: Radius.circular(isSelf ? 5 : 14),
                                              ),
                                              border: Border.all(
                                                color: isSelf
                                                    ? Obsidian.a(Obsidian.cobaltLight, 0.28)
                                                    : Obsidian.borderSoft,
                                              ),
                                            ),
                                            child: SelectableText(
                                              msg.text,
                                              style: Obsidian.ui(
                                                size: 12.5,
                                                height: 1.4,
                                                color: isSelf
                                                    ? Obsidian.textStrong
                                                    : Obsidian.text,
                                              ),
                                            ),
                                          ),
                                        ),
                                      ],
                                    ),
                                  );
                                },
                              ),
                      ),

                      // Caja de respuesta
                      Container(
                        padding: const EdgeInsets.all(10),
                        decoration: BoxDecoration(
                          color: Obsidian.a(Obsidian.titlebar, 0.55),
                          border: const Border(top: BorderSide(color: Obsidian.border)),
                        ),
                        child: Row(
                          children: [
                            Expanded(
                              child: TextField(
                                controller: _draftCtrl,
                                focusNode: _inputFocus,
                                enabled: !_sending,
                                style: Obsidian.ui(size: 12.5, color: Obsidian.textStrong),
                                decoration: obsidianInputDecoration(
                                  hint: 'Responder a soporte...',
                                  contentPadding: const EdgeInsets.symmetric(
                                    horizontal: 12,
                                    vertical: 9,
                                  ),
                                ),
                                onSubmitted: (_) => _submit(),
                              ),
                            ),
                            const SizedBox(width: 8),
                            Tooltip(
                              message: 'Enviar respuesta',
                              child: ValueListenableBuilder<TextEditingValue>(
                                valueListenable: _draftCtrl,
                                builder: (_, val, _) {
                                  final canSend = !_sending && val.text.trim().isNotEmpty;
                                  return MouseRegion(
                                    cursor: canSend
                                        ? SystemMouseCursors.click
                                        : SystemMouseCursors.basic,
                                    child: GestureDetector(
                                      onTap: canSend ? _submit : null,
                                      child: AnimatedContainer(
                                        duration: const Duration(milliseconds: 120),
                                        width: 36,
                                        height: 36,
                                        decoration: BoxDecoration(
                                          color: canSend
                                              ? Obsidian.cobalt
                                              : Obsidian.a(Obsidian.cobalt, 0.28),
                                          borderRadius: BorderRadius.circular(10),
                                          border: Border.all(
                                            color: canSend
                                                ? Obsidian.a(Obsidian.cobaltLight, 0.35)
                                                : Obsidian.a(Obsidian.cobalt, 0.20),
                                          ),
                                          boxShadow: canSend
                                              ? const [
                                                  BoxShadow(
                                                    color: Obsidian.cobaltGlow,
                                                    blurRadius: 10,
                                                  ),
                                                ]
                                              : null,
                                        ),
                                        alignment: Alignment.center,
                                        child: Icon(
                                          LucideIcons.send,
                                          size: 15,
                                          color: canSend
                                              ? Obsidian.textStrong
                                              : Obsidian.textMuted,
                                        ),
                                      ),
                                    ),
                                  );
                                },
                              ),
                            ),
                          ],
                        ),
                      ),
                    ],
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
