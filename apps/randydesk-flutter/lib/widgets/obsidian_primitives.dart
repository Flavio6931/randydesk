import 'package:material_ui/material_ui.dart';
import '../theme/obsidian_theme.dart';

/// Superficie Obsidian Pro 2.5 con borde hairline, sombra opcional y reflejo superior sutil.
class ObsidianSurface extends StatelessWidget {
  const ObsidianSurface({
    super.key,
    required this.child,
    this.padding,
    this.radius = 12,
    this.color,
    this.borderColor,
    this.showTopHighlight = true,
    this.shadows,
    this.clip = true,
  });

  final Widget child;
  final EdgeInsetsGeometry? padding;
  final double radius;
  final Color? color;
  final Color? borderColor;
  final bool showTopHighlight;
  final List<BoxShadow>? shadows;
  final bool clip;

  @override
  Widget build(BuildContext context) {
    final borderRadius = BorderRadius.circular(radius);
    Widget content = padding != null ? Padding(padding: padding!, child: child) : child;

    if (showTopHighlight) {
      content = CustomPaint(
        foregroundPainter: _TopRimPainter(
          radius: radius,
          color: Obsidian.surfaceRim,
        ),
        child: content,
      );
    }

    if (clip) {
      content = ClipRRect(
        borderRadius: borderRadius,
        child: content,
      );
    }

    return DecoratedBox(
      decoration: BoxDecoration(
        color: color ?? Obsidian.card,
        borderRadius: borderRadius,
        border: Border.all(color: borderColor ?? Obsidian.border),
        boxShadow: shadows,
      ),
      child: content,
    );
  }
}

class _TopRimPainter extends CustomPainter {
  const _TopRimPainter({required this.radius, required this.color});

  final double radius;
  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    if (size.width <= 4 || size.height <= 4) return;
    final inset = (radius * 0.45).clamp(2.0, size.width * 0.25);
    final rect = Rect.fromLTWH(inset, 1.0, size.width - inset * 2, 1.0);
    if (rect.width <= 0) return;
    final paint = Paint()
      ..shader = LinearGradient(
        colors: [
          const Color(0x00FFFFFF),
          color,
          color,
          const Color(0x00FFFFFF),
        ],
        stops: const [0.0, 0.14, 0.86, 1.0],
      ).createShader(rect);
    canvas.drawRect(rect, paint);
  }

  @override
  bool shouldRepaint(covariant _TopRimPainter oldDelegate) =>
      oldDelegate.radius != radius || oldDelegate.color != color;
}

/// Punto de estado con halo respiratorio suave (`1800ms`) o estático.
class ObsidianPulseDot extends StatefulWidget {
  const ObsidianPulseDot({
    super.key,
    required this.color,
    this.size = 7,
    this.animate = true,
  });

  final Color color;
  final double size;
  final bool animate;

  @override
  State<ObsidianPulseDot> createState() => _ObsidianPulseDotState();
}

class _ObsidianPulseDotState extends State<ObsidianPulseDot>
    with SingleTickerProviderStateMixin {
  late final AnimationController _controller;
  late final Animation<double> _pulse;

  @override
  void initState() {
    super.initState();
    _controller = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 1800),
    );
    _pulse = CurvedAnimation(parent: _controller, curve: Curves.easeInOut);
    if (widget.animate) {
      _controller.repeat(reverse: true);
    }
  }

  @override
  void didUpdateWidget(covariant ObsidianPulseDot oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.animate != oldWidget.animate) {
      if (widget.animate) {
        _controller.repeat(reverse: true);
      } else {
        _controller.stop();
        _controller.value = 0;
      }
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (!widget.animate) {
      return Container(
        width: widget.size,
        height: widget.size,
        decoration: BoxDecoration(
          color: widget.color,
          shape: BoxShape.circle,
        ),
      );
    }

    return AnimatedBuilder(
      animation: _pulse,
      builder: (context, _) {
        final t = _pulse.value;
        final spread = 0.6 + (t * 2.4);
        final blur = 3.0 + (t * 4.5);
        final alpha = 0.42 - (t * 0.24);
        return Container(
          width: widget.size,
          height: widget.size,
          decoration: BoxDecoration(
            color: widget.color,
            shape: BoxShape.circle,
            boxShadow: [
              BoxShadow(
                color: Obsidian.a(widget.color, alpha),
                blurRadius: blur,
                spreadRadius: spread,
              ),
            ],
          ),
        );
      },
    );
  }
}

/// Tecla compacta monoespaciada tipo `Ctrl+K` con hover interactivo opcional.
class ObsidianKeycap extends StatelessWidget {
  const ObsidianKeycap({
    super.key,
    required this.label,
    this.onTap,
  });

  final String label;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    return _KeycapBody(label: label, onTap: onTap);
  }
}

class _KeycapBody extends StatefulWidget {
  const _KeycapBody({required this.label, this.onTap});

  final String label;
  final VoidCallback? onTap;

  @override
  State<_KeycapBody> createState() => _KeycapBodyState();
}

class _KeycapBodyState extends State<_KeycapBody> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final interactive = widget.onTap != null;
    final activeHover = interactive && _hovered;

    final badge = AnimatedContainer(
      duration: const Duration(milliseconds: 120),
      padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 3),
      decoration: BoxDecoration(
        color: activeHover ? Obsidian.elevatedHover : Obsidian.elevated,
        borderRadius: BorderRadius.circular(6),
        border: Border.all(
          color: activeHover ? Obsidian.a(Obsidian.cobalt, 0.55) : Obsidian.borderStrong,
        ),
        boxShadow: const [
          BoxShadow(color: Color(0x55000000), blurRadius: 0, offset: Offset(0, 1)),
        ],
      ),
      child: Text(
        widget.label,
        style: Obsidian.mono(
          size: 10.5,
          weight: FontWeight.w500,
          color: activeHover ? Obsidian.textStrong : Obsidian.textSoft,
          letterSpacing: 0.2,
        ),
      ),
    );

    if (!interactive) return badge;

    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.onTap,
        child: badge,
      ),
    );
  }
}

/// Barra de uso proporcional (`0.0..1.0`) con color automático emerald / amber / danger.
class ObsidianUsageBar extends StatelessWidget {
  const ObsidianUsageBar({
    super.key,
    required this.fraction,
    this.height = 6,
  });

  final double fraction;
  final double height;

  @override
  Widget build(BuildContext context) {
    final clamped = fraction.isFinite ? fraction.clamp(0.0, 1.0) : 0.0;
    final Color barColor;
    final Color barGlow;
    if (clamped >= 0.90) {
      barColor = Obsidian.danger;
      barGlow = Obsidian.dangerLight;
    } else if (clamped >= 0.70) {
      barColor = Obsidian.amber;
      barGlow = Obsidian.amberLight;
    } else {
      barColor = Obsidian.emerald;
      barGlow = Obsidian.emeraldLight;
    }

    return Container(
      height: height,
      decoration: BoxDecoration(
        color: Obsidian.canvas,
        borderRadius: BorderRadius.circular(999),
        border: Border.all(color: Obsidian.border),
      ),
      clipBehavior: Clip.antiAlias,
      alignment: Alignment.centerLeft,
      child: AnimatedFractionallySizedBox(
        duration: const Duration(milliseconds: 260),
        curve: Curves.easeOutCubic,
        widthFactor: clamped,
        heightFactor: 1.0,
        child: DecoratedBox(
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(999),
            gradient: LinearGradient(
              colors: [barColor, Color.lerp(barColor, barGlow, 0.28)!],
            ),
          ),
        ),
      ),
    );
  }
}
