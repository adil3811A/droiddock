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
        let root = places.into_iter().find(|p| p.join("platform-tools").is_dir() || p.join("emulator").is_dir());
        Sdk { root: root.or_else(|| chosen.map(Path::to_path_buf)).unwrap_or(usual) }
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
