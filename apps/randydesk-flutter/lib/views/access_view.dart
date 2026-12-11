import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../ffi/randydesk_bridge.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import '../widgets/host_modals.dart';
import '../widgets/obsidian_primitives.dart';

enum _AuthTab { credentials, key }

/// Vista de Roles y Accesos: autenticación, consumo Cloudflare, usuarios Senior y políticas.
class AccessView extends StatefulWidget {
  const AccessView({
    super.key,
    required this.bridge,
    required this.identity,
    required this.minimizeToTray,
    required this.onIdentityChange,
    required this.onRefreshIdentity,
    required this.onToggleMinimizeToTray,
    required this.onHideToTray,
    required this.onToast,
  });

  final RandyDeskBridge bridge;
  final AccessIdentityDto? identity;
  final bool minimizeToTray;
  final ValueChanged<AccessIdentityDto> onIdentityChange;
  final Future<AccessIdentityDto?> Function() onRefreshIdentity;
  final Future<void> Function(bool enabled) onToggleMinimizeToTray;
  final VoidCallback onHideToTray;
  final ToastCallback onToast;

  @override
  State<AccessView> createState() => _AccessViewState();
}

class _AccessViewState extends State<AccessView> {
  _AuthTab _authTab = _AuthTab.credentials;
  bool _refreshingIdentity = false;
  final TextEditingController _userCtrl = TextEditingController();
  final TextEditingController _passCtrl = TextEditingController();
  bool _showPass = false;

  final TextEditingController _keyCtrl = TextEditingController();
  bool _showKey = false;
  bool _validating = false;

  // Panel Senior
  List<ManagedUser> _users = [];
  AccessPolicy _policy = const AccessPolicy();
  ServerUsageDto? _serverUsage;
  bool _loadingUsage = false;
  String? _usageError;
  bool _loadingAdmin = false;
  bool _savingPolicy = false;
  bool _savingTray = false;

  // Creación de claves
  final TextEditingController _newLabelCtrl = TextEditingController();
  final TextEditingController _newCustomKeyCtrl = TextEditingController();
  String _newRole = 'junior';
  bool _creating = false;
  ({String label, String role, String accessKey})? _createdBanner;
  bool _copiedCreated = false;

  String? _confirmDeleteId;
  String? _busyUserId;

  @override
  void initState() {
    super.initState();
    _syncPolicyFromIdentity();
    if (widget.identity?.isSenior ?? false) {
      _loadAdminData();
    }
  }

  @override
  void didUpdateWidget(covariant AccessView oldWidget) {
    super.didUpdateWidget(oldWidget);
    final wasSenior = oldWidget.identity?.isSenior ?? false;
    final isSenior = widget.identity?.isSenior ?? false;
    if (isSenior && !wasSenior) {
      _loadAdminData();
    } else if (!isSenior && wasSenior) {
      setState(() {
        _users = [];
        _serverUsage = null;
        _usageError = null;
      });
    }
    _syncPolicyFromIdentity();
  }

  void _syncPolicyFromIdentity() {
    final id = widget.identity;
    if (id != null && !id.isSenior) {
      _policy = AccessPolicy(
        requireClientAuth: id.requireClientAuth,
        requireHostAuth: id.requireHostAuth,
      );
    }
  }

  @override
  void dispose() {
    _userCtrl.dispose();
    _passCtrl.dispose();
    _keyCtrl.dispose();
    _newLabelCtrl.dispose();
    _newCustomKeyCtrl.dispose();
    super.dispose();
  }

  Future<void> _loadAdminData() async {
    if (!(widget.identity?.isSenior ?? false)) return;
    setState(() {
      _loadingAdmin = true;
      _loadingUsage = true;
    });

    final usageFut = widget.bridge.adminGetServerUsage().then((usage) {
      if (!mounted) return;
      setState(() {
        _serverUsage = usage;
        _usageError = null;
      });
    }).catchError((Object err) {
      if (!mounted) return;
      setState(() => _usageError = err.toString());
    }).whenComplete(() {
      if (mounted) setState(() => _loadingUsage = false);
    });

    try {
      final res = await widget.bridge.adminListUsers();
      if (!mounted) return;
      setState(() {
        _users = res.users;
        _policy = res.policy;
      });
    } catch (err) {
      widget.onToast(ToastKind.error, 'No se pudo cargar el panel Senior: $err');
    } finally {
      if (mounted) setState(() => _loadingAdmin = false);
    }

    await usageFut;
  }

  Future<void> _refreshUsageOnly() async {
    if (!(widget.identity?.isSenior ?? false) || _loadingUsage) return;
    setState(() => _loadingUsage = true);
    try {
      final usage = await widget.bridge.adminGetServerUsage();
      if (!mounted) return;
      setState(() {
        _serverUsage = usage;
        _usageError = null;
      });
    } catch (err) {
      if (!mounted) return;
      setState(() => _usageError = err.toString());
    } finally {
      if (mounted) setState(() => _loadingUsage = false);
    }
  }

  Future<void> _loginCredentials() async {
    final user = _userCtrl.text.trim();
    final pass = _passCtrl.text.trim();
    if (user.isEmpty || pass.isEmpty) {
      widget.onToast(ToastKind.warning, 'Ingresa tu usuario y contraseña para iniciar sesión.');
      return;
    }
    setState(() => _validating = true);
    try {
      final next = await widget.bridge.loginAccessCredentials(user, pass);
      widget.onIdentityChange(next);
      if (next.authenticated && !next.revoked) {
        _userCtrl.clear();
        _passCtrl.clear();
        final r = _roleDisplayName(next.role);
        final lbl = (next.label?.isNotEmpty ?? false) ? ' (${next.label})' : '';
        widget.onToast(ToastKind.success, 'Sesión iniciada como $r$lbl.');
      } else if (next.revoked) {
        widget.onToast(ToastKind.error, 'Esta cuenta está revocada por un administrador Senior.');
      } else {
        widget.onToast(ToastKind.warning, 'Usuario o contraseña incorrectos.');
      }
    } catch (err) {
      widget.onToast(ToastKind.error, 'Error al iniciar sesión: $err');
    } finally {
      if (mounted) setState(() => _validating = false);
    }
  }

  Future<void> _saveKey() async {
    final key = _keyCtrl.text.trim();
    if (key.isEmpty) {
      widget.onToast(ToastKind.warning, 'Ingresa una clave de acceso antes de validar.');
      return;
    }
    setState(() => _validating = true);
    try {
      final next = await widget.bridge.saveAccessKey(key);
      widget.onIdentityChange(next);
      _keyCtrl.clear();
      if (next.authenticated && !next.revoked) {
        final r = _roleDisplayName(next.role);
        final lbl = (next.label?.isNotEmpty ?? false) ? ' (${next.label})' : '';
        widget.onToast(ToastKind.success, 'Clave validada como $r$lbl.');
      } else if (next.revoked) {
        widget.onToast(ToastKind.error, 'La clave ingresada está revocada.');
      } else {
        widget.onToast(ToastKind.warning, 'La clave no fue reconocida por el servidor de accesos.');
      }
    } catch (err) {
      widget.onToast(ToastKind.error, 'Error al validar clave: $err');
    } finally {
      if (mounted) setState(() => _validating = false);
    }
  }

  Future<void> _clearKey() async {
    setState(() => _validating = true);
    try {
      final next = await widget.bridge.clearAccessKey();
      widget.onIdentityChange(next);
      setState(() => _createdBanner = null);
      widget.onToast(ToastKind.info, 'Sesión cerrada en este equipo.');
    } catch (err) {
      widget.onToast(ToastKind.error, err.toString());
    } finally {
      if (mounted) setState(() => _validating = false);
    }
  }

  Future<void> _manualRefreshIdentity() async {
    if (_refreshingIdentity) return;
    setState(() => _refreshingIdentity = true);
    try {
      final next = await widget.onRefreshIdentity();
      if (next == null) {
        widget.onToast(ToastKind.warning, 'No se pudo consultar el estado actual en el servidor Relay.');
      } else if (next.revoked) {
        widget.onToast(ToastKind.warning, 'Tu cuenta sigue revocada temporalmente por un Senior.');
      } else if (next.authenticated) {
        final roleLabel = _roleDisplayName(next.role);
        widget.onToast(ToastKind.success, 'Estado actualizado: acceso $roleLabel activo.');
      } else {
        widget.onToast(ToastKind.info, 'Estado actualizado: sin sesión activa.');
      }
    } finally {
      if (mounted) setState(() => _refreshingIdentity = false);
    }
  }

  Future<void> _createUser() async {
    final label = _newLabelCtrl.text.trim();
    if (label.isEmpty) {
      widget.onToast(ToastKind.warning, 'Escribe un nombre o etiqueta para la nueva clave.');
      return;
    }
    setState(() => _creating = true);
    try {
      final res = await widget.bridge.adminCreateUser(
        label: label,
        role: _newRole,
        customKey: _newCustomKeyCtrl.text.trim(),
      );
      if (!mounted) return;
      final pinned = _users.where((u) => u.protected).toList();
      final rest = _users.where((u) => !u.protected).toList();
      setState(() {
        _users = [...pinned, res.user, ...rest];
        _createdBanner = (
          label: res.user.label,
          role: res.user.role,
          accessKey: res.accessKey,
        );
        _copiedCreated = false;
      });
      _newLabelCtrl.clear();
      _newCustomKeyCtrl.clear();
      widget.onToast(ToastKind.success, 'Clave creada para "${res.user.label}".');
    } catch (err) {
      widget.onToast(ToastKind.error, 'Error al crear usuario: $err');
    } finally {
      if (mounted) setState(() => _creating = false);
    }
  }

  Future<void> _copyCreatedKey() async {
    final b = _createdBanner;
    if (b == null) return;
    await widget.bridge.copyText(b.accessKey);
    if (!mounted) return;
    setState(() => _copiedCreated = true);
    widget.onToast(ToastKind.success, 'Clave copiada al portapapeles.');
    Future<void>.delayed(const Duration(seconds: 2), () {
      if (mounted) setState(() => _copiedCreated = false);
    });
  }

  Future<void> _toggleUserActive(ManagedUser user) async {
    setState(() => _busyUserId = user.id);
    try {
      final updated = await widget.bridge.adminPatchUser(id: user.id, active: !user.active);
      if (!mounted) return;
      setState(() {
        _users = _users.map((u) => u.id == user.id ? updated : u).toList();
      });
      widget.onToast(
        updated.active ? ToastKind.success : ToastKind.warning,
        updated.active
            ? 'Acceso reactivado para ${updated.label} (con su misma sesión y clave).'
            : 'Acceso revocado temporalmente para ${updated.label}.',
      );
    } catch (err) {
      widget.onToast(ToastKind.error, err.toString());
    } finally {
      if (mounted) setState(() => _busyUserId = null);
    }
  }

  Future<void> _switchUserRole(ManagedUser user) async {
    final nextRole = user.role == 'senior' ? 'junior' : 'senior';
    setState(() => _busyUserId = user.id);
    try {
      final updated = await widget.bridge.adminPatchUser(id: user.id, role: nextRole);
      if (!mounted) return;
      setState(() {
        _users = _users.map((u) => u.id == user.id ? updated : u).toList();
      });
      widget.onToast(
        ToastKind.success,
        '${updated.label} ahora tiene rol ${_roleDisplayName(nextRole)}.',
      );
    } catch (err) {
      widget.onToast(ToastKind.error, err.toString());
    } finally {
      if (mounted) setState(() => _busyUserId = null);
    }
  }

  Future<void> _deleteUser(ManagedUser user) async {
    setState(() => _busyUserId = user.id);
    try {
      await widget.bridge.adminDeleteUser(user.id);
      if (!mounted) return;
      setState(() {
        _users = _users.where((u) => u.id != user.id).toList();
        _confirmDeleteId = null;
      });
      widget.onToast(ToastKind.info, 'Usuario "${user.label}" eliminado permanentemente.');
    } catch (err) {
      widget.onToast(ToastKind.error, err.toString());
    } finally {
      if (mounted) setState(() => _busyUserId = null);
    }
  }

  Future<void> _updatePolicy({bool? requireClient, bool? requireHost}) async {
    final next = _policy.copyWith(
      requireClientAuth: requireClient,
      requireHostAuth: requireHost,
    );
    setState(() => _savingPolicy = true);
    try {
      final saved = await widget.bridge.adminUpdatePolicy(
        requireClientAuth: next.requireClientAuth,
        requireHostAuth: next.requireHostAuth,
      );
      if (!mounted) return;
      setState(() => _policy = saved);
      final id = widget.identity;
      if (id != null) {
        widget.onIdentityChange(AccessIdentityDto(
          authenticated: id.authenticated,
          revoked: id.revoked,
          role: id.role,
          label: id.label,
          canControl: id.canControl,
          isSenior: id.isSenior,
          requireClientAuth: saved.requireClientAuth,
          requireHostAuth: saved.requireHostAuth,
          hasSavedKey: id.hasSavedKey,
        ));
      }
      widget.onToast(ToastKind.success, 'Política global de acceso actualizada.');
    } catch (err) {
      widget.onToast(ToastKind.error, 'Error al actualizar política: $err');
    } finally {
      if (mounted) setState(() => _savingPolicy = false);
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

  @override
  Widget build(BuildContext context) {
    final id = widget.identity;
    final isSenior = id?.isSenior ?? false;

    return SingleChildScrollView(
      padding: const EdgeInsets.symmetric(horizontal: 28, vertical: 24),
      child: Align(
        alignment: Alignment.topCenter,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 980),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              // Cabecera compacta
              Row(
                crossAxisAlignment: CrossAxisAlignment.center,
                children: [
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          'Roles y Accesos',
                          style: Obsidian.ui(
                            size: 20,
                            weight: FontWeight.w600,
                            color: Obsidian.textStrong,
                            letterSpacing: -0.3,
                          ),
                        ),
                        const SizedBox(height: 3),
                        Text(
                          'Control centralizado de llaves Senior y Junior respaldado por Cloudflare.',
                          style: Obsidian.ui(size: 12.5, color: Obsidian.textMuted),
                        ),
                      ],
                    ),
                  ),
                  if (isSenior) ...[
                    const SizedBox(width: 12),
                    _SecondaryActionButton(
                      icon: LucideIcons.refreshCw,
                      label: (_loadingAdmin || _loadingUsage) ? 'Actualizando...' : 'Actualizar panel',
                      busy: _loadingAdmin || _loadingUsage,
                      onPressed: (_loadingAdmin || _loadingUsage) ? null : _loadAdminData,
                    ),
                  ],
                ],
              ),
              const SizedBox(height: 18),

              // Identidad y acceso
              _buildIdentityCard(id),
              const SizedBox(height: 16),

              if (isSenior) ...[
                _buildUsageCard(),
                const SizedBox(height: 16),
                _buildCreateUserCard(),
                const SizedBox(height: 16),
                _buildUsersListCard(),
                const SizedBox(height: 16),
                _buildPolicyCard(),
                const SizedBox(height: 16),
                _buildTrayQuickCard(),
              ] else
                _buildRestrictedBanner(),
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildIdentityCard(AccessIdentityDto? id) {
    final isSenior = id?.isSenior ?? false;
    final authOk = (id?.authenticated ?? false) && !(id?.revoked ?? false);
    final revoked = id?.revoked ?? false;

    final Color badgeColor = isSenior
        ? Obsidian.cobalt
        : (authOk ? Obsidian.emerald : (revoked ? Obsidian.danger : Obsidian.textMuted));
    final Color badgeTextColor = isSenior
        ? Obsidian.cobaltLight
        : (authOk ? Obsidian.emeraldLight : (revoked ? Obsidian.dangerLight : Obsidian.textMuted));
    final IconData badgeIcon = isSenior
        ? LucideIcons.shieldCheck
        : ((id?.authenticated ?? false) ? LucideIcons.shield : LucideIcons.keyRound);
    final String statusBadgeText = revoked
        ? 'Cuenta revocada'
        : (id?.role == 'senior'
            ? 'Senior'
            : (id?.role == 'junior' ? 'Junior' : 'Sin sesión'));

    final String subtitle = authOk
        ? 'Sesión autenticada como "${id?.label ?? 'Operador'}". ${isSenior ? 'Tienes control total de usuarios, cuotas y políticas globales.' : 'Puedes controlar equipos autorizados según las políticas activas.'}'
        : (revoked
            ? 'Esta cuenta fue revocada temporalmente por un Senior. Cuando la reactive, tu acceso volverá automáticamente sin crear otra clave.'
            : 'Inicia sesión con tu usuario y contraseña o usa tu clave de acceso para activar permisos Senior o Junior.');

    final canSubmitCredentials =
        !_validating && _userCtrl.text.trim().isNotEmpty && _passCtrl.text.trim().isNotEmpty;
    final canSubmitKey = !_validating && _keyCtrl.text.trim().isNotEmpty;

    return ObsidianSurface(
      padding: const EdgeInsets.all(20),
      radius: 14,
      shadows: Obsidian.shadowCard,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              _HeaderIconTile(
                icon: badgeIcon,
                accent: (isSenior || authOk || revoked) ? badgeColor : null,
                iconColor: badgeTextColor,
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
                          'Acceso a RandyDesk',
                          style: Obsidian.ui(
                            size: 14.5,
                            weight: FontWeight.w600,
                            color: Obsidian.textStrong,
                          ),
                        ),
                        _StatusPill(
                          label: statusBadgeText,
                          accent: badgeColor,
                          fg: badgeTextColor,
                          neutral: !(isSenior || authOk || revoked),
                          showDot: isSenior || authOk || revoked,
                          animateDot: authOk,
                        ),
                      ],
                    ),
                    const SizedBox(height: 4),
                    Text(
                      subtitle,
                      style: Obsidian.ui(size: 12, height: 1.4, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 12),
              Wrap(
                spacing: 8,
                runSpacing: 8,
                children: [
                  Tooltip(
                    message: 'Comprobar estado de permisos ahora',
                    child: _SecondaryActionButton(
                      icon: LucideIcons.refreshCw,
                      label: _refreshingIdentity ? 'Comprobando...' : 'Actualizar',
                      busy: _refreshingIdentity,
                      onPressed: (_refreshingIdentity || _validating) ? null : _manualRefreshIdentity,
                    ),
                  ),
                  if (id?.hasSavedKey ?? false)
                    _SecondaryActionButton(
                      icon: LucideIcons.logOut,
                      label: 'Cerrar sesión',
                      onPressed: _validating ? null : _clearKey,
                    ),
                ],
              ),
            ],
          ),
          const SizedBox(height: 16),
          Container(height: 1, color: Obsidian.border),
          const SizedBox(height: 16),

          // Selector segmentado pulido: Usuario y contraseña / Clave de acceso
          Align(
            alignment: Alignment.centerLeft,
            child: Container(
              padding: const EdgeInsets.all(3),
              decoration: BoxDecoration(
                color: Obsidian.canvas,
                borderRadius: BorderRadius.circular(10),
                border: Border.all(color: Obsidian.border),
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  _ModeTabButton(
                    icon: LucideIcons.user,
                    label: 'Usuario y contraseña',
                    active: _authTab == _AuthTab.credentials,
                    onTap: () => setState(() => _authTab = _AuthTab.credentials),
                  ),
                  const SizedBox(width: 2),
                  _ModeTabButton(
                    icon: LucideIcons.keyRound,
                    label: 'Clave de acceso',
                    active: _authTab == _AuthTab.key,
                    onTap: () => setState(() => _authTab = _AuthTab.key),
                  ),
                ],
              ),
            ),
          ),
          const SizedBox(height: 14),

          if (_authTab == _AuthTab.credentials)
            LayoutBuilder(
              builder: (context, constraints) {
                final stacked = constraints.maxWidth < 620;
                final userField = TextField(
                  controller: _userCtrl,
                  style: Obsidian.ui(size: 13, color: Obsidian.textStrong),
                  decoration: _proInputDecoration(
                    hint: 'Usuario (ej. administrador o nombre de Junior)',
                    prefixIcon: const Icon(LucideIcons.user, size: 15, color: Obsidian.textDim),
                  ),
                  onChanged: (_) => setState(() {}),
                  onSubmitted: (_) => _loginCredentials(),
                );
                final passField = TextField(
                  controller: _passCtrl,
                  obscureText: !_showPass,
                  style: Obsidian.ui(size: 13, color: Obsidian.textStrong),
                  decoration: _proInputDecoration(
                    hint: 'Contraseña',
                    prefixIcon: const Icon(LucideIcons.lock, size: 15, color: Obsidian.textDim),
                    suffixIcon: IconButton(
                      onPressed: () => setState(() => _showPass = !_showPass),
                      icon: Icon(
                        _showPass ? LucideIcons.eyeOff : LucideIcons.eye,
                        size: 15,
                        color: Obsidian.textDim,
                      ),
                    ),
                  ),
                  onChanged: (_) => setState(() {}),
                  onSubmitted: (_) => _loginCredentials(),
                );
                final actionBtn = _PrimaryCobaltButton(
                  label: _validating ? 'Iniciando...' : 'Iniciar sesión',
                  icon: LucideIcons.logIn,
                  minWidth: 136,
                  onPressed: canSubmitCredentials ? _loginCredentials : null,
                );

                if (stacked) {
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      userField,
                      const SizedBox(height: 10),
                      passField,
                      const SizedBox(height: 10),
                      Align(alignment: Alignment.centerRight, child: actionBtn),
                    ],
                  );
                }
                return Row(
                  children: [
                    Expanded(flex: 5, child: userField),
                    const SizedBox(width: 10),
                    Expanded(flex: 5, child: passField),
                    const SizedBox(width: 10),
                    actionBtn,
                  ],
                );
              },
            )
          else
            Row(
              children: [
                Expanded(
                  child: TextField(
                    controller: _keyCtrl,
                    obscureText: !_showKey,
                    style: Obsidian.mono(size: 13, color: Obsidian.textStrong),
                    decoration: _proInputDecoration(
                      hint: 'Pega aquí tu clave de acceso RandyDesk...',
                      prefixIcon: const Icon(LucideIcons.keyRound, size: 15, color: Obsidian.textDim),
                      suffixIcon: IconButton(
                        onPressed: () => setState(() => _showKey = !_showKey),
                        icon: Icon(
                          _showKey ? LucideIcons.eyeOff : LucideIcons.eye,
                          size: 15,
                          color: Obsidian.textDim,
                        ),
                      ),
                    ),
                    onChanged: (_) => setState(() {}),
                    onSubmitted: (_) => _saveKey(),
                  ),
                ),
                const SizedBox(width: 10),
                _PrimaryCobaltButton(
                  label: _validating ? 'Validando...' : 'Guardar y validar',
                  icon: LucideIcons.shieldCheck,
                  minWidth: 156,
                  onPressed: canSubmitKey ? _saveKey : null,
                ),
              ],
            ),
        ],
      ),
    );
  }

  Widget _buildUsageCard() {
    final u = _serverUsage;
    final double workerFrac = (u == null || u.workerRequestsLimit <= 0)
        ? 0.0
        : (u.workerRequestsUsed / u.workerRequestsLimit).clamp(0.0, 1.0);
    final double doFrac = (u == null || u.doRequestsLimit <= 0)
        ? 0.0
        : (u.doRequestsUsed / u.doRequestsLimit).clamp(0.0, 1.0);
    final double maxFrac = workerFrac > doFrac ? workerFrac : doFrac;
    final (String healthLabel, Color healthAccent, Color healthFg) = _healthForFraction(maxFrac);

    return ObsidianSurface(
      padding: const EdgeInsets.all(20),
      radius: 14,
      shadows: Obsidian.shadowCard,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            crossAxisAlignment: CrossAxisAlignment.center,
            children: [
              _HeaderIconTile(
                icon: LucideIcons.activity,
                accent: Obsidian.cobalt,
                iconColor: Obsidian.cobaltLight,
                size: 36,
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
                          'Consumo del servidor Cloudflare',
                          style: Obsidian.ui(
                            size: 14.5,
                            weight: FontWeight.w600,
                            color: Obsidian.textStrong,
                          ),
                        ),
                        if (u != null)
                          _StatusPill(
                            label: healthLabel,
                            accent: healthAccent,
                            fg: healthFg,
                            showDot: true,
                            animateDot: true,
                          ),
                      ],
                    ),
                    const SizedBox(height: 2),
                    Text(
                      'Cuota diaria gratuita de Workers y Durable Objects en horario UTC.',
                      style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 10),
              Wrap(
                spacing: 8,
                runSpacing: 6,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  if (u != null)
                    Container(
                      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
                      decoration: BoxDecoration(
                        color: Obsidian.canvas,
                        borderRadius: BorderRadius.circular(8),
                        border: Border.all(color: Obsidian.border),
                      ),
                      child: Text(
                        '${u.dayUtc} · ${u.activeUsers} activos',
                        style: Obsidian.mono(size: 11, color: Obsidian.textSoft),
                      ),
                    ),
                  _SecondaryActionButton(
                    icon: LucideIcons.refreshCw,
                    label: _loadingUsage ? 'Consultando...' : 'Actualizar',
                    busy: _loadingUsage,
                    onPressed: _loadingUsage ? null : _refreshUsageOnly,
                  ),
                ],
              ),
            ],
          ),
          const SizedBox(height: 16),

          if (u != null) ...[
            LayoutBuilder(
              builder: (context, constraints) {
                final stacked = constraints.maxWidth < 600;
                final workersTile = _QuotaBarTile(
                  title: 'Peticiones Workers',
                  used: u.workerRequestsUsed,
                  limit: u.workerRequestsLimit,
                  remaining: u.workerRequestsRemaining,
                );
                final doTile = _QuotaBarTile(
                  title: 'Durable Objects',
                  used: u.doRequestsUsed,
                  limit: u.doRequestsLimit,
                  remaining: u.doRequestsRemaining,
                );
                if (stacked) {
                  return Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      workersTile,
                      const SizedBox(height: 12),
                      doTile,
                    ],
                  );
                }
                return Row(
                  children: [
                    Expanded(child: workersTile),
                    const SizedBox(width: 14),
                    Expanded(child: doTile),
                  ],
                );
              },
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: [
                _MetricChip(
                  icon: LucideIcons.radio,
                  iconColor: Obsidian.cobaltLight,
                  label: 'Sesiones Relay hoy',
                  value: formatNumber(u.sessionsToday),
                ),
                _MetricChip(
                  icon: LucideIcons.hardDrive,
                  iconColor: Obsidian.emeraldLight,
                  label: 'Tráfico Relay hoy',
                  value: formatBytes(u.relayBytesToday),
                  trailingBadge: u.bandwidthUnlimited ? 'Ilimitado (\$0/GB)' : null,
                ),
                _MetricChip(
                  icon: LucideIcons.clock,
                  iconColor: Obsidian.amberLight,
                  label: 'Reinicio UTC',
                  value: _formatResetCountdown(u.resetsInSecs),
                ),
              ],
            ),
          ] else if (_loadingUsage)
            Container(
              padding: const EdgeInsets.all(14),
              decoration: BoxDecoration(
                color: Obsidian.canvas,
                borderRadius: BorderRadius.circular(10),
                border: Border.all(color: Obsidian.border),
              ),
              child: Row(
                children: [
                  const ObsidianPulseDot(color: Obsidian.cobaltLight, size: 7, animate: true),
                  const SizedBox(width: 10),
                  Text(
                    'Consultando métricas de consumo en Cloudflare...',
                    style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
                  ),
                ],
              ),
            )
          else
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
              decoration: BoxDecoration(
                color: Obsidian.canvas,
                borderRadius: BorderRadius.circular(10),
                border: Border.all(color: Obsidian.border),
              ),
              child: Row(
                mainAxisAlignment: MainAxisAlignment.spaceBetween,
                children: [
                  Expanded(
                    child: Text(
                      _usageError != null
                          ? 'No se pudieron obtener las métricas de consumo ($_usageError).'
                          : 'Métricas de consumo no disponibles en este momento.',
                      style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
                    ),
                  ),
                  const SizedBox(width: 10),
                  _SecondaryActionButton(
                    icon: LucideIcons.rotateCcw,
                    label: 'Reintentar',
                    onPressed: _refreshUsageOnly,
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }

  Widget _buildCreateUserCard() {
    final canCreate = !_creating && _newLabelCtrl.text.trim().isNotEmpty;

    return ObsidianSurface(
      padding: const EdgeInsets.all(20),
      radius: 14,
      shadows: Obsidian.shadowCard,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              _HeaderIconTile(
                icon: LucideIcons.userPlus,
                accent: Obsidian.cobalt,
                iconColor: Obsidian.cobaltLight,
                size: 36,
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Emitir nueva clave de acceso',
                      style: Obsidian.ui(
                        size: 14.5,
                        weight: FontWeight.w600,
                        color: Obsidian.textStrong,
                      ),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      'Crea credenciales individuales para operadores Junior o Senior. Podrán entrar con usuario y contraseña o con su clave.',
                      style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ),
            ],
          ),
          const SizedBox(height: 16),
          LayoutBuilder(
            builder: (context, constraints) {
              final stacked = constraints.maxWidth < 700;
              final nameField = TextField(
                controller: _newLabelCtrl,
                style: Obsidian.ui(size: 13, color: Obsidian.textStrong),
                decoration: _proInputDecoration(
                  hint: 'Nombre de usuario (ej. Soporte Técnico 2)',
                ),
                onChanged: (_) => setState(() {}),
                onSubmitted: (_) => _createUser(),
              );
              final customKeyField = TextField(
                controller: _newCustomKeyCtrl,
                style: Obsidian.mono(size: 12.5, color: Obsidian.textStrong),
                decoration: _proInputDecoration(
                  hint: 'Clave personalizada (opcional)',
                ),
                onSubmitted: (_) => _createUser(),
              );
              final rolePicker = Container(
                height: 40,
                padding: const EdgeInsets.symmetric(horizontal: 10),
                decoration: BoxDecoration(
                  color: Obsidian.canvas,
                  borderRadius: BorderRadius.circular(8),
                  border: Border.all(color: Obsidian.borderStrong),
                ),
                child: DropdownButtonHideUnderline(
                  child: DropdownButton<String>(
                    value: _newRole,
                    dropdownColor: Obsidian.elevated,
                    icon: const Icon(LucideIcons.chevronDown, size: 14, color: Obsidian.textMuted),
                    style: Obsidian.ui(size: 12.5, weight: FontWeight.w500, color: Obsidian.textStrong),
                    items: const [
                      DropdownMenuItem(value: 'junior', child: Text('Rol Junior')),
                      DropdownMenuItem(value: 'senior', child: Text('Rol Senior')),
                    ],
                    onChanged: (v) {
                      if (v != null) setState(() => _newRole = v);
                    },
                  ),
                ),
              );
              final createBtn = _PrimaryCobaltButton(
                label: _creating ? 'Creando...' : 'Crear clave',
                icon: LucideIcons.plus,
                minWidth: 130,
                onPressed: canCreate ? _createUser : null,
              );

              if (stacked) {
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    nameField,
                    const SizedBox(height: 10),
                    customKeyField,
                    const SizedBox(height: 10),
                    Row(
                      mainAxisAlignment: MainAxisAlignment.spaceBetween,
                      children: [
                        rolePicker,
                        createBtn,
                      ],
                    ),
                  ],
                );
              }
              return Row(
                children: [
                  Expanded(flex: 4, child: nameField),
                  const SizedBox(width: 10),
                  Expanded(flex: 4, child: customKeyField),
                  const SizedBox(width: 10),
                  rolePicker,
                  const SizedBox(width: 10),
                  createBtn,
                ],
              );
            },
          ),
          if (_createdBanner != null) ...[
            const SizedBox(height: 14),
            Container(
              padding: const EdgeInsets.all(14),
              decoration: BoxDecoration(
                color: Obsidian.a(Obsidian.emerald, 0.10),
                borderRadius: BorderRadius.circular(10),
                border: Border.all(color: Obsidian.a(Obsidian.emerald, 0.35)),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Row(
                    children: [
                      const Icon(LucideIcons.triangleAlert, size: 15, color: Obsidian.amberLight),
                      const SizedBox(width: 8),
                      Expanded(
                        child: Text(
                          'Clave generada para "${_createdBanner!.label}" (${_roleDisplayName(_createdBanner!.role)}) · Cópiala ahora, solo se muestra una vez.',
                          style: Obsidian.ui(
                            size: 12.5,
                            weight: FontWeight.w600,
                            color: Obsidian.emeraldLight,
                          ),
                        ),
                      ),
                      IconButton(
                        onPressed: () => setState(() => _createdBanner = null),
                        icon: const Icon(LucideIcons.x, size: 15, color: Obsidian.textMuted),
                        padding: EdgeInsets.zero,
                        constraints: const BoxConstraints.tightFor(width: 26, height: 26),
                      ),
                    ],
                  ),
                  const SizedBox(height: 10),
                  Container(
                    padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                    decoration: BoxDecoration(
                      color: Obsidian.canvas,
                      borderRadius: BorderRadius.circular(8),
                      border: Border.all(color: Obsidian.a(Obsidian.emerald, 0.30)),
                    ),
                    child: Row(
                      children: [
                        Expanded(
                          child: SelectableText(
                            _createdBanner!.accessKey,
                            style: Obsidian.mono(size: 13, color: Obsidian.textStrong),
                          ),
                        ),
                        const SizedBox(width: 10),
                        ElevatedButton.icon(
                          onPressed: _copyCreatedKey,
                          style: ElevatedButton.styleFrom(
                            backgroundColor: Obsidian.emerald,
                            foregroundColor: const Color(0xFF051B14),
                            elevation: 0,
                            minimumSize: const Size(0, 32),
                            padding: const EdgeInsets.symmetric(horizontal: 12),
                            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(7)),
                          ),
                          icon: Icon(
                            _copiedCreated ? LucideIcons.check : LucideIcons.copy,
                            size: 14,
                          ),
                          label: Text(
                            _copiedCreated ? 'Copiada' : 'Copiar clave',
                            style: Obsidian.ui(
                              size: 12,
                              weight: FontWeight.w600,
                              color: const Color(0xFF051B14),
                            ),
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
          ],
        ],
      ),
    );
  }

  Widget _buildUsersListCard() {
    return ObsidianSurface(
      padding: EdgeInsets.zero,
      radius: 14,
      shadows: Obsidian.shadowCard,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Container(
            padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 14),
            decoration: const BoxDecoration(
              border: Border(bottom: BorderSide(color: Obsidian.border)),
            ),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Row(
                  children: [
                    Text(
                      'Usuarios y claves registradas',
                      style: Obsidian.ui(
                        size: 14,
                        weight: FontWeight.w600,
                        color: Obsidian.textStrong,
                      ),
                    ),
                    const SizedBox(width: 8),
                    Container(
                      padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
                      decoration: BoxDecoration(
                        color: Obsidian.elevated,
                        borderRadius: BorderRadius.circular(999),
                        border: Border.all(color: Obsidian.borderStrong),
                      ),
                      child: Text(
                        '${_users.length}',
                        style: Obsidian.mono(
                          size: 11,
                          weight: FontWeight.w600,
                          color: Obsidian.textSoft,
                        ),
                      ),
                    ),
                  ],
                ),
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    const ObsidianPulseDot(color: Obsidian.emerald, size: 6, animate: false),
                    const SizedBox(width: 6),
                    Text(
                      'Cambios en tiempo real',
                      style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ],
            ),
          ),
          if (_loadingAdmin && _users.isEmpty)
            Padding(
              padding: const EdgeInsets.all(28),
              child: Center(
                child: Text(
                  'Cargando usuarios autorizados...',
                  style: Obsidian.ui(size: 13, color: Obsidian.textMuted),
                ),
              ),
            )
          else if (_users.isEmpty)
            Padding(
              padding: const EdgeInsets.all(28),
              child: Center(
                child: Text(
                  'No hay usuarios registrados aún.',
                  style: Obsidian.ui(size: 13, color: Obsidian.textMuted),
                ),
              ),
            )
          else
            for (var i = 0; i < _users.length; i++) ...[
              if (i > 0) Container(height: 1, color: Obsidian.a(Obsidian.border, 0.85)),
              _buildUserRow(_users[i]),
            ],
        ],
      ),
    );
  }

  Widget _buildUserRow(ManagedUser user) {
    final busy = _busyUserId == user.id;
    final confirmingDelete = _confirmDeleteId == user.id;
    final isSeniorRole = user.role == 'senior';

    return _HoverRowContainer(
      padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 14),
      child: LayoutBuilder(
        builder: (context, constraints) {
          final compact = constraints.maxWidth < 680;
          final infoBlock = Row(
            crossAxisAlignment: CrossAxisAlignment.center,
            children: [
              ObsidianPulseDot(
                color: user.active ? Obsidian.emerald : Obsidian.danger,
                size: 7,
                animate: false,
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Wrap(
                      spacing: 6,
                      runSpacing: 4,
                      crossAxisAlignment: WrapCrossAlignment.center,
                      children: [
                        Text(
                          user.label,
                          style: Obsidian.ui(
                            size: 13.5,
                            weight: FontWeight.w600,
                            color: user.active ? Obsidian.textStrong : Obsidian.textSoft,
                          ),
                        ),
                        _RoleOrStatusBadge(
                          label: isSeniorRole ? 'Senior' : 'Junior',
                          icon: isSeniorRole ? LucideIcons.shieldCheck : LucideIcons.user,
                          accent: isSeniorRole ? Obsidian.cobalt : Obsidian.textCool,
                          fg: isSeniorRole ? Obsidian.cobaltLight : Obsidian.textSoft,
                          neutral: !isSeniorRole,
                        ),
                        _RoleOrStatusBadge(
                          label: user.active ? 'Activo' : 'Revocado',
                          accent: user.active ? Obsidian.emerald : Obsidian.danger,
                          fg: user.active ? Obsidian.emeraldLight : Obsidian.dangerLight,
                        ),
                        if (user.protected)
                          const _RoleOrStatusBadge(
                            label: 'Protegido',
                            icon: LucideIcons.lock,
                            accent: Obsidian.cobalt,
                            fg: Obsidian.cobaltLight,
                          ),
                      ],
                    ),
                    const SizedBox(height: 3),
                    Text(
                      'Último uso: ${formatRelativeTime(user.lastUsedAt)}',
                      style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ),
            ],
          );

          final Widget actionsBlock = user.protected
              ? Container(
                  height: 32,
                  padding: const EdgeInsets.symmetric(horizontal: 11),
                  decoration: BoxDecoration(
                    color: Obsidian.canvas,
                    borderRadius: BorderRadius.circular(8),
                    border: Border.all(color: Obsidian.border),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      const Icon(LucideIcons.lock, size: 12.5, color: Obsidian.cobaltLight),
                      const SizedBox(width: 6),
                      Text(
                        'Cuenta protegida · No eliminable',
                        style: Obsidian.ui(
                          size: 11.5,
                          weight: FontWeight.w500,
                          color: Obsidian.textMuted,
                        ),
                      ),
                    ],
                  ),
                )
              : Wrap(
                  spacing: 6,
                  runSpacing: 6,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    // 1) Revocar / Reactivar (jerarquía principal contextual)
                    TextButton.icon(
                      onPressed: busy ? null : () => _toggleUserActive(user),
                      style: TextButton.styleFrom(
                        backgroundColor: user.active
                            ? Obsidian.a(Obsidian.amber, 0.10)
                            : Obsidian.a(Obsidian.emerald, 0.14),
                        foregroundColor: user.active ? Obsidian.amberLight : Obsidian.emeraldLight,
                        minimumSize: const Size(0, 32),
                        padding: const EdgeInsets.symmetric(horizontal: 10),
                        shape: RoundedRectangleBorder(
                          borderRadius: BorderRadius.circular(8),
                          side: BorderSide(
                            color: user.active
                                ? Obsidian.a(Obsidian.amber, 0.30)
                                : Obsidian.a(Obsidian.emerald, 0.36),
                          ),
                        ),
                      ),
                      icon: Icon(
                        user.active ? LucideIcons.userX : LucideIcons.userCheck,
                        size: 13.5,
                      ),
                      label: Text(
                        user.active ? 'Revocar' : 'Reactivar',
                        style: Obsidian.ui(
                          size: 11.5,
                          weight: FontWeight.w600,
                          color: user.active ? Obsidian.amberLight : Obsidian.emeraldLight,
                        ),
                      ),
                    ),

                    // 2) Cambio de rol (acción secundaria neutra)
                    TextButton.icon(
                      onPressed: busy ? null : () => _switchUserRole(user),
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
                      icon: const Icon(LucideIcons.arrowUpDown, size: 12),
                      label: Text(
                        isSeniorRole ? 'Pasar a Junior' : 'Pasar a Senior',
                        style: Obsidian.ui(size: 11.5, weight: FontWeight.w500, color: Obsidian.textSoft),
                      ),
                    ),

                    // 3) Eliminar con confirmación inline limpia
                    if (confirmingDelete)
                      Container(
                        height: 32,
                        padding: const EdgeInsets.symmetric(horizontal: 8),
                        decoration: BoxDecoration(
                          color: Obsidian.a(Obsidian.danger, 0.12),
                          borderRadius: BorderRadius.circular(8),
                          border: Border.all(color: Obsidian.a(Obsidian.danger, 0.40)),
                        ),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Text(
                              '¿Eliminar?',
                              style: Obsidian.ui(
                                size: 11.5,
                                weight: FontWeight.w500,
                                color: Obsidian.dangerLight,
                              ),
                            ),
                            const SizedBox(width: 8),
                            MouseRegion(
                              cursor: busy ? SystemMouseCursors.basic : SystemMouseCursors.click,
                              child: GestureDetector(
                                onTap: busy ? null : () => _deleteUser(user),
                                child: Container(
                                  padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
                                  decoration: BoxDecoration(
                                    color: Obsidian.danger,
                                    borderRadius: BorderRadius.circular(5),
                                  ),
                                  child: Text(
                                    'Eliminar',
                                    style: Obsidian.ui(
                                      size: 11,
                                      weight: FontWeight.w600,
                                      color: Obsidian.textStrong,
                                    ),
                                  ),
                                ),
                              ),
                            ),
                            const SizedBox(width: 4),
                            MouseRegion(
                              cursor: SystemMouseCursors.click,
                              child: GestureDetector(
                                onTap: () => setState(() => _confirmDeleteId = null),
                                child: Padding(
                                  padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 3),
                                  child: Text(
                                    'Cancelar',
                                    style: Obsidian.ui(
                                      size: 11,
                                      weight: FontWeight.w500,
                                      color: Obsidian.textSoft,
                                    ),
                                  ),
                                ),
                              ),
                            ),
                          ],
                        ),
                      )
                    else
                      TextButton.icon(
                        onPressed: busy ? null : () => setState(() => _confirmDeleteId = user.id),
                        style: TextButton.styleFrom(
                          backgroundColor: Obsidian.a(Obsidian.danger, 0.06),
                          foregroundColor: Obsidian.dangerLight,
                          minimumSize: const Size(0, 32),
                          padding: const EdgeInsets.symmetric(horizontal: 10),
                          shape: RoundedRectangleBorder(
                            borderRadius: BorderRadius.circular(8),
                            side: BorderSide(color: Obsidian.a(Obsidian.danger, 0.22)),
                          ),
                        ),
                        icon: const Icon(LucideIcons.trash2, size: 13),
                        label: Text(
                          'Eliminar',
                          style: Obsidian.ui(
                            size: 11.5,
                            weight: FontWeight.w500,
                            color: Obsidian.dangerLight,
                          ),
                        ),
                      ),
                  ],
                );

          if (compact) {
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                infoBlock,
                const SizedBox(height: 10),
                Align(alignment: Alignment.centerRight, child: actionsBlock),
              ],
            );
          }

          return Row(
            children: [
              Expanded(child: infoBlock),
              const SizedBox(width: 12),
              actionsBlock,
            ],
          );
        },
      ),
    );
  }

  Widget _buildPolicyCard() {
    return ObsidianSurface(
      padding: const EdgeInsets.all(20),
      radius: 14,
      shadows: Obsidian.shadowCard,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              _HeaderIconTile(
                icon: LucideIcons.lock,
                accent: Obsidian.cobalt,
                iconColor: Obsidian.cobaltLight,
                size: 36,
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Políticas globales de red',
                      style: Obsidian.ui(
                        size: 14.5,
                        weight: FontWeight.w600,
                        color: Obsidian.textStrong,
                      ),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      'Requisitos de autenticación aplicados en todo el servidor Relay.',
                      style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ),
            ],
          ),
          const SizedBox(height: 14),
          LayoutBuilder(
            builder: (context, constraints) {
              final stacked = constraints.maxWidth < 620;
              final clientTile = _PolicySwitchTile(
                title: 'Exigir clave en clientes',
                subtitle: 'Bloquea conexiones salientes si el operador no tiene clave activa.',
                value: _policy.requireClientAuth,
                disabled: _savingPolicy,
                onChanged: (v) => _updatePolicy(requireClient: v),
              );
              final hostTile = _PolicySwitchTile(
                title: 'Exigir clave en anfitriones',
                subtitle: 'Solo permite publicar equipos en el Relay con una clave autorizada.',
                value: _policy.requireHostAuth,
                disabled: _savingPolicy,
                onChanged: (v) => _updatePolicy(requireHost: v),
              );

              if (stacked) {
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    clientTile,
                    const SizedBox(height: 10),
                    hostTile,
                  ],
                );
              }
              return Row(
                children: [
                  Expanded(child: clientTile),
                  const SizedBox(width: 14),
                  Expanded(child: hostTile),
                ],
              );
            },
          ),
        ],
      ),
    );
  }

  Widget _buildTrayQuickCard() {
    return ObsidianSurface(
      padding: const EdgeInsets.all(20),
      radius: 14,
      shadows: Obsidian.shadowCard,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            children: [
              _HeaderIconTile(
                icon: LucideIcons.arrowDownToLine,
                accent: Obsidian.cobalt,
                iconColor: Obsidian.cobaltLight,
                size: 36,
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
                      'Comportamiento local al cerrar la ventana principal.',
                      style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ),
              const _StatusPill(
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
                        'Mantener en bandeja del sistema al cerrar (X)',
                        style: Obsidian.ui(
                          size: 13,
                          weight: FontWeight.w500,
                          color: Obsidian.textStrong,
                        ),
                      ),
                      const SizedBox(height: 2),
                      Text(
                        'Oculta RandyDesk en segundo plano en el ícono R en lugar de cerrarlo. Para salir por completo haz clic derecho en el ícono R y elige Salir de RandyDesk.',
                        style: Obsidian.ui(size: 11.5, height: 1.4, color: Obsidian.textMuted),
                      ),
                    ],
                  ),
                ),
                const SizedBox(width: 12),
                _SecondaryActionButton(
                  icon: LucideIcons.arrowDownToLine,
                  label: 'Enviar a bandeja',
                  iconColor: Obsidian.cobaltLight,
                  onPressed: widget.onHideToTray,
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

  Widget _buildRestrictedBanner() {
    return ObsidianSurface(
      padding: const EdgeInsets.symmetric(horizontal: 24, vertical: 28),
      radius: 14,
      color: Obsidian.a(Obsidian.card, 0.78),
      borderColor: Obsidian.borderStrong,
      child: Column(
        children: [
          _HeaderIconTile(
            icon: LucideIcons.shieldCheck,
            accent: Obsidian.cobalt,
            iconColor: Obsidian.cobaltLight,
            size: 42,
          ),
          const SizedBox(height: 12),
          Text(
            'Panel de administración Senior restringido',
            style: Obsidian.ui(size: 14.5, weight: FontWeight.w600, color: Obsidian.textStrong),
          ),
          const SizedBox(height: 6),
          ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 480),
            child: Text(
              'Inicia sesión o valida una clave con rol Senior en la tarjeta superior para ver el consumo del servidor Cloudflare, emitir llaves, revocar accesos y configurar políticas globales del Relay.',
              textAlign: TextAlign.center,
              style: Obsidian.ui(size: 12.5, height: 1.45, color: Obsidian.textMuted),
            ),
          ),
        ],
      ),
    );
  }

  static String _roleDisplayName(String? role) => role == 'senior' ? 'Senior' : 'Junior';

  static (String, Color, Color) _healthForFraction(double fraction) {
    if (fraction >= 0.90) {
      return ('Límite cercano', Obsidian.danger, Obsidian.dangerLight);
    }
    if (fraction >= 0.70) {
      return ('Atención', Obsidian.amber, Obsidian.amberLight);
    }
    return ('Saludable', Obsidian.emerald, Obsidian.emeraldLight);
  }

  static String _formatResetCountdown(int secs) {
    final safe = secs < 0 ? 0 : secs;
    final hours = safe ~/ 3600;
    final mins = (safe % 3600) ~/ 60;
    return 'en ${hours}h ${mins}m';
  }
}

/// Decoración de campo Obsidian Pro 2.5 con foco Cobalt limpio.
InputDecoration _proInputDecoration({
  required String hint,
  Widget? prefixIcon,
  Widget? suffixIcon,
}) {
  return InputDecoration(
    hintText: hint,
    hintStyle: Obsidian.ui(size: 12.5, color: Obsidian.textDim),
    filled: true,
    fillColor: Obsidian.canvas,
    isDense: true,
    contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 11),
    prefixIcon: prefixIcon,
    prefixIconConstraints: const BoxConstraints(minWidth: 36, minHeight: 36),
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

class _HeaderIconTile extends StatelessWidget {
  const _HeaderIconTile({
    required this.icon,
    required this.iconColor,
    this.accent,
    this.size = 38,
  });

  final IconData icon;
  final Color iconColor;
  final Color? accent;
  final double size;

  @override
  Widget build(BuildContext context) {
    return Container(
      width: size,
      height: size,
      decoration: BoxDecoration(
        color: accent != null ? Obsidian.a(accent!, 0.14) : Obsidian.elevated,
        borderRadius: BorderRadius.circular(10),
        border: Border.all(
          color: accent != null ? Obsidian.a(accent!, 0.30) : Obsidian.borderStrong,
        ),
      ),
      child: Icon(icon, size: size * 0.46, color: iconColor),
    );
  }
}

class _PrimaryCobaltButton extends StatelessWidget {
  const _PrimaryCobaltButton({
    required this.label,
    required this.icon,
    required this.onPressed,
    this.minWidth = 128,
  });

  final String label;
  final IconData icon;
  final VoidCallback? onPressed;
  final double minWidth;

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
          minimumSize: Size(minWidth, 40),
          padding: const EdgeInsets.symmetric(horizontal: 14),
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(8),
            side: BorderSide(
              color: enabled ? Obsidian.surfaceRim : const Color(0x00000000),
            ),
          ),
        ),
        icon: Icon(icon, size: 15),
        label: Text(
          label,
          style: Obsidian.ui(
            size: 12.5,
            weight: FontWeight.w600,
            color: enabled ? Obsidian.textStrong : Obsidian.a(Obsidian.textStrong, 0.65),
          ),
        ),
      ),
    );
  }
}

class _SecondaryActionButton extends StatelessWidget {
  const _SecondaryActionButton({
    required this.icon,
    required this.label,
    required this.onPressed,
    this.busy = false,
    this.iconColor,
  });

  final IconData icon;
  final String label;
  final VoidCallback? onPressed;
  final bool busy;
  final Color? iconColor;

  @override
  Widget build(BuildContext context) {
    return TextButton.icon(
      onPressed: onPressed,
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
      icon: Icon(
        icon,
        size: 13.5,
        color: busy ? Obsidian.cobaltLight : (iconColor ?? Obsidian.textSoft),
      ),
      label: Text(
        label,
        style: Obsidian.ui(size: 12, weight: FontWeight.w500, color: Obsidian.textSoft),
      ),
    );
  }
}

class _StatusPill extends StatelessWidget {
  const _StatusPill({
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
            style: Obsidian.ui(size: 11, weight: FontWeight.w600, color: fg),
          ),
        ],
      ),
    );
  }
}

class _RoleOrStatusBadge extends StatelessWidget {
  const _RoleOrStatusBadge({
    required this.label,
    required this.accent,
    required this.fg,
    this.icon,
    this.neutral = false,
  });

  final String label;
  final Color accent;
  final Color fg;
  final IconData? icon;
  final bool neutral;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2.5),
      decoration: BoxDecoration(
        color: neutral ? Obsidian.elevated : Obsidian.a(accent, 0.14),
        borderRadius: BorderRadius.circular(999),
        border: Border.all(
          color: neutral ? Obsidian.borderStrong : Obsidian.a(accent, 0.32),
        ),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (icon != null) ...[
            Icon(icon, size: 10.5, color: fg),
            const SizedBox(width: 4),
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

class _ModeTabButton extends StatelessWidget {
  const _ModeTabButton({
    required this.icon,
    required this.label,
    required this.active,
    required this.onTap,
  });

  final IconData icon;
  final String label;
  final bool active;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      child: GestureDetector(
        onTap: onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 150),
          padding: const EdgeInsets.symmetric(horizontal: 13, vertical: 7),
          decoration: BoxDecoration(
            color: active ? Obsidian.elevated : const Color(0x00000000),
            borderRadius: BorderRadius.circular(7),
            border: Border.all(
              color: active ? Obsidian.borderStrong : const Color(0x00000000),
            ),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(
                icon,
                size: 14,
                color: active ? Obsidian.cobaltLight : Obsidian.textMuted,
              ),
              const SizedBox(width: 7),
              Text(
                label,
                style: Obsidian.ui(
                  size: 12.5,
                  weight: active ? FontWeight.w600 : FontWeight.w500,
                  color: active ? Obsidian.textStrong : Obsidian.textMuted,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _HoverRowContainer extends StatefulWidget {
  const _HoverRowContainer({required this.child, required this.padding});

  final Widget child;
  final EdgeInsetsGeometry padding;

  @override
  State<_HoverRowContainer> createState() => _HoverRowContainerState();
}

class _HoverRowContainerState extends State<_HoverRowContainer> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 120),
        padding: widget.padding,
        color: _hovered ? Obsidian.a(Obsidian.elevated, 0.36) : const Color(0x00000000),
        child: widget.child,
      ),
    );
  }
}

class _QuotaBarTile extends StatelessWidget {
  const _QuotaBarTile({
    required this.title,
    required this.used,
    required this.limit,
    required this.remaining,
  });

  final String title;
  final int used;
  final int limit;
  final int remaining;

  @override
  Widget build(BuildContext context) {
    final double fraction = limit <= 0 ? 0.0 : (used / limit).clamp(0.0, 1.0);
    final double pct = fraction * 100.0;
    final String pctLabel =
        pct <= 0 ? '0%' : (pct < 10 ? '${pct.toStringAsFixed(1)}%' : '${pct.round()}%');
    final Color tone = fraction >= 0.90
        ? Obsidian.danger
        : (fraction >= 0.70 ? Obsidian.amber : Obsidian.emerald);
    final Color toneText = fraction >= 0.90
        ? Obsidian.dangerLight
        : (fraction >= 0.70 ? Obsidian.amberLight : Obsidian.emeraldLight);

    return Container(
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
              Expanded(
                child: Text(
                  title,
                  style: Obsidian.ui(size: 12.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                ),
              ),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2.5),
                decoration: BoxDecoration(
                  color: Obsidian.a(tone, 0.14),
                  borderRadius: BorderRadius.circular(999),
                  border: Border.all(color: Obsidian.a(tone, 0.35)),
                ),
                child: Text(
                  pctLabel,
                  style: Obsidian.mono(size: 11, weight: FontWeight.w700, color: toneText),
                ),
              ),
            ],
          ),
          const SizedBox(height: 10),
          ObsidianUsageBar(fraction: fraction, height: 7),
          const SizedBox(height: 10),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              RichText(
                text: TextSpan(
                  style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
                  children: [
                    const TextSpan(text: 'Consumido '),
                    TextSpan(
                      text: formatNumber(used),
                      style: Obsidian.mono(
                        size: 11.5,
                        weight: FontWeight.w600,
                        color: Obsidian.textStrong,
                      ),
                    ),
                    const TextSpan(text: ' / '),
                    TextSpan(
                      text: formatNumber(limit),
                      style: Obsidian.mono(size: 11.5, color: Obsidian.textSoft),
                    ),
                  ],
                ),
              ),
              RichText(
                text: TextSpan(
                  style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
                  children: [
                    const TextSpan(text: 'Restante '),
                    TextSpan(
                      text: formatNumber(remaining),
                      style: Obsidian.mono(
                        size: 11.5,
                        weight: FontWeight.w700,
                        color: toneText,
                      ),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class _MetricChip extends StatelessWidget {
  const _MetricChip({
    required this.icon,
    required this.iconColor,
    required this.label,
    required this.value,
    this.trailingBadge,
  });

  final IconData icon;
  final Color iconColor;
  final String label;
  final String value;
  final String? trailingBadge;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 7),
      decoration: BoxDecoration(
        color: Obsidian.canvas,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: Obsidian.border),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 14, color: iconColor),
          const SizedBox(width: 7),
          Text('$label:', style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted)),
          const SizedBox(width: 5),
          Text(
            value,
            style: Obsidian.mono(size: 11.5, weight: FontWeight.w700, color: Obsidian.textStrong),
          ),
          if (trailingBadge != null) ...[
            const SizedBox(width: 7),
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1.5),
              decoration: BoxDecoration(
                color: Obsidian.a(Obsidian.emerald, 0.14),
                borderRadius: BorderRadius.circular(5),
                border: Border.all(color: Obsidian.a(Obsidian.emerald, 0.30)),
              ),
              child: Text(
                trailingBadge!,
                style: Obsidian.ui(size: 10, weight: FontWeight.w600, color: Obsidian.emeraldLight),
              ),
            ),
          ],
        ],
      ),
    );
  }
}

class _PolicySwitchTile extends StatelessWidget {
  const _PolicySwitchTile({
    required this.title,
    required this.subtitle,
    required this.value,
    required this.disabled,
    required this.onChanged,
  });

  final String title;
  final String subtitle;
  final bool value;
  final bool disabled;
  final ValueChanged<bool> onChanged;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.all(14),
      decoration: BoxDecoration(
        color: Obsidian.glass,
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
                  title,
                  style: Obsidian.ui(size: 13, weight: FontWeight.w500, color: Obsidian.textStrong),
                ),
                const SizedBox(height: 3),
                Text(
                  subtitle,
                  style: Obsidian.ui(size: 11.5, height: 1.35, color: Obsidian.textMuted),
                ),
              ],
            ),
          ),
          const SizedBox(width: 14),
          ObsidianSwitch(value: value, disabled: disabled, onChanged: onChanged),
        ],
      ),
    );
  }
}
