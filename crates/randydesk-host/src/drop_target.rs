//! Resolución exacta del destino al soltar archivos sobre la pantalla remota de Windows
//! (carpeta abierta del Explorador con pestañas Windows 10/11, Escritorio real del usuario activo o Papelera de reciclaje).

use crate::capture::MonitorGeometry;
use anyhow::{anyhow, Context, Result};
use directories::UserDirs;
use std::ffi::{c_void, OsString};
use std::fs;
use std::io::{Read, Write};
use std::mem::size_of;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::FromRawHandle;
use std::path::{Component, Path, PathBuf};
use std::sync::Once;
use tracing::warn;
use windows::core::{w, Interface, GUID, PCWSTR, PWSTR, VARIANT};
use windows::Win32::Foundation::{
    CloseHandle, SetHandleInformation, BOOL, HANDLE, HANDLE_FLAGS, HANDLE_FLAG_INHERIT, HWND,
    POINT, S_FALSE, S_OK, WAIT_OBJECT_0,
};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, IServiceProvider,
    CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Environment::{CreateEnvironmentBlock, DestroyEnvironmentBlock};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::RemoteDesktop::{WTSGetActiveConsoleSessionId, WTSQueryUserToken};
use windows::Win32::System::Threading::{
    CreateProcessAsUserW, GetExitCodeProcess, TerminateProcess, WaitForSingleObject,
    CREATE_NO_WINDOW, CREATE_UNICODE_ENVIRONMENT, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION,
    STARTF_USESHOWWINDOW, STARTF_USESTDHANDLES, STARTUPINFOW,
};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOLDERID_LocalAppData, FOLDERID_RecycleBinFolder, IFolderView,
    IPersistFolder2, IShellBrowser, IShellWindows, IWebBrowserApp, SHFileOperationW,
    SHGetKnownFolderIDList, SHGetKnownFolderPath, SHGetNameFromIDList, ShellWindows,
    SID_STopLevelBrowser, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FO_DELETE,
    ILFree, ILIsEqual, KF_FLAG_DEFAULT, SHFILEOPSTRUCTW, SIGDN_DESKTOPABSOLUTEPARSING,
    SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowExW, GetAncestor, GetClassNameW, GetSystemMetrics, IsWindowVisible, WindowFromPoint,
    GA_ROOT, SM_CXSCREEN, SM_CYSCREEN, SW_HIDE,
};

const RECYCLE_BIN_CLSID_UPPER: &str = "{645FF040-5081-101B-9F08-00AA002F954E}";
const RECYCLE_STAGING_PREFIX: &str = "randydesk_recycle_";
const PROBE_HELPER_TIMEOUT_MS: u32 = 1_500;
const RECYCLE_HELPER_TIMEOUT_MS: u32 = 10_000;
const PROBE_MAX_STDOUT_BYTES: u64 = 8 * 1024;

static DPI_AWARENESS_ONCE: Once = Once::new();

/// Destino resuelto en Windows para una operación de arrastrar y soltar sobre la pantalla remota.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolvedDropTarget {
    /// Carpeta real del sistema de archivos (ventana del Explorador o Escritorio del usuario).
    Directory(PathBuf),
    /// Papelera de reciclaje real del usuario interactivo.
    RecycleBin,
}

struct HandleGuard(HANDLE);

impl HandleGuard {
    fn into_raw(mut self) -> HANDLE {
        let raw = self.0;
        self.0 = HANDLE::default();
        raw
    }
}

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct CoTaskMemGuard<T>(*mut T);

impl<T> Drop for CoTaskMemGuard<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CoTaskMemFree(Some(self.0.cast()));
            }
        }
    }
}

struct PidlGuard(*mut ITEMIDLIST);

impl Drop for PidlGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                ILFree(Some(self.0.cast_const()));
            }
        }
    }
}

struct EnvBlockGuard(*mut c_void);

impl Drop for EnvBlockGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = DestroyEnvironmentBlock(self.0);
            }
        }
    }
}

struct ComAptGuard {
    should_uninit: bool,
}

impl ComAptGuard {
    fn init_sta() -> Self {
        let hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        Self {
            should_uninit: hr == S_OK || hr == S_FALSE,
        }
    }
}

impl Drop for ComAptGuard {
    fn drop(&mut self) {
        if self.should_uninit {
            unsafe {
                CoUninitialize();
            }
        }
    }
}

/// Activa la conciencia HiDPI por monitor v2 (`Per-Monitor Aware V2`) para alinear coordenadas físicas Win32.
pub fn enable_per_monitor_dpi_awareness() {
    DPI_AWARENESS_ONCE.call_once(|| unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    });
}

/// Convierte coordenadas normalizadas `(0.0..=1.0)` en píxeles físicos absolutos del escritorio virtual para `monitor`.
pub fn map_norm_to_screen_point(
    x_norm: f32,
    y_norm: f32,
    monitor: MonitorGeometry,
) -> (i32, i32) {
    let x = if x_norm.is_nan() {
        0.5
    } else {
        x_norm.clamp(0.0, 1.0)
    };
    let y = if y_norm.is_nan() {
        0.5
    } else {
        y_norm.clamp(0.0, 1.0)
    };
    let max_x = monitor.width.saturating_sub(1) as f64;
    let max_y = monitor.height.saturating_sub(1) as f64;
    let px = monitor
        .origin_x
        .saturating_add((x as f64 * max_x).round() as i32);
    let py = monitor
        .origin_y
        .saturating_add((y as f64 * max_y).round() as i32);
    (px, py)
}

/// Devuelve la geometría de la pantalla principal como respaldo cuando no se conoce el monitor capturado.
pub(crate) fn primary_monitor_geometry() -> MonitorGeometry {
    enable_per_monitor_dpi_awareness();
    let width = unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1) as u32;
    let height = unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(1) as u32;
    MonitorGeometry {
        origin_x: 0,
        origin_y: 0,
        width,
        height,
    }
}

fn is_systemprofile_path(path: &Path) -> bool {
    let lower = path.to_string_lossy().replace('/', "\\").to_ascii_lowercase();
    lower.contains(r"\system32\config\systemprofile")
        || lower.contains(r"\syswow64\config\systemprofile")
}

fn open_active_console_user_token() -> Option<HandleGuard> {
    let session_id = unsafe { WTSGetActiveConsoleSessionId() };
    if session_id == u32::MAX {
        return None;
    }
    let mut token = HANDLE::default();
    unsafe { WTSQueryUserToken(session_id, &mut token) }.ok()?;
    if token.is_invalid() {
        return None;
    }
    Some(HandleGuard(token))
}

fn known_folder_path(folder_id: &GUID, token: HANDLE) -> Option<PathBuf> {
    let raw = unsafe { SHGetKnownFolderPath(folder_id, KF_FLAG_DEFAULT, token) }.ok()?;
    if raw.0.is_null() {
        return None;
    }
    let _mem_guard = CoTaskMemGuard(raw.0);
    let wide = unsafe { raw.as_wide() };
    if wide.is_empty() {
        return None;
    }
    Some(PathBuf::from(OsString::from_wide(wide)))
}

fn fallback_public_desktop_or_root() -> PathBuf {
    let public_desk = PathBuf::from(r"C:\Users\Public\Desktop");
    if public_desk.is_dir() {
        return public_desk;
    }
    PathBuf::from(r"C:\")
}

/// Resuelve el Escritorio real del usuario activo de consola (evitando `systemprofile` al correr como `SYSTEM`).
pub fn resolve_active_user_desktop() -> PathBuf {
    if crate::win_service::is_running_as_system() {
        if let Some(token) = open_active_console_user_token() {
            if let Some(desk) = known_folder_path(&FOLDERID_Desktop, token.0) {
                if desk.is_dir() && !is_systemprofile_path(&desk) {
                    return desk;
                }
            }
        }
        return fallback_public_desktop_or_root();
    }

    if let Some(desk) = known_folder_path(&FOLDERID_Desktop, HANDLE::default()) {
        if desk.is_dir() && !is_systemprofile_path(&desk) {
            return desk;
        }
    }
    if let Some(dirs) = UserDirs::new() {
        if let Some(desk) = dirs.desktop_dir() {
            if desk.is_dir() && !is_systemprofile_path(desk) {
                return desk.to_path_buf();
            }
        }
        let home = dirs.home_dir();
        if home.is_dir() && !is_systemprofile_path(home) {
            return home.to_path_buf();
        }
    }
    fallback_public_desktop_or_root()
}

/// Resuelve la carpeta temporal escribible del usuario interactivo (`%LOCALAPPDATA%\Temp`),
/// garantizando permisos NTFS para enviar archivos de staging a su Papelera real incluso desde `SYSTEM`.
pub fn resolve_active_user_temp_dir() -> PathBuf {
    if crate::win_service::is_running_as_system() {
        if let Some(token) = open_active_console_user_token() {
            if let Some(local_app_data) = known_folder_path(&FOLDERID_LocalAppData, token.0) {
                let user_temp = local_app_data.join("Temp");
                if user_temp.is_dir() || fs::create_dir_all(&user_temp).is_ok() {
                    return user_temp;
                }
            }
        }
    }
    std::env::temp_dir()
}

fn window_class_name(hwnd: HWND) -> Option<String> {
    if hwnd.is_invalid() {
        return None;
    }
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

fn root_window_and_class_at(screen_x: i32, screen_y: i32) -> Option<(HWND, String)> {
    let hwnd = unsafe { WindowFromPoint(POINT { x: screen_x, y: screen_y }) };
    if hwnd.is_invalid() {
        return None;
    }
    let root = unsafe { GetAncestor(hwnd, GA_ROOT) };
    let target = if root.is_invalid() { hwnd } else { root };
    let class = window_class_name(target)?;
    Some((target, class))
}

fn find_visible_shell_tab_hwnd(root_hwnd: HWND) -> Option<HWND> {
    let mut child = HWND::default();
    for _ in 0..64 {
        let Ok(found) = (unsafe {
            FindWindowExW(root_hwnd, child, w!("ShellTabWindowClass"), PCWSTR::null())
        }) else {
            break;
        };
        if unsafe { IsWindowVisible(found) }.as_bool() {
            return Some(found);
        }
        child = found;
    }
    None
}

fn pidl_to_string(pidl: *const ITEMIDLIST, sigdn: windows::Win32::UI::Shell::SIGDN) -> Option<String> {
    let raw = unsafe { SHGetNameFromIDList(pidl, sigdn) }.ok()?;
    if raw.0.is_null() {
        return None;
    }
    let _mem_guard = CoTaskMemGuard(raw.0);
    let wide = unsafe { raw.as_wide() };
    Some(String::from_utf16_lossy(wide))
}

fn pidl_to_path(pidl: *const ITEMIDLIST) -> Option<PathBuf> {
    let raw = unsafe { SHGetNameFromIDList(pidl, SIGDN_FILESYSPATH) }.ok()?;
    if raw.0.is_null() {
        return None;
    }
    let _mem_guard = CoTaskMemGuard(raw.0);
    let wide = unsafe { raw.as_wide() };
    if wide.is_empty() {
        return None;
    }
    Some(PathBuf::from(OsString::from_wide(wide)))
}

fn is_recycle_bin_pidl(pidl: *const ITEMIDLIST) -> bool {
    if let Ok(rb_raw) = unsafe {
        SHGetKnownFolderIDList(
            &FOLDERID_RecycleBinFolder,
            KF_FLAG_DEFAULT.0 as u32,
            HANDLE::default(),
        )
    } {
        if !rb_raw.is_null() {
            let rb_guard = PidlGuard(rb_raw);
            if unsafe { ILIsEqual(pidl, rb_guard.0.cast_const()) }.as_bool() {
                return true;
            }
        }
    }

    if let Some(parsing) = pidl_to_string(pidl, SIGDN_DESKTOPABSOLUTEPARSING) {
        if parsing.to_ascii_uppercase().contains(RECYCLE_BIN_CLSID_UPPER) {
            return true;
        }
    }
    false
}

fn probe_explorer_window(root_hwnd: HWND) -> Option<ResolvedDropTarget> {
    let active_tab_hwnd = find_visible_shell_tab_hwnd(root_hwnd);
    // Declarar `_com` primero garantiza que todas las interfaces COM locales se liberen antes de `CoUninitialize`.
    let _com = ComAptGuard::init_sta();

    let shell_windows: IShellWindows =
        unsafe { CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER) }.ok()?;
    let count = unsafe { shell_windows.Count() }.ok()?;

    let mut exact_browser: Option<IShellBrowser> = None;
    let mut fallback_browser: Option<IShellBrowser> = None;

    for i in 0..count {
        let idx = VARIANT::from(i);
        let Ok(disp) = (unsafe { shell_windows.Item(&idx) }) else {
            continue;
        };
        let Ok(wb) = disp.cast::<IWebBrowserApp>() else {
            continue;
        };
        let Ok(wb_hwnd) = (unsafe { wb.HWND() }) else {
            continue;
        };
        if wb_hwnd.0 != root_hwnd.0 as isize {
            continue;
        }
        let Ok(sp) = disp.cast::<IServiceProvider>() else {
            continue;
        };
        let Ok(browser) = (unsafe { sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) })
        else {
            continue;
        };

        if let Some(tab_hwnd) = active_tab_hwnd {
            if let Ok(browser_hwnd) = unsafe { browser.GetWindow() } {
                if browser_hwnd == tab_hwnd {
                    exact_browser = Some(browser);
                    break;
                }
            }
        }
        if fallback_browser.is_none() {
            fallback_browser = Some(browser);
            if active_tab_hwnd.is_none() {
                break;
            }
        }
    }

    let browser = exact_browser.or(fallback_browser)?;
    let view = unsafe { browser.QueryActiveShellView() }.ok()?;
    let folder_view: IFolderView = view.cast().ok()?;
    let persist: IPersistFolder2 = unsafe { folder_view.GetFolder() }.ok()?;
    let raw_pidl = unsafe { persist.GetCurFolder() }.ok()?;
    if raw_pidl.is_null() {
        return None;
    }
    let pidl = PidlGuard(raw_pidl);

    if is_recycle_bin_pidl(pidl.0.cast_const()) {
        return Some(ResolvedDropTarget::RecycleBin);
    }

    let path = pidl_to_path(pidl.0.cast_const())?;
    if path.is_dir() {
        return Some(ResolvedDropTarget::Directory(path));
    }
    None
}

/// Inspecciona la ventana bajo `(screen_x, screen_y)` dentro del contexto del usuario actual.
/// Detecta carpetas reales y Papelera de reciclaje en el Explorador (`CabinetWClass`, incluidas pestañas de Windows 11).
pub fn probe_drop_target_in_current_user_context(
    screen_x: i32,
    screen_y: i32,
) -> ResolvedDropTarget {
    enable_per_monitor_dpi_awareness();
    let Some((root_hwnd, class_name)) = root_window_and_class_at(screen_x, screen_y) else {
        return ResolvedDropTarget::Directory(resolve_active_user_desktop());
    };
    if class_name == "CabinetWClass" {
        if let Some(target) = probe_explorer_window(root_hwnd) {
            return target;
        }
    }
    ResolvedDropTarget::Directory(resolve_active_user_desktop())
}

fn parse_probe_cli_output(output: &str) -> Option<ResolvedDropTarget> {
    for raw_line in output.lines() {
        let line = raw_line.trim();
        if line == "RECYCLE_BIN" {
            return Some(ResolvedDropTarget::RecycleBin);
        }
        if let Some(dir_str) = line.strip_prefix("DIR:") {
            let trimmed = dir_str.trim();
            if !trimmed.is_empty() {
                let path = PathBuf::from(trimmed);
                if path.is_dir() && !is_systemprofile_path(&path) {
                    return Some(ResolvedDropTarget::Directory(path));
                }
            }
        }
    }
    None
}

fn strip_extended_prefix(path: &Path) -> String {
    let raw = path.to_string_lossy();
    raw.strip_prefix(r"\\?\").unwrap_or(&raw).to_string()
}

fn quote_windows_arg(val: &str) -> String {
    let mut out = String::with_capacity(val.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in val.chars() {
        match ch {
            '\\' => {
                backslashes += 1;
                out.push('\\');
            }
            '"' => {
                for _ in 0..backslashes {
                    out.push('\\');
                }
                backslashes = 0;
                out.push('\\');
                out.push('"');
            }
            _ => {
                backslashes = 0;
                out.push(ch);
            }
        }
    }
    for _ in 0..backslashes {
        out.push('\\');
    }
    out.push('"');
    out
}

fn build_user_env_block(token: HANDLE) -> Option<EnvBlockGuard> {
    let mut env_ptr: *mut c_void = std::ptr::null_mut();
    unsafe { CreateEnvironmentBlock(&mut env_ptr, token, false) }.ok()?;
    if env_ptr.is_null() {
        return None;
    }
    Some(EnvBlockGuard(env_ptr))
}

fn probe_via_active_user_helper(screen_x: i32, screen_y: i32) -> Option<ResolvedDropTarget> {
    let token = open_active_console_user_token()?;
    let exe = std::env::current_exe().ok()?;
    let exe_str = strip_extended_prefix(&exe);
    let cmd = format!(
        "{} --probe-drop-target {screen_x} {screen_y}",
        quote_windows_arg(&exe_str)
    );
    let mut cmd_w: Vec<u16> = cmd.encode_utf16().chain([0]).collect();
    let mut desktop_w: Vec<u16> = r"winsta0\default".encode_utf16().chain([0]).collect();
    let work_dir = exe.parent().map(strip_extended_prefix);
    let work_dir_w: Option<Vec<u16>> = work_dir
        .as_deref()
        .map(|d| d.encode_utf16().chain([0]).collect());

    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: std::ptr::null_mut(),
        bInheritHandle: BOOL(1),
    };
    let mut read_raw = HANDLE::default();
    let mut write_raw = HANDLE::default();
    unsafe { CreatePipe(&mut read_raw, &mut write_raw, Some(&sa), 0) }.ok()?;
    let read_guard = HandleGuard(read_raw);
    let write_guard = HandleGuard(write_raw);

    let _ = unsafe { SetHandleInformation(read_guard.0, HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) };

    let env_guard = build_user_env_block(token.0);
    let mut flags = CREATE_NO_WINDOW;
    let env_ptr = if let Some(ref g) = env_guard {
        flags |= CREATE_UNICODE_ENVIRONMENT;
        Some(g.0.cast_const())
    } else {
        None
    };

    let si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR(desktop_w.as_mut_ptr()),
        dwFlags: STARTF_USESHOWWINDOW | STARTF_USESTDHANDLES,
        wShowWindow: SW_HIDE.0 as u16,
        hStdOutput: write_guard.0,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();

    let spawn_res = unsafe {
        CreateProcessAsUserW(
            token.0,
            PCWSTR::null(),
            PWSTR(cmd_w.as_mut_ptr()),
            None,
            None,
            true,
            flags,
            env_ptr,
            work_dir_w
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR::from_raw(v.as_ptr())),
            &si,
            &mut pi,
        )
    };
    // Cerrar extremo de escritura en el padre inmediatamente para que la lectura alcance EOF al salir el hijo.
    drop(write_guard);
    if let Err(err) = spawn_res {
        warn!("CreateProcessAsUserW --probe-drop-target falló: {err}");
        return None;
    }

    let proc_guard = HandleGuard(pi.hProcess);
    let _thread_guard = HandleGuard(pi.hThread);

    let wait = unsafe { WaitForSingleObject(proc_guard.0, PROBE_HELPER_TIMEOUT_MS) };
    if wait != WAIT_OBJECT_0 {
        unsafe {
            let _ = TerminateProcess(proc_guard.0, 1);
            let _ = WaitForSingleObject(proc_guard.0, 200);
        }
        warn!("Helper --probe-drop-target superó el límite de {PROBE_HELPER_TIMEOUT_MS} ms");
        return None;
    }

    let file = unsafe { fs::File::from_raw_handle(read_guard.into_raw().0) };
    let mut out = String::new();
    let _ = file.take(PROBE_MAX_STDOUT_BYTES).read_to_string(&mut out);
    parse_probe_cli_output(&out)
}

/// Resuelve el destino de soltado bajo `(screen_x, screen_y)` funcionando tanto en sesión de usuario como en servicio `SYSTEM`.
pub fn resolve_drop_target_at(screen_x: i32, screen_y: i32) -> ResolvedDropTarget {
    let _ = crate::input::sync_thread_to_input_desktop();
    enable_per_monitor_dpi_awareness();

    if !crate::win_service::is_running_as_system() {
        return probe_drop_target_in_current_user_context(screen_x, screen_y);
    }

    // Fast-path en proceso (< 0.1 ms): si no hay ventana del Explorador bajo el punto, evitar lanzar subproceso.
    let is_explorer = root_window_and_class_at(screen_x, screen_y)
        .is_some_and(|(_, class)| class == "CabinetWClass");
    if !is_explorer {
        return ResolvedDropTarget::Directory(resolve_active_user_desktop());
    }

    probe_via_active_user_helper(screen_x, screen_y)
        .unwrap_or_else(|| ResolvedDropTarget::Directory(resolve_active_user_desktop()))
}

/// Punto de entrada CLI interno `--probe-drop-target <x> <y>` ejecutado bajo el token del usuario activo.
pub fn run_probe_drop_target_cli(screen_x: i32, screen_y: i32) -> Result<()> {
    let target = probe_drop_target_in_current_user_context(screen_x, screen_y);
    let mut stdout = std::io::stdout().lock();
    match target {
        ResolvedDropTarget::RecycleBin => writeln!(stdout, "RECYCLE_BIN")?,
        ResolvedDropTarget::Directory(dir) => writeln!(stdout, "DIR:{}", dir.display())?,
    }
    stdout.flush()?;
    Ok(())
}

fn normalize_dir_for_compare(path: &Path) -> String {
    let s = path.to_string_lossy();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    stripped
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_ascii_lowercase()
}

fn same_directory_path(a: &Path, b: &Path) -> bool {
    if let (Ok(ca), Ok(cb)) = (fs::canonicalize(a), fs::canonicalize(b)) {
        return normalize_dir_for_compare(&ca) == normalize_dir_for_compare(&cb);
    }
    normalize_dir_for_compare(a) == normalize_dir_for_compare(b)
}

/// Valida que `path` sea un archivo seguro dentro de `<temp_dir>/randydesk_recycle_<id>/<archivo>` sin traversal.
pub fn is_safe_recycle_staging_path(path: &Path) -> bool {
    if path
        .components()
        .any(|c| matches!(c, Component::ParentDir))
    {
        return false;
    }
    let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if file_name.is_empty() || file_name == "." || file_name == ".." {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    let Some(parent_name) = parent.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if !parent_name.starts_with(RECYCLE_STAGING_PREFIX)
        || parent_name.len() <= RECYCLE_STAGING_PREFIX.len()
    {
        return false;
    }
    let Some(grandparent) = parent.parent() else {
        return false;
    };
    same_directory_path(grandparent, &std::env::temp_dir())
}

/// Punto de entrada CLI interno `--recycle-file <path>`: valida staging y mueve el archivo a la Papelera real del usuario.
pub fn run_recycle_file_cli(path: &Path) -> Result<()> {
    if !is_safe_recycle_staging_path(path) {
        return Err(anyhow!(
            "Ruta de staging no permitida para enviar a la Papelera: {}",
            path.display()
        ));
    }
    if !path.is_file() {
        return Err(anyhow!(
            "Archivo de staging no encontrado para Papelera: {}",
            path.display()
        ));
    }

    let clean_path = strip_extended_prefix(path);
    let from_wide: Vec<u16> = clean_path.encode_utf16().chain([0, 0]).collect();
    let flags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16;
    let mut op = SHFILEOPSTRUCTW {
        hwnd: HWND::default(),
        wFunc: FO_DELETE,
        pFrom: PCWSTR::from_raw(from_wide.as_ptr()),
        pTo: PCWSTR::null(),
        fFlags: flags,
        fAnyOperationsAborted: BOOL(0),
        hNameMappings: std::ptr::null_mut(),
        lpszProgressTitle: PCWSTR::null(),
    };
    let rc = unsafe { SHFileOperationW(&mut op) };
    if rc != 0 || op.fAnyOperationsAborted.as_bool() {
        return Err(anyhow!(
            "SHFileOperationW falló al mover a la Papelera (código {rc}, abortado={})",
            op.fAnyOperationsAborted.as_bool()
        ));
    }
    if let Some(parent) = path.parent() {
        let _ = fs::remove_dir(parent);
    }
    Ok(())
}

/// Envía un archivo temporal de staging a la Papelera real del usuario activo (delegando por `CreateProcessAsUserW` si corre como `SYSTEM`).
pub fn send_file_to_active_user_recycle_bin(staging_file: &Path) -> Result<()> {
    if !crate::win_service::is_running_as_system() {
        return run_recycle_file_cli(staging_file);
    }

    let token = open_active_console_user_token()
        .ok_or_else(|| anyhow!("No hay sesión de usuario interactiva activa para la Papelera"))?;
    let exe = std::env::current_exe().context("no se pudo resolver el ejecutable actual")?;
    let exe_str = strip_extended_prefix(&exe);
    let file_str = strip_extended_prefix(staging_file);
    let cmd = format!(
        "{} --recycle-file {}",
        quote_windows_arg(&exe_str),
        quote_windows_arg(&file_str)
    );
    let mut cmd_w: Vec<u16> = cmd.encode_utf16().chain([0]).collect();
    let mut desktop_w: Vec<u16> = r"winsta0\default".encode_utf16().chain([0]).collect();
    let work_dir = exe.parent().map(strip_extended_prefix);
    let work_dir_w: Option<Vec<u16>> = work_dir
        .as_deref()
        .map(|d| d.encode_utf16().chain([0]).collect());

    let env_guard = build_user_env_block(token.0);
    let mut flags: PROCESS_CREATION_FLAGS = CREATE_NO_WINDOW;
    let env_ptr = if let Some(ref g) = env_guard {
        flags |= CREATE_UNICODE_ENVIRONMENT;
        Some(g.0.cast_const())
    } else {
        None
    };

    let si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        lpDesktop: PWSTR(desktop_w.as_mut_ptr()),
        dwFlags: STARTF_USESHOWWINDOW,
        wShowWindow: SW_HIDE.0 as u16,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();

    unsafe {
        CreateProcessAsUserW(
            token.0,
            PCWSTR::null(),
            PWSTR(cmd_w.as_mut_ptr()),
            None,
            None,
            false,
            flags,
            env_ptr,
            work_dir_w
                .as_ref()
                .map_or(PCWSTR::null(), |v| PCWSTR::from_raw(v.as_ptr())),
            &si,
            &mut pi,
        )
    }
    .context("CreateProcessAsUserW --recycle-file falló")?;

    let proc_guard = HandleGuard(pi.hProcess);
    let _thread_guard = HandleGuard(pi.hThread);

    let wait = unsafe { WaitForSingleObject(proc_guard.0, RECYCLE_HELPER_TIMEOUT_MS) };
    if wait != WAIT_OBJECT_0 {
        unsafe {
            let _ = TerminateProcess(proc_guard.0, 1);
            let _ = WaitForSingleObject(proc_guard.0, 200);
        }
        return Err(anyhow!(
            "El proceso --recycle-file excedió el tiempo límite de {RECYCLE_HELPER_TIMEOUT_MS} ms"
        ));
    }

    let mut exit_code = 1u32;
    unsafe { GetExitCodeProcess(proc_guard.0, &mut exit_code) }
        .context("no se pudo consultar código de salida de --recycle-file")?;
    if exit_code != 0 {
        return Err(anyhow!(
            "El proceso --recycle-file falló con código de salida {exit_code}"
        ));
    }

    if let Some(parent) = staging_file.parent() {
        let _ = fs::remove_dir(parent);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_normalized_points_to_primary_and_negative_origin_monitors() {
        let primary = MonitorGeometry {
            origin_x: 0,
            origin_y: 0,
            width: 1920,
            height: 1080,
        };
        assert_eq!(map_norm_to_screen_point(0.0, 0.0, primary), (0, 0));
        assert_eq!(map_norm_to_screen_point(1.0, 1.0, primary), (1919, 1079));
        assert_eq!(map_norm_to_screen_point(0.5, 0.5, primary), (960, 540));
        assert_eq!(map_norm_to_screen_point(-1.0, 2.5, primary), (0, 1079));
        assert_eq!(map_norm_to_screen_point(f32::NAN, 0.0, primary), (960, 0));

        let left_monitor = MonitorGeometry {
            origin_x: -1920,
            origin_y: 120,
            width: 1920,
            height: 1080,
        };
        assert_eq!(
            map_norm_to_screen_point(0.0, 0.0, left_monitor),
            (-1920, 120)
        );
        assert_eq!(
            map_norm_to_screen_point(0.5, 0.5, left_monitor),
            (-960, 660)
        );
        assert_eq!(
            map_norm_to_screen_point(1.0, 1.0, left_monitor),
            (-1, 1199)
        );
    }

    #[test]
    fn safe_recycle_staging_path_allows_only_direct_temp_staging_children() {
        let temp = std::env::temp_dir();
        let valid = temp.join("randydesk_recycle_42").join("informe.pdf");
        assert!(is_safe_recycle_staging_path(&valid));

        // Rechaza carpeta sin prefijo, prefijo vacío, subcarpetas anidadas, traversal y rutas fuera de temp_dir.
        assert!(!is_safe_recycle_staging_path(
            &temp.join("otra_carpeta").join("informe.pdf")
        ));
        assert!(!is_safe_recycle_staging_path(
            &temp.join("randydesk_recycle_").join("informe.pdf")
        ));
        assert!(!is_safe_recycle_staging_path(
            &temp
                .join("randydesk_recycle_42")
                .join("sub")
                .join("informe.pdf")
        ));
        assert!(!is_safe_recycle_staging_path(
            &temp
                .join("randydesk_recycle_42")
                .join("..")
                .join("secreto.txt")
        ));
        assert!(!is_safe_recycle_staging_path(Path::new(
            r"C:\Windows\System32\randydesk_recycle_1\cmd.exe"
        )));
    }

    #[test]
    fn resolves_active_user_desktop_never_returning_systemprofile() {
        let desktop = resolve_active_user_desktop();
        assert!(desktop.is_dir(), "el escritorio resuelto debe existir");
        assert!(
            !is_systemprofile_path(&desktop),
            "nunca debe apuntar a systemprofile: {}",
            desktop.display()
        );
    }

    #[test]
    fn parses_probe_cli_stdout_correctly() {
        assert_eq!(
            parse_probe_cli_output("RECYCLE_BIN\n"),
            Some(ResolvedDropTarget::RecycleBin)
        );
        let temp = std::env::temp_dir();
        let dir_out = format!("DIR:{}\r\n", temp.display());
        assert_eq!(
            parse_probe_cli_output(&dir_out),
            Some(ResolvedDropTarget::Directory(temp))
        );
        assert_eq!(
            parse_probe_cli_output(r"DIR:C:\ruta_inexistente_randydesk_999999"),
            None
        );
        assert_eq!(parse_probe_cli_output("BASURA"), None);
    }

    #[test]
    fn quotes_windows_args_safely() {
        assert_eq!(
            quote_windows_arg(r"C:\Program Files\RandyDesk\RandyDesk.exe"),
            r#""C:\Program Files\RandyDesk\RandyDesk.exe""#
        );
        assert_eq!(quote_windows_arg(r#"a"b\"#), r#""a\"b\\""#);
    }
}
