import 'package:lucide_icons_flutter/lucide_icons.dart';
import 'package:material_ui/material_ui.dart';
import '../models/dtos.dart';
import '../theme/obsidian_theme.dart';
import 'obsidian_primitives.dart';

enum NavSection { hosts, access, settings }

/// Barra lateral izquierda fija Obsidian Pro 2.5 (`248px`): tarjeta Este equipo, navegación y pie.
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
      width: 248,
      decoration: const BoxDecoration(
        color: Obsidian.sidebar,
        border: Border(right: BorderSide(color: Obsidian.border)),
      ),
      padding: const EdgeInsets.all(12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // Tarjeta fija: Este equipo
          ObsidianSurface(
            radius: 12,
            color: Obsidian.card,
            borderColor: Obsidian.border,
            shadows: Obsidian.shadowCard,
            padding: const EdgeInsets.all(13),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    Text(
                      'Este equipo',
                      style: Obsidian.ui(
                        size: 12,
                        weight: FontWeight.w600,
                        color: Obsidian.textSoft,
                      ),
                    ),
                    Container(
                      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 3),
                      decoration: BoxDecoration(
                        color: isOnline
                            ? Obsidian.a(Obsidian.emerald, 0.14)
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
                          ObsidianPulseDot(
                            color: isOnline ? Obsidian.emerald : Obsidian.textDim,
                            size: 6.5,
                            animate: isOnline,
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

                // ID monoespaciado + botón copiar
                Container(
                  padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 8),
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
                            size: 17,
                            weight: FontWeight.w700,
                            color: Obsidian.textStrong,
                            letterSpacing: 1.0,
                          ),
                        ),
                      ),
                      _CopyIdButton(copied: copiedId, onTap: onCopyId),
                    ],
                  ),
                ),

                if (isSystem || relayOn || hasPin || activeClients > 0) ...[
                  const SizedBox(height: 10),
                  Wrap(
                    spacing: 6,
                    runSpacing: 6,
                    children: [
                      if (isSystem)
                        _HostBadge(
                          icon: LucideIcons.cpu,
                          label: 'SYSTEM',
                          bg: Obsidian.a(Obsidian.cobalt, 0.14),
                          fg: Obsidian.cobaltLight,
                          border: Obsidian.a(Obsidian.cobalt, 0.26),
                        ),
                      if (relayOn)
                        _HostBadge(
                          icon: LucideIcons.wifi,
                          label: 'Relay E2E',
                          bg: Obsidian.a(Obsidian.emerald, 0.12),
                          fg: Obsidian.emeraldLight,
                          border: Obsidian.a(Obsidian.emerald, 0.26),
                        ),
                      if (hasPin)
                        _HostBadge(
                          icon: LucideIcons.lock,
                          label: 'PIN',
                          bg: Obsidian.a(Obsidian.amber, 0.12),
                          fg: Obsidian.amberLight,
                          border: Obsidian.a(Obsidian.amber, 0.26),
                        ),
                      if (activeClients > 0)
                        _HostBadge(
                          icon: LucideIcons.users,
                          label: '$activeClients conectado${activeClients > 1 ? 's' : ''}',
                          bg: Obsidian.a(Obsidian.danger, 0.14),
                          fg: Obsidian.dangerLight,
                          border: Obsidian.a(Obsidian.danger, 0.26),
                        ),
                    ],
                  ),
                ],

                if (hostInfo?.serviceNeedsUpdate ?? false) ...[
                  const SizedBox(height: 10),
                  _CtaSidebarButton(
                    icon: LucideIcons.refreshCw,
                    label: 'Actualizar servicio SYSTEM',
                    bg: Obsidian.a(Obsidian.amber, 0.10),
                    border: Obsidian.a(Obsidian.amber, 0.28),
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
                    bg: Obsidian.a(Obsidian.cobalt, 0.12),
                    border: Obsidian.a(Obsidian.cobalt, 0.30),
                    fg: Obsidian.cobaltLight,
                    onTap: () => onSelectSection(NavSection.settings),
                  ),
                ],
              ],
            ),
          ),

          const SizedBox(height: 14),

          // Navegación vertical con barra izquierda Cobalt 3px en sección activa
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

          // Pie de barra lateral: versión, cifrado E2E y actualizador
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
                      'RandyDesk v${settings?.version ?? '2.0.3'}',
                      style: Obsidian.mono(
                        size: 11.5,
                        weight: FontWeight.w500,
                        color: Obsidian.textSoft,
                      ),
                    ),
                    Tooltip(
                      message: 'Cifrado de extremo a extremo X25519 + ChaCha20-Poly1305',
                      child: Container(
                        padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
                        decoration: BoxDecoration(
                          color: Obsidian.a(Obsidian.emerald, 0.10),
                          borderRadius: BorderRadius.circular(5),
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
      final revoked = id?.revoked ?? false;
      text = revoked ? 'Revocada' : 'Sin clave';
      bg = revoked ? Obsidian.a(Obsidian.danger, 0.14) : Obsidian.elevated;
      fg = revoked ? Obsidian.dangerLight : Obsidian.textMuted;
      border = revoked ? Obsidian.a(Obsidian.danger, 0.30) : Obsidian.borderSoft;
    } else if (id.role == 'senior') {
      text = 'Senior';
      bg = Obsidian.a(Obsidian.cobalt, 0.14);
      fg = Obsidian.cobaltLight;
      border = Obsidian.a(Obsidian.cobalt, 0.30);
    } else {
      text = 'Junior';
      bg = Obsidian.a(Obsidian.emerald, 0.14);
      fg = Obsidian.emeraldLight;
      border = Obsidian.a(Obsidian.emerald, 0.30);
    }
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 2),
      decoration: BoxDecoration(
        color: bg,
        borderRadius: BorderRadius.circular(5),
        border: Border.all(color: border),
      ),
      child: Text(
        text,
        style: Obsidian.ui(size: 10.5, weight: FontWeight.w600, color: fg),
      ),
    );
  }

  Widget _buildUpdateControl() {
    final u = updateState;
    if (u == null || u.kind == 'idle' || u.kind == 'up_to_date') {
      return _UpdateFooterAction(
        icon: LucideIcons.refreshCw,
        label: u?.kind == 'up_to_date' ? 'Actualizado al día' : 'Buscar actualizaciones',
        color: Obsidian.textMuted,
        hoverColor: Obsidian.textSoft,
        onTap: onCheckUpdate,
      );
    }
    if (u.kind == 'checking') {
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 3),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            const SizedBox(
              width: 12,
              height: 12,
              child: CircularProgressIndicator(strokeWidth: 1.6, color: Obsidian.cobaltLight),
            ),
            const SizedBox(width: 7),
            Text('Buscando actualizaciones...', style: Obsidian.ui(size: 11.5, color: Obsidian.cobaltLight)),
          ],
        ),
      );
    }
    if (u.kind == 'available') {
      return _CtaSidebarButton(
        icon: LucideIcons.circleArrowUp,
        label: 'Actualizar a v${u.version}',
        bg: Obsidian.a(Obsidian.amber, 0.12),
        border: Obsidian.a(Obsidian.amber, 0.30),
        fg: Obsidian.amberLight,
        onTap: onApplyUpdate,
      );
    }
    if (u.kind == 'downloading' || u.kind == 'applying') {
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 3),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            const SizedBox(
              width: 12,
              height: 12,
              child: CircularProgressIndicator(strokeWidth: 1.6, color: Obsidian.cobalt),
            ),
            const SizedBox(width: 7),
            Text(
              u.kind == 'downloading' ? 'Descargando ${u.percent ?? 0}%' : 'Aplicando actualización...',
              style: Obsidian.mono(size: 11, color: Obsidian.cobaltLight),
            ),
          ],
        ),
      );
    }
    return Tooltip(
      message: u.error ?? 'Error al comprobar actualizaciones',
      child: _UpdateFooterAction(
        icon: LucideIcons.refreshCw,
        label: 'Reintentar actualización',
        color: Obsidian.dangerLight,
        hoverColor: Obsidian.danger,
        onTap: onCheckUpdate,
      ),
    );
  }
}

class _CopyIdButton extends StatefulWidget {
  const _CopyIdButton({required this.copied, required this.onTap});
  final bool copied;
  final VoidCallback onTap;

  @override
  State<_CopyIdButton> createState() => _CopyIdButtonState();
}

class _CopyIdButtonState extends State<_CopyIdButton> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    return Tooltip(
      message: 'Copiar ID de este equipo',
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => setState(() => _hovered = true),
        onExit: (_) => setState(() => _hovered = false),
        child: GestureDetector(
          onTap: widget.onTap,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 120),
            padding: const EdgeInsets.all(6),
            decoration: BoxDecoration(
              color: _hovered ? Obsidian.elevatedHover : Obsidian.elevated,
              borderRadius: BorderRadius.circular(6),
              border: Border.all(
                color: widget.copied
                    ? Obsidian.a(Obsidian.emerald, 0.45)
                    : (_hovered ? Obsidian.borderStrong : Obsidian.border),
              ),
            ),
            child: Icon(
              widget.copied ? LucideIcons.check : LucideIcons.copy,
              size: 13.5,
              color: widget.copied
                  ? Obsidian.emeraldLight
                  : (_hovered ? Obsidian.textStrong : Obsidian.textSoft),
            ),
          ),
        ),
      ),
    );
  }
}

class _UpdateFooterAction extends StatefulWidget {
  const _UpdateFooterAction({
    required this.icon,
    required this.label,
    required this.color,
    required this.hoverColor,
    required this.onTap,
  });

  final IconData icon;
  final String label;
  final Color color;
  final Color hoverColor;
  final VoidCallback onTap;

  @override
  State<_UpdateFooterAction> createState() => _UpdateFooterActionState();
}

class _UpdateFooterActionState extends State<_UpdateFooterAction> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final c = _hovered ? widget.hoverColor : widget.color;
    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: GestureDetector(
        onTap: widget.onTap,
        child: AnimatedContainer(
          duration: const Duration(milliseconds: 120),
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 5),
          decoration: BoxDecoration(
            color: _hovered ? Obsidian.card : const Color(0x00000000),
            borderRadius: BorderRadius.circular(6),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              Icon(widget.icon, size: 12, color: c),
              const SizedBox(width: 7),
              Flexible(
                child: Text(
                  widget.label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Obsidian.ui(size: 11.5, color: c),
                ),
              ),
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
      padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 3),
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
          Text(label, style: Obsidian.ui(size: 10.5, weight: FontWeight.w600, color: fg)),
        ],
      ),
    );
  }
}

class _CtaSidebarButton extends StatefulWidget {
  const _CtaSidebarButton({
    this.icon,
    required this.label,
    required this.bg,
    required this.border,
    required this.fg,
    required this.onTap,
  });

  final IconData? icon;
  final String label;
  final Color bg;
  final Color border;
  final Color fg;
  final VoidCallback onTap;

  @override
  State<_CtaSidebarButton> createState() => _CtaSidebarButtonState();
}

class _CtaSidebarButtonState extends State<_CtaSidebarButton> {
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
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 7),
          decoration: BoxDecoration(
            color: _hovered ? Obsidian.a(widget.fg, 0.16) : widget.bg,
            borderRadius: BorderRadius.circular(7),
            border: Border.all(
              color: _hovered ? Obsidian.a(widget.fg, 0.45) : widget.border,
            ),
          ),
          child: Row(
            children: [
              if (widget.icon != null) ...[
                Icon(widget.icon, size: 12.5, color: widget.fg),
                const SizedBox(width: 7),
              ],
              Expanded(
                child: Text(
                  widget.label,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: Obsidian.ui(size: 11.5, weight: FontWeight.w500, color: widget.fg),
                ),
              ),
              Icon(LucideIcons.chevronRight, size: 13, color: Obsidian.a(widget.fg, 0.78)),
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
        child: Stack(
          alignment: Alignment.centerLeft,
          children: [
            AnimatedContainer(
              duration: const Duration(milliseconds: 130),
              padding: const EdgeInsets.only(left: 13, right: 10, top: 9, bottom: 9),
              decoration: BoxDecoration(
                color: widget.active
                    ? Obsidian.elevated
                    : (_hovered ? Obsidian.card : const Color(0x00000000)),
                borderRadius: BorderRadius.circular(8),
                border: Border.all(
                  color: widget.active
                      ? Obsidian.borderSoft
                      : (_hovered ? Obsidian.border : const Color(0x00000000)),
                ),
              ),
              child: Row(
                children: [
                  Icon(
                    widget.icon,
                    size: 15.5,
                    color: widget.active
                        ? Obsidian.cobaltLight
                        : (_hovered ? Obsidian.textSoft : Obsidian.textDim),
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: Text(
                      widget.label,
                      style: Obsidian.ui(
                        size: 13,
                        weight: widget.active ? FontWeight.w600 : FontWeight.w500,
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
            // Barra vertical izquierda Cobalt (3px) en la sección activa
            Positioned(
              left: 0,
              child: AnimatedContainer(
                duration: const Duration(milliseconds: 150),
                curve: Curves.easeOutCubic,
                width: 3,
                height: widget.active ? 20 : 0,
                decoration: BoxDecoration(
                  color: Obsidian.cobalt,
                  borderRadius: BorderRadius.circular(999),
                  boxShadow: widget.active
                      ? const [BoxShadow(color: Obsidian.cobaltGlow, blurRadius: 8)]
                      : null,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}
