//! Makes the word `droiddock` work in any terminal, for the user or for
//! Claude. It is added only when the user asks for it in the settings.

use std::path::{Path, PathBuf};

use droiddock_core::error::{Context, Result};
use serde::Serialize;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Shortcut {
    pub file: PathBuf,
    pub added: bool,
    /// False when the terminal does not look in that folder yet.
    pub found_by_terminal: bool,
}

pub fn state() -> Shortcut {
    let file = place();
    Shortcut {
        added: program().is_some_and(|p| std::fs::read_to_string(&file).is_ok_and(|t| t == script(&p))),
        found_by_terminal: std::env::var_os("PATH")
            .is_some_and(|path| std::env::split_paths(&path).any(|d| Some(d.as_path()) == file.parent())),
        file,
    }
}

pub fn add() -> Result<Shortcut> {
    const FAILED: &str = "The terminal command could not be added";
    let file = place();
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir).context(FAILED)?;
    }
    std::fs::write(&file, script(&program().context(FAILED)?)).context(FAILED)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o755)).context(FAILED)?;
    }
    Ok(state())
}

/// The file that started DroidDock. For an AppImage that is the image itself.
fn program() -> Option<PathBuf> {
    std::env::var_os("APPIMAGE").map(PathBuf::from).or_else(|| std::env::current_exe().ok())
}

fn place() -> PathBuf {
    let home =
        std::env::var_os(if cfg!(windows) { "LOCALAPPDATA" } else { "HOME" }).map(PathBuf::from).unwrap_or_default();
    if cfg!(windows) {
        // Windows already looks for commands in this folder.
        home.join("Microsoft").join("WindowsApps").join("droiddock.cmd")
    } else {
        home.join(".local").join("bin").join("droiddock")
    }
}

fn script(program: &Path) -> String {
    let program = program.display();
    if cfg!(windows) {
        // `start /wait /b` makes the terminal wait for the answer.
        format!("@echo off\r\nstart \"\" /b /wait \"{program}\" command %*\r\n")
    } else {
        format!(
            "#!/bin/sh\n# Added by DroidDock\nexec '{}' command \"$@\"\n",
            program.to_string().replace('\'', r"'\''")
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shortcut_passes_everything_on() {
        let text = script(Path::new("/opt/it's here/DroidDock.AppImage"));
        if cfg!(unix) {
            assert!(
                text.starts_with("#!/bin/sh") && text.contains(r"exec '/opt/it'\''s here/DroidDock.AppImage' command"),
                "{text}"
            );
        } else {
            assert!(text.contains("command %*"));
        }
    }
}
