import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';
import 'package:ffi/ffi.dart';
import 'package:path/path.dart' as p;
import '../models/dtos.dart';

// =============================================================================
// Firmas nativas C ABI (`crates/randydesk-ffi/include/randydesk_ffi.h`)
// =============================================================================

typedef _FreeStringC = Void Function(Pointer<Utf8> ptr);
typedef _FreeStringDart = void Function(Pointer<Utf8> ptr);

typedef _InitC = Int32 Function();
typedef _InitDart = int Function();

typedef _ShutdownC = Void Function();
typedef _ShutdownDart = void Function();

typedef _InvokeC = Pointer<Utf8> Function(Pointer<Utf8> cmd, Pointer<Utf8> argsJson);
typedef _InvokeDart = Pointer<Utf8> Function(Pointer<Utf8> cmd, Pointer<Utf8> argsJson);

typedef _PollEventsC = Pointer<Utf8> Function();
typedef _PollEventsDart = Pointer<Utf8> Function();

typedef _MouseMoveC = Int32 Function(Pointer<Utf8> sid, Double xNorm, Double yNorm);
typedef _MouseMoveDart = int Function(Pointer<Utf8> sid, double xNorm, double yNorm);

typedef _MouseButtonC = Int32 Function(Pointer<Utf8> sid, Uint8 button, Bool pressed);
typedef _MouseButtonDart = int Function(Pointer<Utf8> sid, int button, bool pressed);

typedef _MouseWheelC = Int32 Function(Pointer<Utf8> sid, Double dx, Double dy);
typedef _MouseWheelDart = int Function(Pointer<Utf8> sid, double dx, double dy);

typedef _KeyEventC = Int32 Function(
  Pointer<Utf8> sid,
  Pointer<Utf8> domCode,
  Pointer<Utf8> keyStr,
  Bool pressed,
  Bool ctrl,
  Bool alt,
  Bool shift,
  Bool meta,
);
typedef _KeyEventDart = int Function(
  Pointer<Utf8> sid,
  Pointer<Utf8> domCode,
  Pointer<Utf8> keyStr,
  bool pressed,
  bool ctrl,
  bool alt,
  bool shift,
  bool meta,
);

/// Evento push drenado desde `randydesk_poll_events`.
sealed class RandyEvent {
  const RandyEvent();
}

class ShowWindowEvent extends RandyEvent {
  const ShowWindowEvent();
}

class ForceExitEvent extends RandyEvent {
  const ForceExitEvent();
}

class HostChatMessageEvent extends RandyEvent {
  const HostChatMessageEvent(this.entry);
  final ChatEntryDto entry;
}

class SessionPasteNoticeEvent extends RandyEvent {
  const SessionPasteNoticeEvent({
    required this.sessionId,
    required this.kind,
    required this.message,
  });
  final String sessionId;
  final String kind;
  final String message;
}

/// Excepción devuelta por `randydesk_invoke` cuando `{"ok":false,"error":"..."}`.
class BridgeException implements Exception {
  const BridgeException(this.message);
  final String message;

  @override
  String toString() => message;
}

/// Enlace síncrono interno a `librandydesk.dll` (usable en el isolate principal y en worker isolates).
class _NativeBindings {
  _NativeBindings._(DynamicLibrary lib)
      : freeString = lib.lookupFunction<_FreeStringC, _FreeStringDart>('randydesk_free_string'),
        initFn = lib.lookupFunction<_InitC, _InitDart>('randydesk_init'),
        shutdownFn = lib.lookupFunction<_ShutdownC, _ShutdownDart>('randydesk_shutdown'),
        invokeFn = lib.lookupFunction<_InvokeC, _InvokeDart>('randydesk_invoke'),
        pollEventsFn = lib.lookupFunction<_PollEventsC, _PollEventsDart>('randydesk_poll_events'),
        mouseMoveFn =
            lib.lookupFunction<_MouseMoveC, _MouseMoveDart>('randydesk_session_mouse_move'),
        mouseButtonFn =
            lib.lookupFunction<_MouseButtonC, _MouseButtonDart>('randydesk_session_mouse_button'),
        mouseWheelFn =
            lib.lookupFunction<_MouseWheelC, _MouseWheelDart>('randydesk_session_mouse_wheel'),
        keyEventFn =
            lib.lookupFunction<_KeyEventC, _KeyEventDart>('randydesk_session_key_event');

  factory _NativeBindings.open() {
    final adjacent = p.join(p.dirname(Platform.resolvedExecutable), 'librandydesk.dll');
    final path = File(adjacent).existsSync() ? adjacent : 'librandydesk.dll';
    return _NativeBindings._(DynamicLibrary.open(path));
  }

  final _FreeStringDart freeString;
  final _InitDart initFn;
  final _ShutdownDart shutdownFn;
  final _InvokeDart invokeFn;
  final _PollEventsDart pollEventsFn;
  final _MouseMoveDart mouseMoveFn;
  final _MouseButtonDart mouseButtonFn;
  final _MouseWheelDart mouseWheelFn;
  final _KeyEventDart keyEventFn;

  String invokeRaw(String cmd, String argsJson) {
    final cmdPtr = cmd.toNativeUtf8();
    final argsPtr = argsJson.toNativeUtf8();
    Pointer<Utf8> resPtr = nullptr;
    try {
      resPtr = invokeFn(cmdPtr, argsPtr);
      if (resPtr == nullptr) {
        return '{"ok":false,"error":"Respuesta FFI nula"}';
      }
      return resPtr.toDartString();
    } finally {
      malloc.free(cmdPtr);
      malloc.free(argsPtr);
      if (resPtr != nullptr) {
        freeString(resPtr);
      }
    }
  }

  String pollEventsRaw() {
    final ptr = pollEventsFn();
    if (ptr == nullptr) return '[]';
    try {
      return ptr.toDartString();
    } finally {
      freeString(ptr);
    }
  }
}

/// Función toplevel para `Isolate.run` (evita capturar closures con estado UI).
String _invokeOffThread(String cmd, String argsJson) {
  final bindings = _NativeBindings.open();
  return bindings.invokeRaw(cmd, argsJson);
}

/// Puente FFI completo hacia `librandydesk.dll` (`randydesk-ffi`).
class RandyDeskBridge {
  RandyDeskBridge() : _bindings = _NativeBindings.open();

  final _NativeBindings _bindings;

  /// Inicializa el motor Rust. Retorna `0` (OK), `2` (otra instancia activa) o `-1` (error).
  int init() => _bindings.initFn();

  /// Apaga deterministamente el motor Rust antes de salir.
  void shutdown() => _bindings.shutdownFn();

  dynamic _parseEnvelope(String raw) {
    final decoded = jsonDecode(raw);
    if (decoded is! Map<String, dynamic>) {
      throw const BridgeException('Respuesta FFI con formato inesperado');
    }
    if (decoded['ok'] == true) {
      return decoded['data'];
    }
    final err = decoded['error'];
    throw BridgeException(err is String && err.isNotEmpty ? err : 'Error FFI desconocido');
  }

  /// Invocación síncrona directa para lecturas rápidas en memoria sin bloqueo.
  dynamic invokeSync(String cmd, [Map<String, dynamic>? args]) {
    final payload = (args == null || args.isEmpty) ? '{}' : jsonEncode(args);
    return _parseEnvelope(_bindings.invokeRaw(cmd, payload));
  }

  /// Invocación asíncrona fuera del isolate UI para operaciones de red/HTTP/E/S/elevación.
  Future<dynamic> invokeAsync(String cmd, [Map<String, dynamic>? args]) async {
    final payload = (args == null || args.isEmpty) ? '{}' : jsonEncode(args);
    final raw = await Isolate.run(() => _invokeOffThread(cmd, payload));
    return _parseEnvelope(raw);
  }

  /// Drena la cola de eventos push de `librandydesk.dll`.
  List<RandyEvent> pollEvents() {
    final raw = _bindings.pollEventsRaw();
    if (raw == '[]' || raw.isEmpty) return const <RandyEvent>[];
    final decoded = jsonDecode(raw);
    if (decoded is! List) return const <RandyEvent>[];
    final out = <RandyEvent>[];
    for (final item in decoded) {
      if (item is! Map) continue;
      final m = Map<String, dynamic>.from(item);
      switch (m['type']) {
        case 'show_window':
          out.add(const ShowWindowEvent());
          break;
        case 'force_exit':
          out.add(const ForceExitEvent());
          break;
        case 'host_chat_message':
          out.add(HostChatMessageEvent(ChatEntryDto.fromJson(m)));
          break;
        case 'session_paste_notice':
          out.add(SessionPasteNoticeEvent(
            sessionId: (m['session_id'] ?? '').toString(),
            kind: (m['kind'] ?? 'info').toString(),
            message: (m['message'] ?? '').toString(),
          ));
          break;
      }
    }
    return out;
  }

  // ==================== Ruta rápida de entrada (sin JSON) ====================

  int sessionMouseMove(String sessionId, double xNorm, double yNorm) {
    final sidPtr = sessionId.toNativeUtf8();
    try {
      return _bindings.mouseMoveFn(sidPtr, xNorm, yNorm);
    } finally {
      malloc.free(sidPtr);
    }
  }

  int sessionMouseButton(String sessionId, int button, bool pressed) {
    final sidPtr = sessionId.toNativeUtf8();
    try {
      return _bindings.mouseButtonFn(sidPtr, button, pressed);
    } finally {
      malloc.free(sidPtr);
    }
  }

  int sessionMouseWheel(String sessionId, double dx, double dy) {
    final sidPtr = sessionId.toNativeUtf8();
    try {
      return _bindings.mouseWheelFn(sidPtr, dx, dy);
    } finally {
      malloc.free(sidPtr);
    }
  }

  int sessionKeyEvent(
    String sessionId,
    String domCode,
    String keyStr,
    bool pressed, {
    bool ctrl = false,
    bool alt = false,
    bool shift = false,
    bool meta = false,
  }) {
    final sidPtr = sessionId.toNativeUtf8();
    final codePtr = domCode.toNativeUtf8();
    final keyPtr = keyStr.toNativeUtf8();
    try {
      return _bindings.keyEventFn(sidPtr, codePtr, keyPtr, pressed, ctrl, alt, shift, meta);
    } finally {
      malloc.free(sidPtr);
      malloc.free(codePtr);
      malloc.free(keyPtr);
    }
  }

  // ==================== Host / Servicio / Instalación ====================

  Future<HostInfoDto> getHostInfo() async =>
      HostInfoDto.fromJson(Map<String, dynamic>.from(await invokeAsync('get_host_info') as Map));

  HostInfoDto getHostInfoSync() =>
      HostInfoDto.fromJson(Map<String, dynamic>.from(invokeSync('get_host_info') as Map));

  Future<InstallStatusDto> getInstallStatus() async => InstallStatusDto.fromJson(
      Map<String, dynamic>.from(await invokeAsync('get_install_status') as Map));

  Future<void> setHostPassword(String password) =>
      invokeAsync('set_host_password', {'password': password});

  Future<void> setHostPort(int port) => invokeAsync('set_host_port', {'port': port});

  Future<void> setHostRunning(bool running) =>
      invokeAsync('set_host_running', {'running': running});

  Future<void> installService() => invokeAsync('install_service');

  Future<void> startService() => invokeAsync('start_service');

  Future<void> uninstallService() => invokeAsync('uninstall_service');

  Future<void> relaunchAsAdmin() => invokeAsync('relaunch_as_admin');

  Future<void> installApp() => invokeAsync('install_app');

  Future<void> uninstallApp() => invokeAsync('uninstall_app');

  Future<void> copyText(String text) => invokeAsync('copy_text', {'text': text});

  // ==================== Ajustes & Actualizador ====================

  Future<SettingsDto> getSettings() async =>
      SettingsDto.fromJson(Map<String, dynamic>.from(await invokeAsync('get_settings') as Map));

  Future<bool> setMinimizeToTray(bool enabled) async =>
      (await invokeAsync('set_minimize_to_tray', {'enabled': enabled})) as bool;

  Future<SaveRelayResultDto> setRelayUrl(String relayUrl) async => SaveRelayResultDto.fromJson(
      Map<String, dynamic>.from(await invokeAsync('set_relay_url', {'relay_url': relayUrl}) as Map));

  UpdateStateDto getUpdateStateSync() =>
      UpdateStateDto.fromJson(Map<String, dynamic>.from(invokeSync('get_update_state') as Map));

  Future<UpdateStateDto> getUpdateState() async => UpdateStateDto.fromJson(
      Map<String, dynamic>.from(await invokeAsync('get_update_state') as Map));

  Future<void> checkUpdateNow({bool silent = false}) =>
      invokeAsync('check_update_now', {'silent': silent});

  Future<void> applyUpdateNow() => invokeAsync('apply_update_now');

  void prepareExitSync() => invokeSync('prepare_exit');

  void setWindowFocusedSync(bool focused) =>
      invokeSync('set_window_focused', {'focused': focused});

  // ==================== Equipos & Presencia ====================

  Future<List<HostItemDto>> listHosts() async {
    final res = await invokeAsync('list_hosts');
    if (res is! List) return <HostItemDto>[];
    return res
        .whereType<Map>()
        .map((e) => HostItemDto.fromJson(Map<String, dynamic>.from(e)))
        .toList();
  }

  Future<void> saveHost({
    String? id,
    required String name,
    required String address,
    required int colorIdx,
  }) =>
      invokeAsync('save_host', {
        if (id != null && id.isNotEmpty) 'id': id,
        'name': name,
        'address': address,
        'color_idx': colorIdx,
      });

  Future<void> deleteHost(String address) => invokeAsync('delete_host', {'address': address});

  Future<void> toggleFavorite(String address) =>
      invokeAsync('toggle_favorite', {'address': address});

  Future<Map<String, bool>> checkPresence(List<String> addresses) async {
    if (addresses.isEmpty) return <String, bool>{};
    final res = await invokeAsync('check_presence', {'addresses': addresses});
    if (res is! Map) return <String, bool>{};
    return res.map((k, v) => MapEntry(k.toString(), v == true));
  }

  // ==================== Roles & Accesos Cloudflare ====================

  Future<AccessIdentityDto> getAccessIdentity() async => AccessIdentityDto.fromJson(
      Map<String, dynamic>.from(await invokeAsync('get_access_identity') as Map));

  Future<AccessIdentityDto> loginAccessCredentials(String username, String password) async =>
      AccessIdentityDto.fromJson(Map<String, dynamic>.from(await invokeAsync(
          'login_access_credentials', {'username': username, 'password': password}) as Map));

  Future<AccessIdentityDto> saveAccessKey(String key) async => AccessIdentityDto.fromJson(
      Map<String, dynamic>.from(await invokeAsync('save_access_key', {'key': key}) as Map));

  Future<AccessIdentityDto> clearAccessKey() async => AccessIdentityDto.fromJson(
      Map<String, dynamic>.from(await invokeAsync('clear_access_key') as Map));

  Future<AdminUsersDto> adminListUsers() async => AdminUsersDto.fromJson(
      Map<String, dynamic>.from(await invokeAsync('admin_list_users') as Map));

  Future<CreateUserResultDto> adminCreateUser({
    required String label,
    required String role,
    String? customKey,
  }) async =>
      CreateUserResultDto.fromJson(Map<String, dynamic>.from(await invokeAsync('admin_create_user', {
        'label': label,
        'role': role,
        if (customKey != null && customKey.trim().isNotEmpty) 'custom_key': customKey.trim(),
      }) as Map));

  Future<ManagedUser> adminPatchUser({
    required String id,
    bool? active,
    String? role,
  }) async {
    final res = Map<String, dynamic>.from(await invokeAsync('admin_patch_user', {
      'id': id,
      'active': ?active,
      'role': ?role,
    }) as Map);
    return ManagedUser.fromJson(Map<String, dynamic>.from(res['user'] as Map));
  }

  Future<void> adminDeleteUser(String id) => invokeAsync('admin_delete_user', {'id': id});

  Future<AccessPolicy> adminUpdatePolicy({
    required bool requireClientAuth,
    required bool requireHostAuth,
  }) async =>
      AccessPolicy.fromJson(Map<String, dynamic>.from(await invokeAsync('admin_update_policy', {
        'require_client_auth': requireClientAuth,
        'require_host_auth': requireHostAuth,
      }) as Map));

  Future<ServerUsageDto> adminGetServerUsage() async => ServerUsageDto.fromJson(
      Map<String, dynamic>.from(await invokeAsync('admin_get_server_usage') as Map));

  // ==================== Chat Local (Host) ====================

  List<ChatEntryDto> getHostChatMessagesSync() {
    final res = invokeSync('get_host_chat_messages');
    if (res is! List) return <ChatEntryDto>[];
    return res
        .whereType<Map>()
        .map((e) => ChatEntryDto.fromJson(Map<String, dynamic>.from(e)))
        .toList();
  }

  Future<List<ChatEntryDto>> getHostChatMessages() async {
    final res = await invokeAsync('get_host_chat_messages');
    if (res is! List) return <ChatEntryDto>[];
    return res
        .whereType<Map>()
        .map((e) => ChatEntryDto.fromJson(Map<String, dynamic>.from(e)))
        .toList();
  }

  Future<void> sendHostChatReply(String text) =>
      invokeAsync('send_host_chat_reply', {'text': text});

  Future<void> clearHostChat() => invokeAsync('clear_host_chat');

  // ==================== Sesiones Remotas ====================

  Future<String> connectSession({
    required String address,
    String? title,
    String password = '',
    String codec = 'H264',
    int quality = 72,
    int fps = 30,
  }) async {
    final res = Map<String, dynamic>.from(await invokeAsync('connect_session', {
      'address': address,
      if (title != null && title.isNotEmpty) 'title': title,
      'password': password,
      'codec': codec,
      'quality': quality,
      'fps': fps,
    }) as Map);
    return (res['session_id'] ?? '').toString();
  }

  Future<void> disconnectSession(String sessionId) =>
      invokeAsync('disconnect_session', {'session_id': sessionId});

  SessionStateDto getSessionStateSync(String sessionId) => SessionStateDto.fromJson(
      Map<String, dynamic>.from(invokeSync('get_session_state', {'session_id': sessionId}) as Map));

  Future<SessionStateDto> getSessionState(String sessionId) async => SessionStateDto.fromJson(
      Map<String, dynamic>.from(
          await invokeAsync('get_session_state', {'session_id': sessionId}) as Map));

  Future<void> setSessionVideo(
    String sessionId, {
    String? codec,
    int? quality,
    int? fps,
    int? scalePct,
  }) =>
      invokeAsync('set_session_video', {
        'session_id': sessionId,
        'codec': ?codec,
        'quality': ?quality,
        'fps': ?fps,
        'scale_pct': ?scalePct,
      });

  Future<void> setSessionAudio(String sessionId, bool enabled, {double? volume}) =>
      invokeAsync('set_session_audio', {
        'session_id': sessionId,
        'enabled': enabled,
        'volume': ?volume,
      });

  Future<void> setSessionMonitor(String sessionId, int monitorIndex) =>
      invokeAsync('set_session_monitor', {
        'session_id': sessionId,
        'monitor_index': monitorIndex,
      });

  Future<void> setSessionKeyboardCapture(String sessionId, bool enabled) =>
      invokeAsync('set_session_keyboard_capture', {'session_id': sessionId, 'enabled': enabled});

  Future<void> setSessionBlockRemoteInput(String sessionId, bool enabled) => invokeAsync(
      'set_session_block_remote_input', {'session_id': sessionId, 'enabled': enabled});

  Future<void> sendSessionSpecial(String sessionId, String action) =>
      invokeAsync('send_session_special', {'session_id': sessionId, 'action': action});

  Future<void> requestRemoteInstall(String sessionId) =>
      invokeAsync('request_remote_install', {'session_id': sessionId});

  Future<void> sendSessionChat(String sessionId, String text) =>
      invokeAsync('send_session_chat', {'session_id': sessionId, 'text': text});

  Future<List<RemoteFileEntryDto>> listRemoteFiles(String sessionId, String path) async {
    final res = await invokeAsync('list_remote_files', {'session_id': sessionId, 'path': path});
    if (res is! List) return <RemoteFileEntryDto>[];
    return res
        .whereType<Map>()
        .map((e) => RemoteFileEntryDto.fromJson(Map<String, dynamic>.from(e)))
        .toList();
  }

  Future<String> downloadRemoteFile(String sessionId, String remotePath, String localDir) async {
    final res = Map<String, dynamic>.from(await invokeAsync('download_remote_file', {
      'session_id': sessionId,
      'remote_path': remotePath,
      'local_dir': localDir,
    }) as Map);
    return (res['saved_to'] ?? '').toString();
  }

  Future<String> uploadRemoteFile(String sessionId, String localPath, String remoteDir) async {
    final res = Map<String, dynamic>.from(await invokeAsync('upload_remote_file', {
      'session_id': sessionId,
      'local_path': localPath,
      'remote_dir': remoteDir,
    }) as Map);
    return (res['uploaded'] ?? '').toString();
  }

  Future<List<String>> uploadDroppedFiles(
    String sessionId,
    List<String> localPaths, {
    String? remoteDir,
    double? xNorm,
    double? yNorm,
  }) async {
    final res = Map<String, dynamic>.from(await invokeAsync('upload_dropped_files', {
      'session_id': sessionId,
      'local_paths': localPaths,
      if (remoteDir != null && remoteDir.isNotEmpty) 'remote_dir': remoteDir,
      'x_norm': ?xNorm,
      'y_norm': ?yNorm,
    }) as Map);
    final raw = res['uploaded'];
    return raw is List ? raw.whereType<String>().toList() : <String>[];
  }

  Future<void> cancelFileTransfer(String sessionId, int transferId) => invokeAsync(
      'cancel_file_transfer', {'session_id': sessionId, 'transfer_id': transferId});
}
