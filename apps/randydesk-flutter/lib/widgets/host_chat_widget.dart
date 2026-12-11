import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import 'host_modals.dart';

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
      return Positioned(
        right: 16,
        bottom: 16,
        child: Tooltip(
          message: 'Abrir chat con soporte',
          child: MouseRegion(
            cursor: SystemMouseCursors.click,
            child: GestureDetector(
              onTap: () => widget.onToggleOpen(true),
              child: Container(
                height: 40,
                padding: const EdgeInsets.symmetric(horizontal: 14),
                decoration: BoxDecoration(
                  color: Obsidian.a(Obsidian.glass, 0.96),
                  borderRadius: BorderRadius.circular(999),
                  border: Border.all(color: Obsidian.borderStrong),
                  boxShadow: Obsidian.shadowGlass,
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Stack(
                      clipBehavior: Clip.none,
                      children: [
                        const Icon(LucideIcons.messageSquare, size: 16, color: Obsidian.cobaltLight),
                        if (widget.activeClients > 0)
                          Positioned(
                            top: -2,
                            right: -2,
                            child: Container(
                              width: 8,
                              height: 8,
                              decoration: const BoxDecoration(
                                color: Obsidian.emerald,
                                shape: BoxShape.circle,
                              ),
                            ),
                          ),
                      ],
                    ),
                    const SizedBox(width: 8),
                    Text(
                      'Chat con soporte (${widget.messages.length})',
                      style: Obsidian.ui(size: 12.5, weight: FontWeight.w500, color: Obsidian.text),
                    ),
                    if (widget.unreadCount > 0) ...[
                      const SizedBox(width: 8),
                      Container(
                        constraints: const BoxConstraints(minWidth: 18, minHeight: 18),
                        padding: const EdgeInsets.symmetric(horizontal: 5),
                        decoration: BoxDecoration(
                          color: Obsidian.danger,
                          borderRadius: BorderRadius.circular(999),
                        ),
                        alignment: Alignment.center,
                        child: Text(
                          widget.unreadCount > 99 ? '99+' : '${widget.unreadCount}',
                          style: Obsidian.mono(
                            size: 10,
                            weight: FontWeight.w700,
                            color: Obsidian.textStrong,
                          ),
                        ),
                      ),
                    ],
                  ],
                ),
              ),
            ),
          ),
        ),
      );
    }

    final maxH = (MediaQuery.sizeOf(context).height - 72).clamp(240.0, 430.0);
    return Positioned(
      right: 16,
      bottom: 16,
      child: Container(
        width: 340,
        height: maxH,
        decoration: BoxDecoration(
          color: Obsidian.a(Obsidian.glass, 0.96),
          borderRadius: BorderRadius.circular(16),
          border: Border.all(color: Obsidian.borderStrong),
          boxShadow: Obsidian.shadowGlass,
        ),
        clipBehavior: Clip.antiAlias,
        child: Column(
          children: [
            // Cabecera
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
              decoration: const BoxDecoration(
                border: Border(bottom: BorderSide(color: Obsidian.border)),
              ),
              child: Row(
                children: [
                  Container(
                    width: 28,
                    height: 28,
                    decoration: BoxDecoration(
                      color: Obsidian.a(Obsidian.cobalt, 0.15),
                      borderRadius: BorderRadius.circular(8),
                      border: Border.all(color: Obsidian.a(Obsidian.cobalt, 0.30)),
                    ),
                    child: const Icon(LucideIcons.messageSquare, size: 14, color: Obsidian.cobaltLight),
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          'Chat con soporte',
                          style: Obsidian.ui(size: 13, weight: FontWeight.w600, color: Obsidian.textStrong),
                        ),
                        Row(
                          children: [
                            Container(
                              width: 6,
                              height: 6,
                              decoration: BoxDecoration(
                                color: widget.activeClients > 0 ? Obsidian.emerald : Obsidian.textDim,
                                shape: BoxShape.circle,
                              ),
                            ),
                            const SizedBox(width: 6),
                            Text(
                              widget.activeClients > 0 ? 'Técnico en línea' : 'Historial de mensajes',
                              style: Obsidian.ui(
                                size: 10.5,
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
                      onPressed: (_clearing || widget.messages.isEmpty) ? null : _clear,
                      icon: const Icon(LucideIcons.trash2, size: 14, color: Obsidian.textMuted),
                      padding: EdgeInsets.zero,
                      constraints: const BoxConstraints.tightFor(width: 28, height: 28),
                    ),
                  ),
                  Tooltip(
                    message: 'Minimizar chat',
                    child: IconButton(
                      onPressed: () => widget.onToggleOpen(false),
                      icon: const Icon(LucideIcons.minus, size: 16, color: Obsidian.textMuted),
                      padding: EdgeInsets.zero,
                      constraints: const BoxConstraints.tightFor(width: 28, height: 28),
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
                        padding: const EdgeInsets.all(20),
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Text(
                              'Sin mensajes activos',
                              style: Obsidian.ui(size: 12.5, weight: FontWeight.w500, color: Obsidian.textSoft),
                            ),
                            const SizedBox(height: 6),
                            Text(
                              'Los mensajes del técnico aparecerán aquí automáticamente.',
                              textAlign: TextAlign.center,
                              style: Obsidian.ui(size: 11.5, height: 1.4, color: Obsidian.textMuted),
                            ),
                          ],
                        ),
                      ),
                    )
                  : ListView.builder(
                      controller: _scrollCtrl,
                      padding: const EdgeInsets.all(12),
                      itemCount: widget.messages.length,
                      itemBuilder: (_, idx) {
                        final msg = widget.messages[idx];
                        final isSelf = !msg.fromRemote;
                        final timeStr = _formatChatTime(msg.timestampUnix);
                        return Padding(
                          padding: const EdgeInsets.only(bottom: 10),
                          child: Column(
                            crossAxisAlignment:
                                isSelf ? CrossAxisAlignment.end : CrossAxisAlignment.start,
                            children: [
                              Padding(
                                padding: const EdgeInsets.symmetric(horizontal: 4),
                                child: Row(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    Text(
                                      isSelf
                                          ? 'Tú'
                                          : (msg.sender.trim().isNotEmpty ? msg.sender : 'Soporte'),
                                      style: Obsidian.ui(
                                        size: 10,
                                        weight: FontWeight.w500,
                                        color: Obsidian.textCool,
                                      ),
                                    ),
                                    if (timeStr.isNotEmpty) ...[
                                      const SizedBox(width: 6),
                                      Text(timeStr, style: Obsidian.mono(size: 10, color: Obsidian.textMuted)),
                                    ],
                                  ],
                                ),
                              ),
                              const SizedBox(height: 3),
                              ConstrainedBox(
                                constraints: const BoxConstraints(maxWidth: 270),
                                child: Container(
                                  padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                                  decoration: BoxDecoration(
                                    color: isSelf
                                        ? const Color(0xFF2563EB)
                                        : const Color(0xFF1A202E),
                                    borderRadius: BorderRadius.only(
                                      topLeft: const Radius.circular(14),
                                      topRight: const Radius.circular(14),
                                      bottomLeft: Radius.circular(isSelf ? 14 : 4),
                                      bottomRight: Radius.circular(isSelf ? 4 : 14),
                                    ),
                                    border: isSelf
                                        ? null
                                        : Border.all(color: const Color(0xFF263044)),
                                  ),
                                  child: SelectableText(
                                    msg.text,
                                    style: Obsidian.ui(
                                      size: 12.5,
                                      height: 1.35,
                                      color: isSelf ? Obsidian.textStrong : Obsidian.text,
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
              decoration: const BoxDecoration(
                border: Border(top: BorderSide(color: Obsidian.border)),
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
                        contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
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
                          cursor: canSend ? SystemMouseCursors.click : SystemMouseCursors.basic,
                          child: GestureDetector(
                            onTap: canSend ? _submit : null,
                            child: Container(
                              width: 36,
                              height: 36,
                              decoration: BoxDecoration(
                                color: canSend
                                    ? const Color(0xFF2563EB)
                                    : Obsidian.a(const Color(0xFF2563EB), 0.35),
                                borderRadius: BorderRadius.circular(10),
                              ),
                              alignment: Alignment.center,
                              child: const Icon(LucideIcons.send, size: 15, color: Obsidian.textStrong),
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
      ),
    );
  }
}
