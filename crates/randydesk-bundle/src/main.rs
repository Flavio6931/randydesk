//! Ejecutable único autodescomprimible y auto-actualizador de RandyDesk v2.0.0 (Flutter + Rust FFI).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bundle_format;

include!(concat!(env!("OUT_DIR"), "/bundle_meta.rs"));

use anyhow::{bail, Context, Result};
use randydesk_host::win_service::ServiceStatusKind;
use std::ffi::{OsStr, OsString};
use std::fs;
use std::mem::size_of;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Duration;
use tracing::{error, info, warn};
use windows::core::{HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_ABANDONED, WAIT_OBJECT_0};
use windows::Win32::Security::{
    DuplicateTokenEx, SecurityImpersonation, TokenPrimary, TOKEN_ADJUST_DEFAULT,
    TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE, TOKEN_QUERY,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegSetValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_SZ,
};
use windows::Win32::System::Threading::{
    CreateMutexW, CreateProcessWithTokenW, OpenProcess, OpenProcessToken, ReleaseMutex,
    WaitForSingleObject, CREATE_DEFAULT_ERROR_MODE, LOGON_WITH_PROFILE, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId};

const EMBEDDED_BUNDLE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/flutter_bundle.bin"));
const UNINSTALL_REG_SUBKEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\RandyDesk";
const BUNDLE_MARKER_FILE: &str = ".bundle_ok";

const SYNC_CLI_FLAGS: &[&str] = &[
    "--probe-drop-target",
    "--recycle-file",
    "--service",
    "--host-worker",
    "--install-service",
    "--uninstall-service",
    "--install-app",
    "--uninstall-app",
    "--uninstall-app-worker",
    "--cleanup-file",
];

#[derive(Debug, Clone, PartialEq, Eq)]
enum CliMode {
    ApplyUpdate {
        target: PathBuf,
        wait_pid: u32,
        reinstall_service: bool,
        no_launch: bool,
    },
    Portable {
        args: Vec<OsString>,
        synchronous: bool,
    },
}

struct HandleGuard(HANDLE);

impl Drop for HandleGuard {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }
}

struct MutexLockGuard {
    handle: HANDLE,
    acquired: bool,
}

impl Drop for MutexLockGuard {
    fn drop(&mut self) {
        if !self.handle.is_invalid() {
            unsafe {
                if self.acquired {
                    let _ = ReleaseMutex(self.handle);
                }
                let _ = CloseHandle(self.handle);
            }
        }
    }
}

fn init_logging() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();
}

fn main() -> ExitCode {
    init_logging();

    let raw_args: Vec<OsString> = std::env::args_os().skip(1).collect();
    let mode = match parse_cli_mode(&raw_args) {
        Ok(m) => m,
        Err(err) => {
            error!("Argumentos CLI inválidos: {err:#}");
            return ExitCode::from(1);
        }
    };

    match mode {
        CliMode::ApplyUpdate {
            target,
            wait_pid,
            reinstall_service,
            no_launch,
        } => match run_apply_update(&target, wait_pid, reinstall_service, no_launch) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                error!("Error aplicando actualización v{}: {err:#}", env!("CARGO_PKG_VERSION"));
                ExitCode::from(1)
            }
        },
        CliMode::Portable { args, synchronous } => match run_portable(&args, synchronous) {
            Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
            Err(err) => {
                error!("Error ejecutando paquete portátil RandyDesk: {err:#}");
                ExitCode::from(1)
            }
        },
    }
}

/// Parsea los argumentos CLI (sin `argv[0]`) en Modo A (`--apply-update`) o Modo B (lanzador portátil).
fn parse_cli_mode(args: &[OsString]) -> Result<CliMode> {
    let is_apply = args
        .iter()
        .any(|a| a.to_str() == Some("--apply-update"));
    if !is_apply {
        return Ok(CliMode::Portable {
            args: args.to_vec(),
            synchronous: is_synchronous_cli_invocation(args),
        });
    }

    let mut target: Option<PathBuf> = None;
    let mut wait_pid: u32 = 0;
    let mut reinstall_service = false;
    let mut no_launch = false;

    let mut idx = 0usize;
    while idx < args.len() {
        let arg_lossy = args[idx].to_string_lossy();
        match arg_lossy.as_ref() {
            "--apply-update" => {}
            "--reinstall-service" => reinstall_service = true,
            "--no-launch" => no_launch = true,
            "--target" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .filter(|v| !v.is_empty())
                    .context("falta ruta después de --target")?;
                target = Some(PathBuf::from(val));
            }
            "--wait-pid" => {
                idx += 1;
                let raw = args
                    .get(idx)
                    .and_then(|v| v.to_str())
                    .context("falta valor numérico después de --wait-pid")?;
                wait_pid = raw
                    .parse::<u32>()
                    .with_context(|| format!("--wait-pid inválido: {raw}"))?;
            }
            other if other.starts_with("--target=") => {
                let val = &other["--target=".len()..];
                if val.is_empty() {
                    bail!("--target= vacío no es válido");
                }
                target = Some(PathBuf::from(val));
            }
            other if other.starts_with("--wait-pid=") => {
                let raw = &other["--wait-pid=".len()..];
                wait_pid = raw
                    .parse::<u32>()
                    .with_context(|| format!("--wait-pid inválido: {raw}"))?;
            }
            _ => {}
        }
        idx += 1;
    }

    let target = target.context("falta argumento obligatorio --target en --apply-update")?;
    Ok(CliMode::ApplyUpdate {
        target,
        wait_pid,
        reinstall_service,
        no_launch,
    })
}

/// Indica si los argumentos contienen un flag CLI síncrono que debe esperar al hijo y devolver su código de salida.
fn is_synchronous_cli_invocation(args: &[OsString]) -> bool {
    args.iter().any(|arg| {
        arg.to_str()
            .is_some_and(|s| SYNC_CLI_FLAGS.contains(&s))
    })
}

fn normalize_win_dir_for_cmp(path: &Path) -> String {
    path.to_string_lossy()
        .trim_start_matches(r"\\?\")
        .replace('/', "\\")
        .trim_end_matches('\\')
        .to_lowercase()
}

fn is_target_inside_program_files(target: &Path) -> bool {
    let installed = randydesk_host::win_service::installed_exe_path();
    let Some(pf_dir) = installed.parent() else {
        return false;
    };
    let pf_norm = normalize_win_dir_for_cmp(pf_dir);
    let target_norm = normalize_win_dir_for_cmp(target);
    target_norm == pf_norm || target_norm.starts_with(&format!("{pf_norm}\\"))
}

fn service_needs_stop(status: ServiceStatusKind) -> bool {
    matches!(
        status,
        ServiceStatusKind::Running | ServiceStatusKind::Pending
    )
}

/// Modo A: espera al proceso previo, detiene GUI/servicio, extrae el bundle Flutter y relanza el destino.
fn run_apply_update(
    target: &Path,
    wait_pid: u32,
    reinstall_service: bool,
    no_launch: bool,
) -> Result<()> {
    if BUNDLE_FILE_COUNT == 0 {
        bail!("este actualizador fue compilado sin paquete Flutter incrustado");
    }

    let target_dir = match target.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };

    randydesk_core::updater::wait_for_pid_exit(wait_pid, 10_000);
    randydesk_core::single_instance::close_other_gui_instances();

    let in_program_files = is_target_inside_program_files(target);
    let mut stopped_service = false;
    if (reinstall_service || in_program_files)
        && service_needs_stop(randydesk_host::win_service::query_service_status())
    {
        if let Err(err) = randydesk_host::win_service::stop_service_now(Duration::from_secs(6)) {
            warn!("No se pudo detener RandyDeskService antes de extraer: {err:#}");
        } else {
            stopped_service = true;
        }
        std::thread::sleep(Duration::from_millis(300));
    }

    bundle_format::extract_bundle_to_dir(EMBEDDED_BUNDLE, target_dir).with_context(|| {
        format!(
            "no se pudo extraer RandyDesk v{} ({}) en {}",
            env!("CARGO_PKG_VERSION"),
            BUNDLE_HASH,
            target_dir.display()
        )
    })?;

    bundle_format::validate_flutter_bundle_dir(target_dir)?;
    let extracted_exe = target_dir.join("RandyDesk.exe");
    if !randydesk_core::installer::paths_equal_ci(target, &extracted_exe) {
        bundle_format::copy_replace_atomic(&extracted_exe, target)?;
    }
    if !target.is_file() {
        bail!(
            "verificación posterior a extracción fallida: no existe {}",
            target.display()
        );
    }

    update_uninstall_display_version_if_exists(target, env!("CARGO_PKG_VERSION"));

    if reinstall_service {
        if let Err(err) = randydesk_host::win_service::refresh_service_after_binary_update() {
            warn!("No se pudo refrescar RandyDeskService tras actualizar: {err:#}");
        }
    } else if stopped_service {
        if let Err(err) = randydesk_host::win_service::start_service_now() {
            warn!("No se pudo reiniciar RandyDeskService tras actualizar: {err:#}");
        }
    }

    if !no_launch {
        relaunch_after_update(target, target_dir)?;
    }

    info!(
        "Actualización a RandyDesk v{} ({}) aplicada en {}",
        env!("CARGO_PKG_VERSION"),
        BUNDLE_HASH,
        target.display()
    );
    Ok(())
}

/// Actualiza `DisplayVersion` en el Registro de Desinstalación solo si la clave existe y apunta a `Program Files`.
fn update_uninstall_display_version_if_exists(target: &Path, version: &str) {
    if !randydesk_core::installer::paths_equal_ci(
        target,
        &randydesk_host::win_service::installed_exe_path(),
    ) {
        return;
    }

    let subkey_w = HSTRING::from(UNINSTALL_REG_SUBKEY);
    let mut hkey = HKEY::default();
    let open_status = unsafe {
        RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(subkey_w.as_ptr()),
            0,
            KEY_SET_VALUE,
            &mut hkey,
        )
    };
    if open_status.is_err() {
        return;
    }

    let name_w = HSTRING::from("DisplayVersion");
    let mut wide: Vec<u16> = version.encode_utf16().collect();
    wide.push(0);
    let bytes = unsafe {
        std::slice::from_raw_parts(
            wide.as_ptr().cast::<u8>(),
            wide.len() * size_of::<u16>(),
        )
    };
    let set_status = unsafe {
        RegSetValueExW(
            hkey,
            PCWSTR::from_raw(name_w.as_ptr()),
            0,
            REG_SZ,
            Some(bytes),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if set_status.is_err() {
        warn!("No se pudo actualizar DisplayVersion en el Registro ({set_status:?})");
    }
}

fn is_temp_update_installer_exe(path: &Path) -> bool {
    randydesk_core::updater::is_safe_temp_cleanup_path(path)
}

fn quote_win_arg(arg: &OsStr) -> OsString {
    let s = arg.to_string_lossy();
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    let mut backslashes = 0usize;
    for ch in s.chars() {
        if ch == '\\' {
            backslashes += 1;
        } else if ch == '"' {
            for _ in 0..(backslashes * 2 + 1) {
                out.push('\\');
            }
            out.push('"');
            backslashes = 0;
        } else {
            for _ in 0..backslashes {
                out.push('\\');
            }
            backslashes = 0;
            out.push(ch);
        }
    }
    for _ in 0..(backslashes * 2) {
        out.push('\\');
    }
    out.push('"');
    OsString::from(out)
}

fn build_windows_cmdline(exe: &Path, args: &[&OsStr]) -> Vec<u16> {
    let mut cmd = quote_win_arg(exe.as_os_str());
    for arg in args {
        cmd.push(" ");
        cmd.push(quote_win_arg(arg));
    }
    cmd.to_string_lossy().encode_utf16().chain([0]).collect()
}

/// Intenta relanzar `target` des-elevado clonando el token de escritorio de `explorer.exe` (`GetShellWindow`).
fn spawn_deselevated_with_shell_token(
    target: &Path,
    work_dir: &Path,
    cleanup_file: Option<&Path>,
) -> Result<()> {
    let shell_hwnd = unsafe { GetShellWindow() };
    if shell_hwnd.is_invalid() {
        bail!("no hay ventana shell activa");
    }
    let mut shell_pid = 0u32;
    unsafe {
        GetWindowThreadProcessId(shell_hwnd, Some(&mut shell_pid));
    }
    if shell_pid == 0 {
        bail!("no se pudo resolver el PID de explorer.exe");
    }

    let shell_proc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, shell_pid) }
        .context("OpenProcess explorer.exe falló")?;
    let _proc_guard = HandleGuard(shell_proc);

    let mut shell_tok = HANDLE::default();
    unsafe { OpenProcessToken(shell_proc, TOKEN_DUPLICATE, &mut shell_tok) }
        .context("OpenProcessToken explorer.exe falló")?;
    let _shell_tok_guard = HandleGuard(shell_tok);

    let mut primary_tok = HANDLE::default();
    unsafe {
        DuplicateTokenEx(
            shell_tok,
            TOKEN_ASSIGN_PRIMARY
                | TOKEN_DUPLICATE
                | TOKEN_QUERY
                | TOKEN_ADJUST_DEFAULT
                | TOKEN_ADJUST_SESSIONID,
            None,
            SecurityImpersonation,
            TokenPrimary,
            &mut primary_tok,
        )
    }
    .context("DuplicateTokenEx del shell falló")?;
    let _primary_guard = HandleGuard(primary_tok);

    let mut extra: Vec<&OsStr> = Vec::new();
    if let Some(cleanup) = cleanup_file {
        extra.push(OsStr::new("--cleanup-file"));
        extra.push(cleanup.as_os_str());
    }
    let mut cmdline_w = build_windows_cmdline(target, &extra);
    let target_w = HSTRING::from(target.as_os_str());
    let work_dir_w = HSTRING::from(work_dir.as_os_str());

    let si = STARTUPINFOW {
        cb: size_of::<STARTUPINFOW>() as u32,
        ..Default::default()
    };
    let mut pi = PROCESS_INFORMATION::default();

    unsafe {
        CreateProcessWithTokenW(
            primary_tok,
            LOGON_WITH_PROFILE,
            PCWSTR::from_raw(target_w.as_ptr()),
            PWSTR(cmdline_w.as_mut_ptr()),
            CREATE_DEFAULT_ERROR_MODE,
            None,
            PCWSTR::from_raw(work_dir_w.as_ptr()),
            &si,
            &mut pi,
        )
    }
    .context("CreateProcessWithTokenW des-elevado falló")?;

    if !pi.hThread.is_invalid() {
        unsafe {
            let _ = CloseHandle(pi.hThread);
        }
    }
    if !pi.hProcess.is_invalid() {
        unsafe {
            let _ = CloseHandle(pi.hProcess);
        }
    }
    Ok(())
}

fn relaunch_after_update(target: &Path, target_dir: &Path) -> Result<()> {
    let cleanup_arg = std::env::current_exe()
        .ok()
        .filter(|p| is_temp_update_installer_exe(p));

    if randydesk_host::input::is_process_elevated() {
        if let Err(err) =
            spawn_deselevated_with_shell_token(target, target_dir, cleanup_arg.as_deref())
        {
            warn!("Relanzamiento por token shell falló, usando explorer.exe: {err:#}");
            randydesk_core::installer::relaunch_user_process(target);
            if let Some(cleanup) = cleanup_arg.as_deref() {
                randydesk_core::installer::schedule_self_cleanup(cleanup);
            }
        }
        return Ok(());
    }

    let mut cmd = Command::new(target);
    cmd.current_dir(target_dir);
    if let Some(cleanup) = cleanup_arg.as_deref() {
        cmd.arg("--cleanup-file").arg(cleanup);
    }
    cmd.spawn()
        .with_context(|| format!("no se pudo relanzar {}", target.display()))?;
    Ok(())
}

/// Resuelve `%LOCALAPPDATA%\RandyDesk\runtime\v<version>-<hash12>\`.
fn resolve_runtime_dir() -> PathBuf {
    let local_base = std::env::var_os("LOCALAPPDATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("RandyDesk").join("local"));
    runtime_dir_from_local_app_data(&local_base)
}

fn runtime_dir_from_local_app_data(local_app_data: &Path) -> PathBuf {
    local_app_data
        .join("RandyDesk")
        .join("runtime")
        .join(format!("v{}-{}", env!("CARGO_PKG_VERSION"), BUNDLE_HASH))
}

fn is_runtime_bundle_ready(runtime_dir: &Path, expected_sha256: &str) -> bool {
    let marker_path = runtime_dir.join(BUNDLE_MARKER_FILE);
    let Ok(marker) = fs::read_to_string(&marker_path) else {
        return false;
    };
    if !marker.trim().eq_ignore_ascii_case(expected_sha256) {
        return false;
    }
    bundle_format::validate_flutter_bundle_dir(runtime_dir).is_ok()
}

fn acquire_extraction_mutex() -> Option<MutexLockGuard> {
    let name_w = HSTRING::from(format!("Local\\RandyDesk_RuntimeExtract_{BUNDLE_HASH}"));
    let Ok(handle) = (unsafe { CreateMutexW(None, false, PCWSTR::from_raw(name_w.as_ptr())) })
    else {
        return None;
    };
    let wait = unsafe { WaitForSingleObject(handle, 30_000) };
    let acquired = wait == WAIT_OBJECT_0 || wait == WAIT_ABANDONED;
    Some(MutexLockGuard { handle, acquired })
}

/// Modo B: extrae bajo demanda a `%LOCALAPPDATA%\RandyDesk\runtime\v<ver>-<hash12>\` y delega al ejecutable Flutter.
fn run_portable(args: &[OsString], synchronous: bool) -> Result<i32> {
    if BUNDLE_FILE_COUNT == 0 {
        bail!("este ejecutable portátil fue compilado sin paquete Flutter incrustado");
    }

    let runtime_dir = resolve_runtime_dir();
    if !is_runtime_bundle_ready(&runtime_dir, BUNDLE_SHA256) {
        let _lock = acquire_extraction_mutex();
        if !is_runtime_bundle_ready(&runtime_dir, BUNDLE_SHA256) {
            let marker_path = runtime_dir.join(BUNDLE_MARKER_FILE);
            let _ = fs::remove_file(&marker_path);
            bundle_format::extract_bundle_to_dir(EMBEDDED_BUNDLE, &runtime_dir).with_context(
                || format!("no se pudo extraer runtime en {}", runtime_dir.display()),
            )?;
            bundle_format::validate_flutter_bundle_dir(&runtime_dir)?;
            bundle_format::write_bytes_atomic(
                &marker_path,
                BUNDLE_SHA256.as_bytes(),
                Duration::from_secs(4),
            )?;
        }
    }

    let child_exe = runtime_dir.join("RandyDesk.exe");
    let mut cmd = Command::new(&child_exe);
    cmd.args(args).current_dir(&runtime_dir);

    if synchronous {
        let status = cmd
            .status()
            .with_context(|| format!("error ejecutando CLI en {}", child_exe.display()))?;
        Ok(status.code().unwrap_or(1))
    } else {
        cmd.spawn()
            .with_context(|| format!("error iniciando GUI {}", child_exe.display()))?;
        Ok(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(label: &str) -> Self {
            let id = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
            let dir = std::env::temp_dir().join(format!(
                "randydesk_main_test_{label}_{}_{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn os_vec(items: &[&str]) -> Vec<OsString> {
        items.iter().map(OsString::from).collect()
    }

    #[test]
    fn parses_apply_update_with_all_flags_and_equals_syntax() {
        let mode = parse_cli_mode(&os_vec(&[
            "--apply-update",
            "--target",
            r"C:\Program Files\RandyDesk\RandyDesk.exe",
            "--wait-pid",
            "4321",
            "--reinstall-service",
            "--no-launch",
        ]))
        .expect("parse standard apply-update");

        assert_eq!(
            mode,
            CliMode::ApplyUpdate {
                target: PathBuf::from(r"C:\Program Files\RandyDesk\RandyDesk.exe"),
                wait_pid: 4321,
                reinstall_service: true,
                no_launch: true,
            }
        );

        let eq_mode = parse_cli_mode(&os_vec(&[
            "--apply-update",
            r"--target=D:\Portable\RandyDesk.exe",
            "--wait-pid=99",
        ]))
        .expect("parse equals syntax");

        assert_eq!(
            eq_mode,
            CliMode::ApplyUpdate {
                target: PathBuf::from(r"D:\Portable\RandyDesk.exe"),
                wait_pid: 99,
                reinstall_service: false,
                no_launch: false,
            }
        );

        assert!(parse_cli_mode(&os_vec(&["--apply-update"])).is_err());
        assert!(parse_cli_mode(&os_vec(&["--apply-update", "--target"])).is_err());
        assert!(parse_cli_mode(&os_vec(&[
            "--apply-update",
            "--target",
            "RandyDesk.exe",
            "--wait-pid",
            "not-a-pid"
        ]))
        .is_err());
    }

    #[test]
    fn parses_portable_mode_and_classifies_synchronous_flags() {
        let gui_mode = parse_cli_mode(&os_vec(&["--minimized"])).expect("parse gui");
        assert_eq!(
            gui_mode,
            CliMode::Portable {
                args: os_vec(&["--minimized"]),
                synchronous: false,
            }
        );

        let empty_mode = parse_cli_mode(&[]).expect("parse empty");
        assert_eq!(
            empty_mode,
            CliMode::Portable {
                args: Vec::new(),
                synchronous: false,
            }
        );

        for flag in SYNC_CLI_FLAGS {
            let mode = parse_cli_mode(&os_vec(&[flag, "arg1"])).expect("parse sync flag");
            assert_eq!(
                mode,
                CliMode::Portable {
                    args: os_vec(&[flag, "arg1"]),
                    synchronous: true,
                },
                "flag {flag} debe clasificarse como síncrono"
            );
        }
    }

    #[test]
    fn detects_program_files_targets_case_insensitively() {
        assert!(is_target_inside_program_files(Path::new(
            r"C:\Program Files\RandyDesk\RandyDesk.exe"
        )));
        assert!(is_target_inside_program_files(Path::new(
            r"\\?\c:/program files/randydesk/RandyDesk.exe"
        )));
        assert!(!is_target_inside_program_files(Path::new(
            r"C:\Program Files\RandyDeskBackup\RandyDesk.exe"
        )));
        assert!(!is_target_inside_program_files(Path::new(
            r"C:\Users\Flavio\Desktop\RandyDesk.exe"
        )));
    }

    #[test]
    fn resolves_runtime_dir_and_validates_bundle_marker() {
        let base = TempDir::new("runtime_marker");
        let rt_dir = runtime_dir_from_local_app_data(&base.0);
        let suffix = rt_dir
            .file_name()
            .and_then(|n| n.to_str())
            .expect("dir name");
        assert_eq!(
            suffix,
            format!("v{}-{}", env!("CARGO_PKG_VERSION"), BUNDLE_HASH)
        );
        assert_eq!(BUNDLE_HASH.len(), 12);
        assert_eq!(BUNDLE_SHA256.len(), 64);

        assert!(!is_runtime_bundle_ready(&rt_dir, BUNDLE_SHA256));

        fs::create_dir_all(rt_dir.join("data")).unwrap();
        fs::write(rt_dir.join("RandyDesk.exe"), b"exe").unwrap();
        fs::write(rt_dir.join("flutter_windows.dll"), b"dll").unwrap();
        fs::write(rt_dir.join("librandydesk.dll"), b"ffi").unwrap();
        fs::write(rt_dir.join("data/app.so"), b"so").unwrap();
        fs::write(rt_dir.join(BUNDLE_MARKER_FILE), "0".repeat(64)).unwrap();
        assert!(!is_runtime_bundle_ready(&rt_dir, BUNDLE_SHA256));

        fs::write(rt_dir.join(BUNDLE_MARKER_FILE), BUNDLE_SHA256).unwrap();
        assert!(is_runtime_bundle_ready(&rt_dir, BUNDLE_SHA256));

        fs::remove_file(rt_dir.join("data/app.so")).unwrap();
        assert!(!is_runtime_bundle_ready(&rt_dir, BUNDLE_SHA256));
    }
}
