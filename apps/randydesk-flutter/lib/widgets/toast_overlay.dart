import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import 'obsidian_primitives.dart';

/// Notificaciones flotantes estilo Obsidian Pro 2.5 en la esquina inferior derecha.
class ToastOverlay extends StatelessWidget {
  const ToastOverlay({
    super.key,
    required this.toasts,
    required this.onDismiss,
  });

  final List<ToastItem> toasts;
  final ValueChanged<int> onDismiss;

  @override
  Widget build(BuildContext context) {
    if (toasts.isEmpty) return const SizedBox.shrink();

    return Positioned(
      right: 16,
      bottom: 16,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          for (var i = 0; i < toasts.length; i++) ...[
            if (i > 0) const SizedBox(height: 8),
            _ToastCard(toast: toasts[i], onDismiss: () => onDismiss(toasts[i].id)),
          ],
        ],
      ),
    );
  }
}

class _ToastCard extends StatefulWidget {
  const _ToastCard({required this.toast, required this.onDismiss});

  final ToastItem toast;
  final VoidCallback onDismiss;

  @override
  State<_ToastCard> createState() => _ToastCardState();
}

class _ToastCardState extends State<_ToastCard> {
  bool _closeHovered = false;

  @override
  Widget build(BuildContext context) {
    final (IconData icon, Color accent) = switch (widget.toast.kind) {
      ToastKind.success => (LucideIcons.circleCheck, Obsidian.emerald),
      ToastKind.warning => (LucideIcons.triangleAlert, Obsidian.amber),
      ToastKind.error => (LucideIcons.circleX, Obsidian.danger),
      ToastKind.info => (LucideIcons.info, Obsidian.cobalt),
    };

    return ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 368),
      child: ObsidianSurface(
        radius: 12,
        color: Obsidian.a(Obsidian.card, 0.97),
        borderColor: Obsidian.borderStrong,
        shadows: Obsidian.shadowFloating,
        child: IntrinsicHeight(
          child: Row(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              // Barra de acento lateral según severidad
              Container(width: 3.5, color: accent),
              Flexible(
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(12, 10, 10, 10),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Padding(
                        padding: const EdgeInsets.only(top: 1.5),
                        child: Icon(icon, size: 15.5, color: accent),
                      ),
                      const SizedBox(width: 10),
                      Flexible(
                        child: Text(
                          widget.toast.message,
                          style: Obsidian.ui(size: 12.5, height: 1.38, color: Obsidian.text),
                        ),
                      ),
                      const SizedBox(width: 8),
                      MouseRegion(
                        cursor: SystemMouseCursors.click,
                        onEnter: (_) => setState(() => _closeHovered = true),
                        onExit: (_) => setState(() => _closeHovered = false),
                        child: GestureDetector(
                          onTap: widget.onDismiss,
                          child: Container(
                            padding: const EdgeInsets.all(3),
                            decoration: BoxDecoration(
                              color: _closeHovered
                                  ? Obsidian.elevated
                                  : const Color(0x00000000),
                              borderRadius: BorderRadius.circular(5),
                            ),
                            child: Icon(
                              LucideIcons.x,
                              size: 13.5,
                              color: _closeHovered ? Obsidian.textStrong : Obsidian.textDim,
                            ),
                          ),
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
    );
  }
}
