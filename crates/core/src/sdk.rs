//! Finds the Android tools on this computer.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sdk {
    pub root: PathBuf,
}

impl Sdk {
    /// The Android tools already on this computer, or the usual place for
    /// them, so that Flutter and other tools find what DroidDock installs.
    pub fn locate(chosen: Option<&Path>) -> Self {
        let mut places: Vec<PathBuf> = chosen.map(Path::to_path_buf).into_iter().collect();
        for name in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
            places.extend(std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from));
        }
        let usual = usual_root();
        places.push(usual.clone());
        places.extend(flutter_sdk());
        let root = places.into_iter().find(|p| has_tools(p));
        Sdk { root: root.or_else(|| chosen.map(Path::to_path_buf)).unwrap_or(usual) }
    }

    /// The tools in this folder, if there are any.
    pub fn at(root: &Path) -> Option<Self> {
        has_tools(root).then(|| Sdk { root: root.into() })
    }

    /// The adb file, from the Android tools or from anywhere on the PATH.
    pub fn adb(&self) -> Option<PathBuf> {
        let own = self.root.join("platform-tools").join(exe("adb"));
        if own.is_file() {
            return Some(own);
        }
        let path = std::env::var_os("PATH")?;
        std::env::split_paths(&path).map(|dir| dir.join(exe("adb"))).find(|p| p.is_file())
    }

    pub fn emulator(&self) -> Option<PathBuf> {
        Some(self.root.join("emulator").join(exe("emulator"))).filter(|p| p.is_file())
    }

    /// Where a package such as `system-images;android-35;google_apis;x86_64` lives.
    pub fn package_dir(&self, package: &str) -> PathBuf {
        package.split(';').fold(self.root.clone(), |dir, part| dir.join(part))
    }

    pub fn has_package(&self, package: &str) -> bool {
        let dir = self.package_dir(package);
        dir.join("source.properties").is_file() || dir.join("package.xml").is_file()
    }
}

fn exe(name: &str) -> String {
    format!("{name}{}", std::env::consts::EXE_SUFFIX)
}

fn has_tools(dir: &Path) -> bool {
    dir.join("platform-tools").is_dir() || dir.join("emulator").is_dir()
}

/// Flutter remembers a folder that was chosen with `flutter config`. An app
/// opened from a menu often does not see what a terminal has in ANDROID_HOME.
fn flutter_sdk() -> Option<PathBuf> {
    let home = dirs::home_dir()?;
    let places = [
        dirs::config_dir()?.join("flutter").join("settings"),
        home.join(".config/flutter/settings"),
        home.join(".flutter_settings"),
        dirs::config_dir()?.join(".flutter_settings"),
    ];
    places.iter().find_map(|file| read_flutter_sdk(&std::fs::read_to_string(file).ok()?))
}

fn read_flutter_sdk(settings: &str) -> Option<PathBuf> {
    let settings: serde_json::Value = serde_json::from_str(settings).ok()?;
    settings.get("android-sdk")?.as_str().map(PathBuf::from)
}

fn usual_root() -> PathBuf {
    let home = dirs::home_dir().unwrap_or_default();
    if cfg!(target_os = "macos") {
        home.join("Library/Android/sdk")
    } else if cfg!(windows) {
        dirs::data_local_dir().unwrap_or(home).join("Android").join("Sdk")
    } else {
        home.join("Android").join("Sdk")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_folder_that_flutter_uses() {
        assert_eq!(read_flutter_sdk(r#"{"android-sdk": "/data/sdk", "x": true}"#), Some("/data/sdk".into()));
        assert_eq!(read_flutter_sdk("{}"), None);
        assert_eq!(read_flutter_sdk("nothing"), None);
    }

    #[test]
    fn uses_the_chosen_folder_when_it_has_the_tools() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("platform-tools")).unwrap();
        assert_eq!(Sdk::locate(Some(dir.path())).root, dir.path());
    }

    #[test]
    fn turns_package_names_into_folders() {
        let sdk = Sdk { root: "/sdk".into() };
        assert_eq!(
            sdk.package_dir("system-images;android-35;google_apis;x86_64"),
            Path::new("/sdk").join("system-images").join("android-35").join("google_apis").join("x86_64")
        );
        assert!(!sdk.has_package("emulator"));
    }
}
