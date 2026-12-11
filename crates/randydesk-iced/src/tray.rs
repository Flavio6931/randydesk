//! Bandeja nativa de Windows (`tray-icon`) en hilo Win32 dedicado (0% CPU en reposo) y puente de eventos hacia Iced.

use randydesk_core::actions::SessionPasteNotice;
use randydesk_core::single_instance::{render_portal_r_rgba, spawn_instance_event_listener};
use randydesk_host::chat::ChatEntry;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use tokio::sync::mpsc::UnboundedSender;
use tracing::warn;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PostThreadMessageW, TranslateMessage, MSG, WM_QUIT,
};

/// Eventos nativos que despiertan o notifican al bucle principal `iced::daemon`.
#[derive(Debug, Clone)]
pub enum NativeEvent {
    OpenWindow,
    HideToTray,
    ForceExit,
    HostChatArrived(ChatEntry),
    PasteNotice(SessionPasteNotice),
    FrameUpdated(String),
}

/// Guardia RAII para detener el hilo Win32 de bandeja al salir de la aplicación.
pub struct TrayController {
    thread_id: Arc<AtomicU32>,
}

impl TrayController {
    /// Arranca el icono de bandeja nativo en un hilo Win32 dedicado y el listener de instancia única.
    pub fn start(stop_flag: Arc<AtomicBool>, tx: UnboundedSender<NativeEvent>) -> Self {
        // Listener de eventos Win32 single-instance (restaurar / cierre forzado)
        let tx_restore = tx.clone();
        let tx_exit = tx.clone();
        spawn_instance_event_listener(
            Arc::clone(&stop_flag),
            move || {
                let _ = tx_restore.send(NativeEvent::OpenWindow);
            },
            move || {
                let _ = tx_exit.send(NativeEvent::ForceExit);
            },
        );

        let thread_id = Arc::new(AtomicU32::new(0));
        let tid_slot = Arc::clone(&thread_id);

        std::thread::Builder::new()
            .name("randydesk-iced-tray".into())
            .spawn(move || {
                let tid = unsafe { GetCurrentThreadId() };
                tid_slot.store(tid, Ordering::SeqCst);

                let open_item = MenuItem::with_id("open", "Abrir RandyDesk", true, None);
                let hide_item = MenuItem::with_id("hide", "Ocultar en bandeja", true, None);
                let exit_item = MenuItem::with_id("exit", "Salir de RandyDesk", true, None);
                let menu = Menu::new();
                let _ = menu.append_items(&[&open_item, &hide_item, &exit_item]);

                let rgba = render_portal_r_rgba(32);
                let icon = match Icon::from_rgba(rgba, 32, 32) {
                    Ok(ic) => ic,
                    Err(err) => {
                        warn!("No se pudo construir el icono de bandeja: {err}");
                        return;
                    }
                };

                let tx_click = tx.clone();
                TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                    let should_open = matches!(
                        event,
                        TrayIconEvent::Click {
                            button: MouseButton::Left,
                            button_state: MouseButtonState::Up,
                            ..
                        } | TrayIconEvent::DoubleClick {
                            button: MouseButton::Left,
                            ..
                        }
                    );
                    if should_open {
                        let _ = tx_click.send(NativeEvent::OpenWindow);
                    }
                }));

                let tx_menu = tx.clone();
                MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
                    match event.id().as_ref() {
                        "open" => {
                            let _ = tx_menu.send(NativeEvent::OpenWindow);
                        }
                        "hide" => {
                            let _ = tx_menu.send(NativeEvent::HideToTray);
                        }
                        "exit" => {
                            let _ = tx_menu.send(NativeEvent::ForceExit);
                        }
                        _ => {}
                    }
                }));

                let _tray_guard = match TrayIconBuilder::new()
                    .with_menu(Box::new(menu))
                    .with_tooltip("RandyDesk — Escritorio remoto")
                    .with_icon(icon)
                    .build()
                {
                    Ok(t) => t,
                    Err(err) => {
                        warn!("No se pudo crear el icono de bandeja Win32: {err}");
                        return;
                    }
                };

                let mut msg = MSG::default();
                while !stop_flag.load(Ordering::Relaxed) {
                    let ret = unsafe { GetMessageW(&mut msg, None, 0, 0) };
                    if ret.0 <= 0 {
                        break;
                    }
                    unsafe {
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                }
            })
            .ok();

        Self { thread_id }
    }

    /// Señaliza `WM_QUIT` al hilo Win32 de bandeja para limpiar el icono al cerrar.
    pub fn shutdown(&self) {
        let tid = self.thread_id.load(Ordering::SeqCst);
        if tid != 0 {
            unsafe {
                let _ = PostThreadMessageW(
                    tid,
                    WM_QUIT,
                    windows::Win32::Foundation::WPARAM(0),
                    windows::Win32::Foundation::LPARAM(0),
                );
            }
        }
    }
}
