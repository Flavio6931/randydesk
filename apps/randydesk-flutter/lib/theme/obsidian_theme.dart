import 'package:material_ui/material_ui.dart';

/// Paleta y tokens de diseño Obsidian Pro 2.5 (retrocompatible con Obsidian Craft 2.0).
class Obsidian {
  Obsidian._();

  // Superficies
  static const Color canvas = Color(0xFF090B10);
  static const Color titlebar = Color(0xFF0C0F16);
  static const Color sidebar = Color(0xFF0D1017);
  static const Color card = Color(0xFF121621);
  static const Color elevated = Color(0xFF191F2E);
  static const Color glass = Color(0xFF0E121B);
  static const Color elevatedHover = Color(0xFF21293C);

  // Bordes y reflejos de superficie
  static const Color border = Color(0xFF1E2534);
  static const Color borderSoft = Color(0xFF252E42);
  static const Color borderStrong = Color(0xFF2E3951);
  static const Color surfaceRim = Color(0x12FFFFFF);

  // Acentos
  static const Color cobalt = Color(0xFF3B82F6);
  static const Color cobaltLight = Color(0xFF93C5FD);
  static const Color cobaltHover = Color(0xFF4F94FF);
  static const Color cobaltGlow = Color(0x383B82F6);
  static const Color emerald = Color(0xFF10B981);
  static const Color emeraldLight = Color(0xFF6EE7B7);
  static const Color amber = Color(0xFFF59E0B);
  static const Color amberLight = Color(0xFFFCD34D);
  static const Color amberPale = Color(0xFFFEF3C7);
  static const Color danger = Color(0xFFEF4444);
  static const Color dangerLight = Color(0xFFFCA5A5);

  // Texto
  static const Color text = Color(0xFFE6EDF3);
  static const Color textStrong = Color(0xFFFFFFFF);
  static const Color textSoft = Color(0xFFC9D1D9);
  static const Color textMuted = Color(0xFF8B949E);
  static const Color textDim = Color(0xFF6E7681);
  static const Color textCool = Color(0xFF9BA6B8);

  // Tipografía
  static const String fontUi = 'Inter';
  static const String fontMono = 'JetBrainsMono';

  // Sombras
  static const List<BoxShadow> shadowCard = [
    BoxShadow(color: Color(0x59000000), blurRadius: 12, offset: Offset(0, 4)),
  ];
  static const List<BoxShadow> shadowGlass = [
    BoxShadow(color: Color(0x99000000), blurRadius: 32, offset: Offset(0, 12)),
  ];
  static const List<BoxShadow> shadowFloating = [
    BoxShadow(color: Color(0xB8000000), blurRadius: 28, offset: Offset(0, 12)),
  ];

  /// Colores de avatar/miniatura por `color_idx` (0..6).
  static const List<List<Color>> hostGradients = [
    [Color(0xFF1D4ED8), Color(0xFF0B1B3F)],
    [Color(0xFF059669), Color(0xFF052E22)],
    [Color(0xFF7C3AED), Color(0xFF1E1038)],
    [Color(0xFFD97706), Color(0xFF3A2105)],
    [Color(0xFFDB2777), Color(0xFF3A0F24)],
    [Color(0xFF0891B2), Color(0xFF062A34)],
    [Color(0xFF475569), Color(0xFF161B24)],
  ];

  /// Color con opacidad `a` (0..1) sin depender de APIs deprecadas.
  static Color a(Color c, double a) => c.withAlpha((a * 255).round().clamp(0, 255));

  /// Estilo tipográfico principal (Inter con fallback a Segoe UI).
  static TextStyle ui({
    double size = 13,
    FontWeight weight = FontWeight.w400,
    Color color = text,
    double? height,
    double? letterSpacing,
  }) =>
      TextStyle(
        fontFamily: fontUi,
        fontFamilyFallback: const ['Segoe UI'],
        fontSize: size,
        fontWeight: weight,
        color: color,
        height: height,
        letterSpacing: letterSpacing,
        decoration: TextDecoration.none,
      );

  /// Estilo tipográfico monoespaciado tabular (JetBrainsMono con fallback a Consolas).
  static TextStyle mono({
    double size = 12,
    FontWeight weight = FontWeight.w400,
    Color color = text,
    double? letterSpacing,
    double? height,
  }) =>
      TextStyle(
        fontFamily: fontMono,
        fontFamilyFallback: const ['Consolas'],
        fontFeatures: const [FontFeature.tabularFigures()],
        fontSize: size,
        fontWeight: weight,
        color: color,
        letterSpacing: letterSpacing,
        height: height,
        decoration: TextDecoration.none,
      );

  /// Tema Material oscuro Obsidian Pro 2.5 para toda la app.
  static ThemeData themeData() {
    return ThemeData(
      useMaterial3: true,
      brightness: Brightness.dark,
      scaffoldBackgroundColor: canvas,
      canvasColor: canvas,
      fontFamily: fontUi,
      colorScheme: const ColorScheme.dark(
        primary: cobalt,
        secondary: emerald,
        surface: card,
        error: danger,
        onSurface: text,
        onPrimary: textStrong,
      ),
      splashFactory: NoSplash.splashFactory,
      highlightColor: const Color(0x00000000),
      hoverColor: const Color(0x00000000),
      dividerColor: border,
      scrollbarTheme: ScrollbarThemeData(
        thickness: WidgetStateProperty.all(6),
        radius: const Radius.circular(9999),
        thumbColor: WidgetStateProperty.all(borderStrong),
      ),
      popupMenuTheme: PopupMenuThemeData(
        color: elevated,
        surfaceTintColor: const Color(0x00000000),
        elevation: 8,
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(10),
          side: const BorderSide(color: borderStrong),
        ),
        textStyle: ui(size: 12.5),
      ),
      tooltipTheme: TooltipThemeData(
        decoration: BoxDecoration(
          color: elevated,
          borderRadius: BorderRadius.circular(6),
          border: Border.all(color: borderStrong),
          boxShadow: shadowCard,
        ),
        textStyle: ui(size: 11.5),
        waitDuration: const Duration(milliseconds: 380),
      ),
    );
  }
}
