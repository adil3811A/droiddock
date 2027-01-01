//! Finds a newer DroidDock on GitHub, and installs it after the user agrees.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::download::{download, Cancel, Download};
use crate::error::{Context, Error, Result};

const LATEST: &str = "https://api.github.com/repos/adil3811A/droiddock/releases/latest";
const FILES: &str = "https://github.com/adil3811A/droiddock/releases/";

/// How DroidDock came onto this computer, which decides how it is replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Package {
    AppImage(PathBuf),
    /// Installed by the Linux system's own package manager.
    System,
    Mac,
    Windows,
}

/// The AppImage that this program runs from. Another AppImage, such as an
/// editor whose terminal started DroidDock, passes its own name on.
pub fn own_appimage() -> Option<PathBuf> {
    let image = PathBuf::from(std::env::var_os("APPIMAGE")?);
    let (folder, program) = (PathBuf::from(std::env::var_os("APPDIR")?), std::env::current_exe().ok()?);
    is_inside(&program, &folder).then_some(image)
}

fn is_inside(program: &Path, folder: &Path) -> bool {
    let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.into());
    !folder.as_os_str().is_empty() && real(program).starts_with(real(folder))
}

impl Package {
    pub fn this() -> Self {
        match own_appimage() {
            _ if cfg!(target_os = "macos") => Package::Mac,
            _ if cfg!(windows) => Package::Windows,
            Some(file) => Package::AppImage(file),
            None => Package::System,
        }
    }

    /// The ending of the file to download. System packages need the user.
    fn ending(&self, arch: &str) -> Option<String> {
        match self {
            Package::AppImage(_) => Some(format!("{arch}.AppImage")),
            Package::System => None,
            Package::Mac => Some(".dmg".into()),
            Package::Windows => Some("-setup.exe".into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewVersion {
    pub version: String,
    pub notes: String,
    /// The release's own page.
    pub page: String,
    /// Empty when this kind of installation is updated by hand.
    pub url: String,
    pub size: u64,
    pub checksum: String,
}

/// What happens once the new version is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Next {
    /// It is in place, and starts the next time DroidDock opens.
    Reopen,
    /// Its installer is open.
    Installer,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    body: Option<String>,
    html_url: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    /// "sha256:…", worked out by GitHub.
    #[serde(default)]
    digest: Option<String>,
}

pub async fn check(current: &str, package: Package) -> Result<Option<NewVersion>> {
    let text = tokio::task::spawn_blocking(|| {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(20)))
            .http_status_as_error(false)
            .user_agent("DroidDock")
            .build()
            .into();
        let mut answer = agent.get(LATEST).call().context("GitHub could not be reached")?;
        match answer.status().as_u16() {
            200 => answer.body_mut().read_to_string().context("GitHub could not be reached").map(Some),
            404 => Ok(None), // nothing is released yet
            code => Err(Error::new(format!("GitHub did not answer as expected ({code})"))),
        }
    })
    .await
    .context("The check stopped")??;
    text.map_or(Ok(None), |t| read(&t, current, &package, std::env::consts::ARCH))
}

fn read(text: &str, current: &str, package: &Package, arch: &str) -> Result<Option<NewVersion>> {
    let release: Release = serde_json::from_str(text).context("GitHub's answer could not be read")?;
    let version = release.tag_name.trim_start_matches('v').to_string();
    if parts(&version) <= parts(current) {
        return Ok(None);
    }
    let ending = package.ending(arch);
    let asset = ending.and_then(|e| release.assets.into_iter().find(|a| a.name.ends_with(&e)));
    let asset = asset.filter(|a| a.browser_download_url.starts_with(FILES));
    let checksum = asset.as_ref().and_then(|a| a.digest.as_deref()?.strip_prefix("sha256:")).unwrap_or_default();
    // Without a checksum the file cannot be checked, so it is left to the user.
    let usable = asset.as_ref().filter(|_| checksum.len() == 64);
    Ok(Some(NewVersion {
        version,
        notes: release.body.unwrap_or_default(),
        page: if release.html_url.starts_with(FILES) { release.html_url } else { FILES.into() },
        url: usable.map(|a| a.browser_download_url.clone()).unwrap_or_default(),
        size: usable.map_or(0, |a| a.size),
        checksum: checksum.into(),
    }))
}

fn parts(version: &str) -> Vec<u32> {
    let numbers = version.split(['-', '+']).next().unwrap_or_default();
    numbers.split('.').map(|p| p.parse().unwrap_or(0)).collect()
}

pub fn install(new: &NewVersion, folder: &Path, cancel: &Cancel, progress: impl FnMut(u64)) -> Result<Next> {
    if new.url.is_empty() || !new.url.starts_with(FILES) {
        return Err(Error::new("This version has to be installed by hand, from its page"));
    }
    let what = Download { url: &new.url, size: new.size, checksum: &new.checksum };
    let file = download(&what, folder, cancel, progress)?;
    match Package::this() {
        Package::AppImage(old) => {
            replace(&file, &old)?;
            Ok(Next::Reopen)
        }
        Package::System => Err(Error::new("This version has to be installed by hand, from its page")),
        Package::Mac => open(Path::new("/usr/bin/open"), &[file.as_os_str()]).map(|_| Next::Installer),
        Package::Windows => open(&file, &[]).map(|_| Next::Installer),
    }
}

/// Puts the new file where the old one was. The running app is not disturbed.
fn replace(new: &Path, old: &Path) -> Result<()> {
    const FAILED: &str =
        "The new version could not be put in place. Check that you may change the folder DroidDock is in";
    // First next to the old file, because a move between disks is not safe.
    let beside = old.with_extension("new");
    std::fs::copy(new, &beside).context(FAILED)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&beside, std::fs::Permissions::from_mode(0o755)).context(FAILED)?;
    }
    std::fs::rename(&beside, old).context(FAILED)?;
    std::fs::remove_file(new).ok();
    Ok(())
}

fn open(program: &Path, arguments: &[&std::ffi::OsStr]) -> Result<()> {
    std::process::Command::new(program).args(arguments).spawn().context("The installer could not be opened")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SUM: &str = "24c077cb675b72adfa759e9d46a561585201a999fba172e196de85c71aae7e56";

    fn release(tag: &str, url: &str) -> String {
        let asset = |name: &str| serde_json::json!({ "name": name, "browser_download_url": format!("{url}download/{tag}/{name}"), "size": 9, "digest": format!("sha256:{SUM}") });
        serde_json::json!({
            "tag_name": tag, "body": "- Faster", "html_url": format!("{FILES}tag/{tag}"),
            "assets": [asset("DroidDock-0.2.0-aarch64.AppImage"), asset("DroidDock-0.2.0-x86_64.AppImage"), asset("DroidDock-0.2.0.dmg"), asset("DroidDock-0.2.0-setup.exe")],
        })
        .to_string()
    }

    #[test]
    fn picks_the_file_for_this_computer() {
        let text = release("v0.2.0", FILES);
        let image = Package::AppImage("/x".into());
        let new = read(&text, "0.1.9", &image, "x86_64").unwrap().unwrap();
        assert_eq!((new.version.as_str(), new.notes.as_str(), new.checksum.as_str()), ("0.2.0", "- Faster", SUM));
        assert!(new.url.ends_with("DroidDock-0.2.0-x86_64.AppImage"));
        let url = |p: &Package| read(&text, "0.1.0", p, "aarch64").unwrap().unwrap().url;
        assert!(url(&image).ends_with("aarch64.AppImage"));
        assert!(url(&Package::Mac).ends_with(".dmg"));
        assert!(url(&Package::Windows).ends_with("-setup.exe"));
        assert_eq!(url(&Package::System), "", "a system package is updated by hand");
    }

    #[test]
    fn says_nothing_when_up_to_date() {
        for current in ["0.2.0", "0.10.0", "1.0.0"] {
            assert_eq!(read(&release("v0.2.0", FILES), current, &Package::Mac, "x86_64").unwrap(), None, "{current}");
        }
    }

    #[test]
    fn never_downloads_from_another_place_or_without_a_checksum() {
        let other =
            read(&release("v0.2.0", "https://example.com/"), "0.1.0", &Package::Mac, "x86_64").unwrap().unwrap();
        assert_eq!(other.url, "");
        let unchecked = release("v0.2.0", FILES).replace("sha256:", "");
        assert_eq!(read(&unchecked, "0.1.0", &Package::Mac, "x86_64").unwrap().unwrap().url, "");
        let bad = NewVersion { url: "https://example.com/a".into(), ..other };
        assert!(install(&bad, Path::new("/nowhere"), &Cancel::default(), |_| {}).is_err());
    }

    #[test]
    fn another_appimage_is_not_taken_for_its_own() {
        assert!(is_inside(Path::new("/tmp/.mount_Droid/usr/bin/droiddock"), Path::new("/tmp/.mount_Droid")));
        assert!(!is_inside(Path::new("/usr/bin/droiddock"), Path::new("/tmp/.mount_Editor")));
        assert!(!is_inside(Path::new("/usr/bin/droiddock"), Path::new("")));
    }

    #[test]
    fn replaces_the_old_file() {
        let dir = tempfile::tempdir().unwrap();
        let (new, old) = (dir.path().join("new-download"), dir.path().join("DroidDock.AppImage"));
        std::fs::write(&new, "two").unwrap();
        std::fs::write(&old, "one").unwrap();
        replace(&new, &old).unwrap();
        assert_eq!(std::fs::read_to_string(&old).unwrap(), "two");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
