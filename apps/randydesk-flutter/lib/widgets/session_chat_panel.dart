import 'dart:math' as math;
import 'dart:ui' show ImageFilter;

import 'package:intl/intl.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import 'obsidian_primitives.dart';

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
                  decoration: BoxDecoration(
                    color: Obsidian.a(Obsidian.glass, 0.92),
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
                          _buildHeader(isConnected, unsupported),
                          if (unsupported) _buildUnsupportedBanner(),
                          Expanded(child: _buildMessages(unsupported)),
                          _buildChips(disabled),
                          _buildInput(disabled, unsupported),
                        ],
                      ),
                    ],
                  ),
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
    final bool dotAnimate;
    final String statusLabel;

    if (unsupported) {
      badgeBg = Obsidian.a(Obsidian.amber, 0.14);
      badgeBorder = Obsidian.a(Obsidian.amber, 0.34);
      badgeText = Obsidian.amberLight;
      dotColor = null;
      dotAnimate = false;
      statusLabel = 'Requiere v1.0.17+ en remoto';
    } else if (isConnected) {
      badgeBg = Obsidian.a(Obsidian.emerald, 0.14);
      badgeBorder = Obsidian.a(Obsidian.emerald, 0.30);
      badgeText = Obsidian.emeraldLight;
      dotColor = Obsidian.emerald;
      dotAnimate = true;
      statusLabel = 'En vivo';
    } else {
      badgeBg = Obsidian.elevated;
      badgeBorder = Obsidian.borderSoft;
      badgeText = Obsidian.textCool;
      dotColor = widget.status == 'disconnected' ? Obsidian.danger : Obsidian.amber;
      dotAnimate = widget.status != 'disconnected';
      statusLabel = widget.status == 'disconnected' ? 'Desconectado' : 'Conectando...';
    }

    final hostName = widget.hostTitle.trim();

    return Container(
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
            child: const Icon(LucideIcons.messageSquare, size: 14, color: Obsidian.cobaltLight),
          ),
          const SizedBox(width: 10),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(
                  hostName.isNotEmpty ? 'Chat · $hostName' : 'Chat con remoto',
                  style: Obsidian.ui(size: 13, weight: FontWeight.w600, color: Obsidian.textStrong),
                  overflow: TextOverflow.ellipsis,
                ),
                const SizedBox(height: 4),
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
                        ObsidianPulseDot(
                          color: dotColor,
                          size: 6,
                          animate: dotAnimate,
                        ),
                        const SizedBox(width: 5),
                      ],
                      Text(
                        statusLabel,
                        style: Obsidian.ui(size: 10.5, weight: FontWeight.w500, color: badgeText),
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
            icon: const Icon(LucideIcons.x, size: 15, color: Obsidian.textMuted),
            style: IconButton.styleFrom(
              hoverColor: Obsidian.a(Obsidian.elevated, 0.8),
              padding: const EdgeInsets.all(6),
              minimumSize: const Size(28, 28),
              shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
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
        color: Obsidian.a(Obsidian.amber, 0.12),
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: Obsidian.a(Obsidian.amber, 0.35)),
      ),
      child: Row(
        children: [
          const Icon(LucideIcons.triangleAlert, size: 14, color: Obsidian.amberLight),
          const SizedBox(width: 8),
          Expanded(
            child: Text(
              'Requiere v1.0.17+ en remoto para activar el chat en vivo.',
              style: Obsidian.ui(size: 11, color: Obsidian.amberLight, height: 1.35),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildMessages(bool unsupported) {
    if (widget.messages.isEmpty) {
      return Center(
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 24),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Container(
                width: 42,
                height: 42,
                decoration: BoxDecoration(
                  color: Obsidian.a(Obsidian.elevated, 0.85),
                  borderRadius: BorderRadius.circular(12),
                  border: Border.all(color: Obsidian.borderSoft),
                ),
                child: const Icon(LucideIcons.messageSquare, size: 17, color: Obsidian.cobaltLight),
              ),
              const SizedBox(height: 12),
              Text(
                'Sin mensajes todavía',
                style: Obsidian.ui(size: 13, weight: FontWeight.w600, color: Obsidian.textSoft),
              ),
              const SizedBox(height: 6),
              Text(
                unsupported
                    ? 'Actualiza RandyDesk a v1.0.17+ en el equipo remoto para activar el chat en vivo.'
                    : 'Escribe abajo o elige una respuesta rápida para comunicarte con el usuario.',
                textAlign: TextAlign.center,
                style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted, height: 1.45),
              ),
            ],
          ),
        ),
      );
    }

    return ListView.separated(
      controller: _scrollCtrl,
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 14),
      itemCount: widget.messages.length,
      separatorBuilder: (_, _) => const SizedBox(height: 12),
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
                  Text(
                    sender,
                    style: Obsidian.ui(
                      size: 10.5,
                      weight: FontWeight.w600,
                      color: msg.fromSelf ? Obsidian.cobaltLight : Obsidian.textCool,
                    ),
                  ),
                  if (time.isNotEmpty) ...[
                    const SizedBox(width: 6),
                    Text(time, style: Obsidian.mono(size: 10, color: Obsidian.textDim)),
                  ],
                ],
              ),
            ),
            const SizedBox(height: 4),
            ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 268),
              child: Container(
                padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
                decoration: BoxDecoration(
                  color: msg.fromSelf ? Obsidian.cobalt : Obsidian.elevated,
                  border: Border.all(
                    color: msg.fromSelf
                        ? Obsidian.a(Obsidian.cobaltLight, 0.28)
                        : Obsidian.borderSoft,
                  ),
                  borderRadius: BorderRadius.only(
                    topLeft: const Radius.circular(14),
                    topRight: const Radius.circular(14),
                    bottomLeft: Radius.circular(msg.fromSelf ? 14 : 5),
                    bottomRight: Radius.circular(msg.fromSelf ? 5 : 14),
                  ),
                ),
                child: SelectableText(
                  msg.text,
                  style: Obsidian.ui(
                    size: 12.5,
                    color: msg.fromSelf ? Obsidian.textStrong : Obsidian.text,
                    height: 1.4,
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
      padding: const EdgeInsets.fromLTRB(12, 9, 12, 7),
      decoration: BoxDecoration(
        color: Obsidian.a(Obsidian.titlebar, 0.35),
        border: const Border(top: BorderSide(color: Obsidian.border)),
      ),
      child: Wrap(
        spacing: 6,
        runSpacing: 6,
        children: [
          for (final chip in _kQuickTechnicianChips)
            _QuickReplyChip(
              label: chip,
              disabled: disabled,
              onTap: () => _submit(chip),
            ),
        ],
      ),
    );
  }

  Widget _buildInput(bool disabled, bool unsupported) {
    return Container(
      padding: const EdgeInsets.fromLTRB(10, 8, 10, 10),
      decoration: BoxDecoration(
        color: Obsidian.a(Obsidian.titlebar, 0.55),
        border: const Border(top: BorderSide(color: Obsidian.border)),
      ),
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
                        borderSide: const BorderSide(color: Obsidian.borderSoft),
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
                child: MouseRegion(
                  cursor: canSend ? SystemMouseCursors.click : SystemMouseCursors.basic,
                  child: GestureDetector(
                    onTap: canSend ? () => _submit(_draftCtrl.text, clearDraft: true) : null,
                    child: AnimatedContainer(
                      duration: const Duration(milliseconds: 120),
                      width: 36,
                      height: 36,
                      decoration: BoxDecoration(
                        color: canSend ? Obsidian.cobalt : Obsidian.a(Obsidian.cobalt, 0.28),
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
                      child: Icon(
                        LucideIcons.send,
                        size: 15,
                        color: canSend ? Obsidian.textStrong : Obsidian.textMuted,
                      ),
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

class _QuickReplyChip extends StatefulWidget {
  const _QuickReplyChip({
    required this.label,
    required this.disabled,
    required this.onTap,
  });

  final String label;
  final bool disabled;
  final VoidCallback onTap;

  @override
  State<_QuickReplyChip> createState() => _QuickReplyChipState();
}

class _QuickReplyChipState extends State<_QuickReplyChip> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final activeHover = _hovered && !widget.disabled;
    return MouseRegion(
      cursor: widget.disabled ? SystemMouseCursors.basic : SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.disabled ? null : widget.onTap,
        child: Opacity(
          opacity: widget.disabled ? 0.42 : 1.0,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 120),
            padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 5),
            decoration: BoxDecoration(
              color: activeHover
                  ? Obsidian.a(Obsidian.cobalt, 0.16)
                  : Obsidian.a(Obsidian.elevated, 0.78),
              borderRadius: BorderRadius.circular(999),
              border: Border.all(
                color: activeHover
                    ? Obsidian.a(Obsidian.cobalt, 0.48)
                    : Obsidian.borderSoft,
              ),
            ),
            child: Text(
              widget.label,
              style: Obsidian.ui(
                size: 10.5,
                weight: FontWeight.w500,
                color: activeHover ? Obsidian.textStrong : Obsidian.textSoft,
              ),
            ),
          ),
        ),
      ),
    );
  }
}
