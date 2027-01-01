//! Reads Google's public list of Android packages: what exists, how big each
//! download is, and the checksum that proves a file arrived whole.

use std::time::Duration;

use crate::error::{Context, Result};

/// The only place DroidDock downloads Android tools from.
pub const GOOGLE: &str = "https://dl.google.com/android/repository/";

const TOOLS_LIST: &str = "repository2-3.xml";
const IMAGE_LISTS: [&str; 1] = ["sys-img/google_apis/sys-img2-3.xml"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    /// Google's own name, such as `platform-tools`.
    pub id: String,
    pub title: String,
    pub revision: Vec<u32>,
    pub url: String,
    pub size: u64,
    pub sha1: String,
    pub license: Option<String>,
    /// For system images: the Android API level and the processor type.
    pub api: Option<u32>,
    pub abi: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Repository {
    pub packages: Vec<Package>,
    pub licenses: Vec<License>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct License {
    pub id: String,
    pub text: String,
}

/// The computer that a package must run on.
#[derive(Debug, Clone, Copy)]
pub struct Host {
    pub os: &'static str,
    pub arch: &'static str,
}

impl Host {
    pub fn this() -> Self {
        Host {
            os: match std::env::consts::OS {
                "macos" => "macosx",
                other => other,
            },
            arch: match std::env::consts::ARCH {
                "aarch64" => "aarch64",
                _ => "x64",
            },
        }
    }

    /// The emulator runs at full speed only when the image matches the computer.
    pub fn abi(&self) -> &'static str {
        if self.arch == "aarch64" {
            "arm64-v8a"
        } else {
            "x86_64"
        }
    }
}

impl Repository {
    /// Downloads Google's current lists. They are about a megabyte together.
    pub async fn fetch() -> Result<Self> {
        let mut all = Repository::default();
        for list in std::iter::once(TOOLS_LIST).chain(IMAGE_LISTS) {
            let url = format!("{GOOGLE}{list}");
            let base = url[..=url.rfind('/').unwrap_or(0)].to_string();
            let text =
                tokio::task::spawn_blocking(move || fetch_text(&url)).await.context("The download stopped")??;
            let part = Self::parse(&text, &base, Host::this())?;
            all.packages.extend(part.packages);
            for license in part.licenses {
                if !all.licenses.iter().any(|l| l.id == license.id) {
                    all.licenses.push(license);
                }
            }
        }
        Ok(all)
    }

    pub fn parse(xml: &str, base_url: &str, host: Host) -> Result<Self> {
        let doc = roxmltree::Document::parse(xml).context("Google's list of Android tools could not be read")?;
        let root = doc.root_element();
        let licenses = children(root, "license")
            .filter_map(|n| Some(License { id: n.attribute("id")?.into(), text: n.text()?.trim().into() }))
            .collect();
        // Channel 0 is the stable one. Previews stay out.
        let stable: Vec<&str> = children(root, "channel")
            .filter(|n| n.text().is_some_and(|t| t.trim() == "stable"))
            .filter_map(|n| n.attribute("id"))
            .collect();
        let packages = children(root, "remotePackage")
            .filter(|n| child(*n, "channelRef").and_then(|c| c.attribute("ref")).is_none_or(|r| stable.contains(&r)))
            .filter_map(|n| read_package(n, base_url, host))
            .collect();
        Ok(Repository { packages, licenses })
    }

    pub fn find(&self, id: &str) -> Option<&Package> {
        self.packages.iter().filter(|p| p.id == id).max_by(|a, b| a.revision.cmp(&b.revision))
    }

    pub fn license(&self, package: &Package) -> Option<&License> {
        let id = package.license.as_deref()?;
        self.licenses.iter().find(|l| l.id == id)
    }

    /// The system images an emulator can use here, newest Android first and
    /// one for each Android version.
    pub fn system_images(&self, abi: &str, oldest_api: u32) -> Vec<&Package> {
        let mut list: Vec<&Package> = self
            .packages
            .iter()
            .filter(|p| p.id.starts_with("system-images;") && p.abi.as_deref() == Some(abi))
            .filter(|p| p.api.is_some_and(|api| api >= oldest_api))
            .collect();
        // For one Android version the plain image comes before its variants.
        list.sort_by_key(|p| (std::cmp::Reverse(p.api), p.id.len(), std::cmp::Reverse(p.revision.clone())));
        list.dedup_by_key(|p| p.api);
        list
    }
}

fn read_package(node: roxmltree::Node, base_url: &str, host: Host) -> Option<Package> {
    let details = child(node, "type-details");
    if details.and_then(|d| child(d, "codename")).and_then(|c| c.text()).is_some_and(|t| !t.trim().is_empty()) {
        return None; // an Android preview
    }
    let archive = child(node, "archives")?.children().filter(|n| n.has_tag_name("archive")).find(|a| {
        let fits = |name, wanted: &str| text(*a, name).is_none_or(|v| v == wanted);
        fits("host-os", host.os) && fits("host-arch", host.arch)
    })?;
    let complete = child(archive, "complete")?;
    let url = text(complete, "url")?;
    // Only files on Google's own server, whatever the list says.
    let url = if url.contains("://") { url.to_string() } else { format!("{base_url}{url}") };
    if !url.starts_with(GOOGLE) {
        return None;
    }
    let revision = child(node, "revision")
        .map(|r| ["major", "minor", "micro"].iter().filter_map(|p| text(r, p)?.parse().ok()).collect())
        .unwrap_or_default();
    Some(Package {
        id: node.attribute("path")?.into(),
        title: text(node, "display-name").unwrap_or_default().into(),
        revision,
        url,
        size: text(complete, "size")?.parse().ok()?,
        sha1: text(complete, "checksum")?.to_ascii_lowercase(),
        license: child(node, "uses-license").and_then(|l| l.attribute("ref")).map(Into::into),
        api: details.and_then(|d| text(d, "api-level")).and_then(|t| t.split('.').next()?.parse().ok()),
        abi: details.and_then(|d| text(d, "abi")).map(Into::into),
    })
}

fn children<'a>(node: roxmltree::Node<'a, 'a>, name: &'static str) -> impl Iterator<Item = roxmltree::Node<'a, 'a>> {
    node.children().filter(move |n| n.has_tag_name(name))
}

fn child<'a>(node: roxmltree::Node<'a, 'a>, name: &str) -> Option<roxmltree::Node<'a, 'a>> {
    node.children().find(|n| n.has_tag_name(name))
}

fn text<'a>(node: roxmltree::Node<'a, 'a>, name: &str) -> Option<&'a str> {
    child(node, name)?.text().map(str::trim)
}

fn fetch_text(url: &str) -> Result<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(60))).build().into();
    agent
        .get(url)
        .call()
        .and_then(|mut r| r.body_mut().with_config().limit(64 * 1024 * 1024).read_to_string())
        .context("Google's server could not be reached. Check your internet connection and try again")
}

/// The Android name people know for an API level.
pub fn android_name(api: u32) -> String {
    match api {
        30 => "11".into(),
        31 => "12".into(),
        32 => "12L".into(),
        33.. => (api - 20).to_string(),
        _ => format!("API {api}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINUX: Host = Host { os: "linux", arch: "x64" };
    const TOOLS: &str = include_str!("../tests/data/repository.xml");
    const IMAGES: &str = include_str!("../tests/data/sys-img.xml");

    #[test]
    fn picks_the_file_for_this_computer() {
        let repo = Repository::parse(TOOLS, GOOGLE, LINUX).unwrap();
        let tools = repo.find("platform-tools").unwrap();
        assert_eq!(tools.url, format!("{GOOGLE}platform-tools_r36.0.0-linux.zip"));
        assert_eq!((tools.size, tools.revision.as_slice()), (7_900_000, &[36, 0, 0][..]));
        let mac = Repository::parse(TOOLS, GOOGLE, Host { os: "macosx", arch: "aarch64" }).unwrap();
        assert!(mac.find("emulator").unwrap().url.ends_with("darwin_aarch64.zip"));
    }

    #[test]
    fn leaves_out_previews_and_other_servers() {
        let repo = Repository::parse(TOOLS, GOOGLE, LINUX).unwrap();
        assert_eq!(repo.find("emulator").unwrap().revision, [36, 2, 1]);
        assert!(repo.find("from-somewhere-else").is_none());
    }

    #[test]
    fn keeps_the_licence_text() {
        let repo = Repository::parse(TOOLS, GOOGLE, LINUX).unwrap();
        let license = repo.license(repo.find("platform-tools").unwrap()).unwrap();
        assert_eq!(license.text, "Terms and Conditions\nBe good.");
    }

    #[test]
    fn lists_one_image_for_each_android_version() {
        let repo = Repository::parse(IMAGES, &format!("{GOOGLE}sys-img/google_apis/"), LINUX).unwrap();
        let images = repo.system_images("x86_64", 30);
        let ids: Vec<&str> = images.iter().map(|p| p.id.as_str()).collect();
        assert_eq!(ids, ["system-images;android-36;google_apis;x86_64", "system-images;android-35;google_apis;x86_64"]);
        assert!(images[1].url.starts_with(&format!("{GOOGLE}sys-img/google_apis/x86_64-35")));
    }

    #[test]
    fn names_android_versions() {
        assert_eq!(android_name(30), "11");
        assert_eq!(android_name(32), "12L");
        assert_eq!(android_name(36), "16");
    }
}
