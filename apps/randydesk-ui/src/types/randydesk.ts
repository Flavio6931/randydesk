/**
 * Tipos del contrato IPC entre el frontend React y el backend Tauri v2 (`randydesk-tauri`).
 */

export type CodecKind = 'Jpeg' | 'H264' | 'Lz4Rgba';

export type ServiceStatus = 'running' | 'stopped' | 'pending' | 'not_installed';

export interface HostInfo {
  running: boolean;
  host_id: string;
  formatted_id: string;
  port: number;
  lan_ip: string | null;
  tailscale_ip: string | null;
  relay_url: string | null;
  relay_connected: boolean;
  fingerprint_sha256: string;
  active_clients: number;
  has_password: boolean;
  is_elevated: boolean;
  is_system: boolean;
  service_status: ServiceStatus;
  service_on_demand: boolean;
  service_needs_update: boolean;
  status_msg: string | null;
}

export interface SavedHost {
  id: string;
  name: string;
  address: string;
  display_address: string;
  favorite: boolean;
  color_idx: number;
  last_connected: number;
  codec: CodecKind;
  quality: number;
  fps: number;
  thumbnail_data_url: string | null;
}

export interface AppSettings {
  relay_url: string;
  relay_disabled: boolean;
  default_relay_url: string;
  version: string;
  minimize_to_tray: boolean;
}

export interface InstallStatus {
  installed: boolean;
  running_from_installed: boolean;
  install_path: string;
  installed_version: string | null;
  start_menu_shortcut: boolean;
  desktop_shortcut: boolean;
}

export interface SaveRelayResult {
  message: string;
  relay_disabled: boolean;
  relay_url: string;
}

export type AccessRole = 'senior' | 'junior';

export interface AccessIdentity {
  authenticated: boolean;
  revoked: boolean;
  role: AccessRole | null;
  label: string | null;
  can_control: boolean;
  is_senior: boolean;
  require_client_auth: boolean;
  require_host_auth: boolean;
  has_saved_key: boolean;
}

export interface ManagedUser {
  id: string;
  label: string;
  role: AccessRole;
  active: boolean;
  last_used_at: number | null;
  protected?: boolean;
}

export interface ServerUsage {
  day_utc: string;
  resets_in_secs: number;
  worker_requests_used: number;
  worker_requests_limit: number;
  worker_requests_remaining: number;
  do_requests_used: number;
  do_requests_limit: number;
  do_requests_remaining: number;
  sessions_today: number;
  relay_bytes_today: number;
  active_users: number;
  bandwidth_unlimited: boolean;
}

export interface AccessPolicy {
  require_client_auth: boolean;
  require_host_auth: boolean;
}

export interface AdminListUsersResult {
  users: ManagedUser[];
  policy: AccessPolicy;
}

export interface AdminCreateUserResult {
  user: ManagedUser;
  access_key: string;
}

export type UpdateStateKind =
  | 'checking'
  | 'idle'
  | 'up_to_date'
  | 'available'
  | 'downloading'
  | 'applying'
  | 'error';

export interface UpdateState {
  kind: UpdateStateKind;
  version?: string;
  percent?: number;
  error?: string;
  mandatory: boolean;
}

export type SessionStatus =
  | 'connecting'
  | 'connected'
  | 'auth_required'
  | 'reconnecting'
  | 'disconnected';

export interface MonitorInfo {
  index: number;
  name: string;
  width: number;
  height: number;
  primary: boolean;
}

export interface FileTransferProgress {
  transfer_id: number;
  direction: 'upload' | 'download' | string;
  file_name: string;
  bytes_done: number;
  total_bytes: number;
  percent: number;
  speed_bps: number;
  status: 'active' | 'done' | 'error' | string;
  eta_secs?: number | null;
}

export interface ChatMessage {
  id: number;
  from_self: boolean;
  sender: string;
  text: string;
  timestamp_unix: number;
}

export interface HostChatMessage {
  id: number;
  from_remote: boolean;
  sender: string;
  text: string;
  timestamp_unix: number;
}

export interface SessionPasteNotice {
  session_id: string;
  kind: 'info' | 'success' | 'error';
  message: string;
}

export interface SessionState {
  status: SessionStatus;
  host_name: string;
  error?: string | null;
  transport: string;
  rtt_ms: number | null;
  fps: number;
  width: number;
  height: number;
  monitors: MonitorInfo[];
  active_monitor: number;
  cursor?: string;
  transfers?: FileTransferProgress[];
  remote_is_system?: boolean | null;
  remote_is_elevated?: boolean | null;
  remote_uipi_blocked?: boolean;
  chat_messages?: ChatMessage[];
  peer_supports_chat?: boolean;
}

export type SpecialAction =
  | 'sas'
  | 'lock'
  | 'taskmgr'
  | 'win'
  | 'keyframe'
  | 'clipboard_send'
  | 'clipboard_fetch';

export interface RemoteFileEntry {
  name: string;
  path: string;
  is_dir: boolean;
  size: number;
}

export interface SessionTabItem {
  sessionId: string;
  address: string;
  title: string;
  codec: CodecKind;
  quality: number;
  fps: number;
  status: SessionStatus;
  transport: string;
  rttMs: number | null;
}

export type NavSection = 'hosts' | 'access' | 'settings';

export type ToastKind = 'info' | 'success' | 'warning' | 'error';

export interface ToastItem {
  id: number;
  kind: ToastKind;
  message: string;
}
