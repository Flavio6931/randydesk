//! Manejo temprano de flags CLI internos (servicio Windows SYSTEM, worker, instalador, updater y helpers drop/recycle).

use std::ffi::CStr;
use std::os::raw::c_char;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tracing::error;

static CLEANUP_FILE_SEEN: AtomicBool = AtomicBool::new(false);

/// Inicializa `tracing_subscriber` de forma idempotente (nivel por defecto `info`).
pub(crate) fn init_logging() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();
}

/// Instala el proveedor criptográfico `ring` de `rustls` de forma idempotente.
pub(crate) fn install_crypto_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// Indica si el lanzamiento actual recibió `--cleanup-file` (requiere espera de gracia single-instance).
pub(crate) fn cleanup_file_was_seen() -> bool {
    if CLEANUP_FILE_SEEN.load(Ordering::Relaxed) {
        return true;
    }
    std::env::args().any(|a| a == "--cleanup-file")
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|pair| pair[0] == flag)
        .map(|pair| pair[1].clone())
}

fn exit_from_result(label: &str, res: anyhow::Result<()>) -> i32 {
    match res {
        Ok(()) => 0,
        Err(err) => {
            error!("Error en flag CLI {label}: {err:#}");
            1
        }
    }
}

/// Convierte `argc`/`argv` C UTF-8 en `Vec<String>` tolerando punteros nulos o secuencias no UTF-8.
///
/// # Safety
/// Si `argc > 0` y `argv` no es nulo, `argv` debe apuntar a al menos `argc` punteros `const char*` válidos (o nulos).
pub(crate) unsafe fn collect_c_args(argc: i32, argv: *const *const c_char) -> Vec<String> {
    if argc <= 0 || argv.is_null() {
        return Vec::new();
    }
    let slice = std::slice::from_raw_parts(argv, argc as usize);
    let mut out = Vec::with_capacity(slice.len());
    for &ptr in slice {
        if ptr.is_null() {
            continue;
        }
        let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
        out.push(s);
    }
    out
}

/// Ejecuta los flags CLI silenciosos de RandyDesk antes de crear la ventana Flutter.
///
/// Devuelve un código de salida `>= 0` cuando el flag fue manejado (el proceso debe salir),
/// o `-1` para continuar con el arranque GUI normal.
pub(crate) fn handle_cli_args(args: &[String]) -> i32 {
    if let Some(pos) = args.iter().position(|a| a == "--probe-drop-target") {
        let parsed = (|| -> anyhow::Result<(i32, i32)> {
            let x = args
                .get(pos + 1)
                .ok_or_else(|| anyhow::anyhow!("falta coordenada x en --probe-drop-target"))?
                .parse::<i32>()
                .map_err(|e| anyhow::anyhow!("coordenada x inválida en --probe-drop-target: {e}"))?;
            let y = args
                .get(pos + 2)
                .ok_or_else(|| anyhow::anyhow!("falta coordenada y en --probe-drop-target"))?
                .parse::<i32>()
                .map_err(|e| anyhow::anyhow!("coordenada y inválida en --probe-drop-target: {e}"))?;
            Ok((x, y))
        })();
        return match parsed {
            Ok((x, y)) => exit_from_result(
                "--probe-drop-target",
                randydesk_host::drop_target::run_probe_drop_target_cli(x, y),
            ),
            Err(_) => 1,
        };
    }

    if args.iter().any(|a| a == "--recycle-file") {
        let Some(recycle_path) = arg_value(args, "--recycle-file") else {
            return 1;
        };
        return match randydesk_host::drop_target::run_recycle_file_cli(&PathBuf::from(recycle_path))
        {
            Ok(()) => 0,
            Err(_) => 1,
        };
    }

    if args.iter().any(|a| a == "--service") {
        init_logging();
        return exit_from_result("--service", randydesk_host::win_service::run_windows_service());
    }

    if args.iter().any(|a| a == "--install-service") {
        init_logging();
        let host_id = arg_value(args, "--host-id");
        let source_dir = arg_value(args, "--source-dir").map(PathBuf::from);
        return exit_from_result(
            "--install-service",
            randydesk_host::win_service::install_service_now(
                host_id.as_deref(),
                source_dir.as_deref(),
            ),
        );
    }

    if args.iter().any(|a| a == "--uninstall-service") {
        init_logging();
        return exit_from_result(
            "--uninstall-service",
            randydesk_host::win_service::uninstall_service_now(),
        );
    }

    if args.iter().any(|a| a == "--install-app") {
        init_logging();
        let host_id = arg_value(args, "--host-id");
        let source_dir = arg_value(args, "--source-dir").map(PathBuf::from);
        let wait_pid = arg_value(args, "--wait-pid")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        return exit_from_result(
            "--install-app",
            randydesk_core::installer::run_install_app(
                host_id.as_deref(),
                source_dir.as_deref(),
                wait_pid,
            ),
        );
    }

    if args.iter().any(|a| a == "--uninstall-app") {
        init_logging();
        return exit_from_result(
            "--uninstall-app",
            randydesk_core::installer::run_uninstall_app_entry(),
        );
    }

    if args.iter().any(|a| a == "--uninstall-app-worker") {
        init_logging();
        let wait_pid = arg_value(args, "--wait-pid")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        return exit_from_result(
            "--uninstall-app-worker",
            randydesk_core::installer::run_uninstall_app_worker(wait_pid),
        );
    }

    if args.iter().any(|a| a == "--apply-update") {
        init_logging();
        let Some(target) = arg_value(args, "--target").map(PathBuf::from) else {
            error!("falta --target en --apply-update");
            return 1;
        };
        let wait_pid = arg_value(args, "--wait-pid")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        let reinstall_service = args.iter().any(|a| a == "--reinstall-service");
        return exit_from_result(
            "--apply-update",
            randydesk_core::updater::run_apply_update(&target, wait_pid, reinstall_service),
        );
    }

    if let Some(cleanup_path) = arg_value(args, "--cleanup-file") {
        CLEANUP_FILE_SEEN.store(true, Ordering::Relaxed);
        randydesk_core::updater::run_cleanup_temp_file(PathBuf::from(cleanup_path));
    }

    if args.iter().any(|a| a == "--host-worker") {
        install_crypto_provider();
        init_logging();
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(rt) => rt,
            Err(err) => {
                error!("no se pudo crear runtime Tokio para --host-worker: {err}");
                return 1;
            }
        };
        return exit_from_result(
            "--host-worker",
            randydesk_host::win_service::run_host_worker(
                runtime.handle(),
                env!("CARGO_PKG_VERSION"),
            ),
        );
    }

    -1
}
