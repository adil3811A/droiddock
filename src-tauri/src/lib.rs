//! The DroidDock window, and the `droiddock` terminal commands.

pub mod cli;
mod commands;
mod opening;
mod screen;
pub mod shortcut;

use std::sync::atomic::{AtomicBool, Ordering};

use droiddock_core::hub::{Hub, Places};
use tauri::{AppHandle, Emitter, Manager, RunEvent, WindowEvent};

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
            // Opened again while the last emulator still shuts down.
            app.state::<Ending>().open_again.store(true, Ordering::Relaxed);
            if app.state::<Ending>().started.load(Ordering::Relaxed) {
                return;
            }
            if let Some(window) = app.get_webview_window("main") {
                window.show().ok();
                window.unminimize().ok();
                window.set_focus().ok();
            }
        }))
        .manage(hub.clone())
        .manage(screen::Screens::default())
        .manage(Ending::default())
        .manage(opening::Opening::default())
        .invoke_handler(commands::all())
        .setup(move |app| {
            let run = hub.clone();
            tauri::async_runtime::spawn(async move { run.run().await });
            #[cfg(unix)]
            tauri::async_runtime::spawn(end_when_told(app.handle().clone()));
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
            tauri::async_runtime::spawn(opening::watch(app.handle().clone()));
            commands::use_theme(app.handle(), hub.state().settings.theme);
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                // The emulator needs a moment to shut down. The window goes
                // away at once, and the app ends when that is done.
                api.prevent_close();
                window.hide().ok();
                end(window.app_handle());
            }
        })
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|app, event| {
            // Quit in the Mac's menu ends the app without closing its window.
            if let RunEvent::Exit = event {
                if !app.state::<Ending>().started.swap(true, Ordering::Relaxed) {
                    tauri::async_runtime::block_on(shut_everything_down(app));
                }
            }
        }),
        Err(e) => {
            opening::tell(&format!("DroidDock could not open its window: {e}"));
            std::process::exit(1);
        }
    }
}

#[derive(Default)]
struct Ending {
    started: AtomicBool,
    open_again: AtomicBool,
}

/// Shuts the emulators down, and then ends the app.
fn end(app: &AppHandle) {
    let ending = app.state::<Ending>();
    if ending.started.swap(true, Ordering::Relaxed) {
        return;
    }
    ending.open_again.store(false, Ordering::Relaxed);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        shut_everything_down(&app).await;
        match app.state::<Ending>().open_again.load(Ordering::Relaxed) {
            true => app.restart(),
            false => app.exit(0),
        }
    });
}

async fn shut_everything_down(app: &AppHandle) {
    app.state::<screen::Screens>().close_all();
    app.state::<Hub>().inner().clone().close().await;
}

/// Logging out of the computer, or Ctrl+C in a terminal.
#[cfg(unix)]
async fn end_when_told(app: AppHandle) {
    use tokio::signal::unix::{signal, SignalKind};
    let (Ok(mut terminate), Ok(mut interrupt)) = (signal(SignalKind::terminate()), signal(SignalKind::interrupt()))
    else {
        return;
    };
    tokio::select! {
        _ = terminate.recv() => {}
        _ = interrupt.recv() => {}
    }
    end(&app);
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
    let handle = app.handle().clone();
    if let Some(window) = app.get_webview_window("main") {
        window
            .with_webview(move |view| {
                view.inner().connect_web_process_terminated(move |view, why| {
                    eprintln!("The page stopped ({why:?})");
                    if opening::may_try_again(&handle, &format!("its web view stopped again and again ({why:?})")) {
                        view.reload();
                    }
                });
            })
            .ok();
    }
}
