import 'dart:math' as math;
import 'dart:ui' show ImageFilter;

import 'package:intl/intl.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';

const List<String> _kQuickTechnicianChips = <String>[
  'Hola, estoy revisando tu equipo',
  '¿Puedes aceptar el aviso en pantalla?',
  'Listo, ya quedó solucionado',
];

String _formatChatTime(int timestampUnix) {
  if (timestampUnix <= 0) return '';
  final ms = timestampUnix > 1000000000000 ? timestampUnix : timestampUnix * 1000;
  return DateFormat('HH:mm').format(DateTime.fromMillisecondsSinceEpoch(ms));
}

/// Panel lateral Obsidian Glass (`340 px`) de chat técnico en vivo con el equipo remoto.
class SessionChatPanel extends StatefulWidget {
  const SessionChatPanel({
    super.key,
    required this.hostTitle,
    required this.status,
    required this.peerSupportsChat,
    required this.messages,
    required this.sending,
    required this.onSend,
    required this.onClose,
  });

  final String hostTitle;
  final String status;
  final bool peerSupportsChat;
  final List<SessionChatMessageDto> messages;
  final bool sending;
  final Future<void> Function(String text) onSend;
  final VoidCallback onClose;

  @override
  State<SessionChatPanel> createState() => _SessionChatPanelState();
}

class _SessionChatPanelState extends State<SessionChatPanel> {
  final TextEditingController _draftCtrl = TextEditingController();
  final FocusNode _inputFocusNode = FocusNode(debugLabel: 'SessionChatInput');
  final ScrollController _scrollCtrl = ScrollController();

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _inputFocusNode.requestFocus();
      _scrollToBottom(jump: true);
    });
  }

  @override
  void didUpdateWidget(covariant SessionChatPanel oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.messages.length != oldWidget.messages.length) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _scrollToBottom());
    }
  }

  @override
  void dispose() {
    _draftCtrl.dispose();
    _inputFocusNode.dispose();
    _scrollCtrl.dispose();
    super.dispose();
  }

  void _scrollToBottom({bool jump = false}) {
    if (!mounted || !_scrollCtrl.hasClients) return;
    final target = _scrollCtrl.position.maxScrollExtent;
    if (jump) {
      _scrollCtrl.jumpTo(target);
    } else {
      _scrollCtrl.animateTo(
        target,
        duration: const Duration(milliseconds: 180),
        curve: Curves.easeOut,
      );
    }
  }

  Future<void> _submit(String rawText, {bool clearDraft = false}) async {
    final clean = rawText.trim();
    if (clean.isEmpty || widget.sending) return;
    if (clearDraft) _draftCtrl.clear();
    await widget.onSend(clean);
    if (mounted) {
      _inputFocusNode.requestFocus();
    }
  }

  @override
  Widget build(BuildContext context) {
    final width = math.min(340.0, MediaQuery.sizeOf(context).width * 0.90);
    final isConnected = widget.status == 'connected';
    final unsupported = isConnected && !widget.peerSupportsChat;
    final disabled = !isConnected || unsupported || widget.sending;

    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () {},
      child: FocusScope(
        child: SizedBox(
          width: width,
          child: ClipRRect(
            borderRadius: BorderRadius.circular(16),
            child: BackdropFilter(
              filter: ImageFilter.blur(sigmaX: 16, sigmaY: 16),
              child: Container(
                decoration: BoxDecoration(
                  color: Obsidian.a(Obsidian.glass, 0.95),
                  borderRadius: BorderRadius.circular(16),
                  border: Border.all(color: Obsidian.borderStrong),
                  boxShadow: Obsidian.shadowGlass,
                ),
                child: Column(
                  children: [
                    _buildHeader(isConnected, unsupported),
                    if (unsupported) _buildUnsupportedBanner(),
                    Expanded(child: _buildMessages(unsupported)),
                    _buildChips(disabled),
                    _buildInput(disabled, unsupported),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildHeader(bool isConnected, bool unsupported) {
    final Color badgeBg;
    final Color badgeBorder;
    final Color badgeText;
    final Color? dotColor;
    final String statusLabel;

    if (unsupported) {
      badgeBg = Obsidian.a(Obsidian.amber, 0.15);
      badgeBorder = Obsidian.a(Obsidian.amber, 0.35);
      badgeText = Obsidian.amberLight;
      dotColor = null;
      statusLabel = 'Requiere v1.0.17+ en remoto';
    } else if (isConnected) {
      badgeBg = Obsidian.a(Obsidian.emerald, 0.15);
      badgeBorder = Obsidian.a(Obsidian.emerald, 0.30);
      badgeText = Obsidian.emeraldLight;
      dotColor = Obsidian.emerald;
      statusLabel = 'En vivo';
    } else {
      badgeBg = Obsidian.elevated;
      badgeBorder = Obsidian.borderStrong;
      badgeText = Obsidian.textCool;
      dotColor = widget.status == 'disconnected' ? Obsidian.danger : Obsidian.amber;
      statusLabel = widget.status == 'disconnected' ? 'Desconectado' : 'Conectando...';
    }

    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
      decoration: const BoxDecoration(
        border: Border(bottom: BorderSide(color: Obsidian.border)),
      ),
      child: Row(
        children: [
          Container(
            width: 30,
            height: 30,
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
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(
                  'Chat con remoto',
                  style: Obsidian.ui(size: 13, weight: FontWeight.w600, color: Obsidian.textStrong),
                  overflow: TextOverflow.ellipsis,
                ),
                const SizedBox(height: 3),
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
                  decoration: BoxDecoration(
                    color: badgeBg,
                    borderRadius: BorderRadius.circular(999),
                    border: Border.all(color: badgeBorder),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      if (dotColor != null) ...[
                        Container(
                          width: 6,
                          height: 6,
                          decoration: BoxDecoration(color: dotColor, shape: BoxShape.circle),
                        ),
                        const SizedBox(width: 5),
                      ],
                      Text(
                        statusLabel,
                        style: Obsidian.ui(size: 10, weight: FontWeight.w500, color: badgeText),
                      ),
                    ],
                  ),
                ),
              ],
            ),
          ),
          IconButton(
            onPressed: widget.onClose,
            tooltip: 'Cerrar chat',
            icon: const Icon(LucideIcons.x, size: 16, color: Obsidian.textMuted),
            style: IconButton.styleFrom(
              padding: const EdgeInsets.all(6),
              minimumSize: const Size(28, 28),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildUnsupportedBanner() {
    return Container(
      width: double.infinity,
      margin: const EdgeInsets.fromLTRB(12, 10, 12, 0),
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
      decoration: BoxDecoration(
        color: Obsidian.a(Obsidian.amber, 0.14),
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: Obsidian.a(Obsidian.amber, 0.40)),
      ),
      child: Text(
        'Requiere v1.0.17+ en remoto para activar el chat en vivo.',
        style: Obsidian.ui(size: 11, color: Obsidian.amberLight),
      ),
    );
  }

  Widget _buildMessages(bool unsupported) {
    if (widget.messages.isEmpty) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 22),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Container(
                width: 40,
                height: 40,
                decoration: BoxDecoration(
                  color: const Color(0xFF1A202E),
                  borderRadius: BorderRadius.circular(12),
                  border: Border.all(color: Obsidian.borderSoft),
                ),
                child: const Icon(LucideIcons.messageSquare, size: 16, color: Obsidian.cobaltLight),
              ),
              const SizedBox(height: 10),
              Text(
                'Sin mensajes todavía',
                style: Obsidian.ui(size: 12.5, weight: FontWeight.w500, color: Obsidian.textSoft),
              ),
              const SizedBox(height: 6),
              Text(
                unsupported
                    ? 'Actualiza RandyDesk a v1.0.17+ en el equipo remoto para activar el chat en vivo.'
                    : 'Escribe abajo o elige un mensaje rápido para comunicarte con el cliente.',
                textAlign: TextAlign.center,
                style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted, height: 1.4),
              ),
            ],
          ),
        ),
      );
    }

    return ListView.separated(
      controller: _scrollCtrl,
      padding: const EdgeInsets.all(12),
      itemCount: widget.messages.length,
      separatorBuilder: (_, _) => const SizedBox(height: 10),
      itemBuilder: (context, index) {
        final msg = widget.messages[index];
        final time = _formatChatTime(msg.timestampUnix);
        final sender = msg.fromSelf
            ? 'Tú'
            : (msg.sender.trim().isNotEmpty ? msg.sender.trim() : 'Cliente');

        return Column(
          crossAxisAlignment: msg.fromSelf ? CrossAxisAlignment.end : CrossAxisAlignment.start,
          children: [
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: 4),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Container(
                    padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
                    decoration: BoxDecoration(
                      color: msg.fromSelf
                          ? Obsidian.a(Obsidian.cobalt, 0.16)
                          : Obsidian.elevated,
                      borderRadius: BorderRadius.circular(4),
                    ),
                    child: Text(
                      sender,
                      style: Obsidian.ui(
                        size: 10,
                        weight: FontWeight.w600,
                        color: msg.fromSelf ? Obsidian.cobaltLight : Obsidian.textCool,
                      ),
                    ),
                  ),
                  if (time.isNotEmpty) ...[
                    const SizedBox(width: 6),
                    Text(time, style: Obsidian.mono(size: 10, color: Obsidian.textMuted)),
                  ],
                ],
              ),
            ),
            const SizedBox(height: 4),
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 265),
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                decoration: BoxDecoration(
                  color: msg.fromSelf ? const Color(0xFF2563EB) : const Color(0xFF1A202E),
                  border: msg.fromSelf ? null : Border.all(color: const Color(0xFF263044)),
                  borderRadius: BorderRadius.only(
                    topLeft: const Radius.circular(14),
                    topRight: const Radius.circular(14),
                    bottomLeft: Radius.circular(msg.fromSelf ? 14 : 4),
                    bottomRight: Radius.circular(msg.fromSelf ? 4 : 14),
                  ),
                ),
                child: SelectableText(
                  msg.text,
                  style: Obsidian.ui(
                    size: 12.5,
                    color: msg.fromSelf ? Obsidian.textStrong : Obsidian.text,
                    height: 1.35,
                  ),
                ),
              ),
            ),
          ],
        );
      },
    );
  }

  Widget _buildChips(bool disabled) {
    return Container(
      width: double.infinity,
      padding: const EdgeInsets.fromLTRB(12, 8, 12, 6),
      decoration: const BoxDecoration(
        border: Border(top: BorderSide(color: Obsidian.border)),
      ),
      child: Wrap(
        spacing: 6,
        runSpacing: 6,
        children: [
          for (final chip in _kQuickTechnicianChips)
            InkWell(
              onTap: disabled ? null : () => _submit(chip),
              borderRadius: BorderRadius.circular(8),
              child: Opacity(
                opacity: disabled ? 0.40 : 1.0,
                child: Container(
                  padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 5),
                  decoration: BoxDecoration(
                    color: const Color(0xFF161B26),
                    borderRadius: BorderRadius.circular(8),
                    border: Border.all(color: const Color(0xFF263044)),
                  ),
                  child: Text(
                    chip,
                    style: Obsidian.ui(size: 10.5, color: Obsidian.textSoft),
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }

  Widget _buildInput(bool disabled, bool unsupported) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(10, 6, 10, 10),
      child: Row(
        children: [
          Expanded(
            child: SizedBox(
              height: 36,
              child: ValueListenableBuilder<TextEditingValue>(
                valueListenable: _draftCtrl,
                builder: (context, value, _) {
                  return TextField(
                    controller: _draftCtrl,
                    focusNode: _inputFocusNode,
                    enabled: !disabled,
                    style: Obsidian.ui(size: 12.5, color: Obsidian.textStrong),
                    onSubmitted: (val) => _submit(val, clearDraft: true),
                    decoration: InputDecoration(
                      isDense: true,
                      hintText: unsupported
                          ? 'Requiere v1.0.17+ en remoto...'
                          : 'Escribe un mensaje...',
                      hintStyle: Obsidian.ui(size: 12.5, color: Obsidian.textDim),
                      filled: true,
                      fillColor: Obsidian.canvas,
                      contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
                      enabledBorder: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(10),
                        borderSide: const BorderSide(color: Obsidian.border),
                      ),
                      disabledBorder: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(10),
                        borderSide: const BorderSide(color: Obsidian.border),
                      ),
                      focusedBorder: OutlineInputBorder(
                        borderRadius: BorderRadius.circular(10),
                        borderSide: const BorderSide(color: Obsidian.cobalt),
                      ),
                    ),
                  );
                },
              ),
            ),
          ),
          const SizedBox(width: 8),
          ValueListenableBuilder<TextEditingValue>(
            valueListenable: _draftCtrl,
            builder: (context, value, _) {
              final canSend = !disabled && value.text.trim().isNotEmpty;
              return Tooltip(
                message: 'Enviar mensaje',
                child: InkWell(
                  onTap: canSend ? () => _submit(_draftCtrl.text, clearDraft: true) : null,
                  borderRadius: BorderRadius.circular(10),
                  child: Container(
                    width: 36,
                    height: 36,
                    decoration: BoxDecoration(
                      color: canSend ? const Color(0xFF2563EB) : Obsidian.a(Obsidian.cobalt, 0.35),
                      borderRadius: BorderRadius.circular(10),
                    ),
                    child: Icon(
                      LucideIcons.send,
                      size: 15,
                      color: canSend ? Obsidian.textStrong : Obsidian.textMuted,
                    ),
                  ),
                ),
              );
            },
          ),
        ],
      ),
    );
  }
}
