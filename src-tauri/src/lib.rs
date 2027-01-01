//! The DroidDock window, and the `droiddock` terminal commands.

pub mod cli;
mod commands;
mod screen;
mod shortcut;

use droiddock_core::hub::{Hub, Places};
use tauri::{Emitter, Manager, WindowEvent};

pub fn run() {
    // WebKit on Linux can show an empty window with Nvidia's driver. Without a
    // graphics card, drawing plainly takes a quarter of the processor time and
    // half the memory. Switching off its DMABUF renderer instead would be
    // lighter still, but then newer WebKits crash when they play video.
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_COMPOSITING_MODE").is_none() && (has_nvidia() || !has_graphics_card()) {
        std::env::set_var("WEBKIT_DISABLE_COMPOSITING_MODE", "1");
    }

    let hub = Hub::new(Places::usual());
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            if let Some(window) = app.get_webview_window("main") {
                window.unminimize().ok();
                window.set_focus().ok();
            }
        }))
        .manage(hub.clone())
        .manage(screen::Screens::default())
        .invoke_handler(commands::all())
        .setup(move |app| {
            let run = hub.clone();
            tauri::async_runtime::spawn(async move { run.run().await });
            let handle = app.handle().clone();
            let mut events = hub.events();
            tauri::async_runtime::spawn(async move {
                use tokio::sync::broadcast::error::RecvError;
                loop {
                    match events.recv().await {
                        Ok(event) => {
                            handle.emit("hub", event).ok();
                        }
                        // The screen was too slow and missed some. The next
                        // full picture puts everything right.
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });
            #[cfg(target_os = "linux")]
            open_page_again_after_a_crash(app);
            commands::use_theme(app.handle(), hub.state().settings.theme);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let hub = window.state::<Hub>().inner().clone();
                // The emulator needs a moment to shut down. The window goes
                // away at once, and the app ends when that is done.
                api.prevent_close();
                window.hide().ok();
                let app = window.app_handle().clone();
                tauri::async_runtime::spawn(async move {
                    app.state::<screen::Screens>().close_all();
                    hub.close().await;
                    app.exit(0);
                });
            }
        })
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|_, _| {}),
        Err(e) => {
            eprintln!("DroidDock could not open its window: {e}");
            std::process::exit(1);
        }
    }
}

#[cfg(target_os = "linux")]
fn has_nvidia() -> bool {
    std::path::Path::new("/proc/driver/nvidia/version").exists()
}

#[cfg(target_os = "linux")]
fn has_graphics_card() -> bool {
    let Ok(files) = std::fs::read_dir("/dev/dri") else { return false };
    files.flatten().any(|f| f.file_name().to_string_lossy().starts_with("renderD"))
}

/// The page runs in a process of its own. If that one crashes, the window
/// would stay frozen. The devices and their logs are not touched by this.
#[cfg(target_os = "linux")]
fn open_page_again_after_a_crash(app: &tauri::App) {
    use webkit2gtk::WebViewExt;
    if let Some(window) = app.get_webview_window("main") {
        window
            .with_webview(|view| {
                view.inner().connect_web_process_terminated(|view, why| {
                    eprintln!("The page stopped ({why:?}) and is opened again");
                    view.reload();
                });
            })
            .ok();
    }
}
