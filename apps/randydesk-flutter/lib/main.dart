import 'dart:async';
import 'dart:io';
import 'package:flutter/services.dart';
import 'package:material_ui/material_ui.dart';
import 'ffi/native_platform.dart';
import 'ffi/randydesk_bridge.dart';
import 'models/dtos.dart';
import 'theme/obsidian_theme.dart';
import 'views/access_view.dart';
import 'views/hosts_view.dart';
import 'views/session_view.dart';
import 'views/settings_view.dart';
import 'widgets/host_chat_widget.dart';
import 'widgets/host_modals.dart';
import 'widgets/mandatory_update_modal.dart';
import 'widgets/quick_connect_palette.dart';
import 'widgets/sidebar.dart';
import 'widgets/titlebar.dart';
import 'widgets/toast_overlay.dart';

Future<void> main() async {
  WidgetsFlutterBinding.ensureInitialized();
  final bridge = RandyDeskBridge();
  final initCode = bridge.init();
  final nativePlatform = NativePlatform();
  if (initCode != 0) {
    // Código 2 = otra instancia GUI ya abierta (restaurada); -1 = fallo de arranque.
    try {
      await nativePlatform.exitApp();
    } catch (_) {
      exit(initCode == 2 ? 0 : 1);
    }
    return;
  }
  runApp(RandyDeskApp(bridge: bridge, nativePlatform: nativePlatform));
}

class RandyDeskApp extends StatelessWidget {
  const RandyDeskApp({
    super.key,
    required this.bridge,
    required this.nativePlatform,
  });

  final RandyDeskBridge bridge;
  final NativePlatform nativePlatform;

  @override
  Widget build(BuildContext context) {
    return MaterialApp(
      title: 'RandyDesk',
      debugShowCheckedModeBanner: false,
      theme: Obsidian.themeData(),
      home: RandyDeskShell(bridge: bridge, nativePlatform: nativePlatform),
    );
  }
}

/// Carcasa principal Obsidian Craft 2.0 (TitleBar, Sidebar, Inicio, Sesiones vivas y Overlays).
class RandyDeskShell extends StatefulWidget {
  const RandyDeskShell({
    super.key,
    required this.bridge,
    required this.nativePlatform,
  });

  final RandyDeskBridge bridge;
  final NativePlatform nativePlatform;

  @override
  State<RandyDeskShell> createState() => _RandyDeskShellState();
}

class _RandyDeskShellState extends State<RandyDeskShell> {
  String _activeTab = 'home';
  NavSection _activeSection = NavSection.hosts;

  HostInfoDto? _hostInfo;
  InstallStatusDto? _installStatus;
  SettingsDto? _settings;
  AccessIdentityDto? _identity;
  List<HostItemDto> _hosts = [];
  Map<String, bool> _presence = {};
  UpdateStateDto? _updateState;

  final List<SessionTabState> _sessions = [];
  bool _copiedId = false;
  final List<ToastItem> _toasts = [];
  int _toastSeq = 1;

  bool _systemNoticeDismissed = false;
  bool _systemNoticeBusy = false;
  bool _quickConnectOpen = false;

  bool _isMaximized = false;
  bool _isFullscreen = false;
  bool _windowFocused = true;
  bool _shuttingDown = false;

  // Chat flotante local (equipo anfitrión)
  List<ChatEntryDto> _hostChatMessages = [];
  bool _hostChatOpen = false;
  int _lastSeenHostChatId = 0;
  int _lastProcessedRemoteId = 0;
  String _lastProcessedRemoteSig = '';
  bool _hostChatInitialized = false;
  int _hostChatEpoch = 0;

  bool _accessRefreshInFlight = false;
  AccessIdentityDto? _prevIdentity;

  Timer? _eventPollTimer;
  Timer? _hostPollTimer;
  Timer? _presenceTimer;
  Timer? _accessPollTimer;
  Timer? _hostChatBackupTimer;

  StreamSubscription<bool>? _maxSub;
  StreamSubscription<bool>? _focusSub;
  StreamSubscription<void>? _closeSub;
  StreamSubscription<String>? _traySub;

  @override
  void initState() {
    super.initState();
    _wirePlatformStreams();
    _refreshAll();
    widget.bridge.checkUpdateNow(silent: true).catchError((_) {});
    _loadInitialHostChat();

    _eventPollTimer = Timer.periodic(
      const Duration(milliseconds: 120),
      (_) => _drainPushEvents(),
    );
    _hostPollTimer = Timer.periodic(
      const Duration(milliseconds: 3500),
      (_) => _pollHostAndUpdate(),
    );
    _presenceTimer = Timer.periodic(
      const Duration(seconds: 10),
      (_) => _pollPresence(),
    );
    _restartAccessPolling();
  }

  void _wirePlatformStreams() {
    widget.nativePlatform.isMaximized().then((v) {
      if (mounted) setState(() => _isMaximized = v);
    }).catchError((_) {});

    _maxSub = widget.nativePlatform.onWindowMaximizedChanged.listen((v) {
      if (mounted) setState(() => _isMaximized = v);
    });
    _focusSub = widget.nativePlatform.onWindowFocusChanged.listen((focused) {
      _windowFocused = focused;
      try {
        widget.bridge.setWindowFocusedSync(focused);
      } catch (_) {}
      if (focused && (_identity?.hasSavedKey ?? false)) {
        _refreshIdentity(notifyTransition: true);
      }
    });
    _closeSub = widget.nativePlatform.onCloseRequested.listen((_) => _handleCloseRequested());
    _traySub = widget.nativePlatform.onTrayAction.listen((action) {
      switch (action) {
        case 'open':
          widget.nativePlatform.showWindow().catchError((_) {});
          break;
        case 'hide':
          widget.nativePlatform.hideToTray().catchError((_) {});
          break;
        case 'exit':
          _shutdownAndExit();
          break;
      }
    });
  }

  @override
  void dispose() {
    _eventPollTimer?.cancel();
    _hostPollTimer?.cancel();
    _presenceTimer?.cancel();
    _accessPollTimer?.cancel();
    _hostChatBackupTimer?.cancel();
    _maxSub?.cancel();
    _focusSub?.cancel();
    _closeSub?.cancel();
    _traySub?.cancel();
    widget.nativePlatform.dispose();
    super.dispose();
  }

  // ===========================================================================
  // Toasts
  // ===========================================================================

  void _addToast(ToastKind kind, String message) {
    if (!mounted) return;
    final id = _toastSeq++;
    setState(() {
      if (_toasts.length >= 5) {
        _toasts.removeRange(0, _toasts.length - 4);
      }
      _toasts.add(ToastItem(id: id, kind: kind, message: message));
    });
    Future<void>.delayed(const Duration(milliseconds: 4200), () {
      if (mounted) _dismissToast(id);
    });
  }

  void _dismissToast(int id) {
    if (!mounted) return;
    setState(() => _toasts.removeWhere((t) => t.id == id));
  }

  // ===========================================================================
  // Cierre limpio / bandeja
  // ===========================================================================

  void _handleCloseRequested() {
    if (_settings?.minimizeToTray ?? false) {
      widget.nativePlatform.hideToTray().catchError((_) {});
    } else {
      _shutdownAndExit();
    }
  }

  void _shutdownAndExit() {
    if (_shuttingDown) return;
    _shuttingDown = true;
    try {
      widget.bridge.prepareExitSync();
      widget.bridge.shutdown();
    } catch (_) {}
    widget.nativePlatform.exitApp().catchError((_) {});
  }

  // ===========================================================================
  // Polling push / estado global
  // ===========================================================================

  void _drainPushEvents() {
    if (!mounted || _shuttingDown) return;
    List<RandyEvent> events;
    try {
      events = widget.bridge.pollEvents();
    } catch (_) {
      return;
    }
    for (final ev in events) {
      switch (ev) {
        case ShowWindowEvent():
          widget.nativePlatform.showWindow().catchError((_) {});
          break;
        case ForceExitEvent():
          _shutdownAndExit();
          return;
        case HostChatMessageEvent(:final entry):
          _onIncomingHostChatEvent(entry);
          break;
        case SessionPasteNoticeEvent(:final kind, :final message):
          final tKind = switch (kind) {
            'success' => ToastKind.success,
            'error' => ToastKind.error,
            _ => ToastKind.info,
          };
          _addToast(tKind, message);
          break;
      }
    }
  }

  Future<void> _refreshAll() async {
    final results = await Future.wait([
      widget.bridge.getHostInfo().then<Object?>((v) => v).catchError((_) => null),
      widget.bridge.getInstallStatus().then<Object?>((v) => v).catchError((_) => null),
      widget.bridge.getSettings().then<Object?>((v) => v).catchError((_) => null),
      widget.bridge.listHosts().then<Object?>((v) => v).catchError((_) => null),
      widget.bridge.getAccessIdentity().then<Object?>((v) => v).catchError((_) => null),
      widget.bridge.getUpdateState().then<Object?>((v) => v).catchError((_) => null),
    ]);
    if (!mounted) return;
    setState(() {
      if (results[0] is HostInfoDto) _hostInfo = results[0] as HostInfoDto;
      if (results[1] is InstallStatusDto) _installStatus = results[1] as InstallStatusDto;
      if (results[2] is SettingsDto) {
        _settings = results[2] as SettingsDto;
        widget.nativePlatform
            .setMinimizeToTray(_settings!.minimizeToTray)
            .catchError((_) {});
      }
      if (results[3] is List<HostItemDto>) _hosts = results[3] as List<HostItemDto>;
      if (results[4] is AccessIdentityDto) {
        _identity = results[4] as AccessIdentityDto;
        _prevIdentity = _identity;
      }
      if (results[5] is UpdateStateDto) _updateState = results[5] as UpdateStateDto;
    });
    _syncHostChatBackupTimer();
    _restartAccessPolling();
    _pollPresence();
  }

  Future<void> _pollHostAndUpdate() async {
    try {
      final host = await widget.bridge.getHostInfo();
      final upd = await widget.bridge.getUpdateState();
      if (!mounted) return;
      setState(() {
        _hostInfo = host;
        _updateState = upd;
      });
      _syncHostChatBackupTimer();
    } catch (_) {}
  }

  Future<void> _pollPresence() async {
    if (_hosts.isEmpty) return;
    try {
      final res = await widget.bridge.checkPresence(_hosts.map((h) => h.address).toList());
      if (mounted) setState(() => _presence = res);
    } catch (_) {}
  }

  Future<AccessIdentityDto?> _refreshIdentity({bool notifyTransition = true}) async {
    if (_accessRefreshInFlight) return null;
    _accessRefreshInFlight = true;
    try {
      final next = await widget.bridge.getAccessIdentity();
      final prev = _prevIdentity;
      _prevIdentity = next;
      if (mounted) {
        setState(() => _identity = next);
        _restartAccessPolling();
      }
      if (notifyTransition && prev != null) {
        if (prev.revoked && next.authenticated && !next.revoked) {
          final roleLabel = next.role == 'senior' ? 'SENIOR' : 'JUNIOR';
          _addToast(ToastKind.success, 'Tu acceso $roleLabel fue reactivado automáticamente.');
        } else if (prev.authenticated && !prev.revoked && next.revoked) {
          _addToast(
            ToastKind.warning,
            'Tu acceso fue revocado temporalmente por un administrador Senior.',
          );
        } else if (prev.authenticated &&
            next.authenticated &&
            !next.revoked &&
            prev.role != next.role &&
            next.role != null) {
          final roleLabel = next.role == 'senior' ? 'SENIOR' : 'JUNIOR';
          _addToast(ToastKind.info, 'Tu rol se actualizó a $roleLabel.');
        }
      }
      return next;
    } catch (_) {
      return null;
    } finally {
      _accessRefreshInFlight = false;
    }
  }

  void _restartAccessPolling() {
    _accessPollTimer?.cancel();
    if (!(_identity?.hasSavedKey ?? false)) return;
    final fast = _activeSection == NavSection.access || (_identity?.revoked ?? false);
    final interval = Duration(seconds: fast ? 6 : 25);
    _accessPollTimer = Timer.periodic(interval, (_) {
      if (_windowFocused) {
        _refreshIdentity(notifyTransition: true);
      }
    });
  }

  void _handleIdentityChange(AccessIdentityDto next) {
    _prevIdentity = next;
    setState(() => _identity = next);
    _restartAccessPolling();
  }

  // ===========================================================================
  // Chat local (host) — nunca auto-abre por historial viejo, sí en fromRemote vivo
  // ===========================================================================

  Future<void> _loadInitialHostChat() async {
    final epoch = _hostChatEpoch;
    try {
      final list = await widget.bridge.getHostChatMessages();
      if (mounted && _hostChatEpoch == epoch) {
        _applyHostChatSnapshot(list, autoOpenOnNewRemote: false);
      }
    } catch (_) {}
  }

  void _syncHostChatBackupTimer() {
    final activeClients = _hostInfo?.activeClients ?? 0;
    if (activeClients <= 0) {
      _hostChatBackupTimer?.cancel();
      _hostChatBackupTimer = null;
      return;
    }
    if (_hostChatBackupTimer != null) return;
    _hostChatBackupTimer = Timer.periodic(const Duration(milliseconds: 2500), (_) async {
      final epoch = _hostChatEpoch;
      try {
        final list = await widget.bridge.getHostChatMessages();
        if (mounted && _hostChatEpoch == epoch) {
          _applyHostChatSnapshot(list, autoOpenOnNewRemote: true);
        }
      } catch (_) {}
    });
  }

  void _applyHostChatSnapshot(
    List<ChatEntryDto> list, {
    required bool autoOpenOnNewRemote,
  }) {
    final sorted = List<ChatEntryDto>.from(list)..sort((a, b) => a.id.compareTo(b.id));
    final isInitialBaseline = !_hostChatInitialized;
    _hostChatInitialized = true;

    setState(() {
      if (!autoOpenOnNewRemote && !isInitialBaseline) {
        final byId = <int, ChatEntryDto>{};
        for (final m in sorted) {
          byId[m.id] = m;
        }
        for (final m in _hostChatMessages) {
          byId[m.id] = m;
        }
        _hostChatMessages = byId.values.toList()..sort((a, b) => a.id.compareTo(b.id));
      } else {
        _hostChatMessages = sorted;
      }
    });

    if (sorted.isEmpty) {
      _lastProcessedRemoteId = 0;
      _lastProcessedRemoteSig = '';
      _lastSeenHostChatId = 0;
      return;
    }

    final maxAnyId = sorted.last.id;
    ChatEntryDto? latestRemote;
    for (final m in sorted) {
      if (m.fromRemote && (latestRemote == null || m.id >= latestRemote.id)) {
        latestRemote = m;
      }
    }
    final maxRemoteId = latestRemote?.id ?? 0;
    final latestSig = latestRemote != null
        ? '${latestRemote.id}:${latestRemote.timestampUnix}:${latestRemote.text}'
        : '';

    final idsReset = maxAnyId < _lastProcessedRemoteId ||
        maxAnyId < _lastSeenHostChatId ||
        (latestRemote != null &&
            maxRemoteId == _lastProcessedRemoteId &&
            _lastProcessedRemoteSig.isNotEmpty &&
            latestSig != _lastProcessedRemoteSig);
    if (idsReset) {
      _lastProcessedRemoteId = 0;
      _lastProcessedRemoteSig = '';
      _lastSeenHostChatId = 0;
    }

    if (isInitialBaseline || !autoOpenOnNewRemote) {
      if (maxRemoteId >= _lastProcessedRemoteId) {
        _lastProcessedRemoteId = maxRemoteId;
        if (latestSig.isNotEmpty) _lastProcessedRemoteSig = latestSig;
      }
      if (maxAnyId > _lastSeenHostChatId) {
        _lastSeenHostChatId = maxAnyId;
      }
      return;
    }

    if (latestRemote != null && maxRemoteId > _lastProcessedRemoteId) {
      _lastProcessedRemoteId = maxRemoteId;
      _lastProcessedRemoteSig = latestSig;
      setState(() => _hostChatOpen = true);
      widget.nativePlatform.showWindow().catchError((_) {});
    }
  }

  void _onIncomingHostChatEvent(ChatEntryDto msg) {
    _hostChatInitialized = true;
    final msgSig = '${msg.id}:${msg.timestampUnix}:${msg.text}';
    final isSame = msg.fromRemote &&
        msg.id == _lastProcessedRemoteId &&
        msgSig == _lastProcessedRemoteSig;
    final idsReset = msg.id < _lastProcessedRemoteId ||
        (msg.fromRemote &&
            msg.id == _lastProcessedRemoteId &&
            _lastProcessedRemoteSig.isNotEmpty &&
            !isSame);
    if (idsReset) {
      _lastProcessedRemoteId = 0;
      _lastProcessedRemoteSig = '';
      _lastSeenHostChatId = 0;
    }

    setState(() {
      if (idsReset) {
        _hostChatMessages = [msg];
      } else {
        final idx = _hostChatMessages.indexWhere((m) => m.id == msg.id);
        final next = List<ChatEntryDto>.from(_hostChatMessages);
        if (idx >= 0) {
          next[idx] = msg;
        } else {
          next.add(msg);
        }
        next.sort((a, b) => a.id.compareTo(b.id));
        _hostChatMessages = next;
      }
    });

    if (msg.fromRemote && msg.id > _lastProcessedRemoteId) {
      _lastProcessedRemoteId = msg.id;
      _lastProcessedRemoteSig = msgSig;
      setState(() => _hostChatOpen = true);
      widget.nativePlatform.showWindow().catchError((_) {});
    }
  }

  int get _unreadHostChatCount {
    if (_hostChatOpen && _activeTab == 'home') return 0;
    return _hostChatMessages
        .where((m) => m.fromRemote && m.id > _lastSeenHostChatId)
        .length;
  }

  void _toggleHostChatOpen(bool nextOpen) {
    if (nextOpen) {
      for (final m in _hostChatMessages) {
        if (m.id > _lastSeenHostChatId) _lastSeenHostChatId = m.id;
      }
    }
    setState(() => _hostChatOpen = nextOpen);
  }

  Future<void> _sendHostChatReply(String text) async {
    try {
      await widget.bridge.sendHostChatReply(text);
      final epoch = _hostChatEpoch;
      final list = await widget.bridge.getHostChatMessages().catchError((_) => <ChatEntryDto>[]);
      if (mounted && _hostChatEpoch == epoch && list.isNotEmpty) {
        _applyHostChatSnapshot(list, autoOpenOnNewRemote: true);
      }
    } catch (err) {
      _addToast(ToastKind.error, 'No se pudo enviar tu respuesta: $err');
      rethrow;
    }
  }

  Future<void> _clearHostChat() async {
    try {
      _hostChatEpoch += 1;
      await widget.bridge.clearHostChat();
      if (!mounted) return;
      setState(() {
        _hostChatMessages = [];
        _hostChatOpen = false;
        _lastSeenHostChatId = 0;
        _lastProcessedRemoteId = 0;
        _lastProcessedRemoteSig = '';
      });
      _addToast(ToastKind.info, 'Historial de chat con soporte limpiado.');
    } catch (err) {
      _addToast(ToastKind.error, 'No se pudo limpiar el chat: $err');
    }
  }

  // ===========================================================================
  // Acciones de host / equipos / sesiones
  // ===========================================================================

  Future<void> _copyLocalId() async {
    final idText = (_hostInfo?.formattedId.isNotEmpty ?? false)
        ? _hostInfo!.formattedId
        : (_hostInfo?.hostId ?? '');
    if (idText.isEmpty) return;
    await widget.bridge.copyText(idText);
    if (!mounted) return;
    setState(() => _copiedId = true);
    _addToast(ToastKind.success, 'ID $idText copiado al portapapeles.');
    Future<void>.delayed(const Duration(milliseconds: 1800), () {
      if (mounted) setState(() => _copiedId = false);
    });
  }

  Future<void> _connect({
    required String address,
    required String title,
    required String codec,
    required int quality,
    required int fps,
    String password = '',
  }) async {
    if (_identity != null && _identity!.requireClientAuth && !_identity!.canControl) {
      _addToast(
        ToastKind.warning,
        'La política activa exige una clave válida en Roles y Accesos para controlar equipos.',
      );
      setState(() {
        _activeTab = 'home';
        _activeSection = NavSection.access;
      });
      return;
    }

    try {
      final sessionId = await widget.bridge.connectSession(
        address: address,
        title: title,
        password: password,
        codec: codec,
        quality: quality,
        fps: fps,
      );
      if (!mounted) return;
      final newTab = SessionTabState(
        sessionId: sessionId,
        address: address,
        title: title,
        codec: codec,
        quality: quality,
        fps: fps,
      );
      setState(() {
        _sessions.add(newTab);
        _activeTab = sessionId;
      });
      widget.bridge.listHosts().then((list) {
        if (mounted) setState(() => _hosts = list);
      }).catchError((_) {});
    } catch (err) {
      _addToast(ToastKind.error, 'No se pudo iniciar la sesión: $err');
    }
  }

  Future<void> _closeSession(String sessionId) async {
    if (_isFullscreen && _activeTab == sessionId) {
      _setFullscreen(false);
    }
    setState(() {
      _sessions.removeWhere((s) => s.sessionId == sessionId);
      if (_activeTab == sessionId) _activeTab = 'home';
    });
    await widget.bridge.disconnectSession(sessionId).catchError((_) {});
    widget.bridge.listHosts().then((list) {
      if (mounted) setState(() => _hosts = list);
    }).catchError((_) {});
  }

  Future<void> _reconnectWithPassword(SessionTabState tab, String password) async {
    await _closeSession(tab.sessionId);
    await _connect(
      address: tab.address,
      title: tab.title,
      codec: tab.codec,
      quality: tab.quality,
      fps: tab.fps,
      password: password,
    );
  }

  void _updateTab(String sessionId, TabUpdater updater) {
    if (!mounted) return;
    final idx = _sessions.indexWhere((s) => s.sessionId == sessionId);
    if (idx < 0) return;
    setState(() {
      _sessions[idx] = updater(_sessions[idx]);
    });
  }

  void _setFullscreen(bool fs) {
    if (_isFullscreen == fs) return;
    setState(() => _isFullscreen = fs);
    widget.nativePlatform.setFullscreen(fs).catchError((_) {});
  }

  Future<void> _openQuickConnectPalette() async {
    if (!mounted ||
        _activeTab != 'home' ||
        _quickConnectOpen ||
        (_updateState?.mandatory ?? false)) {
      return;
    }
    _quickConnectOpen = true;
    try {
      await showDialog<void>(
        context: context,
        barrierDismissible: true,
        barrierColor: Obsidian.a(const Color(0xFF000000), 0.72),
        builder: (_) => QuickConnectPalette(
          hosts: _hosts,
          presence: _presence,
          onConnect: ({
            required String address,
            required String title,
            required String codec,
            required int quality,
            required int fps,
          }) =>
              _connect(
            address: address,
            title: title,
            codec: codec,
            quality: quality,
            fps: fps,
          ),
        ),
      );
    } finally {
      _quickConnectOpen = false;
    }
  }

  Future<void> _openHostModal({HostItemDto? editingHost, String initialAddress = ''}) async {
    await showDialog<void>(
      context: context,
      barrierColor: Obsidian.a(const Color(0xFF000000), 0.70),
      builder: (_) => HostEditorDialog(
        editingHost: editingHost,
        initialAddress: initialAddress,
        onSave: ({String? id, required String name, required String address, required int colorIdx}) async {
          await widget.bridge.saveHost(id: id, name: name, address: address, colorIdx: colorIdx);
          final updated = await widget.bridge.listHosts();
          if (mounted) setState(() => _hosts = updated);
          _addToast(ToastKind.success, 'Equipo "$name" guardado correctamente.');
        },
      ),
    );
  }

  Future<void> _openPasswordModal({
    required String address,
    required String title,
    required String codec,
    required int quality,
    required int fps,
  }) async {
    final pwd = await showDialog<String>(
      context: context,
      barrierColor: Obsidian.a(const Color(0xFF000000), 0.70),
      builder: (_) => PasswordConnectDialog(hostTitle: title, hostAddress: address),
    );
    if (pwd != null) {
      await _connect(
        address: address,
        title: title,
        codec: codec,
        quality: quality,
        fps: fps,
        password: pwd,
      );
    }
  }

  Future<void> _deleteHost(HostItemDto host) async {
    try {
      await widget.bridge.deleteHost(host.address);
      if (mounted) {
        setState(() => _hosts.removeWhere((h) => h.address == host.address));
      }
      _addToast(ToastKind.info, 'Equipo "${host.name}" eliminado.');
    } catch (err) {
      _addToast(ToastKind.error, err.toString());
    }
  }

  Future<void> _toggleFavorite(HostItemDto host) async {
    try {
      await widget.bridge.toggleFavorite(host.address);
      if (mounted) {
        setState(() {
          _hosts = _hosts
              .map((h) => h.address == host.address ? h.copyWith(favorite: !h.favorite) : h)
              .toList();
        });
      }
    } catch (err) {
      _addToast(ToastKind.error, err.toString());
    }
  }

  Future<void> _checkUpdate() async {
    try {
      await widget.bridge.checkUpdateNow(silent: false);
      final next = await widget.bridge.getUpdateState();
      if (mounted) setState(() => _updateState = next);
      if (next.kind == 'up_to_date') {
        _addToast(ToastKind.success, 'RandyDesk ya se encuentra en la última versión.');
      }
    } catch (err) {
      _addToast(ToastKind.error, err.toString());
    }
  }

  Future<void> _applyUpdate() async {
    try {
      await widget.bridge.applyUpdateNow();
      final next = await widget.bridge.getUpdateState();
      if (mounted) setState(() => _updateState = next);
    } catch (err) {
      _addToast(ToastKind.error, err.toString());
    }
  }

  Future<void> _toggleMinimizeToTray(bool enabled) async {
    final prev = _settings?.minimizeToTray ?? false;
    setState(() {
      if (_settings != null) _settings = _settings!.copyWith(minimizeToTray: enabled);
    });
    try {
      final saved = await widget.bridge.setMinimizeToTray(enabled);
      await widget.nativePlatform.setMinimizeToTray(saved).catchError((_) {});
      if (mounted) {
        setState(() {
          if (_settings != null) _settings = _settings!.copyWith(minimizeToTray: saved);
        });
      }
      _addToast(
        ToastKind.success,
        saved
            ? 'Al pulsar X, RandyDesk se ocultará en la bandeja del sistema (ícono R).'
            : 'Al pulsar X, RandyDesk se cerrará por completo.',
      );
    } catch (err) {
      if (mounted) {
        setState(() {
          if (_settings != null) _settings = _settings!.copyWith(minimizeToTray: prev);
        });
      }
      _addToast(ToastKind.error, 'No se pudo guardar el ajuste de bandeja: $err');
    }
  }

  Future<void> _handleLocalSystemAction() async {
    if (_hostInfo == null || _systemNoticeBusy) return;
    setState(() => _systemNoticeBusy = true);
    try {
      final needsInstall = !(_installStatus?.installed ?? false) ||
          !(_installStatus?.runningFromInstalled ?? false);
      if (needsInstall) {
        await widget.bridge.installApp();
        _addToast(
          ToastKind.success,
          'Instalando RandyDesk en Windows... La versión instalada se abrirá en unos segundos.',
        );
      } else if (_hostInfo!.serviceStatus == 'stopped') {
        await widget.bridge.startService();
        await _refreshAll();
        _addToast(ToastKind.success, 'Servicio Windows SYSTEM iniciado correctamente.');
      } else {
        await widget.bridge.installService();
        await _refreshAll();
        _addToast(ToastKind.success, 'Servicio Windows SYSTEM activado correctamente.');
      }
    } catch (err) {
      _addToast(ToastKind.error, err.toString());
    } finally {
      if (mounted) setState(() => _systemNoticeBusy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final showLocalSystemBanner = _activeTab == 'home' &&
        _hostInfo != null &&
        !_hostInfo!.isSystem &&
        _hostInfo!.serviceStatus != 'running' &&
        _hostInfo!.serviceStatus != 'pending' &&
        !_systemNoticeDismissed;

    final needsWinInstall = !(_installStatus?.installed ?? false) ||
        !(_installStatus?.runningFromInstalled ?? false);
    final localSystemActionLabel = needsWinInstall
        ? 'Instalar en Windows'
        : (_hostInfo?.serviceStatus == 'stopped'
            ? 'Iniciar servicio SYSTEM'
            : 'Activar servicio SYSTEM');

    final allowQuickConnectShortcut =
        _activeTab == 'home' && !(_updateState?.mandatory ?? false) && !_quickConnectOpen;

    return CallbackShortcuts(
      bindings: allowQuickConnectShortcut
          ? <ShortcutActivator, VoidCallback>{
              const SingleActivator(LogicalKeyboardKey.keyK, control: true):
                  _openQuickConnectPalette,
            }
          : const <ShortcutActivator, VoidCallback>{},
      child: Focus(
        autofocus: true,
        child: Scaffold(
          backgroundColor: Obsidian.canvas,
          body: Stack(
            children: [
              Column(
                children: [
                  if (!_isFullscreen)
                    TitleBar(
                      activeTab: _activeTab,
                      sessions: _sessions,
                      identity: _identity,
                      minimizeToTray: _settings?.minimizeToTray ?? false,
                      isMaximized: _isMaximized,
                      onSelectHome: () => setState(() => _activeTab = 'home'),
                      onSelectSession: (sid) => setState(() => _activeTab = sid),
                      onCloseSession: _closeSession,
                      onClickRolePill: () => setState(() {
                        _activeTab = 'home';
                        _activeSection = NavSection.access;
                      }),
                      onHideToTray: () => widget.nativePlatform.hideToTray().catchError((_) {}),
                      onStartDrag: () => widget.nativePlatform.startDrag().catchError((_) {}),
                      onMinimize: () => widget.nativePlatform.minimize().catchError((_) {}),
                      onToggleMaximize: () => widget.nativePlatform.toggleMaximize().then((v) {
                        if (mounted) setState(() => _isMaximized = v);
                      }).catchError((_) {}),
                      onRequestClose: _handleCloseRequested,
                    ),

                  Expanded(
                    child: IndexedStack(
                      index: _activeTab == 'home'
                          ? 0
                          : (_sessions.indexWhere((s) => s.sessionId == _activeTab) + 1)
                              .clamp(0, _sessions.length),
                      children: [
                        // 0: Inicio (Sidebar + Hosts/Access/Settings)
                        Row(
                          children: [
                            Sidebar(
                              activeSection: _activeSection,
                              onSelectSection: (sec) {
                                setState(() => _activeSection = sec);
                                _restartAccessPolling();
                                if (sec == NavSection.access && (_identity?.hasSavedKey ?? false)) {
                                  _refreshIdentity(notifyTransition: true);
                                }
                              },
                              hostInfo: _hostInfo,
                              installStatus: _installStatus,
                              settings: _settings,
                              identity: _identity,
                              updateState: _updateState,
                              onCopyId: _copyLocalId,
                              copiedId: _copiedId,
                              onCheckUpdate: _checkUpdate,
                              onApplyUpdate: _applyUpdate,
                            ),
                            Expanded(
                              child: AnimatedSwitcher(
                                duration: const Duration(milliseconds: 140),
                                switchInCurve: Curves.easeOutCubic,
                                switchOutCurve: Curves.easeInCubic,
                                layoutBuilder: (currentChild, previousChildren) => Stack(
                                  fit: StackFit.expand,
                                  children: [
                                    ...previousChildren,
                                    ?currentChild,
                                  ],
                                ),
                                child: switch (_activeSection) {
                                  NavSection.hosts => HostsView(
                                      key: const ValueKey(NavSection.hosts),
                                      hosts: _hosts,
                                      presence: _presence,
                                      onConnect: ({
                                        required String address,
                                        required String title,
                                        required String codec,
                                        required int quality,
                                        required int fps,
                                      }) =>
                                          _connect(
                                        address: address,
                                        title: title,
                                        codec: codec,
                                        quality: quality,
                                        fps: fps,
                                      ),
                                      onConnectWithPassword: ({
                                        required String address,
                                        required String title,
                                        required String codec,
                                        required int quality,
                                        required int fps,
                                      }) =>
                                          _openPasswordModal(
                                        address: address,
                                        title: title,
                                        codec: codec,
                                        quality: quality,
                                        fps: fps,
                                      ),
                                      onOpenAddModal: (prefill) =>
                                          _openHostModal(initialAddress: prefill),
                                      onOpenEditModal: (host) => _openHostModal(editingHost: host),
                                      onDeleteHost: _deleteHost,
                                      onToggleFavorite: _toggleFavorite,
                                      onOpenQuickConnect: _openQuickConnectPalette,
                                      showLocalSystemBanner: showLocalSystemBanner,
                                      localSystemActionLabel: localSystemActionLabel,
                                      localSystemBusy: _systemNoticeBusy,
                                      onLocalSystemAction: _handleLocalSystemAction,
                                      onDismissLocalSystemBanner: () =>
                                          setState(() => _systemNoticeDismissed = true),
                                    ),
                                  NavSection.access => AccessView(
                                      key: const ValueKey(NavSection.access),
                                      bridge: widget.bridge,
                                      identity: _identity,
                                      minimizeToTray: _settings?.minimizeToTray ?? false,
                                      onIdentityChange: _handleIdentityChange,
                                      onRefreshIdentity: () =>
                                          _refreshIdentity(notifyTransition: false),
                                      onToggleMinimizeToTray: _toggleMinimizeToTray,
                                      onHideToTray: () =>
                                          widget.nativePlatform.hideToTray().catchError((_) {}),
                                      onToast: _addToast,
                                    ),
                                  NavSection.settings => SettingsView(
                                      key: const ValueKey(NavSection.settings),
                                      bridge: widget.bridge,
                                      hostInfo: _hostInfo,
                                      installStatus: _installStatus,
                                      settings: _settings,
                                      isSenior: _identity?.isSenior ?? false,
                                      minimizeToTray: _settings?.minimizeToTray ?? false,
                                      onToggleMinimizeToTray: _toggleMinimizeToTray,
                                      onHideToTray: () =>
                                          widget.nativePlatform.hideToTray().catchError((_) {}),
                                      onRefreshAll: _refreshAll,
                                      onToast: _addToast,
                                    ),
                                },
                              ),
                            ),
                          ],
                        ),

                        // 1..N: Sesiones remotas mantenidas vivas (preservan textura GPU/RGBA al cambiar de pestaña)
                        for (final tab in _sessions)
                          SessionView(
                            key: ValueKey(tab.sessionId),
                            tab: tab,
                            bridge: widget.bridge,
                            nativePlatform: widget.nativePlatform,
                            onToast: _addToast,
                            onCloseSession: _closeSession,
                            onReconnectWithPassword: _reconnectWithPassword,
                            onFullscreenChanged: _setFullscreen,
                            onUpdateTab: _updateTab,
                          ),
                      ],
                    ),
                  ),
                ],
              ),

              // Chat flotante de soporte (equipo local)
              if (_activeTab == 'home' && (_hostChatMessages.isNotEmpty || _hostChatOpen))
                HostChatWidget(
                  messages: _hostChatMessages,
                  open: _hostChatOpen,
                  unreadCount: _unreadHostChatCount,
                  activeClients: _hostInfo?.activeClients ?? 0,
                  onToggleOpen: _toggleHostChatOpen,
                  onSendReply: _sendHostChatReply,
                  onClearHistory: _clearHostChat,
                ),

              // Actualización obligatoria bloqueante
              if (_updateState?.mandatory ?? false)
                MandatoryUpdateModal(
                  updateState: _updateState!,
                  currentVersion: _settings?.version ?? '2.0.3',
                  onApply: _applyUpdate,
                  onRetryCheck: _checkUpdate,
                ),

              // Notificaciones flotantes
              ToastOverlay(toasts: _toasts, onDismiss: _dismissToast),
            ],
          ),
        ),
      ),
    );
  }
}
