import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';

enum NavSection { hosts, access, settings }

/// Barra lateral izquierda fija (264px): tarjeta Este equipo, navegación y pie con actualizador.
class Sidebar extends StatelessWidget {
  const Sidebar({
    super.key,
    required this.activeSection,
    required this.onSelectSection,
    required this.hostInfo,
    required this.installStatus,
    required this.settings,
    required this.identity,
    required this.updateState,
    required this.onCopyId,
    required this.copiedId,
    required this.onCheckUpdate,
    required this.onApplyUpdate,
  });

  final NavSection activeSection;
  final ValueChanged<NavSection> onSelectSection;
  final HostInfoDto? hostInfo;
  final InstallStatusDto? installStatus;
  final SettingsDto? settings;
  final AccessIdentityDto? identity;
  final UpdateStateDto? updateState;
  final VoidCallback onCopyId;
  final bool copiedId;
  final VoidCallback onCheckUpdate;
  final VoidCallback onApplyUpdate;

  @override
  Widget build(BuildContext context) {
    final isOnline = hostInfo?.running ?? false;
    final isSystem = (hostInfo?.isSystem ?? false) || hostInfo?.serviceStatus == 'running';
    final relayOn = hostInfo?.relayConnected ?? false;
    final hasPin = hostInfo?.hasPassword ?? false;
    final activeClients = hostInfo?.activeClients ?? 0;

    final roleBadge = _roleNavBadge(identity);

    return Container(
      width: 264,
      decoration: const BoxDecoration(
        color: Obsidian.sidebar,
        border: Border(right: BorderSide(color: Obsidian.border)),
      ),
      padding: const EdgeInsets.all(14),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // Tarjeta fija: Este equipo
          Container(
            decoration: BoxDecoration(
              color: Obsidian.card,
              borderRadius: BorderRadius.circular(12),
              border: Border.all(color: Obsidian.border),
              boxShadow: Obsidian.shadowCard,
            ),
            clipBehavior: Clip.antiAlias,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                // Línea sutil de brillo cobalt superior
                Container(
                  height: 1.5,
                  decoration: BoxDecoration(
                    gradient: LinearGradient(
                      colors: [
                        const Color(0x002F81F7),
                        Obsidian.a(Obsidian.cobalt, 0.48),
                        const Color(0x002F81F7),
                      ],
                    ),
                  ),
                ),
                Padding(
                  padding: const EdgeInsets.all(14),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Row(
                        mainAxisAlignment: MainAxisAlignment.spaceBetween,
                        children: [
                          Text(
                            'ESTE EQUIPO',
                            style: Obsidian.ui(
                              size: 11,
                              weight: FontWeight.w600,
                              color: Obsidian.textMuted,
                              letterSpacing: 0.7,
                            ),
                          ),
                          Container(
                            padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
                            decoration: BoxDecoration(
                              color: isOnline
                                  ? Obsidian.a(Obsidian.emerald, 0.15)
                                  : Obsidian.elevated,
                              borderRadius: BorderRadius.circular(999),
                              border: Border.all(
                                color: isOnline
                                    ? Obsidian.a(Obsidian.emerald, 0.30)
                                    : Obsidian.borderSoft,
                              ),
                            ),
                            child: Row(
                              mainAxisSize: MainAxisSize.min,
                              children: [
                                Container(
                                  width: 6,
                                  height: 6,
                                  decoration: BoxDecoration(
                                    color: isOnline ? Obsidian.emerald : Obsidian.textDim,
                                    shape: BoxShape.circle,
                                  ),
                                ),
                                const SizedBox(width: 6),
                                Text(
                                  isOnline ? 'En línea' : 'Detenido',
                                  style: Obsidian.ui(
                                    size: 11,
                                    weight: FontWeight.w500,
                                    color: isOnline ? Obsidian.emeraldLight : Obsidian.textMuted,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 10),

                      // ID Monoespaciado + botón copiar
                      Container(
                        padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
                        decoration: BoxDecoration(
                          color: Obsidian.canvas,
                          borderRadius: BorderRadius.circular(8),
                          border: Border.all(color: Obsidian.border),
                        ),
                        child: Row(
                          mainAxisAlignment: MainAxisAlignment.spaceBetween,
                          children: [
                            Expanded(
                              child: SelectableText(
                                (hostInfo?.formattedId.isNotEmpty ?? false)
                                    ? hostInfo!.formattedId
                                    : '--- --- ---',
                                style: Obsidian.mono(
                                  size: 18,
                                  weight: FontWeight.w700,
                                  color: Obsidian.textStrong,
                                  letterSpacing: 1.2,
                                ),
                              ),
                            ),
                            Tooltip(
                              message: 'Copiar ID de este equipo',
                              child: MouseRegion(
                                cursor: SystemMouseCursors.click,
                                child: GestureDetector(
                                  onTap: onCopyId,
                                  child: Container(
                                    padding: const EdgeInsets.all(6),
                                    decoration: BoxDecoration(
                                      color: Obsidian.elevated,
                                      borderRadius: BorderRadius.circular(6),
                                    ),
                                    child: Icon(
                                      copiedId ? LucideIcons.check : LucideIcons.copy,
                                      size: 14,
                                      color: copiedId ? Obsidian.emerald : Obsidian.textSoft,
                                    ),
                                  ),
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),
                      const SizedBox(height: 12),

                      // Insignias de estado del host
                      Wrap(
                        spacing: 6,
                        runSpacing: 6,
                        children: [
                          if (isSystem)
                            _HostBadge(
                              icon: LucideIcons.cpu,
                              label: 'SYSTEM',
                              bg: Obsidian.a(Obsidian.cobalt, 0.15),
                              fg: Obsidian.cobaltLight,
                              border: Obsidian.a(Obsidian.cobalt, 0.25),
                            ),
                          if (relayOn)
                            _HostBadge(
                              icon: LucideIcons.wifi,
                              label: 'Relay E2E',
                              bg: Obsidian.a(Obsidian.emerald, 0.12),
                              fg: Obsidian.emeraldLight,
                              border: Obsidian.a(Obsidian.emerald, 0.25),
                            ),
                          if (hasPin)
                            _HostBadge(
                              icon: LucideIcons.lock,
                              label: 'PIN',
                              bg: Obsidian.a(Obsidian.amber, 0.12),
                              fg: Obsidian.amberLight,
                              border: Obsidian.a(Obsidian.amber, 0.25),
                            ),
                          if (activeClients > 0)
                            _HostBadge(
                              icon: LucideIcons.users,
                              label: '$activeClients conectado${activeClients > 1 ? 's' : ''}',
                              bg: Obsidian.a(Obsidian.danger, 0.15),
                              fg: Obsidian.dangerLight,
                              border: Obsidian.a(Obsidian.danger, 0.25),
                            ),
                        ],
                      ),

                      if (hostInfo?.serviceNeedsUpdate ?? false) ...[
                        const SizedBox(height: 10),
                        _CtaSidebarButton(
                          label: 'Servicio SYSTEM requiere actualización →',
                          bg: Obsidian.a(Obsidian.amber, 0.10),
                          border: Obsidian.a(Obsidian.amber, 0.25),
                          fg: Obsidian.amberLight,
                          onTap: () => onSelectSection(NavSection.settings),
                        ),
                      ],

                      if (installStatus != null && !installStatus!.runningFromInstalled) ...[
                        const SizedBox(height: 10),
                        _CtaSidebarButton(
                          icon: LucideIcons.download,
                          label: installStatus!.installed
                              ? 'Abrir versión instalada'
                              : 'Instalar en Windows',
                          trailing: '→',
                          bg: Obsidian.a(Obsidian.cobalt, 0.12),
                          border: Obsidian.a(Obsidian.cobalt, 0.30),
                          fg: Obsidian.cobaltLight,
                          onTap: () => onSelectSection(NavSection.settings),
                        ),
                      ],
                    ],
                  ),
                ),
              ],
            ),
          ),

          const SizedBox(height: 16),

          // Navegación vertical
          _NavItemButton(
            icon: LucideIcons.monitor,
            label: 'Equipos',
            active: activeSection == NavSection.hosts,
            onTap: () => onSelectSection(NavSection.hosts),
          ),
          const SizedBox(height: 4),
          _NavItemButton(
            icon: LucideIcons.shieldCheck,
            label: 'Roles y Accesos',
            active: activeSection == NavSection.access,
            onTap: () => onSelectSection(NavSection.access),
            badge: roleBadge,
          ),
          const SizedBox(height: 4),
          _NavItemButton(
            icon: LucideIcons.settings,
            label: 'Ajustes',
            active: activeSection == NavSection.settings,
            onTap: () => onSelectSection(NavSection.settings),
          ),

          const Spacer(),

          // Pie de barra lateral: versión, actualizador y E2E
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
                    Text(
                      'RandyDesk v${settings?.version ?? '1.0.0'}',
                      style: Obsidian.ui(size: 12, weight: FontWeight.w500, color: Obsidian.textSoft),
                    ),
                    Tooltip(
                      message: 'Cifrado de extremo a extremo X25519 + ChaCha20-Poly1305',
                      child: Container(
                        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                        decoration: BoxDecoration(
                          color: Obsidian.a(Obsidian.emerald, 0.10),
                          borderRadius: BorderRadius.circular(4),
                          border: Border.all(color: Obsidian.a(Obsidian.emerald, 0.25)),
                        ),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            const Icon(LucideIcons.lock, size: 10, color: Obsidian.emeraldLight),
                            const SizedBox(width: 4),
                            Text(
                              'E2E',
                              style: Obsidian.mono(
                                size: 10,
                                weight: FontWeight.w600,
                                color: Obsidian.emeraldLight,
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 8),
                _buildUpdateControl(),
              ],
            ),
          ),
        ],
      ),
    );
  }

  Widget _roleNavBadge(AccessIdentityDto? id) {
    final String text;
    final Color bg;
    final Color fg;
    final Color border;
    if (id == null || !id.authenticated || id.revoked || id.role == null) {
      text = 'SIN CLAVE';
      bg = Obsidian.elevated;
      fg = Obsidian.textMuted;
      border = Obsidian.borderSoft;
    } else if (id.role == 'senior') {
      text = 'SENIOR';
      bg = Obsidian.a(Obsidian.cobalt, 0.15);
      fg = Obsidian.cobaltLight;
      border = Obsidian.a(Obsidian.cobalt, 0.30);
    } else {
      text = 'JUNIOR';
      bg = Obsidian.a(Obsidian.emerald, 0.15);
      fg = Obsidian.emeraldLight;
      border = Obsidian.a(Obsidian.emerald, 0.30);
    }
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
      decoration: BoxDecoration(
        color: bg,
        borderRadius: BorderRadius.circular(4),
        border: Border.all(color: border),
      ),
      child: Text(
        text,
        style: Obsidian.ui(size: 10, weight: FontWeight.w600, color: fg, letterSpacing: 0.4),
      ),
    );
  }

  Widget _buildUpdateControl() {
    final u = updateState;
    if (u == null || u.kind == 'idle' || u.kind == 'up_to_date') {
      return MouseRegion(
        cursor: SystemMouseCursors.click,
        child: GestureDetector(
          onTap: onCheckUpdate,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Icon(LucideIcons.refreshCw, size: 12, color: Obsidian.textMuted),
              const SizedBox(width: 6),
              Text(
                u?.kind == 'up_to_date' ? 'Al día' : 'Buscar act.',
                style: Obsidian.ui(size: 11, color: Obsidian.textMuted),
              ),
            ],
          ),
        ),
      );
    }
    if (u.kind == 'checking') {
      return Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          const SizedBox(
            width: 12,
            height: 12,
            child: CircularProgressIndicator(strokeWidth: 1.6, color: Obsidian.cobaltLight),
          ),
          const SizedBox(width: 6),
          Text('Buscando...', style: Obsidian.ui(size: 11, color: Obsidian.cobaltLight)),
        ],
      );
    }
    if (u.kind == 'available') {
      return MouseRegion(
        cursor: SystemMouseCursors.click,
        child: GestureDetector(
          onTap: onApplyUpdate,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Icon(LucideIcons.circleArrowUp, size: 14, color: Obsidian.amber),
              const SizedBox(width: 6),
              Text(
                'Actualizar a v${u.version}',
                style: Obsidian.ui(size: 11, weight: FontWeight.w500, color: Obsidian.amber),
              ),
            ],
          ),
        ),
      );
    }
    if (u.kind == 'downloading' || u.kind == 'applying') {
      return Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          const SizedBox(
            width: 12,
            height: 12,
            child: CircularProgressIndicator(strokeWidth: 1.6, color: Obsidian.cobalt),
          ),
          const SizedBox(width: 6),
          Text(
            u.kind == 'downloading' ? 'Descargando ${u.percent ?? 0}%' : 'Aplicando...',
            style: Obsidian.ui(size: 11, color: Obsidian.cobalt),
          ),
        ],
      );
    }
    return Tooltip(
      message: u.error ?? 'Error al comprobar actualizaciones',
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        child: GestureDetector(
          onTap: onCheckUpdate,
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Icon(LucideIcons.refreshCw, size: 12, color: Obsidian.danger),
              const SizedBox(width: 6),
              Text('Reintentar act.', style: Obsidian.ui(size: 11, color: Obsidian.danger)),
            ],
          ),
        ),
      ),
    );
  }
}

class _HostBadge extends StatelessWidget {
  const _HostBadge({
    required this.icon,
    required this.label,
    required this.bg,
    required this.fg,
    required this.border,
  });

  final IconData icon;
  final String label;
  final Color bg;
  final Color fg;
  final Color border;

  @override
  Widget build(BuildContext context) {
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
      decoration: BoxDecoration(
        color: bg,
        borderRadius: BorderRadius.circular(6),
        border: Border.all(color: border),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 10, color: fg),
          const SizedBox(width: 4),
          Text(label, style: Obsidian.ui(size: 10, weight: FontWeight.w600, color: fg)),
        ],
      ),
    );
  }
}

class _CtaSidebarButton extends StatelessWidget {
  const _CtaSidebarButton({
    this.icon,
    required this.label,
    this.trailing,
    required this.bg,
    required this.border,
    required this.fg,
    required this.onTap,
  });

  final IconData? icon;
  final String label;
  final String? trailing;
  final Color bg;
  final Color border;
  final Color fg;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      child: GestureDetector(
        onTap: onTap,
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 6),
          decoration: BoxDecoration(
            color: bg,
            borderRadius: BorderRadius.circular(6),
            border: Border.all(color: border),
          ),
          child: Row(
            mainAxisAlignment: MainAxisAlignment.spaceBetween,
            children: [
              Expanded(
                child: Row(
                  children: [
                    if (icon != null) ...[
                      Icon(icon, size: 12, color: fg),
                      const SizedBox(width: 6),
                    ],
                    Expanded(
                      child: Text(
                        label,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: Obsidian.ui(size: 11, weight: FontWeight.w500, color: fg),
                      ),
                    ),
                  ],
                ),
              ),
              if (trailing != null) Text(trailing!, style: Obsidian.ui(size: 11, color: fg)),
            ],
          ),
        ),
      ),
    );
  }
}

class _NavItemButton extends StatefulWidget {
  const _NavItemButton({
    required this.icon,
    required this.label,
    required this.active,
    required this.onTap,
    this.badge,
  });

  final IconData icon;
  final String label;
  final bool active;
  final VoidCallback onTap;
  final Widget? badge;

  @override
  State<_NavItemButton> createState() => _NavItemButtonState();
}

class _NavItemButtonState extends State<_NavItemButton> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.onTap,
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
          decoration: BoxDecoration(
            color: widget.active
                ? Obsidian.elevated
                : (_hovered ? Obsidian.card : const Color(0x00000000)),
            borderRadius: BorderRadius.circular(8),
            border: Border.all(
              color: widget.active ? Obsidian.borderStrong : const Color(0x00000000),
            ),
          ),
          child: Row(
            children: [
              Icon(
                widget.icon,
                size: 16,
                color: widget.active ? Obsidian.cobalt : Obsidian.textDim,
              ),
              const SizedBox(width: 10),
              Expanded(
                child: Text(
                  widget.label,
                  style: Obsidian.ui(
                    size: 13,
                    weight: FontWeight.w500,
                    color: widget.active
                        ? Obsidian.textStrong
                        : (_hovered ? Obsidian.text : Obsidian.textMuted),
                  ),
                ),
              ),
              if (widget.badge != null) widget.badge!,
            ],
          ),
        ),
      ),
    );
  }
}
