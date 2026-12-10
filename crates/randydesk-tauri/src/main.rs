//! Punto de entrada unificado de RandyDesk v2 (Tauri v2 GUI, servicio Windows SYSTEM, worker y CLI).

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod access;
mod audio;
mod commands;
mod config;
mod decoder;
mod file_transfer;
mod host_chat;
mod host_service;
mod installer;
mod keymap;
mod presence;
mod relay_session;
mod session;
mod state;
mod tray;
mod updater;
mod win_hook;

use anyhow::Result;
use state::AppState;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{Manager, RunEvent, WindowEvent};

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

    // Flags CLI internos silenciosos (antes de Tauri, logging y mutex single-instance).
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
        return installer::run_install_app(host_id.as_deref(), source_dir.as_deref(), wait_pid);
    }

    if args.iter().any(|a| a == "--uninstall-app") {
        init_logging();
        return installer::run_uninstall_app_entry();
    }

    if args.iter().any(|a| a == "--uninstall-app-worker") {
        init_logging();
        let wait_pid = arg_value(&args, "--wait-pid")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(0);
        return installer::run_uninstall_app_worker(wait_pid);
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
        return updater::run_apply_update(&target, wait_pid, reinstall_service);
    }

    if let Some(cleanup_path) = arg_value(&args, "--cleanup-file") {
        updater::run_cleanup_temp_file(PathBuf::from(cleanup_path));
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
    let Some(_single_instance) = tray::acquire_single_instance_or_restore(retry_ms) else {
        return Ok(());
    };

    let app_state = AppState::new(runtime.handle().clone());
    let tray_stop = Arc::clone(&app_state.tray_stop);

    let app = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(app_state)
        .setup(move |app| {
            let handle = app.handle();
            if let Some(st) = handle.try_state::<AppState>() {
                st.host_chat.attach_app_handle(handle.clone());
            }
            tray::setup_tray_and_restore_listener(handle, Arc::clone(&tray_stop), |app_handle| {
                if let Some(st) = app_handle.try_state::<AppState>() {
                    st.prepare_exit();
                }
                app_handle.exit(0);
            });
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                if let Some(st) = window.app_handle().try_state::<AppState>() {
                    if !st.allow_exit.load(Ordering::Acquire) && st.minimize_to_tray_enabled() {
                        api.prevent_close();
                        if let Ok(mut hook) = st.keyboard_hook.lock() {
                            hook.suspend_on_blur();
                        }
                        let _ = window.hide();
                        return;
                    }
                    st.shutdown_all();
                }
            }
            WindowEvent::Focused(focused) => {
                if let Some(st) = window.app_handle().try_state::<AppState>() {
                    let mut resumed_sid: Option<String> = None;
                    if let Ok(mut hook) = st.keyboard_hook.lock() {
                        hook.set_window_focused(*focused);
                        if !*focused {
                            hook.suspend_on_blur();
                        } else if let Some(sid) = hook.take_suspended_session() {
                            if let Ok(tx) = st.sessions.cmd_sender(&sid) {
                                resumed_sid = Some(sid.clone());
                                hook.activate_for_session(sid, tx);
                            }
                        }
                    }
                    if let Some(sid) = resumed_sid {
                        st.sessions.sync_lock_states(&sid, true);
                    }
                }
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_host_info,
            commands::copy_text,
            commands::set_host_password,
            commands::set_host_port,
            commands::toggle_host_running,
            commands::install_or_update_service,
            commands::start_system_service,
            commands::uninstall_system_service,
            commands::relaunch_as_admin,
            commands::get_install_status,
            commands::install_app_to_windows,
            commands::uninstall_app_from_windows,
            commands::list_hosts,
            commands::save_host,
            commands::delete_host,
            commands::toggle_favorite,
            commands::get_presence,
            commands::get_settings,
            commands::set_minimize_to_tray,
            commands::hide_to_tray,
            commands::save_relay_url,
            commands::get_access_me,
            commands::login_access_credentials,
            commands::save_access_key,
            commands::clear_access_key,
            commands::admin_list_users,
            commands::admin_get_server_usage,
            commands::admin_create_user,
            commands::admin_patch_user,
            commands::admin_delete_user,
            commands::admin_update_policy,
            commands::get_update_state,
            commands::check_update_now,
            commands::apply_update_now,
            commands::open_session,
            commands::close_session,
            commands::set_h264_passthrough,
            commands::set_keyboard_capture,
            commands::set_block_remote_input,
            commands::request_remote_install,
            commands::get_session_state,
            commands::send_mouse_event,
            commands::send_wheel_event,
            commands::send_key_event,
            commands::update_session_settings,
            commands::send_special_action,
            commands::list_remote_files,
            commands::download_remote_file,
            commands::upload_remote_file,
            commands::upload_dropped_files,
            commands::cancel_file_transfer,
            commands::send_session_chat,
            commands::get_host_chat_messages,
            commands::send_host_chat_reply,
            commands::clear_host_chat,
        ])
        .build(tauri::generate_context!())
        .map_err(|e| anyhow::anyhow!("error construyendo aplicación Tauri: {e}"))?;

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            if let Some(st) = app_handle.try_state::<AppState>() {
                st.shutdown_all();
            }
        }
    });

    Ok(())
}
