//! Emulators as files: each one is a small settings file plus a folder with
//! its storage. Writing them directly means no Java is needed.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Context, Error, Result};
use crate::repository::android_name;

const GB: u64 = 1024 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Model {
    pub id: &'static str,
    pub name: &'static str,
    #[serde(skip)]
    size: (u32, u32),
    #[serde(skip)]
    density: u32,
}

pub const MODELS: [Model; 4] = [
    Model { id: "medium_phone", name: "Medium phone", size: (1080, 2400), density: 420 },
    Model { id: "small_phone", name: "Small phone", size: (720, 1280), density: 320 },
    Model { id: "large_phone", name: "Large phone", size: (1344, 2992), density: 480 },
    Model { id: "medium_tablet", name: "Tablet", size: (2560, 1600), density: 320 },
];

/// What the user chose in "Create an emulator".
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAvd {
    pub name: String,
    pub model: String,
    /// The system image, such as `system-images;android-35;google_apis;x86_64`.
    pub image: String,
    pub ram_gb: u64,
    pub storage_gb: u64,
    pub quick_start: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Avd {
    /// The name the emulator program knows it by. Never has spaces.
    pub id: String,
    pub name: String,
    pub model: String,
    pub api: Option<u32>,
    pub quick_start: bool,
    pub dir: PathBuf,
    /// The system image it needs, relative to the Android tools folder.
    pub image_dir: String,
    /// The folder that lists it. Its own files can be somewhere else.
    pub home: PathBuf,
}

impl Avd {
    pub fn android(&self) -> String {
        self.api.map(android_name).unwrap_or_else(|| "?".into())
    }

    /// True while an emulator program uses its files, also one that somebody
    /// else started or that is only just starting.
    pub fn is_in_use(&self) -> bool {
        is_in_use(&self.dir)
    }

    /// Disk space that the saved state takes.
    pub fn saved_state_size(&self) -> u64 {
        folder_size(&self.dir.join("snapshots"))
    }
}

/// Whether an emulator program uses this folder right now, whoever started
/// it. It notes its process number there. Windows needs no check, because it
/// refuses to change files that are in use.
fn is_in_use(dir: &Path) -> bool {
    if cfg!(windows) {
        return false;
    }
    let lock = dir.join("hardware-qemu.ini.lock");
    let Ok(text) = fs::read_to_string(&lock).or_else(|_| fs::read_to_string(lock.join("pid"))) else { return false };
    let Ok(pid) = text.trim().trim_matches('\0').parse::<u32>() else { return false };
    // The number may belong to something else by now.
    let asked = std::process::Command::new("ps").args(["-o", "command=", "-p", &pid.to_string()]).output();
    asked.is_ok_and(|o| {
        let program = String::from_utf8_lossy(&o.stdout).to_lowercase();
        program.contains("qemu") || program.contains("emulator")
    })
}

/// The folder with all emulators of this user.
#[derive(Debug, Clone)]
pub struct AvdHome(pub PathBuf);

impl AvdHome {
    pub fn locate() -> Self {
        let from_env = |name: &str| std::env::var_os(name).filter(|v| !v.is_empty()).map(PathBuf::from);
        let dir = from_env("ANDROID_AVD_HOME")
            .or_else(|| from_env("ANDROID_USER_HOME").map(|d| d.join("avd")))
            .or_else(|| from_env("ANDROID_EMULATOR_HOME").map(|d| d.join("avd")))
            .unwrap_or_else(|| dirs::home_dir().unwrap_or_default().join(".android").join("avd"));
        AvdHome(dir)
    }

    pub fn list(&self) -> Vec<Avd> {
        let mut list: Vec<Avd> = fs::read_dir(&self.0)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.path().extension().is_some_and(|x| x == "ini"))
            .filter_map(|e| self.read(e.path().file_stem()?.to_str()?))
            .collect();
        list.sort_by_key(|a| a.name.to_lowercase());
        list
    }

    pub fn get(&self, id: &str) -> Result<Avd> {
        self.read(id).context("That emulator no longer exists")
    }

    fn read(&self, id: &str) -> Option<Avd> {
        let link = read_ini(&self.0.join(format!("{id}.ini")))?;
        let beside = self.0.join(format!("{id}.avd"));
        let dir = link.get("path").map(PathBuf::from).filter(|p| p.is_dir()).unwrap_or(beside);
        let config = read_ini(&dir.join("config.ini"))?;
        let image_dir = config.get("image.sysdir.1").cloned().unwrap_or_default();
        let device = config.get("hw.device.name").cloned().unwrap_or_default();
        Some(Avd {
            id: id.into(),
            name: config.get("avd.ini.displayname").cloned().unwrap_or_else(|| id.replace('_', " ")),
            model: MODELS
                .iter()
                .find(|m| m.id == device)
                .map(|m| m.name.to_string())
                .unwrap_or_else(|| tidy_name(&device)),
            api: link.get("target").and_then(|t| api_of(t)).or_else(|| api_of(&image_dir)),
            quick_start: config.get("fastboot.forceColdBoot").map(String::as_str) != Some("yes"),
            dir,
            image_dir,
            home: self.0.clone(),
        })
    }

    pub fn create(&self, new: &NewAvd) -> Result<Avd> {
        let model = MODELS.iter().find(|m| m.id == new.model).context("Choose a phone model")?;
        let parts: Vec<&str> = new.image.split(';').collect();
        let [_, platform, tag, abi] = parts[..] else {
            return Err(Error::new("Choose an Android version"));
        };
        let name = new.name.trim();
        if name.is_empty() {
            return Err(Error::new("Give the emulator a name"));
        }
        if name.chars().any(char::is_control) || name.len() > 60 {
            return Err(Error::new("Use a shorter name, on one line"));
        }
        if self.list().iter().any(|a| a.name.eq_ignore_ascii_case(name)) {
            return Err(Error::new(format!("There is already an emulator named {name}. Choose another name")));
        }
        let id = self.free_id(name);
        let dir = self.0.join(format!("{id}.avd"));
        fs::create_dir_all(&dir).context("The emulator could not be saved. Check that there is free disk space")?;
        let cores = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(2, 4);
        let (width, height) = model.size;
        let image_dir = new.image.replace(';', "/") + "/";
        let yes_no = |on: bool| if on { "yes" } else { "no" }.to_string();
        let s = |v: &str| v.to_string();
        let config: BTreeMap<&str, String> = BTreeMap::from([
            ("AvdId", id.clone()),
            ("PlayStore.enabled", s("false")),
            ("abi.type", s(abi)),
            ("avd.ini.displayname", s(name)),
            ("avd.ini.encoding", s("UTF-8")),
            ("disk.dataPartition.size", (new.storage_gb.clamp(2, 512) * GB).to_string()),
            ("fastboot.forceColdBoot", yes_no(!new.quick_start)),
            ("fastboot.forceFastBoot", yes_no(new.quick_start)),
            ("hw.accelerometer", s("yes")),
            ("hw.audioInput", s("yes")),
            ("hw.battery", s("yes")),
            ("hw.camera.back", s("emulated")),
            ("hw.camera.front", s("emulated")),
            ("hw.cpu.arch", s(if abi.starts_with("arm64") { "arm64" } else { abi })),
            ("hw.cpu.ncore", cores.to_string()),
            ("hw.dPad", s("no")),
            ("hw.device.manufacturer", s("Generic")),
            ("hw.device.name", s(model.id)),
            ("hw.gps", s("yes")),
            ("hw.gpu.enabled", s("yes")),
            ("hw.gpu.mode", s("auto")),
            ("hw.initialOrientation", s(if width > height { "landscape" } else { "portrait" })),
            ("hw.keyboard", s("yes")),
            ("hw.lcd.density", model.density.to_string()),
            ("hw.lcd.height", height.to_string()),
            ("hw.lcd.width", width.to_string()),
            ("hw.mainKeys", s("no")),
            ("hw.ramSize", (new.ram_gb.clamp(1, 32) * 1024).to_string()),
            ("hw.sdCard", s("no")),
            ("hw.sensors.orientation", s("yes")),
            ("hw.sensors.proximity", s("yes")),
            ("hw.trackBall", s("no")),
            ("image.sysdir.1", image_dir),
            ("runtime.network.latency", s("none")),
            ("runtime.network.speed", s("full")),
            ("showDeviceFrame", s("no")),
            ("tag.id", s(tag)),
            ("target", s(platform)),
            ("vm.heapSize", s("256")),
        ]);
        let link = BTreeMap::from([
            ("avd.ini.encoding", s("UTF-8")),
            ("path", dir.to_string_lossy().into_owned()),
            ("path.rel", format!("avd/{id}.avd")),
            ("target", s(platform)),
        ]);
        let written = write_ini(&dir.join("config.ini"), &config)
            .and_then(|_| write_ini(&self.0.join(format!("{id}.ini")), &link));
        if let Err(e) = written {
            fs::remove_dir_all(&dir).ok();
            return Err(e);
        }
        self.get(&id)
    }

    /// A name that the emulator program accepts and nobody uses yet.
    fn free_id(&self, name: &str) -> String {
        let safe: String =
            name.chars().map(|c| if c.is_ascii_alphanumeric() || "._-".contains(c) { c } else { '_' }).collect();
        let safe = safe.trim_matches(|c| "._-".contains(c));
        let safe = if safe.is_empty() { "emulator" } else { safe };
        let taken = |id: &str| self.0.join(format!("{id}.ini")).exists() || self.0.join(format!("{id}.avd")).exists();
        std::iter::once(safe.to_string())
            .chain((2..).map(|n| format!("{safe}_{n}")))
            .find(|id| !taken(id))
            .expect("there is always a free number")
    }

    pub fn delete(&self, id: &str) -> Result<()> {
        let avd = self.get(id)?;
        fs::remove_dir_all(&avd.dir).context("The emulator could not be deleted. Stop it first and try again")?;
        fs::remove_file(self.0.join(format!("{id}.ini"))).context("The emulator could not be deleted completely")
    }

    /// Back to how it was when new. Keeps its settings.
    pub fn wipe(&self, id: &str) -> Result<()> {
        let avd = self.get(id)?;
        for entry in fs::read_dir(&avd.dir).context("The emulator's files could not be read")?.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_data = name.starts_with("userdata")
                || name.starts_with("cache.img")
                || name.starts_with("encryptionkey.img")
                || name.starts_with("sdcard.img.qcow2")
                || name.ends_with(".qcow2")
                || name == "data"
                || name == "snapshots"
                || name == "multiinstance.lock";
            if !is_data {
                continue;
            }
            let gone = if path.is_dir() { fs::remove_dir_all(&path) } else { fs::remove_file(&path) };
            gone.context("The emulator could not be wiped. Stop it first and try again")?;
        }
        Ok(())
    }

    pub fn clear_saved_state(&self, id: &str) -> Result<()> {
        let dir = self.get(id)?.dir.join("snapshots");
        if dir.exists() {
            fs::remove_dir_all(dir).context("The saved state could not be cleared. Stop the emulator and try again")?;
        }
        Ok(())
    }

    pub fn set_quick_start(&self, id: &str, on: bool) -> Result<()> {
        let file = self.get(id)?.dir.join("config.ini");
        let mut config = read_ini(&file).context("The emulator's settings could not be read")?;
        config.insert("fastboot.forceColdBoot".into(), if on { "no" } else { "yes" }.into());
        config.insert("fastboot.forceFastBoot".into(), if on { "yes" } else { "no" }.into());
        write_ini(&file, &config)
    }
}

fn api_of(text: &str) -> Option<u32> {
    let (_, rest) = text.split_once("android-")?;
    rest.chars().take_while(char::is_ascii_digit).collect::<String>().parse().ok()
}

fn tidy_name(device: &str) -> String {
    let text = device.replace('_', " ");
    let mut letters = text.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + letters.as_str(),
        None => "Emulator".into(),
    }
}

fn folder_size(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => folder_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map_or(0, |m| m.len()),
            _ => 0,
        })
        .sum()
}

fn read_ini(path: &Path) -> Option<BTreeMap<String, String>> {
    let text = fs::read_to_string(path).ok()?;
    Some(
        text.lines()
            .filter(|l| !l.trim_start().starts_with(['#', ';']))
            .filter_map(|l| l.split_once('='))
            .map(|(k, v)| (k.trim().to_string(), v.trim().to_string()))
            .collect(),
    )
}

fn write_ini<K: AsRef<str>>(path: &Path, values: &BTreeMap<K, String>) -> Result<()> {
    let text: String = values.iter().map(|(k, v)| format!("{}={v}\n", k.as_ref())).collect();
    // Written beside and then swapped in, so a crash never leaves half a file.
    let temp = path.with_extension("ini.new");
    fs::write(&temp, text)
        .and_then(|_| fs::rename(&temp, path))
        .context("The emulator could not be saved. Check that there is free disk space")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> (tempfile::TempDir, AvdHome) {
        let dir = tempfile::tempdir().unwrap();
        let home = AvdHome(dir.path().join("avd"));
        (dir, home)
    }

    fn new(name: &str) -> NewAvd {
        NewAvd {
            name: name.into(),
            model: "medium_phone".into(),
            image: "system-images;android-36;google_apis;x86_64".into(),
            ram_gb: 2,
            storage_gb: 6,
            quick_start: false,
        }
    }

    #[test]
    fn creates_an_emulator_that_it_can_list() {
        let (_dir, home) = home();
        let avd = home.create(&new("Medium phone 16")).unwrap();
        assert_eq!(avd.id, "Medium_phone_16");
        assert_eq!(
            (avd.name.as_str(), avd.model.as_str(), avd.android().as_str()),
            ("Medium phone 16", "Medium phone", "16")
        );
        assert!(!avd.quick_start, "an emulator starts fresh by default");
        let config = read_ini(&avd.dir.join("config.ini")).unwrap();
        assert_eq!(config["hw.ramSize"], "2048");
        assert_eq!(config["disk.dataPartition.size"], "6442450944");
        assert_eq!(config["image.sysdir.1"], "system-images/android-36/google_apis/x86_64/");
        assert_eq!(home.list(), [avd]);
    }

    #[test]
    fn refuses_a_name_that_is_taken_or_empty() {
        let (_dir, home) = home();
        home.create(&new("Test")).unwrap();
        assert!(home.create(&new("test")).unwrap_err().to_string().contains("already"));
        assert!(home.create(&new("  ")).is_err());
        assert!(home.create(&new("two\nlines=1")).is_err());
    }

    #[test]
    fn makes_a_safe_file_name_from_any_name() {
        let (_dir, home) = home();
        assert_eq!(home.create(&new("../मेरा फोन")).unwrap().id, "emulator");
        assert_eq!(home.create(&new("a/b")).unwrap().id, "a_b");
        assert_eq!(home.create(&new("a b")).unwrap().id, "a_b_2");
    }

    #[test]
    fn switches_quick_start_and_clears_the_saved_state() {
        let (_dir, home) = home();
        let avd = home.create(&new("Test")).unwrap();
        home.set_quick_start(&avd.id, true).unwrap();
        assert!(home.get(&avd.id).unwrap().quick_start);
        let state = avd.dir.join("snapshots/default_boot");
        fs::create_dir_all(&state).unwrap();
        fs::write(state.join("ram.bin"), vec![0; 5000]).unwrap();
        assert_eq!(avd.saved_state_size(), 5000);
        home.clear_saved_state(&avd.id).unwrap();
        assert_eq!(avd.saved_state_size(), 0);
    }

    #[test]
    fn wiping_keeps_the_settings() {
        let (_dir, home) = home();
        let avd = home.create(&new("Test")).unwrap();
        for file in ["userdata-qemu.img", "userdata-qemu.img.qcow2", "cache.img"] {
            fs::write(avd.dir.join(file), "data").unwrap();
        }
        home.wipe(&avd.id).unwrap();
        assert_eq!(fs::read_dir(&avd.dir).unwrap().count(), 1);
        assert_eq!(home.get(&avd.id).unwrap(), avd);
    }

    #[test]
    fn deleting_removes_everything() {
        let (_dir, home) = home();
        let avd = home.create(&new("Test")).unwrap();
        home.delete(&avd.id).unwrap();
        assert!(home.list().is_empty() && !avd.dir.exists());
        assert!(home.delete(&avd.id).is_err());
    }

    #[test]
    fn reads_emulators_made_by_other_tools() {
        let (_dir, home) = home();
        let dir = home.0.join("Pixel_8.avd");
        fs::create_dir_all(&dir).unwrap();
        fs::write(home.0.join("Pixel_8.ini"), "path=/gone/Pixel_8.avd\ntarget=android-34\n").unwrap();
        fs::write(dir.join("config.ini"), "hw.device.name = pixel_8\nimage.sysdir.1 = system-images/android-34/x/\n")
            .unwrap();
        let avd = home.get("Pixel_8").unwrap();
        assert_eq!((avd.name.as_str(), avd.model.as_str(), avd.android().as_str()), ("Pixel 8", "Pixel 8", "14"));
        assert!(avd.quick_start, "other tools use quick start unless told otherwise");
    }

    #[cfg(unix)]
    #[test]
    fn notices_an_emulator_that_somebody_else_started() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!is_in_use(dir.path()));
        let lock = dir.path().join("hardware-qemu.ini.lock");
        // A process that is no emulator, as when the number is used again.
        fs::write(&lock, std::process::id().to_string()).unwrap();
        assert!(!is_in_use(dir.path()));
        let mut qemu = std::process::Command::new("sh").args(["-c", "sleep 5; : qemu-system-x86_64"]).spawn().unwrap();
        fs::write(&lock, qemu.id().to_string()).unwrap();
        assert!(is_in_use(dir.path()));
        qemu.kill().unwrap();
        qemu.wait().unwrap();
        assert!(!is_in_use(dir.path()));
    }
}
