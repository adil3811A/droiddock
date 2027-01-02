//! What the window can ask for. Each is one line on top of the core.

use std::sync::Mutex;

use droiddock_core::avd::{Model, NewAvd, MODELS};
use droiddock_core::control::Control;
use droiddock_core::error::{Context, Error, Result};
use droiddock_core::hub::{AndroidVersion, Hub, Offer, State as HubState};
use droiddock_core::mirror::Codec;
use droiddock_core::store::{FrameRate, Theme};
use droiddock_core::tools::Tools;
use droiddock_core::update::{NewVersion, Next};
use tauri::ipc::{Channel, InvokeResponseBody};
use tauri::{AppHandle, Manager, State, WebviewWindow};

use crate::opening::Opening;
use crate::screen::Screens;
use crate::shortcut;

type Hubs<'a> = State<'a, Hub>;

/// The window is ready: it gets everything there is to show, and appears.
#[tauri::command]
fn ready(hub: Hubs, screens: State<Screens>, window: WebviewWindow) -> HubState {
    // After a crash of the page, nobody watches the earlier screens any more.
    screens.close_all();
    hub.show(None);
    window.state::<Opening>().is_ready();
    window.show().ok();
    hub.state()
}

#[tauri::command]
fn show_device(hub: Hubs, id: Option<String>) {
    hub.show(id);
}

#[tauri::command]
fn show_all_logs(hub: Hubs, id: String, everything: bool) {
    hub.show_all_logs(&id, everything);
}

#[tauri::command]
fn pin_app(hub: Hubs, id: String, pin: bool) -> Result<()> {
    hub.pin_app(&id, pin)
}

#[tauri::command]
fn models() -> Vec<Model> {
    MODELS.to_vec()
}

#[tauri::command]
async fn android_versions(hub: Hubs<'_>) -> Result<Vec<AndroidVersion>> {
    hub.android_versions().await
}

#[tauri::command]
fn create_emulator(hub: Hubs, emulator: NewAvd) -> Result<String> {
    hub.create_emulator(&emulator)
}

// Starting programs needs the async runtime, so this one is async too.
#[tauri::command]
async fn start_emulator(hub: Hubs<'_>, id: String) -> Result<()> {
    hub.start_emulator(&id)
}

#[tauri::command]
async fn stop_emulator(hub: Hubs<'_>, id: String) -> Result<()> {
    hub.stop_emulator(&id).await
}

#[tauri::command]
async fn delete_emulator(hub: Hubs<'_>, id: String) -> Result<()> {
    hub.delete_emulator(&id).await
}

#[tauri::command]
async fn wipe_emulator(hub: Hubs<'_>, id: String) -> Result<()> {
    hub.wipe_emulator(&id).await
}

#[tauri::command]
async fn clear_saved_state(hub: Hubs<'_>, id: String) -> Result<()> {
    hub.clear_saved_state(&id).await
}

#[tauri::command]
fn set_quick_start(hub: Hubs, id: String, on: bool) -> Result<()> {
    hub.set_quick_start(&id, on)
}

#[tauri::command]
async fn start_pairing(hub: Hubs<'_>) -> Result<()> {
    hub.start_pairing()
}

#[tauri::command]
fn stop_pairing(hub: Hubs) {
    hub.stop_pairing();
}

#[tauri::command]
async fn connect_phone(hub: Hubs<'_>, id: String) -> Result<()> {
    hub.connect_phone(&id).await
}

#[tauri::command]
fn rename_phone(hub: Hubs, id: String, name: String) -> Result<()> {
    hub.rename_phone(&id, &name)
}

#[tauri::command]
async fn remove_phone(hub: Hubs<'_>, id: String) -> Result<()> {
    hub.remove_phone(&id).await
}

#[tauri::command]
async fn open_screen(
    hub: Hubs<'_>,
    screens: State<'_, Screens>,
    id: String,
    size: u32,
    fps: u32,
    codec: Codec,
    video: Channel<InvokeResponseBody>,
) -> Result<u32> {
    screens.open(&hub, &id, size, fps, codec, video).await
}

#[tauri::command]
fn close_screen(screens: State<Screens>, screen: u32) {
    screens.close(screen);
}

// Not async, so that clicks and keys stay in the order they were made.
#[tauri::command]
fn control(screens: State<Screens>, screen: u32, message: Control) -> Result<()> {
    screens.control(screen, &message)
}

#[tauri::command]
async fn rotate(hub: Hubs<'_>, id: String) -> Result<()> {
    hub.rotate(&id).await
}

#[tauri::command]
async fn screenshot(hub: Hubs<'_>, id: String) -> Result<()> {
    hub.screenshot(&id).await.map(|_| ())
}

#[tauri::command]
async fn record(hub: Hubs<'_>, id: String, on: bool) -> Result<()> {
    if on {
        return hub.start_recording(&id).await;
    }
    hub.stop_recording(&id);
    Ok(())
}

#[tauri::command]
async fn set_location(hub: Hubs<'_>, id: String, position: String, name: String) -> Result<()> {
    hub.set_location(&id, &position, &name).await
}

#[tauri::command]
async fn use_real_location(hub: Hubs<'_>, id: String) -> Result<()> {
    hub.use_real_location(&id).await
}

#[tauri::command]
async fn offer(hub: Hubs<'_>, for_emulator: bool, image: Option<String>) -> Result<Offer> {
    hub.offer(for_emulator, image.as_deref()).await
}

#[tauri::command]
async fn tools(hub: Hubs<'_>, sizes: bool) -> Result<Tools> {
    Ok(hub.tools(sizes).await)
}

#[tauri::command]
fn tools_seen(hub: Hubs) -> Result<()> {
    hub.tools_seen()
}

#[tauri::command]
async fn install(hub: Hubs<'_>, packages: Vec<String>) -> Result<()> {
    hub.install(packages).await
}

#[tauri::command]
fn stop_download(hub: Hubs) {
    hub.stop_download();
}

#[tauri::command]
fn set_theme(app: AppHandle, hub: Hubs, theme: Theme) -> Result<()> {
    use_theme(&app, theme);
    hub.change_settings(|s| s.theme = theme)
}

#[tauri::command]
fn set_frame_rate(hub: Hubs, rate: FrameRate) -> Result<()> {
    hub.change_settings(|s| s.frame_rate = rate)
}

#[tauri::command]
fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

#[tauri::command]
async fn new_version(hub: Hubs<'_>) -> Result<Option<NewVersion>> {
    hub.new_version(env!("CARGO_PKG_VERSION")).await
}

#[tauri::command]
async fn update(hub: Hubs<'_>, version: NewVersion) -> Result<Next> {
    hub.update(version).await
}

/// Opens DroidDock's own release page in the browser.
#[tauri::command]
fn open_page(url: String) -> Result<()> {
    if !url.starts_with("https://github.com/adil3811A/droiddock/") {
        return Err(Error::new("Only DroidDock's own page can be opened from here"));
    }
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(url).spawn().context("The page could not be opened")?;
    Ok(())
}

/// The window's own frame follows the chosen mode too.
pub fn use_theme(app: &AppHandle, theme: Theme) {
    let theme = match theme {
        Theme::System => None,
        Theme::Light => Some(tauri::Theme::Light),
        Theme::Dark => Some(tauri::Theme::Dark),
    };
    if let Some(window) = app.get_webview_window("main") {
        window.set_theme(theme).ok();
    }
}

/// Kept open, because on Linux the text is gone once its owner closes it.
static CLIPBOARD: Mutex<Option<arboard::Clipboard>> = Mutex::new(None);

fn with_clipboard<T>(
    work: impl FnOnce(&mut arboard::Clipboard) -> std::result::Result<T, arboard::Error>,
) -> Result<T> {
    let mut clipboard = CLIPBOARD.lock().unwrap_or_else(|e| e.into_inner());
    if clipboard.is_none() {
        *clipboard = Some(arboard::Clipboard::new().context("The clipboard could not be used")?);
    }
    work(clipboard.as_mut().expect("just opened")).context("The clipboard could not be used")
}

// The page itself may have to hand over the text, so the window's own thread
// must stay free for these two.
#[tauri::command(async)]
fn copy(text: String) -> Result<()> {
    with_clipboard(|c| c.set_text(text))
}

#[tauri::command(async)]
fn paste() -> Result<String> {
    with_clipboard(|c| c.get_text())
}

#[tauri::command]
fn terminal_command() -> shortcut::Shortcut {
    shortcut::state()
}

#[tauri::command]
fn add_terminal_command() -> Result<shortcut::Shortcut> {
    shortcut::add()
}

#[tauri::command]
fn choose_tools_folder(hub: Hubs, folder: String) -> Result<()> {
    hub.choose_tools_folder(&folder)
}

#[tauri::command]
fn usb_command() -> String {
    droiddock_core::usb::command()
}

#[tauri::command]
async fn allow_usb(hub: State<'_, Hub>) -> Result<()> {
    hub.allow_usb().await
}

/// What to do when the web view cannot play video.
#[tauri::command]
fn video_help() -> String {
    let system = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
    match video_players(&system) {
        Some(command) => format!("Your system has no video player for the live screen. In a terminal, run\n{command}\nand open DroidDock again."),
        None => "The web view of this computer cannot play video yet. Update your system, and open DroidDock again.".into(),
    }
}

/// The command that installs the players, going by `/etc/os-release`.
fn video_players(system: &str) -> Option<&'static str> {
    let is_like = |name: &str| {
        system.lines().filter(|l| l.starts_with("ID=") || l.starts_with("ID_LIKE=")).any(|l| l.contains(name))
    };
    [
        ("debian", "sudo apt install gstreamer1.0-plugins-good gstreamer1.0-libav"),
        ("fedora", "sudo dnf install gstreamer1-plugins-good gstreamer1-plugin-openh264"),
        ("arch", "sudo pacman -S gst-plugins-good gst-libav"),
        ("suse", "sudo zypper install gstreamer-plugins-good"),
    ]
    .into_iter()
    .find_map(|(name, command)| is_like(name).then_some(command))
}

pub fn all() -> impl Fn(tauri::ipc::Invoke<tauri::Wry>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        ready,
        show_device,
        show_all_logs,
        pin_app,
        models,
        android_versions,
        create_emulator,
        start_emulator,
        stop_emulator,
        delete_emulator,
        wipe_emulator,
        clear_saved_state,
        set_quick_start,
        start_pairing,
        stop_pairing,
        connect_phone,
        rename_phone,
        remove_phone,
        open_screen,
        close_screen,
        control,
        rotate,
        screenshot,
        record,
        set_location,
        use_real_location,
        offer,
        tools,
        tools_seen,
        install,
        stop_download,
        set_theme,
        set_frame_rate,
        copy,
        paste,
        terminal_command,
        add_terminal_command,
        usb_command,
        choose_tools_folder,
        allow_usb,
        video_help,
        version,
        new_version,
        update,
        open_page
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_how_to_get_the_video_players() {
        let of = |text| video_players(text).unwrap_or_default();
        assert!(of("NAME=x\nID=linuxmint\nID_LIKE=\"ubuntu debian\"\n").contains("apt"));
        assert!(of("ID=debian\n").contains("apt"));
        assert!(of("ID=manjaro\nID_LIKE=arch\n").contains("pacman"));
        assert!(of("ID=\"opensuse-tumbleweed\"\nID_LIKE=\"opensuse suse\"\n").contains("zypper"));
        assert!(of("ID=fedora\nVARIANT=arch\n").contains("dnf"));
        assert_eq!(video_players(""), None);
    }
}
