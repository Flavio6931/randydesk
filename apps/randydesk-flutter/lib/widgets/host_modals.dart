import 'package:flutter/services.dart';
import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import 'obsidian_primitives.dart';

/// Paletas de color disponibles al agregar/editar equipos.
class HostPalette {
  const HostPalette(this.name, this.swatch, this.gradientColors);
  final String name;
  final Color swatch;
  final List<Color> gradientColors;
}

const List<HostPalette> kHostPalettes = [
  HostPalette('Cobalto', Color(0xFF3B82F6), [Color(0xFF17284A), Color(0xFF131C30), Color(0xFF0E131D)]),
  HostPalette('Esmeralda', Color(0xFF10B981), [Color(0xFF0E332B), Color(0xFF102022), Color(0xFF0E131D)]),
  HostPalette('Índigo', Color(0xFF6366F1), [Color(0xFF221F4B), Color(0xFF171832), Color(0xFF0E131D)]),
  HostPalette('Ámbar', Color(0xFFF59E0B), [Color(0xFF3A2812), Color(0xFF211B16), Color(0xFF0E131D)]),
  HostPalette('Cian', Color(0xFF06B6D4), [Color(0xFF0F313D), Color(0xFF121F2B), Color(0xFF0E131D)]),
  HostPalette('Carmesí', Color(0xFFF43F5E), [Color(0xFF3D1623), Color(0xFF221520), Color(0xFF0E131D)]),
];

HostPalette paletteFor(int colorIdx) {
  final idx = colorIdx.abs() % kHostPalettes.length;
  return kHostPalettes[idx];
}

/// Formatea un ID de 9 dígitos como `123 456 789`, o devuelve la dirección limpia si es IP/host.
String formatHostAddress(String raw) {
  final digits = raw.replaceAll(RegExp(r'\s+'), '');
  if (RegExp(r'^\d{9}$').hasMatch(digits)) {
    return '${digits.substring(0, 3)} ${digits.substring(3, 6)} ${digits.substring(6, 9)}';
  }
  return raw.trim();
}

/// Normaliza dirección ingresada por el usuario (quita espacios si es ID numérico).
String normalizeHostAddress(String raw) {
  final trimmed = raw.trim();
  final digits = trimmed.replaceAll(RegExp(r'\s+'), '');
  if (RegExp(r'^\d{9}$').hasMatch(digits)) {
    return digits;
  }
  return trimmed;
}

/// Formatea en vivo un ID numérico en bloques de 3 dígitos (`832 618 306`) y
/// permite direcciones IPv4 con puerto opcional (`192.168.1.25:21118`),
/// bloqueando cualquier letra o símbolo inválido.
class RemoteIdInputFormatter extends TextInputFormatter {
  const RemoteIdInputFormatter();

  static const int _maxIdDigits = 9;
  static const int _maxIpLength = 21; // 255.255.255.255:65535
  static const int _maxPortDigits = 5;

  static bool _isDigit(int cu) => cu >= 0x30 && cu <= 0x39;

  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue oldValue,
    TextEditingValue newValue,
  ) {
    final text = newValue.text;
    if (text.isEmpty) return newValue;

    final rawCursor = newValue.selection.extentOffset.clamp(0, text.length);

    // Si hay punto, interpretar como IPv4 (solo dígitos, '.' y ':'; cero letras).
    if (text.contains('.')) {
      return _formatIpv4(text, rawCursor);
    }

    // Modo ID numérico: solo dígitos 0-9 con agrupación automática `XXX XXX XXX`.
    var raw = text;
    var cursor = rawCursor;

    // Si el usuario borró exactamente un espacio auto-insertado con Backspace,
    // elimina también el dígito previo para que el borrado sea fluido.
    if (oldValue.text.length == text.length + 1 &&
        oldValue.selection.isCollapsed &&
        newValue.selection.isCollapsed &&
        oldValue.selection.extentOffset > 0 &&
        oldValue.selection.extentOffset <= oldValue.text.length &&
        oldValue.text[oldValue.selection.extentOffset - 1] == ' ' &&
        cursor > 0 &&
        _isDigit(raw.codeUnitAt(cursor - 1))) {
      raw = raw.substring(0, cursor - 1) + raw.substring(cursor);
      cursor -= 1;
    }

    return _formatNumericId(raw, cursor);
  }

  TextEditingValue _formatNumericId(String raw, int cursor) {
    final digitsBuf = StringBuffer();
    var digitsBeforeCursor = 0;
    for (var i = 0; i < raw.length; i++) {
      final cu = raw.codeUnitAt(i);
      if (_isDigit(cu)) {
        digitsBuf.writeCharCode(cu);
        if (i < cursor) {
          digitsBeforeCursor++;
        }
      }
    }

    final digitsOnly = digitsBuf.toString();
    if (digitsOnly.isEmpty) {
      return const TextEditingValue(
        text: '',
        selection: TextSelection.collapsed(offset: 0),
      );
    }

    // Los IDs de RandyDesk tienen 9 dígitos; si exceden 9 se limita limpiamente.
    final clamped =
        digitsOnly.length > _maxIdDigits ? digitsOnly.substring(0, _maxIdDigits) : digitsOnly;
    final targetDigitsBeforeCursor = digitsBeforeCursor.clamp(0, clamped.length);

    final buf = StringBuffer();
    var mappedCursor = 0;
    for (var i = 0; i < clamped.length; i++) {
      if (i > 0 && i % 3 == 0) {
        buf.write(' ');
      }
      buf.write(clamped[i]);
      if (i + 1 == targetDigitsBeforeCursor) {
        mappedCursor = buf.length;
      }
    }
    if (targetDigitsBeforeCursor == 0) {
      mappedCursor = 0;
    }

    final formatted = buf.toString();
    return TextEditingValue(
      text: formatted,
      selection: TextSelection.collapsed(offset: mappedCursor.clamp(0, formatted.length)),
    );
  }

  TextEditingValue _formatIpv4(String text, int rawCursor) {
    final buf = StringBuffer();
    var mappedCursor = 0;
    var dotCount = 0;
    var hasColon = false;
    var portDigits = 0;
    var lastCodeUnit = 0;

    for (var i = 0; i < text.length; i++) {
      final cu = text.codeUnitAt(i);
      var accept = false;

      if (buf.length < _maxIpLength) {
        if (_isDigit(cu)) {
          if (!hasColon || portDigits < _maxPortDigits) {
            accept = true;
            if (hasColon) portDigits++;
          }
        } else if (cu == 0x2E /* '.' */) {
          if (buf.isNotEmpty &&
              !hasColon &&
              dotCount < 3 &&
              lastCodeUnit != 0x2E &&
              lastCodeUnit != 0x3A) {
            accept = true;
            dotCount++;
          }
        } else if (cu == 0x3A /* ':' */) {
          if (buf.isNotEmpty &&
              !hasColon &&
              dotCount >= 1 &&
              _isDigit(lastCodeUnit)) {
            accept = true;
            hasColon = true;
          }
        }
      }

      if (accept) {
        buf.writeCharCode(cu);
        lastCodeUnit = cu;
        if (i < rawCursor) {
          mappedCursor = buf.length;
        }
      }
    }

    final formatted = buf.toString();
    if (dotCount == 0) {
      return _formatNumericId(formatted, mappedCursor);
    }

    return TextEditingValue(
      text: formatted,
      selection: TextSelection.collapsed(offset: mappedCursor.clamp(0, formatted.length)),
    );
  }
}

/// Etiqueta corta de códec.
String codecShortLabel(String codec) {
  switch (codec.toLowerCase()) {
    case 'h264':
      return 'H.264';
    case 'jpeg':
      return 'JPEG';
    case 'lz4rgba':
    case 'lz4':
      return 'LZ4';
    default:
      return codec.toUpperCase();
  }
}

/// Formatea marca temporal Unix (s o ms) a texto relativo en español.
String formatRelativeTime(int? timestamp) {
  if (timestamp == null || timestamp <= 0) return 'Nunca';
  final ms = timestamp > 1000000000000 ? timestamp : timestamp * 1000;
  final nowMs = DateTime.now().millisecondsSinceEpoch;
  final diffSec = ((nowMs - ms) / 1000).floor().clamp(0, 1 << 50);
  if (diffSec < 45) return 'Hace un momento';
  final diffMin = diffSec ~/ 60;
  if (diffMin < 60) return 'Hace $diffMin min';
  final diffHr = diffMin ~/ 60;
  if (diffHr < 24) return 'Hace $diffHr h';
  final diffDay = diffHr ~/ 24;
  if (diffDay == 1) return 'Ayer';
  if (diffDay < 30) return 'Hace $diffDay días';
  final diffMonth = diffDay ~/ 30;
  if (diffMonth < 12) return 'Hace $diffMonth mes${diffMonth > 1 ? 'es' : ''}';
  final diffYear = diffMonth ~/ 12;
  return 'Hace $diffYear año${diffYear > 1 ? 's' : ''}';
}

/// Formatea bytes a B / KB / MB / GB / TB.
String formatBytes(int bytes) {
  if (bytes < 0) return '0 B';
  if (bytes < 1024) return '$bytes B';
  const units = ['KB', 'MB', 'GB', 'TB'];
  var val = bytes / 1024.0;
  var idx = 0;
  while (val >= 1024 && idx < units.length - 1) {
    val /= 1024.0;
    idx++;
  }
  return '${val.toStringAsFixed(val >= 100 ? 0 : 1)} ${units[idx]}';
}

/// Formatea número entero con separador de miles estándar.
String formatNumber(int n) {
  final s = n.toString();
  final buf = StringBuffer();
  for (var i = 0; i < s.length; i++) {
    if (i > 0 && (s.length - i) % 3 == 0) buf.write(',');
    buf.write(s[i]);
  }
  return buf.toString();
}

/// Interruptor compacto estilo Obsidian Pro 2.5 (`44x24`).
class ObsidianSwitch extends StatelessWidget {
  const ObsidianSwitch({
    super.key,
    required this.value,
    required this.onChanged,
    this.disabled = false,
  });

  final bool value;
  final ValueChanged<bool> onChanged;
  final bool disabled;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: disabled ? SystemMouseCursors.basic : SystemMouseCursors.click,
      child: GestureDetector(
        onTap: disabled ? null : () => onChanged(!value),
        child: Opacity(
          opacity: disabled ? 0.5 : 1.0,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 180),
            width: 44,
            height: 24,
            padding: const EdgeInsets.all(3),
            decoration: BoxDecoration(
              color: value ? Obsidian.cobalt : Obsidian.elevated,
              borderRadius: BorderRadius.circular(999),
              border: Border.all(
                color: value ? Obsidian.cobaltHover : Obsidian.borderStrong,
              ),
              boxShadow: value
                  ? const [BoxShadow(color: Obsidian.cobaltGlow, blurRadius: 8)]
                  : null,
            ),
            child: AnimatedAlign(
              duration: const Duration(milliseconds: 180),
              curve: Curves.easeOutCubic,
              alignment: value ? Alignment.centerRight : Alignment.centerLeft,
              child: Container(
                width: 16,
                height: 16,
                decoration: const BoxDecoration(
                  color: Obsidian.textStrong,
                  shape: BoxShape.circle,
                  boxShadow: [
                    BoxShadow(color: Color(0x40000000), blurRadius: 3, offset: Offset(0, 1)),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Decoración estándar de input Obsidian Pro 2.5 con anillo de foco Cobalt.
InputDecoration obsidianInputDecoration({
  required String hint,
  Widget? prefixIcon,
  Widget? suffixIcon,
  EdgeInsetsGeometry contentPadding = const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
}) {
  return InputDecoration(
    hintText: hint,
    hintStyle: Obsidian.ui(size: 13, color: Obsidian.textDim),
    filled: true,
    fillColor: Obsidian.canvas,
    isDense: true,
    contentPadding: contentPadding,
    prefixIcon: prefixIcon,
    suffixIcon: suffixIcon,
    enabledBorder: OutlineInputBorder(
      borderRadius: BorderRadius.circular(8),
      borderSide: const BorderSide(color: Obsidian.border),
    ),
    focusedBorder: OutlineInputBorder(
      borderRadius: BorderRadius.circular(8),
      borderSide: const BorderSide(color: Obsidian.cobalt, width: 1.5),
    ),
    errorBorder: OutlineInputBorder(
      borderRadius: BorderRadius.circular(8),
      borderSide: const BorderSide(color: Obsidian.danger),
    ),
    focusedErrorBorder: OutlineInputBorder(
      borderRadius: BorderRadius.circular(8),
      borderSide: const BorderSide(color: Obsidian.danger, width: 1.5),
    ),
    disabledBorder: OutlineInputBorder(
      borderRadius: BorderRadius.circular(8),
      borderSide: const BorderSide(color: Obsidian.border),
    ),
  );
}

/// Modal para agregar o editar un equipo guardado.
class HostEditorDialog extends StatefulWidget {
  const HostEditorDialog({
    super.key,
    this.editingHost,
    this.initialAddress = '',
    required this.onSave,
  });

  final HostItemDto? editingHost;
  final String initialAddress;
  final Future<void> Function({
    String? id,
    required String name,
    required String address,
    required int colorIdx,
  }) onSave;

  @override
  State<HostEditorDialog> createState() => _HostEditorDialogState();
}

class _HostEditorDialogState extends State<HostEditorDialog> {
  late final TextEditingController _nameCtrl;
  late final TextEditingController _addrCtrl;
  late int _colorIdx;
  bool _saving = false;
  String? _error;

  @override
  void initState() {
    super.initState();
    final edit = widget.editingHost;
    _nameCtrl = TextEditingController(text: edit?.name ?? '');
    _addrCtrl = TextEditingController(
      text: edit != null
          ? (edit.displayAddress.isNotEmpty ? edit.displayAddress : edit.address)
          : widget.initialAddress,
    );
    _colorIdx = edit != null
        ? (edit.colorIdx % kHostPalettes.length)
        : (DateTime.now().millisecond % kHostPalettes.length);
  }

  @override
  void dispose() {
    _nameCtrl.dispose();
    _addrCtrl.dispose();
    super.dispose();
  }

  Future<void> _submit() async {
    final cleanAddr = _addrCtrl.text.trim();
    final cleanName = _nameCtrl.text.trim().isEmpty ? cleanAddr : _nameCtrl.text.trim();
    if (cleanAddr.isEmpty) {
      setState(() => _error = 'Ingresa un ID de 9 dígitos o una dirección IP local.');
      return;
    }
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      await widget.onSave(
        id: widget.editingHost?.id,
        name: cleanName,
        address: cleanAddr,
        colorIdx: _colorIdx,
      );
      if (mounted) Navigator.of(context).pop();
    } catch (e) {
      if (mounted) {
        setState(() {
          _error = e.toString();
          _saving = false;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final isEdit = widget.editingHost != null;
    return Dialog(
      backgroundColor: const Color(0x00000000),
      surfaceTintColor: const Color(0x00000000),
      elevation: 0,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 444),
        child: ObsidianSurface(
          radius: 16,
          color: Obsidian.card,
          borderColor: Obsidian.borderStrong,
          shadows: Obsidian.shadowFloating,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              // Cabecera
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 16),
                decoration: const BoxDecoration(
                  border: Border(bottom: BorderSide(color: Obsidian.border)),
                ),
                child: Row(
                  children: [
                    Container(
                      width: 34,
                      height: 34,
                      decoration: BoxDecoration(
                        color: Obsidian.a(Obsidian.cobalt, 0.15),
                        borderRadius: BorderRadius.circular(9),
                        border: Border.all(color: Obsidian.a(Obsidian.cobalt, 0.32)),
                      ),
                      child: const Icon(LucideIcons.monitor, size: 16, color: Obsidian.cobaltLight),
                    ),
                    const SizedBox(width: 12),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            isEdit ? 'Editar equipo' : 'Agregar equipo',
                            style: Obsidian.ui(size: 14.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                          ),
                          const SizedBox(height: 1),
                          Text(
                            'Guarda un acceso directo en tu panel de equipos.',
                            style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
                          ),
                        ],
                      ),
                    ),
                    IconButton(
                      onPressed: () => Navigator.of(context).pop(),
                      icon: const Icon(LucideIcons.x, size: 16, color: Obsidian.textMuted),
                      padding: EdgeInsets.zero,
                      constraints: const BoxConstraints.tightFor(width: 30, height: 30),
                    ),
                  ],
                ),
              ),

              // Formulario
              Padding(
                padding: const EdgeInsets.all(20),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Text(
                      'Nombre del equipo',
                      style: Obsidian.ui(size: 12, weight: FontWeight.w500, color: Obsidian.textSoft),
                    ),
                    const SizedBox(height: 6),
                    TextField(
                      controller: _nameCtrl,
                      autofocus: true,
                      style: Obsidian.ui(size: 13, color: Obsidian.textStrong),
                      decoration: obsidianInputDecoration(hint: 'Ej. PC Oficina, Servidor Principal'),
                      onSubmitted: (_) => _submit(),
                    ),
                    const SizedBox(height: 16),
                    Text(
                      'ID de 9 dígitos o dirección IP',
                      style: Obsidian.ui(size: 12, weight: FontWeight.w500, color: Obsidian.textSoft),
                    ),
                    const SizedBox(height: 6),
                    TextField(
                      controller: _addrCtrl,
                      inputFormatters: const [RemoteIdInputFormatter()],
                      style: Obsidian.mono(size: 13, color: Obsidian.textStrong),
                      decoration: obsidianInputDecoration(hint: 'Ej. 482 910 374 o 192.168.1.50'),
                      onSubmitted: (_) => _submit(),
                    ),
                    const SizedBox(height: 16),
                    Text(
                      'Color de tarjeta',
                      style: Obsidian.ui(size: 12, weight: FontWeight.w500, color: Obsidian.textSoft),
                    ),
                    const SizedBox(height: 8),
                    Row(
                      children: [
                        for (var i = 0; i < kHostPalettes.length; i++) ...[
                          if (i > 0) const SizedBox(width: 10),
                          Tooltip(
                            message: kHostPalettes[i].name,
                            child: MouseRegion(
                              cursor: SystemMouseCursors.click,
                              child: GestureDetector(
                                onTap: () => setState(() => _colorIdx = i),
                                child: AnimatedContainer(
                                  duration: const Duration(milliseconds: 120),
                                  width: 32,
                                  height: 32,
                                  decoration: BoxDecoration(
                                    color: _colorIdx == i
                                        ? kHostPalettes[i].swatch
                                        : Obsidian.a(kHostPalettes[i].swatch, 0.78),
                                    shape: BoxShape.circle,
                                    border: _colorIdx == i
                                        ? Border.all(color: Obsidian.textStrong, width: 2.2)
                                        : Border.all(color: Obsidian.borderSoft),
                                    boxShadow: _colorIdx == i
                                        ? [
                                            BoxShadow(
                                              color: Obsidian.a(kHostPalettes[i].swatch, 0.45),
                                              blurRadius: 10,
                                            ),
                                          ]
                                        : null,
                                  ),
                                  child: _colorIdx == i
                                      ? const Icon(LucideIcons.check, size: 15, color: Obsidian.textStrong)
                                      : null,
                                ),
                              ),
                            ),
                          ),
                        ],
                      ],
                    ),
                    if (_error != null) ...[
                      const SizedBox(height: 12),
                      Container(
                        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                        decoration: BoxDecoration(
                          color: Obsidian.a(Obsidian.danger, 0.10),
                          borderRadius: BorderRadius.circular(8),
                          border: Border.all(color: Obsidian.a(Obsidian.danger, 0.32)),
                        ),
                        child: Text(
                          _error!,
                          style: Obsidian.ui(size: 12, color: Obsidian.dangerLight),
                        ),
                      ),
                    ],
                    const SizedBox(height: 18),
                    Row(
                      mainAxisAlignment: MainAxisAlignment.end,
                      children: [
                        TextButton(
                          onPressed: _saving ? null : () => Navigator.of(context).pop(),
                          style: TextButton.styleFrom(
                            backgroundColor: Obsidian.elevated,
                            foregroundColor: Obsidian.textSoft,
                            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                            shape: RoundedRectangleBorder(
                              borderRadius: BorderRadius.circular(8),
                              side: const BorderSide(color: Obsidian.borderSoft),
                            ),
                          ),
                          child: Text('Cancelar', style: Obsidian.ui(size: 12.5, weight: FontWeight.w500)),
                        ),
                        const SizedBox(width: 8),
                        ElevatedButton(
                          onPressed: _saving ? null : _submit,
                          style: ElevatedButton.styleFrom(
                            backgroundColor: Obsidian.cobalt,
                            foregroundColor: Obsidian.textStrong,
                            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                          ),
                          child: Text(
                            _saving
                                ? 'Guardando...'
                                : (isEdit ? 'Guardar cambios' : 'Guardar equipo'),
                            style: Obsidian.ui(size: 12.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Modal para ingresar contraseña / PIN opcional al iniciar sesión.
class PasswordConnectDialog extends StatefulWidget {
  const PasswordConnectDialog({
    super.key,
    required this.hostTitle,
    required this.hostAddress,
  });

  final String hostTitle;
  final String hostAddress;

  @override
  State<PasswordConnectDialog> createState() => _PasswordConnectDialogState();
}

class _PasswordConnectDialogState extends State<PasswordConnectDialog> {
  final TextEditingController _pwdCtrl = TextEditingController();
  bool _showPassword = false;

  @override
  void dispose() {
    _pwdCtrl.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Dialog(
      backgroundColor: const Color(0x00000000),
      surfaceTintColor: const Color(0x00000000),
      elevation: 0,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 408),
        child: ObsidianSurface(
          radius: 16,
          color: Obsidian.card,
          borderColor: Obsidian.borderStrong,
          shadows: Obsidian.shadowFloating,
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 16),
                decoration: const BoxDecoration(
                  border: Border(bottom: BorderSide(color: Obsidian.border)),
                ),
                child: Row(
                  children: [
                    Container(
                      width: 34,
                      height: 34,
                      decoration: BoxDecoration(
                        color: Obsidian.a(Obsidian.amber, 0.15),
                        borderRadius: BorderRadius.circular(9),
                        border: Border.all(color: Obsidian.a(Obsidian.amber, 0.32)),
                      ),
                      child: const Icon(LucideIcons.lock, size: 16, color: Obsidian.amberLight),
                    ),
                    const SizedBox(width: 12),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            'Conectar con contraseña',
                            style: Obsidian.ui(size: 14.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                          ),
                          const SizedBox(height: 1),
                          Text(
                            '${widget.hostTitle} · ${formatHostAddress(widget.hostAddress)}',
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: Obsidian.mono(size: 11.5, color: Obsidian.textMuted),
                          ),
                        ],
                      ),
                    ),
                    IconButton(
                      onPressed: () => Navigator.of(context).pop(),
                      icon: const Icon(LucideIcons.x, size: 16, color: Obsidian.textMuted),
                      padding: EdgeInsets.zero,
                      constraints: const BoxConstraints.tightFor(width: 30, height: 30),
                    ),
                  ],
                ),
              ),
              Padding(
                padding: const EdgeInsets.all(20),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Text(
                      'Contraseña o PIN del anfitrión',
                      style: Obsidian.ui(size: 12, weight: FontWeight.w500, color: Obsidian.textSoft),
                    ),
                    const SizedBox(height: 6),
                    TextField(
                      controller: _pwdCtrl,
                      autofocus: true,
                      obscureText: !_showPassword,
                      style: Obsidian.ui(size: 13, color: Obsidian.textStrong),
                      decoration: obsidianInputDecoration(
                        hint: 'Déjalo vacío si el equipo no requiere PIN',
                        suffixIcon: IconButton(
                          onPressed: () => setState(() => _showPassword = !_showPassword),
                          icon: Icon(
                            _showPassword ? LucideIcons.eyeOff : LucideIcons.eye,
                            size: 16,
                            color: Obsidian.textDim,
                          ),
                        ),
                      ),
                      onSubmitted: (_) => Navigator.of(context).pop(_pwdCtrl.text),
                    ),
                    const SizedBox(height: 18),
                    Row(
                      mainAxisAlignment: MainAxisAlignment.end,
                      children: [
                        TextButton(
                          onPressed: () => Navigator.of(context).pop(),
                          style: TextButton.styleFrom(
                            backgroundColor: Obsidian.elevated,
                            foregroundColor: Obsidian.textSoft,
                            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                            shape: RoundedRectangleBorder(
                              borderRadius: BorderRadius.circular(8),
                              side: const BorderSide(color: Obsidian.borderSoft),
                            ),
                          ),
                          child: Text('Cancelar', style: Obsidian.ui(size: 12.5, weight: FontWeight.w500)),
                        ),
                        const SizedBox(width: 8),
                        ElevatedButton(
                          onPressed: () => Navigator.of(context).pop(_pwdCtrl.text),
                          style: ElevatedButton.styleFrom(
                            backgroundColor: Obsidian.cobalt,
                            foregroundColor: Obsidian.textStrong,
                            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                          ),
                          child: Text(
                            'Conectar ahora',
                            style: Obsidian.ui(size: 12.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
