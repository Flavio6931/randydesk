import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../ffi/randydesk_bridge.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import '../widgets/host_modals.dart';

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
        final r = next.role == 'senior' ? 'SENIOR' : 'JUNIOR';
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
        final r = next.role == 'senior' ? 'SENIOR' : 'JUNIOR';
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
        final roleLabel = next.role == 'senior' ? 'SENIOR' : 'JUNIOR';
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
        '${updated.label} ahora tiene rol ${nextRole == 'senior' ? 'SENIOR' : 'JUNIOR'}.',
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
      padding: const EdgeInsets.all(24),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // Encabezado
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      'Roles y Accesos',
                      style: Obsidian.ui(
                        size: 18,
                        weight: FontWeight.w600,
                        color: Obsidian.textStrong,
                        letterSpacing: -0.2,
                      ),
                    ),
                    const SizedBox(height: 2),
                    Text(
                      'Control centralizado de llaves Senior y Junior respaldado por Cloudflare AccessControlDO.',
                      style: Obsidian.ui(size: 12.5, color: Obsidian.textMuted),
                    ),
                  ],
                ),
              ),
              if (isSenior)
                TextButton.icon(
                  onPressed: (_loadingAdmin || _loadingUsage) ? null : _loadAdminData,
                  style: TextButton.styleFrom(
                    backgroundColor: Obsidian.card,
                    foregroundColor: Obsidian.textSoft,
                    minimumSize: const Size(0, 32),
                    padding: const EdgeInsets.symmetric(horizontal: 12),
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(8),
                      side: const BorderSide(color: Obsidian.border),
                    ),
                  ),
                  icon: Icon(
                    LucideIcons.refreshCw,
                    size: 14,
                    color: (_loadingAdmin || _loadingUsage) ? Obsidian.cobaltLight : Obsidian.textSoft,
                  ),
                  label: Text('Actualizar panel', style: Obsidian.ui(size: 12, weight: FontWeight.w500)),
                ),
            ],
          ),
          const SizedBox(height: 20),

          // Tarjeta superior: Acceso a RandyDesk
          _buildIdentityCard(id),
          const SizedBox(height: 20),

          if (isSenior) ...[
            _buildUsageCard(),
            const SizedBox(height: 20),
            _buildCreateUserCard(),
            const SizedBox(height: 20),
            _buildUsersListCard(),
            const SizedBox(height: 20),
            _buildPolicyCard(),
            const SizedBox(height: 20),
            _buildTrayQuickCard(),
          ] else
            _buildRestrictedBanner(),
        ],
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
        ? 'CUENTA REVOCADA'
        : (id?.role == 'senior' ? 'SENIOR' : (id?.role == 'junior' ? 'JUNIOR' : 'SIN SESIÓN'));

    final String subtitle = authOk
        ? 'Sesión autenticada como "${id?.label ?? 'Operador'}". ${isSenior ? 'Tienes control total de usuarios, cuotas y políticas globales.' : 'Puedes controlar equipos autorizados según las políticas activas.'}'
        : (revoked
            ? 'Esta cuenta fue revocada temporalmente por un Senior. Cuando la reactive, tu acceso volverá automáticamente sin crear otra clave.'
            : 'Inicia sesión con tu usuario y contraseña o usa tu clave directa para activar permisos Senior o Junior.');

    return Container(
      padding: const EdgeInsets.all(20),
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
                width: 40,
                height: 40,
                decoration: BoxDecoration(
                  color: (isSenior || authOk || revoked)
                      ? Obsidian.a(badgeColor, 0.15)
                      : Obsidian.elevated,
                  borderRadius: BorderRadius.circular(12),
                  border: Border.all(
                    color: (isSenior || authOk || revoked)
                        ? Obsidian.a(badgeColor, 0.30)
                        : Obsidian.borderStrong,
                  ),
                ),
                child: Icon(badgeIcon, size: 20, color: badgeTextColor),
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Row(
                      children: [
                        Text(
                          'Acceso a RandyDesk',
                          style: Obsidian.ui(
                            size: 14.5,
                            weight: FontWeight.w600,
                            color: Obsidian.textStrong,
                          ),
                        ),
                        const SizedBox(width: 8),
                        Container(
                          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
                          decoration: BoxDecoration(
                            color: (isSenior || authOk || revoked)
                                ? Obsidian.a(badgeColor, 0.15)
                                : Obsidian.elevated,
                            borderRadius: BorderRadius.circular(999),
                            border: Border.all(
                              color: (isSenior || authOk || revoked)
                                  ? Obsidian.a(badgeColor, 0.30)
                                  : Obsidian.borderStrong,
                            ),
                          ),
                          child: Text(
                            statusBadgeText,
                            style: Obsidian.ui(
                              size: 10.5,
                              weight: FontWeight.w600,
                              color: badgeTextColor,
                            ),
                          ),
                        ),
                      ],
                    ),
                    const SizedBox(height: 4),
                    Text(subtitle, style: Obsidian.ui(size: 12, color: Obsidian.textMuted)),
                  ],
                ),
              ),
              const SizedBox(width: 12),
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Tooltip(
                    message: 'Comprobar estado de permisos ahora',
                    child: TextButton.icon(
                      onPressed: (_refreshingIdentity || _validating) ? null : _manualRefreshIdentity,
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
                      icon: Icon(
                        LucideIcons.refreshCw,
                        size: 13,
                        color: _refreshingIdentity ? Obsidian.cobaltLight : Obsidian.textSoft,
                      ),
                      label: Text('Actualizar', style: Obsidian.ui(size: 12, weight: FontWeight.w500)),
                    ),
                  ),
                  if (id?.hasSavedKey ?? false) ...[
                    const SizedBox(width: 8),
                    TextButton.icon(
                      onPressed: _validating ? null : _clearKey,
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
                      icon: const Icon(LucideIcons.logOut, size: 13),
                      label: Text('Cerrar sesión', style: Obsidian.ui(size: 12, weight: FontWeight.w500)),
                    ),
                  ],
                ],
              ),
            ],
          ),
          const SizedBox(height: 16),

          // Selector de modo: Usuario y contraseña / Clave directa
          Align(
            alignment: Alignment.centerLeft,
            child: Container(
              padding: const EdgeInsets.all(4),
              decoration: BoxDecoration(
                color: Obsidian.canvas,
                borderRadius: BorderRadius.circular(12),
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
                  _ModeTabButton(
                    icon: LucideIcons.keyRound,
                    label: 'Clave directa',
                    active: _authTab == _AuthTab.key,
                    onTap: () => setState(() => _authTab = _AuthTab.key),
                  ),
                ],
              ),
            ),
          ),
          const SizedBox(height: 14),

          if (_authTab == _AuthTab.credentials)
            Row(
              children: [
                Expanded(
                  flex: 5,
                  child: TextField(
                    controller: _userCtrl,
                    style: Obsidian.ui(size: 13, color: Obsidian.textStrong),
                    decoration: obsidianInputDecoration(
                      hint: 'Usuario (ej. administrador o nombre de Junior)',
                    ),
                    onChanged: (_) => setState(() {}),
                    onSubmitted: (_) => _loginCredentials(),
                  ),
                ),
                const SizedBox(width: 10),
                Expanded(
                  flex: 5,
                  child: TextField(
                    controller: _passCtrl,
                    obscureText: !_showPass,
                    style: Obsidian.ui(size: 13, color: Obsidian.textStrong),
                    decoration: obsidianInputDecoration(
                      hint: 'Contraseña',
                      suffixIcon: IconButton(
                        onPressed: () => setState(() => _showPass = !_showPass),
                        icon: Icon(
                          _showPass ? LucideIcons.eyeOff : LucideIcons.eye,
                          size: 16,
                          color: Obsidian.textDim,
                        ),
                      ),
                    ),
                    onChanged: (_) => setState(() {}),
                    onSubmitted: (_) => _loginCredentials(),
                  ),
                ),
                const SizedBox(width: 10),
                ElevatedButton(
                  onPressed: (_validating ||
                          _userCtrl.text.trim().isEmpty ||
                          _passCtrl.text.trim().isEmpty)
                      ? null
                      : _loginCredentials,
                  style: ElevatedButton.styleFrom(
                    backgroundColor: Obsidian.cobalt,
                    foregroundColor: Obsidian.textStrong,
                    disabledBackgroundColor: Obsidian.a(Obsidian.cobalt, 0.42),
                    minimumSize: const Size(124, 40),
                    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                  ),
                  child: Text(
                    _validating ? 'Iniciando...' : 'Iniciar sesión',
                    style: Obsidian.ui(size: 13, weight: FontWeight.w600, color: Obsidian.textStrong),
                  ),
                ),
              ],
            )
          else
            Row(
              children: [
                Expanded(
                  child: TextField(
                    controller: _keyCtrl,
                    obscureText: !_showKey,
                    style: Obsidian.mono(size: 13, color: Obsidian.textStrong),
                    decoration: obsidianInputDecoration(
                      hint: 'Pega aquí tu clave de acceso RandyDesk...',
                      suffixIcon: IconButton(
                        onPressed: () => setState(() => _showKey = !_showKey),
                        icon: Icon(
                          _showKey ? LucideIcons.eyeOff : LucideIcons.eye,
                          size: 16,
                          color: Obsidian.textDim,
                        ),
                      ),
                    ),
                    onChanged: (_) => setState(() {}),
                    onSubmitted: (_) => _saveKey(),
                  ),
                ),
                const SizedBox(width: 10),
                ElevatedButton(
                  onPressed: (_validating || _keyCtrl.text.trim().isEmpty) ? null : _saveKey,
                  style: ElevatedButton.styleFrom(
                    backgroundColor: Obsidian.cobalt,
                    foregroundColor: Obsidian.textStrong,
                    disabledBackgroundColor: Obsidian.a(Obsidian.cobalt, 0.42),
                    minimumSize: const Size(148, 40),
                    shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                  ),
                  child: Text(
                    _validating ? 'Validando...' : 'Guardar y validar',
                    style: Obsidian.ui(size: 13, weight: FontWeight.w600, color: Obsidian.textStrong),
                  ),
                ),
              ],
            ),
        ],
      ),
    );
  }

  Widget _buildUsageCard() {
    final u = _serverUsage;
    return Container(
      padding: const EdgeInsets.all(20),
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
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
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
                    child: const Icon(LucideIcons.activity, size: 16, color: Obsidian.cobaltLight),
                  ),
                  const SizedBox(width: 10),
                  Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        'Consumo del servidor Cloudflare · Hoy UTC',
                        style: Obsidian.ui(
                          size: 14,
                          weight: FontWeight.w600,
                          color: Obsidian.textStrong,
                        ),
                      ),
                      Text(
                        'Cuota diaria gratuita de Workers y Durable Objects en tiempo real.',
                        style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
                      ),
                    ],
                  ),
                ],
              ),
              if (u != null)
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 3),
                  decoration: BoxDecoration(
                    color: Obsidian.canvas,
                    borderRadius: BorderRadius.circular(999),
                    border: Border.all(color: Obsidian.border),
                  ),
                  child: Text(
                    '${u.dayUtc} · ${u.activeUsers} activos',
                    style: Obsidian.mono(size: 11, color: Obsidian.textMuted),
                  ),
                ),
            ],
          ),
          const SizedBox(height: 16),
          if (u != null) ...[
            Row(
              children: [
                Expanded(
                  child: _QuotaBarTile(
                    title: 'Peticiones Workers (hoy)',
                    used: u.workerRequestsUsed,
                    limit: u.workerRequestsLimit,
                    remaining: u.workerRequestsRemaining,
                  ),
                ),
                const SizedBox(width: 14),
                Expanded(
                  child: _QuotaBarTile(
                    title: 'Durable Objects (hoy)',
                    used: u.doRequestsUsed,
                    limit: u.doRequestsLimit,
                    remaining: u.doRequestsRemaining,
                  ),
                ),
              ],
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: [
                _MetricChip(
                  icon: LucideIcons.radio,
                  iconColor: Obsidian.cobaltLight,
                  label: 'Sesiones Relay hoy:',
                  value: formatNumber(u.sessionsToday),
                ),
                _MetricChip(
                  icon: LucideIcons.hardDrive,
                  iconColor: Obsidian.emeraldLight,
                  label: 'Tráfico Relay hoy:',
                  value: formatBytes(u.relayBytesToday),
                  trailingBadge: u.bandwidthUnlimited ? 'Ilimitado (\$0/GB)' : null,
                ),
                _MetricChip(
                  icon: LucideIcons.clock,
                  iconColor: Obsidian.amberLight,
                  label: 'Reinicio UTC:',
                  value: _formatResetCountdown(u.resetsInSecs),
                ),
              ],
            ),
          ] else if (_loadingUsage)
            Container(
              padding: const EdgeInsets.all(14),
              decoration: BoxDecoration(
                color: Obsidian.canvas,
                borderRadius: BorderRadius.circular(12),
                border: Border.all(color: Obsidian.border),
              ),
              child: Text(
                'Consultando métricas de consumo en Cloudflare...',
                style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
              ),
            )
          else
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
              decoration: BoxDecoration(
                color: Obsidian.canvas,
                borderRadius: BorderRadius.circular(12),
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
                  TextButton(
                    onPressed: _loadAdminData,
                    child: Text(
                      'Reintentar',
                      style: Obsidian.ui(size: 11.5, weight: FontWeight.w500, color: Obsidian.cobaltLight),
                    ),
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }

  Widget _buildCreateUserCard() {
    return Container(
      padding: const EdgeInsets.all(20),
      decoration: BoxDecoration(
        color: Obsidian.card,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: Obsidian.border),
        boxShadow: Obsidian.shadowCard,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(
            'Panel Senior — Emitir nueva clave',
            style: Obsidian.ui(size: 14.5, weight: FontWeight.w600, color: Obsidian.textStrong),
          ),
          const SizedBox(height: 2),
          Text(
            'Crea credenciales individuales para operadores Junior o Senior. Podrán iniciar sesión con Nombre + Clave o con su Clave directa.',
            style: Obsidian.ui(size: 12, color: Obsidian.textMuted),
          ),
          const SizedBox(height: 16),
          Row(
            children: [
              Expanded(
                flex: 4,
                child: TextField(
                  controller: _newLabelCtrl,
                  style: Obsidian.ui(size: 13, color: Obsidian.textStrong),
                  decoration: obsidianInputDecoration(
                    hint: 'Nombre de usuario (ej. Soporte Técnico 2)',
                  ),
                  onChanged: (_) => setState(() {}),
                  onSubmitted: (_) => _createUser(),
                ),
              ),
              const SizedBox(width: 10),
              Expanded(
                flex: 4,
                child: TextField(
                  controller: _newCustomKeyCtrl,
                  style: Obsidian.mono(size: 12.5, color: Obsidian.textStrong),
                  decoration: obsidianInputDecoration(
                    hint: 'Clave / contraseña personalizada (opcional)',
                  ),
                  onSubmitted: (_) => _createUser(),
                ),
              ),
              const SizedBox(width: 10),
              Container(
                height: 40,
                padding: const EdgeInsets.symmetric(horizontal: 10),
                decoration: BoxDecoration(
                  color: Obsidian.elevated,
                  borderRadius: BorderRadius.circular(8),
                  border: Border.all(color: Obsidian.borderSoft),
                ),
                child: DropdownButtonHideUnderline(
                  child: DropdownButton<String>(
                    value: _newRole,
                    dropdownColor: Obsidian.elevated,
                    icon: const Icon(LucideIcons.chevronDown, size: 14, color: Obsidian.textMuted),
                    style: Obsidian.ui(size: 13, weight: FontWeight.w500, color: Obsidian.textStrong),
                    items: const [
                      DropdownMenuItem(value: 'junior', child: Text('Rol Junior')),
                      DropdownMenuItem(value: 'senior', child: Text('Rol Senior')),
                    ],
                    onChanged: (v) {
                      if (v != null) setState(() => _newRole = v);
                    },
                  ),
                ),
              ),
              const SizedBox(width: 10),
              ElevatedButton.icon(
                onPressed: (_creating || _newLabelCtrl.text.trim().isEmpty) ? null : _createUser,
                style: ElevatedButton.styleFrom(
                  backgroundColor: Obsidian.cobalt,
                  foregroundColor: Obsidian.textStrong,
                  disabledBackgroundColor: Obsidian.a(Obsidian.cobalt, 0.42),
                  minimumSize: const Size(128, 40),
                  shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
                ),
                icon: const Icon(LucideIcons.plus, size: 16),
                label: Text(
                  _creating ? 'Creando...' : 'Crear clave',
                  style: Obsidian.ui(size: 12.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                ),
              ),
            ],
          ),
          if (_createdBanner != null) ...[
            const SizedBox(height: 14),
            Container(
              padding: const EdgeInsets.all(14),
              decoration: BoxDecoration(
                color: Obsidian.a(Obsidian.emerald, 0.10),
                borderRadius: BorderRadius.circular(12),
                border: Border.all(color: Obsidian.a(Obsidian.emerald, 0.35)),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Row(
                    children: [
                      const Icon(LucideIcons.triangleAlert, size: 16, color: Obsidian.amber),
                      const SizedBox(width: 8),
                      Expanded(
                        child: Text(
                          'Clave generada para "${_createdBanner!.label}" (${_createdBanner!.role.toUpperCase()}) — cópiala ahora, solo se muestra una vez.',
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
                            minimumSize: const Size(0, 32),
                            padding: const EdgeInsets.symmetric(horizontal: 12),
                            shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(6)),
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
    return Container(
      decoration: BoxDecoration(
        color: Obsidian.card,
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: Obsidian.border),
        boxShadow: Obsidian.shadowCard,
      ),
      clipBehavior: Clip.antiAlias,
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
                Text(
                  'Claves registradas (${_users.length})',
                  style: Obsidian.ui(size: 13.5, weight: FontWeight.w600, color: Obsidian.textStrong),
                ),
                Text(
                  'Cambios aplicados en tiempo real en el Relay',
                  style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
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
              if (i > 0) Container(height: 1, color: Obsidian.a(Obsidian.border, 0.8)),
              _buildUserRow(_users[i]),
            ],
        ],
      ),
    );
  }

  Widget _buildUserRow(ManagedUser user) {
    final busy = _busyUserId == user.id;
    final confirmingDelete = _confirmDeleteId == user.id;

    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 14),
      child: Row(
        children: [
          Container(
            width: 10,
            height: 10,
            decoration: BoxDecoration(
              color: user.active ? Obsidian.emerald : Obsidian.danger,
              shape: BoxShape.circle,
            ),
          ),
          const SizedBox(width: 12),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Wrap(
                  spacing: 8,
                  runSpacing: 4,
                  crossAxisAlignment: WrapCrossAlignment.center,
                  children: [
                    Text(
                      user.label,
                      style: Obsidian.ui(size: 13.5, weight: FontWeight.w500, color: Obsidian.textStrong),
                    ),
                    _UserPill(
                      text: user.role.toUpperCase(),
                      accent: user.role == 'senior' ? Obsidian.cobalt : Obsidian.emerald,
                      textColor: user.role == 'senior' ? Obsidian.cobaltLight : Obsidian.emeraldLight,
                    ),
                    if (user.protected)
                      Container(
                        padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
                        decoration: BoxDecoration(
                          color: Obsidian.a(Obsidian.cobalt, 0.20),
                          borderRadius: BorderRadius.circular(999),
                          border: Border.all(color: Obsidian.a(Obsidian.cobalt, 0.45)),
                        ),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            const Icon(LucideIcons.lock, size: 10, color: Obsidian.cobaltLight),
                            const SizedBox(width: 4),
                            Text(
                              'PRINCIPAL · PROTEGIDO',
                              style: Obsidian.ui(
                                size: 10,
                                weight: FontWeight.w600,
                                color: Obsidian.cobaltLight,
                              ),
                            ),
                          ],
                        ),
                      ),
                    if (!user.active)
                      _UserPill(
                        text: 'REVOCADA',
                        accent: Obsidian.danger,
                        textColor: Obsidian.dangerLight,
                      ),
                  ],
                ),
                const SizedBox(height: 2),
                Text(
                  'Último uso: ${formatRelativeTime(user.lastUsedAt)}',
                  style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
                ),
              ],
            ),
          ),
          const SizedBox(width: 12),
          if (user.protected)
            Container(
              height: 32,
              padding: const EdgeInsets.symmetric(horizontal: 12),
              decoration: BoxDecoration(
                color: Obsidian.canvas,
                borderRadius: BorderRadius.circular(8),
                border: Border.all(color: Obsidian.border),
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  const Icon(LucideIcons.lock, size: 13, color: Obsidian.cobaltLight),
                  const SizedBox(width: 6),
                  Text(
                    'Cuenta protegida · No eliminable',
                    style: Obsidian.ui(size: 11.5, weight: FontWeight.w500, color: Obsidian.textMuted),
                  ),
                ],
              ),
            )
          else
            Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                TextButton.icon(
                  onPressed: busy ? null : () => _toggleUserActive(user),
                  style: TextButton.styleFrom(
                    backgroundColor: user.active
                        ? Obsidian.elevated
                        : Obsidian.a(Obsidian.emerald, 0.15),
                    foregroundColor: user.active ? Obsidian.text : Obsidian.emeraldLight,
                    minimumSize: const Size(0, 32),
                    padding: const EdgeInsets.symmetric(horizontal: 10),
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(8),
                      side: BorderSide(
                        color: user.active
                            ? Obsidian.borderSoft
                            : Obsidian.a(Obsidian.emerald, 0.35),
                      ),
                    ),
                  ),
                  icon: Icon(
                    user.active ? LucideIcons.userX : LucideIcons.userCheck,
                    size: 14,
                  ),
                  label: Text(
                    user.active ? 'Revocar' : 'Reactivar',
                    style: Obsidian.ui(size: 11.5, weight: FontWeight.w500),
                  ),
                ),
                const SizedBox(width: 6),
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
                    user.role == 'senior' ? 'Pasar a Junior' : 'Pasar a Senior',
                    style: Obsidian.ui(size: 11.5, weight: FontWeight.w500),
                  ),
                ),
                const SizedBox(width: 6),
                if (confirmingDelete)
                  Container(
                    padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                    decoration: BoxDecoration(
                      color: Obsidian.a(Obsidian.danger, 0.15),
                      borderRadius: BorderRadius.circular(8),
                      border: Border.all(color: Obsidian.a(Obsidian.danger, 0.40)),
                    ),
                    child: Row(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Text('¿Eliminar?', style: Obsidian.ui(size: 11, color: Obsidian.dangerLight)),
                        const SizedBox(width: 6),
                        GestureDetector(
                          onTap: busy ? null : () => _deleteUser(user),
                          child: Container(
                            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
                            decoration: BoxDecoration(
                              color: Obsidian.danger,
                              borderRadius: BorderRadius.circular(4),
                            ),
                            child: Text(
                              'Sí',
                              style: Obsidian.ui(size: 11, weight: FontWeight.w600, color: Obsidian.textStrong),
                            ),
                          ),
                        ),
                        const SizedBox(width: 4),
                        GestureDetector(
                          onTap: () => setState(() => _confirmDeleteId = null),
                          child: Padding(
                            padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
                            child: Text('No', style: Obsidian.ui(size: 11, color: Obsidian.textSoft)),
                          ),
                        ),
                      ],
                    ),
                  )
                else
                  TextButton.icon(
                    onPressed: busy ? null : () => setState(() => _confirmDeleteId = user.id),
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
                    icon: const Icon(LucideIcons.trash2, size: 13),
                    label: Text('Eliminar', style: Obsidian.ui(size: 11.5, weight: FontWeight.w500)),
                  ),
              ],
            ),
        ],
      ),
    );
  }

  Widget _buildPolicyCard() {
    return Container(
      padding: const EdgeInsets.all(20),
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
              const Icon(LucideIcons.lock, size: 16, color: Obsidian.cobalt),
              const SizedBox(width: 8),
              Text(
                'Políticas globales de red',
                style: Obsidian.ui(size: 14, weight: FontWeight.w600, color: Obsidian.textStrong),
              ),
            ],
          ),
          const SizedBox(height: 14),
          Row(
            children: [
              Expanded(
                child: _PolicySwitchTile(
                  title: 'Exigir clave en clientes',
                  subtitle: 'Bloquea conexiones salientes si el operador no tiene clave activa.',
                  value: _policy.requireClientAuth,
                  disabled: _savingPolicy,
                  onChanged: (v) => _updatePolicy(requireClient: v),
                ),
              ),
              const SizedBox(width: 14),
              Expanded(
                child: _PolicySwitchTile(
                  title: 'Exigir clave en anfitriones',
                  subtitle: 'Solo permite publicar equipos en el Relay con una clave autorizada.',
                  value: _policy.requireHostAuth,
                  disabled: _savingPolicy,
                  onChanged: (v) => _updatePolicy(requireHost: v),
                ),
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _buildTrayQuickCard() {
    return Container(
      padding: const EdgeInsets.all(20),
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
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Row(
                children: [
                  const Icon(LucideIcons.arrowDownToLine, size: 16, color: Obsidian.cobalt),
                  const SizedBox(width: 8),
                  Text(
                    'Comportamiento en este equipo · Bandeja del sistema',
                    style: Obsidian.ui(size: 14, weight: FontWeight.w600, color: Obsidian.textStrong),
                  ),
                ],
              ),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
                decoration: BoxDecoration(
                  color: Obsidian.canvas,
                  borderRadius: BorderRadius.circular(999),
                  border: Border.all(color: Obsidian.border),
                ),
                child: Text(
                  'Solo este PC',
                  style: Obsidian.ui(size: 10.5, weight: FontWeight.w500, color: Obsidian.textMuted),
                ),
              ),
            ],
          ),
          const SizedBox(height: 14),
          Container(
            padding: const EdgeInsets.all(16),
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
                        'Mantener en bandeja del sistema al cerrar (X)',
                        style: Obsidian.ui(size: 13, weight: FontWeight.w500, color: Obsidian.textStrong),
                      ),
                      const SizedBox(height: 2),
                      Text(
                        'Oculta RandyDesk en el ícono R en segundo plano en lugar de cerrarlo. Para salir del todo usa R → Salir de RandyDesk.',
                        style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted),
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
                    padding: const EdgeInsets.symmetric(horizontal: 12),
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(8),
                      side: const BorderSide(color: Obsidian.borderSoft),
                    ),
                  ),
                  icon: const Icon(LucideIcons.arrowDownToLine, size: 13, color: Obsidian.cobaltLight),
                  label: Text('Enviar a bandeja ahora', style: Obsidian.ui(size: 12, weight: FontWeight.w500)),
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
    return Container(
      padding: const EdgeInsets.all(24),
      decoration: BoxDecoration(
        color: Obsidian.a(Obsidian.card, 0.7),
        borderRadius: BorderRadius.circular(16),
        border: Border.all(color: Obsidian.borderStrong),
      ),
      child: Column(
        children: [
          const Icon(LucideIcons.shieldCheck, size: 28, color: Obsidian.textDim),
          const SizedBox(height: 8),
          Text(
            'Panel de administración Senior restringido',
            style: Obsidian.ui(size: 14, weight: FontWeight.w600, color: Obsidian.text),
          ),
          const SizedBox(height: 4),
          ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 460),
            child: Text(
              'Inicia sesión o valida una clave con rol SENIOR en la tarjeta superior para ver el consumo del servidor, emitir llaves, revocar accesos y configurar políticas globales del Relay.',
              textAlign: TextAlign.center,
              style: Obsidian.ui(size: 12.5, color: Obsidian.textMuted),
            ),
          ),
        ],
      ),
    );
  }

  static String _formatResetCountdown(int secs) {
    final safe = secs < 0 ? 0 : secs;
    final hours = safe ~/ 3600;
    final mins = (safe % 3600) ~/ 60;
    return 'en ${hours}h ${mins}m';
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
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 6),
          decoration: BoxDecoration(
            color: active ? Obsidian.elevated : const Color(0x00000000),
            borderRadius: BorderRadius.circular(8),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(icon, size: 14, color: active ? Obsidian.textStrong : Obsidian.textMuted),
              const SizedBox(width: 6),
              Text(
                label,
                style: Obsidian.ui(
                  size: 12,
                  weight: FontWeight.w500,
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
    final pct = limit <= 0 ? 0.0 : ((used / limit) * 100.0).clamp(0.0, 100.0);
    final pctLabel = pct <= 0 ? '0%' : (pct < 10 ? '${pct.toStringAsFixed(1)}%' : '${pct.round()}%');
    final Color tone = pct > 90
        ? Obsidian.danger
        : (pct >= 70 ? Obsidian.amber : Obsidian.emerald);
    final Color toneText = pct > 90
        ? Obsidian.dangerLight
        : (pct >= 70 ? Obsidian.amberLight : Obsidian.emeraldLight);

    return Container(
      padding: const EdgeInsets.all(14),
      decoration: BoxDecoration(
        color: Obsidian.canvas,
        borderRadius: BorderRadius.circular(12),
        border: Border.all(color: Obsidian.border),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Text(title, style: Obsidian.ui(size: 12.5, weight: FontWeight.w500, color: Obsidian.text)),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
                decoration: BoxDecoration(
                  color: Obsidian.a(tone, 0.15),
                  borderRadius: BorderRadius.circular(999),
                  border: Border.all(color: Obsidian.a(tone, 0.35)),
                ),
                child: Text(
                  pctLabel,
                  style: Obsidian.mono(size: 10.5, weight: FontWeight.w600, color: toneText),
                ),
              ),
            ],
          ),
          const SizedBox(height: 10),
          ClipRRect(
            borderRadius: BorderRadius.circular(999),
            child: Container(
              height: 8,
              color: Obsidian.elevated,
              alignment: Alignment.centerLeft,
              child: FractionallySizedBox(
                widthFactor: (pct / 100.0).clamp(0.0, 1.0),
                child: Container(color: tone),
              ),
            ),
          ),
          const SizedBox(height: 10),
          Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Text(
                '${formatNumber(used)} / ${formatNumber(limit)}',
                style: Obsidian.mono(size: 11.5, color: Obsidian.textMuted),
              ),
              Text(
                'Quedan ${formatNumber(remaining)}',
                style: Obsidian.ui(size: 11.5, weight: FontWeight.w600, color: toneText),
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
      padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
      decoration: BoxDecoration(
        color: Obsidian.canvas,
        borderRadius: BorderRadius.circular(8),
        border: Border.all(color: Obsidian.border),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 14, color: iconColor),
          const SizedBox(width: 6),
          Text(label, style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted)),
          const SizedBox(width: 4),
          Text(value, style: Obsidian.mono(size: 11.5, weight: FontWeight.w700, color: Obsidian.textStrong)),
          if (trailingBadge != null) ...[
            const SizedBox(width: 6),
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
              decoration: BoxDecoration(
                color: Obsidian.a(Obsidian.emerald, 0.15),
                borderRadius: BorderRadius.circular(4),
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

class _UserPill extends StatelessWidget {
  const _UserPill({required this.text, required this.accent, required this.textColor});
  final String text;
  final Color accent;
  final Color textColor;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
      decoration: BoxDecoration(
        color: Obsidian.a(accent, 0.15),
        borderRadius: BorderRadius.circular(999),
        border: Border.all(color: Obsidian.a(accent, 0.30)),
      ),
      child: Text(text, style: Obsidian.ui(size: 10, weight: FontWeight.w600, color: textColor)),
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
      padding: const EdgeInsets.all(16),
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
                Text(title, style: Obsidian.ui(size: 13, weight: FontWeight.w500, color: Obsidian.textStrong)),
                const SizedBox(height: 2),
                Text(subtitle, style: Obsidian.ui(size: 11.5, color: Obsidian.textMuted)),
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
