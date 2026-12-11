//! Tipos de estado de interfaz y mensajes (`Message`) compartidos entre todas las vistas de `randydesk-iced`.

use crate::remote_canvas::{RemoteCanvasEvent, ZoomMode};
use crate::tray::NativeEvent;
use iced::widget::image;
use iced::{keyboard, window};
use randydesk_core::access::{
    AccessIdentityDto, AccessPolicy, AdminUsersResp, CreateUserResp, ManagedUser, PatchUserResp,
    ServerUsageDto,
};
use randydesk_core::actions::{HostItemDto, SettingsDto};
use randydesk_core::file_transfer::RemoteFileEntryDto;
use randydesk_core::host_service::HostInfoDto;
use randydesk_core::installer::InstallStatusDto;
use randydesk_core::session::{SessionStateDto, SharedSessionState};
use randydesk_core::updater::UpdateStateDto;
use randydesk_host::chat::ChatEntry;
use randydesk_proto::CodecKind;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Pestaña activa en la barra de título superior.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActiveTab {
    Home,
    Session(String),
}

/// Sección de navegación en el panel lateral izquierdo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavSection {
    Hosts,
    Access,
    Settings,
}

/// Filtro de la vista `Equipos`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostFilter {
    Recent,
    Favorites,
    All,
}

/// Modo de visualización de `Equipos`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HostViewMode {
    Grid,
    List,
}

/// Pestaña del formulario de autenticación en `Roles y Accesos`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthTab {
    Credentials,
    Key,
}

/// Submenú flotante activo en la barra de sesión remota.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionPopover {
    None,
    Quality,
    Actions,
    Monitors,
}

/// Tono semántico de las notificaciones toast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Success,
    Error,
    Warning,
    Info,
}

/// Notificación temporal en esquina superior derecha.
#[derive(Debug, Clone)]
pub struct ToastItem {
    pub id: u64,
    pub kind: ToastKind,
    pub message: String,
    pub created_at: Instant,
}

/// Opción seleccionable de códec en `PickList`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CodecOption(pub CodecKind);

impl std::fmt::Display for CodecOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.0 {
            CodecKind::H264 => write!(f, "H.264 (Fluido)"),
            CodecKind::Jpeg => write!(f, "JPEG (Equilibrado)"),
            CodecKind::Lz4Rgba => write!(f, "LZ4 (LAN sin pérdida)"),
        }
    }
}

pub const CODEC_OPTIONS: [CodecOption; 3] = [
    CodecOption(CodecKind::H264),
    CodecOption(CodecKind::Jpeg),
    CodecOption(CodecKind::Lz4Rgba),
];

/// Opción seleccionable de rol al crear usuarios desde el Panel Senior.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RoleOption {
    Junior,
    Senior,
}

impl RoleOption {
    pub fn as_api_str(self) -> &'static str {
        match self {
            Self::Junior => "junior",
            Self::Senior => "senior",
        }
    }
}

impl std::fmt::Display for RoleOption {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Junior => write!(f, "Rol Junior"),
            Self::Senior => write!(f, "Rol Senior"),
        }
    }
}

pub const ROLE_OPTIONS: [RoleOption; 2] = [RoleOption::Junior, RoleOption::Senior];

/// Equipo guardado con miniatura decodificada en memoria lista para Iced.
#[derive(Debug, Clone)]
pub struct HostUiItem {
    pub dto: HostItemDto,
    pub thumb: Option<image::Handle>,
}

/// Registro histórico local de transferencias en el cajón de archivos.
#[derive(Debug, Clone)]
pub struct TransferHistoryItem {
    pub is_upload: bool,
    pub name: String,
    pub target: String,
    pub time_label: String,
}

/// Estado del cajón de archivos por sesión remota.
#[derive(Debug, Clone, Default)]
pub struct FileDrawerState {
    pub open: bool,
    pub current_path: String,
    pub path_input: String,
    pub entries: Vec<RemoteFileEntryDto>,
    pub loading: bool,
    pub busy_path: Option<String>,
    pub uploading: bool,
    pub history: Vec<TransferHistoryItem>,
}

/// Estado completo de una pestaña de sesión remota abierta.
#[derive(Clone)]
pub struct SessionTab {
    pub session_id: String,
    pub address: String,
    pub title: String,
    pub codec: CodecKind,
    pub quality: u8,
    pub fps: u8,
    pub scale_pct: u8,
    pub audio_enabled: bool,
    pub audio_volume: f32,
    pub view_only: bool,
    pub keyboard_capture: bool,
    pub block_remote_input: bool,
    pub zoom_mode: ZoomMode,
    pub bar_expanded: bool,
    pub popover: SessionPopover,
    pub fullscreen: bool,
    pub state: SessionStateDto,
    pub shared: Option<Arc<Mutex<SharedSessionState>>>,
    pub frame_seq: u64,
    pub last_drop_norm: (f32, f32),
    pub drag_hover_files: usize,
    pub file_drawer: FileDrawerState,
    pub chat_open: bool,
    pub chat_draft: String,
    pub chat_unread: usize,
    pub last_seen_chat_id: u64,
    pub uipi_banner_dismissed: bool,
    pub remote_install_busy: bool,
    pub inline_password: String,
}

impl SessionTab {
    pub fn new(
        session_id: String,
        address: String,
        title: String,
        codec: CodecKind,
        quality: u8,
        fps: u8,
        shared: Option<Arc<Mutex<SharedSessionState>>>,
    ) -> Self {
        Self {
            session_id,
            address,
            title: title.clone(),
            codec,
            quality,
            fps,
            scale_pct: 100,
            audio_enabled: true,
            audio_volume: 1.0,
            view_only: false,
            keyboard_capture: false,
            block_remote_input: false,
            zoom_mode: ZoomMode::Fit,
            bar_expanded: true,
            popover: SessionPopover::None,
            fullscreen: false,
            state: SessionStateDto {
                status: "connecting".to_string(),
                host_name: title,
                error: None,
                transport: "Conectando".to_string(),
                rtt_ms: None,
                fps: 0.0,
                width: 0,
                height: 0,
                monitors: Vec::new(),
                active_monitor: 0,
                cursor: "default".to_string(),
                transfers: Vec::new(),
                remote_is_system: None,
                remote_is_elevated: None,
                remote_uipi_blocked: false,
                chat_messages: Vec::new(),
                peer_supports_chat: false,
            },
            shared,
            frame_seq: 0,
            last_drop_norm: (0.5, 0.5),
            drag_hover_files: 0,
            file_drawer: FileDrawerState::default(),
            chat_open: false,
            chat_draft: String::new(),
            chat_unread: 0,
            last_seen_chat_id: 0,
            uipi_banner_dismissed: false,
            remote_install_busy: false,
            inline_password: String::new(),
        }
    }
}

/// Estado del modal para agregar o editar un equipo guardado.
#[derive(Debug, Clone)]
pub struct HostModalState {
    pub editing_id: Option<String>,
    pub name: String,
    pub address: String,
    pub color_idx: u8,
}

/// Estado del modal de contraseña / PIN de conexión.
#[derive(Debug, Clone)]
pub struct PasswordModalState {
    pub address: String,
    pub title: String,
    pub codec: CodecKind,
    pub quality: u8,
    pub fps: u8,
    pub password: String,
    pub show_password: bool,
}

/// Banner temporal con la clave recién creada (se muestra una sola vez).
#[derive(Debug, Clone)]
pub struct CreatedKeyBanner {
    pub label: String,
    pub role: String,
    pub access_key: String,
    pub copied: bool,
}

/// Estado de la vista `Roles y Accesos`.
#[derive(Debug, Clone)]
pub struct AccessUiState {
    pub auth_tab: AuthTab,
    pub username_input: String,
    pub password_input: String,
    pub show_password: bool,
    pub key_input: String,
    pub show_key: bool,
    pub validating: bool,
    pub refreshing_identity: bool,
    pub users: Vec<ManagedUser>,
    pub policy: AccessPolicy,
    pub server_usage: Option<ServerUsageDto>,
    pub loading_admin: bool,
    pub loading_usage: bool,
    pub usage_error: Option<String>,
    pub saving_policy: bool,
    pub new_label: String,
    pub new_custom_key: String,
    pub new_role: RoleOption,
    pub creating_user: bool,
    pub created_banner: Option<CreatedKeyBanner>,
    pub confirm_delete_id: Option<String>,
    pub busy_user_id: Option<String>,
}

impl Default for AccessUiState {
    fn default() -> Self {
        Self {
            auth_tab: AuthTab::Credentials,
            username_input: String::new(),
            password_input: String::new(),
            show_password: false,
            key_input: String::new(),
            show_key: false,
            validating: false,
            refreshing_identity: false,
            users: Vec::new(),
            policy: AccessPolicy {
                require_client_auth: false,
                require_host_auth: false,
            },
            server_usage: None,
            loading_admin: false,
            loading_usage: false,
            usage_error: None,
            saving_policy: false,
            new_label: String::new(),
            new_custom_key: String::new(),
            new_role: RoleOption::Junior,
            creating_user: false,
            created_banner: None,
            confirm_delete_id: None,
            busy_user_id: None,
        }
    }
}

/// Estado de formularios de la vista `Ajustes`.
#[derive(Debug, Clone)]
pub struct SettingsUiState {
    pub relay_input: String,
    pub saving_relay: bool,
    pub advanced_net_open: bool,
    pub pin_input: String,
    pub show_pin: bool,
    pub saving_pin: bool,
    pub port_input: String,
    pub saving_port: bool,
    pub busy_action: Option<String>,
}

impl Default for SettingsUiState {
    fn default() -> Self {
        Self {
            relay_input: String::new(),
            saving_relay: false,
            advanced_net_open: false,
            pin_input: String::new(),
            show_pin: false,
            saving_pin: false,
            port_input: "21118".to_string(),
            saving_port: false,
            busy_action: None,
        }
    }
}

/// Todos los mensajes del ciclo Elm de `randydesk-iced`.
#[derive(Debug, Clone)]
pub enum Message {
    // Ciclo de ventana y eventos nativos
    WindowOpened(window::Id),
    WindowEvent(window::Id, window::Event),
    NativeEvent(NativeEvent),
    DragWindow,
    DragResizeWindow(window::Direction),
    MinimizeWindow,
    ToggleMaximizeWindow,
    MaximizeStateFetched(bool),
    CloseOrHideWindow,
    HideToTray,

    // Ticks periódicos
    TickFast,
    TickSlow,
    TickAccessPoll,
    TickPresence,

    // Navegación y barra lateral
    SelectHome,
    SelectSection(NavSection),
    SelectSession(String),
    CloseSession(String),
    CopyLocalId,
    ClearCopiedFlag,
    CheckUpdateNow(bool),
    ApplyUpdateNow,
    DismissToast(u64),
    DismissLocalSystemBanner,

    // Resultados asíncronos globales
    HostInfoLoaded(Result<HostInfoDto, String>),
    InstallStatusLoaded(InstallStatusDto),
    SettingsLoaded(Result<SettingsDto, String>),
    HostsLoaded(Vec<HostItemDto>),
    PresenceLoaded(std::collections::HashMap<String, bool>),
    IdentityLoaded(Result<AccessIdentityDto, String>, bool),
    UpdateStateLoaded(UpdateStateDto),

    // Vista Equipos & Modales
    QuickAddressChanged(String),
    QuickCodecChanged(CodecOption),
    QuickConnectSubmit,
    HostFilterChanged(HostFilter),
    HostSearchChanged(String),
    HostViewModeChanged(HostViewMode),
    ConnectHost {
        address: String,
        title: String,
        codec: CodecKind,
        quality: u8,
        fps: u8,
        password: String,
    },
    OpenPasswordModal {
        address: String,
        title: String,
        codec: CodecKind,
        quality: u8,
        fps: u8,
    },
    PasswordModalChanged(String),
    PasswordModalToggleShow,
    PasswordModalSubmit,
    PasswordModalCancel,
    OpenAddHostModal(String),
    OpenEditHostModal(String),
    HostModalNameChanged(String),
    HostModalAddressChanged(String),
    HostModalColorChanged(u8),
    HostModalSave,
    HostModalCancel,
    ToggleFavoriteHost(String),
    ToggleHostMenu(Option<String>),
    DeleteHost(String),

    // Vista Roles y Accesos
    AccessAuthTabChanged(AuthTab),
    AccessUsernameChanged(String),
    AccessPasswordChanged(String),
    AccessToggleShowPassword,
    AccessKeyChanged(String),
    AccessToggleShowKey,
    AccessLoginSubmit,
    AccessSaveKeySubmit,
    AccessClearKey,
    AccessManualRefresh,
    AccessAdminRefresh,
    AccessAdminUsersLoaded(Result<AdminUsersResp, String>),
    AccessUsageLoaded(Result<ServerUsageDto, String>),
    AccessNewLabelChanged(String),
    AccessNewCustomKeyChanged(String),
    AccessNewRoleChanged(RoleOption),
    AccessCreateUserSubmit,
    AccessUserCreated(Result<CreateUserResp, String>),
    AccessCopyCreatedKey,
    AccessDismissCreatedBanner,
    AccessToggleUserActive(String, bool),
    AccessToggleUserRole(String, String),
    AccessUserPatched(String, Result<PatchUserResp, String>),
    AccessAskDeleteUser(Option<String>),
    AccessConfirmDeleteUser(String),
    AccessUserDeleted(String, Result<(), String>),
    AccessTogglePolicyClient(bool),
    AccessTogglePolicyHost(bool),
    AccessPolicyUpdated(Result<AccessPolicy, String>),

    // Vista Ajustes
    ToggleMinimizeToTray(bool),
    SettingsPinChanged(String),
    SettingsToggleShowPin,
    SettingsSavePin,
    SettingsClearPin,
    SettingsToggleAdvancedNet,
    SettingsPortChanged(String),
    SettingsSavePort,
    SettingsRelayChanged(String),
    SettingsSaveRelay,
    SettingsUseOfficialRelay,
    SettingsUseLanOnlyRelay,
    SettingsCopyText(String, String),
    SettingsToggleHostRunning(bool),
    SettingsInstallService,
    SettingsStartService,
    SettingsUninstallService,
    SettingsRelaunchAdmin,
    SettingsInstallApp,
    SettingsUninstallApp,
    SettingsActionFinished(Result<String, String>),

    // Chat local (equipo que recibe soporte)
    HostChatToggleOpen(bool),
    HostChatDraftChanged(String),
    HostChatSendReply,
    HostChatReplyFinished(Result<(), String>),
    HostChatClear,
    HostChatRefresh(Vec<ChatEntry>),

    // Sesión remota (canvas GPU, entrada, barra flotante, archivos y chat técnico)
    SessionCanvasEvent(String, RemoteCanvasEvent),
    KeyboardEvent(keyboard::Event),
    SessionToggleBar(String),
    SessionSetPopover(String, SessionPopover),
    SessionSetCodec(String, CodecKind),
    SessionSetQuality(String, u8),
    SessionSetFps(String, u8),
    SessionSetScale(String, u8),
    SessionSelectMonitor(String, u8),
    SessionToggleAudio(String),
    SessionSetVolume(String, f32),
    SessionToggleZoom(String),
    SessionToggleViewOnly(String),
    SessionToggleKeyboardCapture(String),
    SessionToggleBlockRemoteInput(String),
    SessionToggleFullscreen(String),
    SessionSpecialAction(String, String),
    SessionRequestRemoteInstall(String),
    SessionDismissUipiBanner(String),
    SessionInlinePasswordChanged(String, String),
    SessionReconnectWithInlinePassword(String),
    SessionCancelTransfer(String, u64),
    SessionDroppedFilesFinished(String, Result<Vec<String>, String>),

    // Gestor de archivos remoto
    SessionToggleFileDrawer(String),
    SessionFilePathInputChanged(String, String),
    SessionFileNavigate(String, String),
    SessionFileGoParent(String),
    SessionFilesLoaded(String, String, Result<Vec<RemoteFileEntryDto>, String>),
    SessionFileDownload(String, String, String),
    SessionFileDownloaded(String, String, Result<String, String>),
    SessionFileUpload(String),
    SessionFileUploaded(String, Result<String, String>),

    // Chat técnico en sesión
    SessionToggleChat(String),
    SessionChatDraftChanged(String, String),
    SessionChatSend(String, Option<String>),
}
