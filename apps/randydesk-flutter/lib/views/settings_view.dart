import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../ffi/randydesk_bridge.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import '../widgets/host_modals.dart';

/// Vista Ajustes: Instalación en Windows, Conexión en la nube (avanzado Senior), Servicio SYSTEM y Guía rápida.
class SettingsView extends StatefulWidget {
  const SettingsView({
    super.key,
    required this.bridge,
    required this.hostInfo,
    required this.installStatus,
    required this.settings,
    required this.isSenior,
    required this.minimizeToTray,
    required this.onToggleMinimizeToTray,
    required this.onHideToTray,
    required this.onRefreshAll,
    required this.onToast,
  });

  final RandyDeskBridge bridge;
  final HostInfoDto? hostInfo;
  final InstallStatusDto? installStatus;
  final SettingsDto? settings;
  final bool isSenior;
  final bool minimizeToTray;
  final Future<void> Function(bool enabled) onToggleMinimizeToTray;
  final VoidCallback onHideToTray;
  final Future<void> Function() onRefreshAll;
  final ToastCallback onToast;

  @override
  State<SettingsView> createState() => _SettingsViewState();
}

class _SettingsViewState extends State<SettingsView> {
  final TextEditingController _relayCtrl = TextEditingController();
  final TextEditingController _pinCtrl = TextEditingController();
  final TextEditingController _portCtrl = TextEditingController(text: '21118');

  bool _savingRelay = false;
  String? _relayFeedback;
  bool _advancedNetOpen = false;
  ServerUsageDto? _serverUsage;
  bool _loadingUsage = false;

  bool _showPin = false;
  bool _savingPin = false;
  bool _savingPort = false;
  String? _busyAction;
  String? _copiedField;
  bool _savingTray = false;

  @override
  void initState() {
    super.initState();
    _syncFromProps();
    if (widget.isSenior) {
      _loadServerUsage();
    }
  }

  @override
  void didUpdateWidget(covariant SettingsView oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.settings?.relayUrl != oldWidget.settings?.relayUrl &&
        widget.settings != null &&
        _relayCtrl.text.isEmpty) {
      _relayCtrl.text = widget.settings!.relayUrl;
    }
    if (widget.hostInfo?.port != oldWidget.hostInfo?.port && widget.hostInfo != null) {
      _portCtrl.text = widget.hostInfo!.port.toString();
    }
    if (widget.isSenior && !oldWidget.isSenior) {
      _loadServerUsage();
    } else if (!widget.isSenior && oldWidget.isSenior) {
      setState(() {
        _serverUsage = null;
        _advancedNetOpen = false;
      });
    }
  }

  void _syncFromProps() {
    if (widget.settings != null) {
      _relayCtrl.text = widget.settings!.relayUrl;
    }
    if (widget.hostInfo != null) {
      _portCtrl.text = widget.hostInfo!.port.toString();
    }
  }

  @override
  void dispose() {
    _relayCtrl.dispose();
    _pinCtrl.dispose();
    _portCtrl.dispose();
    super.dispose();
  }

  Future<void> _loadServerUsage() async {
    if (!widget.isSenior) return;
    setState(() => _loadingUsage = true);
    try {
      final usage = await widget.bridge.adminGetServerUsage();
      if (mounted) setState(() => _serverUsage = usage);
    } catch (_) {
      // Silencioso en Ajustes
    } finally {
      if (mounted) setState(() => _loadingUsage = false);
    }
  }

  Future<void> _toggleTray(bool next) async {
    setState(() => _savingTray = true);
    try {
      await widget.onToggleMinimizeToTray(next);
    } finally {
      if (mounted) setState(() => _savingTray = false);
    }
  }

  Future<void> _copyField(String key, String? value, String label) async {
    if (value == null || value.isEmpty) return;
    await widget.bridge.copyText(value);
    if (!mounted) return;
    setState(() => _copiedField = key);
    widget.onToast(ToastKind.success, '$label copiado al portapapeles.');
    Future<void>.delayed(const Duration(milliseconds: 1800), () {
      if (mounted && _copiedField == key) setState(() => _copiedField = null);
    });
  }

  Future<void> _saveRelay() async {
    setState(() {
      _savingRelay = true;
      _relayFeedback = null;
    });
    try {
      final res = await widget.bridge.setRelayUrl(_relayCtrl.text.trim());
      if (!mounted) return;
      setState(() => _relayFeedback = res.message);
      widget.onToast(ToastKind.success, res.message);
      await widget.onRefreshAll();
    } catch (err) {
      widget.onToast(ToastKind.error, 'Error al guardar Relay: $err');
    } finally {
      if (mounted) setState(() => _savingRelay = false);
    }
  }

  Future<void> _savePin() async {
    setState(() => _savingPin = true);
    try {
      final pwd = _pinCtrl.text;
      await widget.bridge.setHostPassword(pwd);
      _pinCtrl.clear();
      widget.onToast(
        ToastKind.success,
        pwd.trim().isNotEmpty
            ? 'Contraseña / PIN de recepción actualizado.'
            : 'PIN eliminado: este equipo acepta conexiones sin contraseña local.',
      );
      await widget.onRefreshAll();
    } catch (err) {
      widget.onToast(ToastKind.error, err.toString());
    } finally {
      if (mounted) setState(() => _savingPin = false);
    }
  }

  Future<void> _clearPin() async {
    setState(() => _savingPin = true);
    try {
      await widget.bridge.setHostPassword('');
      _pinCtrl.clear();
      widget.onToast(ToastKind.info, 'PIN eliminado de este equipo.');
      await widget.onRefreshAll();
    } catch (err) {
      widget.onToast(ToastKind.error, err.toString());
    } finally {
      if (mounted) setState(() => _savingPin = false);
    }
  }

  Future<void> _savePort() async {
    final parsed = int.tryParse(_portCtrl.text.trim());
    if (parsed == null || parsed < 1024 || parsed > 65535) {
      widget.onToast(ToastKind.warning, 'Ingresa un puerto válido entre 1024 y 65535.');
      return;
    }
    setState(() => _savingPort = true);
    try {
      await widget.bridge.setHostPort(parsed);
      widget.onToast(ToastKind.success, 'Puerto local QUIC actualizado a $parsed.');
      await widget.onRefreshAll();
    } catch (err) {
      widget.onToast(ToastKind.error, err.toString());
    } finally {
      if (mounted) setState(() => _savingPort = false);
    }
  }

  Future<void> _runServiceAction(
    String key,
    Future<void> Function() fn,
    String successMsg,
  ) async {
    setState(() => _busyAction = key);
    try {
      await fn();
      widget.onToast(ToastKind.success, successMsg);
      await widget.onRefreshAll();
    } catch (err) {
      widget.onToast(ToastKind.error, err.toString());
    } finally {
      if (mounted) setState(() => _busyAction = null);
    }
  }

  @override
  Widget build(BuildContext context) {
    final install = widget.installStatus;
    final host = widget.hostInfo;
    final settings = widget.settings;

    return SingleChildScrollView(
      padding: const EdgeInsets.all(20),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(
            'Ajustes',
            style: Obsidian.ui(
              size: 18,
              weight: FontWeight.w600,
              color: Obsidian.textStrong,
              letterSpacing: -0.2,
            ),
          ),
          const SizedBox(height: 2),
          Text(
            'Instala RandyDesk en Windows, protege el acceso a este equipo y gestiona el servicio SYSTEM.',
            style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
          ),
          const SizedBox(height: 16),

          _buildInstallCard(install),
          const SizedBox(height: 16),

          _buildCloudCard(host, settings),
          const SizedBox(height: 16),

          _buildSystemServiceCard(host),
          const SizedBox(height: 16),

          _buildQuickGuideCard(),
        ],
      ),
    );
  }

  Widget _buildInstallCard(InstallStatusDto? install) {
    final runningFromInstalled = install?.runningFromInstalled ?? false;
    final installed = install?.installed ?? false;
    final badgeColor =
        runningFromInstalled ? Obsidian.emerald : (installed ? Obsidian.amber : Obsidian.cobalt);
    final badgeFg = runningFromInstalled
        ? Obsidian.emeraldLight
        : (installed ? Obsidian.amberLight : Obsidian.cobaltLight);
    final badgeLabel = runningFromInstalled
        ? 'Instalado en Windows'
        : (installed ? 'Ejecutando copia portable' : 'Modo portable');

    return Container(
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        color: Obsidian.card,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: Obsidian.border),
        boxShadow: Obsidian.shadowCard,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Container(
                width: 36,
                height: 36,
                decoration: BoxDecoration(
                  color: Obsidian.a(
                    runningFromInstalled ? Obsidian.emerald : Obsidian.cobalt,
                    0.15,
                  ),
                  borderRadius: BorderRadius.circular(10),
                  border: Border.all(
                    color: Obsidian.a(
                      runningFromInstalled ? Obsidian.emerald : Obsidian.cobalt,
                      0.30,
                    ),
                  ),
                ),
                child: Icon(
                  LucideIcons.hardDrive,
                  size: 16,
                  color: runningFromInstalled ? Obsidian.emeraldLight : Obsidian.cobaltLight,
                ),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(
                      children: [
                        Text(
                          'Instalación en Windows',
                          style: Obsidian.ui(
                            size: 14,
                            weight: FontWeight.w600,
                            color: Obsidian.textStrong,
                          ),
                        ),
                        const SizedBox(width: 8),
                        _PillBadge(label: badgeLabel, accent: badgeColor, fg: badgeFg),
                      ],
                    ),
                    const SizedBox(height: 4),
                    Text(
                      runningFromInstalled
                          ? 'RandyDesk está instalado en Program Files con Menú Inicio, Escritorio, Aplicaciones instaladas y actualización automática desde GitHub.'
                          : 'Instala RandyDesk fijo en Windows (Program Files, Menú Inicio, Escritorio, Aplicaciones instaladas y servicio SYSTEM) conservando las actualizaciones automáticas.',
                      style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
                    ),
                    const SizedBox(height: 8),
                    Wrap(
                      spacing: 6,
                      runSpacing: 6,
                      children: [
                        Container(
                          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
                          decoration: BoxDecoration(
                            color: Obsidian.canvas,
                            borderRadius: BorderRadius.circular(6),
                            border: Border.all(color: Obsidian.border),
                          ),
                          child: Text(
                            (install?.installPath.isNotEmpty ?? false)
                                ? install!.installPath
                                : r'C:\Program Files\RandyDesk\RandyDesk.exe',
                            style: Obsidian.mono(size: 11, color: Obsidian.textSoft),
                          ),
                        ),
                        if (install?.startMenuShortcut ?? false)
                          _MiniOkTag(label: 'Menú Inicio ✓', accent: Obsidian.emerald, fg: Obsidian.emeraldLight),
                        if (install?.desktopShortcut ?? false)
                          _MiniOkTag(label: 'Escritorio ✓', accent: Obsidian.emerald, fg: Obsidian.emeraldLight),
                        _MiniOkTag(
                          label: 'Auto-actualización activa',
                          accent: Obsidian.cobalt,
                          fg: Obsidian.cobaltLight,
                        ),
                      ],
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 12),
              Wrap(
                spacing: 8,
                runSpacing: 8,
                children: [
                  ElevatedButton.icon(
                    onPressed: _busyAction != null
                        ? null
                        : () => _runServiceAction(
                              'install-app',
                              widget.bridge.installApp,
                              'Instalando RandyDesk en Windows... La versión instalada se abrirá en unos segundos.',
                            ),
                    style: ElevatedButton.styleFrom(
                      backgroundColor: Obsidian.cobalt,
                      foregroundColor: Obsidian.textStrong,
                      minimumSize: const Size(0, 36),
                      padding: const EdgeInsets.symmetric(horizontal: 14),
                      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                    ),
                    icon: const Icon(LucideIcons.download, size: 14),
                    label: Text(
                      runningFromInstalled
                          ? 'Reparar / Actualizar accesos'
                          : (installed ? 'Actualizar instalación en Windows' : 'Instalar en Windows'),
                      style: Obsidian.ui(size: 12, weight: FontWeight.w600, color: Obsidian.textStrong),
                    ),
                  ),
                  if (installed)
                    TextButton.icon(
                      onPressed: _busyAction != null
                          ? null
                          : () => _runServiceAction(
                                'uninstall-app',
                                widget.bridge.uninstallApp,
                                'Desinstalando RandyDesk de Windows...',
                              ),
                      style: TextButton.styleFrom(
                        backgroundColor: Obsidian.a(Obsidian.danger, 0.10),
                        foregroundColor: Obsidian.dangerLight,
                        minimumSize: const Size(0, 36),
                        padding: const EdgeInsets.symmetric(horizontal: 12),
                        shape: RoundedRectangleBorder(
                          borderRadius: BorderRadius.circular(8),
                          side: BorderSide(color: Obsidian.a(Obsidian.danger, 0.30)),
                        ),
                      ),
                      icon: const Icon(LucideIcons.trash2, size: 14),
                      label: Text('Desinstalar de Windows', style: Obsidian.ui(size: 12, weight: FontWeight.w500)),
                    ),
                ],
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildCloudCard(HostInfoDto? host, SettingsDto? settings) {
    final disabled = settings?.relayDisabled ?? false;
    final connected = host?.relayConnected ?? false;
    final badgeAccent = disabled
        ? Obsidian.textMuted
        : (connected ? Obsidian.emerald : Obsidian.amber);
    final badgeFg = disabled
        ? Obsidian.textMuted
        : (connected ? Obsidian.emeraldLight : Obsidian.amberLight);
    final badgeText = disabled ? 'Desactivado' : (connected ? 'Conectado' : 'Reconectando');

    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 12),
      decoration: BoxDecoration(
        color: Obsidian.card,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: Obsidian.border),
        boxShadow: Obsidian.shadowCard,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Container(
                width: 32,
                height: 32,
                decoration: BoxDecoration(
                  color: Obsidian.a(Obsidian.cobalt, 0.15),
                  borderRadius: BorderRadius.circular(8),
                  border: Border.all(color: Obsidian.a(Obsidian.cobalt, 0.30)),
                ),
                child: const Icon(LucideIcons.globe, size: 16, color: Obsidian.cobaltLight),
              ),
              const SizedBox(width: 10),
              Expanded(
                child: Wrap(
                  spacing: 8,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    Text(
                      'Conexión en la nube',
                      style: Obsidian.ui(size: 13.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                    ),
                    Text('·', style: Obsidian.ui(size: 12, color: Obsidian.textDim)),
                    Text(
                      'Relay cifrado E2E automático',
                      style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ),
              _PillBadge(label: badgeText, accent: badgeAccent, fg: badgeFg, neutral: disabled),
            ],
          ),
          if (widget.isSenior) ...[
            const SizedBox(height: 10),
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
              decoration: BoxDecoration(
                color: Obsidian.canvas,
                borderRadius: BorderRadius.circular(12),
                border: Border.all(color: Obsidian.border),
              ),
              child: Row(
                children: [
                  Expanded(
                    child: Wrap(
                      spacing: 12,
                      runSpacing: 4,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: [
                        Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            const Icon(LucideIcons.activity, size: 14, color: Obsidian.cobaltLight),
                            const SizedBox(width: 6),
                            Text(
                              'Servidor hoy:',
                              style: Obsidian.ui(size: 11.5, weight: FontWeight.w500, color: Obsidian.text),
                            ),
                          ],
                        ),
                        if (_serverUsage != null) ...[
                          _inlineQuotaText(
                            'Workers:',
                            _serverUsage!.workerRequestsUsed,
                            _serverUsage!.workerRequestsLimit,
                            ' · Quedan ${formatNumber(_serverUsage!.workerRequestsRemaining)}',
                          ),
                          Text('|', style: Obsidian.ui(size: 11.5, color: Obsidian.borderStrong)),
                          _inlineQuotaText(
                            'DO:',
                            _serverUsage!.doRequestsUsed,
                            _serverUsage!.doRequestsLimit,
                            ' · Quedan ${formatNumber(_serverUsage!.doRequestsRemaining)}',
                          ),
                          Text('|', style: Obsidian.ui(size: 11.5, color: Obsidian.borderStrong)),
                          RichText(
                            text: TextSpan(
                              style: Obsidian.ui(size: 11.5, color: Obsidian.textSoft),
                              children: [
                                const TextSpan(text: 'Tráfico hoy: '),
                                TextSpan(
                                  text: formatBytes(_serverUsage!.relayBytesToday),
                                  style: Obsidian.mono(
                                    size: 11.5,
                                    weight: FontWeight.w700,
                                    color: Obsidian.textStrong,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ] else
                          Text(
                            _loadingUsage
                                ? 'Consultando consumo...'
                                : 'Sin datos de consumo disponibles',
                            style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
                          ),
                      ],
                    ),
                  ),
                  Tooltip(
                    message: 'Actualizar consumo del servidor',
                    child: IconButton(
                      onPressed: _loadingUsage ? null : _loadServerUsage,
                      icon: const Icon(LucideIcons.refreshCw, size: 14, color: Obsidian.textMuted),
                      padding: EdgeInsets.zero,
                      constraints: const BoxConstraints.tightFor(width: 28, height: 28),
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(height: 10),

            // Acordeón Red y Relay avanzado [SENIOR]
            MouseRegion(
              cursor: SystemMouseCursors.click,
              child: GestureDetector(
                onTap: () => setState(() => _advancedNetOpen = !_advancedNetOpen),
                child: Container(
                  padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
                  decoration: BoxDecoration(
                    color: Obsidian.canvas,
                    borderRadius: BorderRadius.circular(12),
                    border: Border.all(color: Obsidian.border),
                  ),
                  child: Row(
                    mainAxisAlignment: MainAxisAlignment.spaceBetween,
                    children: [
                      Row(
                        children: [
                          Text(
                            'Red y Relay avanzado',
                            style: Obsidian.ui(size: 12, weight: FontWeight.w500, color: Obsidian.textSoft),
                          ),
                          const SizedBox(width: 8),
                          _MiniOkTag(label: 'SENIOR', accent: Obsidian.cobalt, fg: Obsidian.cobaltLight),
                        ],
                      ),
                      Icon(
                        _advancedNetOpen ? LucideIcons.chevronUp : LucideIcons.chevronDown,
                        size: 16,
                        color: Obsidian.textMuted,
                      ),
                    ],
                  ),
                ),
              ),
            ),

            if (_advancedNetOpen) ...[
              const SizedBox(height: 14),
              Text(
                'URL del servidor WebSocket (wss://)',
                style: Obsidian.ui(size: 12, weight: FontWeight.w500, color: Obsidian.textSoft),
              ),
              const SizedBox(height: 6),
              TextField(
                controller: _relayCtrl,
                style: Obsidian.mono(size: 12.5, color: Obsidian.textStrong),
                decoration: obsidianInputDecoration(
                  hint: 'wss://randydesk-relay... (vacío para solo LAN/P2P)',
                ),
                onSubmitted: (_) => _saveRelay(),
              ),
              const SizedBox(height: 10),
              Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  Row(
                    children: [
                      if ((settings?.defaultRelayUrl.isNotEmpty ?? false)) ...[
                        TextButton.icon(
                          onPressed: () => setState(() => _relayCtrl.text = settings!.defaultRelayUrl),
                          style: TextButton.styleFrom(
                            backgroundColor: Obsidian.elevated,
                            foregroundColor: Obsidian.textSoft,
                            minimumSize: const Size(0, 32),
                            padding: const EdgeInsets.symmetric(horizontal: 10),
                            shape: RoundedRectangleBorder(
                              borderRadius: BorderRadius.circular(8),
                              side: const BorderSide(color: Obsidian.borderSoft),
                            ),
                          ),
                          icon: const Icon(LucideIcons.rotateCcw, size: 12),
                          label: Text('Usar oficial', style: Obsidian.ui(size: 11.5)),
                        ),
                        const SizedBox(width: 8),
                      ],
                      TextButton(
                        onPressed: () => setState(() => _relayCtrl.text = ''),
                        style: TextButton.styleFrom(
                          backgroundColor: Obsidian.elevated,
                          foregroundColor: Obsidian.textMuted,
                          minimumSize: const Size(0, 32),
                          padding: const EdgeInsets.symmetric(horizontal: 10),
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(8),
                            side: const BorderSide(color: Obsidian.borderSoft),
                          ),
                        ),
                        child: Text('Solo LAN', style: Obsidian.ui(size: 11.5)),
                      ),
                    ],
                  ),
                  ElevatedButton(
                    onPressed: _savingRelay ? null : _saveRelay,
                    style: ElevatedButton.styleFrom(
                      backgroundColor: Obsidian.cobalt,
                      foregroundColor: Obsidian.textStrong,
                      minimumSize: const Size(0, 32),
                      padding: const EdgeInsets.symmetric(horizontal: 14),
                      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                    ),
                    child: Text(
                      _savingRelay ? 'Guardando...' : 'Guardar Relay',
                      style: Obsidian.ui(size: 12, weight: FontWeight.w600, color: Obsidian.textStrong),
                    ),
                  ),
                ],
              ),
              if (_relayFeedback != null) ...[
                const SizedBox(height: 10),
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                  decoration: BoxDecoration(
                    color: Obsidian.a(Obsidian.emerald, 0.10),
                    borderRadius: BorderRadius.circular(8),
                    border: Border.all(color: Obsidian.a(Obsidian.emerald, 0.25)),
                  ),
                  child: Text(
                    _relayFeedback!,
                    style: Obsidian.ui(size: 12, color: Obsidian.emeraldLight),
                  ),
                ),
              ],

              // Puerto local QUIC (UDP)
              const SizedBox(height: 14),
              Container(
                padding: const EdgeInsets.only(top: 12),
                decoration: const BoxDecoration(
                  border: Border(top: BorderSide(color: Obsidian.border)),
                ),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.end,
                  children: [
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            'Puerto local QUIC (UDP)',
                            style: Obsidian.ui(
                              size: 12,
                              weight: FontWeight.w500,
                              color: Obsidian.textSoft,
                            ),
                          ),
                          const SizedBox(height: 6),
                          TextField(
                            controller: _portCtrl,
                            keyboardType: TextInputType.number,
                            style: Obsidian.mono(size: 12.5, color: Obsidian.textStrong),
                            decoration: obsidianInputDecoration(hint: '21118'),
                            onSubmitted: (_) => _savePort(),
                          ),
                        ],
                      ),
                    ),
                    const SizedBox(width: 12),
                    TextButton(
                      onPressed: _savingPort ? null : _savePort,
                      style: TextButton.styleFrom(
                        backgroundColor: Obsidian.elevated,
                        foregroundColor: Obsidian.text,
                        minimumSize: const Size(0, 38),
                        padding: const EdgeInsets.symmetric(horizontal: 16),
                        shape: RoundedRectangleBorder(
                          borderRadius: BorderRadius.circular(8),
                          side: const BorderSide(color: Obsidian.borderStrong),
                        ),
                      ),
                      child: Text(
                        _savingPort ? 'Aplicando...' : 'Aplicar puerto',
                        style: Obsidian.ui(size: 12, weight: FontWeight.w600),
                      ),
                    ),
                  ],
                ),
              ),

              // Identidad de red TLS
              const SizedBox(height: 14),
              Container(
                padding: const EdgeInsets.only(top: 12),
                decoration: const BoxDecoration(
                  border: Border(top: BorderSide(color: Obsidian.border)),
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'IDENTIDAD DE RED DE ESTE EQUIPO',
                      style: Obsidian.ui(
                        size: 11.5,
                        weight: FontWeight.w600,
                        color: Obsidian.textMuted,
                        letterSpacing: 0.6,
                      ),
                    ),
                    const SizedBox(height: 8),
                    Row(
                      children: [
                        Expanded(
                          child: _NetIdentityTile(
                            label: 'IP LAN local',
                            value: host?.lanIp ?? 'No detectada',
                            available: host?.lanIp != null && host!.lanIp!.isNotEmpty,
                            copied: _copiedField == 'lan',
                            onCopy: () => _copyField('lan', host?.lanIp, 'IP LAN local'),
                          ),
                        ),
                        const SizedBox(width: 8),
                        Expanded(
                          child: _NetIdentityTile(
                            label: 'IP Tailscale',
                            value: host?.tailscaleIp ?? 'No detectada',
                            available: host?.tailscaleIp != null && host!.tailscaleIp!.isNotEmpty,
                            copied: _copiedField == 'ts',
                            onCopy: () => _copyField('ts', host?.tailscaleIp, 'IP Tailscale'),
                          ),
                        ),
                        const SizedBox(width: 8),
                        Expanded(
                          child: _NetIdentityTile(
                            label: 'Huella TLS (SHA-256)',
                            value: (host?.fingerprintSha256.isNotEmpty ?? false)
                                ? host!.fingerprintSha256
                                : 'No disponible',
                            available: host?.fingerprintSha256.isNotEmpty ?? false,
                            copied: _copiedField == 'tls',
                            onCopy: () => _copyField(
                              'tls',
                              host?.fingerprintSha256,
                              'Huella TLS (SHA-256)',
                            ),
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ],
          ],
        ],
      ),
    );
  }

  Widget _inlineQuotaText(String label, int used, int limit, String suffix) {
    final pct = limit <= 0 ? 0.0 : ((used / limit) * 100.0).clamp(0.0, 100.0);
    final pctLabel = pct <= 0 ? '0%' : (pct < 10 ? '${pct.toStringAsFixed(1)}%' : '${pct.round()}%');
    final color = pct > 90
        ? Obsidian.dangerLight
        : (pct >= 70 ? Obsidian.amberLight : Obsidian.emeraldLight);
    return RichText(
      text: TextSpan(
        style: Obsidian.ui(size: 11.5, color: Obsidian.textSoft),
        children: [
          TextSpan(text: '$label '),
          TextSpan(
            text: pctLabel,
            style: Obsidian.mono(size: 11.5, weight: FontWeight.w700, color: color),
          ),
          TextSpan(text: suffix, style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted)),
        ],
      ),
    );
  }

  Widget _buildSystemServiceCard(HostInfoDto? host) {
    final status = host?.serviceStatus ?? 'not_installed';
    final (String sLabel, Color sAccent, Color sFg, bool sNeutral) = switch (status) {
      'running' => ('En ejecución', Obsidian.emerald, Obsidian.emeraldLight, false),
      'pending' => ('Pendiente', Obsidian.amber, Obsidian.amberLight, false),
      'stopped' => ('Detenido', Obsidian.textCool, Obsidian.textCool, true),
      _ => ('No instalado', Obsidian.danger, Obsidian.dangerLight, false),
    };
    final isRunning = host?.running ?? false;

    return Container(
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        color: Obsidian.card,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: Obsidian.border),
        boxShadow: Obsidian.shadowCard,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              Container(
                width: 36,
                height: 36,
                decoration: BoxDecoration(
                  color: Obsidian.a(Obsidian.emerald, 0.15),
                  borderRadius: BorderRadius.circular(10),
                  border: Border.all(color: Obsidian.a(Obsidian.emerald, 0.30)),
                ),
                child: const Icon(LucideIcons.server, size: 16, color: Obsidian.emeraldLight),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Servicio Windows SYSTEM',
                      style: Obsidian.ui(size: 14, weight: FontWeight.w600, color: Obsidian.textStrong),
                    ),
                    Text(
                      'Permite controlar ventanas UAC, pantalla de bloqueo y Ctrl+Alt+Supr.',
                      style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ),
              _PillBadge(label: sLabel, accent: sAccent, fg: sFg, neutral: sNeutral),
            ],
          ),
          const SizedBox(height: 14),

          // Recepción remota
          Container(
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(
              color: Obsidian.canvas,
              borderRadius: BorderRadius.circular(12),
              border: Border.all(color: Obsidian.border),
            ),
            child: Row(
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Row(
                        children: [
                          Text(
                            'Recepción remota',
                            style: Obsidian.ui(
                              size: 13,
                              weight: FontWeight.w500,
                              color: Obsidian.textStrong,
                            ),
                          ),
                          if (host?.serviceOnDemand ?? false) ...[
                            const SizedBox(width: 8),
                            Container(
                              padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                              decoration: BoxDecoration(
                                color: Obsidian.elevated,
                                borderRadius: BorderRadius.circular(4),
                                border: Border.all(color: Obsidian.borderSoft),
                              ),
                              child: Text(
                                'Bajo demanda',
                                style: Obsidian.mono(size: 10, color: Obsidian.textCool),
                              ),
                            ),
                          ],
                        ],
                      ),
                      const SizedBox(height: 2),
                      Text(
                        host?.statusMsg ??
                            (isRunning
                                ? 'Escuchando conexiones entrantes en segundo plano.'
                                : 'Recepción pausada en este equipo.'),
                        style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: 12),
                ElevatedButton.icon(
                  onPressed: _busyAction != null
                      ? null
                      : () => _runServiceAction(
                            'toggle',
                            () => widget.bridge.setHostRunning(!isRunning),
                            isRunning
                                ? 'Recepción detenida en este equipo.'
                                : 'Recepción activada y lista para conexiones.',
                          ),
                  style: ElevatedButton.styleFrom(
                    backgroundColor:
                        isRunning ? Obsidian.a(Obsidian.danger, 0.15) : Obsidian.emerald,
                    foregroundColor: isRunning ? Obsidian.dangerLight : const Color(0xFF051B14),
                    minimumSize: const Size(0, 32),
                    padding: const EdgeInsets.symmetric(horizontal: 12),
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(8),
                      side: BorderSide(
                        color: isRunning ? Obsidian.a(Obsidian.danger, 0.35) : Obsidian.emerald,
                      ),
                    ),
                  ),
                  icon: const Icon(LucideIcons.power, size: 14),
                  label: Text(
                    isRunning ? 'Detener recepción' : 'Activar recepción',
                    style: Obsidian.ui(
                      size: 12,
                      weight: FontWeight.w600,
                      color: isRunning ? Obsidian.dangerLight : const Color(0xFF051B14),
                    ),
                  ),
                ),
              ],
            ),
          ),
          const SizedBox(height: 10),

          // Bandeja al cerrar (X)
          Container(
            padding: const EdgeInsets.all(12),
            decoration: BoxDecoration(
              color: Obsidian.canvas,
              borderRadius: BorderRadius.circular(12),
              border: Border.all(color: Obsidian.border),
            ),
            child: Row(
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        'Mantener en bandeja al cerrar (X)',
                        style: Obsidian.ui(size: 13, weight: FontWeight.w500, color: Obsidian.textStrong),
                      ),
                      const SizedBox(height: 2),
                      Text(
                        'Deja RandyDesk activo en el ícono R (clic derecho en R → Salir para cerrar).',
                        style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: 10),
                TextButton.icon(
                  onPressed: widget.onHideToTray,
                  style: TextButton.styleFrom(
                    backgroundColor: Obsidian.elevated,
                    foregroundColor: Obsidian.textSoft,
                    minimumSize: const Size(0, 28),
                    padding: const EdgeInsets.symmetric(horizontal: 10),
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(8),
                      side: const BorderSide(color: Obsidian.borderSoft),
                    ),
                  ),
                  icon: const Icon(LucideIcons.arrowDownToLine, size: 12, color: Obsidian.cobaltLight),
                  label: Text('Enviar a bandeja', style: Obsidian.ui(size: 11.5, weight: FontWeight.w500)),
                ),
                const SizedBox(width: 10),
                ObsidianSwitch(
                  value: widget.minimizeToTray,
                  disabled: _savingTray,
                  onChanged: _toggleTray,
                ),
              ],
            ),
          ),
          const SizedBox(height: 12),

          // Botonera de servicio
          Wrap(
            spacing: 8,
            runSpacing: 8,
            children: [
              ElevatedButton.icon(
                onPressed: _busyAction != null
                    ? null
                    : () => _runServiceAction(
                          'install',
                          widget.bridge.installService,
                          'Servicio RandyDeskService instalado/actualizado.',
                        ),
                style: ElevatedButton.styleFrom(
                  backgroundColor: Obsidian.cobalt,
                  foregroundColor: Obsidian.textStrong,
                  minimumSize: const Size(0, 32),
                  padding: const EdgeInsets.symmetric(horizontal: 12),
                  shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                ),
                icon: const Icon(LucideIcons.wrench, size: 14),
                label: Text(
                  (host?.serviceNeedsUpdate ?? false)
                      ? 'Actualizar servicio'
                      : 'Instalar / Actualizar servicio',
                  style: Obsidian.ui(size: 12, weight: FontWeight.w600, color: Obsidian.textStrong),
                ),
              ),
              if (status != 'not_installed' && status != 'running')
                TextButton.icon(
                  onPressed: _busyAction != null
                      ? null
                      : () => _runServiceAction(
                            'start',
                            widget.bridge.startService,
                            'Servicio SYSTEM iniciado.',
                          ),
                  style: TextButton.styleFrom(
                    backgroundColor: Obsidian.a(Obsidian.emerald, 0.15),
                    foregroundColor: Obsidian.emeraldLight,
                    minimumSize: const Size(0, 32),
                    padding: const EdgeInsets.symmetric(horizontal: 12),
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(8),
                      side: BorderSide(color: Obsidian.a(Obsidian.emerald, 0.35)),
                    ),
                  ),
                  icon: const Icon(LucideIcons.play, size: 14),
                  label: Text('Iniciar servicio', style: Obsidian.ui(size: 12, weight: FontWeight.w600)),
                ),
              if (status != 'not_installed')
                TextButton.icon(
                  onPressed: _busyAction != null
                      ? null
                      : () => _runServiceAction(
                            'uninstall',
                            widget.bridge.uninstallService,
                            'Servicio SYSTEM desinstalado.',
                          ),
                  style: TextButton.styleFrom(
                    backgroundColor: Obsidian.elevated,
                    foregroundColor: Obsidian.textSoft,
                    minimumSize: const Size(0, 32),
                    padding: const EdgeInsets.symmetric(horizontal: 12),
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(8),
                      side: const BorderSide(color: Obsidian.borderStrong),
                    ),
                  ),
                  icon: const Icon(LucideIcons.trash2, size: 14),
                  label: Text('Desinstalar', style: Obsidian.ui(size: 12, weight: FontWeight.w500)),
                ),
              if (host != null && !host.isElevated)
                TextButton.icon(
                  onPressed: _busyAction != null
                      ? null
                      : () => _runServiceAction(
                            'admin',
                            widget.bridge.relaunchAsAdmin,
                            'Solicitando elevación de Administrador...',
                          ),
                  style: TextButton.styleFrom(
                    backgroundColor: Obsidian.a(Obsidian.amber, 0.15),
                    foregroundColor: Obsidian.amberLight,
                    minimumSize: const Size(0, 32),
                    padding: const EdgeInsets.symmetric(horizontal: 12),
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(8),
                      side: BorderSide(color: Obsidian.a(Obsidian.amber, 0.35)),
                    ),
                  ),
                  icon: const Icon(LucideIcons.shield, size: 14),
                  label: Text(
                    'Reiniciar como Administrador',
                    style: Obsidian.ui(size: 12, weight: FontWeight.w600),
                  ),
                ),
            ],
          ),
          const SizedBox(height: 14),

          // Editor de PIN local
          Container(
            padding: const EdgeInsets.only(top: 12),
            decoration: const BoxDecoration(
              border: Border(top: BorderSide(color: Obsidian.border)),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    Row(
                      children: [
                        const Icon(LucideIcons.keyRound, size: 14, color: Obsidian.amber),
                        const SizedBox(width: 6),
                        Text(
                          'Contraseña / PIN de acceso local',
                          style: Obsidian.ui(
                            size: 12,
                            weight: FontWeight.w500,
                            color: Obsidian.textSoft,
                          ),
                        ),
                      ],
                    ),
                    Text(
                      (host?.hasPassword ?? false) ? 'PIN configurado' : 'Sin PIN activo',
                      style: Obsidian.ui(size: 11, color: Obsidian.textMuted),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                Row(
                  children: [
                    Expanded(
                      child: TextField(
                        controller: _pinCtrl,
                        obscureText: !_showPin,
                        style: Obsidian.ui(size: 12.5, color: Obsidian.textStrong),
                        decoration: obsidianInputDecoration(
                          hint: 'Nueva contraseña o PIN para este equipo',
                          contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
                          suffixIcon: IconButton(
                            onPressed: () => setState(() => _showPin = !_showPin),
                            icon: Icon(
                              _showPin ? LucideIcons.eyeOff : LucideIcons.eye,
                              size: 14,
                              color: Obsidian.textDim,
                            ),
                          ),
                        ),
                        onChanged: (_) => setState(() {}),
                        onSubmitted: (_) => _savePin(),
                      ),
                    ),
                    const SizedBox(width: 8),
                    ValueListenableBuilder<TextEditingValue>(
                      valueListenable: _pinCtrl,
                      builder: (_, val, _) => TextButton(
                        onPressed: (_savingPin || val.text.trim().isEmpty) ? null : _savePin,
                        style: TextButton.styleFrom(
                          backgroundColor: Obsidian.elevated,
                          foregroundColor: Obsidian.textStrong,
                          minimumSize: const Size(0, 38),
                          padding: const EdgeInsets.symmetric(horizontal: 14),
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(8),
                            side: const BorderSide(color: Obsidian.borderStrong),
                          ),
                        ),
                        child: Text(
                          'Guardar PIN',
                          style: Obsidian.ui(size: 12, weight: FontWeight.w600),
                        ),
                      ),
                    ),
                    if (host?.hasPassword ?? false) ...[
                      const SizedBox(width: 8),
                      TextButton(
                        onPressed: _savingPin ? null : _clearPin,
                        style: TextButton.styleFrom(
                          backgroundColor: Obsidian.elevated,
                          foregroundColor: Obsidian.textMuted,
                          minimumSize: const Size(0, 38),
                          padding: const EdgeInsets.symmetric(horizontal: 12),
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(8),
                            side: const BorderSide(color: Obsidian.borderStrong),
                          ),
                        ),
                        child: Text('Quitar', style: Obsidian.ui(size: 12)),
                      ),
                    ],
                  ],
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildQuickGuideCard() {
    const tips = [
      (
        LucideIcons.wifi,
        'Promoción automática P2P',
        'Las sesiones por ID intentan conexión directa QUIC/STUN y caen automáticamente a Relay E2E si hay NAT estricto.',
      ),
      (
        LucideIcons.cpu,
        'Servicio SYSTEM bajo demanda',
        'Al instalar el servicio Windows, RandyDesk lo enciende al abrir la app y lo detiene al cerrar para consumir cero recursos.',
      ),
      (
        LucideIcons.lock,
        'Privacidad E2E real',
        'Video, audio, teclado y archivos viajan cifrados con X25519 + ChaCha20-Poly1305; el Relay nunca ve tus datos.',
      ),
      (
        LucideIcons.shield,
        'Control de accesos Senior',
        'Desde Roles y Accesos puedes emitir llaves Junior o Senior, revocarlas al instante y auditar su último uso.',
      ),
    ];

    return Container(
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        color: Obsidian.card,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: Obsidian.border),
        boxShadow: Obsidian.shadowCard,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              const Icon(LucideIcons.bookOpen, size: 16, color: Obsidian.cobalt),
              const SizedBox(width: 8),
              Text(
                'Guía rápida',
                style: Obsidian.ui(size: 14, weight: FontWeight.w600, color: Obsidian.textStrong),
              ),
            ],
          ),
          const SizedBox(height: 12),
          LayoutBuilder(
            builder: (context, constraints) {
              final twoCols = constraints.maxWidth >= 600;
              if (!twoCols) {
                return Column(
                  children: [
                    for (var i = 0; i < tips.length; i++) ...[
                      if (i > 0) const SizedBox(height: 10),
                      _GuideTile(icon: tips[i].$1, title: tips[i].$2, body: tips[i].$3),
                    ],
                  ],
                );
              }
              return Column(
                children: [
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Expanded(
                        child: _GuideTile(icon: tips[0].$1, title: tips[0].$2, body: tips[0].$3),
                      ),
                      const SizedBox(width: 12),
                      Expanded(
                        child: _GuideTile(icon: tips[1].$1, title: tips[1].$2, body: tips[1].$3),
                      ),
                    ],
                  ),
                  const SizedBox(height: 12),
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Expanded(
                        child: _GuideTile(icon: tips[2].$1, title: tips[2].$2, body: tips[2].$3),
                      ),
                      const SizedBox(width: 12),
                      Expanded(
                        child: _GuideTile(icon: tips[3].$1, title: tips[3].$2, body: tips[3].$3),
                      ),
                    ],
                  ),
                ],
              );
            },
          ),
        ],
      ),
    );
  }
}

class _PillBadge extends StatelessWidget {
  const _PillBadge({
    required this.label,
    required this.accent,
    required this.fg,
    this.neutral = false,
  });
  final String label;
  final Color accent;
  final Color fg;
  final bool neutral;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 2.5),
      decoration: BoxDecoration(
        color: neutral ? Obsidian.elevated : Obsidian.a(accent, 0.15),
        borderRadius: BorderRadius.circular(999),
        border: Border.all(
          color: neutral ? Obsidian.borderStrong : Obsidian.a(accent, 0.30),
        ),
      ),
      child: Text(label, style: Obsidian.ui(size: 10.5, weight: FontWeight.w600, color: fg)),
    );
  }
}

class _MiniOkTag extends StatelessWidget {
  const _MiniOkTag({required this.label, required this.accent, required this.fg});
  final String label;
  final Color accent;
  final Color fg;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
      decoration: BoxDecoration(
        color: Obsidian.a(accent, 0.10),
        borderRadius: BorderRadius.circular(6),
        border: Border.all(color: Obsidian.a(accent, 0.25)),
      ),
      child: Text(label, style: Obsidian.ui(size: 10.5, weight: FontWeight.w600, color: fg)),
    );
  }
}

class _NetIdentityTile extends StatelessWidget {
  const _NetIdentityTile({
    required this.label,
    required this.value,
    required this.available,
    required this.copied,
    required this.onCopy,
  });

  final String label;
  final String value;
  final bool available;
  final bool copied;
  final VoidCallback onCopy;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
      decoration: BoxDecoration(
        color: Obsidian.canvas,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: Obsidian.border),
      ),
      child: Row(
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(label, style: Obsidian.ui(size: 11, color: Obsidian.textDim)),
                const SizedBox(height: 2),
                SelectableText(
                  value,
                  maxLines: 1,
                  style: Obsidian.mono(size: 12, color: Obsidian.text),
                ),
              ],
            ),
          ),
          if (available) ...[
            const SizedBox(width: 6),
            Tooltip(
              message: 'Copiar $label',
              child: MouseRegion(
                cursor: SystemMouseCursors.click,
                child: GestureDetector(
                  onTap: onCopy,
                  child: Container(
                    padding: const EdgeInsets.all(6),
                    decoration: BoxDecoration(
                      color: Obsidian.elevated,
                      borderRadius: BorderRadius.circular(6),
                    ),
                    child: Icon(
                      copied ? LucideIcons.check : LucideIcons.copy,
                      size: 13,
                      color: copied ? Obsidian.emerald : Obsidian.textSoft,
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
}

class _GuideTile extends StatelessWidget {
  const _GuideTile({required this.icon, required this.title, required this.body});
  final IconData icon;
  final String title;
  final String body;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(14),
      decoration: BoxDecoration(
        color: Obsidian.canvas,
        borderRadius: BorderRadius.circular(12),
        border: Border.all(color: Obsidian.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              Icon(icon, size: 14, color: Obsidian.cobaltLight),
              const SizedBox(width: 8),
              Expanded(
                child: Text(
                  title,
                  style: Obsidian.ui(size: 12.5, weight: FontWeight.w600, color: Obsidian.text),
                ),
              ),
            ],
          ),
          const SizedBox(height: 6),
          Text(body, style: Obsidian.ui(size: 11.5, height: 1.4, color: Obsidian.textMuted)),
        ],
      ),
    );
  }
}
