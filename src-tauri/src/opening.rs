//! Makes sure that opening DroidDock always shows something: its window, and
//! the reason in it if the page inside cannot start.

// Only WebKit on Linux says when its page crashed.
#![cfg_attr(not(target_os = "linux"), allow(dead_code))]

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};
use tokio::time::{sleep, timeout};

/// The page normally shows within a second. After this, the window opens
/// anyway and says that DroidDock is starting.
const SHOW: Duration = Duration::from_secs(3);
/// After this, something is wrong.
const GIVE_UP: Duration = Duration::from_secs(15);
const CRASHES: usize = 4;
const CRASH_WINDOW: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct Opening {
    ready: AtomicBool,
    told: AtomicBool,
    crashes: Mutex<VecDeque<Instant>>,
}

impl Opening {
    /// The page runs and has asked for its first data.
    pub fn is_ready(&self) {
        self.ready.store(true, Ordering::Relaxed);
    }

    /// Counts a crash. False when there were too many in a short time.
    fn crashed(&self, now: Instant) -> bool {
        let mut crashes = self.crashes.lock().unwrap_or_else(|e| e.into_inner());
        crashes.push_back(now);
        while crashes.front().is_some_and(|&t| now.duration_since(t) > CRASH_WINDOW) {
            crashes.pop_front();
        }
        crashes.len() < CRASHES
    }
}

pub async fn watch(app: AppHandle) {
    let is_ready = || app.state::<Opening>().ready.load(Ordering::Relaxed);
    sleep(SHOW).await;
    if is_ready() {
        return;
    }
    show(&app);
    sleep(GIVE_UP - SHOW).await;
    if !is_ready() {
        explain(app.clone(), "its page did not open in time".into()).await;
    }
}

/// Whether to open the page again after it crashed. If not, the user is told.
pub fn may_try_again(app: &AppHandle, reason: &str) -> bool {
    if app.state::<Opening>().crashed(Instant::now()) {
        return true;
    }
    show(app);
    tauri::async_runtime::spawn(explain(app.clone(), reason.to_string()));
    false
}

fn show(app: &AppHandle) {
    if app.state::<super::Ending>().started.load(Ordering::Relaxed) {
        return;
    }
    if let Some(window) = app.get_webview_window("main") {
        window.show().ok();
    }
}

/// Puts the reason in the window. If even that does not work, in a message of
/// its own.
async fn explain(app: AppHandle, reason: String) {
    if app.state::<super::Ending>().started.load(Ordering::Relaxed)
        || app.state::<Opening>().told.swap(true, Ordering::Relaxed)
    {
        return;
    }
    eprintln!("DroidDock could not start: {reason}");
    let (answer, answered) = tokio::sync::oneshot::channel();
    let answer = Mutex::new(Some(answer));
    if let Some(window) = app.get_webview_window("main") {
        window
            .eval_with_callback(script(&reason), move |said| {
                if let Some(answer) = answer.lock().ok().and_then(|mut a| a.take()) {
                    answer.send(said.contains("shown")).ok();
                }
            })
            .ok();
    }
    if !matches!(timeout(Duration::from_secs(3), answered).await, Ok(Ok(true))) {
        let text = format!(
            "DroidDock could not start: {reason}.\n\nClose it and open it again. If this stays, restart the computer, or install DroidDock again."
        );
        // Linux shows it from any thread. Mac and Windows want the main one.
        if cfg!(target_os = "linux") {
            std::thread::spawn(move || tell(&text));
        } else {
            app.run_on_main_thread(move || tell(&text)).ok();
        }
    }
}

/// Keeps a reason that the page gave itself. Works on a page that never
/// loaded too, where the web view shows its own error or nothing.
fn script(reason: &str) -> String {
    let reason = serde_json::to_string(reason).unwrap_or_default();
    format!(
        "(() => {{
          const place = document.getElementById('starting');
          if (place && place.textContent.includes('could not start')) return 'shown';
          if (place && window.cannotStart) window.cannotStart({reason});
          else document.body.innerText = 'DroidDock could not start: ' + {reason} +
            '.\\n\\nClose it and open it again. If this stays, install DroidDock again.\\n\\n' + document.body.innerText;
          return 'shown';
        }})()"
    )
}

/// A plain message, for when there is no page to put it in.
pub fn tell(text: &str) {
    eprintln!("{text}");
    rfd::MessageDialog::new().set_title("DroidDock").set_level(rfd::MessageLevel::Error).set_description(text).show();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_that_keeps_crashing_is_not_opened_for_ever() {
        let opening = Opening::default();
        let start = Instant::now();
        let after = |seconds| start + Duration::from_secs(seconds);
        assert!(opening.crashed(after(0)) && opening.crashed(after(1)) && opening.crashed(after(2)));
        assert!(!opening.crashed(after(3)));
        // One crash now and then is fine.
        let opening = Opening::default();
        assert!((0..10).all(|n| opening.crashed(after(n * 40))));
    }

    #[test]
    fn the_reason_cannot_break_out_of_its_text() {
        assert!(script("it's \"broken\"\n</script>").contains(r#"cannotStart("it's \"broken\"\n</script>")"#));
    }
}
