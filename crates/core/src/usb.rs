//! Lets the person at this Linux computer use an Android phone by USB. Most
//! systems do not allow it until a rule says so. Mac and Windows need none.

use std::process::Stdio;

use crate::error::{Context, Error, Result};

/// Goes by what makes it an Android phone with debugging on, not by its
/// maker, so one rule covers every phone.
const RULE: &str = r#"SUBSYSTEM=="usb", ENV{DEVTYPE}=="usb_device", ENV{ID_USB_INTERFACES}=="*:ff4201:*", TAG+="uaccess", MODE="0660""#;
const FILE: &str = "/etc/udev/rules.d/70-droiddock.rules";

/// What is run, in a form that can also be pasted into a terminal.
pub fn command() -> String {
    format!("echo '{RULE}' | sudo tee {FILE} && {RELOAD}", RELOAD = RELOAD.replace("udevadm", "sudo udevadm"))
}

const RELOAD: &str = "udevadm control --reload && udevadm trigger --subsystem-match=usb --action=add";

/// Adds the rule. The system itself asks for the password.
pub async fn allow() -> Result<()> {
    let script = format!("printf '%s\\n' '{RULE}' > {FILE} && {RELOAD}");
    let out = tokio::process::Command::new("pkexec")
        .args(["sh", "-c", &script])
        .stdin(Stdio::null())
        .output()
        .await
        .context("Your system has no window to ask for the password. Copy the command and run it in a terminal")?;
    match out.status.code() {
        Some(0) => Ok(()),
        Some(126 | 127) => Err(Error::new("The password was not given, so nothing changed")),
        _ => Err(Error::new(format!("The rule could not be added. {}", String::from_utf8_lossy(&out.stderr).trim()))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_command_can_be_pasted() {
        let text = command();
        assert!(text.starts_with("echo 'SUBSYSTEM==\"usb\"") && text.contains("| sudo tee /etc/udev/rules.d/70-"));
        assert!(text
            .ends_with("&& sudo udevadm control --reload && sudo udevadm trigger --subsystem-match=usb --action=add"));
        assert_eq!(text.matches('\'').count(), 2, "the rule holds no quote that would end it early");
    }
}
