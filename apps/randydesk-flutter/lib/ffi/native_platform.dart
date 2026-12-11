import 'dart:async';
import 'package:flutter/services.dart';

/// Evento de archivos soltados sobre la ventana nativa desde `WM_DROPFILES`.
class DroppedFilesEvent {
  const DroppedFilesEvent({
    required this.paths,
    required this.x,
    required this.y,
  });

  final List<String> paths;
  final double x;
  final double y;
}

/// Puente hacia el runner Win32 (`MethodChannel("randydesk/native")` y `MethodChannel("randydesk/texture")`).
class NativePlatform {
  NativePlatform() {
    _native.setMethodCallHandler(_handleNativeCall);
  }

  static const MethodChannel _native = MethodChannel('randydesk/native');
  static const MethodChannel _texture = MethodChannel('randydesk/texture');

  final StreamController<bool> _maximizedCtrl = StreamController<bool>.broadcast();
  final StreamController<bool> _focusCtrl = StreamController<bool>.broadcast();
  final StreamController<void> _closeRequestedCtrl = StreamController<void>.broadcast();
  final StreamController<String> _trayActionCtrl = StreamController<String>.broadcast();
  final StreamController<DroppedFilesEvent> _filesDroppedCtrl =
      StreamController<DroppedFilesEvent>.broadcast();

  Stream<bool> get onWindowMaximizedChanged => _maximizedCtrl.stream;
  Stream<bool> get onWindowFocusChanged => _focusCtrl.stream;
  Stream<void> get onCloseRequested => _closeRequestedCtrl.stream;
  Stream<String> get onTrayAction => _trayActionCtrl.stream;
  Stream<DroppedFilesEvent> get onFilesDropped => _filesDroppedCtrl.stream;

  Future<dynamic> _handleNativeCall(MethodCall call) async {
    final args = call.arguments;
    switch (call.method) {
      case 'onWindowMaximizedChanged':
        if (args is Map && args['maximized'] is bool) {
          _maximizedCtrl.add(args['maximized'] as bool);
        }
        break;
      case 'onWindowFocusChanged':
        if (args is Map && args['focused'] is bool) {
          _focusCtrl.add(args['focused'] as bool);
        }
        break;
      case 'onCloseRequested':
        _closeRequestedCtrl.add(null);
        break;
      case 'onTrayAction':
        if (args is Map && args['action'] is String) {
          _trayActionCtrl.add(args['action'] as String);
        }
        break;
      case 'onFilesDropped':
        if (args is Map) {
          final rawPaths = args['paths'];
          final paths = rawPaths is List
              ? rawPaths.whereType<String>().toList()
              : <String>[];
          final x = (args['x'] is num) ? (args['x'] as num).toDouble() : 0.0;
          final y = (args['y'] is num) ? (args['y'] as num).toDouble() : 0.0;
          if (paths.isNotEmpty) {
            _filesDroppedCtrl.add(DroppedFilesEvent(paths: paths, x: x, y: y));
          }
        }
        break;
    }
    return null;
  }

  // ==================== Ventana / Bandeja / Diálogos ====================

  Future<void> startDrag() => _native.invokeMethod<void>('startDrag');

  Future<void> minimize() => _native.invokeMethod<void>('minimize');

  Future<bool> toggleMaximize() async {
    final res = await _native.invokeMethod<bool>('toggleMaximize');
    return res ?? false;
  }

  Future<bool> isMaximized() async {
    final res = await _native.invokeMethod<bool>('isMaximized');
    return res ?? false;
  }

  Future<void> setFullscreen(bool fullscreen) =>
      _native.invokeMethod<void>('setFullscreen', {'fullscreen': fullscreen});

  Future<void> hideToTray() => _native.invokeMethod<void>('hideToTray');

  Future<void> showWindow() => _native.invokeMethod<void>('showWindow');

  Future<void> exitApp() => _native.invokeMethod<void>('exitApp');

  Future<void> setMinimizeToTray(bool enabled) =>
      _native.invokeMethod<void>('setMinimizeToTray', {'enabled': enabled});

  Future<List<String>> pickUploadFiles() async {
    final res = await _native.invokeMethod<List<dynamic>>('pickUploadFiles');
    return res?.whereType<String>().toList() ?? <String>[];
  }

  Future<String?> pickSaveFile(String defaultName) =>
      _native.invokeMethod<String?>('pickSaveFile', {'defaultName': defaultName});

  // ==================== Textura externa RGBA ====================

  Future<int?> registerTexture(String sessionId) =>
      _texture.invokeMethod<int>('registerTexture', {'sessionId': sessionId});

  Future<void> unregisterTexture(String sessionId) =>
      _texture.invokeMethod<void>('unregisterTexture', {'sessionId': sessionId});

  void dispose() {
    _maximizedCtrl.close();
    _focusCtrl.close();
    _closeRequestedCtrl.close();
    _trayActionCtrl.close();
    _filesDroppedCtrl.close();
  }
}
