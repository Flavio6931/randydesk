import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';

/// Barra de título personalizada sin bordes (42px) con pestañas de sesión, rol y controles nativos.
class TitleBar extends StatelessWidget {
  const TitleBar({
    super.key,
    required this.activeTab,
    required this.sessions,
    required this.identity,
    required this.minimizeToTray,
    required this.isMaximized,
    required this.onSelectHome,
    required this.onSelectSession,
    required this.onCloseSession,
    required this.onClickRolePill,
    required this.onHideToTray,
    required this.onStartDrag,
    required this.onMinimize,
    required this.onToggleMaximize,
    required this.onRequestClose,
  });

  final String activeTab; // 'home' | sessionId
  final List<SessionTabState> sessions;
  final AccessIdentityDto? identity;
  final bool minimizeToTray;
  final bool isMaximized;
  final VoidCallback onSelectHome;
  final ValueChanged<String> onSelectSession;
  final ValueChanged<String> onCloseSession;
  final VoidCallback onClickRolePill;
  final VoidCallback onHideToTray;
  final VoidCallback onStartDrag;
  final VoidCallback onMinimize;
  final VoidCallback onToggleMaximize;
  final VoidCallback onRequestClose;

  @override
  Widget build(BuildContext context) {
    final (String roleLabel, Color roleBg, Color roleFg, Color roleBorder, IconData roleIcon) =
        _roleBadgeStyle(identity);

    return Container(
      height: 42,
      decoration: const BoxDecoration(
        color: Obsidian.titlebar,
        border: Border(bottom: BorderSide(color: Obsidian.border)),
      ),
      child: Row(
        children: [
          // Marca RandyDesk + área de arrastre
          GestureDetector(
            behavior: HitTestBehavior.opaque,
            onPanStart: (_) => onStartDrag(),
            onDoubleTap: onToggleMaximize,
            child: Padding(
              padding: const EdgeInsets.only(left: 14, right: 12),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  const PortalRLogo(size: 20),
                  const SizedBox(width: 10),
                  Text(
                    'RandyDesk',
                    style: Obsidian.ui(
                      size: 13,
                      weight: FontWeight.w600,
                      color: Obsidian.textStrong,
                      letterSpacing: -0.2,
                    ),
                  ),
                ],
              ),
            ),
          ),

          // Pestañas integradas: Inicio + Sesiones activas
          Expanded(
            child: Row(
              children: [
                ConstrainedBox(
                  constraints: BoxConstraints(
                    maxWidth: MediaQuery.sizeOf(context).width * 0.56,
                  ),
                  child: SingleChildScrollView(
                    scrollDirection: Axis.horizontal,
                    padding: const EdgeInsets.symmetric(horizontal: 4),
                    child: Row(
                      children: [
                        _HomeTab(active: activeTab == 'home', onTap: onSelectHome),
                        for (final sess in sessions) ...[
                          const SizedBox(width: 4),
                          _SessionTabChip(
                            session: sess,
                            active: activeTab == sess.sessionId,
                            onSelect: () => onSelectSession(sess.sessionId),
                            onClose: () => onCloseSession(sess.sessionId),
                          ),
                        ],
                      ],
                    ),
                  ),
                ),

                // Región elástica de arrastre de ventana
                Expanded(
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onPanStart: (_) => onStartDrag(),
                    onDoubleTap: onToggleMaximize,
                    child: const SizedBox(height: 42),
                  ),
                ),
              ],
            ),
          ),

          // Píldora de rol clicable
          Tooltip(
            message: 'Gestionar clave y permisos de acceso',
            child: MouseRegion(
              cursor: SystemMouseCursors.click,
              child: GestureDetector(
                onTap: onClickRolePill,
                child: Container(
                  height: 26,
                  margin: const EdgeInsets.only(right: 8),
                  padding: const EdgeInsets.symmetric(horizontal: 10),
                  decoration: BoxDecoration(
                    color: roleBg,
                    borderRadius: BorderRadius.circular(999),
                    border: Border.all(color: roleBorder),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Icon(roleIcon, size: 12, color: roleFg),
                      const SizedBox(width: 6),
                      Text(
                        roleLabel,
                        style: Obsidian.ui(
                          size: 11,
                          weight: FontWeight.w600,
                          color: roleFg,
                          letterSpacing: 0.4,
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),

          // Controles de ventana nativos Windows
          _WindowControlBtn(
            width: 40,
            tooltip: 'Enviar a la bandeja del sistema (ícono R)',
            hoverColor: Obsidian.elevated,
            hoverIconColor: Obsidian.cobaltLight,
            onTap: onHideToTray,
            icon: LucideIcons.arrowDownToLine,
            iconSize: 14,
          ),
          _WindowControlBtn(
            width: 44,
            tooltip: 'Minimizar',
            hoverColor: Obsidian.elevated,
            hoverIconColor: Obsidian.textStrong,
            onTap: onMinimize,
            icon: LucideIcons.minus,
            iconSize: 14,
          ),
          _WindowControlBtn(
            width: 44,
            tooltip: isMaximized ? 'Restaurar' : 'Maximizar',
            hoverColor: Obsidian.elevated,
            hoverIconColor: Obsidian.textStrong,
            onTap: onToggleMaximize,
            icon: isMaximized ? LucideIcons.copy : LucideIcons.square,
            iconSize: 12,
          ),
          _WindowControlBtn(
            width: 46,
            tooltip: minimizeToTray
                ? 'Ocultar en bandeja (R → Salir para cerrar)'
                : 'Cerrar RandyDesk',
            hoverColor: Obsidian.danger,
            hoverIconColor: Obsidian.textStrong,
            onTap: onRequestClose,
            icon: LucideIcons.x,
            iconSize: 16,
          ),
        ],
      ),
    );
  }

  static (String, Color, Color, Color, IconData) _roleBadgeStyle(AccessIdentityDto? id) {
    if (id == null || !id.authenticated || id.revoked || id.role == null) {
      final revoked = id?.revoked ?? false;
      return revoked
          ? (
              'REVOCADA',
              Obsidian.a(Obsidian.danger, 0.15),
              Obsidian.dangerLight,
              Obsidian.a(Obsidian.danger, 0.35),
              LucideIcons.keyRound,
            )
          : (
              'SIN CLAVE',
              Obsidian.elevated,
              Obsidian.textCool,
              Obsidian.border,
              LucideIcons.keyRound,
            );
    }
    if (id.role == 'senior') {
      return (
        'SENIOR',
        Obsidian.a(Obsidian.cobalt, 0.15),
        Obsidian.cobaltLight,
        Obsidian.a(Obsidian.cobalt, 0.35),
        LucideIcons.shieldCheck,
      );
    }
    return (
      'JUNIOR',
      Obsidian.a(Obsidian.emerald, 0.15),
      Obsidian.emeraldLight,
      Obsidian.a(Obsidian.emerald, 0.35),
      LucideIcons.shield,
    );
  }
}

class _HomeTab extends StatefulWidget {
  const _HomeTab({required this.active, required this.onTap});
  final bool active;
  final VoidCallback onTap;

  @override
  State<_HomeTab> createState() => _HomeTabState();
}

class _HomeTabState extends State<_HomeTab> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.onTap,
        child: Container(
          height: 30,
          padding: const EdgeInsets.symmetric(horizontal: 12),
          decoration: BoxDecoration(
            color: widget.active
                ? Obsidian.elevated
                : (_hovered ? Obsidian.card : const Color(0x00000000)),
            borderRadius: BorderRadius.circular(6),
            border: Border.all(
              color: widget.active ? Obsidian.borderStrong : const Color(0x00000000),
            ),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(
                LucideIcons.house,
                size: 14,
                color: widget.active || _hovered ? Obsidian.textStrong : Obsidian.textMuted,
              ),
              const SizedBox(width: 6),
              Text(
                'Inicio',
                style: Obsidian.ui(
                  size: 12,
                  weight: FontWeight.w500,
                  color: widget.active
                      ? Obsidian.textStrong
                      : (_hovered ? Obsidian.text : Obsidian.textMuted),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _SessionTabChip extends StatefulWidget {
  const _SessionTabChip({
    required this.session,
    required this.active,
    required this.onSelect,
    required this.onClose,
  });

  final SessionTabState session;
  final bool active;
  final VoidCallback onSelect;
  final VoidCallback onClose;

  @override
  State<_SessionTabChip> createState() => _SessionTabChipState();
}

class _SessionTabChipState extends State<_SessionTabChip> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final status = widget.session.status;
    final dotColor = status == 'connected'
        ? Obsidian.emerald
        : status == 'disconnected'
            ? Obsidian.danger
            : Obsidian.amber;

    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.onSelect,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 200),
          child: Container(
            height: 30,
            padding: const EdgeInsets.only(left: 10, right: 6),
            decoration: BoxDecoration(
              color: widget.active
                  ? Obsidian.elevated
                  : Obsidian.a(Obsidian.card, _hovered ? 1.0 : 0.65),
              borderRadius: BorderRadius.circular(6),
              border: Border.all(
                color: widget.active
                    ? Obsidian.a(Obsidian.cobalt, 0.45)
                    : Obsidian.a(Obsidian.border, 0.85),
              ),
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Container(
                  width: 8,
                  height: 8,
                  decoration: BoxDecoration(color: dotColor, shape: BoxShape.circle),
                ),
                const SizedBox(width: 8),
                Flexible(
                  child: Text(
                    widget.session.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Obsidian.ui(
                      size: 12,
                      weight: FontWeight.w500,
                      color: widget.active ? Obsidian.textStrong : Obsidian.textMuted,
                    ),
                  ),
                ),
                const SizedBox(width: 6),
                Tooltip(
                  message: 'Cerrar sesión',
                  child: GestureDetector(
                    onTap: widget.onClose,
                    child: Container(
                      padding: const EdgeInsets.all(2),
                      decoration: BoxDecoration(borderRadius: BorderRadius.circular(4)),
                      child: const Icon(LucideIcons.x, size: 12, color: Obsidian.textDim),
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
}

class _WindowControlBtn extends StatefulWidget {
  const _WindowControlBtn({
    required this.width,
    required this.tooltip,
    required this.hoverColor,
    required this.hoverIconColor,
    required this.onTap,
    required this.icon,
    required this.iconSize,
  });

  final double width;
  final String tooltip;
  final Color hoverColor;
  final Color hoverIconColor;
  final VoidCallback onTap;
  final IconData icon;
  final double iconSize;

  @override
  State<_WindowControlBtn> createState() => _WindowControlBtnState();
}

class _WindowControlBtnState extends State<_WindowControlBtn> {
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
          child: Container(
            width: widget.width,
            height: 42,
            color: _hovered ? widget.hoverColor : const Color(0x00000000),
            alignment: Alignment.center,
            child: Icon(
              widget.icon,
              size: widget.iconSize,
              color: _hovered ? widget.hoverIconColor : Obsidian.textMuted,
            ),
          ),
        ),
      ),
    );
  }
}

/// Vector Portal R de RandyDesk (idéntico al SVG de TitleBar.tsx).
class PortalRLogo extends StatelessWidget {
  const PortalRLogo({super.key, this.size = 20});
  final double size;

  @override
  Widget build(BuildContext context) {
    return CustomPaint(
      size: Size.square(size),
      painter: _PortalRPainter(),
    );
  }
}

class _PortalRPainter extends CustomPainter {
  @override
  void paint(Canvas canvas, Size size) {
    final s = size.width / 28.0;
    final rect = RRect.fromRectAndRadius(
      Rect.fromLTWH(1.5 * s, 1.5 * s, 25 * s, 25 * s),
      Radius.circular(7 * s),
    );
    final bgPaint = Paint()
      ..shader = const LinearGradient(
        begin: Alignment.topLeft,
        end: Alignment.bottomRight,
        colors: [Color(0xFF3B8CFF), Color(0xFF1D4ED8)],
      ).createShader(Rect.fromLTWH(0, 0, size.width, size.height));
    canvas.drawRRect(rect, bgPaint);

    final rPath = Path()
      ..moveTo(9 * s, 8.5 * s)
      ..lineTo(15.2 * s, 8.5 * s)
      ..cubicTo(17.6 * s, 8.5 * s, 19.2 * s, 9.9 * s, 19.2 * s, 12.1 * s)
      ..cubicTo(19.2 * s, 13.8 * s, 18.2 * s, 15.1 * s, 16.5 * s, 15.6 * s)
      ..lineTo(19.6 * s, 19.8 * s)
      ..lineTo(16.4 * s, 19.8 * s)
      ..lineTo(13.7 * s, 16.0 * s)
      ..lineTo(11.6 * s, 16.0 * s)
      ..lineTo(11.6 * s, 19.8 * s)
      ..lineTo(9 * s, 19.8 * s)
      ..close()
      ..moveTo(11.6 * s, 10.7 * s)
      ..lineTo(11.6 * s, 13.9 * s)
      ..lineTo(14.9 * s, 13.9 * s)
      ..cubicTo(16.0 * s, 13.9 * s, 16.6 * s, 13.2 * s, 16.6 * s, 12.3 * s)
      ..cubicTo(16.6 * s, 11.3 * s, 16.0 * s, 10.7 * s, 14.9 * s, 10.7 * s)
      ..close();
    rPath.fillType = PathFillType.evenOdd;
    canvas.drawPath(rPath, Paint()..color = Obsidian.textStrong);

    canvas.drawCircle(
      Offset(21 * s, 7.5 * s),
      2 * s,
      Paint()..color = Obsidian.emerald,
    );
  }

  @override
  bool shouldRepaint(covariant CustomPainter oldDelegate) => false;
}
