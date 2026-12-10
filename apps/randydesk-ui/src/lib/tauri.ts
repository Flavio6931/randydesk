import { Channel, invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import type {
  AccessIdentity,
  AccessPolicy,
  AccessRole,
  AdminCreateUserResult,
  AdminListUsersResult,
  AppSettings,
  CodecKind,
  HostChatMessage,
  HostInfo,
  InstallStatus,
  ManagedUser,
  RemoteFileEntry,
  SavedHost,
  SaveRelayResult,
  ServerUsage,
  SessionPasteNotice,
  SessionState,
  SpecialAction,
  UpdateState,
} from '../types/randydesk';
import { formatAddress, normalizeAddress } from './format';

/** Detecta si la app corre dentro del WebView nativo de Tauri v2. */
export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

// ============================================================================
// Estado mock realista para previsualización en navegador sin Tauri
// ============================================================================
interface MockStore {
  hostInfo: HostInfo;
  hosts: SavedHost[];
  settings: AppSettings;
  identity: AccessIdentity;
  users: ManagedUser[];
  policy: AccessPolicy;
  updateState: UpdateState;
  hostChatMessages: HostChatMessage[];
  hostChatSeq: number;
  sessionChatSeq: number;
  hostChatListeners: Set<(msg: HostChatMessage) => void>;
  sessions: Map<
    string,
    {
      state: SessionState;
      timer: number | null;
      frameTick: number;
    }
  >;
}

const mockStore: MockStore = {
  hostInfo: {
    running: true,
    host_id: '482910374',
    formatted_id: '482 910 374',
    port: 21118,
    lan_ip: '192.168.1.42',
    tailscale_ip: '100.84.12.9',
    relay_url: 'wss://randydesk-relay.copiaste2024.workers.dev',
    relay_connected: true,
    fingerprint_sha256: 'a9:4f:1c:88:e2:0b:73:d1:5e:44:9a:10:6c:2b:ff:30',
    active_clients: 0,
    has_password: true,
    is_elevated: true,
    is_system: true,
    service_status: 'running',
    service_on_demand: true,
    service_needs_update: false,
    status_msg: 'Servicio SYSTEM activo bajo demanda',
  },
  hosts: [
    {
      id: 'h-1',
      name: 'Workstation Diseño',
      address: '719402815',
      display_address: '719 402 815',
      favorite: true,
      color_idx: 0,
      last_connected: Math.floor(Date.now() / 1000) - 900,
      codec: 'H264',
      quality: 80,
      fps: 60,
      thumbnail_data_url: null,
    },
    {
      id: 'h-2',
      name: 'Servidor Laboratorio',
      address: '192.168.1.120',
      display_address: '192.168.1.120',
      favorite: true,
      color_idx: 1,
      last_connected: Math.floor(Date.now() / 1000) - 7200,
      codec: 'H264',
      quality: 75,
      fps: 30,
      thumbnail_data_url: null,
    },
    {
      id: 'h-3',
      name: 'Laptop Soporte Norte',
      address: '305881249',
      display_address: '305 881 249',
      favorite: false,
      color_idx: 2,
      last_connected: Math.floor(Date.now() / 1000) - 86400,
      codec: 'Jpeg',
      quality: 70,
      fps: 30,
      thumbnail_data_url: null,
    },
  ],
  settings: {
    relay_url: 'wss://randydesk-relay.copiaste2024.workers.dev',
    relay_disabled: false,
    default_relay_url: 'wss://randydesk-relay.copiaste2024.workers.dev',
    version: '1.0.0',
    minimize_to_tray: false,
  },
  identity: {
    authenticated: true,
    revoked: false,
    role: 'senior',
    label: 'Administrador Demo',
    can_control: true,
    is_senior: true,
    require_client_auth: false,
    require_host_auth: false,
    has_saved_key: true,
  },
  users: [
    {
      id: 'u-1',
      label: 'Senior Principal',
      role: 'senior',
      active: true,
      last_used_at: Math.floor(Date.now() / 1000) - 180,
      protected: true,
    },
    {
      id: 'u-2',
      label: 'Soporte Nivel 1',
      role: 'junior',
      active: true,
      last_used_at: Math.floor(Date.now() / 1000) - 5400,
      protected: false,
    },
  ],
  policy: {
    require_client_auth: false,
    require_host_auth: false,
  },
  updateState: {
    kind: 'up_to_date',
    version: '1.0.0',
    mandatory: false,
  },
  hostChatMessages: [],
  hostChatSeq: 1,
  sessionChatSeq: 1,
  hostChatListeners: new Set(),
  sessions: new Map(),
};

/** Genera un frame binario sintético (24B header LE + RGBA) para el modo mock. */
function buildMockFrame(w: number, h: number, tick: number): ArrayBuffer {
  const buf = new ArrayBuffer(24 + w * h * 4);
  const dv = new DataView(buf);
  dv.setUint32(0, w, true);
  dv.setUint32(4, h, true);
  dv.setUint32(8, 0, true);
  dv.setUint32(12, 0, true);
  dv.setUint32(16, w, true);
  dv.setUint32(20, h, true);

  const px = new Uint8Array(buf, 24);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const idx = (y * w + x) * 4;
      const wave = Math.sin((x + tick * 6) * 0.015) * 14;
      px[idx] = Math.max(11, Math.min(255, 16 + Math.floor((x / w) * 28 + wave)));
      px[idx + 1] = Math.max(13, Math.min(255, 22 + Math.floor((y / h) * 34)));
      px[idx + 2] = Math.max(20, Math.min(255, 42 + Math.floor((x / w) * 60)));
      px[idx + 3] = 255;
    }
  }
  return buf;
}

// ============================================================================
// Controles de ventana Tauri v2
// ============================================================================
export const windowApi = {
  async minimize(): Promise<void> {
    if (!isTauriRuntime()) return;
    await getCurrentWindow().minimize();
  },
  async toggleMaximize(): Promise<boolean> {
    if (!isTauriRuntime()) return false;
    const win = getCurrentWindow();
    await win.toggleMaximize();
    return win.isMaximized();
  },
  async isMaximized(): Promise<boolean> {
    if (!isTauriRuntime()) return false;
    return getCurrentWindow().isMaximized();
  },
  async close(): Promise<void> {
    if (!isTauriRuntime()) return;
    await getCurrentWindow().close();
  },
  async setFullscreen(fullscreen: boolean): Promise<void> {
    if (!isTauriRuntime()) {
      if (fullscreen && document.documentElement.requestFullscreen) {
        await document.documentElement.requestFullscreen().catch(() => {});
      } else if (!fullscreen && document.fullscreenElement) {
        await document.exitFullscreen().catch(() => {});
      }
      return;
    }
    await getCurrentWindow().setFullscreen(fullscreen);
  },
};

// ============================================================================
// Host / Servicio Windows SYSTEM
// ============================================================================
export async function getHostInfo(): Promise<HostInfo> {
  if (!isTauriRuntime()) return { ...mockStore.hostInfo };
  return invoke<HostInfo>('get_host_info');
}

export async function copyText(text: string): Promise<void> {
  if (!isTauriRuntime()) {
    await navigator.clipboard?.writeText(text).catch(() => {});
    return;
  }
  return invoke<void>('copy_text', { text });
}

export async function setHostPassword(password: string): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.hostInfo.has_password = password.trim().length > 0;
    return;
  }
  return invoke<void>('set_host_password', { password });
}

export async function setHostPort(port: number): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.hostInfo.port = port;
    return;
  }
  return invoke<void>('set_host_port', { port });
}

export async function toggleHostRunning(run: boolean): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.hostInfo.running = run;
    mockStore.hostInfo.status_msg = run ? 'Escuchando conexiones' : 'Recepción detenida';
    return;
  }
  return invoke<void>('toggle_host_running', { run });
}

export async function installOrUpdateService(): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.hostInfo.service_status = 'running';
    mockStore.hostInfo.service_needs_update = false;
    mockStore.hostInfo.is_system = true;
    return;
  }
  return invoke<void>('install_or_update_service');
}

export async function startSystemService(): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.hostInfo.service_status = 'running';
    mockStore.hostInfo.running = true;
    return;
  }
  return invoke<void>('start_system_service');
}

export async function uninstallSystemService(): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.hostInfo.service_status = 'not_installed';
    mockStore.hostInfo.is_system = false;
    return;
  }
  return invoke<void>('uninstall_system_service');
}

export async function relaunchAsAdmin(): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.hostInfo.is_elevated = true;
    return;
  }
  return invoke<void>('relaunch_as_admin');
}

export async function getInstallStatus(): Promise<InstallStatus> {
  if (!isTauriRuntime()) {
    return {
      installed: false,
      running_from_installed: false,
      install_path: 'C:\\Program Files\\RandyDesk\\RandyDesk.exe',
      installed_version: null,
      start_menu_shortcut: false,
      desktop_shortcut: false,
    };
  }
  return invoke<InstallStatus>('get_install_status');
}

export async function installAppToWindows(): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('install_app_to_windows');
}

export async function uninstallAppFromWindows(): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('uninstall_app_from_windows');
}

// ============================================================================
// Equipos guardados & Presencia
// ============================================================================
export async function listHosts(): Promise<SavedHost[]> {
  if (!isTauriRuntime()) return mockStore.hosts.map((h) => ({ ...h }));
  return invoke<SavedHost[]>('list_hosts');
}

export async function saveHost(params: {
  id?: string | null;
  name: string;
  address: string;
  color_idx: number;
}): Promise<void> {
  if (!isTauriRuntime()) {
    const cleanAddr = normalizeAddress(params.address);
    const existingIdx = mockStore.hosts.findIndex(
      (h) => (params.id && h.id === params.id) || h.address === cleanAddr
    );
    if (existingIdx >= 0) {
      mockStore.hosts[existingIdx] = {
        ...mockStore.hosts[existingIdx],
        name: params.name.trim(),
        address: cleanAddr,
        display_address: formatAddress(cleanAddr),
        color_idx: params.color_idx,
      };
    } else {
      mockStore.hosts.unshift({
        id: `h-${Date.now()}`,
        name: params.name.trim(),
        address: cleanAddr,
        display_address: formatAddress(cleanAddr),
        favorite: false,
        color_idx: params.color_idx,
        last_connected: 0,
        codec: 'H264',
        quality: 80,
        fps: 60,
        thumbnail_data_url: null,
      });
    }
    return;
  }
  return invoke<void>('save_host', {
    id: params.id ?? null,
    name: params.name,
    address: params.address,
    colorIdx: params.color_idx,
  });
}

export async function deleteHost(address: string): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.hosts = mockStore.hosts.filter((h) => h.address !== address);
    return;
  }
  return invoke<void>('delete_host', { address });
}

export async function toggleFavorite(address: string): Promise<void> {
  if (!isTauriRuntime()) {
    const target = mockStore.hosts.find((h) => h.address === address);
    if (target) target.favorite = !target.favorite;
    return;
  }
  return invoke<void>('toggle_favorite', { address });
}

export async function getPresence(addresses: string[]): Promise<Record<string, boolean>> {
  if (addresses.length === 0) return {};
  if (!isTauriRuntime()) {
    const map: Record<string, boolean> = {};
    addresses.forEach((a, i) => {
      map[a] = i % 2 === 0;
    });
    return map;
  }
  return invoke<Record<string, boolean>>('get_presence', { addresses });
}

// ============================================================================
// Ajustes & Servidor Relay
// ============================================================================
export async function getSettings(): Promise<AppSettings> {
  if (!isTauriRuntime()) return { ...mockStore.settings };
  return invoke<AppSettings>('get_settings');
}

export async function saveRelayUrl(relayUrl: string): Promise<SaveRelayResult> {
  if (!isTauriRuntime()) {
    const clean = relayUrl.trim();
    const disabled = clean.length === 0;
    mockStore.settings.relay_url = clean;
    mockStore.settings.relay_disabled = disabled;
    mockStore.hostInfo.relay_url = disabled ? null : clean;
    mockStore.hostInfo.relay_connected = !disabled;
    return {
      message: disabled
        ? 'Relay desactivado (solo modo LAN / P2P).'
        : 'Servidor Relay actualizado y reconectado.',
      relay_disabled: disabled,
      relay_url: clean,
    };
  }
  return invoke<SaveRelayResult>('save_relay_url', { relayUrl });
}

/** Activa o desactiva ocultar la ventana en la bandeja del sistema al pulsar cerrar (X). */
export async function setMinimizeToTray(enabled: boolean): Promise<boolean> {
  if (!isTauriRuntime()) {
    mockStore.settings.minimize_to_tray = enabled;
    return enabled;
  }
  return invoke<boolean>('set_minimize_to_tray', { enabled });
}

/** Oculta inmediatamente la ventana principal en la bandeja del sistema (ícono R). */
export async function hideToTray(): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('hide_to_tray');
}

// ============================================================================
// Roles y Accesos (Cloudflare AccessControlDO)
// ============================================================================
export async function getAccessMe(): Promise<AccessIdentity> {
  if (!isTauriRuntime()) return { ...mockStore.identity };
  return invoke<AccessIdentity>('get_access_me');
}

/** Inicia sesión con usuario y contraseña contra Cloudflare AccessControlDO. */
export async function loginAccessCredentials(
  username: string,
  password: string
): Promise<AccessIdentity> {
  if (!isTauriRuntime()) {
    const cleanUser = username.trim();
    const cleanPass = password.trim();
    if (!cleanUser || !cleanPass) {
      throw new Error('Ingresa usuario y contraseña.');
    }
    const matched = mockStore.users.find(
      (u) => u.label.toLowerCase() === cleanUser.toLowerCase()
    );
    if (matched && !matched.active) {
      mockStore.identity = {
        ...mockStore.identity,
        authenticated: false,
        revoked: true,
        role: matched.role,
        label: matched.label,
        can_control: false,
        is_senior: false,
        has_saved_key: false,
      };
      return { ...mockStore.identity };
    }
    const isSenior = matched
      ? matched.role === 'senior'
      : cleanUser.toLowerCase().includes('senior') ||
        cleanUser.toLowerCase().includes('admin');
    mockStore.identity = {
      ...mockStore.identity,
      authenticated: true,
      revoked: false,
      role: isSenior ? 'senior' : 'junior',
      label: matched ? matched.label : cleanUser,
      can_control: true,
      is_senior: isSenior,
      has_saved_key: true,
    };
    return { ...mockStore.identity };
  }
  return invoke<AccessIdentity>('login_access_credentials', { username, password });
}

export async function saveAccessKey(key: string): Promise<AccessIdentity> {
  if (!isTauriRuntime()) {
    const trimmed = key.trim();
    const isJunior = trimmed.toLowerCase().includes('junior');
    mockStore.identity = {
      ...mockStore.identity,
      authenticated: trimmed.length > 0,
      revoked: false,
      role: trimmed.length > 0 ? (isJunior ? 'junior' : 'senior') : null,
      label: trimmed.length > 0 ? (isJunior ? 'Operador Junior' : 'Administrador Senior') : null,
      can_control: trimmed.length > 0,
      is_senior: trimmed.length > 0 && !isJunior,
      has_saved_key: trimmed.length > 0,
    };
    return { ...mockStore.identity };
  }
  return invoke<AccessIdentity>('save_access_key', { key });
}

export async function clearAccessKey(): Promise<AccessIdentity> {
  if (!isTauriRuntime()) {
    mockStore.identity = {
      ...mockStore.identity,
      authenticated: false,
      revoked: false,
      role: null,
      label: null,
      can_control: !mockStore.policy.require_client_auth,
      is_senior: false,
      has_saved_key: false,
    };
    return { ...mockStore.identity };
  }
  return invoke<AccessIdentity>('clear_access_key');
}

export async function adminListUsers(): Promise<AdminListUsersResult> {
  if (!isTauriRuntime()) {
    return {
      users: mockStore.users.map((u) => ({ ...u })),
      policy: { ...mockStore.policy },
    };
  }
  return invoke<AdminListUsersResult>('admin_list_users');
}

export async function adminCreateUser(params: {
  label: string;
  role: AccessRole;
  custom_key?: string | null;
}): Promise<AdminCreateUserResult> {
  if (!isTauriRuntime()) {
    const user: ManagedUser = {
      id: `u-${Date.now()}`,
      label: params.label.trim(),
      role: params.role,
      active: true,
      last_used_at: null,
    };
    mockStore.users.push(user);
    const key =
      params.custom_key?.trim() ||
      `rd_${params.role}_${Math.random().toString(36).slice(2, 12)}`;
    return { user, access_key: key };
  }
  return invoke<AdminCreateUserResult>('admin_create_user', {
    label: params.label,
    role: params.role,
    customKey: params.custom_key ?? null,
  });
}

export async function adminPatchUser(params: {
  id: string;
  active?: boolean | null;
  role?: AccessRole | null;
}): Promise<{ user: ManagedUser }> {
  if (!isTauriRuntime()) {
    const idx = mockStore.users.findIndex((u) => u.id === params.id);
    if (idx >= 0) {
      if (mockStore.users[idx].protected) {
        throw new Error('La cuenta principal está protegida y no puede modificarse.');
      }
      if (typeof params.active === 'boolean') mockStore.users[idx].active = params.active;
      if (params.role) mockStore.users[idx].role = params.role;
      return { user: { ...mockStore.users[idx] } };
    }
    throw new Error('Usuario no encontrado');
  }
  return invoke<{ user: ManagedUser }>('admin_patch_user', {
    id: params.id,
    active: params.active ?? null,
    role: params.role ?? null,
  });
}

export async function adminDeleteUser(id: string): Promise<void> {
  if (!isTauriRuntime()) {
    const target = mockStore.users.find((u) => u.id === id);
    if (target?.protected) {
      throw new Error('La cuenta principal está protegida y no puede eliminarse.');
    }
    mockStore.users = mockStore.users.filter((u) => u.id !== id);
    return;
  }
  return invoke<void>('admin_delete_user', { id });
}

/** Obtiene el consumo diario UTC del servidor Cloudflare Workers / Durable Objects (solo Senior). */
export async function adminGetServerUsage(): Promise<ServerUsage> {
  if (!isTauriRuntime()) {
    const now = new Date();
    const dayUtc = now.toISOString().slice(0, 10);
    const nextMidnightUtc = Date.UTC(
      now.getUTCFullYear(),
      now.getUTCMonth(),
      now.getUTCDate() + 1,
      0,
      0,
      0
    );
    const resetsInSecs = Math.max(0, Math.floor((nextMidnightUtc - now.getTime()) / 1000));
    const workerUsed = 12480;
    const workerLimit = 100000;
    const doUsed = 6940;
    const doLimit = 100000;
    return {
      day_utc: dayUtc,
      resets_in_secs: resetsInSecs,
      worker_requests_used: workerUsed,
      worker_requests_limit: workerLimit,
      worker_requests_remaining: Math.max(0, workerLimit - workerUsed),
      do_requests_used: doUsed,
      do_requests_limit: doLimit,
      do_requests_remaining: Math.max(0, doLimit - doUsed),
      sessions_today: 18,
      relay_bytes_today: 418 * 1024 * 1024,
      active_users: mockStore.users.filter((u) => u.active).length,
      bandwidth_unlimited: true,
    };
  }
  return invoke<ServerUsage>('admin_get_server_usage');
}

export async function adminUpdatePolicy(policy: AccessPolicy): Promise<AccessPolicy> {
  if (!isTauriRuntime()) {
    mockStore.policy = { ...policy };
    mockStore.identity.require_client_auth = policy.require_client_auth;
    mockStore.identity.require_host_auth = policy.require_host_auth;
    return { ...mockStore.policy };
  }
  return invoke<AccessPolicy>('admin_update_policy', {
    requireClientAuth: policy.require_client_auth,
    requireHostAuth: policy.require_host_auth,
  });
}

// ============================================================================
// Actualizador en vivo
// ============================================================================
export async function getUpdateState(): Promise<UpdateState> {
  if (!isTauriRuntime()) return { ...mockStore.updateState };
  return invoke<UpdateState>('get_update_state');
}

export async function checkUpdateNow(silent: boolean): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.updateState = { kind: 'checking', mandatory: false };
    window.setTimeout(() => {
      mockStore.updateState = { kind: 'up_to_date', version: '1.0.0', mandatory: false };
    }, 800);
    return;
  }
  return invoke<void>('check_update_now', { silent });
}

export async function applyUpdateNow(): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.updateState = { kind: 'downloading', version: '1.0.1', percent: 45, mandatory: false };
    window.setTimeout(() => {
      mockStore.updateState = { kind: 'up_to_date', version: '1.0.1', mandatory: false };
    }, 1500);
    return;
  }
  return invoke<void>('apply_update_now');
}

// ============================================================================
// Sesiones Remotas & Transferencia de Archivos
// ============================================================================
export type FramePacket = ArrayBuffer | Uint8Array | number[];

export async function openSession(params: {
  address: string;
  title: string;
  password: string;
  codec: CodecKind;
  quality: number;
  fps: number;
  h264Passthrough?: boolean;
  onFrame: (packet: FramePacket) => void;
}): Promise<{ session_id: string }> {
  if (!isTauriRuntime()) {
    const sessionId = `mock-sess-${Date.now()}`;
    const state: SessionState = {
      status: 'connected',
      host_name: params.title || formatAddress(params.address),
      error: null,
      transport: 'P2P QUIC',
      rtt_ms: 14,
      fps: params.fps,
      width: 640,
      height: 360,
      monitors: [
        { index: 0, name: 'Monitor Principal', width: 1920, height: 1080, primary: true },
        { index: 1, name: 'Monitor Secundario', width: 1920, height: 1080, primary: false },
      ],
      active_monitor: 0,
      cursor: 'default',
      remote_is_system: true,
      remote_is_elevated: true,
      remote_uipi_blocked: false,
      chat_messages: [],
      peer_supports_chat: true,
    };
    const entry = { state, timer: null as number | null, frameTick: 0 };
    entry.timer = window.setInterval(() => {
      entry.frameTick += 1;
      params.onFrame(buildMockFrame(640, 360, entry.frameTick));
    }, 250);
    mockStore.sessions.set(sessionId, entry);
    return { session_id: sessionId };
  }

  const channel = new Channel<ArrayBuffer>();
  channel.onmessage = (packet) => {
    params.onFrame(packet);
  };

  return invoke<{ session_id: string }>('open_session', {
    address: params.address,
    title: params.title,
    password: params.password,
    codec: params.codec,
    quality: params.quality,
    fps: params.fps,
    h264Passthrough: params.h264Passthrough ?? false,
    onFrame: channel,
  });
}

export async function closeSession(sessionId: string): Promise<void> {
  if (!isTauriRuntime()) {
    const entry = mockStore.sessions.get(sessionId);
    if (entry?.timer) window.clearInterval(entry.timer);
    mockStore.sessions.delete(sessionId);
    return;
  }
  return invoke<void>('close_session', { sessionId });
}

export async function getSessionState(sessionId: string): Promise<SessionState> {
  if (!isTauriRuntime()) {
    const entry = mockStore.sessions.get(sessionId);
    if (!entry) {
      return {
        status: 'disconnected',
        host_name: 'Sesión cerrada',
        error: null,
        transport: 'Desconectado',
        rtt_ms: null,
        fps: 0,
        width: 0,
        height: 0,
        monitors: [],
        active_monitor: 0,
        cursor: 'default',
      };
    }
    return {
      ...entry.state,
      chat_messages: entry.state.chat_messages
        ? entry.state.chat_messages.map((m) => ({ ...m }))
        : [],
    };
  }
  return invoke<SessionState>('get_session_state', { sessionId });
}

export async function sendMouseEvent(params: {
  sessionId: string;
  kind: 'move' | 'down' | 'up';
  x: number;
  y: number;
  button: number;
}): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('send_mouse_event', {
    sessionId: params.sessionId,
    kind: params.kind,
    x: params.x,
    y: params.y,
    button: params.button,
  });
}

export async function sendWheelEvent(params: {
  sessionId: string;
  deltaX: number;
  deltaY: number;
}): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('send_wheel_event', {
    sessionId: params.sessionId,
    deltaX: params.deltaX,
    deltaY: params.deltaY,
  });
}

export async function sendKeyEvent(params: {
  sessionId: string;
  code: string;
  key: string;
  down: boolean;
}): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('send_key_event', {
    sessionId: params.sessionId,
    code: params.code,
    key: params.key,
    down: params.down,
  });
}

export async function updateSessionSettings(params: {
  sessionId: string;
  codec: CodecKind;
  quality: number;
  fps: number;
  scalePct: number;
  monitor?: number | null;
  audioEnabled: boolean;
  audioVolume: number;
}): Promise<void> {
  if (!isTauriRuntime()) {
    const entry = mockStore.sessions.get(params.sessionId);
    if (entry && typeof params.monitor === 'number') {
      entry.state.active_monitor = params.monitor;
    }
    return;
  }
  return invoke<void>('update_session_settings', {
    sessionId: params.sessionId,
    codec: params.codec,
    quality: params.quality,
    fps: params.fps,
    scalePct: params.scalePct,
    monitor: params.monitor ?? null,
    audioEnabled: params.audioEnabled,
    audioVolume: params.audioVolume,
  });
}

export async function sendSpecialAction(
  sessionId: string,
  action: SpecialAction
): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('send_special_action', { sessionId, action });
}

/** Activa o desactiva el reenvío directo de H.264 Annex-B hacia WebCodecs GPU. */
export async function setH264Passthrough(
  sessionId: string,
  enabled: boolean
): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('set_h264_passthrough', { sessionId, enabled });
}

/** Activa o desactiva la captura nativa de atajos del SO (Win, Alt+Tab) para una sesión. */
export async function setKeyboardCapture(
  sessionId: string,
  enabled: boolean
): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('set_keyboard_capture', { sessionId, enabled });
}

/** Bloquea o desbloquea el teclado y ratón físico del equipo remoto durante la sesión. */
export async function setBlockRemoteInput(
  sessionId: string,
  enabled: boolean
): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('set_block_remote_input', { sessionId, enabled });
}

/** Solicita al anfitrión remoto iniciar la instalación de RandyDesk como servicio Windows SYSTEM. */
export async function requestRemoteInstall(sessionId: string): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('request_remote_install', { sessionId });
}

export async function listRemoteFiles(
  sessionId: string,
  path: string
): Promise<RemoteFileEntry[]> {
  if (!isTauriRuntime()) {
    const base = path || 'C:\\Users\\Usuario';
    return [
      { name: 'Documentos', path: `${base}\\Documentos`, is_dir: true, size: 0 },
      { name: 'Escritorio', path: `${base}\\Escritorio`, is_dir: true, size: 0 },
      { name: 'reporte-sistema.pdf', path: `${base}\\reporte-sistema.pdf`, is_dir: false, size: 2451200 },
      { name: 'captura-red.log', path: `${base}\\captura-red.log`, is_dir: false, size: 48120 },
    ];
  }
  return invoke<RemoteFileEntry[]>('list_remote_files', { sessionId, path });
}

export async function downloadRemoteFile(
  sessionId: string,
  remotePath: string
): Promise<{ saved_to: string }> {
  if (!isTauriRuntime()) {
    return { saved_to: `C:\\Users\\Descargas\\${remotePath.split(/[\\/]/).pop() ?? 'archivo'}` };
  }
  return invoke<{ saved_to: string }>('download_remote_file', { sessionId, remotePath });
}

export async function uploadRemoteFile(
  sessionId: string,
  remoteDir: string
): Promise<{ uploaded: string }> {
  if (!isTauriRuntime()) {
    return { uploaded: `${remoteDir || 'C:\\'}\\archivo-subido.txt` };
  }
  return invoke<{ uploaded: string }>('upload_remote_file', { sessionId, remoteDir });
}

/** Sube archivos locales arrastrados desde el Explorador de Windows al equipo remoto. */
export async function uploadDroppedFiles(
  sessionId: string,
  localPaths: string[],
  remoteDir?: string,
  dropNorm?: { x: number; y: number } | null
): Promise<string[]> {
  if (!isTauriRuntime()) {
    return localPaths.map((p) => `${remoteDir || 'Escritorio'}\\${p.split(/[\\/]/).pop() ?? 'archivo'}`);
  }
  return invoke<string[]>('upload_dropped_files', {
    sessionId,
    localPaths,
    remoteDir: remoteDir ?? '',
    dropXNorm: dropNorm?.x ?? null,
    dropYNorm: dropNorm?.y ?? null,
  });
}

/** Cancela una transferencia de archivo activa en la sesión remota. */
export async function cancelFileTransfer(
  sessionId: string,
  transferId: number
): Promise<void> {
  if (!isTauriRuntime()) return;
  return invoke<void>('cancel_file_transfer', { sessionId, transferId });
}

export type FileDropEventKind =
  | { type: 'enter'; paths: string[]; position?: { x: number; y: number } }
  | { type: 'over'; position?: { x: number; y: number } }
  | { type: 'drop'; paths: string[]; position?: { x: number; y: number } }
  | { type: 'leave' };

/** Suscribe eventos nativos de arrastrar y soltar archivos sobre la ventana Tauri v2. */
export async function subscribeWindowFileDrop(
  handler: (event: FileDropEventKind) => void
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  const extractPosition = (
    pos?: { x: number; y: number } | null
  ): { x: number; y: number } | undefined => {
    if (!pos || !Number.isFinite(pos.x) || !Number.isFinite(pos.y)) return undefined;
    return { x: pos.x, y: pos.y };
  };
  const unlisten = await getCurrentWindow().onDragDropEvent((ev) => {
    const payload = ev.payload;
    if (payload.type === 'enter') {
      handler({
        type: 'enter',
        paths: payload.paths,
        position: extractPosition(payload.position),
      });
    } else if (payload.type === 'over') {
      handler({
        type: 'over',
        position: extractPosition(payload.position),
      });
    } else if (payload.type === 'drop') {
      handler({
        type: 'drop',
        paths: payload.paths,
        position: extractPosition(payload.position),
      });
    } else {
      handler({ type: 'leave' });
    }
  });
  return unlisten;
}

// ============================================================================
// Chat en vivo Técnico <-> Cliente y avisos de pegado de archivos
// ============================================================================

/** Envía un mensaje de chat al equipo remoto dentro de una sesión activa. */
export async function sendSessionChat(sessionId: string, text: string): Promise<void> {
  if (!isTauriRuntime()) {
    const clean = text.trim();
    if (!clean) return;
    const entry = mockStore.sessions.get(sessionId);
    if (!entry) return;
    const nextMsg = {
      id: mockStore.sessionChatSeq++,
      from_self: true,
      sender: 'Tú',
      text: clean,
      timestamp_unix: Math.floor(Date.now() / 1000),
    };
    entry.state.chat_messages = [...(entry.state.chat_messages ?? []), nextMsg];
    return;
  }
  return invoke<void>('send_session_chat', { sessionId, text });
}

/** Obtiene el historial de mensajes del chat de soporte recibido en este equipo. */
export async function getHostChatMessages(): Promise<HostChatMessage[]> {
  if (!isTauriRuntime()) {
    return mockStore.hostChatMessages.map((m) => ({ ...m }));
  }
  return invoke<HostChatMessage[]>('get_host_chat_messages');
}

/** Envía una respuesta desde este equipo hacia el técnico conectado. */
export async function sendHostChatReply(text: string): Promise<void> {
  if (!isTauriRuntime()) {
    const clean = text.trim();
    if (!clean) return;
    const msg: HostChatMessage = {
      id: mockStore.hostChatSeq++,
      from_remote: false,
      sender: 'Este equipo',
      text: clean,
      timestamp_unix: Math.floor(Date.now() / 1000),
    };
    mockStore.hostChatMessages.push(msg);
    mockStore.hostChatListeners.forEach((listener) => listener({ ...msg }));
    return;
  }
  return invoke<void>('send_host_chat_reply', { text });
}

/** Limpia el historial local del chat de soporte recibido en este equipo. */
export async function clearHostChat(): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.hostChatMessages = [];
    return;
  }
  return invoke<void>('clear_host_chat');
}

/** Suscribe eventos en tiempo real cuando un técnico escribe al equipo local. */
export async function subscribeHostChatMessage(
  handler: (msg: HostChatMessage) => void
): Promise<() => void> {
  if (!isTauriRuntime()) {
    mockStore.hostChatListeners.add(handler);
    return () => {
      mockStore.hostChatListeners.delete(handler);
    };
  }
  const unlisten = await listen<HostChatMessage>('host-chat-message', (ev) => {
    handler(ev.payload);
  });
  return unlisten;
}

/** Suscribe avisos cuando el usuario pega archivos locales (CF_HDROP) con Ctrl+V. */
export async function subscribeSessionPasteNotice(
  handler: (ev: SessionPasteNotice) => void
): Promise<() => void> {
  if (!isTauriRuntime()) {
    return () => {};
  }
  const unlisten = await listen<SessionPasteNotice>('session-paste-notice', (ev) => {
    handler(ev.payload);
  });
  return unlisten;
}
