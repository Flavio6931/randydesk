//! Auto-actualizador obligatorio en vivo desde GitHub Releases (descarga verificada PE + reemplazo seguro).

use anyhow::{anyhow, Context, Result};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tracing::{info, warn};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND};
use windows::Win32::System::Threading::{
    OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE,
};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;

pub const GITHUB_LATEST_RELEASE_URL: &str =
    "https://api.github.com/repos/Flavio6931/randydesk/releases/latest";
pub const GITHUB_LATEST_REDIRECT_URL: &str =
    "https://github.com/Flavio6931/randydesk/releases/latest";
const GITHUB_DOWNLOAD_BASE: &str = "https://github.com/Flavio6931/randydesk/releases/download";
pub const RELEASE_ASSET_NAME: &str = "RandyDesk.exe";
pub const RELEASE_SHA256_ASSET_NAME: &str = "RandyDesk.exe.sha256";
pub const MIN_VALID_EXE_BYTES: u64 = 1_000_000;
const TEMP_UPDATE_PREFIX: &str = "RandyDesk_update_";
const BACKGROUND_CHECK_INTERVAL: Duration = Duration::from_secs(20);
const DOWNLOAD_WRITE_BUF_BYTES: usize = 1024 * 1024;

/// Metadatos de una nueva versión disponible en GitHub Releases.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReleaseInfo {
    pub version: String,
    pub download_url: String,
    pub sha256_url: Option<String>,
    pub asset_size: u64,
}

/// Estado interno del ciclo de actualización.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available(ReleaseInfo),
    Downloading { version: String, percent: u8 },
    Applying { version: String },
    Error(String),
}

/// DTO JSON devuelto por `get_update_state`.
#[derive(Debug, Clone, Serialize)]
pub struct UpdateStateDto {
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub mandatory: bool,
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Parsea una etiqueta semver (`v1.0.0`, `0.9.9-rc1`) a `(major, minor, patch)`.
pub fn parse_semver(raw: &str) -> Option<(u32, u32, u32)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u32>().ok()?;
    let minor = parts.next()?.parse::<u32>().ok()?;
    let patch = parts.next()?.parse::<u32>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

/// Devuelve `true` solo si `latest` es estrictamente mayor que `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

/// Valida que el archivo descargado comience con la cabecera PE de Windows (`MZ`).
pub fn is_valid_pe_header(bytes: &[u8]) -> bool {
    bytes.len() >= 2 && bytes[0] == b'M' && bytes[1] == b'Z'
}

/// Verifica que `path` apunte exclusivamente al binario temporal propio en `%TEMP%`.
pub fn is_safe_temp_cleanup_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    if !name.starts_with(TEMP_UPDATE_PREFIX) || !name.ends_with(".exe") {
        return false;
    }
    let Some(parent) = path.parent() else {
        return false;
    };
    let temp_dir = std::env::temp_dir();
    let p_canon = fs::canonicalize(parent).unwrap_or_else(|_| parent.to_path_buf());
    let t_canon = fs::canonicalize(&temp_dir).unwrap_or(temp_dir);
    p_canon == t_canon
}

/// Extrae la etiqueta de versión desde la cabecera `Location` de GitHub (`.../releases/tag/v1.0.0`).
pub fn parse_release_tag_from_location(location: &str) -> Option<String> {
    let trimmed = location.trim().split(['?', '#']).next()?;
    let (_, after) = trimmed.rsplit_once("/releases/tag/")?;
    let tag = after.trim_matches('/');
    if tag.is_empty() || parse_semver(tag).is_none() {
        return None;
    }
    Some(tag.to_string())
}

/// Controlador asíncrono de actualizaciones en vivo sin dependencias de UI.
pub struct UpdaterController {
    state: Arc<Mutex<UpdateState>>,
    mandatory_release: Arc<Mutex<Option<ReleaseInfo>>>,
    rt_handle: tokio::runtime::Handle,
}

impl UpdaterController {
    /// Inicia el controlador, comprueba al arrancar y vigila GitHub cada 20 segundos.
    pub fn new(rt_handle: tokio::runtime::Handle) -> Self {
        let ctrl = Self {
            state: Arc::new(Mutex::new(UpdateState::Idle)),
            mandatory_release: Arc::new(Mutex::new(None)),
            rt_handle,
        };
        ctrl.check_now(true);
        ctrl.spawn_live_watcher();
        ctrl
    }

    fn spawn_live_watcher(&self) {
        let state = Arc::clone(&self.state);
        let mandatory = Arc::clone(&self.mandatory_release);
        self.rt_handle.spawn(async move {
            let mut ticker = tokio::time::interval(BACKGROUND_CHECK_INTERVAL);
            ticker.tick().await;
            loop {
                ticker.tick().await;
                let already_mandatory = mandatory.lock().map(|g| g.is_some()).unwrap_or(false);
                if already_mandatory {
                    continue;
                }
                let busy = state
                    .lock()
                    .map(|g| {
                        matches!(
                            *g,
                            UpdateState::Checking
                                | UpdateState::Downloading { .. }
                                | UpdateState::Applying { .. }
                        )
                    })
                    .unwrap_or(false);
                if busy {
                    continue;
                }
                if let Ok(Some(info)) = fetch_latest_release().await {
                    if let Ok(mut mg) = mandatory.lock() {
                        *mg = Some(info.clone());
                    }
                    if let Ok(mut sg) = state.lock() {
                        if !matches!(
                            *sg,
                            UpdateState::Downloading { .. } | UpdateState::Applying { .. }
                        ) {
                            *sg = UpdateState::Available(info);
                        }
                    }
                }
            }
        });
    }

    /// Devuelve el DTO serializable del estado actual para `get_update_state`.
    pub fn snapshot(&self) -> UpdateStateDto {
        let mandatory_ver = self
            .mandatory_release
            .lock()
            .ok()
            .and_then(|g| g.as_ref().map(|r| r.version.clone()));
        let mandatory = mandatory_ver.is_some();
        let st = self
            .state
            .lock()
            .map(|g| g.clone())
            .unwrap_or(UpdateState::Idle);
        match st {
            UpdateState::Idle => UpdateStateDto {
                kind: "idle".into(),
                version: mandatory_ver,
                percent: None,
                error: None,
                mandatory,
            },
            UpdateState::Checking => UpdateStateDto {
                kind: "checking".into(),
                version: mandatory_ver,
                percent: None,
                error: None,
                mandatory,
            },
            UpdateState::UpToDate => UpdateStateDto {
                kind: "up_to_date".into(),
                version: None,
                percent: None,
                error: None,
                mandatory,
            },
            UpdateState::Available(info) => UpdateStateDto {
                kind: "available".into(),
                version: Some(info.version),
                percent: None,
                error: None,
                mandatory: true,
            },
            UpdateState::Downloading { version, percent } => UpdateStateDto {
                kind: "downloading".into(),
                version: Some(version),
                percent: Some(percent),
                error: None,
                mandatory,
            },
            UpdateState::Applying { version } => UpdateStateDto {
                kind: "applying".into(),
                version: Some(version),
                percent: Some(100),
                error: None,
                mandatory,
            },
            UpdateState::Error(err) => UpdateStateDto {
                kind: "error".into(),
                version: mandatory_ver,
                percent: None,
                error: Some(err),
                mandatory,
            },
        }
    }

    /// Lanza una comprobación manual o silenciosa contra GitHub Releases.
    pub fn check_now(&self, silent_errors: bool) {
        {
            let Ok(mut guard) = self.state.lock() else {
                return;
            };
            if matches!(
                *guard,
                UpdateState::Checking
                    | UpdateState::Downloading { .. }
                    | UpdateState::Applying { .. }
            ) {
                return;
            }
            *guard = UpdateState::Checking;
        }
        let state = Arc::clone(&self.state);
        let mandatory = Arc::clone(&self.mandatory_release);
        self.rt_handle.spawn(async move {
            let next_state = match fetch_latest_release().await {
                Ok(Some(info)) => {
                    if let Ok(mut mg) = mandatory.lock() {
                        *mg = Some(info.clone());
                    }
                    UpdateState::Available(info)
                }
                Ok(None) => UpdateState::UpToDate,
                Err(err) => {
                    warn!("No se pudo consultar actualizaciones: {err:#}");
                    if silent_errors {
                        UpdateState::Idle
                    } else {
                        UpdateState::Error(format!("{err}"))
                    }
                }
            };
            if let Ok(mut guard) = state.lock() {
                *guard = next_state;
            }
        });
    }

    /// Descarga la Release disponible, valida el ejecutable PE, lanza `--apply-update` y ejecuta `on_ready_to_exit`.
    pub fn apply_now<F>(&self, reinstall_service: bool, on_ready_to_exit: F) -> Result<(), String>
    where
        F: FnOnce() + Send + 'static,
    {
        let info = self
            .mandatory_release
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .ok_or_else(|| "No hay ninguna actualización disponible para aplicar.".to_string())?;
        {
            let mut guard = self
                .state
                .lock()
                .map_err(|_| "Estado interno bloqueado".to_string())?;
            if matches!(
                *guard,
                UpdateState::Downloading { .. } | UpdateState::Applying { .. }
            ) {
                return Ok(());
            }
            *guard = UpdateState::Downloading {
                version: info.version.clone(),
                percent: 0,
            };
        }

        let state = Arc::clone(&self.state);
        self.rt_handle.spawn(async move {
            match download_and_spawn_updater(&info, reinstall_service, &state).await {
                Ok(()) => {
                    on_ready_to_exit();
                }
                Err(err) => {
                    warn!("Fallo al aplicar actualización v{}: {err:#}", info.version);
                    if let Ok(mut guard) = state.lock() {
                        *guard = UpdateState::Error(format!("{err}"));
                    }
                }
            }
        });
        Ok(())
    }
}

async fn fetch_latest_tag_via_redirect() -> Result<Option<String>> {
    let client = reqwest::Client::builder()
        .user_agent(format!("RandyDesk/{}", env!("CARGO_PKG_VERSION")))
        .timeout(Duration::from_secs(8))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .context("no se pudo inicializar cliente HTTP para redirección")?;

    let resp = client
        .head(GITHUB_LATEST_REDIRECT_URL)
        .send()
        .await
        .context("sin conexión con GitHub Releases")?;

    if let Some(loc) = resp.headers().get(reqwest::header::LOCATION) {
        if let Ok(loc_str) = loc.to_str() {
            return Ok(parse_release_tag_from_location(loc_str));
        }
    }
    Ok(None)
}

async fn fetch_latest_release_via_api() -> Result<Option<ReleaseInfo>> {
    let client = build_http_client(Duration::from_secs(10))?;
    let resp = client
        .get(GITHUB_LATEST_RELEASE_URL)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .context("sin conexión con GitHub API")?;

    if !resp.status().is_success() {
        return Err(anyhow!("GitHub respondió HTTP {}", resp.status().as_u16()));
    }

    let raw_bytes = resp
        .bytes()
        .await
        .context("error leyendo respuesta de GitHub")?;
    let rel: GithubRelease =
        serde_json::from_slice(&raw_bytes).context("respuesta JSON inválida de GitHub")?;
    if rel.draft || rel.prerelease {
        return Ok(None);
    }
    if !is_newer_version(env!("CARGO_PKG_VERSION"), &rel.tag_name) {
        return Ok(None);
    }

    let sha256_url = rel
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case(RELEASE_SHA256_ASSET_NAME))
        .map(|a| a.browser_download_url.clone());

    let asset = rel
        .assets
        .into_iter()
        .find(|a| a.name.eq_ignore_ascii_case(RELEASE_ASSET_NAME))
        .ok_or_else(|| {
            anyhow!(
                "la Release {} no incluye {}",
                rel.tag_name,
                RELEASE_ASSET_NAME
            )
        })?;

    let clean_ver = rel.tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    Ok(Some(ReleaseInfo {
        version: clean_ver,
        download_url: asset.browser_download_url,
        sha256_url,
        asset_size: asset.size,
    }))
}

/// Construye directamente `ReleaseInfo` desde el tag devuelto por la redirección HTTP de GitHub.
fn build_direct_release_info(tag: &str) -> ReleaseInfo {
    let trimmed_tag = tag.trim();
    let clean_ver = trimmed_tag.trim_start_matches(['v', 'V']).to_string();
    ReleaseInfo {
        version: clean_ver,
        download_url: format!("{GITHUB_DOWNLOAD_BASE}/{trimmed_tag}/{RELEASE_ASSET_NAME}"),
        sha256_url: Some(format!(
            "{GITHUB_DOWNLOAD_BASE}/{trimmed_tag}/{RELEASE_SHA256_ASSET_NAME}"
        )),
        asset_size: 0,
    }
}

async fn fetch_latest_release() -> Result<Option<ReleaseInfo>> {
    match fetch_latest_tag_via_redirect().await {
        Ok(Some(tag)) => {
            if !is_newer_version(env!("CARGO_PKG_VERSION"), &tag) {
                return Ok(None);
            }
            return Ok(Some(build_direct_release_info(&tag)));
        }
        Ok(None) => {}
        Err(head_err) => {
            return fetch_latest_release_via_api().await.map_err(|_| head_err);
        }
    }

    fetch_latest_release_via_api().await
}

/// Indica si una versión exige obligatoriamente validación criptográfica SHA-256 (`>= 1.0.7`).
fn release_requires_sha256(version: &str) -> bool {
    parse_semver(version)
        .map(|v| v >= (1, 0, 7))
        .unwrap_or(false)
}

async fn download_and_spawn_updater(
    info: &ReleaseInfo,
    reinstall_service: bool,
    state: &Arc<Mutex<UpdateState>>,
) -> Result<()> {
    let requires_sha256 = release_requires_sha256(&info.version);
    if requires_sha256 && info.sha256_url.is_none() {
        return Err(anyhow!(
            "la Release v{} no incluye el manifiesto de integridad {}",
            info.version,
            RELEASE_SHA256_ASSET_NAME
        ));
    }

    let client = build_http_client(Duration::from_secs(120))?;
    let temp_exe = std::env::temp_dir().join(format!("{TEMP_UPDATE_PREFIX}{}.exe", info.version));
    if temp_exe.exists() {
        let _ = fs::remove_file(&temp_exe);
    }

    let download_exe_fut = async {
        let resp = client
            .get(&info.download_url)
            .send()
            .await
            .context("error descargando actualización")?;

        if !resp.status().is_success() {
            return Err(anyhow!(
                "descarga rechazada (HTTP {})",
                resp.status().as_u16()
            ));
        }

        let total_bytes = resp.content_length().unwrap_or(info.asset_size);
        let file = File::create(&temp_exe).context("no se pudo crear temporal en %TEMP%")?;
        let mut writer = BufWriter::with_capacity(DOWNLOAD_WRITE_BUF_BYTES, file);
        let mut hasher = Sha256::new();
        let mut stream = resp.bytes_stream();
        let mut downloaded: u64 = 0;
        let mut last_pct: u8 = 0;

        while let Some(chunk) = stream.next().await {
            let data = chunk.context("descarga interrumpida")?;
            writer
                .write_all(&data)
                .context("error escribiendo temporal")?;
            hasher.update(&data);
            downloaded += data.len() as u64;

            if let Some(raw_pct) = downloaded.saturating_mul(100).checked_div(total_bytes) {
                let pct = raw_pct.min(99) as u8;
                if pct != last_pct {
                    last_pct = pct;
                    if let Ok(mut guard) = state.lock() {
                        *guard = UpdateState::Downloading {
                            version: info.version.clone(),
                            percent: pct,
                        };
                    }
                }
            }
        }
        writer.flush().context("error sincronizando temporal")?;
        drop(writer);

        let digest = hasher.finalize();
        let mut hex = String::with_capacity(64);
        for b in digest {
            use std::fmt::Write;
            let _ = write!(&mut hex, "{b:02x}");
        }
        Ok((downloaded, hex))
    };

    // Descargamos el ejecutable y el manifiesto SHA-256 en paralelo reutilizando el mismo cliente HTTP.
    let fetch_sha_fut = fetch_release_sha256(&client, info, requires_sha256);
    let (download_res, sha_res) = tokio::join!(download_exe_fut, fetch_sha_fut);

    let (downloaded, actual_sha256) = match download_res {
        Ok(pair) => pair,
        Err(err) => {
            let _ = fs::remove_file(&temp_exe);
            return Err(err);
        }
    };

    if downloaded < MIN_VALID_EXE_BYTES || (info.asset_size > 0 && downloaded != info.asset_size) {
        let _ = fs::remove_file(&temp_exe);
        return Err(anyhow!(
            "tamaño inválido tras descargar ({downloaded} bytes)"
        ));
    }

    // Verificación criptográfica SHA-256 en tiempo constante contra RandyDesk.exe.sha256 del Release.
    let expected_sha256 = match sha_res {
        Ok(expected) => expected,
        Err(err) => {
            let _ = fs::remove_file(&temp_exe);
            return Err(err);
        }
    };
    if let Err(err) =
        verify_expected_sha256(&info.version, expected_sha256.as_deref(), &actual_sha256)
    {
        let _ = fs::remove_file(&temp_exe);
        return Err(err);
    }

    let mut header = [0u8; 2];
    let valid_pe = File::open(&temp_exe)
        .and_then(|mut f| f.read_exact(&mut header))
        .is_ok()
        && is_valid_pe_header(&header);
    if !valid_pe {
        let _ = fs::remove_file(&temp_exe);
        return Err(anyhow!(
            "el binario descargado no es un ejecutable PE válido"
        ));
    }

    if let Ok(mut guard) = state.lock() {
        *guard = UpdateState::Applying {
            version: info.version.clone(),
        };
    }

    let target_exe =
        std::env::current_exe().context("no se pudo resolver el ejecutable actual")?;
    let current_pid = std::process::id();
    let need_elevation = (reinstall_service || !can_write_in_dir(target_exe.parent()))
        && !randydesk_host::input::is_process_elevated();

    spawn_apply_process(
        &temp_exe,
        &target_exe,
        current_pid,
        reinstall_service,
        need_elevation,
    )?;
    info!(
        "Actualizador v{} lanzado hacia {}",
        info.version,
        target_exe.display()
    );
    Ok(())
}

fn build_http_client(timeout: Duration) -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(format!("RandyDesk/{}", env!("CARGO_PKG_VERSION")))
        .timeout(timeout)
        .build()
        .context("no se pudo inicializar cliente HTTP TLS")
}

fn can_write_in_dir(dir: Option<&Path>) -> bool {
    let Some(dir) = dir else {
        return false;
    };
    let probe = dir.join(format!(".rd_write_test_{}", std::process::id()));
    match File::create(&probe) {
        Ok(f) => {
            drop(f);
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn quote_win_arg(arg: &str) -> String {
    format!("\"{}\"", arg.replace('"', "\\\""))
}

fn spawn_apply_process(
    temp_exe: &Path,
    target_exe: &Path,
    wait_pid: u32,
    reinstall_service: bool,
    elevate: bool,
) -> Result<()> {
    let target_str = target_exe.to_string_lossy().to_string();
    let pid_str = wait_pid.to_string();

    if elevate {
        let mut params = format!(
            "--apply-update --target {} --wait-pid {}",
            quote_win_arg(&target_str),
            pid_str
        );
        if reinstall_service {
            params.push_str(" --reinstall-service");
        }
        let exe_w = HSTRING::from(temp_exe.as_os_str());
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
                "elevación UAC cancelada o fallida (código {})",
                ret.0 as isize
            ));
        }
        return Ok(());
    }

    let mut cmd = std::process::Command::new(temp_exe);
    cmd.args([
        "--apply-update",
        "--target",
        &target_str,
        "--wait-pid",
        &pid_str,
    ]);
    if reinstall_service {
        cmd.arg("--reinstall-service");
    }
    cmd.spawn()
        .context("no se pudo iniciar el proceso de reemplazo")?;
    Ok(())
}

/// Espera de forma acotada a que termine un proceso Windows antes de reemplazar binarios.
pub fn wait_for_pid_exit(pid: u32, timeout_ms: u32) {
    if pid == 0 {
        return;
    }
    unsafe {
        if let Ok(proc_h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(proc_h, timeout_ms);
            let _ = CloseHandle(proc_h);
        }
    }
}

/// Indica si el estado del servicio Windows exige detenerlo antes de reemplazar el ejecutable.
fn service_needs_stop(status: randydesk_host::win_service::ServiceStatusKind) -> bool {
    matches!(
        status,
        randydesk_host::win_service::ServiceStatusKind::Running
            | randydesk_host::win_service::ServiceStatusKind::Pending
    )
}

/// Espera al cierre del proceso anterior, reemplaza el ejecutable, actualiza `SYSTEM` si aplica y relanza.
pub fn run_apply_update(target: &Path, wait_pid: u32, reinstall_service: bool) -> Result<()> {
    wait_for_pid_exit(wait_pid, 12_000);

    crate::single_instance::close_other_gui_instances();
    let target_is_installed =
        crate::installer::paths_equal_ci(target, &crate::installer::installed_exe_path());
    // Si la app está instalada en Program Files junto con RandyDeskService, detenemos el servicio solo si está activo.
    if (reinstall_service || target_is_installed)
        && service_needs_stop(randydesk_host::win_service::query_service_status())
    {
        let _ = randydesk_host::win_service::stop_service_now(Duration::from_secs(4));
    }

    let new_exe = std::env::current_exe().context("no se pudo leer ruta del actualizador")?;
    let mut backup_path = PathBuf::from(target.as_os_str());
    let mut os = backup_path.into_os_string();
    os.push(".old");
    backup_path = PathBuf::from(os);

    let mut replaced = false;
    let mut last_err = None;
    for _ in 0..30 {
        if backup_path.exists() {
            let _ = fs::remove_file(&backup_path);
        }
        if target.exists() {
            if let Err(err) = fs::rename(target, &backup_path) {
                last_err = Some(err);
                std::thread::sleep(Duration::from_millis(150));
                continue;
            }
        }
        match fs::copy(&new_exe, target) {
            Ok(_) => {
                replaced = true;
                break;
            }
            Err(err) => {
                last_err = Some(err);
                if backup_path.exists() && !target.exists() {
                    let _ = fs::rename(&backup_path, target);
                }
                std::thread::sleep(Duration::from_millis(150));
            }
        }
    }

    if !replaced {
        return Err(anyhow!(
            "no se pudo reemplazar {}: {:?}",
            target.display(),
            last_err
        ));
    }

    if backup_path.exists() {
        let _ = fs::remove_file(&backup_path);
    }

    crate::installer::refresh_installed_registry_version(target, env!("CARGO_PKG_VERSION"));

    if reinstall_service {
        let svc_res = if target_is_installed {
            randydesk_host::win_service::refresh_service_after_binary_update()
        } else {
            randydesk_host::win_service::install_service_now(None, None)
        };
        if let Err(err) = svc_res {
            warn!("No se pudo actualizar RandyDeskService tras actualizar: {err:#}");
        }
    }

    if target_is_installed && randydesk_host::input::is_process_elevated() {
        crate::installer::relaunch_user_process(target);
        crate::installer::schedule_self_cleanup(&new_exe);
    } else {
        let _ = std::process::Command::new(target)
            .arg("--cleanup-file")
            .arg(&new_exe)
            .spawn();
    }
    Ok(())
}

/// Extrae un hash SHA-256 hexadecimal (64 caracteres) desde un archivo `.sha256` estándar.
pub fn parse_sha256_manifest(raw: &str) -> Option<String> {
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let token = trimmed.split_whitespace().next()?;
        if token.len() == 64 && token.chars().all(|c| c.is_ascii_hexdigit()) {
            return Some(token.to_ascii_lowercase());
        }
    }
    None
}

/// Compara dos hashes hexadecimales de 64 caracteres en tiempo constante.
fn constant_time_hex_eq(a: &str, b: &str) -> bool {
    let ab = a.as_bytes();
    let bb = b.as_bytes();
    if ab.len() != bb.len() || ab.len() != 64 {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

/// Descarga y parsea el hash SHA-256 esperado desde `RandyDesk.exe.sha256` en paralelo al binario.
async fn fetch_release_sha256(
    client: &reqwest::Client,
    info: &ReleaseInfo,
    requires_sha256: bool,
) -> Result<Option<String>> {
    let Some(ref sha_url) = info.sha256_url else {
        if requires_sha256 {
            return Err(anyhow!(
                "la Release v{} no incluye el manifiesto de integridad {}",
                info.version,
                RELEASE_SHA256_ASSET_NAME
            ));
        }
        return Ok(None);
    };

    let resp = client
        .get(sha_url)
        .send()
        .await
        .context("error descargando manifiesto SHA-256 de la actualización")?;

    if resp.status() == reqwest::StatusCode::NOT_FOUND && !requires_sha256 {
        return Ok(None);
    }
    if !resp.status().is_success() {
        return Err(anyhow!(
            "no se pudo descargar {} (HTTP {})",
            RELEASE_SHA256_ASSET_NAME,
            resp.status().as_u16()
        ));
    }

    let text = resp
        .text()
        .await
        .context("error leyendo manifiesto SHA-256")?;
    let expected = parse_sha256_manifest(&text)
        .ok_or_else(|| anyhow!("formato inválido en {RELEASE_SHA256_ASSET_NAME}"))?;
    Ok(Some(expected))
}

/// Verifica en tiempo constante que el hash SHA-256 real coincida con el manifiesto oficial.
fn verify_expected_sha256(
    version: &str,
    expected_sha256: Option<&str>,
    actual_sha256: &str,
) -> Result<()> {
    let requires_sha256 = release_requires_sha256(version);
    let Some(expected) = expected_sha256 else {
        if requires_sha256 {
            return Err(anyhow!(
                "la Release v{} no incluye el manifiesto de integridad {}",
                version,
                RELEASE_SHA256_ASSET_NAME
            ));
        }
        return Ok(());
    };

    if !constant_time_hex_eq(expected, actual_sha256) {
        return Err(anyhow!(
            "verificación SHA-256 fallida: el binario descargado no coincide con el hash oficial"
        ));
    }
    info!(
        "Integridad SHA-256 verificada para RandyDesk v{} ({})",
        version, actual_sha256
    );
    Ok(())
}

/// Elimina en segundo plano el binario temporal descargado en `%TEMP%` tras reiniciar ya actualizado.
pub fn run_cleanup_temp_file(path: PathBuf) {
    if !is_safe_temp_cleanup_path(&path) {
        return;
    }
    std::thread::spawn(move || {
        for _ in 0..15 {
            if !path.exists() || fs::remove_file(&path).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sha256_manifest_formats_and_rejects_invalid() {
        let upper = "A1B2C3D4".repeat(8);
        let lower = upper.to_ascii_lowercase();
        assert_eq!(
            parse_sha256_manifest(&format!("{upper}  RandyDesk.exe\n")),
            Some(lower.clone())
        );
        assert_eq!(
            parse_sha256_manifest(&format!("# checksum\n{lower}\n")),
            Some(lower.clone())
        );
        assert_eq!(parse_sha256_manifest("not-a-hash RandyDesk.exe"), None);
        assert_eq!(parse_sha256_manifest(&"a".repeat(63)), None);
        assert!(constant_time_hex_eq(&lower, &lower));
        assert!(!constant_time_hex_eq(&lower, &"0".repeat(64)));
    }

    #[test]
    fn builds_direct_release_info_without_api_roundtrip() {
        assert_eq!(BACKGROUND_CHECK_INTERVAL, Duration::from_secs(20));
        let info = build_direct_release_info("v1.0.16");
        assert_eq!(info.version, "1.0.16");
        assert_eq!(
            info.download_url,
            "https://github.com/Flavio6931/randydesk/releases/download/v1.0.16/RandyDesk.exe"
        );
        assert_eq!(
            info.sha256_url.as_deref(),
            Some("https://github.com/Flavio6931/randydesk/releases/download/v1.0.16/RandyDesk.exe.sha256")
        );
        assert_eq!(info.asset_size, 0);
    }

    #[test]
    fn verifies_expected_sha256_policy_for_legacy_and_modern_releases() {
        let valid = "a1b2c3d4".repeat(8);
        let other = "00000000".repeat(8);
        assert!(verify_expected_sha256("1.0.16", Some(&valid), &valid).is_ok());
        assert!(verify_expected_sha256("1.0.16", Some(&valid), &other).is_err());
        assert!(verify_expected_sha256("1.0.7", None, &valid).is_err());
        assert!(verify_expected_sha256("1.0.16", None, &valid).is_err());
        assert!(verify_expected_sha256("1.0.6", None, &valid).is_ok());
    }

    #[test]
    fn stops_service_only_when_running_or_pending() {
        use randydesk_host::win_service::ServiceStatusKind;
        assert!(service_needs_stop(ServiceStatusKind::Running));
        assert!(service_needs_stop(ServiceStatusKind::Pending));
        assert!(!service_needs_stop(ServiceStatusKind::Stopped));
        assert!(!service_needs_stop(ServiceStatusKind::NotInstalled));
    }
}
