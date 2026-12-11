//! Punto de entrada unificado de RandyDesk nativo (Rust + Iced 0.14, servicio Windows SYSTEM, worker y CLI).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod format;
mod icons;
mod keymap_iced;
mod remote_canvas;
mod state_ui;
mod theme;
mod tray;
mod views;

use anyhow::Result;
use app::{install_boot_context, BootContext, RandyDeskApp};
use randydesk_core::single_instance::acquire_single_instance_or_restore;
use randydesk_core::state::AppState;
use std::path::PathBuf;
use std::sync::Arc;
use tray::TrayController;

fn init_logging() {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info")),
        )
        .try_init();
}

fn arg_value(args: &[String], flag: &str) -> Option<String> {
    args.windows(2)
        .find(|pair| pair[0] == flag)
        .map(|pair| pair[1].clone())
}

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();

    // Flags CLI internos silenciosos (antes de Iced, logging y mutex single-instance).
    if let Some(pos) = args.iter().position(|a| a == "--probe-drop-target") {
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
        return randydesk_host::drop_target::run_probe_drop_target_cli(x, y);
    }

    if args.iter().any(|a| a == "--recycle-file") {
        let recycle_path = arg_value(&args, "--recycle-file")
            .ok_or_else(|| anyhow::anyhow!("falta ruta en --recycle-file"))?;
        return randydesk_host::drop_target::run_recycle_file_cli(&PathBuf::from(recycle_path));
    }

    if args.iter().any(|a| a == "--service") {
        init_logging();
        return randydesk_host::win_service::run_windows_service();
    }

    if args.iter().any(|a| a == "--install-service") {
        init_logging();
        let host_id = arg_value(&args, "--host-id");
        let source_dir = arg_value(&args, "--source-dir").map(PathBuf::from);
        return randydesk_host::win_service::install_service_now(
            host_id.as_deref(),
            source_dir.as_deref(),
        );
    }

    if args.iter().any(|a| a == "--uninstall-service") {
        init_logging();
        return randydesk_host::win_service::uninstall_service_now();
    }

    if args.iter().any(|a| a == "--install-app") {
        init_logging();
        let host_id = arg_value(&args, "--host-id");
        let source_dir = arg_value(&args, "--source-dir").map(PathBuf::from);
        let wait_pid = arg_value(&args, "--wait-pid")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        return randydesk_core::installer::run_install_app(
            host_id.as_deref(),
            source_dir.as_deref(),
            wait_pid,
        );
    }

    if args.iter().any(|a| a == "--uninstall-app") {
        init_logging();
        return randydesk_core::installer::run_uninstall_app_entry();
    }

    if args.iter().any(|a| a == "--uninstall-app-worker") {
        init_logging();
        let wait_pid = arg_value(&args, "--wait-pid")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        return randydesk_core::installer::run_uninstall_app_worker(wait_pid);
    }

    if args.iter().any(|a| a == "--apply-update") {
        init_logging();
        let target = arg_value(&args, "--target")
            .map(PathBuf::from)
            .ok_or_else(|| anyhow::anyhow!("falta --target en --apply-update"))?;
        let wait_pid = arg_value(&args, "--wait-pid")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        let reinstall_service = args.iter().any(|a| a == "--reinstall-service");
        return randydesk_core::updater::run_apply_update(&target, wait_pid, reinstall_service);
    }

    if let Some(cleanup_path) = arg_value(&args, "--cleanup-file") {
        randydesk_core::updater::run_cleanup_temp_file(PathBuf::from(cleanup_path));
    }

    rustls::crypto::ring::default_provider()
        .install_default()
        .map_err(|_| anyhow::anyhow!("no se pudo instalar el proveedor criptográfico ring"))?;

    init_logging();

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    if args.iter().any(|a| a == "--host-worker") {
        return randydesk_host::win_service::run_host_worker(
            runtime.handle(),
            env!("CARGO_PKG_VERSION"),
        );
    }

    let retry_ms = if arg_value(&args, "--cleanup-file").is_some() {
        2500
    } else {
        0
    };
    let Some(_single_instance) = acquire_single_instance_or_restore(retry_ms) else {
        return Ok(());
    };

    let core = Arc::new(AppState::new(runtime.handle().clone()));
    let (native_tx, native_rx) = tokio::sync::mpsc::unbounded_channel();
    let tray = TrayController::start(Arc::clone(&core.tray_stop), native_tx.clone());

    install_boot_context(
        BootContext {
            core: Arc::clone(&core),
            native_tx,
            tray,
        },
        native_rx,
    );

    let res = iced::daemon(RandyDeskApp::boot, RandyDeskApp::update, RandyDeskApp::view)
        .title(RandyDeskApp::title)
        .theme(RandyDeskApp::theme)
        .subscription(RandyDeskApp::subscription)
        .antialiasing(true)
        .run();

    core.shutdown_all();
    res.map_err(|e| anyhow::anyhow!("error ejecutando RandyDesk Iced: {e}"))
}
