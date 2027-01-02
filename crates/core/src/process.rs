//! Starts other programs without a console window flashing up on Windows.

use std::ffi::OsStr;

use tokio::process::Command;

pub fn command(program: impl AsRef<OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut command = Command::new(program);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    command.stdin(std::process::Stdio::null());
    clean_appimage_env(&mut command);
    command
}

/// An AppImage changes library paths for itself. Google's tools must not
/// inherit those, or they load the wrong libraries.
fn clean_appimage_env(command: &mut Command) {
    if std::env::var_os("APPIMAGE").is_none() {
        return;
    }
    for name in ["LD_LIBRARY_PATH", "LD_PRELOAD", "GTK_PATH", "GIO_MODULE_DIR", "GDK_PIXBUF_MODULE_FILE"] {
        command.env_remove(name);
    }
}
