import 'package:flutter/foundation.dart';

// =============================================================================
// Helpers de parseo tolerante (el JSON de randydesk_invoke usa snake_case).
// =============================================================================

int _int(dynamic v, [int def = 0]) {
  if (v is int) return v;
  if (v is num) return v.toInt();
  if (v is String) return int.tryParse(v) ?? def;
  return def;
}

int? _intN(dynamic v) {
  if (v == null) return null;
  if (v is int) return v;
  if (v is num) return v.toInt();
  if (v is String) return int.tryParse(v);
  return null;
}

double _dbl(dynamic v, [double def = 0]) {
  if (v is num) return v.toDouble();
  if (v is String) return double.tryParse(v) ?? def;
  return def;
}

bool _bool(dynamic v, [bool def = false]) => v is bool ? v : def;

bool? _boolN(dynamic v) => v is bool ? v : null;

String _str(dynamic v, [String def = '']) => v is String ? v : (v?.toString() ?? def);

String? _strN(dynamic v) => v is String ? v : null;

List<T> _list<T>(dynamic v, T Function(Map<String, dynamic>) f) {
  if (v is! List) return <T>[];
  return v.whereType<Map>().map((e) => f(Map<String, dynamic>.from(e))).toList();
}

// =============================================================================
// Toasts
// =============================================================================

enum ToastKind { info, success, warning, error }

/// Callback estándar para mostrar un toast desde cualquier vista.
typedef ToastCallback = void Function(ToastKind kind, String message);

class ToastItem {
  const ToastItem({required this.id, required this.kind, required this.message});
  final int id;
  final ToastKind kind;
  final String message;
}

// =============================================================================
// Host / instalación / ajustes
// =============================================================================

@immutable
class HostInfoDto {
  const HostInfoDto({
    this.running = false,
    this.hostId = '',
    this.formattedId = '',
    this.port = 21118,
    this.lanIp,
    this.tailscaleIp,
    this.relayUrl,
    this.relayConnected = false,
    this.fingerprintSha256 = '',
    this.activeClients = 0,
    this.hasPassword = false,
    this.isElevated = false,
    this.isSystem = false,
    this.serviceStatus = 'not_installed',
    this.serviceOnDemand = false,
    this.serviceNeedsUpdate = false,
    this.statusMsg,
  });

  final bool running;
  final String hostId;
  final String formattedId;
  final int port;
  final String? lanIp;
  final String? tailscaleIp;
  final String? relayUrl;
  final bool relayConnected;
  final String fingerprintSha256;
  final int activeClients;
  final bool hasPassword;
  final bool isElevated;
  final bool isSystem;
  final String serviceStatus; // running | stopped | pending | not_installed
  final bool serviceOnDemand;
  final bool serviceNeedsUpdate;
  final String? statusMsg;

  factory HostInfoDto.fromJson(Map<String, dynamic> j) => HostInfoDto(
        running: _bool(j['running']),
        hostId: _str(j['host_id']),
        formattedId: _str(j['formatted_id']),
        port: _int(j['port'], 21118),
        lanIp: _strN(j['lan_ip']),
        tailscaleIp: _strN(j['tailscale_ip']),
        relayUrl: _strN(j['relay_url']),
        relayConnected: _bool(j['relay_connected']),
        fingerprintSha256: _str(j['fingerprint_sha256']),
        activeClients: _int(j['active_clients']),
        hasPassword: _bool(j['has_password']),
        isElevated: _bool(j['is_elevated']),
        isSystem: _bool(j['is_system']),
        serviceStatus: _str(j['service_status'], 'not_installed'),
        serviceOnDemand: _bool(j['service_on_demand']),
        serviceNeedsUpdate: _bool(j['service_needs_update']),
        statusMsg: _strN(j['status_msg']),
      );
}

@immutable
class InstallStatusDto {
  const InstallStatusDto({
    this.installed = false,
    this.runningFromInstalled = false,
    this.installPath = '',
    this.installedVersion,
    this.startMenuShortcut = false,
    this.desktopShortcut = false,
  });

  final bool installed;
  final bool runningFromInstalled;
  final String installPath;
  final String? installedVersion;
  final bool startMenuShortcut;
  final bool desktopShortcut;

  factory InstallStatusDto.fromJson(Map<String, dynamic> j) => InstallStatusDto(
        installed: _bool(j['installed']),
        runningFromInstalled: _bool(j['running_from_installed']),
        installPath: _str(j['install_path']),
        installedVersion: _strN(j['installed_version']),
        startMenuShortcut: _bool(j['start_menu_shortcut']),
        desktopShortcut: _bool(j['desktop_shortcut']),
      );
}

@immutable
class SettingsDto {
  const SettingsDto({
    this.relayUrl = '',
    this.relayDisabled = false,
    this.defaultRelayUrl = '',
    this.version = '1.0.0',
    this.minimizeToTray = false,
  });

  final String relayUrl;
  final bool relayDisabled;
  final String defaultRelayUrl;
  final String version;
  final bool minimizeToTray;

  SettingsDto copyWith({
    String? relayUrl,
    bool? relayDisabled,
    bool? minimizeToTray,
  }) =>
      SettingsDto(
        relayUrl: relayUrl ?? this.relayUrl,
        relayDisabled: relayDisabled ?? this.relayDisabled,
        defaultRelayUrl: defaultRelayUrl,
        version: version,
        minimizeToTray: minimizeToTray ?? this.minimizeToTray,
      );

  factory SettingsDto.fromJson(Map<String, dynamic> j) => SettingsDto(
        relayUrl: _str(j['relay_url']),
        relayDisabled: _bool(j['relay_disabled']),
        defaultRelayUrl: _str(j['default_relay_url']),
        version: _str(j['version'], '1.0.0'),
        minimizeToTray: _bool(j['minimize_to_tray']),
      );
}

@immutable
class SaveRelayResultDto {
  const SaveRelayResultDto({
    required this.message,
    required this.relayDisabled,
    required this.relayUrl,
  });
  final String message;
  final bool relayDisabled;
  final String relayUrl;

  factory SaveRelayResultDto.fromJson(Map<String, dynamic> j) => SaveRelayResultDto(
        message: _str(j['message']),
        relayDisabled: _bool(j['relay_disabled']),
        relayUrl: _str(j['relay_url']),
      );
}

// =============================================================================
// Equipos guardados
// =============================================================================

@immutable
class HostItemDto {
  const HostItemDto({
    required this.id,
    required this.name,
    required this.address,
    required this.displayAddress,
    this.favorite = false,
    this.colorIdx = 0,
    this.lastConnected = 0,
    this.codec = 'H264',
    this.quality = 72,
    this.fps = 30,
    this.thumbnailDataUrl,
  });

  final String id;
  final String name;
  final String address;
  final String displayAddress;
  final bool favorite;
  final int colorIdx;
  final int lastConnected; // epoch (s o ms), 0 = nunca
  final String codec; // Jpeg | Lz4Rgba | H264
  final int quality;
  final int fps;
  final String? thumbnailDataUrl;

  HostItemDto copyWith({bool? favorite}) => HostItemDto(
        id: id,
        name: name,
        address: address,
        displayAddress: displayAddress,
        favorite: favorite ?? this.favorite,
        colorIdx: colorIdx,
        lastConnected: lastConnected,
        codec: codec,
        quality: quality,
        fps: fps,
        thumbnailDataUrl: thumbnailDataUrl,
      );

  factory HostItemDto.fromJson(Map<String, dynamic> j) => HostItemDto(
        id: _str(j['id']),
        name: _str(j['name']),
        address: _str(j['address']),
        displayAddress: _str(j['display_address'], _str(j['address'])),
        favorite: _bool(j['favorite']),
        colorIdx: _int(j['color_idx']),
        lastConnected: _int(j['last_connected']),
        codec: _str(j['codec'], 'H264'),
        quality: _int(j['quality'], 72),
        fps: _int(j['fps'], 30),
        thumbnailDataUrl: _strN(j['thumbnail_data_url']),
      );
}

// =============================================================================
// Roles y accesos (Cloudflare AccessControlDO)
// =============================================================================

@immutable
class AccessIdentityDto {
  const AccessIdentityDto({
    this.authenticated = false,
    this.revoked = false,
    this.role,
    this.label,
    this.canControl = true,
    this.isSenior = false,
    this.requireClientAuth = false,
    this.requireHostAuth = false,
    this.hasSavedKey = false,
  });

  final bool authenticated;
  final bool revoked;
  final String? role; // senior | junior
  final String? label;
  final bool canControl;
  final bool isSenior;
  final bool requireClientAuth;
  final bool requireHostAuth;
  final bool hasSavedKey;

  /// Etiqueta de la píldora de rol: SENIOR / JUNIOR / REVOCADA / SIN CLAVE.
  String get roleLabel {
    if (revoked) return 'REVOCADA';
    if (!authenticated || role == null) return 'SIN CLAVE';
    return role == 'senior' ? 'SENIOR' : 'JUNIOR';
  }

  factory AccessIdentityDto.fromJson(Map<String, dynamic> j) => AccessIdentityDto(
        authenticated: _bool(j['authenticated']),
        revoked: _bool(j['revoked']),
        role: _strN(j['role']),
        label: _strN(j['label']),
        canControl: _bool(j['can_control'], true),
        isSenior: _bool(j['is_senior']),
        requireClientAuth: _bool(j['require_client_auth']),
        requireHostAuth: _bool(j['require_host_auth']),
        hasSavedKey: _bool(j['has_saved_key']),
      );
}

@immutable
class ManagedUser {
  const ManagedUser({
    required this.id,
    required this.label,
    required this.role,
    required this.active,
    this.protected = false,
    this.lastUsedAt,
  });

  final String id;
  final String label;
  final String role;
  final bool active;
  final bool protected;
  final int? lastUsedAt;

  factory ManagedUser.fromJson(Map<String, dynamic> j) => ManagedUser(
        id: _str(j['id']),
        label: _str(j['label']),
        role: _str(j['role'], 'junior'),
        active: _bool(j['active'], true),
        protected: _bool(j['protected']),
        lastUsedAt: _intN(j['last_used_at']),
      );
}

@immutable
class AccessPolicy {
  const AccessPolicy({this.requireClientAuth = true, this.requireHostAuth = false});
  final bool requireClientAuth;
  final bool requireHostAuth;

  AccessPolicy copyWith({bool? requireClientAuth, bool? requireHostAuth}) => AccessPolicy(
        requireClientAuth: requireClientAuth ?? this.requireClientAuth,
        requireHostAuth: requireHostAuth ?? this.requireHostAuth,
      );

  factory AccessPolicy.fromJson(Map<String, dynamic> j) => AccessPolicy(
        requireClientAuth: _bool(j['require_client_auth'], true),
        requireHostAuth: _bool(j['require_host_auth']),
      );
}

@immutable
class AdminUsersDto {
  const AdminUsersDto({this.users = const [], this.policy = const AccessPolicy()});
  final List<ManagedUser> users;
  final AccessPolicy policy;

  factory AdminUsersDto.fromJson(Map<String, dynamic> j) => AdminUsersDto(
        users: _list(j['users'], ManagedUser.fromJson),
        policy: j['policy'] is Map
            ? AccessPolicy.fromJson(Map<String, dynamic>.from(j['policy'] as Map))
            : const AccessPolicy(),
      );
}

@immutable
class CreateUserResultDto {
  const CreateUserResultDto({required this.user, required this.accessKey});
  final ManagedUser user;
  final String accessKey;

  factory CreateUserResultDto.fromJson(Map<String, dynamic> j) => CreateUserResultDto(
        user: ManagedUser.fromJson(Map<String, dynamic>.from((j['user'] as Map?) ?? const {})),
        accessKey: _str(j['access_key']),
      );
}

@immutable
class ServerUsageDto {
  const ServerUsageDto({
    this.dayUtc = '',
    this.resetsInSecs = 0,
    this.workerRequestsUsed = 0,
    this.workerRequestsLimit = 0,
    this.workerRequestsRemaining = 0,
    this.doRequestsUsed = 0,
    this.doRequestsLimit = 0,
    this.doRequestsRemaining = 0,
    this.sessionsToday = 0,
    this.relayBytesToday = 0,
    this.activeUsers = 0,
    this.bandwidthUnlimited = false,
  });

  final String dayUtc;
  final int resetsInSecs;
  final int workerRequestsUsed;
  final int workerRequestsLimit;
  final int workerRequestsRemaining;
  final int doRequestsUsed;
  final int doRequestsLimit;
  final int doRequestsRemaining;
  final int sessionsToday;
  final int relayBytesToday;
  final int activeUsers;
  final bool bandwidthUnlimited;

  factory ServerUsageDto.fromJson(Map<String, dynamic> j) => ServerUsageDto(
        dayUtc: _str(j['day_utc']),
        resetsInSecs: _int(j['resets_in_secs']),
        workerRequestsUsed: _int(j['worker_requests_used']),
        workerRequestsLimit: _int(j['worker_requests_limit']),
        workerRequestsRemaining: _int(j['worker_requests_remaining']),
        doRequestsUsed: _int(j['do_requests_used']),
        doRequestsLimit: _int(j['do_requests_limit']),
        doRequestsRemaining: _int(j['do_requests_remaining']),
        sessionsToday: _int(j['sessions_today']),
        relayBytesToday: _int(j['relay_bytes_today']),
        activeUsers: _int(j['active_users']),
        bandwidthUnlimited: _bool(j['bandwidth_unlimited']),
      );
}

// =============================================================================
// Actualizador
// =============================================================================

@immutable
class UpdateStateDto {
  const UpdateStateDto({
    this.kind = 'idle',
    this.version,
    this.percent,
    this.error,
    this.mandatory = false,
  });

  /// idle | checking | up_to_date | available | downloading | applying | error
  final String kind;
  final String? version;
  final int? percent;
  final String? error;
  final bool mandatory;

  bool get isBusy => kind == 'downloading' || kind == 'applying';

  factory UpdateStateDto.fromJson(Map<String, dynamic> j) => UpdateStateDto(
        kind: _str(j['kind'], 'idle'),
        version: _strN(j['version']),
        percent: _intN(j['percent']),
        error: _strN(j['error']),
        mandatory: _bool(j['mandatory']),
      );
}

// =============================================================================
// Chat local (equipo anfitrión)
// =============================================================================

@immutable
class ChatEntryDto {
  const ChatEntryDto({
    required this.id,
    required this.fromRemote,
    required this.sender,
    required this.text,
    required this.timestampUnix,
  });

  final int id;
  final bool fromRemote;
  final String sender;
  final String text;
  final int timestampUnix;

  factory ChatEntryDto.fromJson(Map<String, dynamic> j) => ChatEntryDto(
        id: _int(j['id']),
        fromRemote: _bool(j['from_remote']),
        sender: _str(j['sender']),
        text: _str(j['text']),
        timestampUnix: _int(j['timestamp_unix']),
      );
}

// =============================================================================
// Sesión remota
// =============================================================================

@immutable
class MonitorInfoDto {
  const MonitorInfoDto({
    required this.index,
    required this.name,
    required this.width,
    required this.height,
    required this.primary,
  });
  final int index;
  final String name;
  final int width;
  final int height;
  final bool primary;

  factory MonitorInfoDto.fromJson(Map<String, dynamic> j) => MonitorInfoDto(
        index: _int(j['index']),
        name: _str(j['name']),
        width: _int(j['width']),
        height: _int(j['height']),
        primary: _bool(j['primary']),
      );
}

@immutable
class FileTransferProgressDto {
  const FileTransferProgressDto({
    required this.transferId,
    required this.direction,
    required this.fileName,
    required this.bytesDone,
    required this.totalBytes,
    required this.percent,
    required this.speedBps,
    required this.etaSecs,
    required this.status,
  });

  final int transferId;
  final String direction; // upload | download
  final String fileName;
  final int bytesDone;
  final int totalBytes;
  final int percent;
  final int speedBps;
  final int? etaSecs;
  final String status; // active | done | error | cancelled

  bool get isActive => status == 'active';

  factory FileTransferProgressDto.fromJson(Map<String, dynamic> j) => FileTransferProgressDto(
        transferId: _int(j['transfer_id']),
        direction: _str(j['direction']),
        fileName: _str(j['file_name']),
        bytesDone: _int(j['bytes_done']),
        totalBytes: _int(j['total_bytes']),
        percent: _int(j['percent']),
        speedBps: _int(j['speed_bps']),
        etaSecs: _intN(j['eta_secs']),
        status: _str(j['status']),
      );
}

@immutable
class SessionChatMessageDto {
  const SessionChatMessageDto({
    required this.id,
    required this.fromSelf,
    required this.sender,
    required this.text,
    required this.timestampUnix,
  });
  final int id;
  final bool fromSelf;
  final String sender;
  final String text;
  final int timestampUnix;

  factory SessionChatMessageDto.fromJson(Map<String, dynamic> j) => SessionChatMessageDto(
        id: _int(j['id']),
        fromSelf: _bool(j['from_self']),
        sender: _str(j['sender']),
        text: _str(j['text']),
        timestampUnix: _int(j['timestamp_unix']),
      );
}

@immutable
class RemoteFileEntryDto {
  const RemoteFileEntryDto({
    required this.name,
    required this.path,
    required this.isDir,
    required this.size,
  });
  final String name;
  final String path;
  final bool isDir;
  final int size;

  factory RemoteFileEntryDto.fromJson(Map<String, dynamic> j) => RemoteFileEntryDto(
        name: _str(j['name']),
        path: _str(j['path']),
        isDir: _bool(j['is_dir']),
        size: _int(j['size']),
      );
}

/// Instantánea devuelta por `get_session_state`.
@immutable
class SessionStateDto {
  const SessionStateDto({
    this.status = 'connecting',
    this.hostName = '',
    this.error,
    this.transport = '',
    this.rttMs,
    this.fps = 0,
    this.width = 0,
    this.height = 0,
    this.monitors = const [],
    this.activeMonitor = 0,
    this.cursor = 'default',
    this.transfers = const [],
    this.remoteIsSystem,
    this.remoteIsElevated,
    this.remoteUipiBlocked = false,
    this.chatMessages = const [],
    this.peerSupportsChat = false,
  });

  /// connecting | connected | auth_required | reconnecting | disconnected
  final String status;
  final String hostName;
  final String? error;
  final String transport;
  final int? rttMs;
  final double fps;
  final int width;
  final int height;
  final List<MonitorInfoDto> monitors;
  final int activeMonitor;
  final String cursor;
  final List<FileTransferProgressDto> transfers;
  final bool? remoteIsSystem;
  final bool? remoteIsElevated;
  final bool remoteUipiBlocked;
  final List<SessionChatMessageDto> chatMessages;
  final bool peerSupportsChat;

  bool get isConnected => status == 'connected';

  factory SessionStateDto.fromJson(Map<String, dynamic> j) => SessionStateDto(
        status: _str(j['status'], 'connecting'),
        hostName: _str(j['host_name']),
        error: _strN(j['error']),
        transport: _str(j['transport']),
        rttMs: _intN(j['rtt_ms']),
        fps: _dbl(j['fps']),
        width: _int(j['width']),
        height: _int(j['height']),
        monitors: _list(j['monitors'], MonitorInfoDto.fromJson),
        activeMonitor: _int(j['active_monitor']),
        cursor: _str(j['cursor'], 'default'),
        transfers: _list(j['transfers'], FileTransferProgressDto.fromJson),
        remoteIsSystem: _boolN(j['remote_is_system']),
        remoteIsElevated: _boolN(j['remote_is_elevated']),
        remoteUipiBlocked: _bool(j['remote_uipi_blocked']),
        chatMessages: _list(j['chat_messages'], SessionChatMessageDto.fromJson),
        peerSupportsChat: _bool(j['peer_supports_chat']),
      );
}

/// Estado de una pestaña de sesión remota (UI + último `SessionStateDto`).
/// Inmutable: usa `copyWith` y `onUpdateTab` para modificarlo.
@immutable
class SessionTabState {
  const SessionTabState({
    required this.sessionId,
    required this.address,
    required this.title,
    this.codec = 'H264',
    this.quality = 72,
    this.fps = 30,
    this.scalePct = 100,
    this.audioEnabled = true,
    this.audioVolume = 1.0,
    this.viewOnly = false,
    this.keyboardCapture = false,
    this.blockRemoteInput = false,
    this.zoomFit = true,
    this.barExpanded = true,
    this.fullscreen = false,
    this.chatOpen = false,
    this.chatUnread = 0,
    this.fileDrawerOpen = false,
    this.uipiBannerDismissed = false,
    this.remoteInstallBusy = false,
    this.state,
  });

  final String sessionId;
  final String address;
  final String title;
  final String codec; // Jpeg | Lz4Rgba | H264 (formato de HostItemDto)
  final int quality;
  final int fps;
  final int scalePct;
  final bool audioEnabled;
  final double audioVolume;
  final bool viewOnly;
  final bool keyboardCapture;
  final bool blockRemoteInput;
  final bool zoomFit;
  final bool barExpanded;
  final bool fullscreen;
  final bool chatOpen;
  final int chatUnread;
  final bool fileDrawerOpen;
  final bool uipiBannerDismissed;
  final bool remoteInstallBusy;
  final SessionStateDto? state;

  String get status => state?.status ?? 'connecting';
  String get transport => state?.transport ?? '';
  int? get rttMs => state?.rttMs;

  SessionTabState copyWith({
    String? title,
    String? codec,
    int? quality,
    int? fps,
    int? scalePct,
    bool? audioEnabled,
    double? audioVolume,
    bool? viewOnly,
    bool? keyboardCapture,
    bool? blockRemoteInput,
    bool? zoomFit,
    bool? barExpanded,
    bool? fullscreen,
    bool? chatOpen,
    int? chatUnread,
    bool? fileDrawerOpen,
    bool? uipiBannerDismissed,
    bool? remoteInstallBusy,
    SessionStateDto? state,
  }) =>
      SessionTabState(
        sessionId: sessionId,
        address: address,
        title: title ?? this.title,
        codec: codec ?? this.codec,
        quality: quality ?? this.quality,
        fps: fps ?? this.fps,
        scalePct: scalePct ?? this.scalePct,
        audioEnabled: audioEnabled ?? this.audioEnabled,
        audioVolume: audioVolume ?? this.audioVolume,
        viewOnly: viewOnly ?? this.viewOnly,
        keyboardCapture: keyboardCapture ?? this.keyboardCapture,
        blockRemoteInput: blockRemoteInput ?? this.blockRemoteInput,
        zoomFit: zoomFit ?? this.zoomFit,
        barExpanded: barExpanded ?? this.barExpanded,
        fullscreen: fullscreen ?? this.fullscreen,
        chatOpen: chatOpen ?? this.chatOpen,
        chatUnread: chatUnread ?? this.chatUnread,
        fileDrawerOpen: fileDrawerOpen ?? this.fileDrawerOpen,
        uipiBannerDismissed: uipiBannerDismissed ?? this.uipiBannerDismissed,
        remoteInstallBusy: remoteInstallBusy ?? this.remoteInstallBusy,
        state: state ?? this.state,
      );
}

/// Callback para mutar la pestaña de sesión activa desde `SessionView`.
typedef TabUpdater = SessionTabState Function(SessionTabState current);
