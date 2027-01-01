//! Uses Google's real servers and a real Android emulator, from the download
//! to shutting down. It needs Linux with KVM, a few GB of disk and some
//! minutes, so it runs only when asked:
//!
//!   DROIDDOCK_REAL_EMULATOR=36 cargo test -p droiddock-core --test real_emulator -- --nocapture
//!
//! The number is the Android API level to test with.

use std::time::{Duration, Instant};

use droiddock_core::avd::NewAvd;
use droiddock_core::control::{Control, Point, Touch};
use droiddock_core::hub::{Event, Hub, NoticeKind, Notification, Places, Status};
use droiddock_core::mirror::{Codec, Options, Packet};
use tokio::time::{sleep, timeout};

fn step(text: &str) {
    println!("== {text}");
}

struct World {
    hub: Hub,
    events: tokio::sync::broadcast::Receiver<Event>,
    id: String,
}

impl World {
    async fn status(&self, wanted: Status, seconds: u64) {
        let start = Instant::now();
        loop {
            let state = self.hub.state();
            let device = state.devices.iter().find(|d| d.id == self.id).expect("it is in the list");
            if device.status == wanted {
                return;
            }
            let problem = state.notifications.iter().find(|n| n.kind == NoticeKind::Problem);
            assert!(problem.is_none(), "{problem:?}");
            assert!(start.elapsed() < Duration::from_secs(seconds), "still {:?}", device.status);
            sleep(Duration::from_millis(200)).await;
        }
    }

    async fn event<T>(&mut self, what: &str, seconds: u64, pick: impl Fn(&Event) -> Option<T>) -> T {
        let find = async {
            loop {
                match self.events.recv().await {
                    Ok(event) => {
                        if let Some(found) = pick(&event) {
                            return found;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                    Err(e) => panic!("{e}"),
                }
            }
        };
        timeout(Duration::from_secs(seconds), find).await.unwrap_or_else(|_| panic!("{what} did not come"))
    }

    async fn shell(&self, command: &str) -> String {
        let serial = self.hub.ready_serial(&self.id).unwrap();
        self.hub.adb().shell(&serial, command).await.unwrap().text()
    }

    /// Waits until the sample app says this in its logs.
    async fn says(&mut self, text: &str) {
        let start = Instant::now();
        self.event(&format!("\"{text}\" in the logs"), 30, |e| match e {
            Event::Logs { lines, .. } => lines.iter().any(|l| l.tag == "Sample" && l.text == text).then_some(()),
            _ => None,
        })
        .await;
        println!("\"{text}\" after {:?}", start.elapsed());
    }

    async fn notification(&mut self, kind: NoticeKind, seconds: u64) -> Notification {
        self.event(&format!("{kind:?}"), seconds, |e| match e {
            Event::Notification(n) if n.kind == kind => Some(n.clone()),
            _ => None,
        })
        .await
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn from_download_to_shutting_down() {
    let Ok(api) = std::env::var("DROIDDOCK_REAL_EMULATOR") else {
        println!("Skipped. Set DROIDDOCK_REAL_EMULATOR to run it.");
        return;
    };
    let hub = Hub::new(Places::usual());
    let events = hub.events();
    let run = hub.clone();
    tokio::spawn(async move { run.run().await });

    step("Google's list");
    let versions = hub.android_versions().await.unwrap();
    for v in &versions {
        println!("{}  {}", v.name, v.image);
    }
    assert!(versions.len() >= 5);
    let version = versions.iter().find(|v| v.image.contains(&format!("android-{api}"))).expect("that version").clone();

    step("The download");
    let offer = hub.offer(true, Some(&version.image)).await.unwrap();
    println!("{:?}, {} MB, {} letters of terms", offer.packages, offer.size / 1_000_000, offer.terms.len());
    if !offer.packages.is_empty() {
        assert!(offer.terms.len() > 1000);
        let start = Instant::now();
        hub.install(offer.packages).await.unwrap();
        println!("installed in {:?}", start.elapsed());
    }
    assert!(hub.offer(true, Some(&version.image)).await.unwrap().packages.is_empty());

    step("A new emulator");
    let id = hub
        .create_emulator(&NewAvd {
            name: format!("Test {api}"),
            model: "small_phone".into(),
            image: version.image,
            ram_gb: 3,
            storage_gb: 6,
            quick_start: false,
        })
        .unwrap();
    let mut world = World { hub: hub.clone(), events, id: id.clone() };
    world.status(Status::Off, 1).await;
    let start = Instant::now();
    hub.start_emulator(&id).unwrap();
    world.status(Status::Running, 600).await;
    println!("started in {:?}", start.elapsed());
    sleep(Duration::from_secs(10)).await;

    for codec in [Codec::H264, Codec::Vp8] {
        step(&format!("The live screen as {codec:?}"));
        let mut screen = hub.mirror(&id, &Options::live(800, 30, codec)).await.unwrap();
        let Packet::Size { width, height } = timeout(Duration::from_secs(20), screen.next()).await.unwrap().unwrap()
        else {
            panic!("the size comes first")
        };
        println!("{width} x {height}");
        assert!(width.max(height) <= 800 && height > width);
        // Swiping from the bottom edge moves the picture.
        let control = screen.control().unwrap().clone();
        let at = |y: u32| Point { x: width / 2, y, width: width as u16, height: height as u16 };
        control.send(&Control::Touch { touch: Touch::Down, at: at(height * 9 / 10) }).unwrap();
        for i in 1..20 {
            control.send(&Control::Touch { touch: Touch::Move, at: at(height * 9 / 10 - height * i / 30) }).unwrap();
            sleep(Duration::from_millis(16)).await;
        }
        control.send(&Control::Touch { touch: Touch::Up, at: at(height / 4) }).unwrap();
        let (mut full, mut changes) = (0, 0);
        let end = Instant::now() + Duration::from_secs(4);
        while let Ok(packet) = timeout(end.saturating_duration_since(Instant::now()), screen.next()).await {
            match packet.unwrap() {
                Packet::Frame { key: true, .. } => full += 1,
                Packet::Frame { .. } => changes += 1,
                _ => {}
            }
        }
        println!("{full} full pictures, {changes} changes");
        assert!(full >= 1 && changes >= 3);
    }
    assert_eq!(world.shell("ls /data/local/tmp | grep -c droiddock").await.trim(), "0", "nothing is left behind");

    step("Turning it");
    let screen = hub.mirror(&id, &Options::live(800, 30, Codec::H264)).await.unwrap();
    let before = world.shell("dumpsys window displays | grep -m1 -o 'cur=[0-9x]*'").await;
    screen.control().unwrap().send(&Control::Rotate).unwrap();
    sleep(Duration::from_secs(3)).await;
    let after = world.shell("dumpsys window displays | grep -m1 -o 'cur=[0-9x]*'").await;
    println!("{} then {}", before.trim(), after.trim());
    screen.control().unwrap().send(&Control::Rotate).unwrap();
    sleep(Duration::from_secs(2)).await;
    drop(screen);

    step("Memory, CPU and logs of the open app");
    world.shell("am start -W -a android.settings.SETTINGS").await;
    hub.show(Some(id.clone()));
    let stats = world
        .event("stats", 60, |e| match e {
            Event::Stats { stats, .. } if stats.cpu.is_some() && stats.memory_mb.is_some() => Some(stats.clone()),
            _ => None,
        })
        .await;
    println!("{stats:?}");
    assert!(stats.memory_mb.unwrap() > 20.0);
    let app = hub.state().devices.into_iter().find(|d| d.id == id).unwrap().app.unwrap();
    println!("{app:?}");
    assert_eq!(app.package, "com.android.settings");
    for _ in 0..60 {
        let app = hub.state().devices.into_iter().find(|d| d.id == id).unwrap().app.unwrap();
        if app.name == "Settings" {
            break;
        }
        sleep(Duration::from_millis(500)).await;
    }
    hub.show_all_logs(&id, true);
    world.shell("log -t DroidDockTest 'a line from the test'").await;
    let line = world
        .event("the log line", 15, |e| match e {
            Event::Logs { lines, .. } => lines.iter().find(|l| l.tag == "DroidDockTest").cloned(),
            _ => None,
        })
        .await;
    assert_eq!(line.text, "a line from the test");

    step("A crash");
    let start = Instant::now();
    world.shell("am crash com.android.settings").await;
    let crash = world.notification(NoticeKind::Crash, 30).await;
    println!("{} ({}) after {:?}\n{}", crash.title, crash.text, start.elapsed(), crash.details.unwrap_or_default());
    assert!(crash.title.contains("Settings") && crash.title.ends_with("stopped"));
    assert!(start.elapsed() < Duration::from_secs(4), "the command itself takes a moment too");

    if let Ok(apk) = std::env::var("DROIDDOCK_SAMPLE_APP") {
        use_sample_app(&mut world, &std::fs::read(apk).unwrap(), api.parse().unwrap()).await;
    }

    step("Screenshot and recording");
    let picture = hub.screenshot(&id).await.unwrap();
    println!("{} bytes", std::fs::metadata(picture).unwrap().len());
    hub.start_recording(&id).await.unwrap();
    world.shell("input keyevent 3; sleep 1; am start -a android.settings.SETTINGS; sleep 2").await;
    hub.stop_recording(&id);
    let video = world.notification(NoticeKind::Recording, 15).await.file.unwrap();
    println!("{}: {} bytes", video.display(), std::fs::metadata(&video).unwrap().len());

    step("What a terminal assistant sees");
    let serial = hub.ready_serial(&id).unwrap();
    let items = droiddock_core::view::read(&hub.adb(), &serial).await.unwrap();
    println!("{} texts, such as {:?}", items.len(), items.first());
    assert!(!items.is_empty());

    step("Shutting down");
    let start = Instant::now();
    hub.close().await;
    println!("off after {:?}", start.elapsed());
    assert!(!hub.has_running_emulator());
    hub.delete_emulator(&id).await.unwrap();
    assert!(!hub.state().devices.iter().any(|d| d.id == id));
}

/// A small app of our own, in `tests/sample-app`, says in its logs what
/// reaches it. Its logs are also the test that the open app's logs are shown.
async fn use_sample_app(world: &mut World, apk: &[u8], api: u32) {
    step("The logs of one app");
    let (hub, id) = (world.hub.clone(), world.id.clone());
    let serial = hub.ready_serial(&id).unwrap();
    hub.show_all_logs(&id, false);
    hub.adb().push(&serial, apk, "/data/local/tmp/sample.apk", 0o644).await.unwrap();
    println!("{}", world.shell("pm install -r /data/local/tmp/sample.apk; rm /data/local/tmp/sample.apk").await.trim());
    world.shell("pm grant dev.droiddock.sample android.permission.ACCESS_FINE_LOCATION; pm grant dev.droiddock.sample android.permission.ACCESS_COARSE_LOCATION; cmd location set-location-enabled true").await;
    world.shell("am start -W -n dev.droiddock.sample/.Main").await;
    world.says("Ready").await;

    step("Location");
    // The way a phone gets its location is tried on the emulator too. On
    // Android 11 it has to come first: the emulator's own way leaves a time
    // far in the future there, and Android then ignores anything older.
    use droiddock_core::location::{clear, hold, prepare, send, Position, COMMAND_API};
    let pune = Position { latitude: 18.5204, longitude: 73.8567 };
    if api < COMMAND_API {
        let held = hold(&hub.adb(), &serial, pune).await.unwrap();
        world.says("Location: 18.5204, 73.8567").await;
        drop(held);
        clear(&hub.adb(), &serial, api).await.unwrap();
        sleep(Duration::from_secs(2)).await;
        assert_eq!(world.shell("ps -A | grep -c app_process").await.trim(), "0", "the program ended");
        assert!(!world.shell("dumpsys location").await.contains("gps provider [mock]"), "the real location is back");
    } else {
        prepare(&hub.adb(), &serial).await.unwrap();
        for _ in 0..3 {
            send(&hub.adb(), &serial, pune).await.unwrap();
            sleep(Duration::from_millis(700)).await;
        }
        world.says("Location: 18.5204, 73.8567").await;
        clear(&hub.adb(), &serial, api).await.unwrap();
    }
    hub.set_location(&id, "19.0760, 72.8777", "Mumbai").await.unwrap();
    world.says("Location: 19.0760, 72.8777").await;
    hub.use_real_location(&id).await.unwrap();

    step("Mouse and keyboard");
    let mut screen = hub.mirror(&id, &Options::live(800, 30, Codec::H264)).await.unwrap();
    let Packet::Size { width, height } = screen.next().await.unwrap() else { panic!("the size comes first") };
    let control = screen.control().unwrap().clone();
    let click = |y: u32| {
        let at = Point { x: width / 2, y: height * y / 100, width: width as u16, height: height as u16 };
        control.send(&Control::Touch { touch: Touch::Down, at }).unwrap();
        control.send(&Control::Touch { touch: Touch::Up, at }).unwrap();
    };
    click(30);
    sleep(Duration::from_secs(2)).await;
    control.send(&Control::Text { text: "Rice, 2 kg".into() }).unwrap();
    world.says("Typed: Rice, 2 kg").await;

    step("Turning it");
    // It may still be on its side from before, so both orders are fine.
    for _ in 0..2 {
        control.send(&Control::Rotate).unwrap();
        let way = world
            .event("the turn", 30, |e| match e {
                Event::Logs { lines, .. } => {
                    lines.iter().find(|l| l.text.starts_with("Turned: ")).map(|l| l.text.clone())
                }
                _ => None,
            })
            .await;
        println!("{way}");
        sleep(Duration::from_secs(1)).await;
    }
    world.shell("input keyevent 111").await; // closes the keyboard on the screen
    sleep(Duration::from_secs(2)).await;

    step("A crash by clicking");
    let start = Instant::now();
    click(75);
    let crash = world.notification(NoticeKind::Crash, 30).await;
    println!("{} after {:?}\n{}", crash.title, start.elapsed(), crash.details.as_deref().unwrap_or_default());
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(crash.title, "DroidDock sample stopped");
    let details = crash.details.unwrap();
    assert!(details.contains("IllegalStateException: The button was pressed") && details.contains("Main.java"));
}
