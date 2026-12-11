/// Traducción de teclas Flutter (`PhysicalKeyboardKey` / `LogicalKeyboardKey`) al formato DOM `(code, key)`
/// que consume `randydesk-core` (`map_dom_key_event`).
library;

import 'package:flutter/services.dart';

/// Resultado de traducir un evento de teclado Flutter.
class DomKey {
  const DomKey(this.code, this.key);

  /// Equivalente a `KeyboardEvent.code` (`"KeyA"`, `"ShiftLeft"`, `"ArrowUp"`...).
  final String code;

  /// Equivalente a `KeyboardEvent.key` (carácter imprimible o nombre `"Enter"`).
  final String key;
}

/// Tabla física → `KeyboardEvent.code` (estándar W3C).
final Map<PhysicalKeyboardKey, String> _physicalToDomCode = <PhysicalKeyboardKey, String>{
  // Letras
  PhysicalKeyboardKey.keyA: 'KeyA',
  PhysicalKeyboardKey.keyB: 'KeyB',
  PhysicalKeyboardKey.keyC: 'KeyC',
  PhysicalKeyboardKey.keyD: 'KeyD',
  PhysicalKeyboardKey.keyE: 'KeyE',
  PhysicalKeyboardKey.keyF: 'KeyF',
  PhysicalKeyboardKey.keyG: 'KeyG',
  PhysicalKeyboardKey.keyH: 'KeyH',
  PhysicalKeyboardKey.keyI: 'KeyI',
  PhysicalKeyboardKey.keyJ: 'KeyJ',
  PhysicalKeyboardKey.keyK: 'KeyK',
  PhysicalKeyboardKey.keyL: 'KeyL',
  PhysicalKeyboardKey.keyM: 'KeyM',
  PhysicalKeyboardKey.keyN: 'KeyN',
  PhysicalKeyboardKey.keyO: 'KeyO',
  PhysicalKeyboardKey.keyP: 'KeyP',
  PhysicalKeyboardKey.keyQ: 'KeyQ',
  PhysicalKeyboardKey.keyR: 'KeyR',
  PhysicalKeyboardKey.keyS: 'KeyS',
  PhysicalKeyboardKey.keyT: 'KeyT',
  PhysicalKeyboardKey.keyU: 'KeyU',
  PhysicalKeyboardKey.keyV: 'KeyV',
  PhysicalKeyboardKey.keyW: 'KeyW',
  PhysicalKeyboardKey.keyX: 'KeyX',
  PhysicalKeyboardKey.keyY: 'KeyY',
  PhysicalKeyboardKey.keyZ: 'KeyZ',
  // Dígitos
  PhysicalKeyboardKey.digit1: 'Digit1',
  PhysicalKeyboardKey.digit2: 'Digit2',
  PhysicalKeyboardKey.digit3: 'Digit3',
  PhysicalKeyboardKey.digit4: 'Digit4',
  PhysicalKeyboardKey.digit5: 'Digit5',
  PhysicalKeyboardKey.digit6: 'Digit6',
  PhysicalKeyboardKey.digit7: 'Digit7',
  PhysicalKeyboardKey.digit8: 'Digit8',
  PhysicalKeyboardKey.digit9: 'Digit9',
  PhysicalKeyboardKey.digit0: 'Digit0',
  // Control / edición
  PhysicalKeyboardKey.enter: 'Enter',
  PhysicalKeyboardKey.escape: 'Escape',
  PhysicalKeyboardKey.backspace: 'Backspace',
  PhysicalKeyboardKey.tab: 'Tab',
  PhysicalKeyboardKey.space: 'Space',
  PhysicalKeyboardKey.minus: 'Minus',
  PhysicalKeyboardKey.equal: 'Equal',
  PhysicalKeyboardKey.bracketLeft: 'BracketLeft',
  PhysicalKeyboardKey.bracketRight: 'BracketRight',
  PhysicalKeyboardKey.backslash: 'Backslash',
  PhysicalKeyboardKey.semicolon: 'Semicolon',
  PhysicalKeyboardKey.quote: 'Quote',
  PhysicalKeyboardKey.backquote: 'Backquote',
  PhysicalKeyboardKey.comma: 'Comma',
  PhysicalKeyboardKey.period: 'Period',
  PhysicalKeyboardKey.slash: 'Slash',
  PhysicalKeyboardKey.intlBackslash: 'IntlBackslash',
  PhysicalKeyboardKey.capsLock: 'CapsLock',
  PhysicalKeyboardKey.contextMenu: 'ContextMenu',
  // Teclas de función
  PhysicalKeyboardKey.f1: 'F1',
  PhysicalKeyboardKey.f2: 'F2',
  PhysicalKeyboardKey.f3: 'F3',
  PhysicalKeyboardKey.f4: 'F4',
  PhysicalKeyboardKey.f5: 'F5',
  PhysicalKeyboardKey.f6: 'F6',
  PhysicalKeyboardKey.f7: 'F7',
  PhysicalKeyboardKey.f8: 'F8',
  PhysicalKeyboardKey.f9: 'F9',
  PhysicalKeyboardKey.f10: 'F10',
  PhysicalKeyboardKey.f11: 'F11',
  PhysicalKeyboardKey.f12: 'F12',
  // Bloque de navegación
  PhysicalKeyboardKey.printScreen: 'PrintScreen',
  PhysicalKeyboardKey.scrollLock: 'ScrollLock',
  PhysicalKeyboardKey.pause: 'Pause',
  PhysicalKeyboardKey.insert: 'Insert',
  PhysicalKeyboardKey.home: 'Home',
  PhysicalKeyboardKey.pageUp: 'PageUp',
  PhysicalKeyboardKey.delete: 'Delete',
  PhysicalKeyboardKey.end: 'End',
  PhysicalKeyboardKey.pageDown: 'PageDown',
  PhysicalKeyboardKey.arrowRight: 'ArrowRight',
  PhysicalKeyboardKey.arrowLeft: 'ArrowLeft',
  PhysicalKeyboardKey.arrowDown: 'ArrowDown',
  PhysicalKeyboardKey.arrowUp: 'ArrowUp',
  // Teclado numérico
  PhysicalKeyboardKey.numLock: 'NumLock',
  PhysicalKeyboardKey.numpadDivide: 'NumpadDivide',
  PhysicalKeyboardKey.numpadMultiply: 'NumpadMultiply',
  PhysicalKeyboardKey.numpadSubtract: 'NumpadSubtract',
  PhysicalKeyboardKey.numpadAdd: 'NumpadAdd',
  PhysicalKeyboardKey.numpadEnter: 'NumpadEnter',
  PhysicalKeyboardKey.numpad1: 'Numpad1',
  PhysicalKeyboardKey.numpad2: 'Numpad2',
  PhysicalKeyboardKey.numpad3: 'Numpad3',
  PhysicalKeyboardKey.numpad4: 'Numpad4',
  PhysicalKeyboardKey.numpad5: 'Numpad5',
  PhysicalKeyboardKey.numpad6: 'Numpad6',
  PhysicalKeyboardKey.numpad7: 'Numpad7',
  PhysicalKeyboardKey.numpad8: 'Numpad8',
  PhysicalKeyboardKey.numpad9: 'Numpad9',
  PhysicalKeyboardKey.numpad0: 'Numpad0',
  PhysicalKeyboardKey.numpadDecimal: 'NumpadDecimal',
  // Modificadores
  PhysicalKeyboardKey.controlLeft: 'ControlLeft',
  PhysicalKeyboardKey.shiftLeft: 'ShiftLeft',
  PhysicalKeyboardKey.altLeft: 'AltLeft',
  PhysicalKeyboardKey.metaLeft: 'MetaLeft',
  PhysicalKeyboardKey.controlRight: 'ControlRight',
  PhysicalKeyboardKey.shiftRight: 'ShiftRight',
  PhysicalKeyboardKey.altRight: 'AltRight',
  PhysicalKeyboardKey.metaRight: 'MetaRight',
};

/// Tabla lógica (teclas con nombre) → `KeyboardEvent.key`.
final Map<LogicalKeyboardKey, String> _logicalNamed = <LogicalKeyboardKey, String>{
  LogicalKeyboardKey.enter: 'Enter',
  LogicalKeyboardKey.numpadEnter: 'Enter',
  LogicalKeyboardKey.tab: 'Tab',
  LogicalKeyboardKey.space: ' ',
  LogicalKeyboardKey.backspace: 'Backspace',
  LogicalKeyboardKey.escape: 'Escape',
  LogicalKeyboardKey.delete: 'Delete',
  LogicalKeyboardKey.insert: 'Insert',
  LogicalKeyboardKey.home: 'Home',
  LogicalKeyboardKey.end: 'End',
  LogicalKeyboardKey.pageUp: 'PageUp',
  LogicalKeyboardKey.pageDown: 'PageDown',
  LogicalKeyboardKey.arrowUp: 'ArrowUp',
  LogicalKeyboardKey.arrowDown: 'ArrowDown',
  LogicalKeyboardKey.arrowLeft: 'ArrowLeft',
  LogicalKeyboardKey.arrowRight: 'ArrowRight',
  LogicalKeyboardKey.capsLock: 'CapsLock',
  LogicalKeyboardKey.numLock: 'NumLock',
  LogicalKeyboardKey.scrollLock: 'ScrollLock',
  LogicalKeyboardKey.printScreen: 'PrintScreen',
  LogicalKeyboardKey.pause: 'Pause',
  LogicalKeyboardKey.shiftLeft: 'Shift',
  LogicalKeyboardKey.shiftRight: 'Shift',
  LogicalKeyboardKey.controlLeft: 'Control',
  LogicalKeyboardKey.controlRight: 'Control',
  LogicalKeyboardKey.altLeft: 'Alt',
  LogicalKeyboardKey.altRight: 'Alt',
  LogicalKeyboardKey.altGraph: 'AltGraph',
  LogicalKeyboardKey.metaLeft: 'Meta',
  LogicalKeyboardKey.metaRight: 'Meta',
  LogicalKeyboardKey.contextMenu: 'ContextMenu',
  LogicalKeyboardKey.f1: 'F1',
  LogicalKeyboardKey.f2: 'F2',
  LogicalKeyboardKey.f3: 'F3',
  LogicalKeyboardKey.f4: 'F4',
  LogicalKeyboardKey.f5: 'F5',
  LogicalKeyboardKey.f6: 'F6',
  LogicalKeyboardKey.f7: 'F7',
  LogicalKeyboardKey.f8: 'F8',
  LogicalKeyboardKey.f9: 'F9',
  LogicalKeyboardKey.f10: 'F10',
  LogicalKeyboardKey.f11: 'F11',
  LogicalKeyboardKey.f12: 'F12',
};

/// `true` si la tecla es `Bloq Mayús` / `Bloq Num` / `Bloq Despl` (el evento repetido debe suprimirse).
bool isLockKeyCode(String code) =>
    code == 'CapsLock' || code == 'NumLock' || code == 'ScrollLock';

/// `true` si la tecla debe quedarse siempre en el equipo local del técnico (capturas de pantalla).
bool isLocalOnlyKey(PhysicalKeyboardKey physical, LogicalKeyboardKey logical) =>
    physical == PhysicalKeyboardKey.printScreen ||
    logical == LogicalKeyboardKey.printScreen;

/// Traduce un [PhysicalKeyboardKey] a `KeyboardEvent.code`; cadena vacía si no hay equivalente.
String physicalKeyToDomCode(PhysicalKeyboardKey physical) =>
    _physicalToDomCode[physical] ?? '';

/// Convierte un evento Flutter en `(code, key)` DOM.
///
/// Devuelve `null` para `PrintScreen` (permanece local) o si no hay ni `code` ni `key` utilizables.
DomKey? flutterKeyToDom(KeyEvent event) {
  if (isLocalOnlyKey(event.physicalKey, event.logicalKey)) return null;

  final code = physicalKeyToDomCode(event.physicalKey);

  final ch = event.character;
  String key;
  if (ch != null && ch.isNotEmpty && !_isAllControl(ch)) {
    key = ch;
  } else {
    key = _logicalNamed[event.logicalKey] ?? _labelFallback(event.logicalKey);
  }

  if (code.isEmpty && key.isEmpty) return null;
  return DomKey(code, key);
}

bool _isAllControl(String s) {
  for (final r in s.runes) {
    if (r >= 0x20 && r != 0x7F) return false;
  }
  return true;
}

String _labelFallback(LogicalKeyboardKey logical) {
  final label = logical.keyLabel;
  if (label.isEmpty) return '';
  // Letras con Ctrl pulsado: el estándar DOM entrega minúscula salvo Shift.
  return label.runes.length == 1 ? label.toLowerCase() : '';
}
