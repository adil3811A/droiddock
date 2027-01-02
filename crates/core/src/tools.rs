//! Which of Google's Android tools are on this computer already, and which
//! still need installing.

use std::path::PathBuf;

use serde::Serialize;

use crate::info::OLDEST_API;
use crate::repository::{android_name, Repository};
use crate::sdk::Sdk;

pub const PLATFORM_TOOLS: &str = "platform-tools";
pub const EMULATOR: &str = "emulator";

/// The kinds of system image that run a phone. Others are for watches, TVs
/// and cars.
const PHONE_IMAGES: [&str; 5] =
    ["google_apis", "google_apis_playstore", "default", "google_apis_ps16k", "google_apis_playstore_ps16k"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Part {
    /// Google's name for it. Empty for "an Android version, whichever you choose".
    pub id: String,
    pub name: String,
    pub installed: bool,
    /// Such as "36.0.0", of the part that is installed.
    pub version: Option<String>,
    /// How much a missing part is to download, in bytes, once Google said so.
    pub size: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Tools {
    pub folder: PathBuf,
    /// Whether anything was there.
    pub found: bool,
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    pub id: String,
    pub api: u32,
}

/// The Android versions on this computer that an emulator here can run, newest
/// first.
pub fn images(sdk: &Sdk, abi: &str) -> Vec<Image> {
    let root = sdk.root.join("system-images");
    let names = |dir: PathBuf| {
        let list = std::fs::read_dir(dir).into_iter().flatten().flatten();
        list.filter_map(|f| f.file_name().into_string().ok()).collect::<Vec<_>>()
    };
    let mut found = vec![];
    for version in names(root.clone()) {
        // "android-35", or "android-36.1" and "android-34-ext8".
        let digits: String =
            version.strip_prefix("android-").unwrap_or("").chars().take_while(char::is_ascii_digit).collect();
        let Some(api) = digits.parse().ok().filter(|&api| api >= OLDEST_API) else { continue };
        for kind in names(root.join(&version)) {
            let id = format!("system-images;{version};{kind};{abi}");
            if PHONE_IMAGES.contains(&kind.as_str()) && sdk.has_package(&id) {
                found.push((PHONE_IMAGES.iter().position(|k| *k == kind), Image { id, api }));
            }
        }
    }
    found.sort_by(|(a, x), (b, y)| y.api.cmp(&x.api).then(a.cmp(b)).then(x.id.cmp(&y.id)));
    found.into_iter().map(|(_, image)| image).collect()
}

/// One named part, with the size of its download if it is missing.
pub fn part(sdk: &Sdk, id: &str, installed: bool, offered: Option<&Repository>) -> Part {
    Part {
        id: id.into(),
        name: name(id),
        installed,
        // The number of an Android version's file says nothing to a reader.
        version: version(sdk, id).filter(|_| installed && !id.contains(';')),
        size: offered.filter(|_| !installed).and_then(|r| r.find(id)).map(|p| p.size),
    }
}

/// Everything DroidDock uses, for a list that the user reads.
pub fn all(sdk: &Sdk, abi: &str, offered: Option<&Repository>) -> Tools {
    let mut parts = vec![
        part(sdk, PLATFORM_TOOLS, sdk.adb().is_some(), offered),
        part(sdk, EMULATOR, sdk.emulator().is_some(), offered),
    ];
    let images = images(sdk, abi);
    parts.extend(images.iter().map(|i| part(sdk, &i.id, true, offered)));
    if images.is_empty() {
        let newest = offered.and_then(|r| r.system_images(abi, OLDEST_API).first().map(|p| p.size));
        let name = "Android version for an emulator".into();
        parts.push(Part { id: String::new(), name, installed: false, version: None, size: newest });
    }
    let found = parts.iter().any(|p| p.installed);
    Tools { folder: sdk.root.clone(), found, parts }
}

pub fn name(id: &str) -> String {
    match id {
        PLATFORM_TOOLS => "Platform tools".into(),
        EMULATOR => "Android Emulator".into(),
        _ => {
            let pieces: Vec<&str> = id.split(';').collect();
            let version = pieces.get(1).and_then(|v| v.strip_prefix("android-")).unwrap_or(id);
            let api: Option<u32> = version.split(['.', '-']).next().and_then(|v| v.parse().ok());
            let play = pieces.get(2).is_some_and(|kind| kind.contains("playstore"));
            let android = api.map_or(version.to_string(), android_name);
            format!("Android {android}{}", if play { ", with Google Play" } else { "" })
        }
    }
}

fn version(sdk: &Sdk, id: &str) -> Option<String> {
    let text = std::fs::read_to_string(sdk.package_dir(id).join("source.properties")).ok()?;
    let line = text.lines().find_map(|l| l.trim().strip_prefix("Pkg.Revision"))?;
    Some(line.trim_start_matches([' ', '=']).trim().to_string()).filter(|v| !v.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::repository::Package;

    const ABI: &str = "x86_64";

    /// A folder with some of the tools, as Android Studio leaves them.
    fn sdk_with(packages: &[(&str, &str)]) -> (tempfile::TempDir, Sdk) {
        let dir = tempfile::tempdir().unwrap();
        let sdk = Sdk { root: dir.path().join("Sdk") };
        for (id, version) in packages {
            let place = sdk.package_dir(id);
            std::fs::create_dir_all(&place).unwrap();
            std::fs::write(place.join("source.properties"), format!("Pkg.Desc=x\nPkg.Revision = {version}\n")).unwrap();
            let program = match *id {
                PLATFORM_TOOLS => "adb",
                EMULATOR => "emulator",
                _ => continue,
            };
            std::fs::write(place.join(format!("{program}{}", std::env::consts::EXE_SUFFIX)), "").unwrap();
        }
        (dir, sdk)
    }

    fn offered() -> Repository {
        let package = |id: &str, size, api: Option<u32>| Package {
            id: id.into(),
            title: id.into(),
            revision: vec![1],
            url: String::new(),
            size,
            sha1: String::new(),
            license: None,
            api,
            abi: api.map(|_| ABI.into()),
        };
        Repository {
            packages: vec![
                package(PLATFORM_TOOLS, 9, None),
                package(EMULATOR, 400, None),
                package("system-images;android-36;google_apis;x86_64", 1500, Some(36)),
                package("system-images;android-35;google_apis;x86_64", 1400, Some(35)),
            ],
            licenses: vec![],
        }
    }

    /// Name, whether it is there, version and size.
    fn rows(tools: &Tools) -> Vec<(&str, bool, Option<&str>, Option<u64>)> {
        tools.parts.iter().map(|p| (p.name.as_str(), p.installed, p.version.as_deref(), p.size)).collect()
    }

    #[test]
    fn nothing_is_there() {
        let (_dir, sdk) = sdk_with(&[]);
        let tools = all(&sdk, ABI, Some(&offered()));
        // A computer that runs this test can have adb on its PATH.
        assert_eq!(
            rows(&tools)[1..],
            [
                ("Android Emulator", false, None, Some(400)),
                ("Android version for an emulator", false, None, Some(1500)),
            ]
        );
        assert_eq!(all(&sdk, ABI, None).parts[1].size, None, "without internet the size is not known");
    }

    #[test]
    fn everything_is_there() {
        let (_dir, sdk) = sdk_with(&[
            (PLATFORM_TOOLS, "36.0.0"),
            (EMULATOR, "36.1.9"),
            ("system-images;android-35;google_apis_playstore;x86_64", "9"),
            ("system-images;android-36;google_apis;x86_64", "7"),
            // Not for phones here: another processor, a watch, and too old.
            ("system-images;android-35;google_apis;arm64-v8a", "9"),
            ("system-images;android-34;android-wear;x86_64", "9"),
            ("system-images;android-28;google_apis;x86_64", "9"),
        ]);
        let tools = all(&sdk, ABI, Some(&offered()));
        assert!(tools.found);
        assert_eq!(
            rows(&tools),
            [
                ("Platform tools", true, Some("36.0.0"), None),
                ("Android Emulator", true, Some("36.1.9"), None),
                ("Android 16", true, None, None),
                ("Android 15, with Google Play", true, None, None),
            ]
        );
    }

    #[test]
    fn a_part_is_there_as_after_installing_android_studio() {
        let (_dir, sdk) = sdk_with(&[(PLATFORM_TOOLS, "35.0.2"), ("build-tools;35.0.0", "35.0.0")]);
        let tools = all(&sdk, ABI, Some(&offered()));
        assert_eq!((tools.found, tools.folder.clone()), (true, sdk.root.clone()));
        assert_eq!(
            rows(&tools),
            [
                ("Platform tools", true, Some("35.0.2"), None),
                ("Android Emulator", false, None, Some(400)),
                ("Android version for an emulator", false, None, Some(1500)),
            ]
        );
    }

    #[test]
    fn newer_names_of_versions_are_understood() {
        let (_dir, sdk) = sdk_with(&[
            ("system-images;android-36.1;google_apis_playstore;x86_64", "1"),
            ("system-images;android-34-ext8;google_apis;x86_64", "1"),
            ("system-images;android-Baklava;google_apis;x86_64", "1"),
        ]);
        let found: Vec<_> = images(&sdk, ABI).into_iter().map(|i| i.api).collect();
        assert_eq!(found, [36, 34]);
        assert_eq!(name("system-images;android-36.1;google_apis_playstore;x86_64"), "Android 16, with Google Play");
    }
}
