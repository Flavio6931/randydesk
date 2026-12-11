import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../ffi/randydesk_bridge.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import '../widgets/host_modals.dart';
import '../widgets/obsidian_primitives.dart';

/// Vista Ajustes: Instalación y servicio SYSTEM, seguridad local, bandeja, red avanzada Senior y guía rápida.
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
  String? _pinFeedback;
  bool _savingPort = false;
  String? _portFeedback;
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
    setState(() {
      _savingPin = true;
      _pinFeedback = null;
    });
    try {
      final pwd = _pinCtrl.text;
      await widget.bridge.setHostPassword(pwd);
      _pinCtrl.clear();
      final msg = pwd.trim().isNotEmpty
          ? 'Contraseña / PIN de recepción actualizado.'
          : 'PIN eliminado: este equipo acepta conexiones sin contraseña local.';
      if (mounted) {
        setState(() => _pinFeedback = msg);
        Future<void>.delayed(const Duration(seconds: 3), () {
          if (mounted && _pinFeedback == msg) setState(() => _pinFeedback = null);
        });
      }
      widget.onToast(ToastKind.success, msg);
      await widget.onRefreshAll();
    } catch (err) {
      widget.onToast(ToastKind.error, err.toString());
    } finally {
      if (mounted) setState(() => _savingPin = false);
    }
  }

  Future<void> _clearPin() async {
    setState(() {
      _savingPin = true;
      _pinFeedback = null;
    });
    try {
      await widget.bridge.setHostPassword('');
      _pinCtrl.clear();
      const msg = 'PIN eliminado de este equipo.';
      if (mounted) {
        setState(() => _pinFeedback = msg);
        Future<void>.delayed(const Duration(seconds: 3), () {
          if (mounted && _pinFeedback == msg) setState(() => _pinFeedback = null);
        });
      }
      widget.onToast(ToastKind.info, msg);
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
    setState(() {
      _savingPort = true;
      _portFeedback = null;
    });
    try {
      await widget.bridge.setHostPort(parsed);
      final msg = 'Puerto local QUIC actualizado a $parsed.';
      if (mounted) {
        setState(() => _portFeedback = msg);
        Future<void>.delayed(const Duration(seconds: 3), () {
          if (mounted && _portFeedback == msg) setState(() => _portFeedback = null);
        });
      }
      widget.onToast(ToastKind.success, msg);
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
      padding: const EdgeInsets.symmetric(horizontal: 28, vertical: 24),
      child: Align(
        alignment: Alignment.topCenter,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 980),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              // Cabecera limpia
              Row(
                crossAxisAlignment: CrossAxisAlignment.center,
                children: [
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          'Ajustes',
                          style: Obsidian.ui(
                            size: 20,
                            weight: FontWeight.w600,
                            color: Obsidian.textStrong,
                            letterSpacing: -0.3,
                          ),
                        ),
                        const SizedBox(height: 3),
                        Text(
                          'Gestiona la instalación en Windows, el servicio SYSTEM, la seguridad local y la red.',
                          style: Obsidian.ui(size: 12.5, color: Obsidian.textMuted),
                        ),
                      ],
                    ),
                  ),
                  if (settings != null && settings.version.isNotEmpty) ...[
                    const SizedBox(width: 12),
                    Container(
                      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
                      decoration: BoxDecoration(
                        color: Obsidian.card,
                        borderRadius: BorderRadius.circular(8),
                        border: Border.all(color: Obsidian.border),
                      ),
                      child: Text(
                        'v${settings.version}',
                        style: Obsidian.mono(
                          size: 11.5,
                          weight: FontWeight.w600,
                          color: Obsidian.textSoft,
                        ),
                      ),
                    ),
                  ],
                ],
              ),
              const SizedBox(height: 18),

              // Bloque 1: Instalación y servicio SYSTEM
              _buildInstallAndServiceCard(install, host),
              const SizedBox(height: 16),

              // Bloque 2: Seguridad y acceso remoto
              _buildSecurityAndRemoteCard(host),
              const SizedBox(height: 16),

              // Bloque 3: Bandeja del sistema
              _buildTrayCard(),
              const SizedBox(height: 16),

              // Bloque 4: Red avanzada / Relay para Senior
              _buildCloudAndNetworkCard(host, settings),
              const SizedBox(height: 16),

              // Bloque 5: Guía rápida compacta
              _buildQuickGuideCard(),
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildInstallAndServiceCard(InstallStatusDto? install, HostInfoDto? host) {
    final runningFromInstalled = install?.runningFromInstalled ?? false;
    final installed = install?.installed ?? false;
    final installAccent =
        runningFromInstalled ? Obsidian.emerald : (installed ? Obsidian.amber : Obsidian.cobalt);
    final installFg = runningFromInstalled
        ? Obsidian.emeraldLight
        : (installed ? Obsidian.amberLight : Obsidian.cobaltLight);
    final installLabel = runningFromInstalled
        ? 'Instalado'
        : (installed ? 'Copia portátil' : 'Modo portátil');

    final serviceStatus = host?.serviceStatus ?? 'not_installed';
    final (String svcLabel, Color svcAccent, Color svcFg, bool svcNeutral, bool svcAnimate) =
        switch (serviceStatus) {
      'running' => ('Servicio SYSTEM activo', Obsidian.emerald, Obsidian.emeraldLight, false, true),
      'pending' => ('Servicio pendiente', Obsidian.amber, Obsidian.amberLight, false, true),
      'stopped' => ('Servicio detenido', Obsidian.textCool, Obsidian.textCool, true, false),
      _ => ('Servicio no instalado', Obsidian.danger, Obsidian.dangerLight, false, false),
    };

    final installPath = (install?.installPath.isNotEmpty ?? false)
        ? install!.installPath
        : r'C:\Program Files\RandyDesk\RandyDesk.exe';
    final pathCopied = _copiedField == 'install_path';

    return ObsidianSurface(
      padding: const EdgeInsets.all(20),
      radius: 14,
      shadows: Obsidian.shadowCard,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // Encabezado del bloque
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              _SettingsIconTile(
                icon: LucideIcons.hardDrive,
                accent: runningFromInstalled ? Obsidian.emerald : Obsidian.cobalt,
                iconColor: runningFromInstalled ? Obsidian.emeraldLight : Obsidian.cobaltLight,
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Wrap(
                      spacing: 8,
                      runSpacing: 6,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: [
                        Text(
                          'Instalación y servicio SYSTEM',
                          style: Obsidian.ui(
                            size: 14.5,
                            weight: FontWeight.w600,
                            color: Obsidian.textStrong,
                          ),
                        ),
                        _StatusBadge(
                          label: installLabel,
                          accent: installAccent,
                          fg: installFg,
                          showDot: true,
                          animateDot: runningFromInstalled,
                        ),
                        _StatusBadge(
                          label: svcLabel,
                          accent: svcAccent,
                          fg: svcFg,
                          neutral: svcNeutral,
                          showDot: true,
                          animateDot: svcAnimate,
                        ),
                      ],
                    ),
                    const SizedBox(height: 4),
                    Text(
                      runningFromInstalled
                          ? 'RandyDesk está instalado en Program Files con Menú Inicio, Escritorio, Aplicaciones instaladas y actualización automática desde GitHub.'
                          : 'Instala RandyDesk fijo en Windows (Program Files, Menú Inicio, Escritorio y servicio SYSTEM) conservando las actualizaciones automáticas.',
                      style: Obsidian.ui(size: 12, height: 1.4, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ),
            ],
          ),
          const SizedBox(height: 14),

          // Ruta instalada + etiquetas + botones de instalación
          Container(
            padding: const EdgeInsets.all(14),
            decoration: BoxDecoration(
              color: Obsidian.canvas,
              borderRadius: BorderRadius.circular(10),
              border: Border.all(color: Obsidian.border),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  children: [
                    Expanded(
                      child: Wrap(
                        spacing: 6,
                        runSpacing: 6,
                        crossAxisAlignment: WrapCrossAlignment.center,
                        children: [
                          Container(
                            padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 4),
                            decoration: BoxDecoration(
                              color: Obsidian.card,
                              borderRadius: BorderRadius.circular(6),
                              border: Border.all(color: Obsidian.borderStrong),
                            ),
                            child: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                Flexible(
                                  child: Text(
                                    installPath,
                                    overflow: TextOverflow.ellipsis,
                                    style: Obsidian.mono(size: 11.5, color: Obsidian.textSoft),
                                  ),
                                ),
                                const SizedBox(width: 8),
                                Tooltip(
                                  message: pathCopied ? 'Ruta copiada' : 'Copiar ruta',
                                  child: MouseRegion(
                                    cursor: SystemMouseCursors.click,
                                    child: GestureDetector(
                                      onTap: () => _copyField(
                                        'install_path',
                                        installPath,
                                        'Ruta de instalación',
                                      ),
                                      child: Icon(
                                        pathCopied ? LucideIcons.check : LucideIcons.copy,
                                        size: 12.5,
                                        color: pathCopied ? Obsidian.emeraldLight : Obsidian.textDim,
                                      ),
                                    ),
                                  ),
                                ),
                              ],
                            ),
                          ),
                          if (install?.startMenuShortcut ?? false)
                            const _MiniFeatureTag(
                              label: 'Menú Inicio',
                              icon: LucideIcons.check,
                              accent: Obsidian.emerald,
                              fg: Obsidian.emeraldLight,
                            ),
                          if (install?.desktopShortcut ?? false)
                            const _MiniFeatureTag(
                              label: 'Escritorio',
                              icon: LucideIcons.check,
                              accent: Obsidian.emerald,
                              fg: Obsidian.emeraldLight,
                            ),
                          const _MiniFeatureTag(
                            label: 'Auto-actualización activa',
                            icon: LucideIcons.sparkles,
                            accent: Obsidian.cobalt,
                            fg: Obsidian.cobaltLight,
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 12),
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    _SettingsCobaltButton(
                      icon: LucideIcons.download,
                      label: runningFromInstalled
                          ? 'Reparar / Actualizar accesos'
                          : (installed ? 'Actualizar instalación en Windows' : 'Instalar en Windows'),
                      onPressed: _busyAction != null
                          ? null
                          : () => _runServiceAction(
                                'install-app',
                                widget.bridge.installApp,
                                'Instalando RandyDesk en Windows... La versión instalada se abrirá en unos segundos.',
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
                          minimumSize: const Size(0, 34),
                          padding: const EdgeInsets.symmetric(horizontal: 12),
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(8),
                            side: BorderSide(color: Obsidian.a(Obsidian.danger, 0.30)),
                          ),
                        ),
                        icon: const Icon(LucideIcons.trash2, size: 14),
                        label: Text(
                          'Desinstalar de Windows',
                          style: Obsidian.ui(
                            size: 12,
                            weight: FontWeight.w500,
                            color: Obsidian.dangerLight,
                          ),
                        ),
                      ),
                  ],
                ),
              ],
            ),
          ),
          const SizedBox(height: 12),

          // Controles del servicio Windows SYSTEM
          Container(
            padding: const EdgeInsets.all(14),
            decoration: BoxDecoration(
              color: Obsidian.canvas,
              borderRadius: BorderRadius.circular(10),
              border: Border.all(color: Obsidian.border),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  children: [
                    const Icon(LucideIcons.server, size: 15, color: Obsidian.emeraldLight),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Wrap(
                        spacing: 8,
                        runSpacing: 4,
                        crossAxisAlignment: WrapCrossAlignment.center,
                        children: [
                          Text(
                            'Servicio Windows SYSTEM',
                            style: Obsidian.ui(
                              size: 13,
                              weight: FontWeight.w600,
                              color: Obsidian.textStrong,
                            ),
                          ),
                          if (host?.serviceOnDemand ?? false)
                            Container(
                              padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
                              decoration: BoxDecoration(
                                color: Obsidian.elevated,
                                borderRadius: BorderRadius.circular(5),
                                border: Border.all(color: Obsidian.borderSoft),
                              ),
                              child: Text(
                                'Bajo demanda',
                                style: Obsidian.mono(size: 10.5, color: Obsidian.textSoft),
                              ),
                            ),
                        ],
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 4),
                Text(
                  'Permite controlar ventanas UAC, pantalla de bloqueo y Ctrl+Alt+Supr sin perder conexión.',
                  style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
                ),
                const SizedBox(height: 12),
                Wrap(
                  spacing: 8,
                  runSpacing: 8,
                  children: [
                    TextButton.icon(
                      onPressed: _busyAction != null
                          ? null
                          : () => _runServiceAction(
                                'install',
                                widget.bridge.installService,
                                'Servicio RandyDeskService instalado/actualizado.',
                              ),
                      style: TextButton.styleFrom(
                        backgroundColor: Obsidian.elevated,
                        foregroundColor: Obsidian.textStrong,
                        minimumSize: const Size(0, 32),
                        padding: const EdgeInsets.symmetric(horizontal: 12),
                        shape: RoundedRectangleBorder(
                          borderRadius: BorderRadius.circular(8),
                          side: const BorderSide(color: Obsidian.borderStrong),
                        ),
                      ),
                      icon: const Icon(LucideIcons.wrench, size: 13.5, color: Obsidian.cobaltLight),
                      label: Text(
                        (host?.serviceNeedsUpdate ?? false)
                            ? 'Actualizar servicio'
                            : 'Instalar / Actualizar servicio',
                        style: Obsidian.ui(
                          size: 12,
                          weight: FontWeight.w600,
                          color: Obsidian.textStrong,
                        ),
                      ),
                    ),
                    if (serviceStatus != 'not_installed' && serviceStatus != 'running')
                      TextButton.icon(
                        onPressed: _busyAction != null
                            ? null
                            : () => _runServiceAction(
                                  'start',
                                  widget.bridge.startService,
                                  'Servicio SYSTEM iniciado.',
                                ),
                        style: TextButton.styleFrom(
                          backgroundColor: Obsidian.a(Obsidian.emerald, 0.14),
                          foregroundColor: Obsidian.emeraldLight,
                          minimumSize: const Size(0, 32),
                          padding: const EdgeInsets.symmetric(horizontal: 12),
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(8),
                            side: BorderSide(color: Obsidian.a(Obsidian.emerald, 0.35)),
                          ),
                        ),
                        icon: const Icon(LucideIcons.play, size: 13.5),
                        label: Text(
                          'Iniciar servicio',
                          style: Obsidian.ui(
                            size: 12,
                            weight: FontWeight.w600,
                            color: Obsidian.emeraldLight,
                          ),
                        ),
                      ),
                    if (serviceStatus != 'not_installed')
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
                        icon: const Icon(LucideIcons.trash2, size: 13.5),
                        label: Text(
                          'Desinstalar servicio',
                          style: Obsidian.ui(size: 12, weight: FontWeight.w500, color: Obsidian.textSoft),
                        ),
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
                          backgroundColor: Obsidian.a(Obsidian.amber, 0.14),
                          foregroundColor: Obsidian.amberLight,
                          minimumSize: const Size(0, 32),
                          padding: const EdgeInsets.symmetric(horizontal: 12),
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(8),
                            side: BorderSide(color: Obsidian.a(Obsidian.amber, 0.35)),
                          ),
                        ),
                        icon: const Icon(LucideIcons.shield, size: 13.5),
                        label: Text(
                          'Reiniciar como Administrador',
                          style: Obsidian.ui(
                            size: 12,
                            weight: FontWeight.w600,
                            color: Obsidian.amberLight,
                          ),
                        ),
                      ),
                  ],
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildSecurityAndRemoteCard(HostInfoDto? host) {
    final isRunning = host?.running ?? false;
    final hasPin = host?.hasPassword ?? false;

    return ObsidianSurface(
      padding: const EdgeInsets.all(20),
      radius: 14,
      shadows: Obsidian.shadowCard,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              _SettingsIconTile(
                icon: LucideIcons.shieldCheck,
                accent: isRunning ? Obsidian.emerald : Obsidian.textCool,
                iconColor: isRunning ? Obsidian.emeraldLight : Obsidian.textSoft,
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Seguridad y acceso remoto',
                      style: Obsidian.ui(
                        size: 14.5,
                        weight: FontWeight.w600,
                        color: Obsidian.textStrong,
                      ),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      'Controla la recepción de conexiones entrantes y protege este equipo con un PIN local.',
                      style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ),
              _StatusBadge(
                label: isRunning ? 'Recepción activa' : 'Recepción pausada',
                accent: isRunning ? Obsidian.emerald : Obsidian.textCool,
                fg: isRunning ? Obsidian.emeraldLight : Obsidian.textMuted,
                neutral: !isRunning,
                showDot: true,
                animateDot: isRunning,
              ),
            ],
          ),
          const SizedBox(height: 14),

          // Recepción remota
          Container(
            padding: const EdgeInsets.all(14),
            decoration: BoxDecoration(
              color: Obsidian.canvas,
              borderRadius: BorderRadius.circular(10),
              border: Border.all(color: Obsidian.border),
            ),
            child: Row(
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        'Recepción remota en este equipo',
                        style: Obsidian.ui(
                          size: 13,
                          weight: FontWeight.w500,
                          color: Obsidian.textStrong,
                        ),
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
                        isRunning ? Obsidian.a(Obsidian.danger, 0.14) : Obsidian.emerald,
                    foregroundColor: isRunning ? Obsidian.dangerLight : const Color(0xFF051B14),
                    elevation: 0,
                    minimumSize: const Size(0, 34),
                    padding: const EdgeInsets.symmetric(horizontal: 13),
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
          const SizedBox(height: 12),

          // Editor de PIN local con tipografía monoespaciada
          Container(
            padding: const EdgeInsets.all(14),
            decoration: BoxDecoration(
              color: Obsidian.glass,
              borderRadius: BorderRadius.circular(10),
              border: Border.all(color: Obsidian.border),
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    Row(
                      children: [
                        const Icon(LucideIcons.keyRound, size: 14.5, color: Obsidian.amberLight),
                        const SizedBox(width: 7),
                        Text(
                          'Contraseña / PIN de acceso local',
                          style: Obsidian.ui(
                            size: 12.5,
                            weight: FontWeight.w600,
                            color: Obsidian.textStrong,
                          ),
                        ),
                      ],
                    ),
                    _StatusBadge(
                      label: hasPin ? 'PIN configurado' : 'Sin PIN activo',
                      accent: hasPin ? Obsidian.emerald : Obsidian.textCool,
                      fg: hasPin ? Obsidian.emeraldLight : Obsidian.textMuted,
                      neutral: !hasPin,
                      showDot: hasPin,
                      animateDot: false,
                    ),
                  ],
                ),
                const SizedBox(height: 10),
                Row(
                  children: [
                    Expanded(
                      child: TextField(
                        controller: _pinCtrl,
                        obscureText: !_showPin,
                        style: Obsidian.mono(size: 13, color: Obsidian.textStrong),
                        decoration: _settingsInputDecoration(
                          hint: 'Nueva contraseña o PIN para este equipo',
                          suffixIcon: IconButton(
                            onPressed: () => setState(() => _showPin = !_showPin),
                            icon: Icon(
                              _showPin ? LucideIcons.eyeOff : LucideIcons.eye,
                              size: 15,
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
                      builder: (_, val, _) {
                        final canSave = !_savingPin && val.text.trim().isNotEmpty;
                        return _SettingsCobaltButton(
                          icon: LucideIcons.save,
                          label: _savingPin ? 'Guardando...' : 'Guardar PIN',
                          onPressed: canSave ? _savePin : null,
                          height: 38,
                        );
                      },
                    ),
                    if (hasPin) ...[
                      const SizedBox(width: 8),
                      TextButton(
                        onPressed: _savingPin ? null : _clearPin,
                        style: TextButton.styleFrom(
                          backgroundColor: Obsidian.elevated,
                          foregroundColor: Obsidian.textSoft,
                          minimumSize: const Size(0, 38),
                          padding: const EdgeInsets.symmetric(horizontal: 12),
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(8),
                            side: const BorderSide(color: Obsidian.borderStrong),
                          ),
                        ),
                        child: Text('Quitar', style: Obsidian.ui(size: 12, color: Obsidian.textSoft)),
                      ),
                    ],
                  ],
                ),
                if (_pinFeedback != null) ...[
                  const SizedBox(height: 10),
                  _InlineFeedbackBanner(message: _pinFeedback!),
                ],
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildTrayCard() {
    return ObsidianSurface(
      padding: const EdgeInsets.all(20),
      radius: 14,
      shadows: Obsidian.shadowCard,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              const _SettingsIconTile(
                icon: LucideIcons.arrowDownToLine,
                accent: Obsidian.cobalt,
                iconColor: Obsidian.cobaltLight,
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Bandeja del sistema',
                      style: Obsidian.ui(
                        size: 14.5,
                        weight: FontWeight.w600,
                        color: Obsidian.textStrong,
                      ),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      'Define qué ocurre al pulsar el botón de cierre de la ventana principal.',
                      style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ),
              const _StatusBadge(
                label: 'Solo este equipo',
                accent: Obsidian.textCool,
                fg: Obsidian.textMuted,
                neutral: true,
              ),
            ],
          ),
          const SizedBox(height: 14),
          Container(
            padding: const EdgeInsets.all(14),
            decoration: BoxDecoration(
              color: Obsidian.canvas,
              borderRadius: BorderRadius.circular(10),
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
                        style: Obsidian.ui(
                          size: 13,
                          weight: FontWeight.w500,
                          color: Obsidian.textStrong,
                        ),
                      ),
                      const SizedBox(height: 2),
                      Text(
                        'Deja RandyDesk activo en el ícono R en segundo plano. Para cerrarlo por completo haz clic derecho en R y elige Salir.',
                        style: Obsidian.ui(size: 11.5, height: 1.4, color: Obsidian.textMuted),
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: 12),
                TextButton.icon(
                  onPressed: widget.onHideToTray,
                  style: TextButton.styleFrom(
                    backgroundColor: Obsidian.elevated,
                    foregroundColor: Obsidian.textSoft,
                    minimumSize: const Size(0, 32),
                    padding: const EdgeInsets.symmetric(horizontal: 11),
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(8),
                      side: const BorderSide(color: Obsidian.borderStrong),
                    ),
                  ),
                  icon: const Icon(LucideIcons.arrowDownToLine, size: 13, color: Obsidian.cobaltLight),
                  label: Text(
                    'Enviar a bandeja',
                    style: Obsidian.ui(size: 12, weight: FontWeight.w500, color: Obsidian.textSoft),
                  ),
                ),
                const SizedBox(width: 12),
                ObsidianSwitch(
                  value: widget.minimizeToTray,
                  disabled: _savingTray,
                  onChanged: _toggleTray,
                ),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildCloudAndNetworkCard(HostInfoDto? host, SettingsDto? settings) {
    final disabled = settings?.relayDisabled ?? false;
    final connected = host?.relayConnected ?? false;
    final badgeAccent = disabled
        ? Obsidian.textMuted
        : (connected ? Obsidian.emerald : Obsidian.amber);
    final badgeFg = disabled
        ? Obsidian.textMuted
        : (connected ? Obsidian.emeraldLight : Obsidian.amberLight);
    final badgeText = disabled ? 'Desactivado' : (connected ? 'Conectado' : 'Reconectando');

    return ObsidianSurface(
      padding: const EdgeInsets.all(20),
      radius: 14,
      shadows: Obsidian.shadowCard,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              const _SettingsIconTile(
                icon: LucideIcons.globe,
                accent: Obsidian.cobalt,
                iconColor: Obsidian.cobaltLight,
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      widget.isSenior ? 'Red avanzada y Relay' : 'Conexión en la nube',
                      style: Obsidian.ui(
                        size: 14.5,
                        weight: FontWeight.w600,
                        color: Obsidian.textStrong,
                      ),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      'Relay cifrado de extremo a extremo automático con promoción P2P.',
                      style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ),
              _StatusBadge(
                label: badgeText,
                accent: badgeAccent,
                fg: badgeFg,
                neutral: disabled,
                showDot: true,
                animateDot: !disabled,
              ),
            ],
          ),
          if (widget.isSenior) ...[
            const SizedBox(height: 14),
            // Resumen compacto de consumo Cloudflare
            Container(
              padding: const EdgeInsets.all(14),
              decoration: BoxDecoration(
                color: Obsidian.glass,
                borderRadius: BorderRadius.circular(10),
                border: Border.all(color: Obsidian.border),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Row(
                    mainAxisAlignment: MainAxisAlignment.spaceBetween,
                    children: [
                      Row(
                        children: [
                          const Icon(LucideIcons.activity, size: 14, color: Obsidian.cobaltLight),
                          const SizedBox(width: 7),
                          Text(
                            'Consumo del servidor Cloudflare (hoy UTC)',
                            style: Obsidian.ui(
                              size: 12,
                              weight: FontWeight.w600,
                              color: Obsidian.textStrong,
                            ),
                          ),
                        ],
                      ),
                      Tooltip(
                        message: 'Actualizar consumo del servidor',
                        child: TextButton.icon(
                          onPressed: _loadingUsage ? null : _loadServerUsage,
                          style: TextButton.styleFrom(
                            backgroundColor: Obsidian.elevated,
                            foregroundColor: Obsidian.textSoft,
                            minimumSize: const Size(0, 26),
                            padding: const EdgeInsets.symmetric(horizontal: 9),
                            shape: RoundedRectangleBorder(
                              borderRadius: BorderRadius.circular(6),
                              side: const BorderSide(color: Obsidian.borderSoft),
                            ),
                          ),
                          icon: Icon(
                            LucideIcons.refreshCw,
                            size: 12,
                            color: _loadingUsage ? Obsidian.cobaltLight : Obsidian.textSoft,
                          ),
                          label: Text(
                            _loadingUsage ? 'Consultando...' : 'Actualizar',
                            style: Obsidian.ui(size: 11, weight: FontWeight.w500, color: Obsidian.textSoft),
                          ),
                        ),
                      ),
                    ],
                  ),
                  const SizedBox(height: 10),
                  if (_serverUsage != null) ...[
                    LayoutBuilder(
                      builder: (context, constraints) {
                        final stacked = constraints.maxWidth < 580;
                        final wBar = _CompactUsageMeter(
                          label: 'Workers',
                          used: _serverUsage!.workerRequestsUsed,
                          limit: _serverUsage!.workerRequestsLimit,
                          remaining: _serverUsage!.workerRequestsRemaining,
                        );
                        final doBar = _CompactUsageMeter(
                          label: 'Durable Objects',
                          used: _serverUsage!.doRequestsUsed,
                          limit: _serverUsage!.doRequestsLimit,
                          remaining: _serverUsage!.doRequestsRemaining,
                        );
                        if (stacked) {
                          return Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              wBar,
                              const SizedBox(height: 10),
                              doBar,
                            ],
                          );
                        }
                        return Row(
                          children: [
                            Expanded(child: wBar),
                            const SizedBox(width: 14),
                            Expanded(child: doBar),
                          ],
                        );
                      },
                    ),
                    const SizedBox(height: 10),
                    Row(
                      children: [
                        const Icon(LucideIcons.hardDrive, size: 13, color: Obsidian.emeraldLight),
                        const SizedBox(width: 6),
                        Text(
                          'Tráfico Relay hoy: ',
                          style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
                        ),
                        Text(
                          formatBytes(_serverUsage!.relayBytesToday),
                          style: Obsidian.mono(
                            size: 11.5,
                            weight: FontWeight.w700,
                            color: Obsidian.textStrong,
                          ),
                        ),
                      ],
                    ),
                  ] else
                    Text(
                      _loadingUsage
                          ? 'Consultando métricas de consumo en Cloudflare...'
                          : 'Sin datos de consumo disponibles por el momento.',
                      style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
                    ),
                ],
              ),
            ),
            const SizedBox(height: 12),

            // Acordeón Red y Relay avanzado (Senior)
            MouseRegion(
              cursor: SystemMouseCursors.click,
              child: GestureDetector(
                onTap: () => setState(() => _advancedNetOpen = !_advancedNetOpen),
                child: AnimatedContainer(
                  duration: const Duration(milliseconds: 140),
                  padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
                  decoration: BoxDecoration(
                    color: _advancedNetOpen ? Obsidian.elevated : Obsidian.canvas,
                    borderRadius: BorderRadius.circular(10),
                    border: Border.all(
                      color: _advancedNetOpen ? Obsidian.borderStrong : Obsidian.border,
                    ),
                  ),
                  child: Row(
                    mainAxisAlignment: MainAxisAlignment.spaceBetween,
                    children: [
                      Row(
                        children: [
                          const Icon(LucideIcons.slidersHorizontal, size: 14, color: Obsidian.cobaltLight),
                          const SizedBox(width: 8),
                          Text(
                            'Configuración avanzada de Relay y red',
                            style: Obsidian.ui(
                              size: 12.5,
                              weight: FontWeight.w600,
                              color: Obsidian.textStrong,
                            ),
                          ),
                          const SizedBox(width: 8),
                          const _MiniFeatureTag(
                            label: 'Solo Senior',
                            accent: Obsidian.cobalt,
                            fg: Obsidian.cobaltLight,
                          ),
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
                decoration: _settingsInputDecoration(
                  hint: 'wss://randydesk-relay... (vacío para solo LAN/P2P)',
                ),
                onSubmitted: (_) => _saveRelay(),
              ),
              const SizedBox(height: 10),
              Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  Wrap(
                    spacing: 8,
                    runSpacing: 8,
                    children: [
                      if ((settings?.defaultRelayUrl.isNotEmpty ?? false))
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
                          icon: const Icon(LucideIcons.rotateCcw, size: 12.5),
                          label: Text('Usar oficial', style: Obsidian.ui(size: 11.5, color: Obsidian.textSoft)),
                        ),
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
                        child: Text('Solo LAN', style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted)),
                      ),
                    ],
                  ),
                  _SettingsCobaltButton(
                    icon: LucideIcons.save,
                    label: _savingRelay ? 'Guardando...' : 'Guardar Relay',
                    onPressed: _savingRelay ? null : _saveRelay,
                    height: 34,
                  ),
                ],
              ),
              if (_relayFeedback != null) ...[
                const SizedBox(height: 10),
                _InlineFeedbackBanner(message: _relayFeedback!),
              ],

              // Puerto local QUIC (UDP)
              const SizedBox(height: 14),
              Container(
                padding: const EdgeInsets.only(top: 14),
                decoration: const BoxDecoration(
                  border: Border(top: BorderSide(color: Obsidian.border)),
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    Row(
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
                                style: Obsidian.mono(size: 13, color: Obsidian.textStrong),
                                decoration: _settingsInputDecoration(hint: '21118'),
                                onSubmitted: (_) => _savePort(),
                              ),
                            ],
                          ),
                        ),
                        const SizedBox(width: 10),
                        TextButton.icon(
                          onPressed: _savingPort ? null : _savePort,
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
                          icon: const Icon(LucideIcons.check, size: 14, color: Obsidian.cobaltLight),
                          label: Text(
                            _savingPort ? 'Aplicando...' : 'Aplicar puerto',
                            style: Obsidian.ui(
                              size: 12,
                              weight: FontWeight.w600,
                              color: Obsidian.textStrong,
                            ),
                          ),
                        ),
                      ],
                    ),
                    if (_portFeedback != null) ...[
                      const SizedBox(height: 10),
                      _InlineFeedbackBanner(message: _portFeedback!),
                    ],
                  ],
                ),
              ),

              // Identidad de red TLS
              const SizedBox(height: 14),
              Container(
                padding: const EdgeInsets.only(top: 14),
                decoration: const BoxDecoration(
                  border: Border(top: BorderSide(color: Obsidian.border)),
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Identidad de red de este equipo',
                      style: Obsidian.ui(
                        size: 12,
                        weight: FontWeight.w600,
                        color: Obsidian.textSoft,
                      ),
                    ),
                    const SizedBox(height: 8),
                    LayoutBuilder(
                      builder: (context, constraints) {
                        final stacked = constraints.maxWidth < 640;
                        final lanTile = _NetIdentityTile(
                          label: 'IP LAN local',
                          value: host?.lanIp ?? 'No detectada',
                          available: host?.lanIp != null && host!.lanIp!.isNotEmpty,
                          copied: _copiedField == 'lan',
                          onCopy: () => _copyField('lan', host?.lanIp, 'IP LAN local'),
                        );
                        final tsTile = _NetIdentityTile(
                          label: 'IP Tailscale',
                          value: host?.tailscaleIp ?? 'No detectada',
                          available: host?.tailscaleIp != null && host!.tailscaleIp!.isNotEmpty,
                          copied: _copiedField == 'ts',
                          onCopy: () => _copyField('ts', host?.tailscaleIp, 'IP Tailscale'),
                        );
                        final tlsTile = _NetIdentityTile(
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
                        );

                        if (stacked) {
                          return Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              lanTile,
                              const SizedBox(height: 8),
                              tsTile,
                              const SizedBox(height: 8),
                              tlsTile,
                            ],
                          );
                        }
                        return Row(
                          children: [
                            Expanded(child: lanTile),
                            const SizedBox(width: 8),
                            Expanded(child: tsTile),
                            const SizedBox(width: 8),
                            Expanded(child: tlsTile),
                          ],
                        );
                      },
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

  Widget _buildQuickGuideCard() {
    const tips = [
      (
        LucideIcons.wifi,
        'Promoción automática P2P',
        'Las sesiones por ID intentan conexión directa QUIC/STUN y pasan automáticamente a Relay E2E ante NAT estricto.',
      ),
      (
        LucideIcons.cpu,
        'Servicio SYSTEM bajo demanda',
        'El servicio Windows se enciende al abrir RandyDesk y se detiene al cerrar para mantener consumo mínimo.',
      ),
      (
        LucideIcons.lock,
        'Privacidad E2E real',
        'Video, audio, teclado y archivos viajan cifrados con X25519 y ChaCha20-Poly1305; el Relay nunca lee tus datos.',
      ),
      (
        LucideIcons.shield,
        'Control de accesos Senior',
        'Desde Roles y Accesos puedes emitir llaves Junior o Senior, revocarlas al instante y auditar su último uso.',
      ),
    ];

    return ObsidianSurface(
      padding: const EdgeInsets.all(18),
      radius: 14,
      shadows: Obsidian.shadowCard,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              const Icon(LucideIcons.bookOpen, size: 15.5, color: Obsidian.cobaltLight),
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
                      const SizedBox(width: 10),
                      Expanded(
                        child: _GuideTile(icon: tips[1].$1, title: tips[1].$2, body: tips[1].$3),
                      ),
                    ],
                  ),
                  const SizedBox(height: 10),
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Expanded(
                        child: _GuideTile(icon: tips[2].$1, title: tips[2].$2, body: tips[2].$3),
                      ),
                      const SizedBox(width: 10),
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

/// Decoración estándar Obsidian Pro 2.5 con foco Cobalt limpio para campos de Ajustes.
InputDecoration _settingsInputDecoration({
  required String hint,
  Widget? suffixIcon,
}) {
  return InputDecoration(
    hintText: hint,
    hintStyle: Obsidian.ui(size: 12.5, color: Obsidian.textDim),
    filled: true,
    fillColor: Obsidian.canvas,
    isDense: true,
    contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
    suffixIcon: suffixIcon,
    enabledBorder: OutlineInputBorder(
      borderRadius: BorderRadius.circular(8),
      borderSide: const BorderSide(color: Obsidian.borderStrong),
    ),
    focusedBorder: OutlineInputBorder(
      borderRadius: BorderRadius.circular(8),
      borderSide: const BorderSide(color: Obsidian.cobalt, width: 1.5),
    ),
    disabledBorder: OutlineInputBorder(
      borderRadius: BorderRadius.circular(8),
      borderSide: const BorderSide(color: Obsidian.border),
    ),
  );
}

class _SettingsIconTile extends StatelessWidget {
  const _SettingsIconTile({
    required this.icon,
    required this.accent,
    required this.iconColor,
  });

  final IconData icon;
  final Color accent;
  final Color iconColor;

  @override
  Widget build(BuildContext context) {
    return Container(
      width: 36,
      height: 36,
      decoration: BoxDecoration(
        color: Obsidian.a(accent, 0.14),
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: Obsidian.a(accent, 0.30)),
      ),
      child: Icon(icon, size: 16.5, color: iconColor),
    );
  }
}

class _SettingsCobaltButton extends StatelessWidget {
  const _SettingsCobaltButton({
    required this.icon,
    required this.label,
    required this.onPressed,
    this.height = 34,
  });

  final IconData icon;
  final String label;
  final VoidCallback? onPressed;
  final double height;

  @override
  Widget build(BuildContext context) {
    final enabled = onPressed != null;
    return DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(8),
        boxShadow: enabled
            ? const [
                BoxShadow(
                  color: Obsidian.cobaltGlow,
                  blurRadius: 12,
                  offset: Offset(0, 3),
                ),
              ]
            : const [],
      ),
      child: ElevatedButton.icon(
        onPressed: onPressed,
        style: ElevatedButton.styleFrom(
          backgroundColor: Obsidian.cobalt,
          foregroundColor: Obsidian.textStrong,
          disabledBackgroundColor: Obsidian.a(Obsidian.cobalt, 0.32),
          disabledForegroundColor: Obsidian.a(Obsidian.textStrong, 0.55),
          elevation: 0,
          minimumSize: Size(0, height),
          padding: const EdgeInsets.symmetric(horizontal: 13),
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(8),
            side: BorderSide(
              color: enabled ? Obsidian.surfaceRim : const Color(0x00000000),
            ),
          ),
        ),
        icon: Icon(icon, size: 14),
        label: Text(
          label,
          style: Obsidian.ui(
            size: 12,
            weight: FontWeight.w600,
            color: enabled ? Obsidian.textStrong : Obsidian.a(Obsidian.textStrong, 0.65),
          ),
        ),
      ),
    );
  }
}

class _StatusBadge extends StatelessWidget {
  const _StatusBadge({
    required this.label,
    required this.accent,
    required this.fg,
    this.neutral = false,
    this.showDot = false,
    this.animateDot = false,
  });

  final String label;
  final Color accent;
  final Color fg;
  final bool neutral;
  final bool showDot;
  final bool animateDot;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 3),
      decoration: BoxDecoration(
        color: neutral ? Obsidian.elevated : Obsidian.a(accent, 0.14),
        borderRadius: BorderRadius.circular(999),
        border: Border.all(
          color: neutral ? Obsidian.borderStrong : Obsidian.a(accent, 0.30),
        ),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (showDot) ...[
            ObsidianPulseDot(color: accent, size: 6.5, animate: animateDot),
            const SizedBox(width: 6),
          ],
          Text(
            label,
            style: Obsidian.ui(size: 10.5, weight: FontWeight.w600, color: fg),
          ),
        ],
      ),
    );
  }
}

class _MiniFeatureTag extends StatelessWidget {
  const _MiniFeatureTag({
    required this.label,
    required this.accent,
    required this.fg,
    this.icon,
  });

  final String label;
  final Color accent;
  final Color fg;
  final IconData? icon;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 7.5, vertical: 3),
      decoration: BoxDecoration(
        color: Obsidian.a(accent, 0.10),
        borderRadius: BorderRadius.circular(6),
        border: Border.all(color: Obsidian.a(accent, 0.25)),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (icon != null) ...[
            Icon(icon, size: 11, color: fg),
            const SizedBox(width: 4),
          ],
          Text(label, style: Obsidian.ui(size: 10.5, weight: FontWeight.w600, color: fg)),
        ],
      ),
    );
  }
}

class _InlineFeedbackBanner extends StatelessWidget {
  const _InlineFeedbackBanner({required this.message});

  final String message;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 8),
      decoration: BoxDecoration(
        color: Obsidian.a(Obsidian.emerald, 0.10),
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: Obsidian.a(Obsidian.emerald, 0.28)),
      ),
      child: Row(
        children: [
          const Icon(LucideIcons.check, size: 14, color: Obsidian.emeraldLight),
          const SizedBox(width: 8),
          Expanded(
            child: Text(
              message,
              style: Obsidian.ui(size: 12, color: Obsidian.emeraldLight),
            ),
          ),
        ],
      ),
    );
  }
}

class _CompactUsageMeter extends StatelessWidget {
  const _CompactUsageMeter({
    required this.label,
    required this.used,
    required this.limit,
    required this.remaining,
  });

  final String label;
  final int used;
  final int limit;
  final int remaining;

  @override
  Widget build(BuildContext context) {
    final double fraction = limit <= 0 ? 0.0 : (used / limit).clamp(0.0, 1.0);
    final double pct = fraction * 100.0;
    final String pctLabel =
        pct <= 0 ? '0%' : (pct < 10 ? '${pct.toStringAsFixed(1)}%' : '${pct.round()}%');
    final Color toneText = fraction >= 0.90
        ? Obsidian.dangerLight
        : (fraction >= 0.70 ? Obsidian.amberLight : Obsidian.emeraldLight);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: [
            Text(label, style: Obsidian.ui(size: 11.5, weight: FontWeight.w500, color: Obsidian.textSoft)),
            Text(
              pctLabel,
              style: Obsidian.mono(size: 11.5, weight: FontWeight.w700, color: toneText),
            ),
          ],
        ),
        const SizedBox(height: 6),
        ObsidianUsageBar(fraction: fraction, height: 5),
        const SizedBox(height: 5),
        Row(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: [
            Text(
              '${formatNumber(used)} / ${formatNumber(limit)}',
              style: Obsidian.mono(size: 10.5, color: Obsidian.textMuted),
            ),
            Text(
              'Quedan ${formatNumber(remaining)}',
              style: Obsidian.mono(size: 10.5, weight: FontWeight.w600, color: toneText),
            ),
          ],
        ),
      ],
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
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 9),
      decoration: BoxDecoration(
        color: Obsidian.canvas,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(
          color: copied ? Obsidian.a(Obsidian.emerald, 0.45) : Obsidian.border,
        ),
      ),
      child: Row(
        children: [
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(label, style: Obsidian.ui(size: 11, color: Obsidian.textDim)),
                const SizedBox(height: 3),
                SelectableText(
                  value,
                  maxLines: 1,
                  style: Obsidian.mono(size: 12, color: Obsidian.textStrong),
                ),
              ],
            ),
          ),
          if (available) ...[
            const SizedBox(width: 8),
            Tooltip(
              message: copied ? 'Copiado' : 'Copiar $label',
              child: MouseRegion(
                cursor: SystemMouseCursors.click,
                child: GestureDetector(
                  onTap: onCopy,
                  child: AnimatedContainer(
                    duration: const Duration(milliseconds: 140),
                    padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 6),
                    decoration: BoxDecoration(
                      color: copied ? Obsidian.a(Obsidian.emerald, 0.16) : Obsidian.elevated,
                      borderRadius: BorderRadius.circular(6),
                      border: Border.all(
                        color: copied ? Obsidian.a(Obsidian.emerald, 0.35) : Obsidian.borderSoft,
                      ),
                    ),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Icon(
                          copied ? LucideIcons.check : LucideIcons.copy,
                          size: 12.5,
                          color: copied ? Obsidian.emeraldLight : Obsidian.textSoft,
                        ),
                        if (copied) ...[
                          const SizedBox(width: 4),
                          Text(
                            'Copiado',
                            style: Obsidian.ui(
                              size: 10.5,
                              weight: FontWeight.w600,
                              color: Obsidian.emeraldLight,
                            ),
                          ),
                        ],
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
}

class _GuideTile extends StatelessWidget {
  const _GuideTile({required this.icon, required this.title, required this.body});
  final IconData icon;
  final String title;
  final String body;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(13),
      decoration: BoxDecoration(
        color: Obsidian.canvas,
        borderRadius: BorderRadius.circular(10),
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
                  style: Obsidian.ui(size: 12.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                ),
              ),
            ],
          ),
          const SizedBox(height: 5),
          Text(body, style: Obsidian.ui(size: 11.5, height: 1.4, color: Obsidian.textMuted)),
        ],
      ),
    );
  }
}
