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

  Timer? _pollTimer;
  Timer? _installCooldownTimer;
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
    setState(() => _activePopover = next);
    _syncSystemKeyboardCapture();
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

    return Container(
      color: const Color(0xFF07090D),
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

          // 4. Barra flotante Obsidian 2.0 + popovers + banner UIPI
          Positioned(
            top: 8,
            left: 12,
            right: 12,
            child: Center(
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  _buildFloatingBar(tab, state),
                  if (_activePopover != _SessionPopover.none) ...[
                    const SizedBox(height: 8),
                    _buildActivePopover(tab, state),
                  ],
                  if (isConnected &&
                      (state?.remoteUipiBlocked ?? false) &&
                      !tab.uipiBannerDismissed) ...[
                    const SizedBox(height: 8),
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
              top: 56,
              right: 12,
              bottom: 16,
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
    );
  }

  // ===========================================================================
  // Barra Flotante Obsidian 2.0
  // ===========================================================================

  Widget _buildFloatingBar(SessionTabState tab, SessionStateDto? state) {
    final isConnected = tab.status == 'connected';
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
        ? (transportRaw.isNotEmpty ? transportRaw : 'P2P directo')
        : isRelay
            ? 'Relay E2E'
            : (transportRaw.isNotEmpty ? transportRaw : 'Conectando');

    final Color dotColor = isConnected
        ? Obsidian.emerald
        : tab.status == 'disconnected'
            ? Obsidian.danger
            : Obsidian.amber;

    final rttMs = state?.rttMs ?? tab.rttMs;
    final rttText = rttMs != null ? '$rttMs ms' : '— ms';
    final fpsVal = state?.fps ?? 0;
    final fpsText = isConnected && fpsVal.round() == 0 ? 'Estático' : '${fpsVal.round()} FPS';

    final monitors = state?.monitors ?? const <MonitorInfoDto>[];
    final activeMonitor = state?.activeMonitor ?? 0;
    final showSinSystem = isConnected &&
        state?.remoteIsSystem == false &&
        state?.remoteIsElevated != true;
    final installBusy = tab.remoteInstallBusy || _installCooldown;

    return ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 1220),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(999),
        child: BackdropFilter(
          filter: ImageFilter.blur(sigmaX: 16, sigmaY: 16),
          child: Container(
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
            decoration: BoxDecoration(
              color: Obsidian.a(Obsidian.card, 0.92),
              borderRadius: BorderRadius.circular(999),
              border: Border.all(color: Obsidian.borderStrong),
              boxShadow: Obsidian.shadowGlass,
            ),
            child: SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  const SizedBox(width: 2),
                  Container(
                    width: 8,
                    height: 8,
                    decoration: BoxDecoration(color: dotColor, shape: BoxShape.circle),
                  ),
                  const SizedBox(width: 6),
                  _PillBadge(
                    label: transLabel,
                    bg: Obsidian.a(transAccent, 0.16),
                    border: Obsidian.a(transAccent, 0.34),
                    fg: transFg,
                  ),
                  const SizedBox(width: 8),
                  Text(rttText, style: Obsidian.mono(size: 11, color: Obsidian.textSoft)),
                  const SizedBox(width: 5),
                  Text('·', style: Obsidian.ui(size: 11, color: Obsidian.textDim)),
                  const SizedBox(width: 5),
                  Text(fpsText, style: Obsidian.mono(size: 11, color: Obsidian.textSoft)),
                  const SizedBox(width: 6),
                  Container(
                    padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                    decoration: BoxDecoration(
                      color: Obsidian.elevated,
                      borderRadius: BorderRadius.circular(5),
                      border: Border.all(color: Obsidian.borderSoft),
                    ),
                    child: Text(
                      _codecLabel(tab.codec),
                      style: Obsidian.mono(size: 10, color: Obsidian.textCool),
                    ),
                  ),
                  if (showSinSystem) ...[
                    const SizedBox(width: 6),
                    _HudPillButton(
                      icon: LucideIcons.shieldAlert,
                      label: tab.remoteInstallBusy
                          ? 'Enviando…'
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
                      bg: Obsidian.a(Obsidian.amber, 0.16),
                      border: Obsidian.a(Obsidian.amber, 0.36),
                      fg: Obsidian.amberLight,
                    ),
                  ],
                  if (!tab.barExpanded) ...[
                    if (tab.blockRemoteInput) ...[
                      const SizedBox(width: 6),
                      _HudPillButton(
                        icon: LucideIcons.ban,
                        label: 'PC Bloqueada',
                        active: true,
                        accent: Obsidian.danger,
                        fg: Obsidian.dangerLight,
                        onTap: _handleToggleBlockRemoteInput,
                      ),
                    ],
                    if (tab.chatUnread > 0 && !tab.chatOpen) ...[
                      const SizedBox(width: 6),
                      _HudPillButton(
                        icon: LucideIcons.messageSquare,
                        label: '${tab.chatUnread > 99 ? '99+' : tab.chatUnread}',
                        active: true,
                        accent: Obsidian.danger,
                        fg: Obsidian.dangerLight,
                        onTap: _toggleChat,
                      ),
                    ],
                  ] else ...[
                    const _BarDivider(),
                    if (monitors.length > 1) ...[
                      _HudPillButton(
                        icon: LucideIcons.monitor,
                        label: 'Mon ${activeMonitor + 1}',
                        tooltip: 'Seleccionar monitor remoto',
                        active: _activePopover == _SessionPopover.monitors,
                        accent: Obsidian.cobalt,
                        fg: Obsidian.textStrong,
                        onTap: () => _setPopover(
                          _activePopover == _SessionPopover.monitors
                              ? _SessionPopover.none
                              : _SessionPopover.monitors,
                        ),
                      ),
                      const SizedBox(width: 4),
                    ],
                    _HudPillButton(
                      icon: LucideIcons.sliders,
                      label: 'Calidad',
                      tooltip: 'Calidad, códec, FPS y audio',
                      active: _activePopover == _SessionPopover.quality,
                      accent: Obsidian.cobalt,
                      fg: Obsidian.textStrong,
                      onTap: () => _setPopover(
                        _activePopover == _SessionPopover.quality
                            ? _SessionPopover.none
                            : _SessionPopover.quality,
                      ),
                    ),
                    const SizedBox(width: 2),
                    _HudIconButton(
                      icon: tab.audioEnabled ? LucideIcons.volume2 : LucideIcons.volumeX,
                      tooltip: tab.audioEnabled ? 'Silenciar audio remoto' : 'Activar audio remoto',
                      iconColor: tab.audioEnabled ? Obsidian.emeraldLight : Obsidian.textMuted,
                      onTap: () {
                        final next = !tab.audioEnabled;
                        widget.onUpdateTab(tab.sessionId, (t) => t.copyWith(audioEnabled: next));
                        _pushAudioSettings(enabled: next);
                      },
                    ),
                    const SizedBox(width: 2),
                    _HudPillButton(
                      icon: LucideIcons.zap,
                      label: 'Acciones',
                      tooltip: 'Acciones rápidas del sistema remoto',
                      active: _activePopover == _SessionPopover.actions,
                      accent: Obsidian.cobalt,
                      fg: Obsidian.textStrong,
                      onTap: () => _setPopover(
                        _activePopover == _SessionPopover.actions
                            ? _SessionPopover.none
                            : _SessionPopover.actions,
                      ),
                    ),
                    const SizedBox(width: 4),
                    _HudPillButton(
                      icon: LucideIcons.scan,
                      label: tab.zoomFit ? 'Adaptativa' : '1:1',
                      tooltip: tab.zoomFit
                          ? 'Ver a tamaño real 1:1 con desplazamiento'
                          : 'Cambiar a pantalla adaptativa',
                      active: !tab.zoomFit,
                      accent: Obsidian.cobalt,
                      fg: Obsidian.cobaltLight,
                      onTap: () => widget.onUpdateTab(
                        tab.sessionId,
                        (t) => t.copyWith(zoomFit: !t.zoomFit),
                      ),
                    ),
                    const SizedBox(width: 4),
                    _HudPillButton(
                      icon: LucideIcons.ban,
                      label: tab.blockRemoteInput ? 'PC Bloqueada' : 'Bloquear PC',
                      tooltip: tab.blockRemoteInput
                          ? 'Entrada física remota bloqueada — clic para desbloquear'
                          : 'Bloquear teclado y ratón físico del equipo remoto',
                      active: tab.blockRemoteInput,
                      accent: Obsidian.danger,
                      fg: Obsidian.dangerLight,
                      disabled: !isConnected,
                      onTap: _handleToggleBlockRemoteInput,
                    ),
                    const SizedBox(width: 4),
                    _HudPillButton(
                      icon: LucideIcons.keyboard,
                      label: 'Win / Alt+Tab',
                      tooltip: tab.keyboardCapture
                          ? 'Captura de atajos del SO (Win / Alt+Tab) activa'
                          : 'Activar captura de atajos del SO (Win / Alt+Tab)',
                      active: tab.keyboardCapture && !tab.viewOnly,
                      accent: Obsidian.emerald,
                      fg: Obsidian.emeraldLight,
                      onTap: () => widget.onUpdateTab(
                        tab.sessionId,
                        (t) => t.copyWith(keyboardCapture: !t.keyboardCapture),
                      ),
                    ),
                    const SizedBox(width: 4),
                    _HudPillButton(
                      icon: LucideIcons.folderOpen,
                      label: 'Archivos',
                      tooltip: 'Gestor de archivos remoto',
                      active: tab.fileDrawerOpen,
                      accent: Obsidian.cobalt,
                      fg: Obsidian.textStrong,
                      onTap: _toggleFileDrawer,
                    ),
                    const SizedBox(width: 4),
                    _HudPillButton(
                      icon: LucideIcons.messageSquare,
                      label: 'Chat',
                      badgeCount: (!tab.chatOpen && tab.chatUnread > 0) ? tab.chatUnread : 0,
                      tooltip: 'Chat en vivo con el equipo remoto',
                      active: tab.chatOpen,
                      accent: Obsidian.cobalt,
                      fg: Obsidian.textStrong,
                      onTap: _toggleChat,
                    ),
                    const SizedBox(width: 2),
                    _HudIconButton(
                      icon: tab.fullscreen ? LucideIcons.minimize2 : LucideIcons.maximize2,
                      tooltip: tab.fullscreen ? 'Salir de pantalla completa' : 'Pantalla completa',
                      iconColor: tab.fullscreen ? Obsidian.cobaltLight : Obsidian.textSoft,
                      onTap: _handleToggleFullscreen,
                    ),
                    const _BarDivider(),
                    _HudPillButton(
                      icon: LucideIcons.phoneOff,
                      label: 'Desconectar',
                      tooltip: 'Desconectar sesión',
                      active: true,
                      accent: Obsidian.danger,
                      fg: Obsidian.dangerLight,
                      onTap: () => widget.onCloseSession(tab.sessionId),
                    ),
                  ],
                  const SizedBox(width: 4),
                  _HudIconButton(
                    icon: tab.barExpanded ? LucideIcons.chevronUp : LucideIcons.chevronDown,
                    tooltip: tab.barExpanded ? 'Contraer barra flotante' : 'Expandir barra flotante',
                    iconColor: Obsidian.textMuted,
                    onTap: () {
                      setState(() => _activePopover = _SessionPopover.none);
                      widget.onUpdateTab(
                        tab.sessionId,
                        (t) => t.copyWith(barExpanded: !t.barExpanded),
                      );
                    },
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
      width: 310,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  'Calidad de imagen y audio',
                  style: Obsidian.ui(size: 12, weight: FontWeight.w600, color: Obsidian.textStrong),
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
          Text('Códec', style: Obsidian.ui(size: 11, color: Obsidian.textMuted)),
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
          const SizedBox(height: 10),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Text('Calidad', style: Obsidian.ui(size: 11, color: Obsidian.textMuted)),
              Text(
                '${tab.quality}%',
                style: Obsidian.mono(size: 11, weight: FontWeight.w600, color: Obsidian.cobaltLight),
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
                    label: '$fpsOpt FPS',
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
          const SizedBox(height: 10),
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
            padding: EdgeInsets.symmetric(vertical: 10),
            child: Divider(height: 1, color: Obsidian.border),
          ),
          Row(
            children: [
              InkWell(
                onTap: () {
                  final next = !tab.audioEnabled;
                  widget.onUpdateTab(tab.sessionId, (t) => t.copyWith(audioEnabled: next));
                  _pushAudioSettings(enabled: next);
                },
                borderRadius: BorderRadius.circular(8),
                child: Container(
                  padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
                  decoration: BoxDecoration(
                    color: Obsidian.elevated,
                    borderRadius: BorderRadius.circular(8),
                    border: Border.all(color: Obsidian.borderSoft),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Icon(
                        tab.audioEnabled ? LucideIcons.volume2 : LucideIcons.volumeX,
                        size: 13,
                        color: tab.audioEnabled ? Obsidian.emeraldLight : Obsidian.textMuted,
                      ),
                      const SizedBox(width: 6),
                      Text(
                        tab.audioEnabled ? 'Audio activo' : 'Silenciado',
                        style: Obsidian.ui(size: 11, color: Obsidian.textSoft),
                      ),
                    ],
                  ),
                ),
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
          InkWell(
            onTap: () => widget.onUpdateTab(
              tab.sessionId,
              (t) => t.copyWith(viewOnly: !t.viewOnly),
            ),
            borderRadius: BorderRadius.circular(8),
            child: Container(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
              decoration: BoxDecoration(
                color: tab.viewOnly ? Obsidian.a(Obsidian.amber, 0.16) : Obsidian.elevated,
                borderRadius: BorderRadius.circular(8),
                border: Border.all(
                  color: tab.viewOnly ? Obsidian.a(Obsidian.amber, 0.40) : Obsidian.borderSoft,
                ),
              ),
              child: Row(
                mainAxisAlignment: MainAxisAlignment.center,
                children: [
                  Icon(
                    LucideIcons.eye,
                    size: 13,
                    color: tab.viewOnly ? Obsidian.amberLight : Obsidian.textSoft,
                  ),
                  const SizedBox(width: 6),
                  Text(
                    tab.viewOnly ? 'Modo solo lectura: ACTIVO' : 'Modo solo lectura: inactivo',
                    style: Obsidian.ui(
                      size: 11.5,
                      weight: FontWeight.w500,
                      color: tab.viewOnly ? Obsidian.amberLight : Obsidian.textSoft,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildActionsPopover(SessionTabState tab, SessionStateDto? state) {
    final actions = <(String, String, IconData)>[
      ('sas', 'Ctrl + Alt + Supr (SAS)', LucideIcons.shieldAlert),
      ('lock', 'Bloquear pantalla (Win + L)', LucideIcons.lock),
      ('taskmgr', 'Admin. de tareas', LucideIcons.terminal),
      ('win', 'Tecla Windows', LucideIcons.layoutGrid),
      ('keyframe', 'Solicitar Keyframe', LucideIcons.refreshCw),
      ('clipboard_send', 'Enviar portapapeles', LucideIcons.clipboardCopy),
      ('clipboard_fetch', 'Traer portapapeles', LucideIcons.clipboardPaste),
    ];
    final installBusy = tab.remoteInstallBusy || _installCooldown;

    return _ObsidianPopoverCard(
      width: 275,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  'Acciones rápidas remotas',
                  style: Obsidian.ui(size: 12, weight: FontWeight.w600, color: Obsidian.textStrong),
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
          const SizedBox(height: 6),
          for (final (code, label, ic) in actions) ...[
            InkWell(
              onTap: () => _triggerAction(code, label),
              borderRadius: BorderRadius.circular(8),
              hoverColor: Obsidian.elevated,
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
                child: Row(
                  children: [
                    Icon(ic, size: 14, color: Obsidian.cobaltLight),
                    const SizedBox(width: 10),
                    Expanded(
                      child: Text(
                        label,
                        style: Obsidian.ui(size: 12, color: Obsidian.text),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ],
          if (state?.remoteIsSystem == false) ...[
            const Padding(
              padding: EdgeInsets.symmetric(vertical: 6),
              child: Divider(height: 1, color: Obsidian.border),
            ),
            InkWell(
              onTap: (tab.status == 'connected' && !installBusy)
                  ? _handleRequestRemoteInstall
                  : null,
              borderRadius: BorderRadius.circular(8),
              child: Opacity(
                opacity: (tab.status == 'connected' && !installBusy) ? 1.0 : 0.50,
                child: Container(
                  padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
                  decoration: BoxDecoration(
                    color: Obsidian.a(Obsidian.amber, 0.12),
                    borderRadius: BorderRadius.circular(8),
                    border: Border.all(color: Obsidian.a(Obsidian.amber, 0.35)),
                  ),
                  child: Row(
                    children: [
                      const Icon(LucideIcons.shieldAlert, size: 14, color: Obsidian.amberLight),
                      const SizedBox(width: 10),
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
          ],
        ],
      ),
    );
  }

  Widget _buildMonitorsPopover(SessionStateDto? state) {
    final monitors = state?.monitors ?? const <MonitorInfoDto>[];
    final activeIdx = state?.activeMonitor ?? 0;

    return _ObsidianPopoverCard(
      width: 265,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              Expanded(
                child: Text(
                  'Seleccionar monitor remoto (${monitors.length})',
                  style: Obsidian.ui(size: 12, weight: FontWeight.w600, color: Obsidian.textStrong),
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
          const SizedBox(height: 6),
          for (final m in monitors) ...[
            InkWell(
              onTap: () => _selectMonitor(m.index),
              borderRadius: BorderRadius.circular(8),
              child: Container(
                margin: const EdgeInsets.only(bottom: 4),
                padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
                decoration: BoxDecoration(
                  color: m.index == activeIdx
                      ? Obsidian.a(Obsidian.cobalt, 0.20)
                      : Obsidian.elevated,
                  borderRadius: BorderRadius.circular(8),
                  border: Border.all(
                    color: m.index == activeIdx
                        ? Obsidian.a(Obsidian.cobalt, 0.45)
                        : Obsidian.borderSoft,
                  ),
                ),
                child: Row(
                  children: [
                    Expanded(
                      child: Text(
                        '${m.name.isNotEmpty ? m.name : 'Monitor ${m.index + 1}'}${m.primary ? ' (Principal)' : ''}',
                        style: Obsidian.ui(
                          size: 12,
                          weight: m.index == activeIdx ? FontWeight.w600 : FontWeight.w400,
                          color: m.index == activeIdx ? Obsidian.textStrong : Obsidian.textSoft,
                        ),
                        overflow: TextOverflow.ellipsis,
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
      constraints: const BoxConstraints(maxWidth: 720),
      child: ClipRRect(
        borderRadius: BorderRadius.circular(12),
        child: BackdropFilter(
          filter: ImageFilter.blur(sigmaX: 14, sigmaY: 14),
          child: Container(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 9),
            decoration: BoxDecoration(
              color: Obsidian.a(const Color(0xFF1A1610), 0.95),
              borderRadius: BorderRadius.circular(12),
              border: Border.all(color: Obsidian.a(Obsidian.amber, 0.45)),
              boxShadow: Obsidian.shadowGlass,
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                const Icon(LucideIcons.shieldAlert, size: 16, color: Obsidian.amberLight),
                const SizedBox(width: 10),
                Flexible(
                  child: Text(
                    'Ventana de Administrador bloqueada por Windows (UIPI) — este equipo remoto necesita RandyDesk instalado (SYSTEM) para controlar Administrador de tareas y UAC.',
                    style: Obsidian.ui(size: 11.5, color: Obsidian.amberPale, height: 1.3),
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
    );
  }

  // ===========================================================================
  // Overlay de estado (Conectando / Auth requerida / Desconectado)
  // ===========================================================================

  Widget _buildStatusOverlay(SessionTabState tab, SessionStateDto? state) {
    final status = tab.status;
    final transportLabel =
        (state?.transport.isNotEmpty ?? false) ? state!.transport : (tab.transport.isNotEmpty ? tab.transport : 'Conectando');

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
        child: Container(
          color: Obsidian.a(Obsidian.canvas, 0.84),
          alignment: Alignment.center,
          padding: const EdgeInsets.all(20),
          child: card,
        ),
      ),
    );
  }

  Widget _buildConnectingCard(SessionTabState tab, String status, String transportLabel) {
    return Container(
      width: 380,
      padding: const EdgeInsets.symmetric(horizontal: 26, vertical: 24),
      decoration: BoxDecoration(
        color: Obsidian.card,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: Obsidian.borderStrong),
        boxShadow: Obsidian.shadowGlass,
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Container(
            width: 44,
            height: 44,
            decoration: BoxDecoration(
              color: Obsidian.a(Obsidian.cobalt, 0.15),
              borderRadius: BorderRadius.circular(12),
              border: Border.all(color: Obsidian.a(Obsidian.cobalt, 0.30)),
            ),
            child: const Icon(LucideIcons.wifi, size: 22, color: Obsidian.cobaltLight),
          ),
          const SizedBox(height: 14),
          Text(
            status == 'reconnecting'
                ? 'Reconectando sesión...'
                : 'Conectando con ${tab.title}...',
            textAlign: TextAlign.center,
            style: Obsidian.ui(size: 15, weight: FontWeight.w600, color: Obsidian.textStrong),
          ),
          const SizedBox(height: 6),
          Text.rich(
            TextSpan(
              style: Obsidian.ui(size: 12, color: Obsidian.textMuted, height: 1.4),
              children: [
                TextSpan(text: 'Estableciendo túnel cifrado E2E ($transportLabel) con '),
                TextSpan(
                  text: tab.address,
                  style: Obsidian.mono(size: 12, color: Obsidian.textSoft),
                ),
                const TextSpan(text: '.'),
              ],
            ),
            textAlign: TextAlign.center,
          ),
          const SizedBox(height: 16),
          OutlinedButton(
            onPressed: () => widget.onCloseSession(tab.sessionId),
            style: OutlinedButton.styleFrom(
              backgroundColor: Obsidian.elevated,
              side: const BorderSide(color: Obsidian.borderStrong),
              padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 10),
              shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
            ),
            child: Text('Cancelar', style: Obsidian.ui(size: 12, color: Obsidian.textSoft)),
          ),
        ],
      ),
    );
  }

  Widget _buildAuthRequiredCard(SessionTabState tab, SessionStateDto? state) {
    void submitPin() {
      final pin = _pinCtrl.text;
      _pinCtrl.clear();
      widget.onReconnectWithPassword(tab, pin);
    }

    return Container(
      width: 390,
      padding: const EdgeInsets.all(24),
      decoration: BoxDecoration(
        color: Obsidian.card,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: Obsidian.borderStrong),
        boxShadow: Obsidian.shadowGlass,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              Container(
                width: 40,
                height: 40,
                decoration: BoxDecoration(
                  color: Obsidian.a(Obsidian.amber, 0.15),
                  borderRadius: BorderRadius.circular(12),
                  border: Border.all(color: Obsidian.a(Obsidian.amber, 0.30)),
                ),
                child: const Icon(LucideIcons.keyRound, size: 20, color: Obsidian.amberLight),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Contraseña requerida',
                      style: Obsidian.ui(
                        size: 14.5,
                        weight: FontWeight.w600,
                        color: Obsidian.textStrong,
                      ),
                    ),
                    Text(
                      '${tab.title} solicita PIN de acceso.',
                      style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ),
            ],
          ),
          if (state?.error != null && state!.error!.isNotEmpty) ...[
            const SizedBox(height: 12),
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
              decoration: BoxDecoration(
                color: Obsidian.a(Obsidian.danger, 0.12),
                borderRadius: BorderRadius.circular(8),
                border: Border.all(color: Obsidian.a(Obsidian.danger, 0.32)),
              ),
              child: Text(
                state.error!,
                style: Obsidian.ui(size: 12, color: Obsidian.dangerLight),
              ),
            ),
          ],
          const SizedBox(height: 14),
          TextField(
            controller: _pinCtrl,
            autofocus: true,
            obscureText: !_showPin,
            style: Obsidian.ui(size: 13, color: Obsidian.textStrong),
            onSubmitted: (_) => submitPin(),
            decoration: InputDecoration(
              hintText: 'Ingresa la contraseña del anfitrión',
              hintStyle: Obsidian.ui(size: 13, color: Obsidian.textDim),
              filled: true,
              fillColor: Obsidian.canvas,
              contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 12),
              enabledBorder: OutlineInputBorder(
                borderRadius: BorderRadius.circular(8),
                borderSide: const BorderSide(color: Obsidian.border),
              ),
              focusedBorder: OutlineInputBorder(
                borderRadius: BorderRadius.circular(8),
                borderSide: const BorderSide(color: Obsidian.cobalt),
              ),
              suffixIcon: IconButton(
                onPressed: () => setState(() => _showPin = !_showPin),
                icon: Icon(
                  _showPin ? LucideIcons.eyeOff : LucideIcons.eye,
                  size: 16,
                  color: Obsidian.textDim,
                ),
              ),
            ),
          ),
          const SizedBox(height: 16),
          Row(
            mainAxisAlignment: MainAxisAlignment.end,
            children: [
              OutlinedButton(
                onPressed: () => widget.onCloseSession(tab.sessionId),
                style: OutlinedButton.styleFrom(
                  backgroundColor: Obsidian.elevated,
                  side: const BorderSide(color: Obsidian.borderStrong),
                  padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
                  shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                ),
                child: Text('Cancelar', style: Obsidian.ui(size: 12, color: Obsidian.textSoft)),
              ),
              const SizedBox(width: 8),
              FilledButton(
                onPressed: submitPin,
                style: FilledButton.styleFrom(
                  backgroundColor: Obsidian.cobalt,
                  padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                  shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                ),
                child: Text(
                  'Desbloquear y conectar',
                  style: Obsidian.ui(size: 12.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildDisconnectedCard(SessionTabState tab, SessionStateDto? state) {
    return Container(
      width: 400,
      padding: const EdgeInsets.all(24),
      decoration: BoxDecoration(
        color: Obsidian.card,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: Obsidian.borderStrong),
        boxShadow: Obsidian.shadowGlass,
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Container(
            width: 44,
            height: 44,
            decoration: BoxDecoration(
              color: Obsidian.a(Obsidian.danger, 0.15),
              borderRadius: BorderRadius.circular(12),
              border: Border.all(color: Obsidian.a(Obsidian.danger, 0.30)),
            ),
            child: const Icon(LucideIcons.circleAlert, size: 22, color: Obsidian.dangerLight),
          ),
          const SizedBox(height: 14),
          Text(
            'Sesión desconectada',
            style: Obsidian.ui(size: 15, weight: FontWeight.w600, color: Obsidian.textStrong),
          ),
          const SizedBox(height: 6),
          Text(
            (state?.error?.isNotEmpty ?? false)
                ? state!.error!
                : 'La conexión con el equipo remoto finalizó.',
            textAlign: TextAlign.center,
            style: Obsidian.ui(size: 12, color: Obsidian.textMuted, height: 1.4),
          ),
          const SizedBox(height: 16),
          Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              FilledButton.icon(
                onPressed: () => widget.onReconnectWithPassword(tab, ''),
                icon: const Icon(LucideIcons.refreshCw, size: 14),
                label: Text(
                  'Reconectar',
                  style: Obsidian.ui(size: 12.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                ),
                style: FilledButton.styleFrom(
                  backgroundColor: Obsidian.cobalt,
                  padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                  shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                ),
              ),
              const SizedBox(width: 8),
              OutlinedButton(
                onPressed: () => widget.onCloseSession(tab.sessionId),
                style: OutlinedButton.styleFrom(
                  backgroundColor: Obsidian.elevated,
                  side: const BorderSide(color: Obsidian.borderStrong),
                  padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 10),
                  shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                ),
                child: Text(
                  'Cerrar pestaña',
                  style: Obsidian.ui(size: 12.5, color: Obsidian.textSoft),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }

  // ===========================================================================
  // Píldora flotante inferior derecha de transferencias activas
  // ===========================================================================

  Widget _buildFloatingTransfersOverlay(List<FileTransferProgressDto> transfers) {
    return SizedBox(
      width: 320,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          for (final tr in transfers) ...[
            ClipRRect(
              borderRadius: BorderRadius.circular(12),
              child: BackdropFilter(
                filter: ImageFilter.blur(sigmaX: 14, sigmaY: 14),
                child: Container(
                  padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
                  decoration: BoxDecoration(
                    color: Obsidian.a(Obsidian.card, 0.95),
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(color: Obsidian.borderStrong),
                    boxShadow: Obsidian.shadowGlass,
                  ),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Row(
                        children: [
                          Expanded(
                            child: Text(
                              '${tr.direction == 'download' ? '↓ ' : '↑ '}${tr.fileName}',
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
                            style: Obsidian.mono(size: 10.5, color: Obsidian.cobaltLight),
                          ),
                          if (tr.isActive || tr.status == 'pending') ...[
                            const SizedBox(width: 4),
                            InkWell(
                              onTap: () => _handleCancelTransfer(tr.transferId),
                              borderRadius: BorderRadius.circular(6),
                              child: const Padding(
                                padding: EdgeInsets.all(3),
                                child: Icon(LucideIcons.x, size: 13, color: Obsidian.dangerLight),
                              ),
                            ),
                          ],
                        ],
                      ),
                      const SizedBox(height: 6),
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
                      const SizedBox(height: 5),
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
// Sub-widgets compactos Obsidian Craft 2.0
// =============================================================================

class _BarDivider extends StatelessWidget {
  const _BarDivider();

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 1,
      height: 16,
      margin: const EdgeInsets.symmetric(horizontal: 6),
      color: Obsidian.borderSoft,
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
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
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

class _HudPillButton extends StatelessWidget {
  const _HudPillButton({
    required this.icon,
    required this.label,
    required this.active,
    required this.accent,
    required this.fg,
    required this.onTap,
    this.tooltip,
    this.disabled = false,
    this.badgeCount = 0,
  });

  final IconData icon;
  final String label;
  final bool active;
  final Color accent;
  final Color fg;
  final VoidCallback onTap;
  final String? tooltip;
  final bool disabled;
  final int badgeCount;

  @override
  Widget build(BuildContext context) {
    final btn = InkWell(
      onTap: disabled ? null : onTap,
      borderRadius: BorderRadius.circular(999),
      hoverColor: Obsidian.elevated,
      child: Opacity(
        opacity: disabled ? 0.45 : 1.0,
        child: Container(
          height: 28,
          padding: const EdgeInsets.symmetric(horizontal: 10),
          decoration: BoxDecoration(
            color: active ? Obsidian.a(accent, 0.20) : Colors.transparent,
            borderRadius: BorderRadius.circular(999),
            border: active ? Border.all(color: Obsidian.a(accent, 0.42)) : null,
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(icon, size: 13.5, color: active ? fg : Obsidian.textSoft),
              const SizedBox(width: 5),
              Text(
                label,
                style: Obsidian.ui(
                  size: 11.5,
                  weight: FontWeight.w500,
                  color: active ? fg : Obsidian.textSoft,
                ),
              ),
              if (badgeCount > 0) ...[
                const SizedBox(width: 5),
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 5, vertical: 1),
                  decoration: BoxDecoration(
                    color: Obsidian.danger,
                    borderRadius: BorderRadius.circular(999),
                  ),
                  child: Text(
                    badgeCount > 99 ? '99+' : '$badgeCount',
                    style: Obsidian.mono(
                      size: 9.5,
                      weight: FontWeight.w700,
                      color: Obsidian.textStrong,
                    ),
                  ),
                ),
              ],
            ],
          ),
        ),
      ),
    );

    if (tooltip != null) {
      return Tooltip(message: tooltip!, child: btn);
    }
    return btn;
  }
}

class _HudIconButton extends StatelessWidget {
  const _HudIconButton({
    required this.icon,
    required this.tooltip,
    required this.iconColor,
    required this.onTap,
  });

  final IconData icon;
  final String tooltip;
  final Color iconColor;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: tooltip,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(999),
        hoverColor: Obsidian.elevated,
        child: SizedBox(
          width: 28,
          height: 28,
          child: Icon(icon, size: 14, color: iconColor),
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
    return ClipRRect(
      borderRadius: BorderRadius.circular(14),
      child: BackdropFilter(
        filter: ImageFilter.blur(sigmaX: 16, sigmaY: 16),
        child: Container(
          width: width,
          constraints: BoxConstraints(maxHeight: maxH),
          padding: const EdgeInsets.all(12),
          decoration: BoxDecoration(
            color: Obsidian.a(Obsidian.card, 0.97),
            borderRadius: BorderRadius.circular(14),
            border: Border.all(color: Obsidian.borderStrong),
            boxShadow: Obsidian.shadowGlass,
          ),
          child: SingleChildScrollView(child: child),
        ),
      ),
    );
  }
}

class _PresetChip extends StatelessWidget {
  const _PresetChip({
    required this.label,
    required this.active,
    required this.onTap,
  });

  final String label;
  final bool active;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return InkWell(
      onTap: onTap,
      borderRadius: BorderRadius.circular(8),
      child: Container(
        padding: const EdgeInsets.symmetric(vertical: 6),
        alignment: Alignment.center,
        decoration: BoxDecoration(
          color: active ? Obsidian.a(Obsidian.cobalt, 0.22) : Obsidian.canvas,
          borderRadius: BorderRadius.circular(8),
          border: Border.all(color: active ? Obsidian.cobalt : Obsidian.border),
        ),
        child: Text(
          label,
          style: Obsidian.mono(
            size: 11,
            weight: FontWeight.w600,
            color: active ? Obsidian.textStrong : Obsidian.textSoft,
          ),
        ),
      ),
    );
  }
}
