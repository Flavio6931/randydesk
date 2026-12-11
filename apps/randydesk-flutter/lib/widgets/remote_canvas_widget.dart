import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'package:path/path.dart' as p;

import '../ffi/keymap_flutter.dart';
import '../ffi/native_platform.dart';
import '../ffi/randydesk_bridge.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';

/// Mapea el cursor CSS devuelto por el host (`SessionStateDto.cursor`) a `SystemMouseCursor`.
SystemMouseCursor cursorFromCss(String css) {
  switch (css) {
    case 'pointer':
      return SystemMouseCursors.click;
    case 'text':
      return SystemMouseCursors.text;
    case 'crosshair':
      return SystemMouseCursors.precise;
    case 'move':
      return SystemMouseCursors.move;
    case 'grab':
      return SystemMouseCursors.grab;
    case 'grabbing':
      return SystemMouseCursors.grabbing;
    case 'ew-resize':
      return SystemMouseCursors.resizeLeftRight;
    case 'ns-resize':
      return SystemMouseCursors.resizeUpDown;
    case 'nesw-resize':
      return SystemMouseCursors.resizeUpRightDownLeft;
    case 'nwse-resize':
      return SystemMouseCursors.resizeUpLeftDownRight;
    case 'not-allowed':
      return SystemMouseCursors.forbidden;
    case 'wait':
      return SystemMouseCursors.wait;
    case 'progress':
      return SystemMouseCursors.progress;
    case 'none':
      return SystemMouseCursors.none;
    default:
      return SystemMouseCursors.basic;
  }
}

/// Lienzo remoto basado en textura externa Flutter (`randydesk/texture`) con reenvío de
/// ratón, rueda natural, teclado AltGr-safe y arrastrar/soltar por coordenadas exactas.
class RemoteCanvasWidget extends StatefulWidget {
  const RemoteCanvasWidget({
    super.key,
    required this.sessionId,
    required this.bridge,
    required this.nativePlatform,
    required this.isConnected,
    required this.remoteWidth,
    required this.remoteHeight,
    required this.cursorCss,
    required this.zoomFit,
    required this.viewOnly,
    required this.canCaptureKeyboard,
    required this.fileDrawerOpen,
    required this.remoteBrowseDir,
    required this.onToast,
    this.onCanvasInteract,
  });

  final String sessionId;
  final RandyDeskBridge bridge;
  final NativePlatform nativePlatform;
  final bool isConnected;
  final int remoteWidth;
  final int remoteHeight;
  final String cursorCss;
  final bool zoomFit;
  final bool viewOnly;
  final bool canCaptureKeyboard;
  final bool fileDrawerOpen;
  final String remoteBrowseDir;
  final ToastCallback onToast;
  final VoidCallback? onCanvasInteract;

  @override
  State<RemoteCanvasWidget> createState() => _RemoteCanvasWidgetState();
}

class _RemoteCanvasWidgetState extends State<RemoteCanvasWidget> {
  final FocusNode _focusNode = FocusNode(debugLabel: 'RemoteCanvasFocus');
  final GlobalKey _videoKey = GlobalKey(debugLabel: 'RemoteVideoSurface');
  final GlobalKey _stageKey = GlobalKey(debugLabel: 'RemoteStageBounds');
  final ScrollController _hScrollCtrl = ScrollController();
  final ScrollController _vScrollCtrl = ScrollController();

  int? _textureId;
  String? _registeredSessionId;
  StreamSubscription<DroppedFilesEvent>? _dropSub;
  int _pressedButtonsMask = 0;
  int _lastMoveMicros = 0;

  @override
  void initState() {
    super.initState();
    _registerSessionTexture(widget.sessionId);
    _dropSub = widget.nativePlatform.onFilesDropped.listen(_handleFilesDropped);
    if (widget.canCaptureKeyboard) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _syncKeyboardFocus());
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    WidgetsBinding.instance.addPostFrameCallback((_) => _syncKeyboardFocus());
  }

  @override
  void didUpdateWidget(covariant RemoteCanvasWidget oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.sessionId != widget.sessionId) {
      _releasePressedButtons();
      _unregisterSessionTexture();
      _registerSessionTexture(widget.sessionId);
    }
    if ((oldWidget.viewOnly != widget.viewOnly && widget.viewOnly) ||
        (oldWidget.isConnected && !widget.isConnected)) {
      _releasePressedButtons();
    }
    if (oldWidget.canCaptureKeyboard != widget.canCaptureKeyboard) {
      WidgetsBinding.instance.addPostFrameCallback((_) => _syncKeyboardFocus());
    }
  }

  @override
  void dispose() {
    _dropSub?.cancel();
    _releasePressedButtons();
    _unregisterSessionTexture();
    _focusNode.dispose();
    _hScrollCtrl.dispose();
    _vScrollCtrl.dispose();
    super.dispose();
  }

  Future<void> _registerSessionTexture(String sid) async {
    _registeredSessionId = sid;
    try {
      final id = await widget.nativePlatform.registerTexture(sid);
      if (!mounted || _registeredSessionId != sid) {
        if (id != null && _registeredSessionId != sid) {
          unawaited(widget.nativePlatform.unregisterTexture(sid));
        }
        return;
      }
      setState(() => _textureId = id);
    } catch (_) {
      // Ignorar si el registro ocurre durante el cierre de la pestaña.
    }
  }

  void _unregisterSessionTexture() {
    final sid = _registeredSessionId;
    _registeredSessionId = null;
    _textureId = null;
    if (sid != null) {
      unawaited(widget.nativePlatform.unregisterTexture(sid));
    }
  }

  void _syncKeyboardFocus() {
    if (!mounted) return;
    final activeTab = TickerMode.valuesOf(context).enabled;
    if (widget.canCaptureKeyboard && activeTab) {
      if (!_focusNode.hasFocus) {
        _focusNode.requestFocus();
      }
    } else if (_focusNode.hasFocus) {
      _focusNode.unfocus();
    }
  }

  /// Convierte una posición global en DIPs lógicos a coordenadas normalizadas `[0.0, 1.0]`
  /// respecto al rectángulo exacto del video (descontando letterboxing o desplazamiento 1:1).
  Offset? _globalPosToNorm(Offset globalPos) {
    final box = _videoKey.currentContext?.findRenderObject() as RenderBox?;
    if (box == null || !box.hasSize || box.size.width <= 0 || box.size.height <= 0) {
      return null;
    }
    final local = box.globalToLocal(globalPos);
    final x = (local.dx / box.size.width).clamp(0.0, 1.0);
    final y = (local.dy / box.size.height).clamp(0.0, 1.0);
    return Offset(x, y);
  }

  bool _isPointInsideStage(Offset globalPos) {
    final stageBox = _stageKey.currentContext?.findRenderObject() as RenderBox?;
    if (stageBox == null || !stageBox.hasSize) return false;
    final local = stageBox.globalToLocal(globalPos);
    return local.dx >= 0 &&
        local.dy >= 0 &&
        local.dx <= stageBox.size.width &&
        local.dy <= stageBox.size.height;
  }

  void _emitMouseMove(Offset globalPos, {bool force = false}) {
    if (!widget.isConnected || widget.viewOnly) return;
    final norm = _globalPosToNorm(globalPos);
    if (norm == null) return;
    if (!force) {
      final nowMicros = DateTime.now().microsecondsSinceEpoch;
      if (nowMicros - _lastMoveMicros < 10000) return;
      _lastMoveMicros = nowMicros;
    }
    widget.bridge.sessionMouseMove(widget.sessionId, norm.dx, norm.dy);
  }

  void _syncButtonMask(int nextMask, Offset globalPos) {
    if (!widget.isConnected || widget.viewOnly) return;
    final changed = _pressedButtonsMask ^ nextMask;
    if (changed == 0) return;

    final norm = _globalPosToNorm(globalPos);
    if (norm != null) {
      widget.bridge.sessionMouseMove(widget.sessionId, norm.dx, norm.dy);
    }

    const maskMap = <(int, int)>[
      (kPrimaryMouseButton, 0),
      (kMiddleMouseButton, 1),
      (kSecondaryMouseButton, 2),
      (kBackMouseButton, 3),
      (kForwardMouseButton, 4),
    ];
    for (final (bit, code) in maskMap) {
      if ((changed & bit) != 0) {
        final down = (nextMask & bit) != 0;
        widget.bridge.sessionMouseButton(widget.sessionId, code, down);
      }
    }
    _pressedButtonsMask = nextMask;
  }

  void _releasePressedButtons() {
    if (_pressedButtonsMask == 0) return;
    const maskMap = <(int, int)>[
      (kPrimaryMouseButton, 0),
      (kMiddleMouseButton, 1),
      (kSecondaryMouseButton, 2),
      (kBackMouseButton, 3),
      (kForwardMouseButton, 4),
    ];
    for (final (bit, code) in maskMap) {
      if ((_pressedButtonsMask & bit) != 0) {
        widget.bridge.sessionMouseButton(widget.sessionId, code, false);
      }
    }
    _pressedButtonsMask = 0;
  }

  void _handlePointerDown(PointerDownEvent event) {
    widget.onCanvasInteract?.call();
    if (widget.canCaptureKeyboard && !_focusNode.hasFocus) {
      _focusNode.requestFocus();
    }
    _syncButtonMask(event.buttons, event.position);
  }

  void _handlePointerMove(PointerMoveEvent event) {
    if (!widget.isConnected || widget.viewOnly) return;
    if (event.buttons != _pressedButtonsMask) {
      _syncButtonMask(event.buttons, event.position);
    } else {
      _emitMouseMove(event.position);
    }
  }

  void _handlePointerUp(PointerUpEvent event) {
    _syncButtonMask(event.buttons, event.position);
  }

  void _handlePointerCancel(PointerCancelEvent event) {
    _releasePressedButtons();
  }

  void _handlePointerHover(PointerHoverEvent event) {
    _emitMouseMove(event.position);
  }

  void _handlePointerSignal(PointerSignalEvent event) {
    if (event is! PointerScrollEvent || !widget.isConnected || widget.viewOnly) {
      return;
    }
    GestureBinding.instance.pointerSignalResolver.register(event, (resolved) {
      if (resolved is! PointerScrollEvent) return;
      double scaleAxis(double raw) {
        if (raw == 0 || !raw.isFinite) return 0;
        final scaled = (raw * 1.2).roundToDouble();
        return scaled == 0 ? raw.sign : scaled;
      }

      final dx = scaleAxis(resolved.scrollDelta.dx);
      final dy = scaleAxis(resolved.scrollDelta.dy);
      if (dx != 0 || dy != 0) {
        widget.bridge.sessionMouseWheel(widget.sessionId, dx, dy);
      }
    });
  }

  KeyEventResult _handleKeyEvent(FocusNode node, KeyEvent event) {
    if (!widget.isConnected || !widget.canCaptureKeyboard) {
      return KeyEventResult.ignored;
    }
    if (isLocalOnlyKey(event.physicalKey, event.logicalKey)) {
      return KeyEventResult.ignored;
    }

    final dom = flutterKeyToDom(event);
    if (dom == null) return KeyEventResult.ignored;

    if (event is KeyRepeatEvent && isLockKeyCode(dom.code)) {
      return KeyEventResult.handled;
    }

    final pressed = event is KeyDownEvent || event is KeyRepeatEvent;
    final hw = HardwareKeyboard.instance;
    final ctrl = hw.isControlPressed;
    final alt = hw.isAltPressed || hw.isLogicalKeyPressed(LogicalKeyboardKey.altGraph);
    final shift = hw.isShiftPressed;
    final meta = hw.isMetaPressed;

    // Nunca reenviar la combinación de recorte local `Win+Shift+S`.
    if (pressed && meta && shift && dom.code == 'KeyS') {
      return KeyEventResult.ignored;
    }

    widget.bridge.sessionKeyEvent(
      widget.sessionId,
      dom.code,
      dom.key,
      pressed,
      ctrl: ctrl,
      alt: alt,
      shift: shift,
      meta: meta,
    );
    return KeyEventResult.handled;
  }

  Future<void> _handleFilesDropped(DroppedFilesEvent ev) async {
    if (!mounted || !TickerMode.valuesOf(context).enabled) return;
    if (!widget.isConnected || widget.viewOnly || ev.paths.isEmpty) return;

    final dropPoint = Offset(ev.x, ev.y);
    if (!_isPointInsideStage(dropPoint)) return;

    final useDrawerDir = widget.fileDrawerOpen && widget.remoteBrowseDir.trim().isNotEmpty;
    final norm = useDrawerDir ? null : _globalPosToNorm(dropPoint);
    final targetDir = useDrawerDir ? widget.remoteBrowseDir.trim() : null;

    final label = ev.paths.length == 1
        ? (p.basename(ev.paths.first).isEmpty ? 'archivo' : p.basename(ev.paths.first))
        : '${ev.paths.length} archivos';

    widget.onToast(
      ToastKind.info,
      targetDir != null
          ? 'Enviando $label a $targetDir...'
          : 'Enviando $label a la ubicación abierta en remoto...',
    );

    try {
      final saved = await widget.bridge.uploadDroppedFiles(
        widget.sessionId,
        ev.paths,
        remoteDir: targetDir,
        xNorm: norm?.dx,
        yNorm: norm?.dy,
      );
      if (!mounted) return;
      if (saved.length == 1) {
        widget.onToast(ToastKind.success, 'Archivo enviado: ${saved.first}');
      } else {
        widget.onToast(ToastKind.success, '${saved.length} archivos enviados al equipo remoto.');
      }
    } catch (err) {
      if (!mounted) return;
      final msg = err.toString();
      if (!msg.toLowerCase().contains('cancel')) {
        widget.onToast(ToastKind.error, 'Error al enviar archivo(s): $msg');
      }
    }
  }

  Widget _buildVideoSurface(double width, double height) {
    final texId = _textureId;
    return Container(
      key: _videoKey,
      width: width,
      height: height,
      decoration: const BoxDecoration(
        color: Color(0xFF000000),
        boxShadow: Obsidian.shadowGlass,
      ),
      child: texId != null
          ? Texture(textureId: texId, filterQuality: FilterQuality.medium)
          : const SizedBox.expand(),
    );
  }

  @override
  Widget build(BuildContext context) {
    final cursor = cursorFromCss(widget.cursorCss);

    return Focus(
      focusNode: _focusNode,
      autofocus: widget.canCaptureKeyboard,
      canRequestFocus: widget.canCaptureKeyboard,
      skipTraversal: !widget.canCaptureKeyboard,
      descendantsAreFocusable: false,
      onKeyEvent: _handleKeyEvent,
      child: Container(
        key: _stageKey,
        color: const Color(0xFF07090D),
        child: LayoutBuilder(
          builder: (context, constraints) {
            final availW = constraints.maxWidth;
            final availH = constraints.maxHeight;
            final fw = widget.remoteWidth > 0 ? widget.remoteWidth.toDouble() : availW;
            final fh = widget.remoteHeight > 0 ? widget.remoteHeight.toDouble() : availH;

            Widget interactiveSurface(double drawW, double drawH) {
              return MouseRegion(
                cursor: cursor,
                child: Listener(
                  behavior: HitTestBehavior.opaque,
                  onPointerDown: _handlePointerDown,
                  onPointerMove: _handlePointerMove,
                  onPointerUp: _handlePointerUp,
                  onPointerCancel: _handlePointerCancel,
                  onPointerHover: _handlePointerHover,
                  onPointerSignal: _handlePointerSignal,
                  child: _buildVideoSurface(drawW, drawH),
                ),
              );
            }

            if (widget.zoomFit) {
              final ratio = (fw > 0 && fh > 0 && availW > 0 && availH > 0)
                  ? math.min(availW / fw, availH / fh)
                  : 1.0;
              final drawW = math.max(1.0, fw * ratio);
              final drawH = math.max(1.0, fh * ratio);
              return MouseRegion(
                cursor: cursor,
                child: Listener(
                  behavior: HitTestBehavior.opaque,
                  onPointerDown: _handlePointerDown,
                  onPointerMove: _handlePointerMove,
                  onPointerUp: _handlePointerUp,
                  onPointerCancel: _handlePointerCancel,
                  onPointerHover: _handlePointerHover,
                  onPointerSignal: _handlePointerSignal,
                  child: SizedBox.expand(
                    child: Center(child: _buildVideoSurface(drawW, drawH)),
                  ),
                ),
              );
            }

            // Modo 1:1 original scrollable (centrado si cabe en pantalla).
            final drawW = math.max(1.0, fw);
            final drawH = math.max(1.0, fh);
            return Scrollbar(
              controller: _vScrollCtrl,
              thumbVisibility: drawH > availH,
              child: SingleChildScrollView(
                controller: _vScrollCtrl,
                scrollDirection: Axis.vertical,
                child: Scrollbar(
                  controller: _hScrollCtrl,
                  thumbVisibility: drawW > availW,
                  notificationPredicate: (n) => n.depth == 0,
                  child: SingleChildScrollView(
                    controller: _hScrollCtrl,
                    scrollDirection: Axis.horizontal,
                    child: ConstrainedBox(
                      constraints: BoxConstraints(minWidth: availW, minHeight: availH),
                      child: Center(child: interactiveSurface(drawW, drawH)),
                    ),
                  ),
                ),
              ),
            );
          },
        ),
      ),
    );
  }
}
