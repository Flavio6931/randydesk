import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import 'obsidian_primitives.dart';

/// Pantalla bloqueante cuando existe una actualización obligatoria del cliente.
class MandatoryUpdateModal extends StatelessWidget {
  const MandatoryUpdateModal({
    super.key,
    required this.updateState,
    required this.currentVersion,
    required this.onApply,
    required this.onRetryCheck,
  });

  final UpdateStateDto updateState;
  final String currentVersion;
  final VoidCallback onApply;
  final VoidCallback onRetryCheck;

  @override
  Widget build(BuildContext context) {
    final isBusy = updateState.isBusy;
    final percent = (updateState.percent ?? 0).clamp(0, 100);
    final progress = updateState.kind == 'applying' ? 1.0 : percent / 100.0;

    return Positioned.fill(
      top: 40,
      child: Container(
        color: Obsidian.a(Obsidian.canvas, 0.94),
        alignment: Alignment.center,
        padding: const EdgeInsets.all(24),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 464),
          child: ObsidianSurface(
            radius: 16,
            color: Obsidian.card,
            borderColor: Obsidian.borderStrong,
            shadows: Obsidian.shadowFloating,
            padding: const EdgeInsets.all(28),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Container(
                  width: 54,
                  height: 54,
                  decoration: BoxDecoration(
                    color: Obsidian.a(Obsidian.cobalt, 0.15),
                    borderRadius: BorderRadius.circular(14),
                    border: Border.all(color: Obsidian.a(Obsidian.cobalt, 0.34)),
                  ),
                  child: const Icon(LucideIcons.shieldAlert, size: 26, color: Obsidian.cobaltLight),
                ),
                const SizedBox(height: 18),
                Text(
                  'Actualización obligatoria disponible',
                  textAlign: TextAlign.center,
                  style: Obsidian.ui(size: 18.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                ),
                const SizedBox(height: 6),
                Text(
                  'Para mantener compatibilidad con el protocolo E2E y la seguridad del sistema, es necesario actualizar RandyDesk antes de continuar.',
                  textAlign: TextAlign.center,
                  style: Obsidian.ui(size: 13, height: 1.48, color: Obsidian.textMuted),
                ),
                const SizedBox(height: 18),
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                  decoration: BoxDecoration(
                    color: Obsidian.canvas,
                    borderRadius: BorderRadius.circular(10),
                    border: Border.all(color: Obsidian.border),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text('v$currentVersion', style: Obsidian.mono(size: 13, color: Obsidian.textMuted)),
                      const SizedBox(width: 12),
                      const Icon(LucideIcons.arrowRight, size: 14, color: Obsidian.cobaltLight),
                      const SizedBox(width: 12),
                      Text(
                        'v${updateState.version ?? 'nueva'}',
                        style: Obsidian.mono(size: 13, weight: FontWeight.w700, color: Obsidian.emeraldLight),
                      ),
                    ],
                  ),
                ),
                if (isBusy) ...[
                  const SizedBox(height: 18),
                  Row(
                    mainAxisAlignment: MainAxisAlignment.spaceBetween,
                    children: [
                      Row(
                        children: [
                          const SizedBox(
                            width: 14,
                            height: 14,
                            child: CircularProgressIndicator(
                              strokeWidth: 2,
                              color: Obsidian.cobalt,
                            ),
                          ),
                          const SizedBox(width: 8),
                          Text(
                            updateState.kind == 'downloading'
                                ? 'Descargando paquete oficial...'
                                : 'Aplicando actualización y reiniciando...',
                            style: Obsidian.ui(size: 12, color: Obsidian.textSoft),
                          ),
                        ],
                      ),
                      Text('$percent%', style: Obsidian.mono(size: 12, color: Obsidian.cobaltLight)),
                    ],
                  ),
                  const SizedBox(height: 8),
                  ClipRRect(
                    borderRadius: BorderRadius.circular(999),
                    child: Container(
                      height: 8,
                      decoration: BoxDecoration(
                        color: Obsidian.canvas,
                        borderRadius: BorderRadius.circular(999),
                        border: Border.all(color: Obsidian.border),
                      ),
                      alignment: Alignment.centerLeft,
                      child: AnimatedFractionallySizedBox(
                        duration: const Duration(milliseconds: 220),
                        curve: Curves.easeOutCubic,
                        widthFactor: progress.clamp(0.0, 1.0),
                        heightFactor: 1.0,
                        child: const DecoratedBox(
                          decoration: BoxDecoration(
                            gradient: LinearGradient(
                              colors: [Obsidian.cobalt, Obsidian.cobaltHover],
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                ],
                if (updateState.kind == 'error') ...[
                  const SizedBox(height: 16),
                  Container(
                    padding: const EdgeInsets.all(12),
                    decoration: BoxDecoration(
                      color: Obsidian.a(Obsidian.danger, 0.10),
                      borderRadius: BorderRadius.circular(10),
                      border: Border.all(color: Obsidian.a(Obsidian.danger, 0.32)),
                    ),
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        const Icon(LucideIcons.circleAlert, size: 16, color: Obsidian.danger),
                        const SizedBox(width: 10),
                        Expanded(
                          child: Text(
                            updateState.error ?? 'No se pudo completar la descarga.',
                            style: Obsidian.ui(size: 12, color: Obsidian.dangerLight),
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
                const SizedBox(height: 20),
                Row(
                  children: [
                    Expanded(
                      child: ElevatedButton.icon(
                        onPressed: isBusy ? null : onApply,
                        style: ElevatedButton.styleFrom(
                          backgroundColor: Obsidian.cobalt,
                          foregroundColor: Obsidian.textStrong,
                          disabledBackgroundColor: Obsidian.a(Obsidian.cobalt, 0.45),
                          minimumSize: const Size.fromHeight(40),
                          shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                        ),
                        icon: const Icon(LucideIcons.circleArrowDown, size: 16),
                        label: Text(
                          isBusy ? 'Actualizando...' : 'Actualizar ahora',
                          style: Obsidian.ui(size: 13, weight: FontWeight.w600, color: Obsidian.textStrong),
                        ),
                      ),
                    ),
                    if (updateState.kind == 'error') ...[
                      const SizedBox(width: 10),
                      TextButton(
                        onPressed: onRetryCheck,
                        style: TextButton.styleFrom(
                          backgroundColor: Obsidian.elevated,
                          foregroundColor: Obsidian.text,
                          minimumSize: const Size(0, 40),
                          padding: const EdgeInsets.symmetric(horizontal: 16),
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(8),
                            side: const BorderSide(color: Obsidian.borderStrong),
                          ),
                        ),
                        child: Text('Reintentar', style: Obsidian.ui(size: 13, weight: FontWeight.w500)),
                      ),
                    ],
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
