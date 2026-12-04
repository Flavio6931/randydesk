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
    let norm = |p: &Path| {
        p.to_string_lossy()
            .trim_start_matches(r"\\?\")
            .replace('/', "\\")
            .to_lowercase()
    };
    norm(a) == norm(b)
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
        let temp_copy = std::env::temp_dir().join("RandyDesk_uninstaller.exe");
        fs::copy(&current, &temp_copy)
            .context("no se pudo preparar el desinstalador temporal en %TEMP%")?;
        temp_copy
    } else {
        current
    };
    let params = format!("--uninstall-app-worker --wait-pid {}", std::process::id());
    launch_elevated(&launcher, &params)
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
    crate::tray::close_other_gui_instances();
    let _ = randydesk_host::win_service::stop_service_now(Duration::from_secs(5));
    std::thread::sleep(Duration::from_millis(450));

    let current = std::env::current_exe().context("no se pudo leer ruta del instalador")?;
    let target_dir = PathBuf::from(INSTALL_DIR);
    fs::create_dir_all(&target_dir)
        .with_context(|| format!("no se pudo crear {}", target_dir.display()))?;
    let target_exe = target_dir.join(INSTALL_EXE_NAME);

    if !paths_equal_ci(&current, &target_exe) {
        replace_file_with_retries(&current, &target_exe)?;
    }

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
        let temp_copy = std::env::temp_dir().join("RandyDesk_uninstaller.exe");
        let _ = fs::copy(&current, &temp_copy);
        return launch_elevated(&temp_copy, "--uninstall-app-worker");
    }
    run_uninstall_app_worker(0)
}

/// Ejecuta la desinstalación real (detiene servicio, borra accesos directos, Registro y `Program Files\RandyDesk`).
pub fn run_uninstall_app_worker(wait_pid: u32) -> Result<()> {
    if wait_pid != 0 {
        crate::updater::wait_for_pid_exit(wait_pid, 6_000);
    }
    crate::tray::close_other_gui_instances();
    std::thread::sleep(Duration::from_millis(350));

    if let Err(err) = randydesk_host::win_service::uninstall_service_now() {
        warn!("Error desinstalando RandyDeskService (continuando): {err:#}");
    }

    let _ = fs::remove_file(START_MENU_SHORTCUT);
    let _ = fs::remove_file(PUBLIC_DESKTOP_SHORTCUT);
    delete_uninstall_registry();

    let install_dir = PathBuf::from(INSTALL_DIR);
    for _ in 0..15 {
        if !install_dir.exists() || fs::remove_dir_all(&install_dir).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }

    // Programa borrado silencioso del temporal si estamos corriendo desde `%TEMP%`.
    if let Ok(cur) = std::env::current_exe() {
        if cur
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.eq_ignore_ascii_case("RandyDesk_uninstaller.exe"))
        {
            schedule_self_cleanup(&cur);
        }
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
    let p = path.to_string_lossy().to_string();
    let _ = Command::new("cmd.exe")
        .args(["/C", &format!("ping 127.0.0.1 -n 3 > nul & del /F /Q \"{p}\"")])
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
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

fn replace_file_with_retries(src: &Path, dst: &Path) -> Result<()> {
    let mut backup = dst.as_os_str().to_os_string();
    backup.push(".old");
    let backup_path = PathBuf::from(backup);
    let mut last_err = None;

    for _ in 0..25 {
        if backup_path.exists() {
            let _ = fs::remove_file(&backup_path);
        }
        if dst.exists() {
            if let Err(err) = fs::rename(dst, &backup_path) {
                last_err = Some(err);
                std::thread::sleep(Duration::from_millis(200));
                continue;
            }
        }
        match fs::copy(src, dst) {
            Ok(_) => {
                let _ = fs::remove_file(&backup_path);
                return Ok(());
            }
            Err(err) => {
                last_err = Some(err);
                if backup_path.exists() && !dst.exists() {
                    let _ = fs::rename(&backup_path, dst);
                }
                std::thread::sleep(Duration::from_millis(200));
            }
        }
    }

    Err(anyhow!(
        "No se pudo copiar hacia {}: {:?}",
        dst.display(),
        last_err
    ))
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
    let size_kb = fs::metadata(target_exe)
        .map(|m| (m.len() / 1024) as u32)
        .unwrap_or(19_000);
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
}
