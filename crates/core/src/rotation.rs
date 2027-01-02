//! Turns the device's screen. Android would turn it straight back to how the
//! phone lies, so turning it by itself is off for as long as DroidDock has it
//! on its side.

use crate::adb::Adb;
use crate::error::{Context, Result};

/// Turns the screen to its other side. Returns what has to be given back
/// later: whether it turned by itself before.
pub async fn turn(adb: &Adb, serial: &str, by_itself_before: Option<bool>) -> Result<Option<bool>> {
    let text = adb.shell_text(serial, "settings get system accelerometer_rotation; dumpsys window displays").await?;
    let by_itself = text.lines().next().is_some_and(|l| l.trim() == "1");
    if is_on_its_side(&text).context("The device does not say how its screen is turned")? {
        give_back(adb, serial, by_itself_before.unwrap_or(false)).await?;
        return Ok(None);
    }
    adb.shell_text(serial, "settings put system accelerometer_rotation 0; settings put system user_rotation 1").await?;
    Ok(Some(by_itself))
}

/// Upright again, and turning by itself if it did before.
pub async fn give_back(adb: &Adb, serial: &str, by_itself: bool) -> Result<()> {
    let by_itself = u8::from(by_itself);
    let command =
        format!("settings put system user_rotation 0; settings put system accelerometer_rotation {by_itself}");
    adb.shell_text(serial, &command).await.map(|_| ())
}

/// Compares the size of the built-in screen now with its usual one:
/// `init=1080x2400 420dpi cur=2400x1080 app=…`.
fn is_on_its_side(text: &str) -> Option<bool> {
    // Other displays, such as the one that is being shown here, come and go.
    let (_, main) = text.split_once("mDisplayId=0")?;
    let size = |name: &str| {
        let (_, rest) = main.split_once(name)?;
        let (width, rest) = rest.split_once('x')?;
        let height: String = rest.chars().take_while(char::is_ascii_digit).collect();
        Some((width.parse::<u32>().ok()?, height.parse::<u32>().ok()?))
    };
    let (usual, now) = (size("init=")?, size("cur=")?);
    Some((usual.0 < usual.1) != (now.0 < now.1))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_when_the_screen_is_on_its_side() {
        let of = |cur: &str| {
            format!(
                "1\nWINDOW MANAGER DISPLAY CONTENTS (dumpsys window displays)\n  Display: mDisplayId=5\n    init=450x800 1dpi cur=450x800\n  Display: mDisplayId=0 (organized)\n    init=1080x2400 420dpi cur={cur} app=1x1 rng=1x1-2x2\n"
            )
        };
        assert_eq!(is_on_its_side(&of("1080x2400")), Some(false));
        assert_eq!(is_on_its_side(&of("2400x1080")), Some(true));
        assert_eq!(is_on_its_side("nothing"), None);
    }
}
