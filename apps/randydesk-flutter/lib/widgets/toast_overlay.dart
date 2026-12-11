import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';

/// Notificaciones flotantes estilo Obsidian Craft en la esquina inferior derecha.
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

class _ToastCard extends StatelessWidget {
  const _ToastCard({required this.toast, required this.onDismiss});

  final ToastItem toast;
  final VoidCallback onDismiss;

  @override
  Widget build(BuildContext context) {
    final (IconData icon, Color accent) = switch (toast.kind) {
      ToastKind.success => (LucideIcons.circleCheck, Obsidian.emerald),
      ToastKind.warning => (LucideIcons.triangleAlert, Obsidian.amber),
      ToastKind.error => (LucideIcons.circleX, Obsidian.danger),
      ToastKind.info => (LucideIcons.info, Obsidian.cobalt),
    };

    return ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 360),
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
        decoration: BoxDecoration(
          color: Obsidian.a(Obsidian.card, 0.95),
          borderRadius: BorderRadius.circular(12),
          border: Border.all(color: Obsidian.a(accent, 0.38)),
          boxShadow: Obsidian.shadowGlass,
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Padding(
              padding: const EdgeInsets.only(top: 1.5),
              child: Icon(icon, size: 16, color: accent),
            ),
            const SizedBox(width: 10),
            Flexible(
              child: Text(
                toast.message,
                style: Obsidian.ui(size: 12.5, height: 1.35, color: Obsidian.text),
              ),
            ),
            const SizedBox(width: 8),
            MouseRegion(
              cursor: SystemMouseCursors.click,
              child: GestureDetector(
                onTap: onDismiss,
                child: const Padding(
                  padding: EdgeInsets.all(2),
                  child: Icon(LucideIcons.x, size: 14, color: Obsidian.textDim),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
