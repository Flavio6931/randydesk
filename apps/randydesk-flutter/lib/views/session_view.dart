import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' show ImageFilter;

import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';

import '../ffi/native_platform.dart';
import '../ffi/randydesk_bridge.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import '../widgets/file_manager_drawer.dart';
import '../widgets/obsidian_primitives.dart';
import '../widgets/remote_canvas_widget.dart';
import '../widgets/session_chat_panel.dart';

enum _SessionPopover { none, quality, actions, monitors }

String _codecLabel(String codec) {
  switch (codec.toLowerCase()) {
    case 'h264':
      return 'H.264';
    case 'lz4rgba':
    case 'lz4':
      return 'LZ4';
    default:
      return 'JPEG';
  }
}

/// Vista completa de sesión remota con lienzo GPU externo, barra flotante Obsidian 2.0,
/// popovers de calidad/acciones/monitores, banner UIPI, gestor de archivos y chat técnico.
class SessionView extends StatefulWidget {
  const SessionView({
    super.key,
    required this.tab,
    required this.bridge,
    required this.nativePlatform,
    required this.onToast,
    required this.onCloseSession,
    required this.onReconnectWithPassword,
    required this.onFullscreenChanged,
    required this.onUpdateTab,
  });

  final SessionTabState tab;
  final RandyDeskBridge bridge;
  final NativePlatform nativePlatform;
  final ToastCallback onToast;
  final void Function(String sessionId) onCloseSession;
  final Future<void> Function(SessionTabState tab, String password) onReconnectWithPassword;
  final ValueChanged<bool> onFullscreenChanged;
  final void Function(String sessionId, TabUpdater updater) onUpdateTab;

  @override
  State<SessionView> createState() => _SessionViewState();
}

class _SessionViewState extends State<SessionView> {
  final TextEditingController _pinCtrl = TextEditingController();

  _SessionPopover _activePopover = _SessionPopover.none;
  String _remoteBrowseDir = '';
  bool _chatSending = false;
  bool _showPin = false;
  bool _installCooldown = false;
  bool _prevUipiBlocked = false;
  int _lastSeenChatId = 0;
  bool _windowFocused = true;
  bool _lastPushedKeyCapture = false;
  bool _fullscreenHudVisible = false;

  Timer? _pollTimer;
  Timer? _installCooldownTimer;
  Timer? _fullscreenHudHideTimer;
  StreamSubscription<bool>? _focusSub;

  @override
  void initState() {
    super.initState();
    _focusSub = widget.nativePlatform.onWindowFocusChanged.listen((focused) {
      _windowFocused = focused;
      _syncSystemKeyboardCapture();
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      _pollState();
      _syncSystemKeyboardCapture();
    });
    _pollTimer = Timer.periodic(const Duration(milliseconds: 500), (_) => _pollState());
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _syncSystemKeyboardCapture();
    });
  }

  @override
  void didUpdateWidget(covariant SessionView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.tab.sessionId != widget.tab.sessionId) {
      if (_lastPushedKeyCapture) {
        _lastPushedKeyCapture = false;
        unawaited(
          widget.bridge.setSessionKeyboardCapture(oldWidget.tab.sessionId, false).catchError((_) {}),
        );
      }
      _activePopover = _SessionPopover.none;
      _remoteBrowseDir = '';
      _prevUipiBlocked = false;
      _lastSeenChatId = 0;
      _pollState();
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _syncSystemKeyboardCapture();
    });
  }

  @override
  void dispose() {
    _pollTimer?.cancel();
    _installCooldownTimer?.cancel();
    _fullscreenHudHideTimer?.cancel();
    _focusSub?.cancel();
    _pinCtrl.dispose();
    if (_lastPushedKeyCapture) {
      _lastPushedKeyCapture = false;
      unawaited(
        widget.bridge.setSessionKeyboardCapture(widget.tab.sessionId, false).catchError((_) {}),
      );
    }
    super.dispose();
  }

  void _syncSystemKeyboardCapture() {
    if (!mounted) return;
    final activeTab = TickerMode.valuesOf(context).enabled;
    final isConnected = widget.tab.status == 'connected';
    final shouldCapture = activeTab &&
        _windowFocused &&
        isConnected &&
        widget.tab.keyboardCapture &&
        !widget.tab.viewOnly &&
        !widget.tab.fileDrawerOpen &&
        !widget.tab.chatOpen &&
        _activePopover == _SessionPopover.none;

    if (shouldCapture != _lastPushedKeyCapture) {
      _lastPushedKeyCapture = shouldCapture;
      unawaited(
        widget.bridge
            .setSessionKeyboardCapture(widget.tab.sessionId, shouldCapture)
            .catchError((_) {}),
      );
    }
  }

  void _pollState() {
    if (!mounted) return;
    SessionStateDto next;
    try {
      next = widget.bridge.getSessionStateSync(widget.tab.sessionId);
    } catch (_) {
      return;
    }

    var maxSeen = _lastSeenChatId;
    if (widget.tab.chatOpen) {
      for (final m in next.chatMessages) {
        if (m.id > maxSeen) maxSeen = m.id;
      }
      _lastSeenChatId = maxSeen;
    }
    final unread = widget.tab.chatOpen
        ? 0
        : next.chatMessages.where((m) => !m.fromSelf && m.id > _lastSeenChatId).length;

    final newUipiEpisode = next.remoteUipiBlocked && !_prevUipiBlocked;
    _prevUipiBlocked = next.remoteUipiBlocked;

    widget.onUpdateTab(widget.tab.sessionId, (cur) {
      final resetBlock = !next.isConnected ? false : cur.blockRemoteInput;
      final nextDismissed = !next.isConnected
          ? false
          : (newUipiEpisode ? false : cur.uipiBannerDismissed);
      return cur.copyWith(
        state: next,
        chatUnread: unread,
        blockRemoteInput: resetBlock,
        uipiBannerDismissed: nextDismissed,
      );
    });
  }

  void _setPopover(_SessionPopover next) {
    setState(() {
      _activePopover = next;
      if (next != _SessionPopover.none && widget.tab.fullscreen) {
        _fullscreenHudVisible = true;
        _fullscreenHudHideTimer?.cancel();
      }
    });
    _syncSystemKeyboardCapture();
  }

  void _showFullscreenHud() {
    _fullscreenHudHideTimer?.cancel();
    if (!_fullscreenHudVisible) {
      setState(() => _fullscreenHudVisible = true);
    }
  }

  void _scheduleHideFullscreenHud() {
    _fullscreenHudHideTimer?.cancel();
    if (_activePopover != _SessionPopover.none) return;
    _fullscreenHudHideTimer = Timer(const Duration(milliseconds: 520), () {
      if (!mounted || _activePopover != _SessionPopover.none) return;
      if (_fullscreenHudVisible) {
        setState(() => _fullscreenHudVisible = false);
      }
    });
  }

  Future<void> _pushVideoSettings({
    String? codec,
    int? quality,
    int? fps,
    int? scalePct,
  }) async {
    try {
      await widget.bridge.setSessionVideo(
        widget.tab.sessionId,
        codec: codec ?? widget.tab.codec,
        quality: quality ?? widget.tab.quality,
        fps: fps ?? widget.tab.fps,
        scalePct: scalePct ?? widget.tab.scalePct,
      );
    } catch (err) {
      if (!mounted) return;
      widget.onToast(ToastKind.error, 'Error al aplicar ajustes: $err');
    }
  }

  Future<void> _pushAudioSettings({required bool enabled, double? volume}) async {
    try {
      await widget.bridge.setSessionAudio(
        widget.tab.sessionId,
        enabled,
        volume: volume ?? widget.tab.audioVolume,
      );
    } catch (err) {
      if (!mounted) return;
      widget.onToast(ToastKind.error, 'Error al actualizar audio: $err');
    }
  }

  Future<void> _selectMonitor(int monitorIndex) async {
    _setPopover(_SessionPopover.none);
    try {
      await widget.bridge.setSessionMonitor(widget.tab.sessionId, monitorIndex);
    } catch (err) {
      if (!mounted) return;
      widget.onToast(ToastKind.error, 'No se pudo cambiar de monitor: $err');
    }
  }

  Future<void> _triggerAction(String action, String label) async {
    _setPopover(_SessionPopover.none);
    try {
      await widget.bridge.sendSessionSpecial(widget.tab.sessionId, action);
      if (!mounted) return;
      widget.onToast(ToastKind.success, 'Acción enviada: $label');
    } catch (err) {
      if (!mounted) return;
      widget.onToast(ToastKind.error, '$err');
    }
  }

  Future<void> _handleToggleBlockRemoteInput() async {
    if (widget.tab.status != 'connected') return;
    final next = !widget.tab.blockRemoteInput;
    widget.onUpdateTab(widget.tab.sessionId, (t) => t.copyWith(blockRemoteInput: next));
    try {
      await widget.bridge.setSessionBlockRemoteInput(widget.tab.sessionId, next);
      if (!mounted) return;
      widget.onToast(
        next ? ToastKind.info : ToastKind.success,
        next
            ? 'Teclado y ratón físico remoto bloqueados (solo tú controlas).'
            : 'Entrada física remota desbloqueada.',
      );
    } catch (err) {
      if (!mounted) return;
      widget.onUpdateTab(widget.tab.sessionId, (t) => t.copyWith(blockRemoteInput: !next));
      widget.onToast(ToastKind.error, 'No se pudo cambiar el bloqueo remoto: $err');
    }
  }

  Future<void> _handleRequestRemoteInstall() async {
    if (widget.tab.status != 'connected' ||
        widget.tab.remoteInstallBusy ||
        _installCooldown) {
      return;
    }
    _setPopover(_SessionPopover.none);
    widget.onUpdateTab(widget.tab.sessionId, (t) => t.copyWith(remoteInstallBusy: true));
    try {
      await widget.bridge.requestRemoteInstall(widget.tab.sessionId);
      if (!mounted) return;
      widget.onToast(
        ToastKind.success,
        'Solicitud enviada al equipo remoto. Pide al usuario que pulse Sí en el aviso de Windows.',
      );
      setState(() => _installCooldown = true);
      _installCooldownTimer?.cancel();
      _installCooldownTimer = Timer(const Duration(seconds: 6), () {
        if (mounted) setState(() => _installCooldown = false);
      });
    } catch (err) {
      if (!mounted) return;
      widget.onToast(ToastKind.error, 'No se pudo solicitar la instalación remota: $err');
    } finally {
      if (mounted) {
        widget.onUpdateTab(widget.tab.sessionId, (t) => t.copyWith(remoteInstallBusy: false));
      }
    }
  }

  void _handleToggleFullscreen() {
    final next = !widget.tab.fullscreen;
    _fullscreenHudHideTimer?.cancel();
    setState(() {
      _fullscreenHudVisible = false;
      _activePopover = _SessionPopover.none;
    });
    widget.onUpdateTab(widget.tab.sessionId, (t) => t.copyWith(fullscreen: next));
    widget.onFullscreenChanged(next);
  }

  void _toggleFileDrawer() {
    _setPopover(_SessionPopover.none);
    widget.onUpdateTab(widget.tab.sessionId, (t) {
      final next = !t.fileDrawerOpen;
      return t.copyWith(
        fileDrawerOpen: next,
        chatOpen: next ? false : t.chatOpen,
      );
    });
  }

  void _toggleChat() {
    _setPopover(_SessionPopover.none);
    final messages = widget.tab.state?.chatMessages ?? const <SessionChatMessageDto>[];
    if (!widget.tab.chatOpen) {
      for (final m in messages) {
        if (m.id > _lastSeenChatId) _lastSeenChatId = m.id;
      }
    }
    widget.onUpdateTab(widget.tab.sessionId, (t) {
      final next = !t.chatOpen;
      return t.copyWith(
        chatOpen: next,
        fileDrawerOpen: next ? false : t.fileDrawerOpen,
        chatUnread: next ? 0 : t.chatUnread,
      );
    });
  }

  Future<void> _handleSendChat(String text) async {
    final clean = text.trim();
    if (clean.isEmpty || _chatSending || widget.tab.status != 'connected') return;
    setState(() => _chatSending = true);
    try {
      await widget.bridge.sendSessionChat(widget.tab.sessionId, clean);
      if (!mounted) return;
      _pollState();
    } catch (err) {
      if (!mounted) return;
      widget.onToast(ToastKind.error, 'No se pudo enviar el mensaje: $err');
    } finally {
      if (mounted) setState(() => _chatSending = false);
    }
  }

  Future<void> _handleCancelTransfer(int transferId) async {
    try {
      await widget.bridge.cancelFileTransfer(widget.tab.sessionId, transferId);
      if (!mounted) return;
      widget.onToast(ToastKind.info, 'Transferencia cancelada.');
    } catch (err) {
      if (!mounted) return;
      widget.onToast(ToastKind.error, 'No se pudo cancelar la transferencia: $err');
    }
  }

  @override
  Widget build(BuildContext context) {
    final tab = widget.tab;
    final state = tab.state;
    final isConnected = tab.status == 'connected';
    final canCaptureCanvasKeyboard = isConnected &&
        !tab.viewOnly &&
        !tab.chatOpen &&
        !tab.fileDrawerOpen &&
        _activePopover == _SessionPopover.none;

    final transfers = state?.transfers ?? const <FileTransferProgressDto>[];
    final hasActiveTransfers = transfers.any((t) => t.isActive || t.status == 'pending');

    final showDockedBar = !tab.fullscreen && tab.barExpanded;
    final showFullscreenOverlay =
        tab.fullscreen && (_fullscreenHudVisible || _activePopover != _SessionPopover.none);

    return Container(
      color: const Color(0xFF07090D),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // 0. Barra delgada fija de 32px ENCIMA del lienzo (cero invasión sobre el remoto)
          if (showDockedBar) _buildDockedBar(tab, state),

          // Área del lienzo remoto + overlays (100% libre de barra encima en modo normal)
          Expanded(
            child: Stack(
              fit: StackFit.expand,
              children: [
                // 1. Lienzo remoto GPU (textura externa nativamente sincronizada)
                RemoteCanvasWidget(
                  sessionId: tab.sessionId,
                  bridge: widget.bridge,
                  nativePlatform: widget.nativePlatform,
                  isConnected: isConnected,
                  remoteWidth: state?.width ?? 0,
                  remoteHeight: state?.height ?? 0,
                  cursorCss: state?.cursor ?? 'default',
                  zoomFit: tab.zoomFit,
                  viewOnly: tab.viewOnly,
                  canCaptureKeyboard: canCaptureCanvasKeyboard,
                  fileDrawerOpen: tab.fileDrawerOpen,
                  remoteBrowseDir: _remoteBrowseDir,
                  onToast: widget.onToast,
                  onCanvasInteract: () {
                    if (_activePopover != _SessionPopover.none) {
                      _setPopover(_SessionPopover.none);
                    }
                  },
                ),

                // 2. Overlay de conexión / PIN / desconexión cuando status != 'connected'
                if (!isConnected) _buildStatusOverlay(tab, state),

                // 3. Backdrop invisible para cerrar popovers al hacer clic fuera
                if (_activePopover != _SessionPopover.none)
                  Positioned.fill(
                    child: GestureDetector(
                      behavior: HitTestBehavior.translucent,
                      onTap: () => _setPopover(_SessionPopover.none),
                    ),
                  ),

                // 4a. Pestaña diminuta de rescate cuando la barra está oculta en modo ventana
                if (!tab.fullscreen && !tab.barExpanded)
                  Positioned(
                    top: 0,
                    left: 0,
                    right: 0,
                    child: Center(child: _buildCollapsedPullTab(tab)),
                  ),

                // 4b. Modo pantalla completa: zona sensible superior + HUD auto-ocultable
                if (tab.fullscreen)
                  Positioned(
                    top: 0,
                    left: 0,
                    right: 0,
                    child: MouseRegion(
                      onEnter: (_) => _showFullscreenHud(),
                      onExit: (_) => _scheduleHideFullscreenHud(),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          if (!showFullscreenOverlay)
                            Center(child: _buildFullscreenPullHandle(tab))
                          else
                            Padding(
                              padding: const EdgeInsets.only(top: 6, left: 12, right: 12),
                              child: Center(child: _buildFullscreenGlassBar(tab, state)),
                            ),
                        ],
                      ),
                    ),
                  ),

                // 4c. Popovers (Calidad / Acciones / Monitores) + banner UIPI
                if (_activePopover != _SessionPopover.none ||
                    (isConnected &&
                        (state?.remoteUipiBlocked ?? false) &&
                        !tab.uipiBannerDismissed))
                  Positioned(
                    top: showFullscreenOverlay ? 46 : 8,
                    left: 12,
                    right: 12,
                    child: Center(
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          if (_activePopover != _SessionPopover.none)
                            _buildActivePopover(tab, state),
                          if (isConnected &&
                              (state?.remoteUipiBlocked ?? false) &&
                              !tab.uipiBannerDismissed) ...[
                            if (_activePopover != _SessionPopover.none) const SizedBox(height: 8),
                            _buildUipiBanner(tab),
                          ],
                        ],
                      ),
                    ),
                  ),

                // 5. Píldora flotante inferior derecha de transferencias activas (cuando el cajón está cerrado)
                if (!tab.fileDrawerOpen && hasActiveTransfers)
                  Positioned(
                    bottom: 16,
                    right: tab.chatOpen ? 364 : 16,
                    child: _buildFloatingTransfersOverlay(transfers),
                  ),

                // 6. Panel lateral flotante de chat técnico (340 px)
                if (tab.chatOpen)
                  Positioned(
                    top: showFullscreenOverlay ? 48 : 10,
                    right: 12,
                    bottom: 14,
                    child: SessionChatPanel(
                      hostTitle: tab.title,
                      status: tab.status,
                      peerSupportsChat: state?.peerSupportsChat ?? false,
                      messages: state?.chatMessages ?? const <SessionChatMessageDto>[],
                      sending: _chatSending,
                      onSend: _handleSendChat,
                      onClose: _toggleChat,
                    ),
                  ),

                // 7. Cajón lateral de archivos (390 px derecha)
                if (tab.fileDrawerOpen)
                  Align(
                    alignment: Alignment.centerRight,
                    child: FileManagerDrawer(
                      sessionId: tab.sessionId,
                      hostTitle: tab.title,
                      bridge: widget.bridge,
                      nativePlatform: widget.nativePlatform,
                      activeTransfers: transfers,
                      onCurrentPathChange: (path) => _remoteBrowseDir = path,
                      onClose: _toggleFileDrawer,
                      onToast: widget.onToast,
                    ),
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  // ===========================================================================
  // Barra Compacta 32px (encima del lienzo) + Auto-Ocultable en Pantalla Completa
  // ===========================================================================

  Widget _buildDockedBar(SessionTabState tab, SessionStateDto? state) {
    return Container(
      height: 32,
      padding: const EdgeInsets.symmetric(horizontal: 10),
      decoration: const BoxDecoration(
        color: Obsidian.titlebar,
        border: Border(bottom: BorderSide(color: Obsidian.border)),
      ),
      child: Row(
        children: [
          _buildCompactStatusCluster(tab, state),
          const Spacer(),
          _buildCompactControlsCluster(tab, state, inFullscreen: false),
        ],
      ),
    );
  }

  Widget _buildFullscreenGlassBar(SessionTabState tab, SessionStateDto? state) {
    return DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(999),
        boxShadow: Obsidian.shadowFloating,
      ),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(999),
        child: BackdropFilter(
          filter: ImageFilter.blur(sigmaX: 14, sigmaY: 14),
          child: Container(
            height: 34,
            padding: const EdgeInsets.symmetric(horizontal: 10),
            decoration: BoxDecoration(
              color: Obsidian.a(Obsidian.glass, 0.90),
              borderRadius: BorderRadius.circular(999),
              border: Border.all(color: Obsidian.borderSoft),
            ),
            child: SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  _buildCompactStatusCluster(tab, state),
                  const _BarDivider(),
                  _buildCompactControlsCluster(tab, state, inFullscreen: true),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildCollapsedPullTab(SessionTabState tab) {
    final hasAlert = tab.blockRemoteInput || tab.viewOnly || (tab.chatUnread > 0 && !tab.chatOpen);
    final alertColor = tab.blockRemoteInput || tab.chatUnread > 0
        ? Obsidian.danger
        : Obsidian.amber;

    return Tooltip(
      message: 'Mostrar barra de controles',
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        child: GestureDetector(
          onTap: () => widget.onUpdateTab(tab.sessionId, (t) => t.copyWith(barExpanded: true)),
          child: Container(
            height: 16,
            padding: const EdgeInsets.symmetric(horizontal: 14),
            decoration: BoxDecoration(
              color: Obsidian.a(Obsidian.titlebar, 0.88),
              borderRadius: const BorderRadius.vertical(bottom: Radius.circular(8)),
              border: const Border(
                left: BorderSide(color: Obsidian.borderSoft),
                right: BorderSide(color: Obsidian.borderSoft),
                bottom: BorderSide(color: Obsidian.borderSoft),
              ),
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (hasAlert) ...[
                  ObsidianPulseDot(color: alertColor, size: 5.5, animate: true),
                  const SizedBox(width: 5),
                ],
                const Icon(LucideIcons.chevronDown, size: 11, color: Obsidian.textMuted),
              ],
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildFullscreenPullHandle(SessionTabState tab) {
    final hasAlert = tab.blockRemoteInput || (tab.chatUnread > 0 && !tab.chatOpen);
    return Container(
      height: 12,
      padding: const EdgeInsets.symmetric(horizontal: 18),
      decoration: BoxDecoration(
        color: Obsidian.a(Obsidian.glass, 0.62),
        borderRadius: const BorderRadius.vertical(bottom: Radius.circular(8)),
        border: Border(
          left: BorderSide(color: Obsidian.a(Obsidian.borderSoft, 0.65)),
          right: BorderSide(color: Obsidian.a(Obsidian.borderSoft, 0.65)),
          bottom: BorderSide(color: Obsidian.a(Obsidian.borderSoft, 0.65)),
        ),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (hasAlert) ...[
            const ObsidianPulseDot(color: Obsidian.danger, size: 5, animate: true),
            const SizedBox(width: 5),
          ],
          Container(
            width: 22,
            height: 2.5,
            decoration: BoxDecoration(
              color: Obsidian.a(Obsidian.textMuted, 0.65),
              borderRadius: BorderRadius.circular(999),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildCompactStatusCluster(SessionTabState tab, SessionStateDto? state) {
    final isConnected = tab.status == 'connected';
    final isConnecting = tab.status == 'connecting' || tab.status == 'reconnecting';
    final transportRaw = state?.transport ?? tab.transport;
    final lower = transportRaw.toLowerCase();
    final isP2P = lower.contains('p2p') || lower.contains('lan') || lower.contains('quic');
    final isRelay = lower.contains('relay');

    final Color transAccent = isP2P
        ? Obsidian.emerald
        : isRelay
            ? Obsidian.cobalt
            : Obsidian.amber;
    final Color transFg = isP2P
        ? Obsidian.emeraldLight
        : isRelay
            ? Obsidian.cobaltLight
            : Obsidian.amberLight;
    final String transLabel = isP2P
        ? 'Directo'
        : isRelay
            ? 'Relay'
            : (transportRaw.isNotEmpty ? transportRaw : 'Conectando');
    final String transTooltip = transportRaw.isNotEmpty
        ? 'Transporte activo: $transportRaw'
        : 'Estableciendo transporte cifrado';

    final Color dotColor = isConnected
        ? Obsidian.emerald
        : tab.status == 'disconnected'
            ? Obsidian.danger
            : Obsidian.amber;

    final rttMs = state?.rttMs ?? tab.rttMs;
    final telemetryParts = <String>[_codecLabel(tab.codec)];
    if (isConnected) {
      final fpsRounded = (state?.fps ?? 0).round();
      if (fpsRounded > 0) telemetryParts.add('$fpsRounded fps');
    }
    if (rttMs != null) {
      telemetryParts.add('$rttMs ms');
    }
    final telemetryText = telemetryParts.join(' · ');

    final showSinSystem = isConnected &&
        state?.remoteIsSystem == false &&
        state?.remoteIsElevated != true;
    final installBusy = tab.remoteInstallBusy || _installCooldown;

    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        ObsidianPulseDot(
          color: dotColor,
          size: 6,
          animate: isConnected || isConnecting,
        ),
        const SizedBox(width: 7),
        Text(
          telemetryText,
          style: Obsidian.mono(
            size: 10.5,
            weight: FontWeight.w500,
            color: Obsidian.textMuted,
          ),
        ),
        const SizedBox(width: 7),
        Tooltip(
          message: transTooltip,
          child: _PillBadge(
            label: transLabel,
            bg: Obsidian.a(transAccent, 0.13),
            border: Obsidian.a(transAccent, 0.30),
            fg: transFg,
          ),
        ),
        if (showSinSystem) ...[
          const SizedBox(width: 6),
          _HudPillButton(
            icon: LucideIcons.shieldAlert,
            label: tab.remoteInstallBusy
                ? 'Enviando...'
                : _installCooldown
                    ? 'Solicitado'
                    : 'Sin SYSTEM',
            tooltip:
                'El equipo remoto no ejecuta el servicio SYSTEM — clic para solicitar instalación',
            active: true,
            accent: Obsidian.amber,
            fg: Obsidian.amberLight,
            disabled: installBusy,
            onTap: _handleRequestRemoteInstall,
          ),
        ],
        if (tab.viewOnly) ...[
          const SizedBox(width: 6),
          _PillBadge(
            label: 'Solo lectura',
            bg: Obsidian.a(Obsidian.amber, 0.14),
            border: Obsidian.a(Obsidian.amber, 0.32),
            fg: Obsidian.amberLight,
          ),
        ],
        if (tab.blockRemoteInput) ...[
          const SizedBox(width: 6),
          _HudPillButton(
            icon: LucideIcons.ban,
            label: 'PC bloqueada',
            tooltip: 'Entrada física remota bloqueada — clic para desbloquear',
            active: true,
            accent: Obsidian.danger,
            fg: Obsidian.dangerLight,
            onTap: _handleToggleBlockRemoteInput,
          ),
        ],
      ],
    );
  }

  Widget _buildCompactControlsCluster(
    SessionTabState tab,
    SessionStateDto? state, {
    required bool inFullscreen,
  }) {
    final isConnected = tab.status == 'connected';
    final monitors = state?.monitors ?? const <MonitorInfoDto>[];
    final activeMonitor = state?.activeMonitor ?? 0;

    return Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        // Pantalla / Monitores
        if (monitors.length > 1) ...[
          _HudIconButton(
            icon: LucideIcons.monitor,
            tooltip: 'Cambiar monitor remoto (${activeMonitor + 1}/${monitors.length})',
            iconColor: _activePopover == _SessionPopover.monitors
                ? Obsidian.cobaltLight
                : Obsidian.textSoft,
            active: _activePopover == _SessionPopover.monitors,
            accent: Obsidian.cobalt,
            onTap: () => _setPopover(
              _activePopover == _SessionPopover.monitors
                  ? _SessionPopover.none
                  : _SessionPopover.monitors,
            ),
          ),
          const SizedBox(width: 2),
        ],
        _HudIconButton(
          icon: LucideIcons.sliders,
          tooltip: 'Pantalla, calidad (${_codecLabel(tab.codec)}) y audio',
          iconColor: _activePopover == _SessionPopover.quality
              ? Obsidian.cobaltLight
              : Obsidian.textSoft,
          active: _activePopover == _SessionPopover.quality,
          accent: Obsidian.cobalt,
          onTap: () => _setPopover(
            _activePopover == _SessionPopover.quality
                ? _SessionPopover.none
                : _SessionPopover.quality,
          ),
        ),
        const SizedBox(width: 2),
        _HudIconButton(
          icon: LucideIcons.ban,
          tooltip: tab.blockRemoteInput
              ? 'Desbloquear teclado y ratón físico remoto'
              : 'Bloquear teclado y ratón físico del equipo remoto',
          iconColor: tab.blockRemoteInput ? Obsidian.dangerLight : Obsidian.textSoft,
          active: tab.blockRemoteInput,
          accent: Obsidian.danger,
          disabled: !isConnected,
          onTap: _handleToggleBlockRemoteInput,
        ),

        const _BarDivider(),

        // Herramientas rápidas
        _HudIconButton(
          icon: tab.audioEnabled ? LucideIcons.volume2 : LucideIcons.volumeX,
          tooltip: tab.audioEnabled ? 'Silenciar audio remoto' : 'Activar audio remoto',
          iconColor: tab.audioEnabled ? Obsidian.emeraldLight : Obsidian.textMuted,
          active: tab.audioEnabled,
          accent: Obsidian.emerald,
          onTap: () {
            final next = !tab.audioEnabled;
            widget.onUpdateTab(tab.sessionId, (t) => t.copyWith(audioEnabled: next));
            _pushAudioSettings(enabled: next);
          },
        ),
        const SizedBox(width: 2),
        _HudIconButton(
          icon: LucideIcons.folderOpen,
          tooltip: 'Gestor de archivos remoto',
          iconColor: tab.fileDrawerOpen ? Obsidian.cobaltLight : Obsidian.textSoft,
          active: tab.fileDrawerOpen,
          accent: Obsidian.cobalt,
          onTap: _toggleFileDrawer,
        ),
        const SizedBox(width: 2),
        _HudIconButton(
          icon: LucideIcons.messageSquare,
          tooltip: 'Chat en vivo con el equipo remoto',
          iconColor: tab.chatOpen ? Obsidian.cobaltLight : Obsidian.textSoft,
          active: tab.chatOpen,
          accent: Obsidian.cobalt,
          badgeCount: (!tab.chatOpen && tab.chatUnread > 0) ? tab.chatUnread : 0,
          onTap: _toggleChat,
        ),
        const SizedBox(width: 2),
        _HudIconButton(
          icon: LucideIcons.zap,
          tooltip: 'Acciones rápidas, solo lectura y captura Win/Alt+Tab',
          iconColor: _activePopover == _SessionPopover.actions
              ? Obsidian.cobaltLight
              : (tab.viewOnly ? Obsidian.amberLight : Obsidian.textSoft),
          active: _activePopover == _SessionPopover.actions,
          accent: Obsidian.cobalt,
          onTap: () => _setPopover(
            _activePopover == _SessionPopover.actions
                ? _SessionPopover.none
                : _SessionPopover.actions,
          ),
        ),

        const _BarDivider(),

        // Ventana y cierre
        _HudIconButton(
          icon: tab.fullscreen ? LucideIcons.minimize2 : LucideIcons.maximize2,
          tooltip: tab.fullscreen ? 'Salir de pantalla completa' : 'Pantalla completa',
          iconColor: tab.fullscreen ? Obsidian.cobaltLight : Obsidian.textSoft,
          active: tab.fullscreen,
          accent: Obsidian.cobalt,
          onTap: _handleToggleFullscreen,
        ),
        const SizedBox(width: 2),
        _HudIconButton(
          icon: LucideIcons.phoneOff,
          tooltip: 'Desconectar sesión',
          iconColor: Obsidian.dangerLight,
          active: true,
          accent: Obsidian.danger,
          onTap: () => widget.onCloseSession(tab.sessionId),
        ),
        if (!inFullscreen) ...[
          const SizedBox(width: 2),
          _HudIconButton(
            icon: LucideIcons.chevronUp,
            tooltip: 'Ocultar barra de controles',
            iconColor: Obsidian.textMuted,
            onTap: () {
              setState(() => _activePopover = _SessionPopover.none);
              widget.onUpdateTab(tab.sessionId, (t) => t.copyWith(barExpanded: false));
            },
          ),
        ],
      ],
    );
  }

  // ===========================================================================
  // Popovers (Calidad / Acciones / Monitores)
  // ===========================================================================

  Widget _buildActivePopover(SessionTabState tab, SessionStateDto? state) {
    switch (_activePopover) {
      case _SessionPopover.quality:
        return _buildQualityPopover(tab);
      case _SessionPopover.actions:
        return _buildActionsPopover(tab, state);
      case _SessionPopover.monitors:
        return _buildMonitorsPopover(state);
      case _SessionPopover.none:
        return const SizedBox.shrink();
    }
  }

  Widget _buildQualityPopover(SessionTabState tab) {
    return _ObsidianPopoverCard(
      width: 316,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              const Icon(LucideIcons.sliders, size: 14, color: Obsidian.cobaltLight),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  'Calidad de imagen y audio',
                  style: Obsidian.ui(size: 12.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                ),
              ),
              _HudIconButton(
                icon: LucideIcons.x,
                tooltip: 'Cerrar',
                iconColor: Obsidian.textMuted,
                onTap: () => _setPopover(_SessionPopover.none),
              ),
            ],
          ),
          const SizedBox(height: 10),
          Text('Ajuste de pantalla', style: Obsidian.ui(size: 11, color: Obsidian.textMuted)),
          const SizedBox(height: 6),
          Row(
            children: [
              Expanded(
                child: _PresetChip(
                  label: 'Adaptativa',
                  active: tab.zoomFit,
                  onTap: () => widget.onUpdateTab(
                    tab.sessionId,
                    (t) => t.copyWith(zoomFit: true),
                  ),
                ),
              ),
              const SizedBox(width: 6),
              Expanded(
                child: _PresetChip(
                  label: 'Tamaño real 1:1',
                  active: !tab.zoomFit,
                  onTap: () => widget.onUpdateTab(
                    tab.sessionId,
                    (t) => t.copyWith(zoomFit: false),
                  ),
                ),
              ),
            ],
          ),
          const SizedBox(height: 12),
          Text('Códec de video', style: Obsidian.ui(size: 11, color: Obsidian.textMuted)),
          const SizedBox(height: 6),
          Row(
            children: [
              Expanded(
                child: _PresetChip(
                  label: 'H.264',
                  active: tab.codec.toLowerCase() == 'h264',
                  onTap: () {
                    widget.onUpdateTab(tab.sessionId, (t) => t.copyWith(codec: 'H264'));
                    _pushVideoSettings(codec: 'H264');
                  },
                ),
              ),
              const SizedBox(width: 6),
              Expanded(
                child: _PresetChip(
                  label: 'JPEG',
                  active: tab.codec.toLowerCase() == 'jpeg',
                  onTap: () {
                    widget.onUpdateTab(tab.sessionId, (t) => t.copyWith(codec: 'Jpeg'));
                    _pushVideoSettings(codec: 'Jpeg');
                  },
                ),
              ),
              const SizedBox(width: 6),
              Expanded(
                child: _PresetChip(
                  label: 'LZ4',
                  active: tab.codec.toLowerCase() == 'lz4rgba',
                  onTap: () {
                    widget.onUpdateTab(tab.sessionId, (t) => t.copyWith(codec: 'Lz4Rgba'));
                    _pushVideoSettings(codec: 'Lz4Rgba');
                  },
                ),
              ),
            ],
          ),
          const SizedBox(height: 12),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Text('Calidad visual', style: Obsidian.ui(size: 11, color: Obsidian.textMuted)),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1.5),
                decoration: BoxDecoration(
                  color: Obsidian.a(Obsidian.cobalt, 0.14),
                  borderRadius: BorderRadius.circular(5),
                  border: Border.all(color: Obsidian.a(Obsidian.cobalt, 0.30)),
                ),
                child: Text(
                  '${tab.quality}%',
                  style: Obsidian.mono(size: 10.5, weight: FontWeight.w600, color: Obsidian.cobaltLight),
                ),
              ),
            ],
          ),
          SliderTheme(
            data: _obsidianSliderTheme(context),
            child: Slider(
              min: 35,
              max: 100,
              divisions: 13,
              value: tab.quality.clamp(35, 100).toDouble(),
              onChanged: (v) => widget.onUpdateTab(
                tab.sessionId,
                (t) => t.copyWith(quality: v.round()),
              ),
              onChangeEnd: (v) => _pushVideoSettings(quality: v.round()),
            ),
          ),
          Text('Fotogramas por segundo', style: Obsidian.ui(size: 11, color: Obsidian.textMuted)),
          const SizedBox(height: 6),
          Row(
            children: [
              for (final fpsOpt in const [15, 30, 60]) ...[
                Expanded(
                  child: _PresetChip(
                    label: '$fpsOpt fps',
                    active: tab.fps == fpsOpt,
                    onTap: () {
                      widget.onUpdateTab(tab.sessionId, (t) => t.copyWith(fps: fpsOpt));
                      _pushVideoSettings(fps: fpsOpt);
                    },
                  ),
                ),
                if (fpsOpt != 60) const SizedBox(width: 6),
              ],
            ],
          ),
          const SizedBox(height: 12),
          Text('Escala de transmisión', style: Obsidian.ui(size: 11, color: Obsidian.textMuted)),
          const SizedBox(height: 6),
          Row(
            children: [
              for (final scOpt in const [50, 75, 100]) ...[
                Expanded(
                  child: _PresetChip(
                    label: '$scOpt%',
                    active: tab.scalePct == scOpt,
                    onTap: () {
                      widget.onUpdateTab(tab.sessionId, (t) => t.copyWith(scalePct: scOpt));
                      _pushVideoSettings(scalePct: scOpt);
                    },
                  ),
                ),
                if (scOpt != 100) const SizedBox(width: 6),
              ],
            ],
          ),
          const Padding(
            padding: EdgeInsets.symmetric(vertical: 12),
            child: Divider(height: 1, color: Obsidian.border),
          ),
          Row(
            children: [
              _HudPillButton(
                icon: tab.audioEnabled ? LucideIcons.volume2 : LucideIcons.volumeX,
                label: tab.audioEnabled ? 'Audio activo' : 'Silenciado',
                active: tab.audioEnabled,
                accent: Obsidian.emerald,
                fg: Obsidian.emeraldLight,
                onTap: () {
                  final next = !tab.audioEnabled;
                  widget.onUpdateTab(tab.sessionId, (t) => t.copyWith(audioEnabled: next));
                  _pushAudioSettings(enabled: next);
                },
              ),
              const SizedBox(width: 8),
              Expanded(
                child: SliderTheme(
                  data: _obsidianSliderTheme(context),
                  child: Slider(
                    min: 0.0,
                    max: 1.0,
                    divisions: 20,
                    value: tab.audioVolume.clamp(0.0, 1.0),
                    onChanged: (v) => widget.onUpdateTab(
                      tab.sessionId,
                      (t) => t.copyWith(audioVolume: v),
                    ),
                    onChangeEnd: (v) => _pushAudioSettings(enabled: tab.audioEnabled, volume: v),
                  ),
                ),
              ),
            ],
          ),
          const SizedBox(height: 8),
          _ViewOnlyPopoverButton(
            active: tab.viewOnly,
            onTap: () => widget.onUpdateTab(
              tab.sessionId,
              (t) => t.copyWith(viewOnly: !t.viewOnly),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildActionsPopover(SessionTabState tab, SessionStateDto? state) {
    final actions = <(String, String, String?, IconData)>[
      ('sas', 'Ctrl + Alt + Supr', 'SAS', LucideIcons.shieldAlert),
      ('lock', 'Bloquear pantalla', 'Win+L', LucideIcons.lock),
      ('taskmgr', 'Administrador de tareas', null, LucideIcons.terminal),
      ('win', 'Tecla Windows', 'Win', LucideIcons.layoutGrid),
      ('keyframe', 'Solicitar fotograma clave', null, LucideIcons.refreshCw),
      ('clipboard_send', 'Enviar portapapeles', null, LucideIcons.clipboardCopy),
      ('clipboard_fetch', 'Traer portapapeles', null, LucideIcons.clipboardPaste),
    ];
    final installBusy = tab.remoteInstallBusy || _installCooldown;

    return _ObsidianPopoverCard(
      width: 286,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              const Icon(LucideIcons.zap, size: 14, color: Obsidian.cobaltLight),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  'Acciones rápidas remotas',
                  style: Obsidian.ui(size: 12.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                ),
              ),
              _HudIconButton(
                icon: LucideIcons.x,
                tooltip: 'Cerrar',
                iconColor: Obsidian.textMuted,
                onTap: () => _setPopover(_SessionPopover.none),
              ),
            ],
          ),
          const SizedBox(height: 8),
          Row(
            children: [
              Expanded(
                child: _PresetChip(
                  label: tab.keyboardCapture && !tab.viewOnly ? 'Win/Alt+Tab: Sí' : 'Win/Alt+Tab: No',
                  active: tab.keyboardCapture && !tab.viewOnly,
                  onTap: () => widget.onUpdateTab(
                    tab.sessionId,
                    (t) => t.copyWith(keyboardCapture: !t.keyboardCapture),
                  ),
                ),
              ),
              const SizedBox(width: 6),
              Expanded(
                child: _PresetChip(
                  label: tab.viewOnly ? 'Solo lectura: Sí' : 'Solo lectura',
                  active: tab.viewOnly,
                  onTap: () => widget.onUpdateTab(
                    tab.sessionId,
                    (t) => t.copyWith(viewOnly: !t.viewOnly),
                  ),
                ),
              ),
            ],
          ),
          const Padding(
            padding: EdgeInsets.symmetric(vertical: 8),
            child: Divider(height: 1, color: Obsidian.border),
          ),
          for (final (code, label, hint, ic) in actions) ...[
            _ActionPopoverRow(
              icon: ic,
              label: label,
              shortcutHint: hint,
              onTap: () => _triggerAction(code, label),
            ),
          ],
          if (state?.remoteIsSystem == false) ...[
            const Padding(
              padding: EdgeInsets.symmetric(vertical: 8),
              child: Divider(height: 1, color: Obsidian.border),
            ),
            MouseRegion(
              cursor: (tab.status == 'connected' && !installBusy)
                  ? SystemMouseCursors.click
                  : SystemMouseCursors.basic,
              child: GestureDetector(
                onTap: (tab.status == 'connected' && !installBusy)
                    ? _handleRequestRemoteInstall
                    : null,
                child: Opacity(
                  opacity: (tab.status == 'connected' && !installBusy) ? 1.0 : 0.50,
                  child: Container(
                    padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
                    decoration: BoxDecoration(
                      color: Obsidian.a(Obsidian.amber, 0.12),
                      borderRadius: BorderRadius.circular(9),
                      border: Border.all(color: Obsidian.a(Obsidian.amber, 0.35)),
                    ),
                    child: Row(
                      children: [
                        const Icon(LucideIcons.shieldAlert, size: 14, color: Obsidian.amberLight),
                        const SizedBox(width: 9),
                        Expanded(
                          child: Text(
                            tab.remoteInstallBusy
                                ? 'Enviando solicitud...'
                                : _installCooldown
                                    ? 'Solicitud enviada al equipo'
                                    : 'Instalar servicio SYSTEM en PC remota',
                            style: Obsidian.ui(
                              size: 11.5,
                              weight: FontWeight.w500,
                              color: Obsidian.amberLight,
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ],
        ],
      ),
    );
  }

  Widget _buildMonitorsPopover(SessionStateDto? state) {
    final monitors = state?.monitors ?? const <MonitorInfoDto>[];
    final activeIdx = state?.activeMonitor ?? 0;

    return _ObsidianPopoverCard(
      width: 280,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              const Icon(LucideIcons.monitor, size: 14, color: Obsidian.cobaltLight),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  'Monitores remotos (${monitors.length})',
                  style: Obsidian.ui(size: 12.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                ),
              ),
              _HudIconButton(
                icon: LucideIcons.x,
                tooltip: 'Cerrar',
                iconColor: Obsidian.textMuted,
                onTap: () => _setPopover(_SessionPopover.none),
              ),
            ],
          ),
          const SizedBox(height: 8),
          for (final m in monitors) ...[
            _MonitorPopoverRow(
              monitor: m,
              active: m.index == activeIdx,
              onTap: () => _selectMonitor(m.index),
            ),
          ],
        ],
      ),
    );
  }

  // ===========================================================================
  // Banner UIPI en vivo
  // ===========================================================================

  Widget _buildUipiBanner(SessionTabState tab) {
    final installBusy = tab.remoteInstallBusy || _installCooldown;
    return ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 740),
      child: DecoratedBox(
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(12),
          boxShadow: Obsidian.shadowFloating,
        ),
        child: ClipRRect(
          borderRadius: BorderRadius.circular(12),
          child: BackdropFilter(
            filter: ImageFilter.blur(sigmaX: 14, sigmaY: 14),
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 9),
              decoration: BoxDecoration(
                color: Obsidian.a(const Color(0xFF1A1610), 0.94),
                borderRadius: BorderRadius.circular(12),
                border: Border.all(color: Obsidian.a(Obsidian.amber, 0.44)),
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  const Icon(LucideIcons.shieldAlert, size: 16, color: Obsidian.amberLight),
                  const SizedBox(width: 10),
                  Flexible(
                    child: Text(
                      'Ventana de Administrador bloqueada por Windows (UIPI) — este equipo remoto necesita RandyDesk instalado (SYSTEM) para controlar Administrador de tareas y UAC.',
                      style: Obsidian.ui(size: 11.5, color: Obsidian.amberPale, height: 1.35),
                    ),
                  ),
                  const SizedBox(width: 10),
                  FilledButton(
                    onPressed: installBusy ? null : _handleRequestRemoteInstall,
                    style: FilledButton.styleFrom(
                      backgroundColor: Obsidian.amber,
                      foregroundColor: Obsidian.canvas,
                      disabledBackgroundColor: Obsidian.a(Obsidian.amber, 0.55),
                      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
                      minimumSize: const Size(0, 28),
                      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                    ),
                    child: Text(
                      tab.remoteInstallBusy
                          ? 'Enviando...'
                          : _installCooldown
                              ? 'Solicitud enviada'
                              : 'Instalar servicio SYSTEM',
                      style: Obsidian.ui(
                        size: 11,
                        weight: FontWeight.w600,
                        color: Obsidian.canvas,
                      ),
                    ),
                  ),
                  const SizedBox(width: 6),
                  _HudIconButton(
                    icon: LucideIcons.x,
                    tooltip: 'Ocultar aviso',
                    iconColor: Obsidian.amberLight,
                    onTap: () => widget.onUpdateTab(
                      tab.sessionId,
                      (t) => t.copyWith(uipiBannerDismissed: true),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  // ===========================================================================
  // Overlay de estado (Conectando / Auth requerida / Desconectado)
  // ===========================================================================

  Widget _buildStatusOverlay(SessionTabState tab, SessionStateDto? state) {
    final status = tab.status;
    final transportLabel = (state?.transport.isNotEmpty ?? false)
        ? state!.transport
        : (tab.transport.isNotEmpty ? tab.transport : 'Túnel cifrado');

    Widget card;
    if (status == 'auth_required') {
      card = _buildAuthRequiredCard(tab, state);
    } else if (status == 'disconnected') {
      card = _buildDisconnectedCard(tab, state);
    } else {
      card = _buildConnectingCard(tab, status, transportLabel);
    }

    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onTap: () {},
      child: FocusScope(
        child: ClipRect(
          child: BackdropFilter(
            filter: ImageFilter.blur(sigmaX: 6, sigmaY: 6),
            child: Container(
              color: Obsidian.a(Obsidian.canvas, 0.82),
              alignment: Alignment.center,
              padding: const EdgeInsets.all(20),
              child: card,
            ),
          ),
        ),
      ),
    );
  }

  Widget _buildConnectingCard(SessionTabState tab, String status, String transportLabel) {
    final isReconnecting = status == 'reconnecting';
    final accent = isReconnecting ? Obsidian.amber : Obsidian.cobalt;
    final accentLight = isReconnecting ? Obsidian.amberLight : Obsidian.cobaltLight;

    return SizedBox(
      width: 396,
      child: ObsidianSurface(
        radius: 16,
        color: Obsidian.card,
        borderColor: Obsidian.borderStrong,
        showTopHighlight: true,
        shadows: Obsidian.shadowFloating,
        padding: const EdgeInsets.symmetric(horizontal: 26, vertical: 24),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Container(
              width: 48,
              height: 48,
              decoration: BoxDecoration(
                color: Obsidian.a(accent, 0.14),
                borderRadius: BorderRadius.circular(14),
                border: Border.all(color: Obsidian.a(accent, 0.34)),
              ),
              child: Stack(
                alignment: Alignment.center,
                children: [
                  SizedBox(
                    width: 26,
                    height: 26,
                    child: CircularProgressIndicator(
                      strokeWidth: 2,
                      color: accentLight,
                    ),
                  ),
                  Icon(
                    isReconnecting ? LucideIcons.refreshCw : LucideIcons.wifi,
                    size: 13,
                    color: accentLight,
                  ),
                ],
              ),
            ),
            const SizedBox(height: 16),
            Text(
              isReconnecting ? 'Reconectando sesión...' : 'Conectando con ${tab.title}',
              textAlign: TextAlign.center,
              style: Obsidian.ui(size: 15.5, weight: FontWeight.w600, color: Obsidian.textStrong),
            ),
            const SizedBox(height: 8),
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
              decoration: BoxDecoration(
                color: Obsidian.a(Obsidian.canvas, 0.72),
                borderRadius: BorderRadius.circular(999),
                border: Border.all(color: Obsidian.border),
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  ObsidianPulseDot(color: accent, size: 6.5, animate: true),
                  const SizedBox(width: 7),
                  Text(
                    transportLabel,
                    style: Obsidian.ui(size: 11, weight: FontWeight.w500, color: accentLight),
                  ),
                  const SizedBox(width: 7),
                  Text('·', style: Obsidian.ui(size: 11, color: Obsidian.textDim)),
                  const SizedBox(width: 7),
                  Text(
                    tab.address,
                    style: Obsidian.mono(size: 11, color: Obsidian.textSoft),
                  ),
                ],
              ),
            ),
            const SizedBox(height: 10),
            Text(
              'Negociando túnel cifrado de extremo a extremo y preparando la transmisión de video.',
              textAlign: TextAlign.center,
              style: Obsidian.ui(size: 12, color: Obsidian.textMuted, height: 1.45),
            ),
            const SizedBox(height: 18),
            OutlinedButton(
              onPressed: () => widget.onCloseSession(tab.sessionId),
              style: OutlinedButton.styleFrom(
                backgroundColor: Obsidian.elevated,
                side: const BorderSide(color: Obsidian.borderStrong),
                padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 10),
                shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(9)),
              ),
              child: Text(
                'Cancelar',
                style: Obsidian.ui(size: 12, weight: FontWeight.w500, color: Obsidian.textSoft),
              ),
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildAuthRequiredCard(SessionTabState tab, SessionStateDto? state) {
    void submitPin() {
      final pin = _pinCtrl.text;
      _pinCtrl.clear();
      widget.onReconnectWithPassword(tab, pin);
    }

    return SizedBox(
      width: 406,
      child: ObsidianSurface(
        radius: 16,
        color: Obsidian.card,
        borderColor: Obsidian.borderStrong,
        showTopHighlight: true,
        shadows: Obsidian.shadowFloating,
        padding: const EdgeInsets.all(24),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          mainAxisSize: MainAxisSize.min,
          children: [
            Row(
              children: [
                Container(
                  width: 42,
                  height: 42,
                  decoration: BoxDecoration(
                    color: Obsidian.a(Obsidian.amber, 0.14),
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(color: Obsidian.a(Obsidian.amber, 0.34)),
                  ),
                  child: const Icon(LucideIcons.keyRound, size: 19, color: Obsidian.amberLight),
                ),
                const SizedBox(width: 12),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        'Autenticación requerida',
                        style: Obsidian.ui(
                          size: 15,
                          weight: FontWeight.w600,
                          color: Obsidian.textStrong,
                        ),
                      ),
                      const SizedBox(height: 2),
                      Text(
                        '${tab.title} solicita PIN de acceso.',
                        style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
                        overflow: TextOverflow.ellipsis,
                      ),
                    ],
                  ),
                ),
              ],
            ),
            if (state?.error != null && state!.error!.isNotEmpty) ...[
              const SizedBox(height: 14),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
                decoration: BoxDecoration(
                  color: Obsidian.a(Obsidian.danger, 0.12),
                  borderRadius: BorderRadius.circular(9),
                  border: Border.all(color: Obsidian.a(Obsidian.danger, 0.35)),
                ),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    const Padding(
                      padding: EdgeInsets.only(top: 1),
                      child: Icon(LucideIcons.circleAlert, size: 14, color: Obsidian.dangerLight),
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Text(
                        state.error!,
                        style: Obsidian.ui(size: 12, color: Obsidian.dangerLight, height: 1.35),
                      ),
                    ),
                  ],
                ),
              ),
            ],
            const SizedBox(height: 16),
            Text(
              'Contraseña o PIN del anfitrión',
              style: Obsidian.ui(size: 11.5, weight: FontWeight.w500, color: Obsidian.textSoft),
            ),
            const SizedBox(height: 6),
            TextField(
              controller: _pinCtrl,
              autofocus: true,
              obscureText: !_showPin,
              style: Obsidian.mono(size: 13.5, color: Obsidian.textStrong),
              onSubmitted: (_) => submitPin(),
              decoration: InputDecoration(
                hintText: 'Ingresa el PIN del equipo remoto',
                hintStyle: Obsidian.ui(size: 12.5, color: Obsidian.textDim),
                filled: true,
                fillColor: Obsidian.canvas,
                contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 12),
                enabledBorder: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(10),
                  borderSide: const BorderSide(color: Obsidian.borderSoft),
                ),
                focusedBorder: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(10),
                  borderSide: const BorderSide(color: Obsidian.cobalt),
                ),
                suffixIcon: IconButton(
                  onPressed: () => setState(() => _showPin = !_showPin),
                  tooltip: _showPin ? 'Ocultar PIN' : 'Mostrar PIN',
                  icon: Icon(
                    _showPin ? LucideIcons.eyeOff : LucideIcons.eye,
                    size: 16,
                    color: Obsidian.textMuted,
                  ),
                ),
              ),
            ),
            const SizedBox(height: 18),
            Row(
              mainAxisAlignment: MainAxisAlignment.end,
              children: [
                OutlinedButton(
                  onPressed: () => widget.onCloseSession(tab.sessionId),
                  style: OutlinedButton.styleFrom(
                    backgroundColor: Obsidian.elevated,
                    side: const BorderSide(color: Obsidian.borderStrong),
                    padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
                    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(9)),
                  ),
                  child: Text(
                    'Cancelar',
                    style: Obsidian.ui(size: 12, weight: FontWeight.w500, color: Obsidian.textSoft),
                  ),
                ),
                const SizedBox(width: 8),
                FilledButton(
                  onPressed: submitPin,
                  style: FilledButton.styleFrom(
                    backgroundColor: Obsidian.cobalt,
                    padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(9)),
                  ),
                  child: Text(
                    'Desbloquear y conectar',
                    style: Obsidian.ui(
                      size: 12.5,
                      weight: FontWeight.w600,
                      color: Obsidian.textStrong,
                    ),
                  ),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildDisconnectedCard(SessionTabState tab, SessionStateDto? state) {
    return SizedBox(
      width: 406,
      child: ObsidianSurface(
        radius: 16,
        color: Obsidian.card,
        borderColor: Obsidian.borderStrong,
        showTopHighlight: true,
        shadows: Obsidian.shadowFloating,
        padding: const EdgeInsets.all(24),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Container(
              width: 48,
              height: 48,
              decoration: BoxDecoration(
                color: Obsidian.a(Obsidian.danger, 0.14),
                borderRadius: BorderRadius.circular(14),
                border: Border.all(color: Obsidian.a(Obsidian.danger, 0.34)),
              ),
              child: const Icon(LucideIcons.circleAlert, size: 22, color: Obsidian.dangerLight),
            ),
            const SizedBox(height: 15),
            Text(
              'Sesión desconectada',
              style: Obsidian.ui(size: 15.5, weight: FontWeight.w600, color: Obsidian.textStrong),
            ),
            const SizedBox(height: 4),
            Text(
              '${tab.title} · ${tab.address}',
              style: Obsidian.mono(size: 11, color: Obsidian.textDim),
              overflow: TextOverflow.ellipsis,
            ),
            const SizedBox(height: 10),
            Text(
              (state?.error?.isNotEmpty ?? false)
                  ? state!.error!
                  : 'La conexión con el equipo remoto finalizó.',
              textAlign: TextAlign.center,
              style: Obsidian.ui(size: 12, color: Obsidian.textMuted, height: 1.45),
            ),
            const SizedBox(height: 18),
            Row(
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                FilledButton.icon(
                  onPressed: () => widget.onReconnectWithPassword(tab, ''),
                  icon: const Icon(LucideIcons.refreshCw, size: 14),
                  label: Text(
                    'Reconectar',
                    style: Obsidian.ui(
                      size: 12.5,
                      weight: FontWeight.w600,
                      color: Obsidian.textStrong,
                    ),
                  ),
                  style: FilledButton.styleFrom(
                    backgroundColor: Obsidian.cobalt,
                    padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(9)),
                  ),
                ),
                const SizedBox(width: 8),
                OutlinedButton(
                  onPressed: () => widget.onCloseSession(tab.sessionId),
                  style: OutlinedButton.styleFrom(
                    backgroundColor: Obsidian.elevated,
                    side: const BorderSide(color: Obsidian.borderStrong),
                    padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(9)),
                  ),
                  child: Text(
                    'Cerrar pestaña',
                    style: Obsidian.ui(
                      size: 12.5,
                      weight: FontWeight.w500,
                      color: Obsidian.textSoft,
                    ),
                  ),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  // ===========================================================================
  // Píldora flotante inferior derecha de transferencias activas
  // ===========================================================================

  Widget _buildFloatingTransfersOverlay(List<FileTransferProgressDto> transfers) {
    return SizedBox(
      width: 326,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          for (final tr in transfers) ...[
            DecoratedBox(
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(12),
                boxShadow: Obsidian.shadowFloating,
              ),
              child: ClipRRect(
                borderRadius: BorderRadius.circular(12),
                child: BackdropFilter(
                  filter: ImageFilter.blur(sigmaX: 14, sigmaY: 14),
                  child: Container(
                    decoration: BoxDecoration(
                      color: Obsidian.a(Obsidian.glass, 0.92),
                      borderRadius: BorderRadius.circular(12),
                      border: Border.all(color: Obsidian.borderSoft),
                    ),
                    child: Stack(
                      children: [
                        const Positioned(
                          top: 0,
                          left: 14,
                          right: 14,
                          height: 1,
                          child: ColoredBox(color: Obsidian.surfaceRim),
                        ),
                        Padding(
                          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Row(
                                children: [
                                  Icon(
                                    tr.direction == 'download'
                                        ? LucideIcons.arrowDownToLine
                                        : LucideIcons.arrowUpFromLine,
                                    size: 13,
                                    color: Obsidian.cobaltLight,
                                  ),
                                  const SizedBox(width: 6),
                                  Expanded(
                                    child: Text(
                                      tr.fileName,
                                      style: Obsidian.ui(
                                        size: 11.5,
                                        weight: FontWeight.w500,
                                        color: Obsidian.textStrong,
                                      ),
                                      overflow: TextOverflow.ellipsis,
                                    ),
                                  ),
                                  const SizedBox(width: 6),
                                  Text(
                                    '${tr.percent}% · ${formatBytes(tr.speedBps)}/s',
                                    style: Obsidian.mono(
                                      size: 10.5,
                                      weight: FontWeight.w600,
                                      color: Obsidian.cobaltLight,
                                    ),
                                  ),
                                  if (tr.isActive || tr.status == 'pending') ...[
                                    const SizedBox(width: 4),
                                    Tooltip(
                                      message: 'Cancelar transferencia',
                                      child: InkWell(
                                        onTap: () => _handleCancelTransfer(tr.transferId),
                                        borderRadius: BorderRadius.circular(6),
                                        child: const Padding(
                                          padding: EdgeInsets.all(3),
                                          child: Icon(
                                            LucideIcons.x,
                                            size: 13,
                                            color: Obsidian.dangerLight,
                                          ),
                                        ),
                                      ),
                                    ),
                                  ],
                                ],
                              ),
                              const SizedBox(height: 7),
                              ClipRRect(
                                borderRadius: BorderRadius.circular(999),
                                child: LinearProgressIndicator(
                                  value: (tr.percent.clamp(2, 100)) / 100.0,
                                  minHeight: 5,
                                  backgroundColor: Obsidian.canvas,
                                  valueColor: AlwaysStoppedAnimation<Color>(
                                    tr.status == 'error'
                                        ? Obsidian.danger
                                        : tr.status == 'done'
                                            ? Obsidian.emerald
                                            : (tr.status == 'cancelled' || tr.status == 'canceled')
                                                ? Obsidian.amber
                                                : Obsidian.cobalt,
                                  ),
                                ),
                              ),
                              const SizedBox(height: 6),
                              Row(
                                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                                children: [
                                  Text(
                                    '${formatBytes(tr.bytesDone)} / ${formatBytes(tr.totalBytes)}',
                                    style: Obsidian.mono(size: 10, color: Obsidian.textMuted),
                                  ),
                                  Flexible(
                                    child: Text(
                                      _transferStatusLabel(tr),
                                      style: Obsidian.mono(size: 10, color: Obsidian.textMuted),
                                      overflow: TextOverflow.ellipsis,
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
              ),
            ),
            const SizedBox(height: 8),
          ],
        ],
      ),
    );
  }

  String _transferStatusLabel(FileTransferProgressDto tr) {
    if (tr.status == 'done') return 'Completado';
    if (tr.status == 'error') return 'Error';
    if (tr.status == 'cancelled' || tr.status == 'canceled') return 'Cancelado';
    final eta = formatEta(tr.etaSecs);
    final verb = tr.direction == 'download' ? 'Descargando' : 'Subiendo';
    return eta.isNotEmpty ? '$verb · $eta' : verb;
  }

  SliderThemeData _obsidianSliderTheme(BuildContext context) {
    return SliderTheme.of(context).copyWith(
      trackHeight: 4,
      thumbShape: const RoundSliderThumbShape(enabledThumbRadius: 6),
      overlayShape: const RoundSliderOverlayShape(overlayRadius: 12),
      activeTrackColor: Obsidian.cobalt,
      inactiveTrackColor: Obsidian.borderStrong,
      thumbColor: Obsidian.cobaltLight,
      overlayColor: Obsidian.a(Obsidian.cobalt, 0.2),
    );
  }
}

// =============================================================================
// Sub-widgets compactos Obsidian Pro 2.5
// =============================================================================

class _BarDivider extends StatelessWidget {
  const _BarDivider();

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 1,
      height: 16,
      margin: const EdgeInsets.symmetric(horizontal: 6),
      color: Obsidian.border,
    );
  }
}

class _PillBadge extends StatelessWidget {
  const _PillBadge({
    required this.label,
    required this.bg,
    required this.border,
    required this.fg,
  });

  final String label;
  final Color bg;
  final Color border;
  final Color fg;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2.5),
      decoration: BoxDecoration(
        color: bg,
        borderRadius: BorderRadius.circular(999),
        border: Border.all(color: border),
      ),
      child: Text(
        label,
        style: Obsidian.ui(size: 10.5, weight: FontWeight.w600, color: fg),
      ),
    );
  }
}

class _HudPillButton extends StatefulWidget {
  const _HudPillButton({
    required this.icon,
    required this.label,
    required this.active,
    required this.accent,
    required this.fg,
    required this.onTap,
    this.tooltip,
    this.disabled = false,
  });

  final IconData icon;
  final String label;
  final bool active;
  final Color accent;
  final Color fg;
  final VoidCallback onTap;
  final String? tooltip;
  final bool disabled;

  @override
  State<_HudPillButton> createState() => _HudPillButtonState();
}

class _HudPillButtonState extends State<_HudPillButton> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final activeHover = _hovered && !widget.disabled;
    final bg = widget.active
        ? Obsidian.a(widget.accent, activeHover ? 0.26 : 0.18)
        : (activeHover ? Obsidian.a(Obsidian.elevated, 0.85) : Colors.transparent);
    final borderColor = widget.active
        ? Obsidian.a(widget.accent, activeHover ? 0.56 : 0.42)
        : (activeHover ? Obsidian.borderSoft : Colors.transparent);
    final contentColor = widget.active
        ? widget.fg
        : (activeHover ? Obsidian.textStrong : Obsidian.textSoft);

    final btn = MouseRegion(
      cursor: widget.disabled ? SystemMouseCursors.basic : SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.disabled ? null : widget.onTap,
        child: Opacity(
          opacity: widget.disabled ? 0.42 : 1.0,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 110),
            height: 23,
            padding: const EdgeInsets.symmetric(horizontal: 8),
            decoration: BoxDecoration(
              color: bg,
              borderRadius: BorderRadius.circular(999),
              border: Border.all(color: borderColor),
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Icon(widget.icon, size: 12, color: contentColor),
                const SizedBox(width: 4),
                Text(
                  widget.label,
                  style: Obsidian.ui(
                    size: 11,
                    weight: FontWeight.w500,
                    color: contentColor,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );

    if (widget.tooltip != null) {
      return Tooltip(message: widget.tooltip!, child: btn);
    }
    return btn;
  }
}

class _HudIconButton extends StatefulWidget {
  const _HudIconButton({
    required this.icon,
    required this.tooltip,
    required this.iconColor,
    required this.onTap,
    this.active = false,
    this.accent,
    this.disabled = false,
    this.badgeCount = 0,
  });

  final IconData icon;
  final String tooltip;
  final Color iconColor;
  final VoidCallback onTap;
  final bool active;
  final Color? accent;
  final bool disabled;
  final int badgeCount;

  @override
  State<_HudIconButton> createState() => _HudIconButtonState();
}

class _HudIconButtonState extends State<_HudIconButton> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final activeHover = _hovered && !widget.disabled;
    final tone = widget.accent ?? Obsidian.cobalt;
    final bg = widget.active
        ? Obsidian.a(tone, activeHover ? 0.24 : 0.16)
        : (activeHover ? Obsidian.a(Obsidian.elevated, 0.85) : Colors.transparent);
    final borderColor = widget.active
        ? Obsidian.a(tone, 0.38)
        : (activeHover ? Obsidian.borderSoft : Colors.transparent);

    return Tooltip(
      message: widget.tooltip,
      child: MouseRegion(
        cursor: widget.disabled ? SystemMouseCursors.basic : SystemMouseCursors.click,
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: GestureDetector(
          onTap: widget.disabled ? null : widget.onTap,
          child: Opacity(
            opacity: widget.disabled ? 0.40 : 1.0,
            child: Stack(
              clipBehavior: Clip.none,
              children: [
                AnimatedContainer(
                  duration: const Duration(milliseconds: 110),
                  width: 26,
                  height: 24,
                  decoration: BoxDecoration(
                    color: bg,
                    borderRadius: BorderRadius.circular(6),
                    border: Border.all(color: borderColor),
                  ),
                  child: Icon(
                    widget.icon,
                    size: 13.5,
                    color: activeHover && !widget.active ? Obsidian.textStrong : widget.iconColor,
                  ),
                ),
                if (widget.badgeCount > 0)
                  Positioned(
                    top: -2,
                    right: -2,
                    child: Container(
                      padding: const EdgeInsets.symmetric(horizontal: 3.5, vertical: 0.5),
                      decoration: BoxDecoration(
                        color: Obsidian.danger,
                        borderRadius: BorderRadius.circular(999),
                        border: Border.all(color: Obsidian.titlebar, width: 1),
                      ),
                      child: Text(
                        widget.badgeCount > 9 ? '9+' : '${widget.badgeCount}',
                        style: Obsidian.mono(
                          size: 8.5,
                          weight: FontWeight.w700,
                          color: Obsidian.textStrong,
                        ),
                      ),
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

class _ObsidianPopoverCard extends StatelessWidget {
  const _ObsidianPopoverCard({required this.width, required this.child});

  final double width;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final maxH = math.max(240.0, MediaQuery.sizeOf(context).height - 96.0);
    return SizedBox(
      width: width,
      child: ConstrainedBox(
        constraints: BoxConstraints(maxHeight: maxH),
        child: ObsidianSurface(
          radius: 14,
          color: Obsidian.a(Obsidian.card, 0.97),
          borderColor: Obsidian.borderStrong,
          showTopHighlight: true,
          shadows: Obsidian.shadowFloating,
          padding: const EdgeInsets.all(14),
          child: SingleChildScrollView(child: child),
        ),
      ),
    );
  }
}

class _PresetChip extends StatefulWidget {
  const _PresetChip({
    required this.label,
    required this.active,
    required this.onTap,
  });

  final String label;
  final bool active;
  final VoidCallback onTap;

  @override
  State<_PresetChip> createState() => _PresetChipState();
}

class _PresetChipState extends State<_PresetChip> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 120),
          padding: const EdgeInsets.symmetric(vertical: 7),
          alignment: Alignment.center,
          decoration: BoxDecoration(
            color: widget.active
                ? Obsidian.a(Obsidian.cobalt, 0.22)
                : (_hovered ? Obsidian.elevated : Obsidian.a(Obsidian.canvas, 0.72)),
            borderRadius: BorderRadius.circular(8),
            border: Border.all(
              color: widget.active
                  ? Obsidian.cobalt
                  : (_hovered ? Obsidian.borderStrong : Obsidian.border),
            ),
            boxShadow: widget.active
                ? const [BoxShadow(color: Obsidian.cobaltGlow, blurRadius: 8)]
                : null,
          ),
          child: Text(
            widget.label,
            style: Obsidian.mono(
              size: 11,
              weight: FontWeight.w600,
              color: widget.active
                  ? Obsidian.textStrong
                  : (_hovered ? Obsidian.text : Obsidian.textSoft),
            ),
          ),
        ),
      ),
    );
  }
}

class _ViewOnlyPopoverButton extends StatefulWidget {
  const _ViewOnlyPopoverButton({
    required this.active,
    required this.onTap,
  });

  final bool active;
  final VoidCallback onTap;

  @override
  State<_ViewOnlyPopoverButton> createState() => _ViewOnlyPopoverButtonState();
}

class _ViewOnlyPopoverButtonState extends State<_ViewOnlyPopoverButton> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 120),
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
          decoration: BoxDecoration(
            color: widget.active
                ? Obsidian.a(Obsidian.amber, _hovered ? 0.22 : 0.16)
                : (_hovered ? Obsidian.elevatedHover : Obsidian.elevated),
            borderRadius: BorderRadius.circular(8),
            border: Border.all(
              color: widget.active
                  ? Obsidian.a(Obsidian.amber, 0.44)
                  : (_hovered ? Obsidian.borderStrong : Obsidian.borderSoft),
            ),
          ),
          child: Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              Icon(
                LucideIcons.eye,
                size: 13.5,
                color: widget.active ? Obsidian.amberLight : Obsidian.textSoft,
              ),
              const SizedBox(width: 7),
              Text(
                widget.active ? 'Modo solo lectura activo' : 'Activar modo solo lectura',
                style: Obsidian.ui(
                  size: 11.5,
                  weight: FontWeight.w500,
                  color: widget.active ? Obsidian.amberLight : Obsidian.textSoft,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _ActionPopoverRow extends StatefulWidget {
  const _ActionPopoverRow({
    required this.icon,
    required this.label,
    required this.onTap,
    this.shortcutHint,
  });

  final IconData icon;
  final String label;
  final String? shortcutHint;
  final VoidCallback onTap;

  @override
  State<_ActionPopoverRow> createState() => _ActionPopoverRowState();
}

class _ActionPopoverRowState extends State<_ActionPopoverRow> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 100),
          margin: const EdgeInsets.symmetric(vertical: 1),
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
          decoration: BoxDecoration(
            color: _hovered ? Obsidian.elevated : Colors.transparent,
            borderRadius: BorderRadius.circular(8),
            border: Border.all(
              color: _hovered ? Obsidian.borderSoft : Colors.transparent,
            ),
          ),
          child: Row(
            children: [
              Icon(
                widget.icon,
                size: 14,
                color: _hovered ? Obsidian.cobaltLight : Obsidian.textCool,
              ),
              const SizedBox(width: 10),
              Expanded(
                child: Text(
                  widget.label,
                  style: Obsidian.ui(
                    size: 12,
                    weight: FontWeight.w500,
                    color: _hovered ? Obsidian.textStrong : Obsidian.text,
                  ),
                ),
              ),
              if (widget.shortcutHint != null)
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                  decoration: BoxDecoration(
                    color: Obsidian.a(Obsidian.canvas, 0.72),
                    borderRadius: BorderRadius.circular(5),
                    border: Border.all(color: Obsidian.border),
                  ),
                  child: Text(
                    widget.shortcutHint!,
                    style: Obsidian.mono(size: 10, color: Obsidian.textMuted),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _MonitorPopoverRow extends StatefulWidget {
  const _MonitorPopoverRow({
    required this.monitor,
    required this.active,
    required this.onTap,
  });

  final MonitorInfoDto monitor;
  final bool active;
  final VoidCallback onTap;

  @override
  State<_MonitorPopoverRow> createState() => _MonitorPopoverRowState();
}

class _MonitorPopoverRowState extends State<_MonitorPopoverRow> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final m = widget.monitor;
    final label = m.name.isNotEmpty ? m.name : 'Monitor ${m.index + 1}';

    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 110),
          margin: const EdgeInsets.only(bottom: 5),
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
          decoration: BoxDecoration(
            color: widget.active
                ? Obsidian.a(Obsidian.cobalt, 0.20)
                : (_hovered ? Obsidian.elevatedHover : Obsidian.elevated),
            borderRadius: BorderRadius.circular(9),
            border: Border.all(
              color: widget.active
                  ? Obsidian.cobalt
                  : (_hovered ? Obsidian.borderStrong : Obsidian.borderSoft),
            ),
          ),
          child: Row(
            children: [
              Icon(
                widget.active ? LucideIcons.check : LucideIcons.monitor,
                size: 13.5,
                color: widget.active ? Obsidian.cobaltLight : Obsidian.textMuted,
              ),
              const SizedBox(width: 8),
              Expanded(
                child: Row(
                  children: [
                    Flexible(
                      child: Text(
                        label,
                        style: Obsidian.ui(
                          size: 12,
                          weight: widget.active ? FontWeight.w600 : FontWeight.w500,
                          color: widget.active ? Obsidian.textStrong : Obsidian.textSoft,
                        ),
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    if (m.primary) ...[
                      const SizedBox(width: 6),
                      Container(
                        padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                        decoration: BoxDecoration(
                          color: Obsidian.a(Obsidian.cobalt, 0.14),
                          borderRadius: BorderRadius.circular(4),
                        ),
                        child: Text(
                          'Principal',
                          style: Obsidian.ui(
                            size: 9.5,
                            weight: FontWeight.w500,
                            color: Obsidian.cobaltLight,
                          ),
                        ),
                      ),
                    ],
                  ],
                ),
              ),
              const SizedBox(width: 8),
              Text(
                '${m.width}×${m.height}',
                style: Obsidian.mono(size: 10.5, color: Obsidian.textMuted),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
