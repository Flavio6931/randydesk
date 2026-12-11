import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import 'obsidian_primitives.dart';

/// Barra de título personalizada Obsidian Pro 2.5 (`40px`) con pestañas de sesión, rol y controles nativos.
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
      height: 40,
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
                  const PortalRLogo(size: 19),
                  const SizedBox(width: 9),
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

          // Separador sutil marca -> pestañas
          Container(
            width: 1,
            height: 18,
            color: Obsidian.border,
          ),
          const SizedBox(width: 6),

          // Pestañas tipo navegador: Inicio + Sesiones activas
          Expanded(
            child: Row(
              children: [
                ConstrainedBox(
                  constraints: BoxConstraints(
                    maxWidth: MediaQuery.sizeOf(context).width * 0.56,
                  ),
                  child: SingleChildScrollView(
                    scrollDirection: Axis.horizontal,
                    padding: const EdgeInsets.symmetric(horizontal: 2),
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
                    child: const SizedBox(height: 40),
                  ),
                ),
              ],
            ),
          ),

          // Píldora de rol refinada (sentence case)
          _RolePillButton(
            label: roleLabel,
            bg: roleBg,
            fg: roleFg,
            border: roleBorder,
            icon: roleIcon,
            onTap: onClickRolePill,
          ),

          // Controles de ventana nativos Windows
          _WindowControlBtn(
            width: 38,
            tooltip: 'Enviar a la bandeja del sistema (ícono R)',
            hoverColor: Obsidian.elevated,
            hoverIconColor: Obsidian.cobaltLight,
            onTap: onHideToTray,
            icon: LucideIcons.arrowDownToLine,
            iconSize: 13.5,
          ),
          _WindowControlBtn(
            width: 42,
            tooltip: 'Minimizar',
            hoverColor: Obsidian.elevated,
            hoverIconColor: Obsidian.textStrong,
            onTap: onMinimize,
            icon: LucideIcons.minus,
            iconSize: 13.5,
          ),
          _WindowControlBtn(
            width: 42,
            tooltip: isMaximized ? 'Restaurar' : 'Maximizar',
            hoverColor: Obsidian.elevated,
            hoverIconColor: Obsidian.textStrong,
            onTap: onToggleMaximize,
            icon: isMaximized ? LucideIcons.copy : LucideIcons.square,
            iconSize: 11.5,
          ),
          _WindowControlBtn(
            width: 44,
            tooltip: minimizeToTray
                ? 'Ocultar en bandeja (R → Salir para cerrar)'
                : 'Cerrar RandyDesk',
            hoverColor: Obsidian.danger,
            hoverIconColor: Obsidian.textStrong,
            onTap: onRequestClose,
            icon: LucideIcons.x,
            iconSize: 15,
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
              'Revocada',
              Obsidian.a(Obsidian.danger, 0.14),
              Obsidian.dangerLight,
              Obsidian.a(Obsidian.danger, 0.34),
              LucideIcons.keyRound,
            )
          : (
              'Sin clave',
              Obsidian.elevated,
              Obsidian.textCool,
              Obsidian.borderSoft,
              LucideIcons.keyRound,
            );
    }
    if (id.role == 'senior') {
      return (
        'Senior',
        Obsidian.a(Obsidian.cobalt, 0.15),
        Obsidian.cobaltLight,
        Obsidian.a(Obsidian.cobalt, 0.36),
        LucideIcons.shieldCheck,
      );
    }
    return (
      'Junior',
      Obsidian.a(Obsidian.emerald, 0.14),
      Obsidian.emeraldLight,
      Obsidian.a(Obsidian.emerald, 0.34),
      LucideIcons.shield,
    );
  }
}

class _RolePillButton extends StatefulWidget {
  const _RolePillButton({
    required this.label,
    required this.bg,
    required this.fg,
    required this.border,
    required this.icon,
    required this.onTap,
  });

  final String label;
  final Color bg;
  final Color fg;
  final Color border;
  final IconData icon;
  final VoidCallback onTap;

  @override
  State<_RolePillButton> createState() => _RolePillButtonState();
}

class _RolePillButtonState extends State<_RolePillButton> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: 'Gestionar clave y permisos de acceso',
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: GestureDetector(
          onTap: widget.onTap,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 120),
            height: 24,
            margin: const EdgeInsets.only(right: 8),
            padding: const EdgeInsets.symmetric(horizontal: 9),
            decoration: BoxDecoration(
              color: _hovered ? Obsidian.a(widget.fg, 0.16) : widget.bg,
              borderRadius: BorderRadius.circular(999),
              border: Border.all(
                color: _hovered ? Obsidian.a(widget.fg, 0.50) : widget.border,
              ),
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(widget.icon, size: 11.5, color: widget.fg),
                const SizedBox(width: 5),
                Text(
                  widget.label,
                  style: Obsidian.ui(
                    size: 11.5,
                    weight: FontWeight.w600,
                    color: widget.fg,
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
        child: Stack(
          alignment: Alignment.bottomCenter,
          children: [
            AnimatedContainer(
              duration: const Duration(milliseconds: 120),
              height: 30,
              padding: const EdgeInsets.symmetric(horizontal: 11),
              decoration: BoxDecoration(
                color: widget.active
                    ? Obsidian.elevated
                    : (_hovered ? Obsidian.card : const Color(0x00000000)),
                borderRadius: BorderRadius.circular(7),
                border: Border.all(
                  color: widget.active
                      ? Obsidian.borderSoft
                      : (_hovered ? Obsidian.border : const Color(0x00000000)),
                ),
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Icon(
                    LucideIcons.house,
                    size: 13.5,
                    color: widget.active
                        ? Obsidian.cobaltLight
                        : (_hovered ? Obsidian.textStrong : Obsidian.textMuted),
                  ),
                  const SizedBox(width: 6),
                  Text(
                    'Inicio',
                    style: Obsidian.ui(
                      size: 12,
                      weight: widget.active ? FontWeight.w600 : FontWeight.w500,
                      color: widget.active
                          ? Obsidian.textStrong
                          : (_hovered ? Obsidian.text : Obsidian.textMuted),
                    ),
                  ),
                ],
              ),
            ),
            if (widget.active)
              Positioned(
                bottom: 0,
                left: 10,
                right: 10,
                child: Container(
                  height: 2,
                  decoration: BoxDecoration(
                    color: Obsidian.cobalt,
                    borderRadius: BorderRadius.circular(999),
                  ),
                ),
              ),
          ],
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
  bool _closeHovered = false;

  @override
  Widget build(BuildContext context) {
    final status = widget.session.status;
    final dotColor = status == 'connected'
        ? Obsidian.emerald
        : status == 'disconnected'
            ? Obsidian.danger
            : Obsidian.amber;
    final animateDot = status == 'connected' || status == 'connecting';

    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.onSelect,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 204),
          child: Stack(
            alignment: Alignment.bottomCenter,
            children: [
              AnimatedContainer(
                duration: const Duration(milliseconds: 120),
                height: 30,
                padding: const EdgeInsets.only(left: 10, right: 6),
                decoration: BoxDecoration(
                  color: widget.active
                      ? Obsidian.elevated
                      : Obsidian.a(Obsidian.card, _hovered ? 0.96 : 0.60),
                  borderRadius: BorderRadius.circular(7),
                  border: Border.all(
                    color: widget.active
                        ? Obsidian.a(Obsidian.cobalt, 0.42)
                        : (_hovered ? Obsidian.borderSoft : Obsidian.a(Obsidian.border, 0.85)),
                  ),
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    ObsidianPulseDot(
                      color: dotColor,
                      size: 7,
                      animate: animateDot,
                    ),
                    const SizedBox(width: 8),
                    Flexible(
                      child: Text(
                        widget.session.title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: Obsidian.ui(
                          size: 12,
                          weight: widget.active ? FontWeight.w600 : FontWeight.w500,
                          color: widget.active
                              ? Obsidian.textStrong
                              : (_hovered ? Obsidian.text : Obsidian.textMuted),
                        ),
                      ),
                    ),
                    const SizedBox(width: 6),
                    Tooltip(
                      message: 'Cerrar sesión',
                      child: MouseRegion(
                        cursor: SystemMouseCursors.click,
                        onEnter: (_) => setState(() => _closeHovered = true),
                        onExit: (_) => setState(() => _closeHovered = false),
                        child: GestureDetector(
                          onTap: widget.onClose,
                          child: AnimatedContainer(
                            duration: const Duration(milliseconds: 100),
                            padding: const EdgeInsets.all(3),
                            decoration: BoxDecoration(
                              color: _closeHovered
                                  ? Obsidian.a(Obsidian.danger, 0.18)
                                  : const Color(0x00000000),
                              borderRadius: BorderRadius.circular(4),
                            ),
                            child: Icon(
                              LucideIcons.x,
                              size: 11.5,
                              color: _closeHovered ? Obsidian.dangerLight : Obsidian.textDim,
                            ),
                          ),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
              if (widget.active)
                Positioned(
                  bottom: 0,
                  left: 10,
                  right: 10,
                  child: Container(
                    height: 2,
                    decoration: BoxDecoration(
                      color: Obsidian.cobalt,
                      borderRadius: BorderRadius.circular(999),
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
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 110),
            width: widget.width,
            height: 40,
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

/// Vector Portal R de RandyDesk.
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
        colors: [Color(0xFF4F94FF), Color(0xFF1D4ED8)],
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
