//! The heart of the app. It follows which devices are connected, watches each
//! one for crashes, and tells the screen about every change.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::sync::{broadcast, mpsc, oneshot, Notify};
use tokio::task::AbortHandle;
use tokio::time::{interval, sleep, timeout, MissedTickBehavior};

use crate::adb::{Adb, AdbDevice};
use crate::avd::{Avd, AvdHome, NewAvd};
use crate::crash::{self, Detector};
use crate::download::Cancel;
use crate::emulator::{find_console, Console, Running};
use crate::error::{Context, Error, Result};
use crate::info::{self, Info};
use crate::location::{self, Position};
use crate::logs::{self, LogLine, LogStore};
use crate::mirror::{self, Mirror, Packet};
use crate::mp4::Recorder;
use crate::pairing::{self, PairingCode};
use crate::repository::{android_name, Host, Package, Repository};
use crate::rotation;
use crate::sdk::Sdk;
use crate::stats::{self, Sample, Stats};
use crate::store::{Place, Settings, Store};
use crate::tools::{self, Part, Tools};
use crate::update::{self, NewVersion};

const STATS_EVERY: Duration = Duration::from_millis(1500);
const LOGS_EVERY: Duration = Duration::from_millis(250);
const NOTIFICATIONS: usize = 200;
const FIRST_PICTURE: Duration = Duration::from_secs(10);

/// Where the app keeps things. Tests use folders of their own.
#[derive(Debug, Clone)]
pub struct Places {
    pub config: PathBuf,
    pub pictures: PathBuf,
    pub videos: PathBuf,
    pub avds: AvdHome,
}

impl Places {
    pub fn usual() -> Self {
        let home = dirs::home_dir().unwrap_or_default();
        Places {
            config: dirs::config_dir().unwrap_or_else(|| home.clone()).join("droiddock"),
            pictures: dirs::picture_dir().unwrap_or_else(|| home.clone()).join("DroidDock"),
            videos: dirs::video_dir().unwrap_or(home).join("DroidDock"),
            avds: AvdHome::locate(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum DeviceKind {
    Emulator,
    Phone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Status {
    Off,
    Starting,
    Running,
    Stopping,
    Usb,
    Wifi,
    Connecting,
    NotConnected,
    /// The phone asks whether to trust this computer.
    NeedsPermission,
    /// This computer's system does not allow it by USB.
    Blocked,
    /// Older than Android 11.
    TooOld,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub kind: DeviceKind,
    pub name: String,
    pub model: String,
    pub android: String,
    pub status: Status,
    /// True when its screen can be opened.
    pub ready: bool,
    pub quick_start: bool,
    pub saved_state: u64,
    pub recording: bool,
    /// The location set from DroidDock, if any.
    pub location: Option<String>,
    pub app: Option<WatchedApp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WatchedApp {
    pub package: String,
    pub name: String,
    pub pinned: bool,
    pub running: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    pub devices: Vec<Device>,
    pub notifications: Vec<Notification>,
    pub settings: Settings,
    /// Whether phones can be used: adb is on this computer.
    pub has_tools: bool,
    pub has_emulator: bool,
    pub tools_folder: PathBuf,
    /// Why no device can be shown at all, such as adb not starting.
    pub problem: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum NoticeKind {
    Crash,
    Screenshot,
    Recording,
    Phone,
    Emulator,
    Problem,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub id: u64,
    pub kind: NoticeKind,
    pub device: Option<String>,
    pub title: String,
    pub text: String,
    /// Milliseconds since 1970.
    pub at: u64,
    /// For a crash: the whole error, ready to copy.
    pub details: Option<String>,
    pub file: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Event {
    State(Box<State>),
    /// Something new to show in the corner, for a crash, or in the list.
    Notification(Notification),
    Stats {
        device: String,
        stats: Stats,
    },
    #[serde(rename_all = "camelCase")]
    Logs {
        device: String,
        lines: Vec<LogLine>,
        restart: bool,
    },
    Download(Progress),
    Pairing(PairingState),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub title: String,
    pub done: u64,
    pub total: u64,
    /// "unpacking" has no exact progress.
    pub unpacking: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "step", rename_all = "camelCase")]
pub enum PairingState {
    /// `content` is what the picture says, for anyone who cannot scan it.
    Waiting {
        svg: String,
        content: String,
    },
    Connecting,
    Done {
        device: String,
    },
    Failed {
        reason: String,
    },
}

/// A download that the user must say yes to first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Offer {
    /// Package names, such as `platform-tools`. Empty if nothing is missing.
    pub packages: Vec<String>,
    pub size: u64,
    /// Google's licence terms, which the user accepts with the download.
    pub terms: String,
    /// What the wish needs, with what is here already and what is not.
    pub parts: Vec<Part>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AndroidVersion {
    pub image: String,
    pub name: String,
    pub installed: bool,
}

struct Link {
    info: Info,
    wireless: bool,
    task: AbortHandle,
}

#[derive(Default)]
struct Watched {
    logs: LogStore,
    pending: Vec<LogLine>,
    /// The screen shows everything the device logs, not only the app.
    everything: bool,
    restart: bool,
    pinned: Option<String>,
    sample: Option<Sample>,
    names: HashMap<String, String>,
    /// When its newest log line was written, by the device's own clock.
    last_log: String,
    recording: Option<mpsc::Sender<()>>,
    /// Set while DroidDock has the screen on its side: whether it turned by
    /// itself before.
    turned: Option<bool>,
    location: Option<(Position, AbortHandle)>,
}

struct Inner {
    sdk: Sdk,
    adb: Adb,
    store: Store,
    problem: Option<String>,
    /// True while an adb server answers, whoever started it.
    adb_answers: bool,
    listed: Vec<AdbDevice>,
    links: BTreeMap<String, Link>,
    watched: HashMap<String, Watched>,
    starting: HashSet<String>,
    stopping: HashSet<String>,
    /// Emulators whose program DroidDock started and which still runs.
    started: HashMap<String, Option<oneshot::Sender<()>>>,
    connecting: HashSet<String>,
    notifications: Vec<Notification>,
    next_notification: u64,
    shown: Option<String>,
    pairing: Option<AbortHandle>,
    repository: Option<Arc<Repository>>,
    download: Option<Cancel>,
    last_state: Option<Box<State>>,
}

#[derive(Clone)]
pub struct Hub {
    inner: Arc<Mutex<Inner>>,
    events: broadcast::Sender<Event>,
    /// Wakes the device follower after the tools are installed.
    retry: Arc<Notify>,
    places: Places,
}

impl Hub {
    pub fn new(places: Places) -> Self {
        let store = Store::open(&places.config);
        let sdk = Sdk::locate(store.saved.settings.tools_folder.as_deref());
        let adb = Adb::new(sdk.adb());
        Self::with(places, sdk, adb)
    }

    pub fn with(places: Places, sdk: Sdk, adb: Adb) -> Self {
        let inner = Inner {
            store: Store::open(&places.config),
            sdk,
            adb,
            problem: None,
            adb_answers: false,
            listed: vec![],
            links: BTreeMap::new(),
            watched: HashMap::new(),
            starting: HashSet::new(),
            stopping: HashSet::new(),
            started: HashMap::new(),
            connecting: HashSet::new(),
            notifications: vec![],
            next_notification: 1,
            shown: None,
            pairing: None,
            repository: None,
            download: None,
            last_state: None,
        };
        Hub { inner: Arc::new(Mutex::new(inner)), events: broadcast::channel(1024).0, retry: Arc::default(), places }
    }

    pub fn events(&self) -> broadcast::Receiver<Event> {
        self.events.subscribe()
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn adb(&self) -> Adb {
        self.lock().adb.clone()
    }

    /// Runs for as long as the app is open.
    pub async fn run(&self) {
        tokio::join!(self.follow_devices(), self.reconnect_phones(), self.follow_shown_app(), self.send_logs());
    }

    // ---- which devices are there ----

    async fn follow_devices(&self) {
        loop {
            let adb = self.adb();
            if let Err(e) = self.follow_list(&adb).await {
                let gone: Vec<String> = {
                    let mut inner = self.lock();
                    inner.listed.clear();
                    inner.adb_answers = false;
                    // Missing tools have a message of their own.
                    inner.problem = inner.sdk.adb().map(|_| e.to_string());
                    inner.links.keys().cloned().collect()
                };
                gone.iter().for_each(|serial| self.unlink(serial));
                self.publish();
            }
            timeout(Duration::from_secs(3), self.retry.notified()).await.ok();
        }
    }

    async fn follow_list(&self, adb: &Adb) -> Result<()> {
        adb.ensure_server().await?;
        let mut list = adb.track_devices().await?;
        loop {
            let devices = list.next().await?;
            {
                let mut inner = self.lock();
                inner.problem = None;
                inner.adb_answers = true;
            }
            self.update_list(devices);
        }
    }

    fn update_list(&self, devices: Vec<AdbDevice>) {
        let gone: Vec<String> = {
            let mut inner = self.lock();
            inner.listed = devices.clone();
            let ready = |serial: &String| devices.iter().any(|d| &d.serial == serial && d.is_ready());
            inner.links.keys().filter(|s| !ready(s)).cloned().collect()
        };
        gone.iter().for_each(|serial| self.unlink(serial));
        for device in devices.into_iter().filter(AdbDevice::is_ready) {
            if !self.lock().links.contains_key(&device.serial) {
                self.link(device);
            }
        }
        self.publish();
    }

    /// Starts watching a device that just connected. Each device has its own
    /// task, so a problem with one never disturbs the others.
    fn link(&self, device: AdbDevice) {
        let hub = self.clone();
        let serial = device.serial.clone();
        let task = tokio::spawn(async move { hub.watch(device.serial).await }).abort_handle();
        let wireless = AdbDevice { serial: serial.clone(), state: String::new() }.is_wireless();
        self.lock().links.insert(serial, Link { info: Info::default(), wireless, task });
    }

    fn unlink(&self, serial: &str) {
        let (link, still_there) = {
            let mut inner = self.lock();
            let Some(link) = inner.links.remove(serial) else { return };
            link.task.abort();
            let id = device_id(&link.info, serial);
            let still_there = inner.links.iter().any(|(s, l)| device_id(&l.info, s) == id);
            if !still_there {
                if let Some(watched) = inner.watched.get_mut(&id) {
                    watched.recording = None;
                    watched.sample = None;
                    if let Some((_, task)) = watched.location.take() {
                        task.abort();
                    }
                }
                inner.stopping.remove(&id);
            }
            (link, still_there)
        };
        if still_there || link.info.hardware_id.is_empty() || !link.info.is_supported() || link.info.avd.is_some() {
            return;
        }
        let id = link.info.hardware_id.clone();
        let Some(name) = self.lock().store.phone(&id).ok().map(|p| p.name.clone()) else { return };
        let what_now = match link.wireless {
            true => "Check that it is on the same Wi-Fi. It reconnects by itself.",
            false => "Plug the cable in again to reconnect.",
        };
        self.notify(NoticeKind::Phone, Some(&id), format!("{name} disconnected"), what_now.into());
    }

    async fn watch(&self, serial: String) {
        let adb = self.adb();
        let info = loop {
            match info::read(&adb, &serial).await {
                Ok(info) if info.api > 0 && (info.booted || !serial.starts_with("emulator-")) => break info,
                Ok(info) if info.api > 0 => self.set_info(&serial, info),
                _ => {}
            }
            sleep(Duration::from_millis(700)).await;
        };
        self.set_info(&serial, info.clone());
        let id = device_id(&info, &serial);
        if info.avd.is_none() && !serial.starts_with("emulator-") {
            self.lock().store.remember(&id, &info.name, &info.android).ok();
        }
        if !info.is_supported() {
            self.publish();
            return;
        }
        self.announce(&id, &info, &serial);
        self.publish();
        let left = self.lock().store.phone(&id).is_ok_and(|p| p.location_set);
        if left && self.lock().watched.get(&id).is_none_or(|w| w.location.is_none()) {
            self.give_real_location_back(&id, &serial, info.api).await.ok();
        }
        let names = self.clone();
        let names_for = (serial.clone(), id.clone());
        let names = tokio::spawn(async move { names.learn_names(names_for.0, names_for.1).await });
        let _stop_with_me = StopOnDrop(names.abort_handle());
        // By USB and by Wi-Fi at once, one of the two does the watching. That
        // changes when the cable is plugged in or out.
        let is_best = || self.serial(&id).is_ok_and(|s| s == serial);
        loop {
            while !is_best() {
                sleep(Duration::from_millis(500)).await;
            }
            let replaced = async {
                while is_best() {
                    sleep(Duration::from_millis(500)).await;
                }
            };
            tokio::select! {
                () = self.read_logs(&adb, &serial, &id) => {}
                () = replaced => {}
            }
        }
    }

    fn set_info(&self, serial: &str, info: Info) {
        {
            let mut inner = self.lock();
            let id = device_id(&info, serial);
            if info.booted {
                inner.starting.remove(&id);
            }
            if let Some(link) = inner.links.get_mut(serial) {
                link.info = info;
            }
        }
        self.publish();
    }

    /// Says that a device is there, unless it was there already another way.
    fn announce(&self, id: &str, info: &Info, serial: &str) {
        let (name, known, seen) = {
            let inner = self.lock();
            let others = inner.links.iter().any(|(s, l)| s != serial && device_id(&l.info, s) == id);
            let name = match &info.avd {
                Some(avd) => self.places.avds.get(avd).map(|a| a.name).unwrap_or_else(|_| info.name.clone()),
                None => {
                    inner.store.saved.phones.iter().find(|p| p.id == id).map_or(info.name.clone(), |p| p.name.clone())
                }
            };
            let seen =
                inner.notifications.iter().any(|n| n.device.as_deref() == Some(id) && n.kind == NoticeKind::Phone);
            (name, others, seen)
        };
        if known {
            return;
        }
        if serial.starts_with("emulator-") {
            let text = format!("Emulator, Android {}", info.android);
            self.notify(NoticeKind::Emulator, Some(id), format!("{name} is running"), text);
        } else if seen {
            self.notify(NoticeKind::Phone, Some(id), format!("{name} is back"), "It reconnected by itself.".into());
        } else {
            let how =
                if (AdbDevice { serial: serial.into(), state: String::new() }).is_wireless() { "Wi-Fi" } else { "USB" };
            self.notify(
                NoticeKind::Phone,
                Some(id),
                format!("{name} is connected"),
                format!("By {how}, Android {}", info.android),
            );
        }
    }

    /// Learns the names of the apps, and again when an app opens that was
    /// not there before.
    async fn learn_names(&self, serial: String, id: String) {
        sleep(Duration::from_secs(2)).await;
        let adb = self.adb();
        let mut asked_for = HashSet::new();
        loop {
            if let Ok(names) = mirror::app_names(&adb, &serial).await {
                if !names.is_empty() {
                    self.lock().watched.entry(id.clone()).or_default().names = names.into_iter().collect();
                    self.publish();
                }
            }
            loop {
                sleep(Duration::from_secs(1)).await;
                let inner = self.lock();
                let Some(watched) = inner.watched.get(&id) else { continue };
                let Some(open) = watched.sample.as_ref().map(|s| &s.package).filter(|p| !p.is_empty()) else {
                    continue;
                };
                if !watched.names.contains_key(open) && asked_for.insert(open.clone()) {
                    break;
                }
            }
        }
    }

    // ---- logs and crashes ----

    async fn read_logs(&self, adb: &Adb, serial: &str, id: &str) {
        // Only what happens from now on counts as a new crash.
        let mut since = match adb.shell_text(serial, "date '+%m-%d %H:%M:%S'").await {
            Ok(now) => format!("{}.000", now.trim()),
            Err(_) => String::new(),
        };
        let mut detector = Detector::default();
        let mut from = "300".to_string();
        // After a short break some lines are here already. A clock that was
        // set back makes the last one useless.
        let last = self.lock().watched.get(id).map(|w| w.last_log.clone()).unwrap_or_default();
        let mut known_until = Some(last).filter(|l| !l.is_empty() && *l <= since);
        loop {
            if let Ok(stream) = adb.exec(serial, &format!("logcat -b main,system,crash -v threadtime -T {from}")).await
            {
                let mut lines = BufReader::new(stream);
                let mut buffer = vec![];
                loop {
                    buffer.clear();
                    let wait = if detector.is_busy() { Duration::from_millis(150) } else { Duration::from_secs(3600) };
                    match timeout(wait, lines.read_until(b'\n', &mut buffer)).await {
                        Ok(Ok(n)) if n > 0 => {
                            let text = String::from_utf8_lossy(&buffer);
                            let Some(line) = logs::parse(&text) else { continue };
                            let new = line.stamp >= since;
                            if new {
                                since.clone_from(&line.stamp);
                                for crash in detector.feed(&line, Instant::now()) {
                                    self.report_crash(adb, serial, id, crash).await;
                                }
                            }
                            if known_until.as_ref().is_some_and(|k| line.stamp <= *k) {
                                continue;
                            }
                            known_until = None;
                            self.add_log(id, line);
                        }
                        Ok(_) => break,
                        Err(_) => {}
                    }
                    for crash in detector.finished(Instant::now()) {
                        self.report_crash(adb, serial, id, crash).await;
                    }
                }
            }
            // The log reader on the device can end by itself. Carry on after
            // the last line that was read.
            if !since.is_empty() {
                from = format!("'{since}'");
            }
            sleep(Duration::from_secs(1)).await;
        }
    }

    fn add_log(&self, id: &str, line: LogLine) {
        let mut inner = self.lock();
        let shown = inner.shown.as_deref() == Some(id);
        let watched = inner.watched.entry(id.into()).or_default();
        watched.last_log.clone_from(&line.stamp);
        let (line, from_app) = watched.logs.add(line);
        if shown && !watched.restart && (from_app || watched.everything) {
            watched.pending.push(line);
            if watched.pending.len() > logs::KEEP {
                watched.pending.drain(..logs::KEEP / 10);
            }
        }
    }

    async fn send_logs(&self) {
        let mut clock = interval(LOGS_EVERY);
        clock.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            clock.tick().await;
            let event = {
                let mut inner = self.lock();
                let Some(device) = inner.shown.clone() else { continue };
                let Some(watched) = inner.watched.get_mut(&device) else { continue };
                let restart = std::mem::take(&mut watched.restart);
                let pending = std::mem::take(&mut watched.pending);
                let lines = if restart { watched.logs.lines(watched.everything) } else { pending };
                if lines.is_empty() && !restart {
                    continue;
                }
                Event::Logs { device, lines, restart }
            };
            self.events.send(event).ok();
        }
    }

    async fn report_crash(&self, adb: &Adb, serial: &str, id: &str, crash: crash::Crash) {
        let mut package = crash.package.clone();
        if package.is_empty() {
            let known = self.lock().watched.get(id).and_then(|w| {
                let sample = w.sample.as_ref()?;
                sample.pids.contains(&crash.pid).then(|| sample.package.clone())
            });
            package = match known {
                Some(package) => package,
                None => {
                    let ask = adb.shell(serial, &format!("cat /proc/{}/cmdline", crash.pid)).await;
                    let text = ask.map(|o| o.text()).unwrap_or_default();
                    text.split(['\0', ':']).next().unwrap_or_default().trim().to_string()
                }
            };
        }
        let app = match package.as_str() {
            "" => "An app".to_string(),
            package => self.app_name(id, package),
        };
        let title = match crash.kind {
            crash::Kind::Stopped => format!("{app} stopped"),
            crash::Kind::Error => format!("{app} had an error"),
            crash::Kind::NotResponding => format!("{app} is not responding"),
        };
        self.add_notification(Notification {
            id: 0,
            kind: NoticeKind::Crash,
            device: Some(id.into()),
            title,
            text: crash.summary,
            at: now(),
            details: Some(crash.details),
            file: None,
        });
    }

    fn app_name(&self, id: &str, package: &str) -> String {
        let inner = self.lock();
        let known = inner.watched.get(id).and_then(|w| w.names.get(package).cloned());
        known.unwrap_or_else(|| name_from_package(package))
    }

    // ---- the app that is open on the shown device ----

    async fn follow_shown_app(&self) {
        let mut clock = interval(STATS_EVERY);
        clock.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            clock.tick().await;
            let Some(id) = self.lock().shown.clone() else { continue };
            let Ok(serial) = self.ready_serial(&id) else { continue };
            let pinned = self.lock().watched.get(&id).and_then(|w| w.pinned.clone());
            let adb = self.adb();
            let sample = stats::sample(&adb, &serial, pinned.as_deref());
            let Ok(Ok(sample)) = timeout(Duration::from_secs(8), sample).await else { continue };
            self.use_sample(&id, pinned, sample);
        }
    }

    fn use_sample(&self, id: &str, pinned: Option<String>, sample: Sample) {
        let stats = {
            let mut inner = self.lock();
            let watched = inner.watched.entry(id.into()).or_default();
            if watched.pinned != pinned {
                return; // the user pinned something else meanwhile
            }
            let stats = stats::compare(watched.sample.as_ref(), &sample);
            let same_app = watched.sample.as_ref().is_some_and(|s| s.package == sample.package);
            if same_app {
                if watched.logs.also_follow(&sample.pids) && !watched.everything {
                    watched.restart = true;
                    watched.pending.clear();
                }
            } else {
                watched.logs.follow(&sample.pids);
                if !watched.everything {
                    watched.restart = true;
                    watched.pending.clear();
                }
            }
            watched.sample = Some(sample);
            stats
        };
        self.publish();
        self.events.send(Event::Stats { device: id.into(), stats }).ok();
    }

    /// Tells the hub which device is on display, so that only that one costs
    /// any work beyond watching for crashes.
    pub fn show(&self, id: Option<String>) {
        let mut inner = self.lock();
        if let Some(id) = &id {
            let watched = inner.watched.entry(id.clone()).or_default();
            watched.restart = true;
            watched.pending.clear();
        }
        inner.shown = id;
    }

    pub fn show_all_logs(&self, id: &str, everything: bool) {
        let mut inner = self.lock();
        let watched = inner.watched.entry(id.into()).or_default();
        watched.everything = everything;
        watched.restart = true;
        watched.pending.clear();
    }

    /// Keeps watching the app that is open now, or follows the open app again.
    pub fn pin_app(&self, id: &str, pin: bool) -> Result<()> {
        {
            let mut inner = self.lock();
            let watched = inner.watched.entry(id.into()).or_default();
            let open = watched.sample.as_ref().map(|s| s.package.clone()).filter(|p| !p.is_empty());
            watched.pinned = match pin {
                true => Some(open.context("Open an app on the device first")?),
                false => None,
            };
        }
        self.publish();
        Ok(())
    }

    // ---- emulators ----

    pub async fn android_versions(&self) -> Result<Vec<AndroidVersion>> {
        let sdk = self.lock().sdk.clone();
        let here = tools::images(&sdk, Host::this().abi());
        let version = |image: &str, api: u32, installed| AndroidVersion {
            image: image.into(),
            name: format!("Android {}", android_name(api)),
            installed,
        };
        let repository = match self.repository().await {
            Ok(repository) => repository,
            // Without internet, the versions that are here still work.
            Err(_) if !here.is_empty() => {
                let mut list: Vec<_> = here.iter().map(|i| version(&i.id, i.api, true)).collect();
                list.dedup_by(|a, b| a.name == b.name);
                return Ok(list);
            }
            Err(e) => return Err(e),
        };
        let offered = repository.system_images(Host::this().abi(), info::OLDEST_API);
        Ok(offered
            .into_iter()
            .map(|p| {
                let api = p.api.unwrap_or(0);
                // Another kind of the same version, such as the one with
                // Google Play, does as well. It is not downloaded again.
                match here.iter().find(|i| i.id == p.id).or_else(|| here.iter().find(|i| i.api == api)) {
                    Some(image) => version(&image.id, api, true),
                    None => version(&p.id, api, false),
                }
            })
            .collect())
    }

    /// The Android tools that are here, and those that are not. `sizes` asks
    /// Google's server how big the missing ones are.
    pub async fn tools(&self, sizes: bool) -> Tools {
        let sdk = self.lock().sdk.clone();
        let repository = if sizes { self.repository().await.ok() } else { None };
        tools::all(&sdk, Host::this().abi(), repository.as_deref())
    }

    /// The user has seen which Android tools were here. The note about it goes.
    pub fn tools_seen(&self) -> Result<()> {
        self.change_settings(|s| s.tools_seen = true)
    }

    async fn repository(&self) -> Result<Arc<Repository>> {
        if let Some(known) = self.lock().repository.clone() {
            return Ok(known);
        }
        let fresh = Arc::new(Repository::fetch().await?);
        self.lock().repository = Some(fresh.clone());
        Ok(fresh)
    }

    /// Downloads before creating, so the emulator never appears half-ready.
    pub fn create_emulator(&self, new: &NewAvd) -> Result<String> {
        let sdk = self.lock().sdk.clone();
        if !sdk.has_package(&new.image) {
            return Err(Error::new("That Android version is not on this computer yet"));
        }
        let avd = self.places.avds.create(new)?;
        self.publish();
        Ok(format!("{AVD}{}", avd.id))
    }

    pub fn start_emulator(&self, id: &str) -> Result<()> {
        let avd = self.avd(id)?;
        let (running, ended) = {
            let mut inner = self.lock();
            if inner.starting.contains(id) || inner.links.iter().any(|(s, l)| device_id(&l.info, s) == id) {
                return Ok(());
            }
            if avd.is_in_use() {
                return Err(Error::new(format!("{} is already running, and not ready yet. Wait a moment", avd.name)));
            }
            let running = Running::start(&inner.sdk, &avd)?;
            let (end, ended) = oneshot::channel();
            inner.starting.insert(id.into());
            inner.started.insert(id.into(), Some(end));
            (running, ended)
        };
        let hub = self.clone();
        let id = id.to_string();
        tokio::spawn(async move {
            let problem = running.wait(ended).await;
            let was_starting = {
                let mut inner = hub.lock();
                inner.started.remove(&id);
                inner.stopping.remove(&id);
                inner.starting.remove(&id)
            };
            if let Some(problem) = problem.filter(|_| was_starting) {
                hub.notify(NoticeKind::Problem, Some(&id), format!("{} did not start", avd.name), problem.to_string());
            }
            hub.publish();
        });
        self.publish();
        Ok(())
    }

    pub async fn stop_emulator(&self, id: &str) -> Result<()> {
        let avd = self.avd(id)?;
        self.lock().stopping.insert(id.into());
        self.publish();
        let result = self.shut_down(id, &avd).await;
        if result.is_err() {
            self.lock().stopping.remove(id);
            self.publish();
        }
        result
    }

    async fn shut_down(&self, id: &str, avd: &Avd) -> Result<()> {
        let console = match self.console_port(id) {
            Ok(port) => Console::open(port).await.ok(),
            // Android does not answer yet, but the emulator itself may.
            Err(_) => {
                let ports: Vec<u16> = self.lock().listed.iter().filter_map(AdbDevice::console_port).collect();
                find_console(ports, avd).await
            }
        };
        if let Some(console) = console {
            return console.kill().await;
        }
        // It has only just started, so there is nothing to save yet.
        match self.lock().started.get_mut(id).and_then(Option::take) {
            Some(end) => {
                end.send(()).ok();
                Ok(())
            }
            None => Err(Error::new(format!("{} is not answering yet. Try again in a moment", avd.name))),
        }
    }

    fn console_port(&self, id: &str) -> Result<u16> {
        let serial = self.serial(id)?;
        AdbDevice { serial, state: String::new() }.console_port().context("That device is not an emulator")
    }

    fn avd(&self, id: &str) -> Result<Avd> {
        self.places.avds.get(id.strip_prefix(AVD).context("That device is not an emulator")?)
    }

    /// Some changes need the emulator to be off, so it is shut down first.
    async fn avd_when_off(&self, id: &str) -> Result<Avd> {
        let avd = self.avd(id)?;
        let is_on = || {
            let inner = self.lock();
            inner.starting.contains(id)
                || inner.started.contains_key(id)
                || inner.links.iter().any(|(s, l)| device_id(&l.info, s) == id)
                || avd.is_in_use()
        };
        if is_on() {
            self.stop_emulator(id).await?;
            let off = async {
                while is_on() {
                    sleep(Duration::from_millis(100)).await;
                }
            };
            timeout(Duration::from_secs(60), off)
                .await
                .context(format!("{} did not shut down. Try again", avd.name))?;
        }
        Ok(avd)
    }

    pub async fn delete_emulator(&self, id: &str) -> Result<()> {
        let avd = self.avd_when_off(id).await?;
        self.places.avds.delete(&avd.id)?;
        self.publish();
        Ok(())
    }

    pub async fn wipe_emulator(&self, id: &str) -> Result<()> {
        let avd = self.avd_when_off(id).await?;
        self.places.avds.wipe(&avd.id)?;
        self.publish();
        Ok(())
    }

    pub async fn clear_saved_state(&self, id: &str) -> Result<()> {
        let avd = self.avd_when_off(id).await?;
        self.places.avds.clear_saved_state(&avd.id)?;
        self.publish();
        Ok(())
    }

    pub fn set_quick_start(&self, id: &str, on: bool) -> Result<()> {
        self.places.avds.set_quick_start(&self.avd(id)?.id, on)?;
        self.publish();
        Ok(())
    }

    /// Shuts down every running emulator and completes recordings, before the
    /// app closes.
    pub async fn close(&self) {
        let recording = {
            let mut inner = self.lock();
            let stopped: Vec<_> = inner.watched.values_mut().filter_map(|w| w.recording.take()).collect();
            !stopped.is_empty()
        };
        let mut shutting_down = false;
        for device in self.state().devices.into_iter().filter(|d| d.kind == DeviceKind::Emulator) {
            if matches!(device.status, Status::Running | Status::Starting | Status::Stopping) {
                shutting_down |= self.stop_emulator(&device.id).await.is_ok();
            }
        }
        let turned: Vec<(String, bool)> =
            self.lock().watched.iter().filter_map(|(id, w)| Some((id.clone(), w.turned?))).collect();
        for (id, by_itself) in turned.into_iter().filter(|(id, _)| !id.starts_with(AVD)) {
            if let Ok(serial) = self.ready_serial(&id) {
                timeout(Duration::from_secs(4), rotation::give_back(&self.adb(), &serial, by_itself)).await.ok();
            }
        }
        let phones: Vec<String> =
            self.lock().watched.iter().filter(|(_, w)| w.location.is_some()).map(|(id, _)| id.clone()).collect();
        for id in phones {
            timeout(Duration::from_secs(4), self.use_real_location(&id)).await.ok();
        }
        if recording {
            sleep(Duration::from_millis(300)).await;
        }
        // Saving the state for a quick start can take a while.
        timeout(Duration::from_secs(20), async {
            while shutting_down && self.has_running_emulator() {
                sleep(Duration::from_millis(100)).await;
            }
        })
        .await
        .ok();
    }

    pub fn has_running_emulator(&self) -> bool {
        let inner = self.lock();
        !inner.started.is_empty() || inner.links.keys().any(|s| s.starts_with("emulator-"))
    }

    // ---- phones ----

    pub fn start_pairing(&self) -> Result<()> {
        let code = PairingCode::new();
        let svg = code.svg()?;
        self.stop_pairing();
        let hub = self.clone();
        let task = tokio::spawn(async move {
            hub.events.send(Event::Pairing(PairingState::Waiting { svg, content: code.content() })).ok();
            let result = hub.pair(&code).await;
            let state = match result {
                Ok(device) => PairingState::Done { device },
                Err(e) => PairingState::Failed { reason: e.to_string() },
            };
            hub.events.send(Event::Pairing(state)).ok();
        });
        self.lock().pairing = Some(task.abort_handle());
        Ok(())
    }

    pub fn stop_pairing(&self) {
        if let Some(task) = self.lock().pairing.take() {
            task.abort();
        }
    }

    async fn pair(&self, code: &PairingCode) -> Result<String> {
        let adb = self.adb();
        adb.ensure_server().await?;
        let (wireless_name, paired_at) = pairing::pair(&adb, code).await?;
        self.events.send(Event::Pairing(PairingState::Connecting)).ok();
        let before: HashSet<String> = self.lock().links.keys().cloned().collect();
        // adb may connect by itself. Whichever is first wins.
        let connect = pairing::connect_after_pairing(&adb, wireless_name.as_deref(), &paired_at);
        let appears = async {
            loop {
                let found = self.lock().links.iter().find_map(|(serial, link)| {
                    let new = !before.contains(serial)
                        || wireless_name.as_ref().is_some_and(|n| serial.starts_with(n.as_str()));
                    (link.wireless && new && link.info.booted).then(|| device_id(&link.info, serial))
                });
                if let Some(id) = found {
                    return id;
                }
                sleep(Duration::from_millis(200)).await;
            }
        };
        tokio::pin!(appears);
        let id = tokio::select! {
            id = &mut appears => id,
            result = connect => {
                result?;
                timeout(Duration::from_secs(10), appears).await.context("The phone is paired but does not answer. Unlock it and try again")?
            }
        };
        let mut inner = self.lock();
        if let Ok(phone) = inner.store.phone(&id) {
            phone.wireless_name.clone_from(&wireless_name);
        }
        inner.store.save().ok();
        Ok(id)
    }

    /// Connects paired phones whenever they show up on the same Wi-Fi.
    async fn reconnect_phones(&self) {
        loop {
            let adb = self.adb();
            if adb.query("host:version").await.is_err() {
                sleep(Duration::from_secs(2)).await;
                continue;
            }
            let mut phones = pairing::listen(adb.clone(), pairing::CONNECTING);
            let mut tried: HashMap<String, Instant> = HashMap::new();
            while let Some(phone) = phones.recv().await {
                let wanted = {
                    let inner = self.lock();
                    let known =
                        inner.store.saved.phones.iter().find(|p| p.wireless_name.as_deref() == Some(&phone.name));
                    known.is_some_and(|k| !inner.links.iter().any(|(s, l)| device_id(&l.info, s) == k.id))
                };
                let just_tried = tried.get(&phone.address).is_some_and(|t| t.elapsed() < Duration::from_secs(5));
                if wanted && !just_tried {
                    tried.insert(phone.address.clone(), Instant::now());
                    adb.connect_wireless(&phone.address).await.ok();
                }
            }
            sleep(Duration::from_secs(5)).await;
        }
    }

    /// The Connect button: looks for the phone on the Wi-Fi right now.
    /// Lets this person use phones by USB, on Linux. Only after their yes.
    pub async fn allow_usb(&self) -> Result<()> {
        crate::usb::allow().await?;
        // adb looks at what it may use only when it starts.
        self.adb().stop_server().await;
        Ok(())
    }

    pub async fn connect_phone(&self, id: &str) -> Result<()> {
        let phone = self.lock().store.phone(id)?.clone();
        let Some(wireless_name) = phone.wireless_name else {
            return Err(Error::new(format!("Plug {} in by USB, or pair it to use it over Wi-Fi", phone.name)));
        };
        self.lock().connecting.insert(id.into());
        self.publish();
        let adb = self.adb();
        let mut phones = pairing::listen(adb.clone(), pairing::CONNECTING);
        let connect = async {
            while let Some(found) = phones.recv().await {
                if found.name == wireless_name && adb.connect_wireless(&found.address).await.is_ok() {
                    break;
                }
            }
            while self.ready_serial(id).is_err() {
                sleep(Duration::from_millis(100)).await;
            }
        };
        let result = timeout(Duration::from_secs(12), connect).await;
        self.lock().connecting.remove(id);
        self.publish();
        result.map_err(|_| {
            Error::new(format!(
                "{} was not found. Check that it is on the same Wi-Fi and that Wireless debugging is on",
                phone.name
            ))
        })
    }

    pub fn rename_phone(&self, id: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 60 || name.chars().any(char::is_control) {
            return Err(Error::new("Use a name of 1 to 60 letters"));
        }
        {
            let mut inner = self.lock();
            let phone = inner.store.phone(id)?;
            phone.name = name.into();
            phone.renamed = true;
            inner.store.save()?;
        }
        self.publish();
        Ok(())
    }

    /// Takes a phone off the list. It comes back if it is connected again.
    pub async fn remove_phone(&self, id: &str) -> Result<()> {
        let serials: Vec<String> = {
            let mut inner = self.lock();
            inner.store.phone(id)?;
            inner.store.saved.phones.retain(|p| p.id != id);
            inner.store.save()?;
            inner
                .links
                .iter()
                .filter(|(s, l)| l.wireless && device_id(&l.info, s) == id)
                .map(|(s, _)| s.clone())
                .collect()
        };
        for serial in serials {
            self.adb().disconnect(&serial).await.ok();
        }
        self.publish();
        Ok(())
    }

    // ---- device controls ----

    /// The name adb knows the device by. USB comes before Wi-Fi: it is faster.
    fn serial(&self, id: &str) -> Result<String> {
        let inner = self.lock();
        let mut links: Vec<(&String, &Link)> =
            inner.links.iter().filter(|(s, l)| device_id(&l.info, s) == id).collect();
        links.sort_by_key(|(_, l)| l.wireless);
        links.first().map(|(s, _)| s.to_string()).context("The device is not connected")
    }

    pub fn ready_serial(&self, id: &str) -> Result<String> {
        let serial = self.serial(id)?;
        let inner = self.lock();
        let info = &inner.links.get(&serial).context("The device is not connected")?.info;
        match info.booted && info.is_supported() {
            true => Ok(serial.clone()),
            false => Err(Error::new("The device is still starting")),
        }
    }

    pub async fn mirror(&self, id: &str, options: &mirror::Options) -> Result<Mirror> {
        let serial = self.ready_serial(id)?;
        let mut mirror = Mirror::start(&self.adb(), &serial, options).await?;
        if let Some(refused) = mirror.input_refused.take() {
            let (hub, id) = (self.clone(), id.to_string());
            tokio::spawn(async move {
                if refused.await.is_ok() {
                    hub.say_that_input_is_refused(&id);
                }
            });
        }
        Ok(mirror)
    }

    fn say_that_input_is_refused(&self, id: &str) {
        let name = self.lock().store.phone(id).map_or("The phone".to_string(), |p| p.name.clone());
        let title = format!("{name} does not take clicks yet");
        let known = self.lock().notifications.iter().any(|n| n.title == title && n.at + 60_000 > now());
        if !known {
            self.notify(NoticeKind::Problem, Some(id), title, mirror::INPUT_REFUSED.into());
        }
    }

    pub async fn rotate(&self, id: &str) -> Result<()> {
        let serial = self.ready_serial(id)?;
        let before = self.lock().watched.get(id).and_then(|w| w.turned);
        let turned = rotation::turn(&self.adb(), &serial, before).await?;
        self.lock().watched.entry(id.into()).or_default().turned = turned;
        Ok(())
    }

    pub async fn screenshot(&self, id: &str) -> Result<PathBuf> {
        let serial = self.ready_serial(id)?;
        let picture = screenshot(&self.adb(), &serial).await?;
        let file = self.new_file(&self.places.pictures, id, "png")?;
        std::fs::write(&file, picture)
            .context("The screenshot could not be saved. Check that there is free disk space")?;
        self.notify_file(NoticeKind::Screenshot, id, "Screenshot saved", &file);
        Ok(file)
    }

    pub async fn start_recording(&self, id: &str) -> Result<()> {
        if self.lock().watched.get(id).is_some_and(|w| w.recording.is_some()) {
            return Ok(());
        }
        let mut mirror = self.mirror(id, &mirror::Options::recording()).await?;
        let file = self.new_file(&self.places.videos, id, "mp4")?;
        let mut recorder = Recorder::create(&file)?;
        let (stop, mut stopped) = mpsc::channel::<()>(1);
        let (began, has_begun) = tokio::sync::oneshot::channel();
        self.lock().watched.entry(id.into()).or_default().recording = Some(stop);
        self.publish();
        let hub = self.clone();
        let id = id.to_string();
        tokio::spawn(async move {
            let mut first: Option<Instant> = None;
            let mut began = Some(began);
            let result = loop {
                tokio::select! {
                    _ = stopped.recv() => break Ok(()),
                    packet = mirror.next() => match packet {
                        Ok(Packet::Size { width, height }) => recorder.set_size(width, height),
                        Ok(Packet::Config(config)) => recorder.set_config(&config),
                        Ok(Packet::Frame { time, key, data }) => {
                            if key {
                                first.get_or_insert_with(Instant::now);
                                began.take().map(|b| b.send(()));
                            }
                            if let Err(e) = recorder.add(time, key, &data) {
                                break Err(e);
                            }
                        }
                        // The device is gone. What was recorded so far is kept.
                        Err(_) => break Ok(()),
                    }
                }
            };
            drop(mirror);
            let length = first.map_or(0, |f| f.elapsed().as_micros() as u64);
            if let Some(watched) = hub.lock().watched.get_mut(&id) {
                watched.recording = None;
            }
            match result.and_then(|_| recorder.finish(length)) {
                Ok(file) => hub.notify_file(NoticeKind::Recording, &id, "Recording saved", &file),
                Err(e) => {
                    hub.notify(NoticeKind::Problem, Some(&id), "The recording was not saved".into(), e.to_string())
                }
            }
            hub.publish();
        });
        // A busy device needs a moment for its first picture. Stopped before
        // that, there would be nothing to save.
        timeout(FIRST_PICTURE, has_begun).await.ok();
        Ok(())
    }

    pub fn stop_recording(&self, id: &str) {
        if let Some(watched) = self.lock().watched.get_mut(id) {
            watched.recording = None; // dropping the sender ends the recording
        }
    }

    fn new_file(&self, folder: &std::path::Path, id: &str, ending: &str) -> Result<PathBuf> {
        std::fs::create_dir_all(folder).context("The folder for saved files could not be made")?;
        let name = self.device_name(id);
        let safe: String = name.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect();
        let stamp = clock_text(SystemTime::now());
        Ok((1..)
            .map(|n| {
                let number = if n == 1 { String::new() } else { format!("-{n}") };
                folder.join(format!("{}-{stamp}{number}.{ending}", safe.trim_matches('-')))
            })
            .find(|p| !p.exists())
            .expect("there is always a free name"))
    }

    pub async fn set_location(&self, id: &str, text: &str, name: &str) -> Result<()> {
        let position = Position::parse(text)?;
        let serial = self.ready_serial(id)?;
        let adb = self.adb();
        let mut held = None;
        if id.starts_with(AVD) {
            Console::open(self.console_port(id)?).await?.set_location(position.latitude, position.longitude).await?;
        } else {
            let api = self.lock().links.get(&serial).map_or(0, |l| l.info.api);
            if api < location::COMMAND_API {
                let old = self.lock().watched.get_mut(id).and_then(|w| w.location.take());
                if let Some((_, old)) = old {
                    old.abort();
                    sleep(location::PROGRAM_ENDS).await;
                }
                held = Some(location::hold(&adb, &serial, position).await?);
            } else {
                location::prepare(&adb, &serial).await?;
                location::send(&adb, &serial, position).await?;
            }
        }
        let repeat = tokio::spawn(repeat_location(self.clone(), id.to_string(), serial, position, held)).abort_handle();
        {
            let mut inner = self.lock();
            let watched = inner.watched.entry(id.into()).or_default();
            if let Some((_, old)) = watched.location.replace((position, repeat)) {
                old.abort();
            }
            if let Ok(phone) = inner.store.phone(id) {
                phone.location_set = true;
            }
            inner.store.add_place(Place { name: name.trim().into(), position: position.text() })?;
        }
        self.publish();
        Ok(())
    }

    pub async fn use_real_location(&self, id: &str) -> Result<()> {
        if let Some((_, task)) = self.lock().watched.get_mut(id).and_then(|w| w.location.take()) {
            task.abort();
        }
        self.publish();
        if id.starts_with(AVD) {
            return Ok(()); // an emulator has no real location to go back to
        }
        let serial = self.ready_serial(id)?;
        let api = self.lock().links.get(&serial).map_or(0, |l| l.info.api);
        self.give_real_location_back(id, &serial, api).await
    }

    /// Also for a phone that was unplugged while its location was set.
    async fn give_real_location_back(&self, id: &str, serial: &str, api: u32) -> Result<()> {
        location::clear(&self.adb(), serial, api).await?;
        let mut inner = self.lock();
        if let Ok(phone) = inner.store.phone(id) {
            phone.location_set = false;
        }
        inner.store.save()
    }

    // ---- the Android tools ----

    /// What has to be downloaded: for phones, or for emulators with an image.
    pub async fn offer(&self, for_emulator: bool, image: Option<&str>) -> Result<Offer> {
        let sdk = self.lock().sdk.clone();
        let mut wanted = vec![];
        if sdk.adb().is_none() || (for_emulator && !sdk.has_package(tools::PLATFORM_TOOLS)) {
            wanted.push(tools::PLATFORM_TOOLS);
        }
        if for_emulator && sdk.emulator().is_none() {
            wanted.push(tools::EMULATOR);
        }
        wanted.extend(image.filter(|i| !sdk.has_package(i)));
        let needed = [Some(tools::PLATFORM_TOOLS), for_emulator.then_some(tools::EMULATOR), image];
        let parts = |offered: Option<&Repository>| {
            needed.iter().flatten().map(|id| tools::part(&sdk, id, !wanted.contains(id), offered)).collect()
        };
        if wanted.is_empty() {
            return Ok(Offer { packages: vec![], size: 0, terms: String::new(), parts: parts(None) });
        }
        let repository = self.repository().await?;
        let packages: Vec<&Package> = wanted
            .iter()
            .map(|id| repository.find(id).context("Google's server does not offer this for your computer"))
            .collect::<Result<_>>()?;
        let mut terms: Vec<&str> =
            packages.iter().filter_map(|p| repository.license(p)).map(|l| l.text.as_str()).collect();
        terms.dedup();
        Ok(Offer {
            packages: wanted.iter().map(|s| s.to_string()).collect(),
            size: packages.iter().map(|p| p.size).sum(),
            terms: terms.join("\n\n"),
            parts: parts(Some(&repository)),
        })
    }

    /// Downloads and unpacks what an offer named. Only after the user's yes.
    pub async fn install(&self, packages: Vec<String>) -> Result<()> {
        let repository = self.repository().await?;
        let (sdk, cancel) = {
            let mut inner = self.lock();
            if inner.download.is_some() {
                return Err(Error::new("A download is already running"));
            }
            let cancel = Cancel::default();
            inner.download = Some(cancel.clone());
            (inner.sdk.clone(), cancel)
        };
        let events = self.events.clone();
        let work = tokio::task::spawn_blocking(move || {
            let list: Vec<&Package> = packages
                .iter()
                .map(|id| repository.find(id).context("Google's server does not offer this for your computer"))
                .collect::<Result<_>>()?;
            let total: u64 = list.iter().map(|p| p.size).sum();
            let mut before = 0;
            for package in list {
                let title = tools::name(&package.id);
                let mut last = Instant::now() - Duration::from_secs(1);
                let tell = |done: u64, unpacking: bool| {
                    events
                        .send(Event::Download(Progress { title: title.clone(), done: before + done, total, unpacking }))
                        .ok();
                };
                crate::install::install(&sdk, package, &cancel, |done| {
                    if done >= package.size {
                        tell(done, true);
                    } else if last.elapsed() > Duration::from_millis(200) {
                        last = Instant::now();
                        tell(done, false);
                    }
                })?;
                if let Some(license) = repository.license(package) {
                    crate::install::record_license(&sdk, license)?;
                }
                before += package.size;
            }
            Ok(())
        });
        let result = work.await.context("The download stopped").and_then(|r| r);
        self.lock().download = None;
        self.use_new_tools();
        result
    }

    fn use_new_tools(&self) {
        {
            let mut inner = self.lock();
            if inner.adb.program().is_none() {
                inner.adb = Adb::new(inner.sdk.adb());
            }
        }
        self.retry.notify_one();
        self.publish();
    }

    /// Uses Android tools that are in a folder of the user's own choice.
    pub fn choose_tools_folder(&self, folder: &str) -> Result<()> {
        let folder = folder.trim().trim_matches(['"', '\'']);
        let path = match (folder.strip_prefix("~/"), dirs::home_dir()) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => PathBuf::from(folder),
        };
        let sdk = Sdk::at(&path).context(
            "There are no Android tools in that folder. Choose the one that holds the folder platform-tools or emulator",
        )?;
        {
            let mut inner = self.lock();
            inner.store.saved.settings.tools_folder = Some(path);
            inner.store.save()?;
            inner.sdk = sdk;
        }
        self.use_new_tools();
        Ok(())
    }

    /// Looks for a newer DroidDock. Nothing is downloaded yet.
    pub async fn new_version(&self, current: &str) -> Result<Option<NewVersion>> {
        update::check(current, update::Package::this()).await
    }

    /// Downloads a newer DroidDock and puts it in place. Only after the
    /// user's yes.
    pub async fn update(&self, version: NewVersion) -> Result<update::Next> {
        let cancel = {
            let mut inner = self.lock();
            if inner.download.is_some() {
                return Err(Error::new("A download is already running"));
            }
            let cancel = Cancel::default();
            inner.download = Some(cancel.clone());
            cancel
        };
        let events = self.events.clone();
        let folder = self.places.config.join("update");
        let work = tokio::task::spawn_blocking(move || {
            let title = format!("DroidDock {}", version.version);
            let total = version.size;
            let mut last = Instant::now() - Duration::from_secs(1);
            update::install(&version, &folder, &cancel, |done| {
                if done >= total || last.elapsed() > Duration::from_millis(200) {
                    last = Instant::now();
                    let unpacking = done >= total;
                    events.send(Event::Download(Progress { title: title.clone(), done, total, unpacking })).ok();
                }
            })
        });
        let result = work.await.context("The download stopped").and_then(|r| r);
        self.lock().download = None;
        result
    }

    pub fn stop_download(&self) {
        if let Some(cancel) = &self.lock().download {
            cancel.cancel();
        }
    }

    pub fn change_settings(&self, change: impl FnOnce(&mut Settings)) -> Result<()> {
        {
            let mut inner = self.lock();
            change(&mut inner.store.saved.settings);
            inner.store.save()?;
        }
        self.publish();
        Ok(())
    }

    // ---- telling the screen ----

    fn notify(&self, kind: NoticeKind, device: Option<&str>, title: String, text: String) {
        self.add_notification(Notification {
            id: 0,
            kind,
            device: device.map(Into::into),
            title,
            text,
            at: now(),
            details: None,
            file: None,
        });
    }

    fn notify_file(&self, kind: NoticeKind, id: &str, title: &str, file: &std::path::Path) {
        let folder = file.parent().unwrap_or(file).display();
        self.add_notification(Notification {
            id: 0,
            kind,
            device: Some(id.into()),
            title: title.into(),
            text: format!("{}. Saved in {folder}.", self.device_name(id)),
            at: now(),
            details: None,
            file: Some(file.into()),
        });
    }

    fn add_notification(&self, mut notification: Notification) {
        {
            let mut inner = self.lock();
            notification.id = inner.next_notification;
            inner.next_notification += 1;
            inner.notifications.push(notification.clone());
            let extra = inner.notifications.len().saturating_sub(NOTIFICATIONS);
            inner.notifications.drain(..extra);
        }
        self.events.send(Event::Notification(notification)).ok();
        self.publish();
    }

    fn device_name(&self, id: &str) -> String {
        self.state().devices.into_iter().find(|d| d.id == id).map_or_else(|| "Device".into(), |d| d.name)
    }

    /// Sends the whole picture, but only when something in it changed.
    fn publish(&self) {
        let state = Box::new(self.state());
        {
            let mut inner = self.lock();
            if inner.last_state.as_ref() == Some(&state) {
                return;
            }
            inner.last_state = Some(state.clone());
        }
        self.events.send(Event::State(state)).ok();
    }

    /// Looks at everything again, for example after another program changed it.
    pub fn refresh(&self) {
        self.publish();
    }

    pub fn state(&self) -> State {
        let avds = self.places.avds.list();
        let inner = self.lock();
        let mut devices = vec![];
        for avd in &avds {
            let id = format!("{AVD}{}", avd.id);
            let link = inner.links.iter().find(|(s, l)| device_id(&l.info, s) == id).map(|(_, l)| l);
            let status = match link {
                _ if inner.stopping.contains(&id) => Status::Stopping,
                Some(l) if l.info.booted => Status::Running,
                Some(_) => Status::Starting,
                None if inner.starting.contains(&id) => Status::Starting,
                None => Status::Off,
            };
            devices.push(Device {
                kind: DeviceKind::Emulator,
                name: avd.name.clone(),
                model: avd.model.clone(),
                android: avd.android(),
                quick_start: avd.quick_start,
                saved_state: avd.saved_state_size(),
                ..inner.device(id, status)
            });
        }
        // An emulator from another user folder or tool, without files here.
        for (serial, link) in &inner.links {
            let id = device_id(&link.info, serial);
            if serial.starts_with("emulator-") && !devices.iter().any(|d| d.id == id) && link.info.api > 0 {
                let status = if link.info.booted { Status::Running } else { Status::Starting };
                devices.push(Device {
                    kind: DeviceKind::Emulator,
                    name: link.info.avd.clone().unwrap_or_else(|| link.info.name.clone()).replace('_', " "),
                    model: link.info.name.clone(),
                    android: link.info.android.clone(),
                    ..inner.device(id, status)
                });
            }
        }
        for phone in &inner.store.saved.phones {
            let mut links: Vec<&Link> =
                inner.links.iter().filter(|(s, l)| device_id(&l.info, s) == phone.id).map(|(_, l)| l).collect();
            links.sort_by_key(|l| l.wireless);
            let status = match links.first() {
                Some(l) if !l.info.is_supported() => Status::TooOld,
                Some(l) if l.wireless => Status::Wifi,
                Some(_) => Status::Usb,
                None if inner.connecting.contains(&phone.id) => Status::Connecting,
                None => Status::NotConnected,
            };
            devices.push(Device {
                name: phone.name.clone(),
                android: phone.android.clone(),
                ..inner.device(phone.id.clone(), status)
            });
        }
        // A phone that has not said yes to this computer has no name yet.
        for listed in inner.listed.iter().filter(|d| !d.is_emulator() && d.state == "unauthorized") {
            devices.push(Device {
                name: "New phone".into(),
                ..inner.device(listed.serial.clone(), Status::NeedsPermission)
            });
        }
        for listed in inner.listed.iter().filter(|d| d.is_blocked()) {
            devices.push(Device { name: "New phone".into(), ..inner.device(listed.serial.clone(), Status::Blocked) });
        }
        // What can be used now comes first. The rest keeps its order.
        devices.sort_by_key(|d| !d.ready);
        State {
            devices,
            notifications: inner.notifications.iter().rev().cloned().collect(),
            settings: inner.store.saved.settings.clone(),
            has_tools: inner.sdk.adb().is_some() || inner.adb_answers,
            has_emulator: inner.sdk.emulator().is_some(),
            tools_folder: inner.sdk.root.clone(),
            problem: inner.problem.clone(),
        }
    }
}

impl Inner {
    /// The parts of a device that are the same for phones and emulators.
    fn device(&self, id: String, status: Status) -> Device {
        let watched = self.watched.get(&id);
        let sample = watched.and_then(|w| w.sample.as_ref());
        let package = watched.and_then(|w| w.pinned.clone()).or_else(|| sample.map(|s| s.package.clone()));
        let app = package.filter(|p| !p.is_empty()).map(|package| WatchedApp {
            name: watched.and_then(|w| w.names.get(&package).cloned()).unwrap_or_else(|| name_from_package(&package)),
            pinned: watched.is_some_and(|w| w.pinned.is_some()),
            running: sample.is_some_and(|s| s.package == package && !s.pids.is_empty()),
            package,
        });
        Device {
            kind: DeviceKind::Phone,
            name: String::new(),
            model: String::new(),
            android: String::new(),
            ready: matches!(status, Status::Running | Status::Usb | Status::Wifi),
            status,
            quick_start: false,
            saved_state: 0,
            recording: watched.is_some_and(|w| w.recording.is_some()),
            location: watched.and_then(|w| w.location.as_ref()).map(|(p, _)| p.text()),
            app,
            id,
        }
    }
}

const AVD: &str = "avd:";

fn device_id(info: &Info, serial: &str) -> String {
    match &info.avd {
        Some(avd) => format!("{AVD}{avd}"),
        None if info.hardware_id.is_empty() || serial.starts_with("emulator-") => serial.into(),
        None => info.hardware_id.clone(),
    }
}

struct StopOnDrop(AbortHandle);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

async fn repeat_location(hub: Hub, id: String, serial: String, position: Position, held: Option<location::Held>) {
    let adb = hub.adb();
    if let Some(mut held) = held {
        loop {
            held.ended().await;
            held = loop {
                sleep(Duration::from_secs(2)).await;
                if let Ok(again) = location::hold(&adb, &serial, position).await {
                    break again;
                }
            };
        }
    }
    loop {
        sleep(Duration::from_secs(2)).await;
        if id.starts_with(AVD) {
            let Ok(port) = hub.console_port(&id) else { continue };
            if let Ok(mut console) = Console::open(port).await {
                console.set_location(position.latitude, position.longitude).await.ok();
            }
        } else {
            location::send(&adb, &serial, position).await.ok();
        }
    }
}

/// Takes a picture of the device's screen, as a PNG file.
pub async fn screenshot(adb: &Adb, serial: &str) -> Result<Vec<u8>> {
    let out = adb.shell(serial, "screencap -p").await?;
    if !out.stdout.starts_with(b"\x89PNG") {
        return Err(Error::new("The device did not allow a screenshot of this app"));
    }
    Ok(out.stdout)
}

/// "com.example.shopping_list" becomes "Shopping list", until the real name
/// of the app is known.
fn name_from_package(package: &str) -> String {
    let parts: Vec<&str> = package.split('.').collect();
    let plain = |p: &&&str| !["android", "app", "debug", "dev", "release", "mobile"].contains(*p);
    let last = parts.iter().skip(1).rev().find(plain).or(parts.last()).copied().unwrap_or(package);
    let words = last.replace(['_', '-'], " ");
    let mut letters = words.chars();
    letters.next().map(|c| c.to_uppercase().collect::<String>() + letters.as_str()).unwrap_or_default()
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

/// A time for file names, such as 2027-01-02-195204, in world time.
fn clock_text(time: SystemTime) -> String {
    let seconds = time.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Days to a date, after Howard Hinnant's well-known method.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let day_of_era = z.rem_euclid(146_097);
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 { shifted + 3 } else { shifted - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year}-{month:02}-{day:02}-{:02}{:02}{:02}", rest / 3600, rest / 60 % 60, rest % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guesses_a_name_from_the_package() {
        assert_eq!(name_from_package("com.example.shopping_list"), "Shopping list");
        assert_eq!(name_from_package("com.whatsapp"), "Whatsapp");
        assert_eq!(name_from_package("in.company.orders.debug"), "Orders");
        assert_eq!(name_from_package("single"), "Single");
    }

    #[test]
    fn writes_times_for_file_names() {
        let at = |s| clock_text(UNIX_EPOCH + Duration::from_secs(s));
        assert_eq!(at(0), "1970-01-01-000000");
        assert_eq!(at(951_827_696), "2000-02-29-123456");
        assert_eq!(at(1_798_832_000), "2027-01-01-193320");
    }

    #[test]
    fn a_phone_has_one_identity_by_usb_and_wifi() {
        let info = Info { hardware_id: "R58M".into(), ..Info::default() };
        assert_eq!(device_id(&info, "R58M"), device_id(&info, "192.168.1.5:4242"));
        let emulator = Info { hardware_id: "EMULATOR".into(), avd: Some("Test".into()), ..Info::default() };
        assert_eq!(device_id(&emulator, "emulator-5554"), "avd:Test");
    }
}
