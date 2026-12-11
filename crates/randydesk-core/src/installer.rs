//! Instalador y desinstalador nativo de Windows estilo RustDesk (`C:\Program Files\RandyDesk\`).
//! Registra accesos directos (Menú Inicio + Escritorio), entrada en Aplicaciones instaladas y servicio `SYSTEM`.

use anyhow::{anyhow, Context, Result};
use serde::Serialize;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;
use tracing::{info, warn};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const INSTALL_DIR: &str = r"C:\Program Files\RandyDesk";
const INSTALL_EXE_NAME: &str = "RandyDesk.exe";
const TEMP_UNINSTALLER_DIR: &str = "RandyDesk_uninstaller";
const TEMP_UNINSTALLER_LEGACY_EXE: &str = "RandyDesk_uninstaller.exe";
const UNINSTALL_DLL_SIBLINGS: &[&str] = &["librandydesk.dll", "flutter_windows.dll"];
const UNINSTALL_REG_SUBKEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\RandyDesk";
const START_MENU_SHORTCUT: &str =
    r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\RandyDesk.lnk";
const PUBLIC_DESKTOP_SHORTCUT: &str = r"C:\Users\Public\Desktop\RandyDesk.lnk";

/// Estado de instalación de RandyDesk en Windows expuesto al frontend.
#[derive(Debug, Clone, Serialize)]
pub struct InstallStatusDto {
    pub installed: bool,
    pub running_from_installed: bool,
    pub install_path: String,
    pub installed_version: Option<String>,
    pub start_menu_shortcut: bool,
    pub desktop_shortcut: bool,
}

/// Devuelve la ruta canónica instalada (`C:\Program Files\RandyDesk\RandyDesk.exe`).
pub fn installed_exe_path() -> PathBuf {
    PathBuf::from(INSTALL_DIR).join(INSTALL_EXE_NAME)
}

/// Indica si dos rutas Windows apuntan al mismo archivo (insensible a mayúsculas/barras).
pub fn paths_equal_ci(a: &Path, b: &Path) -> bool {
    randydesk_host::win_service::paths_equal_ci(a, b)
}

/// Inspecciona el estado real de instalación en `Program Files`, Registro y accesos directos.
pub fn query_install_status() -> InstallStatusDto {
    let install_path = installed_exe_path();
    let installed_version = read_reg_string(HKEY_LOCAL_MACHINE, UNINSTALL_REG_SUBKEY, "DisplayVersion");
    let exe_exists = install_path.exists();
    let installed = exe_exists && installed_version.is_some();
    let running_from_installed = std::env::current_exe()
        .map(|cur| paths_equal_ci(&cur, &install_path))
        .unwrap_or(false);

    InstallStatusDto {
        installed,
        running_from_installed,
        install_path: install_path.to_string_lossy().to_string(),
        installed_version,
        start_menu_shortcut: Path::new(START_MENU_SHORTCUT).exists(),
        desktop_shortcut: Path::new(PUBLIC_DESKTOP_SHORTCUT).exists(),
    }
}

/// Solicita elevación UAC para ejecutar `--install-app` (copia a Program Files, accesos, Registro y SYSTEM).
pub fn request_install_app_elevated(
    host_id: Option<&str>,
    port: u16,
    password: &str,
    relay_url: Option<&str>,
) -> Result<()> {
    // Guarda la configuración del servicio antes de elevar para que SYSTEM arranque con el mismo puerto/clave/Relay.
    let cfg = randydesk_host::win_service::ServiceConfig {
        port,
        password: password.to_string(),
        relay_url: relay_url.map(ToOwned::to_owned),
        monitor: 0,
    };
    let _ = randydesk_host::win_service::save_service_config(&cfg);

    let current = std::env::current_exe().context("no se pudo resolver el ejecutable actual")?;
    let source_dir = directories::ProjectDirs::from("com", "RandyDesk", "RandyDesk")
        .map(|p| p.config_dir().to_path_buf());
    let params = build_install_args(host_id, source_dir.as_deref(), std::process::id());
    launch_elevated(&current, &params)
}

/// Solicita elevación UAC para desinstalar RandyDesk de Windows limpiamente.
pub fn request_uninstall_app_elevated() -> Result<()> {
    let current = std::env::current_exe().context("no se pudo resolver el ejecutable actual")?;
    let install_path = installed_exe_path();
    let launcher = if paths_equal_ci(&current, &install_path) {
        prepare_temp_uninstaller_in(&current, &std::env::temp_dir())?
    } else {
        current.clone()
    };
    let params = format!("--uninstall-app-worker --wait-pid {}", std::process::id());
    if let Err(err) = launch_elevated(&launcher, &params) {
        cleanup_failed_temp_uninstaller(&launcher, &current);
        return Err(err);
    }
    Ok(())
}

/// Ejecuta la instalación completa en Windows (debe correr elevado como Administrador).
pub fn run_install_app(host_id: Option<&str>, source_dir: Option<&Path>, wait_pid: u32) -> Result<()> {
    if !randydesk_host::input::is_process_elevated() {
        return launch_elevated(
            &std::env::current_exe().context("no se pudo resolver ejecutable")?,
            &build_install_args(host_id, source_dir, wait_pid),
        );
    }

    if wait_pid != 0 {
        crate::updater::wait_for_pid_exit(wait_pid, 6_000);
    }
    crate::single_instance::close_other_gui_instances();
    let _ = randydesk_host::win_service::stop_service_now(Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(450));

    let current = std::env::current_exe().context("no se pudo leer ruta del instalador")?;
    let target_dir = PathBuf::from(INSTALL_DIR);
    fs::create_dir_all(&target_dir)
        .with_context(|| format!("no se pudo crear {}", target_dir.display()))?;
    let target_exe = target_dir.join(INSTALL_EXE_NAME);

    if !paths_equal_ci(&current, &target_exe) {
        randydesk_host::win_service::replace_file_with_retries(&current, &target_exe)?;
    }
    randydesk_host::win_service::copy_runtime_bundle_siblings(&current, &target_dir)?;

    create_shortcut(START_MENU_SHORTCUT, &target_exe, "RandyDesk — Escritorio Remoto")?;
    create_shortcut(PUBLIC_DESKTOP_SHORTCUT, &target_exe, "RandyDesk — Escritorio Remoto")?;
    write_uninstall_registry(&target_exe, env!("CARGO_PKG_VERSION"))?;

    let fallback_source = directories::ProjectDirs::from("com", "RandyDesk", "RandyDesk")
        .map(|p| p.config_dir().to_path_buf());
    let effective_source = source_dir.or(fallback_source.as_deref());
    if let Err(err) = randydesk_host::win_service::install_service_now(host_id, effective_source) {
        warn!("Servicio SYSTEM no pudo instalarse durante --install-app: {err:#}");
    }

    info!("RandyDesk instalado en {}", target_exe.display());
    relaunch_user_process(&target_exe);
    Ok(())
}

/// Punto de entrada de `--uninstall-app` (invocado desde Configuración de Windows → Aplicaciones).
pub fn run_uninstall_app_entry() -> Result<()> {
    let current = std::env::current_exe().context("no se pudo leer ruta actual")?;
    let install_path = installed_exe_path();
    if paths_equal_ci(&current, &install_path) || !randydesk_host::input::is_process_elevated() {
        let launcher = prepare_temp_uninstaller_in(&current, &std::env::temp_dir())?;
        let params = format!("--uninstall-app-worker --wait-pid {}", std::process::id());
        if let Err(err) = launch_elevated(&launcher, &params) {
            cleanup_failed_temp_uninstaller(&launcher, &current);
            return Err(err);
        }
        return Ok(());
    }
    run_uninstall_app_worker(0)
}

/// Ejecuta la desinstalación real (detiene servicio, borra accesos directos, Registro y `Program Files\RandyDesk`).
pub fn run_uninstall_app_worker(wait_pid: u32) -> Result<()> {
    if wait_pid != 0 {
        crate::updater::wait_for_pid_exit(wait_pid, 6_000);
    }
    crate::single_instance::close_other_gui_instances();
    std::thread::sleep(Duration::from_millis(350));

    if let Err(err) = randydesk_host::win_service::uninstall_service_now() {
        warn!("Error desinstalando RandyDeskService (continuando): {err:#}");
    }

    let _ = fs::remove_file(START_MENU_SHORTCUT);
    let _ = fs::remove_file(PUBLIC_DESKTOP_SHORTCUT);
    delete_uninstall_registry();

    let install_dir = PathBuf::from(INSTALL_DIR);
    remove_install_dir_contents(&install_dir);

    // Programa borrado silencioso del temporal si estamos corriendo desde `%TEMP%`.
    if let Ok(cur) = std::env::current_exe() {
        schedule_uninstaller_cleanup_for_exe(&cur, &std::env::temp_dir());
    }

    info!("RandyDesk desinstalado limpiamente de Windows.");
    Ok(())
}

/// Actualiza `DisplayVersion` y `EstimatedSize` en Aplicaciones instaladas tras una auto-actualización.
pub fn refresh_installed_registry_version(target_exe: &Path, version: &str) {
    if !paths_equal_ci(target_exe, &installed_exe_path()) {
        return;
    }
    if read_reg_string(HKEY_LOCAL_MACHINE, UNINSTALL_REG_SUBKEY, "DisplayName").is_none() {
        return;
    }
    if let Err(err) = write_uninstall_registry(target_exe, version) {
        warn!("No se pudo refrescar DisplayVersion en el Registro: {err:#}");
    }
}

/// Programa borrado silencioso de un binario temporal en `%TEMP%` tras cerrar el proceso actual.
pub fn schedule_self_cleanup(path: &Path) {
    let p = path.to_string_lossy().replace('"', "");
    if p.is_empty() {
        return;
    }
    let script = format!("ping 127.0.0.1 -n 3 > nul & del /F /Q \"{p}\" > nul 2>&1");
    let _ = Command::new("cmd.exe")
        .raw_arg("/C")
        .raw_arg(&script)
        .current_dir(std::env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

/// Programa borrado silencioso del directorio temporal del desinstalador (`%TEMP%\RandyDesk_uninstaller\`) tras salir.
pub fn schedule_dir_cleanup(dir: &Path) {
    let d = dir.to_string_lossy().replace('"', "");
    if d.is_empty() {
        return;
    }
    let script = format!(
        "ping 127.0.0.1 -n 3 > nul & rmdir /S /Q \"{d}\" > nul 2>&1 & if exist \"{d}\" (ping 127.0.0.1 -n 4 > nul & rmdir /S /Q \"{d}\" > nul 2>&1)"
    );
    let _ = Command::new("cmd.exe")
        .raw_arg("/C")
        .raw_arg(&script)
        .current_dir(std::env::temp_dir())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

fn prepare_temp_uninstaller_in(current_exe: &Path, temp_root: &Path) -> Result<PathBuf> {
    if randydesk_host::win_service::has_flutter_runtime_siblings(current_exe) {
        let dir = temp_root.join(TEMP_UNINSTALLER_DIR);
        fs::create_dir_all(&dir)
            .with_context(|| format!("no se pudo crear {}", dir.display()))?;
        let dst_exe = dir.join(INSTALL_EXE_NAME);
        randydesk_host::win_service::replace_file_with_retries(current_exe, &dst_exe)
            .context("no se pudo preparar el desinstalador temporal en %TEMP%")?;
        if let Some(src_dir) = current_exe.parent() {
            for dll in UNINSTALL_DLL_SIBLINGS {
                let src_dll = src_dir.join(dll);
                if src_dll.is_file() {
                    randydesk_host::win_service::replace_file_with_retries(
                        &src_dll,
                        &dir.join(dll),
                    )
                    .with_context(|| {
                        format!("no se pudo copiar {dll} al desinstalador temporal en %TEMP%")
                    })?;
                }
            }
        }
        Ok(dst_exe)
    } else {
        let temp_copy = temp_root.join(TEMP_UNINSTALLER_LEGACY_EXE);
        randydesk_host::win_service::replace_file_with_retries(current_exe, &temp_copy)
            .context("no se pudo preparar el desinstalador temporal en %TEMP%")?;
        Ok(temp_copy)
    }
}

fn cleanup_failed_temp_uninstaller(launcher: &Path, original_exe: &Path) {
    if paths_equal_ci(launcher, original_exe) {
        return;
    }
    if let Some(parent) = launcher.parent() {
        if parent
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case(TEMP_UNINSTALLER_DIR))
        {
            let _ = fs::remove_dir_all(parent);
            return;
        }
    }
    let _ = fs::remove_file(launcher);
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum UninstallerCleanup {
    Dir(PathBuf),
    File(PathBuf),
}

fn resolve_uninstaller_cleanup(current_exe: &Path, temp_root: &Path) -> Option<UninstallerCleanup> {
    let expected_dir = temp_root.join(TEMP_UNINSTALLER_DIR);
    if current_exe
        .parent()
        .is_some_and(|parent| paths_equal_ci(parent, &expected_dir))
    {
        return Some(UninstallerCleanup::Dir(expected_dir));
    }
    if current_exe
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case(TEMP_UNINSTALLER_LEGACY_EXE))
        && current_exe
            .parent()
            .is_some_and(|parent| paths_equal_ci(parent, temp_root))
    {
        return Some(UninstallerCleanup::File(current_exe.to_path_buf()));
    }
    None
}

fn schedule_uninstaller_cleanup_for_exe(current_exe: &Path, temp_root: &Path) {
    match resolve_uninstaller_cleanup(current_exe, temp_root) {
        Some(UninstallerCleanup::Dir(dir)) => schedule_dir_cleanup(&dir),
        Some(UninstallerCleanup::File(file)) => schedule_self_cleanup(&file),
        None => {}
    }
}

fn remove_install_dir_contents(install_dir: &Path) {
    let data_dir = install_dir.join(randydesk_host::win_service::FLUTTER_RUNTIME_DATA_DIR);
    let mut bundle_files = vec![INSTALL_EXE_NAME.to_string()];
    for name in randydesk_host::win_service::FLUTTER_RUNTIME_SIBLING_FILES {
        bundle_files.push((*name).to_string());
    }

    for _ in 0..15 {
        if !install_dir.exists() {
            break;
        }
        if data_dir.exists() {
            let _ = fs::remove_dir_all(&data_dir);
        }
        for fname in &bundle_files {
            let p = install_dir.join(fname);
            if p.exists() {
                let _ = fs::remove_file(&p);
            }
            let mut old = p.into_os_string();
            old.push(".old");
            let old_path = PathBuf::from(old);
            if old_path.exists() {
                let _ = fs::remove_file(&old_path);
            }
        }
        if fs::remove_dir_all(install_dir).is_ok() || !install_dir.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Relanza el ejecutable bajo el shell del usuario (`explorer.exe`) para evitar heredar token UAC en WebView2.
pub fn relaunch_user_process(exe_path: &Path) {
    let spawned = Command::new("explorer.exe")
        .arg(exe_path)
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    if spawned.is_err() {
        let _ = Command::new(exe_path).spawn();
    }
}

fn build_install_args(host_id: Option<&str>, source_dir: Option<&Path>, wait_pid: u32) -> String {
    let mut s = String::from("--install-app");
    if let Some(hid) = host_id.filter(|v| !v.trim().is_empty()) {
        s.push_str(&format!(" --host-id \"{}\"", hid.replace('"', "")));
    }
    if let Some(dir) = source_dir {
        let dir_str = dir.to_string_lossy();
        if !dir_str.trim().is_empty() {
            s.push_str(&format!(" --source-dir \"{}\"", dir_str.replace('"', "")));
        }
    }
    if wait_pid != 0 {
        s.push_str(&format!(" --wait-pid {wait_pid}"));
    }
    s
}

fn launch_elevated(exe: &Path, params: &str) -> Result<()> {
    let exe_w = HSTRING::from(exe.as_os_str());
    let params_w = HSTRING::from(params);
    let ret = unsafe {
        ShellExecuteW(
            HWND::default(),
            w!("runas"),
            PCWSTR::from_raw(exe_w.as_ptr()),
            PCWSTR::from_raw(params_w.as_ptr()),
            PCWSTR::null(),
            SW_HIDE,
        )
    };
    if (ret.0 as isize) <= 32 {
        return Err(anyhow!(
            "Elevación UAC cancelada o rechazada por Windows (código {})",
            ret.0 as isize
        ));
    }
    Ok(())
}

fn create_shortcut(lnk_path: &str, target_exe: &Path, description: &str) -> Result<()> {
    let esc = |s: &str| s.replace('\'', "''");
    let target_str = target_exe.to_string_lossy();
    let work_dir = target_exe
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_else(|| INSTALL_DIR.to_string());
    let script = format!(
        "$s=(New-Object -ComObject WScript.Shell).CreateShortcut('{}');$s.TargetPath='{}';$s.WorkingDirectory='{}';$s.IconLocation='{},0';$s.Description='{}';$s.Save()",
        esc(lnk_path),
        esc(&target_str),
        esc(&work_dir),
        esc(&target_str),
        esc(description),
    );
    let status = Command::new("powershell.exe")
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-WindowStyle",
            "Hidden",
            "-Command",
            &script,
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .context("no se pudo invocar PowerShell para crear acceso directo")?;
    if !status.success() {
        return Err(anyhow!("falló creación de acceso directo {lnk_path}"));
    }
    Ok(())
}

fn write_uninstall_registry(target_exe: &Path, version: &str) -> Result<()> {
    let subkey_w = HSTRING::from(UNINSTALL_REG_SUBKEY);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR::from_raw(subkey_w.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut hkey,
            None,
        )
    };
    if status.is_err() {
        return Err(anyhow!("no se pudo abrir/crear clave Uninstall en HKLM"));
    }

    let exe_str = target_exe.to_string_lossy().to_string();
    let size_kb = compute_installed_size_kb(target_exe);
    let uninstall_cmd = format!("\"{exe_str}\" --uninstall-app");
    let icon_str = format!("{exe_str},0");

    let res = (|| -> Result<()> {
        set_reg_sz(hkey, "DisplayName", "RandyDesk")?;
        set_reg_sz(hkey, "DisplayVersion", version)?;
        set_reg_sz(hkey, "Publisher", "Flavio Morales")?;
        set_reg_sz(hkey, "InstallLocation", INSTALL_DIR)?;
        set_reg_sz(hkey, "DisplayIcon", &icon_str)?;
        set_reg_sz(hkey, "UninstallString", &uninstall_cmd)?;
        set_reg_sz(
            hkey,
            "URLInfoAbout",
            "https://github.com/Flavio6931/randydesk",
        )?;
        set_reg_dword(hkey, "NoModify", 1)?;
        set_reg_dword(hkey, "NoRepair", 1)?;
        set_reg_dword(hkey, "EstimatedSize", size_kb)?;
        Ok(())
    })();

    unsafe {
        let _ = RegCloseKey(hkey);
    }
    res
}

fn compute_installed_size_kb(target_exe: &Path) -> u32 {
    let Ok(exe_meta) = fs::metadata(target_exe) else {
        return 19_000;
    };
    let mut total_bytes = exe_meta.len();
    if let Some(dir) = target_exe.parent() {
        for name in randydesk_host::win_service::FLUTTER_RUNTIME_SIBLING_FILES {
            if let Ok(meta) = fs::metadata(dir.join(name)) {
                total_bytes = total_bytes.saturating_add(meta.len());
            }
        }
        let data_dir = dir.join(randydesk_host::win_service::FLUTTER_RUNTIME_DATA_DIR);
        if data_dir.is_dir() {
            total_bytes = total_bytes.saturating_add(dir_size_bytes(&data_dir));
        }
    }
    ((total_bytes / 1024).min(u32::MAX as u64)) as u32
}

fn dir_size_bytes(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut total = 0u64;
    for entry in entries.flatten() {
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_dir() {
            total = total.saturating_add(dir_size_bytes(&entry.path()));
        } else if ft.is_file() {
            if let Ok(meta) = entry.metadata() {
                total = total.saturating_add(meta.len());
            }
        }
    }
    total
}

fn delete_uninstall_registry() {
    let subkey_w = HSTRING::from(UNINSTALL_REG_SUBKEY);
    unsafe {
        let _ = RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR::from_raw(subkey_w.as_ptr()));
    }
}

fn set_reg_sz(hkey: HKEY, name: &str, value: &str) -> Result<()> {
    let name_w = HSTRING::from(name);
    let mut wide: Vec<u16> = value.encode_utf16().collect();
    wide.push(0);
    let bytes = unsafe {
        std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * std::mem::size_of::<u16>())
    };
    let status = unsafe {
        RegSetValueExW(
            hkey,
            PCWSTR::from_raw(name_w.as_ptr()),
            0,
            REG_SZ,
            Some(bytes),
        )
    };
    if status.is_err() {
        return Err(anyhow!("error escribiendo valor de registro {name}"));
    }
    Ok(())
}

fn set_reg_dword(hkey: HKEY, name: &str, value: u32) -> Result<()> {
    let name_w = HSTRING::from(name);
    let bytes = value.to_le_bytes();
    let status = unsafe {
        RegSetValueExW(
            hkey,
            PCWSTR::from_raw(name_w.as_ptr()),
            0,
            REG_DWORD,
            Some(&bytes),
        )
    };
    if status.is_err() {
        return Err(anyhow!("error escribiendo DWORD de registro {name}"));
    }
    Ok(())
}

fn read_reg_string(root: HKEY, subkey: &str, value_name: &str) -> Option<String> {
    let subkey_w = HSTRING::from(subkey);
    let mut hkey = HKEY::default();
    let open = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR::from_raw(subkey_w.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
    };
    if open.is_err() {
        return None;
    }

    let name_w = HSTRING::from(value_name);
    let mut buf = [0u16; 256];
    let mut len = (buf.len() * std::mem::size_of::<u16>()) as u32;
    let query = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR::from_raw(name_w.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut len),
        )
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    if query.is_err() {
        return None;
    }
    let u16_len = (len as usize) / 2;
    let trimmed = buf[..u16_len.min(buf.len())]
        .iter()
        .copied()
        .take_while(|&c| c != 0)
        .collect::<Vec<u16>>();
    let s = String::from_utf16_lossy(&trimmed).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_windows_paths_case_insensitively() {
        assert!(paths_equal_ci(
            Path::new(r"C:\Program Files\RandyDesk\RandyDesk.exe"),
            Path::new(r"\\?\c:/program files/randydesk/randydesk.exe")
        ));
        assert!(!paths_equal_ci(
            Path::new(r"C:\Users\Flavio\Downloads\RandyDesk.exe"),
            Path::new(r"C:\Program Files\RandyDesk\RandyDesk.exe")
        ));
    }

    #[test]
    fn builds_install_cli_arguments_safely() {
        assert_eq!(
            build_install_args(
                Some("482910331"),
                Some(Path::new(r"C:\Users\Flavio\AppData\Roaming\RandyDesk\config")),
                1234
            ),
            "--install-app --host-id \"482910331\" --source-dir \"C:\\Users\\Flavio\\AppData\\Roaming\\RandyDesk\\config\" --wait-pid 1234"
        );
        assert_eq!(build_install_args(None, None, 0), "--install-app");
    }

    struct TempDirGuard(PathBuf);

    impl TempDirGuard {
        fn new(label: &str) -> Self {
            let unique = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0);
            let dir = std::env::temp_dir().join(format!(
                "randydesk_installer_test_{label}_{}_{}",
                std::process::id(),
                unique
            ));
            fs::create_dir_all(&dir).expect("create temp test dir");
            Self(dir)
        }
    }

    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn copy_runtime_bundle_siblings_copies_flutter_bundle_and_skips_single_exe() {
        let root = TempDirGuard::new("bundle_copy");
        let flutter_src = root.0.join("flutter_src");
        let flutter_dst = root.0.join("program_files_flutter");
        fs::create_dir_all(flutter_src.join("data").join("flutter_assets").join("fonts"))
            .expect("create flutter_assets");

        let src_exe = flutter_src.join("RandyDesk.exe");
        fs::write(&src_exe, vec![b'M', b'Z', 1, 2]).unwrap();
        fs::write(flutter_src.join("flutter_windows.dll"), vec![1u8; 2048]).unwrap();
        fs::write(flutter_src.join("librandydesk.dll"), vec![2u8; 4096]).unwrap();
        fs::write(flutter_src.join("native_assets.json"), b"{}").unwrap();
        fs::write(flutter_src.join("data").join("app.so"), vec![3u8; 4096]).unwrap();
        fs::write(
            flutter_src
                .join("data")
                .join("flutter_assets")
                .join("fonts")
                .join("MaterialIcons.otf"),
            b"font-bytes",
        )
        .unwrap();

        randydesk_host::win_service::copy_runtime_bundle_siblings(&src_exe, &flutter_dst)
            .expect("copy flutter runtime siblings");

        assert_eq!(
            fs::read(flutter_dst.join("flutter_windows.dll")).unwrap().len(),
            2048
        );
        assert_eq!(
            fs::read(flutter_dst.join("librandydesk.dll")).unwrap().len(),
            4096
        );
        assert_eq!(
            fs::read(flutter_dst.join("native_assets.json")).unwrap(),
            b"{}"
        );
        assert_eq!(
            fs::read(flutter_dst.join("data").join("app.so")).unwrap().len(),
            4096
        );
        assert_eq!(
            fs::read(
                flutter_dst
                    .join("data")
                    .join("flutter_assets")
                    .join("fonts")
                    .join("MaterialIcons.otf")
            )
            .unwrap(),
            b"font-bytes"
        );

        let dst_exe = flutter_dst.join("RandyDesk.exe");
        fs::write(&dst_exe, vec![b'M', b'Z', 0, 0]).unwrap();
        assert_eq!(compute_installed_size_kb(&dst_exe), 10);

        let single_src = root.0.join("single_src");
        let single_dst = root.0.join("program_files_single");
        fs::create_dir_all(&single_src).unwrap();
        let single_exe = single_src.join("RandyDesk.exe");
        fs::write(&single_exe, b"single").unwrap();
        randydesk_host::win_service::copy_runtime_bundle_siblings(&single_exe, &single_dst)
            .expect("single-exe noop");
        assert!(!single_dst.exists());
    }

    #[test]
    fn prepare_temp_uninstaller_stages_flutter_dlls_or_single_exe() {
        let root = TempDirGuard::new("temp_uninst");
        let temp_root = root.0.join("temp");
        fs::create_dir_all(&temp_root).unwrap();

        // Flutter install layout
        let flutter_dir = root.0.join("pf_flutter");
        fs::create_dir_all(flutter_dir.join("data")).unwrap();
        let flutter_exe = flutter_dir.join("RandyDesk.exe");
        fs::write(&flutter_exe, b"flutter-exe").unwrap();
        fs::write(flutter_dir.join("librandydesk.dll"), b"ffi-dll").unwrap();
        fs::write(flutter_dir.join("flutter_windows.dll"), b"flutter-dll").unwrap();
        fs::write(flutter_dir.join("data").join("app.so"), b"aot").unwrap();

        let staged_flutter = prepare_temp_uninstaller_in(&flutter_exe, &temp_root)
            .expect("stage flutter uninstaller");
        let expected_dir = temp_root.join(TEMP_UNINSTALLER_DIR);
        assert_eq!(staged_flutter, expected_dir.join("RandyDesk.exe"));
        assert_eq!(fs::read(&staged_flutter).unwrap(), b"flutter-exe");
        assert_eq!(
            fs::read(expected_dir.join("librandydesk.dll")).unwrap(),
            b"ffi-dll"
        );
        assert_eq!(
            fs::read(expected_dir.join("flutter_windows.dll")).unwrap(),
            b"flutter-dll"
        );
        assert!(!expected_dir.join("data").exists());
        assert_eq!(
            resolve_uninstaller_cleanup(&staged_flutter, &temp_root),
            Some(UninstallerCleanup::Dir(expected_dir.clone()))
        );

        // Single-exe install layout
        let single_dir = root.0.join("pf_single");
        fs::create_dir_all(&single_dir).unwrap();
        let single_exe = single_dir.join("RandyDesk.exe");
        fs::write(&single_exe, b"tauri-exe").unwrap();

        let staged_single = prepare_temp_uninstaller_in(&single_exe, &temp_root)
            .expect("stage single-exe uninstaller");
        assert_eq!(staged_single, temp_root.join(TEMP_UNINSTALLER_LEGACY_EXE));
        assert_eq!(fs::read(&staged_single).unwrap(), b"tauri-exe");
        assert_eq!(
            resolve_uninstaller_cleanup(&staged_single, &temp_root),
            Some(UninstallerCleanup::File(staged_single))
        );

        // Portable path outside %TEMP% must never trigger temp cleanup
        assert_eq!(resolve_uninstaller_cleanup(&single_exe, &temp_root), None);
    }

    #[test]
    fn remove_install_dir_contents_removes_flutter_bundle_cleanly() {
        let root = TempDirGuard::new("remove_bundle");
        let install_dir = root.0.join("RandyDesk");
        let config_dir = root.0.join("ProgramData_RandyDesk");
        fs::create_dir_all(install_dir.join("data").join("flutter_assets")).unwrap();
        fs::create_dir_all(&config_dir).unwrap();

        fs::write(install_dir.join("RandyDesk.exe"), b"exe").unwrap();
        fs::write(install_dir.join("flutter_windows.dll"), b"flutter").unwrap();
        fs::write(install_dir.join("librandydesk.dll"), b"ffi").unwrap();
        fs::write(install_dir.join("native_assets.json"), b"{}").unwrap();
        fs::write(install_dir.join("RandyDesk.exe.old"), b"old").unwrap();
        fs::write(install_dir.join("data").join("app.so"), b"aot").unwrap();
        fs::write(
            install_dir
                .join("data")
                .join("flutter_assets")
                .join("AssetManifest.bin"),
            b"manifest",
        )
        .unwrap();
        fs::write(config_dir.join("host_id.txt"), b"123456789").unwrap();

        remove_install_dir_contents(&install_dir);

        assert!(!install_dir.exists());
        assert!(config_dir.join("host_id.txt").exists());
    }
}
