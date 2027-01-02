//! Unpacks a downloaded package into the Android tools folder.

use std::fs::{self, File};
use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};

use crate::download::{download, hex, Cancel, Download};
use crate::error::{Context, Result};
use crate::repository::{License, Package};
use crate::sdk::Sdk;

/// Downloads, checks and unpacks one package. `progress` gets the bytes so far.
pub fn install(sdk: &Sdk, package: &Package, cancel: &Cancel, progress: impl FnMut(u64)) -> Result<()> {
    let what = Download { url: &package.url, size: package.size, checksum: &package.sha1 };
    let downloads = sdk.root.join(".downloads");
    let file = download(&what, &downloads, cancel, progress)?;
    unpack(&file, &sdk.package_dir(&package.id))?;
    fs::remove_file(&file).ok();
    fs::remove_dir(&downloads).ok();
    Ok(())
}

/// Unpacks next to the target first, so a half-unpacked package is never used.
fn unpack(zip: &Path, target: &Path) -> Result<()> {
    let parent = target.parent().context("The Android tools folder is not usable")?;
    fs::create_dir_all(parent).context("The Android tools folder could not be made")?;
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let work = parent.join(format!(".{name}.new"));
    let old = parent.join(format!(".{name}.old"));
    fs::remove_dir_all(&work).ok();
    fs::remove_dir_all(&old).ok();
    let file = File::open(zip).context("The downloaded file could not be opened")?;
    let mut archive = zip::ZipArchive::new(file).context("The downloaded file could not be opened")?;
    let unpacked =
        archive.extract(&work).context("The download could not be unpacked. Check that there is free disk space");
    if let Err(e) = unpacked {
        fs::remove_dir_all(&work).ok();
        return Err(e);
    }
    let inner = single_folder(&work).unwrap_or_else(|| work.clone());
    if target.exists() {
        fs::rename(target, &old).context("The old version is still in use. Close Android programs and try again")?;
    }
    fs::rename(&inner, target).context("The Android tools could not be put in place")?;
    fs::remove_dir_all(&work).ok();
    fs::remove_dir_all(&old).ok();
    Ok(())
}

/// Google's files hold everything inside one folder.
fn single_folder(dir: &Path) -> Option<PathBuf> {
    let mut entries = fs::read_dir(dir).ok()?.flatten();
    let first = entries.next()?;
    (entries.next().is_none() && first.path().is_dir()).then(|| first.path())
}

/// Records that the user accepted Google's licence, the same way Google's own
/// tool does, so that Gradle and Flutter do not ask for it again.
pub fn record_license(sdk: &Sdk, license: &License) -> Result<()> {
    let dir = sdk.root.join("licenses");
    fs::create_dir_all(&dir).context("The Android tools folder could not be made")?;
    let file = dir.join(&license.id);
    let sum = hex(&Sha1::digest(license.text.as_bytes()));
    let known = fs::read_to_string(&file).unwrap_or_default();
    if known.lines().any(|l| l.trim() == sum) {
        return Ok(());
    }
    fs::write(&file, format!("{known}\n{sum}")).context("The Android tools folder could not be written to")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn zip_with(files: &[(&str, &[u8], u32)]) -> tempfile::NamedTempFile {
        let out = tempfile::NamedTempFile::new().unwrap();
        let mut zip = zip::ZipWriter::new(out.reopen().unwrap());
        for (name, data, mode) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default().unix_permissions(*mode)).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
        out
    }

    #[test]
    fn replaces_an_older_version() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("platform-tools");
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("old.txt"), "old").unwrap();
        let zip = zip_with(&[("platform-tools/adb", b"new", 0o755), ("platform-tools/source.properties", b"", 0o644)]);
        unpack(zip.path(), &target).unwrap();
        assert!(target.join("adb").is_file() && !target.join("old.txt").exists());
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1, "no leftovers");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(target.join("adb").metadata().unwrap().permissions().mode() & 0o111, 0o111);
        }
    }

    #[test]
    fn keeps_files_inside_the_target() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("sdk").join("emulator");
        let zip = zip_with(&[("emulator/ok", b"1", 0o644), ("../../escaped", b"2", 0o644)]);
        unpack(zip.path(), &target).ok();
        assert!(!dir.path().join("escaped").exists());
        assert!(!dir.path().parent().unwrap().join("escaped").exists());
    }

    #[test]
    fn records_the_licence_once() {
        let dir = tempfile::tempdir().unwrap();
        let sdk = Sdk { root: dir.path().into() };
        let license = License { id: "android-sdk-license".into(), text: "Terms".into() };
        record_license(&sdk, &license).unwrap();
        record_license(&sdk, &license).unwrap();
        let text = fs::read_to_string(dir.path().join("licenses/android-sdk-license")).unwrap();
        assert_eq!(text.matches(&hex(&Sha1::digest(b"Terms"))).count(), 1);
    }
}
