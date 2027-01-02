//! Runs DroidDock's whole device side against a pretend phone. These tests
//! stand in for a real one: they show that DroidDock asks the right things
//! and understands the answers, not how a certain phone behaves.

use std::time::Duration;

use droiddock_core::adb::Adb;
use droiddock_core::avd::{AvdHome, NewAvd};
use droiddock_core::control::{Control, Point, Touch};
use droiddock_core::hub::{Device, Event, Hub, NoticeKind, Notification, PairingState, Places, Status};
use droiddock_core::logs::{Level, LogLine};
use droiddock_core::mirror::{Codec, Options, Packet};
use droiddock_core::sdk::Sdk;
use droiddock_fake_device::{FakeAdb, FakeDevice};
use tokio::sync::broadcast::Receiver;
use tokio::time::{sleep, timeout};

const PHONE: &str = "R58M123";
const SERIAL: &str = "R58M123";

struct World {
    adb: FakeAdb,
    hub: Hub,
    events: Receiver<Event>,
    dir: tempfile::TempDir,
}

impl World {
    async fn new() -> Self {
        let adb = FakeAdb::start().await;
        let dir = tempfile::tempdir().unwrap();
        Self::open(adb, dir)
    }

    fn open(adb: FakeAdb, dir: tempfile::TempDir) -> Self {
        let at = |name: &str| dir.path().join(name);
        let places =
            Places { config: at("config"), pictures: at("pictures"), videos: at("videos"), avds: AvdHome(at("avd")) };
        let hub = Hub::with(places, Sdk { root: at("sdk") }, Adb::at(adb.address()));
        let events = hub.events();
        let run = hub.clone();
        tokio::spawn(async move { run.run().await });
        World { adb, hub, events, dir }
    }

    async fn with_phone() -> Self {
        let world = Self::new().await;
        world.adb.plug_in(FakeDevice::phone(SERIAL, PHONE));
        world.device(PHONE, |d| d.status == Status::Usb && d.ready).await;
        world
    }

    /// Waits until a device looks a certain way.
    async fn device(&self, id: &str, wanted: impl Fn(&Device) -> bool) -> Device {
        let find = async {
            loop {
                if let Some(d) = self.hub.state().devices.into_iter().find(|d| d.id == id).filter(|d| wanted(d)) {
                    return d;
                }
                sleep(Duration::from_millis(10)).await;
            }
        };
        timeout(Duration::from_secs(15), find).await.unwrap_or_else(|_| panic!("{:#?}", self.hub.state().devices))
    }

    async fn event<T>(&mut self, pick: impl Fn(Event) -> Option<T>) -> T {
        let find = async {
            loop {
                if let Some(found) = pick(self.events.recv().await.expect("the hub runs")) {
                    return found;
                }
            }
        };
        timeout(Duration::from_secs(15), find).await.expect("the event comes in time")
    }

    async fn notification(&mut self, kind: NoticeKind) -> Notification {
        self.event(|e| match e {
            Event::Notification(n) if n.kind == kind => Some(n),
            _ => None,
        })
        .await
    }

    async fn logs_until(&mut self, text: &str) -> Vec<LogLine> {
        let mut shown: Vec<LogLine> = vec![];
        let find = async {
            loop {
                if let Event::Logs { lines, restart, .. } = self.events.recv().await.expect("the hub runs") {
                    if restart {
                        shown.clear();
                    }
                    shown.extend(lines);
                    if shown.iter().any(|l| l.text.contains(text)) {
                        return;
                    }
                }
            }
        };
        timeout(Duration::from_secs(10), find).await.unwrap_or_else(|_| panic!("no {text:?} in the logs"));
        shown
    }
}

fn log(second: u32, pid: u32, level: &str, tag: &str, text: &str) -> String {
    format!("01-02 00:54:{second:02}.100  {pid}  {pid} {level} {tag}: {text}")
}

// ---- connecting ----

#[tokio::test]
async fn a_phone_on_the_cable_shows_up_and_stays_in_the_list() {
    let mut world = World::with_phone().await;
    let phone = world.device(PHONE, |_| true).await;
    assert_eq!((phone.name.as_str(), phone.android.as_str()), ("Office phone", "14"));
    let hello = world.notification(NoticeKind::Phone).await;
    assert_eq!((hello.title.as_str(), hello.text.as_str()), ("Office phone is connected", "By USB, Android 14"));

    world.adb.unplug(SERIAL);
    world.device(PHONE, |d| d.status == Status::NotConnected && !d.ready).await;
    let bye = world.notification(NoticeKind::Phone).await;
    assert_eq!(bye.title, "Office phone disconnected");

    world.adb.plug_in(FakeDevice::phone(SERIAL, PHONE));
    let back = world.notification(NoticeKind::Phone).await;
    assert_eq!(back.title, "Office phone is back");
}

#[tokio::test]
async fn a_phone_must_allow_the_computer_first() {
    let world = World::new().await;
    world.adb.plug_in(FakeDevice { state: "unauthorized".into(), ..FakeDevice::phone(SERIAL, PHONE) });
    world.device(SERIAL, |d| d.status == Status::NeedsPermission && !d.ready).await;
    world.adb.update(SERIAL, |d| d.state = "device".into());
    world.device(PHONE, |d| d.status == Status::Usb).await;
    assert_eq!(world.hub.state().devices.len(), 1);
}

#[tokio::test]
async fn a_phone_older_than_android_11_is_left_out() {
    let world = World::new().await;
    world.adb.plug_in(FakeDevice { api: 29, android: "10".into(), ..FakeDevice::phone(SERIAL, PHONE) });
    world.device(PHONE, |d| d.status == Status::TooOld && !d.ready).await;
    assert!(world.hub.mirror(PHONE, &Options::live(800, 30, Codec::H264)).await.is_err());
}

#[tokio::test]
async fn one_phone_by_usb_and_wifi_is_one_line() {
    let world = World::with_phone().await;
    world.adb.plug_in(FakeDevice::phone("192.168.1.5:4242", PHONE));
    sleep(Duration::from_millis(300)).await;
    let state = world.hub.state();
    assert_eq!(state.devices.len(), 1);
    assert_eq!(state.devices[0].status, Status::Usb, "USB comes first");
    world.adb.unplug(SERIAL);
    world.device(PHONE, |d| d.status == Status::Wifi && d.ready).await;
}

#[tokio::test]
async fn a_cable_on_a_wifi_phone_repeats_no_log_line_and_no_crash() {
    let mut world = World::new().await;
    world.adb.plug_in(FakeDevice::phone("192.168.1.5:4242", PHONE));
    world.device(PHONE, |d| d.ready).await;
    world.hub.show(Some(PHONE.into()));
    world.hub.show_all_logs(PHONE, true);
    sleep(Duration::from_millis(600)).await;
    world.adb.log("192.168.1.5:4242", &log(50, 4321, "I", "Test", "before the cable"));
    sleep(Duration::from_millis(600)).await;
    // The same log is read by both connections.
    world.adb.plug_in(FakeDevice { clock: "01-02 00:54:52".into(), ..FakeDevice::phone(SERIAL, PHONE) });
    world.adb.log(SERIAL, &log(50, 4321, "I", "Test", "before the cable"));
    world.device(PHONE, |d| d.status == Status::Usb).await;
    sleep(Duration::from_millis(1200)).await;
    for serial in ["192.168.1.5:4242", SERIAL] {
        world.adb.log(serial, &log(55, 4321, "E", "AndroidRuntime", "FATAL EXCEPTION: main"));
        world.adb.log(serial, &log(55, 4321, "E", "AndroidRuntime", "a.B: once"));
    }
    world.notification(NoticeKind::Crash).await;
    sleep(Duration::from_millis(1200)).await;
    let crashes = world.hub.state().notifications.iter().filter(|n| n.kind == NoticeKind::Crash).count();
    assert_eq!(crashes, 1);
    let mut events = world.hub.events();
    world.hub.show_all_logs(PHONE, false);
    world.hub.show_all_logs(PHONE, true);
    let all = async {
        loop {
            if let Ok(Event::Logs { lines, restart: true, .. }) = events.recv().await {
                return lines;
            }
        }
    };
    let lines = tokio::time::timeout(Duration::from_secs(3), all).await.unwrap();
    for text in ["before the cable", "a.B: once"] {
        assert_eq!(lines.iter().filter(|l| l.text == text).count(), 1, "{text}");
    }
}

#[tokio::test]
async fn phones_can_be_renamed_and_removed() {
    let world = World::with_phone().await;
    world.hub.rename_phone(PHONE, " Test phone ").unwrap();
    world.device(PHONE, |d| d.name == "Test phone").await;
    assert!(world.hub.rename_phone(PHONE, "  ").is_err());
    world.adb.unplug(SERIAL);
    world.device(PHONE, |d| d.status == Status::NotConnected).await;

    // The name is still there after closing and opening the app.
    let World { adb, dir, .. } = world;
    let again = World::open(adb, dir);
    again.device(PHONE, |d| d.name == "Test phone").await;
    again.hub.remove_phone(PHONE).await.unwrap();
    assert!(again.hub.state().devices.is_empty());
}

// ---- pairing ----

fn read_code(content: &str) -> (String, String) {
    let part = |key: &str| content.split(key).nth(1).unwrap().split(';').next().unwrap().to_string();
    (part(";S:"), part(";P:"))
}

const LASTING: &str = "adb-R58M123-vWgJpq";

#[tokio::test]
async fn pairs_by_qr_code_and_reconnects_by_itself() {
    let mut world = World::new().await;
    world.hub.start_pairing().unwrap();
    let content = world
        .event(|e| match e {
            Event::Pairing(PairingState::Waiting { content, svg }) => svg.contains("<svg").then_some(content),
            _ => None,
        })
        .await;
    let (name, password) = read_code(&content);
    // Somebody else's phone is pairing at the same time. It is left alone.
    world.adb.announce_pairing("studio-other", "secret", "adb-OTHER", "192.168.1.9:3000");
    world.adb.announce_pairing(&name, &password, LASTING, "192.168.1.5:37219");
    world.adb.announce_connect(LASTING, "192.168.1.5:40001", FakeDevice::phone("", PHONE));
    let device = world
        .event(|e| match e {
            Event::Pairing(PairingState::Done { device }) => Some(device),
            Event::Pairing(PairingState::Failed { reason }) => panic!("{reason}"),
            _ => None,
        })
        .await;
    assert_eq!(device, PHONE);
    world.device(PHONE, |d| d.status == Status::Wifi).await;

    // The phone leaves, and comes back with another port.
    world.adb.leave_wifi("192.168.1.5:40001");
    world.device(PHONE, |d| d.status == Status::NotConnected).await;
    world.adb.announce_connect(LASTING, "192.168.1.5:40777", FakeDevice::phone("", PHONE));
    world.device(PHONE, |d| d.status == Status::Wifi).await;
}

#[tokio::test]
async fn a_wrong_or_used_code_does_not_pair() {
    let mut world = World::new().await;
    world.hub.start_pairing().unwrap();
    let content = world
        .event(|e| match e {
            Event::Pairing(PairingState::Waiting { content, .. }) => Some(content),
            _ => None,
        })
        .await;
    world.adb.announce_pairing(&read_code(&content).0, "another password", LASTING, "192.168.1.5:37219");
    let reason = world
        .event(|e| match e {
            Event::Pairing(PairingState::Failed { reason }) => Some(reason),
            _ => None,
        })
        .await;
    assert!(reason.contains("Make a new code"), "{reason}");
}

#[tokio::test]
async fn connecting_by_hand_says_what_is_wrong() {
    let world = World::with_phone().await;
    world.adb.unplug(SERIAL);
    world.device(PHONE, |d| d.status == Status::NotConnected).await;
    let error = world.hub.connect_phone(PHONE).await.unwrap_err().to_string();
    assert!(error.contains("Plug Office phone in by USB, or pair it"), "{error}");
}

// ---- the live screen ----

#[tokio::test]
async fn shows_the_screen_and_passes_on_clicks_and_keys() {
    let world = World::with_phone().await;
    let mut screen = world.hub.mirror(PHONE, &Options::live(800, 30, Codec::H264)).await.unwrap();
    assert_eq!(screen.next().await.unwrap(), Packet::Size { width: 1080, height: 2400 });
    assert!(matches!(screen.next().await.unwrap(), Packet::Config(_)));
    assert!(matches!(screen.next().await.unwrap(), Packet::Frame { key: true, .. }));
    assert!(matches!(screen.next().await.unwrap(), Packet::Frame { key: false, .. }));

    let at = Point { x: 10, y: 20, width: 1080, height: 2400 };
    let messages = [
        Control::Touch { touch: Touch::Down, at },
        Control::Touch { touch: Touch::Up, at },
        Control::Text { text: "hi".into() },
    ];
    for message in &messages {
        screen.control().unwrap().send(message).unwrap();
    }
    let expected: Vec<u8> = messages.iter().flat_map(Control::to_bytes).collect();
    for _ in 0..100 {
        if world.adb.controls().len() >= expected.len() {
            break;
        }
        sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(world.adb.controls(), expected);

    // Nothing is left on the phone.
    let (path, size) = world.adb.pushed()[0].clone();
    assert!(size > 100_000);
    assert!(world.adb.commands().contains(&format!("rm -f {}", path.split(',').next().unwrap())));

    // Closing the tab stops the video at once.
    assert_eq!(world.adb.streams(), 1);
    drop(screen);
    for _ in 0..100 {
        if world.adb.streams() == 0 {
            return;
        }
        sleep(Duration::from_millis(10)).await;
    }
    panic!("the phone is still sending its screen");
}

#[tokio::test]
async fn says_why_the_screen_cannot_be_shown() {
    let world = World::with_phone().await;
    world.adb.refuse_codec("h264");
    let error = world.hub.mirror(PHONE, &Options::live(800, 30, Codec::H264)).await.err().unwrap().to_string();
    assert!(error.contains("could not show its screen") && error.contains("encoder"), "{error}");
}

#[tokio::test]
async fn takes_a_screenshot_and_keeps_it_on_this_computer() {
    let mut world = World::with_phone().await;
    let file = world.hub.screenshot(PHONE).await.unwrap();
    assert!(file.starts_with(world.dir.path().join("pictures")));
    assert!(file.file_name().unwrap().to_str().unwrap().starts_with("Office-phone-"));
    assert!(std::fs::read(&file).unwrap().starts_with(b"\x89PNG"));
    let second = world.hub.screenshot(PHONE).await.unwrap();
    assert_ne!(file, second, "never writes over an earlier one");
    assert_eq!(world.notification(NoticeKind::Screenshot).await.file, Some(file));
}

#[tokio::test]
async fn records_the_screen_to_a_video() {
    let mut world = World::with_phone().await;
    world.hub.start_recording(PHONE).await.unwrap();
    world.device(PHONE, |d| d.recording).await;
    sleep(Duration::from_millis(500)).await;
    world.hub.stop_recording(PHONE);
    let file = world.notification(NoticeKind::Recording).await.file.unwrap();
    world.device(PHONE, |d| !d.recording).await;
    let data = std::fs::read(file).unwrap();
    assert_eq!(&data[4..8], b"ftyp");
    assert!(data.windows(4).any(|w| w == b"moov"), "the file is complete");
}

#[tokio::test]
async fn a_recording_is_kept_when_the_phone_leaves() {
    let mut world = World::with_phone().await;
    world.hub.start_recording(PHONE).await.unwrap();
    sleep(Duration::from_millis(400)).await;
    world.adb.unplug(SERIAL);
    let file = world.notification(NoticeKind::Recording).await.file.unwrap();
    assert!(std::fs::metadata(file).unwrap().len() > 100);
}

// ---- stats, logs and crashes ----

#[tokio::test]
async fn measures_the_open_app() {
    let mut world = World::with_phone().await;
    world.hub.show(Some(PHONE.into()));
    let stats = world
        .event(|e| match e {
            Event::Stats { stats, .. } => stats.cpu.map(|_| stats),
            _ => None,
        })
        .await;
    assert_eq!((stats.memory_mb, stats.cpu), (Some(142.0), Some(11.0)));
    let app = world.device(PHONE, |d| d.app.is_some()).await.app.unwrap();
    assert!(app.name.starts_with("Shopping") && app.running && !app.pinned);
    // Its real name is learnt a moment later.
    world.device(PHONE, |d| d.app.as_ref().is_some_and(|a| a.name == "Shopping list")).await;
}

#[tokio::test]
async fn follows_the_open_app_unless_one_is_pinned() {
    let world = World::with_phone().await;
    world.hub.show(Some(PHONE.into()));
    let is = |name: &'static str| move |d: &Device| d.app.as_ref().is_some_and(|a| a.package == name);
    world.device(PHONE, is("com.example.shopping")).await;
    world.adb.update(SERIAL, |d| (d.package, d.pid) = ("com.example.notes".into(), 5000));
    world.device(PHONE, is("com.example.notes")).await;
    world.hub.pin_app(PHONE, true).unwrap();
    world.adb.update(SERIAL, |d| (d.package, d.pid) = ("com.example.shopping".into(), 4321));
    world.device(PHONE, |d| d.app.as_ref().is_some_and(|a| a.pinned && !a.running)).await;
    world.device(PHONE, is("com.example.notes")).await;
    world.hub.pin_app(PHONE, false).unwrap();
    world.device(PHONE, is("com.example.shopping")).await;
}

#[tokio::test]
async fn shows_only_the_apps_logs_until_asked_for_all() {
    let mut world = World::with_phone().await;
    world.adb.log(SERIAL, &log(1, 4321, "I", "flutter", "before the tab was opened"));
    world.adb.log(SERIAL, &log(1, 77, "W", "Wifi", "something else"));
    world.hub.show(Some(PHONE.into()));
    let shown = world.logs_until("before the tab").await;
    assert_eq!(shown.len(), 1, "{shown:?}");
    world.adb.log(SERIAL, &log(2, 4321, "E", "Net", "Sync failed"));
    let shown = world.logs_until("Sync failed").await;
    assert_eq!((shown[0].level, shown[0].time.as_str()), (Level::Error, "00:54:02"));
    world.hub.show_all_logs(PHONE, true);
    let shown = world.logs_until("something else").await;
    assert_eq!(shown.len(), 3);
}

#[tokio::test]
async fn a_crash_gives_a_notification_within_two_seconds() {
    let mut world = World::with_phone().await;
    sleep(Duration::from_millis(500)).await;
    let start = std::time::Instant::now();
    for text in [
        "FATAL EXCEPTION: main",
        "Process: com.example.shopping, PID: 4321",
        "java.lang.NumberFormatException: Invalid number",
        "\tat com.example.shopping.AddItem.save(AddItem.kt:71)",
    ] {
        world.adb.log(SERIAL, &log(10, 4321, "E", "AndroidRuntime", text));
    }
    let crash = world.notification(NoticeKind::Crash).await;
    assert!(start.elapsed() < Duration::from_secs(2), "took {:?}", start.elapsed());
    assert_eq!(crash.title, "Shopping stopped");
    assert_eq!(crash.text, "java.lang.NumberFormatException: Invalid number");
    assert!(crash.details.unwrap().contains("AddItem.kt:71"));
    assert_eq!(world.hub.state().notifications[0].title, "Shopping stopped", "it is in the list too");
}

#[tokio::test]
async fn a_flutter_error_names_its_app() {
    let mut world = World::with_phone().await;
    sleep(Duration::from_millis(500)).await;
    let text =
        "[ERROR:flutter/runtime/dart_vm_initializer.cc(40)] Unhandled Exception: FormatException: Invalid number";
    world.adb.log(SERIAL, &log(10, 4321, "E", "flutter", text));
    world.adb.log(SERIAL, &log(10, 4321, "E", "flutter", "#0      parseQuantity (add_item.dart:48)"));
    let crash = world.notification(NoticeKind::Crash).await;
    assert_eq!(
        (crash.title.as_str(), crash.text.as_str()),
        ("Shopping had an error", "FormatException: Invalid number")
    );
}

#[tokio::test]
async fn old_crashes_are_not_reported_again() {
    let mut world = World::new().await;
    world.adb.plug_in(FakeDevice { clock: "01-02 00:54:30".into(), ..FakeDevice::phone(SERIAL, PHONE) });
    world.adb.log(SERIAL, &log(10, 4321, "E", "AndroidRuntime", "FATAL EXCEPTION: main"));
    world.adb.log(SERIAL, &log(10, 4321, "E", "AndroidRuntime", "old.Crash: before DroidDock was opened"));
    world.device(PHONE, |d| d.ready).await;
    sleep(Duration::from_millis(800)).await;
    world.adb.log(SERIAL, &log(40, 4321, "E", "AndroidRuntime", "FATAL EXCEPTION: main"));
    world.adb.log(SERIAL, &log(40, 4321, "E", "AndroidRuntime", "new.Crash: after"));
    assert_eq!(world.notification(NoticeKind::Crash).await.text, "new.Crash: after");
}

#[tokio::test]
async fn a_problem_with_one_device_leaves_the_others_alone() {
    let mut world = World::with_phone().await;
    world.adb.plug_in(FakeDevice::phone("OTHER", "OTHER"));
    world.device("OTHER", |d| d.ready).await;
    sleep(Duration::from_millis(500)).await;
    world.adb.unplug("OTHER");
    world.device("OTHER", |d| !d.ready).await;
    world.adb.log(SERIAL, &log(50, 4321, "E", "AndroidRuntime", "FATAL EXCEPTION: main"));
    world.adb.log(SERIAL, &log(50, 4321, "E", "AndroidRuntime", "a.B: still watched"));
    assert_eq!(world.notification(NoticeKind::Crash).await.device.as_deref(), Some(PHONE));
    assert!(world.device(PHONE, |_| true).await.ready);
}

// ---- location ----

#[tokio::test]
async fn sets_the_location_of_a_phone_and_gives_it_back() {
    let world = World::with_phone().await;
    world.hub.set_location(PHONE, "19.0760, 72.8777", "Mumbai").await.unwrap();
    let phone = world.device(PHONE, |d| d.location.is_some()).await;
    assert_eq!(phone.location.as_deref(), Some("19.0760, 72.8777"));
    let asked = |text: &str| world.adb.commands().iter().filter(|c| c.contains(text)).count();
    assert!(asked("set-test-provider-location gps --location 19.076000,72.877700") > 0);
    let before = asked("set-test-provider-location");
    sleep(Duration::from_millis(2300)).await;
    assert!(asked("set-test-provider-location") > before, "apps keep hearing about it");
    assert_eq!(world.hub.state().settings.recent_places[0].name, "Mumbai");

    world.hub.use_real_location(PHONE).await.unwrap();
    assert!(asked("remove-test-provider gps") > 0);
    world.device(PHONE, |d| d.location.is_none()).await;
}

#[tokio::test]
async fn a_phone_unplugged_with_a_set_location_gets_the_real_one_back() {
    let world = World::with_phone().await;
    world.hub.set_location(PHONE, "19.0760, 72.8777", "Mumbai").await.unwrap();
    world.device(PHONE, |d| d.location.is_some()).await;
    world.adb.unplug(SERIAL);
    world.device(PHONE, |d| !d.ready && d.location.is_none()).await;
    let given_back = || world.adb.commands().iter().filter(|c| c.contains("remove-test-provider gps")).count();
    assert_eq!(given_back(), 0);
    world.adb.plug_in(FakeDevice::phone(SERIAL, PHONE));
    world.device(PHONE, |d| d.ready).await;
    sleep(Duration::from_millis(500)).await;
    assert_eq!(given_back(), 1);

    // Closing DroidDock gives it back too.
    world.hub.set_location(PHONE, "19.0760, 72.8777", "Mumbai").await.unwrap();
    world.hub.close().await;
    assert_eq!(given_back(), 2);
}

#[tokio::test]
async fn sets_the_location_of_an_android_11_phone_too() {
    let world = World::new().await;
    world.adb.plug_in(FakeDevice { api: 30, android: "11".into(), ..FakeDevice::phone(SERIAL, PHONE) });
    world.device(PHONE, |d| d.ready).await;
    let asked = |text: &str| world.adb.commands().iter().filter(|c| c.contains(text)).count();
    world.hub.set_location(PHONE, "19.0760, 72.8777", "Mumbai").await.unwrap();
    world.device(PHONE, |d| d.location.is_some()).await;
    assert_eq!(asked("dev.droiddock.SetLocation 19.076000 72.877700"), 1);
    assert_eq!(asked("rm -f /data/local/tmp/droiddock-location.jar"), 1, "nothing is left behind");
    assert_eq!(asked("the location program ended"), 0);

    // Another place: the first program ends before the next one starts.
    world.hub.set_location(PHONE, "18.5204, 73.8567", "Pune").await.unwrap();
    assert_eq!(asked("the location program ended"), 1);
    assert_eq!(asked("dev.droiddock.SetLocation 18.520400 73.856700"), 1);

    world.hub.use_real_location(PHONE).await.unwrap();
    sleep(Duration::from_millis(400)).await;
    assert_eq!(asked("the location program ended"), 2);
    assert_eq!(asked("dev.droiddock.SetLocation clear"), 1);
    world.device(PHONE, |d| d.location.is_none()).await;
}

// ---- emulators ----

fn new_avd(name: &str, image: &str) -> NewAvd {
    NewAvd {
        name: name.into(),
        model: "medium_phone".into(),
        image: image.into(),
        ram_gb: 2,
        storage_gb: 6,
        quick_start: false,
    }
}

const IMAGE: &str = "system-images;android-36;google_apis;x86_64";

#[tokio::test]
async fn an_emulator_goes_from_off_to_starting_to_running() {
    let mut world = World::new().await;
    assert!(world.hub.create_emulator(&new_avd("Medium phone 16", IMAGE)).is_err(), "its Android is not here yet");
    let image = world.dir.path().join("sdk/system-images/android-36/google_apis/x86_64");
    std::fs::create_dir_all(&image).unwrap();
    std::fs::write(image.join("source.properties"), "").unwrap();
    let id = world.hub.create_emulator(&new_avd("Medium phone 16", IMAGE)).unwrap();
    let off = world.device(&id, |_| true).await;
    assert_eq!((off.status, off.android.as_str(), off.model.as_str()), (Status::Off, "16", "Medium phone"));

    world.adb.plug_in(FakeDevice { booted: false, api: 36, ..FakeDevice::emulator(5554, "Medium_phone_16") });
    world.device(&id, |d| d.status == Status::Starting && !d.ready).await;
    assert!(world.hub.delete_emulator(&id).await.is_err(), "never deletes one that is still on");
    assert_eq!(world.hub.state().devices.len(), 1);
    world.adb.update("emulator-5554", |d| d.booted = true);
    world.device(&id, |d| d.status == Status::Running && d.ready).await;
    assert_eq!(world.notification(NoticeKind::Emulator).await.title, "Medium phone 16 is running");

    world.adb.unplug("emulator-5554");
    world.device(&id, |d| d.status == Status::Off).await;
    world.hub.set_quick_start(&id, true).unwrap();
    assert!(world.device(&id, |_| true).await.quick_start);
    world.hub.wipe_emulator(&id).await.unwrap();
    world.hub.delete_emulator(&id).await.unwrap();
    assert!(world.hub.state().devices.is_empty());
}

#[tokio::test]
async fn tells_which_android_tools_are_here_without_touching_them() {
    let world = World::new().await;
    let sdk = world.dir.path().join("sdk");
    let put = |place: &str, file: &str| {
        std::fs::create_dir_all(sdk.join(place)).unwrap();
        std::fs::write(sdk.join(place).join(file), "Pkg.Revision=36.0.0\n").unwrap();
    };
    let here = |tools: &droiddock_core::tools::Tools| -> Vec<(String, bool)> {
        tools.parts.iter().skip(1).map(|p| (p.name.clone(), p.installed)).collect()
    };
    let missing = world.hub.tools(false).await;
    assert_eq!(missing.folder, sdk);
    assert_eq!(
        here(&missing),
        [("Android Emulator".to_string(), false), ("Android version for an emulator".to_string(), false)]
    );

    let ending = std::env::consts::EXE_SUFFIX;
    put("platform-tools", "source.properties");
    put("platform-tools", &format!("adb{ending}"));
    put("emulator", "source.properties");
    put("emulator", &format!("emulator{ending}"));
    let kept =
        format!("system-images;android-36;google_apis_playstore;{}", droiddock_core::repository::Host::this().abi());
    put(&kept.replace(';', "/"), "source.properties");
    let all = world.hub.tools(false).await;
    assert!(all.found);
    assert_eq!((all.parts[0].name.as_str(), all.parts[0].version.as_deref()), ("Platform tools", Some("36.0.0")));
    assert_eq!(
        here(&all),
        [("Android Emulator".to_string(), true), ("Android 16, with Google Play".to_string(), true)]
    );
    // All of it is here, so an emulator needs no download and no internet.
    let offer = world.hub.offer(true, Some(&kept)).await.unwrap();
    assert!(offer.packages.is_empty() && offer.parts.iter().all(|p| p.installed), "{offer:?}");

    assert!(!world.hub.state().settings.tools_seen);
    world.hub.tools_seen().unwrap();
    assert!(world.hub.state().settings.tools_seen);
}

#[cfg(unix)]
#[tokio::test]
async fn says_why_an_emulator_did_not_start() {
    use std::os::unix::fs::PermissionsExt;
    let mut world = World::new().await;
    let sdk = world.dir.path().join("sdk");
    let image = sdk.join("system-images/android-36/google_apis/x86_64");
    std::fs::create_dir_all(&image).unwrap();
    std::fs::write(image.join("source.properties"), "").unwrap();
    let id = world.hub.create_emulator(&new_avd("Test", IMAGE)).unwrap();
    let error = world.hub.start_emulator(&id).unwrap_err().to_string();
    assert!(error.contains("not installed"), "{error}");

    std::fs::create_dir_all(sdk.join("emulator")).unwrap();
    let program = sdk.join("emulator/emulator");
    std::fs::write(&program, "#!/bin/sh\necho 'FATAL: /dev/kvm is not found' >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    world.hub.start_emulator(&id).unwrap();
    let problem = world.notification(NoticeKind::Problem).await;
    assert_eq!(problem.title, "Test did not start");
    assert!(problem.text.contains("physical phone"), "{}", problem.text);
    world.device(&id, |d| d.status == Status::Off).await;
}

#[cfg(unix)]
#[tokio::test]
async fn an_emulator_that_is_only_starting_can_be_stopped() {
    use std::os::unix::fs::PermissionsExt;
    let world = World::new().await;
    let sdk = world.dir.path().join("sdk");
    let image = sdk.join("system-images/android-36/google_apis/x86_64");
    std::fs::create_dir_all(&image).unwrap();
    std::fs::write(image.join("source.properties"), "").unwrap();
    std::fs::create_dir_all(sdk.join("emulator")).unwrap();
    let (program, note) = (sdk.join("emulator/emulator"), world.dir.path().join("pid"));
    std::fs::write(&program, format!("#!/bin/sh\necho $$ > '{}'\nexec sleep 60\n", note.display())).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let id = world.hub.create_emulator(&new_avd("Test", IMAGE)).unwrap();
    let is_alive = || {
        let pid = std::fs::read_to_string(&note).unwrap_or_default();
        std::process::Command::new("kill").args(["-0", pid.trim()]).status().is_ok_and(|s| s.success())
    };

    // By hand, while adb knows nothing of it yet.
    world.hub.start_emulator(&id).unwrap();
    world.device(&id, |d| d.status == Status::Starting).await;
    sleep(Duration::from_millis(300)).await;
    assert!(is_alive());
    world.hub.stop_emulator(&id).await.unwrap();
    world.device(&id, |d| d.status == Status::Off).await;
    assert!(!is_alive());
    assert!(world.hub.state().notifications.is_empty(), "this is no failure");

    // By closing DroidDock.
    world.hub.start_emulator(&id).unwrap();
    sleep(Duration::from_millis(300)).await;
    assert!(is_alive());
    world.hub.close().await;
    assert!(!is_alive());
}

#[tokio::test]
async fn says_so_when_linux_does_not_allow_the_phone_by_usb() {
    let world = World::new().await;
    let state = "no permissions (missing udev rules? user is in the plugdev group); see [http://developer.android.com/tools/device.html]";
    world.adb.plug_in(FakeDevice { state: state.into(), ..FakeDevice::phone(SERIAL, PHONE) });
    let phone = world.device(SERIAL, |_| true).await;
    assert_eq!((phone.status, phone.ready), (Status::Blocked, false));
    // Once it is allowed, adb starts again and the phone is a usual one.
    world.adb.update(SERIAL, |d| d.state = "device".into());
    assert_eq!(world.device(PHONE, |d| d.ready).await.status, Status::Usb);
    assert!(!world.hub.state().devices.iter().any(|d| d.status == Status::Blocked));
}

#[tokio::test]
async fn turns_the_screen_and_lets_it_turn_by_itself_again() {
    let world = World::with_phone().await;
    let asked = |text: &str| world.adb.commands().iter().filter(|c| c.contains(text)).count();
    world.hub.rotate(PHONE).await.unwrap();
    assert_eq!(asked("accelerometer_rotation 0; settings put system user_rotation 1"), 1);
    world.adb.update(SERIAL, |d| d.on_its_side = true);
    world.hub.rotate(PHONE).await.unwrap();
    assert_eq!(asked("user_rotation 0; settings put system accelerometer_rotation 1"), 1);

    // Closing DroidDock does the same.
    world.adb.update(SERIAL, |d| d.on_its_side = false);
    world.hub.rotate(PHONE).await.unwrap();
    world.hub.close().await;
    assert_eq!(asked("user_rotation 0; settings put system accelerometer_rotation 1"), 2);
}
