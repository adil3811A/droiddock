//! The `droiddock` terminal commands, for people and for Claude. They talk to
//! the devices directly and open no network port, so they work only on this
//! computer.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use droiddock_core::adb::{quote, Adb, AdbDevice};
use droiddock_core::avd::{Avd, AvdHome};
use droiddock_core::control::Control;
use droiddock_core::crash::{Crash, Detector, Kind};
use droiddock_core::emulator::{find_console, start_and_leave};
use droiddock_core::error::{Context, Error, Result};
use droiddock_core::hub::{screenshot, Places};
use droiddock_core::info::{self, Info};
use droiddock_core::logs::{self, Level, LogLine};
use droiddock_core::mirror::{Codec, Mirror, Options};
use droiddock_core::sdk::Sdk;
use droiddock_core::store::Store;
use droiddock_core::view;

const HELP: &str = "\
DroidDock in the terminal: use Android emulators and phones.

  droiddock                         Open the window, and show this list
  droiddock devices                 List emulators and phones
  droiddock start <emulator>        Start an emulator and wait until it is on
  droiddock stop <emulator>         Shut an emulator down
  droiddock look                    List the texts and buttons on the screen, and where to tap
  droiddock screenshot [file.png]   Save a picture of the screen
  droiddock tap <x> <y>             Tap the screen
  droiddock swipe <x> <y> <x> <y>   Swipe from one place to another
  droiddock type <text>             Type text where the cursor is
  droiddock key <name>              Press back, home, enter, delete, tab, recents, power or a volume key
  droiddock logs                    Show what the open app logged
  droiddock crashes                 Show recent crashes, with the whole error

With more than one device connected, add  --device <name>  to choose one.
Names come from `droiddock devices`. Taps use the dots of the device's own
screen, the same as in a screenshot and in `look`.

  devices --json    The list in a form for programs
  logs --errors     Only errors          logs --lines 500   How many lines
  logs --follow     Keep showing new ones until Ctrl+C
  logs --all        The whole device, not only the open app
";

const NAMES: [&str; 11] =
    ["devices", "start", "stop", "look", "screenshot", "tap", "swipe", "type", "key", "logs", "crashes"];

/// Whether DroidDock was called from a terminal and not to open its window.
pub fn wants(arguments: &[String]) -> bool {
    let first = arguments.first().map(String::as_str);
    first.is_some_and(|f| {
        f == "command" || NAMES.contains(&f) || ["help", "--help", "-h", "--version", "-V"].contains(&f)
    })
}

/// The terminal command with nothing after it.
pub fn is_bare(arguments: &[String]) -> bool {
    arguments == ["command"]
}

pub fn run(arguments: &[String]) -> i32 {
    use_terminal_of_parent();
    let arguments = match arguments.first().map(String::as_str) {
        Some("command") => &arguments[1..],
        _ => arguments,
    };
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build();
    let result = runtime.context("The command could not run").and_then(|r| {
        let result = r.block_on(async { go(Request::read(arguments)?).await });
        r.shutdown_timeout(Duration::from_millis(100));
        result
    });
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// On Windows a program with a window has to ask for the terminal's output.
fn use_terminal_of_parent() {
    #[cfg(windows)]
    {
        extern "system" {
            fn AttachConsole(process: u32) -> i32;
        }
        // SAFETY: it takes a number and returns one. Failure is harmless.
        unsafe { AttachConsole(u32::MAX) };
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
struct Request {
    name: String,
    words: Vec<String>,
    device: Option<String>,
    lines: usize,
    json: bool,
    errors: bool,
    follow: bool,
    all: bool,
}

impl Request {
    fn read(arguments: &[String]) -> Result<Self> {
        let mut request = Request { lines: 200, ..Request::default() };
        let mut rest = arguments.iter();
        while let Some(word) = rest.next() {
            let mut value = || rest.next().cloned().context(format!("Write a value after {word}"));
            match word.as_str() {
                // After `type`, everything else is text to type.
                _ if request.name == "type" && !matches!(word.as_str(), "--device" | "-d") => {
                    request.words.push(word.clone())
                }
                "--device" | "-d" => request.device = Some(value()?),
                "--lines" | "-n" => request.lines = value()?.parse().ok().context("Write a number after --lines")?,
                "--json" => request.json = true,
                "--errors" => request.errors = true,
                "--follow" | "-f" => request.follow = true,
                "--all" => request.all = true,
                "--help" | "-h" => request.name = "help".into(),
                "--version" | "-V" => request.name = "version".into(),
                option if option.starts_with("--") => {
                    return Err(Error::new(format!("{option} is not an option here. See: droiddock help")));
                }
                word if request.name.is_empty() => request.name = word.into(),
                word => request.words.push(word.into()),
            }
        }
        Ok(request)
    }

    fn numbers<const N: usize>(&self, how: &str) -> Result<[u32; N]> {
        let numbers: Option<Vec<u32>> = self.words.iter().map(|w| w.parse().ok()).collect();
        numbers.and_then(|n| n.try_into().ok()).context(format!("Write it as: droiddock {how}"))
    }
}

struct Found {
    serial: String,
    info: Info,
    name: String,
}

struct Tools {
    sdk: Sdk,
    adb: Adb,
    avds: AvdHome,
    store: Store,
}

impl Tools {
    async fn open() -> Result<Self> {
        let places = Places::usual();
        let store = Store::open(&places.config);
        let sdk = Sdk::locate(store.saved.settings.tools_folder.as_deref());
        let adb = Adb::new(sdk.adb());
        adb.ensure_server().await.context("Open DroidDock once to set up the Android tools")?;
        Ok(Tools { sdk, adb, avds: places.avds, store })
    }

    async fn connected(&self) -> Result<Vec<Found>> {
        let mut list = vec![];
        for device in self.adb.devices().await?.into_iter().filter(AdbDevice::is_ready) {
            let Ok(info) = info::read(&self.adb, &device.serial).await else { continue };
            let known = self.store.saved.phones.iter().find(|p| p.id == info.hardware_id && !device.is_emulator());
            let name = match &info.avd {
                Some(avd) => self.avds.get(avd).map_or_else(|_| avd.replace('_', " "), |a| a.name),
                None => known.map_or_else(|| info.name.clone(), |p| p.name.clone()),
            };
            list.push(Found { serial: device.serial, info, name });
        }
        // The same phone by USB and by Wi-Fi counts once.
        list.sort_by_key(|f| f.serial.contains(':') || f.serial.contains("._adb"));
        let mut seen = vec![];
        list.retain(|f| {
            let who = (f.info.hardware_id.clone(), f.info.avd.clone());
            let new = f.info.avd.is_some() || !seen.contains(&who);
            seen.push(who);
            new
        });
        Ok(list)
    }

    async fn device(&self, wanted: Option<&str>) -> Result<Found> {
        let mut list = self.connected().await?;
        list.retain(|f| f.info.is_supported() && f.info.booted);
        if let Some(wanted) = wanted {
            let same = |f: &Found| {
                f.serial == wanted || f.name.eq_ignore_ascii_case(wanted) || f.info.avd.as_deref() == Some(wanted)
            };
            return list.into_iter().find(same).context(format!("{wanted} is not connected. See: droiddock devices"));
        }
        if list.len() > 1 {
            let names: Vec<&str> = list.iter().map(|f| f.name.as_str()).collect();
            return Err(Error::new(format!(
                "Several devices are connected. Add --device with one of: {}",
                names.join(", ")
            )));
        }
        list.pop().context("No device is connected. Start an emulator or plug in a phone")
    }

    fn avd(&self, request: &Request) -> Result<Avd> {
        let list = self.avds.list();
        let wanted = request.words.join(" ");
        if wanted.is_empty() {
            let names: Vec<&str> = list.iter().map(|a| a.name.as_str()).collect();
            return Err(Error::new(match names.is_empty() {
                true => "There are no emulators yet. Create one in DroidDock".to_string(),
                false => format!("Write which emulator: {}", names.join(", ")),
            }));
        }
        list.into_iter()
            .find(|a| a.name.eq_ignore_ascii_case(&wanted) || a.id == wanted)
            .context(format!("There is no emulator named {wanted}. See: droiddock devices"))
    }
}

async fn go(request: Request) -> Result<()> {
    match request.name.as_str() {
        "" | "help" => {
            print!("{HELP}");
            return Ok(());
        }
        "version" => {
            println!("DroidDock {}", env!("CARGO_PKG_VERSION"));
            return Ok(());
        }
        name if !NAMES.contains(&name) => {
            return Err(Error::new(format!("There is no command named {name}. See: droiddock help")));
        }
        _ => {}
    }
    let tools = Tools::open().await?;
    let adb = &tools.adb;
    match request.name.as_str() {
        "devices" => return devices(&tools, request.json).await,
        "start" => return start(&tools, &tools.avd(&request)?).await,
        "stop" => return stop(&tools, &tools.avd(&request)?).await,
        _ => {}
    }
    let device = tools.device(request.device.as_deref()).await?;
    let serial = device.serial.as_str();
    match request.name.as_str() {
        "look" => {
            for item in view::read(adb, serial).await? {
                let note = if item.can_tap { "  (can be tapped)" } else { "" };
                println!("{:>5} {:>5}  {}{note}", item.x, item.y, item.text);
            }
        }
        "screenshot" => {
            let file = match request.words.first() {
                Some(name) => PathBuf::from(name),
                None => PathBuf::from("screenshot.png"),
            };
            std::fs::write(&file, screenshot(adb, serial).await?).context("The picture could not be saved there")?;
            println!("Saved {}", file.display());
        }
        "tap" => {
            let [x, y] = request.numbers("tap <x> <y>")?;
            adb.shell_text(serial, &format!("input tap {x} {y}")).await?;
        }
        "swipe" => {
            let [x1, y1, x2, y2] = request.numbers("swipe <x> <y> <x> <y>")?;
            adb.shell_text(serial, &format!("input swipe {x1} {y1} {x2} {y2} 300")).await?;
        }
        "type" => type_text(adb, serial, &request.words.join(" ")).await?,
        "key" => {
            let name = request.words.first().map(String::as_str).unwrap_or_default();
            let code = key_code(name)
                .context("Write one of: back, home, enter, delete, tab, recents, power, volume-up, volume-down")?;
            adb.shell_text(serial, &format!("input keyevent {code}")).await?;
        }
        "logs" => show_logs(adb, serial, &request).await?,
        "crashes" => show_crashes(adb, serial, request.lines).await?,
        _ => unreachable!("checked above"),
    }
    Ok(())
}

async fn devices(tools: &Tools, json: bool) -> Result<()> {
    let connected = tools.connected().await?;
    let mut rows: Vec<(String, &str, String, &str)> = vec![];
    for avd in tools.avds.list() {
        let on = connected.iter().find(|f| f.info.avd.as_deref() == Some(&avd.id));
        let status = match on {
            Some(f) if f.info.booted => "running",
            Some(_) => "starting",
            None => "off",
        };
        rows.push((avd.name.clone(), "emulator", avd.android(), status));
    }
    for phone in connected.iter().filter(|f| f.info.avd.is_none()) {
        let status = if phone.info.is_supported() { "connected" } else { "too old, needs Android 11" };
        rows.push((phone.name.clone(), "phone", phone.info.android.clone(), status));
    }
    for phone in &tools.store.saved.phones {
        if !connected.iter().any(|f| f.info.hardware_id == phone.id) {
            rows.push((phone.name.clone(), "phone", phone.android.clone(), "not connected"));
        }
    }
    if json {
        let list: Vec<_> = rows
            .iter()
            .map(|(name, kind, android, status)| serde_json::json!({ "name": name, "kind": kind, "android": android, "status": status }))
            .collect();
        println!("{}", serde_json::to_string_pretty(&list).context("The list could not be written")?);
        return Ok(());
    }
    if rows.is_empty() {
        println!("No emulators or phones yet. Create an emulator in DroidDock or plug in a phone.");
    }
    let width = rows.iter().map(|r| r.0.chars().count()).max().unwrap_or(0);
    for (name, kind, android, status) in rows {
        println!("{name:<width$}  {kind:<8}  Android {android:<3}  {status}");
    }
    Ok(())
}

async fn start(tools: &Tools, avd: &Avd) -> Result<()> {
    let state =
        |list: Vec<Found>| list.into_iter().find(|f| f.info.avd.as_deref() == Some(&avd.id)).map(|f| f.info.booted);
    let mut left = match state(tools.connected().await?) {
        Some(true) => {
            println!("{} is already running", avd.name);
            return Ok(());
        }
        Some(false) => None,
        None if avd.is_in_use() => None,
        None => Some(start_and_leave(&tools.sdk, avd)?),
    };
    eprintln!("Starting {}...", avd.name);
    let until = Instant::now() + Duration::from_secs(300);
    while Instant::now() < until {
        tokio::time::sleep(Duration::from_secs(1)).await;
        if let Some(why) = left.as_mut().and_then(|l| l.stopped()) {
            return Err(why);
        }
        if state(tools.connected().await.unwrap_or_default()) == Some(true) {
            println!("{} is running", avd.name);
            return Ok(());
        }
    }
    Err(Error::new(format!("{} did not start within 5 minutes. Start it in DroidDock to see why", avd.name)))
}

async fn stop(tools: &Tools, avd: &Avd) -> Result<()> {
    // Asked by its console, so that one that is still starting is found too.
    let listed = tools.adb.devices().await?;
    let Some(console) = find_console(listed.iter().filter_map(AdbDevice::console_port), avd).await else {
        if avd.is_in_use() {
            return Err(Error::new(format!("{} has only just started. Try again in a moment", avd.name)));
        }
        println!("{} is already off", avd.name);
        return Ok(());
    };
    console.kill().await?;
    let until = Instant::now() + Duration::from_secs(60);
    while Instant::now() < until {
        let listed = tools.adb.devices().await?;
        if find_console(listed.iter().filter_map(AdbDevice::console_port), avd).await.is_none() && !avd.is_in_use() {
            println!("{} is off", avd.name);
            return Ok(());
        }
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    Err(Error::new(format!("{} did not shut down within a minute", avd.name)))
}

async fn type_text(adb: &Adb, serial: &str, text: &str) -> Result<()> {
    if text.is_empty() {
        return Err(Error::new("Write the text to type: droiddock type <text>"));
    }
    // Android's own command knows only plain letters, and writes %s for a space.
    if text.chars().all(|c| c.is_ascii() && !c.is_ascii_control()) && !text.contains("%s") {
        return adb.shell_text(serial, &format!("input text {}", quote(&text.replace(' ', "%s")))).await.map(|_| ());
    }
    let mirror = Mirror::start(adb, serial, &Options::live(480, 30, Codec::H264)).await?;
    mirror.control().context("The device does not take text")?.send(&Control::Paste { text: text.into() })?;
    tokio::time::sleep(Duration::from_millis(600)).await;
    Ok(())
}

fn key_code(name: &str) -> Option<u32> {
    Some(match name {
        "home" => 3,
        "back" => 4,
        "volume-up" => 24,
        "volume-down" => 25,
        "power" => 26,
        "tab" => 61,
        "enter" => 66,
        "delete" | "backspace" => 67,
        "recents" => 187,
        _ => return None,
    })
}

async fn read_log(adb: &Adb, serial: &str) -> Result<Vec<LogLine>> {
    let out = adb.shell(serial, "logcat -d -b main,system,crash -v threadtime -t 20000").await?;
    Ok(out.text().lines().filter_map(logs::parse).collect())
}

/// Which processes belong to the app that is open now.
async fn open_app(adb: &Adb, serial: &str) -> Result<Vec<u32>> {
    let sample = droiddock_core::stats::sample(adb, serial, None).await?;
    match sample.pids.is_empty() {
        true => Err(Error::new("No app is open on the device. Add --all to see everything")),
        false => Ok(sample.pids),
    }
}

async fn show_logs(adb: &Adb, serial: &str, request: &Request) -> Result<()> {
    use tokio::io::AsyncBufReadExt;
    let pids = if request.all { vec![] } else { open_app(adb, serial).await? };
    let wanted = |l: &LogLine| (request.all || pids.contains(&l.pid)) && (!request.errors || l.level == Level::Error);
    let lines: Vec<LogLine> = read_log(adb, serial).await?.into_iter().filter(wanted).collect();
    for line in &lines[lines.len().saturating_sub(request.lines)..] {
        print_line(line);
    }
    if request.follow {
        let stream = adb.exec(serial, "logcat -b main,system,crash -v threadtime -T 1").await?;
        let mut new = tokio::io::BufReader::new(stream);
        let mut buffer = vec![];
        while new.read_until(b'\n', &mut buffer).await.is_ok_and(|n| n > 0) {
            logs::parse(&String::from_utf8_lossy(&buffer)).filter(wanted).iter().for_each(print_line);
            buffer.clear();
        }
    }
    Ok(())
}

fn print_line(line: &LogLine) {
    let level = match line.level {
        Level::Verbose | Level::Debug => "debug",
        Level::Info => "info",
        Level::Warn => "warn",
        Level::Error => "error",
    };
    println!("{} {level:<5} {}: {}", line.time, line.tag, line.text);
}

async fn show_crashes(adb: &Adb, serial: &str, limit: usize) -> Result<()> {
    let found = find_crashes(&read_log(adb, serial).await?);
    if found.is_empty() {
        println!("No crashes in the device's log.");
    }
    for crash in found.iter().rev().take(limit.min(20)) {
        let what = match crash.kind {
            Kind::Stopped => "stopped",
            Kind::Error => "had an error",
            Kind::NotResponding => "was not responding",
        };
        let app = if crash.package.is_empty() { format!("Process {}", crash.pid) } else { crash.package.clone() };
        println!("{} {app} {what}\n{}\n", crash.time, crash.details);
    }
    Ok(())
}

fn find_crashes(lines: &[LogLine]) -> Vec<Crash> {
    let mut detector = Detector::default();
    let now = Instant::now();
    let mut found: Vec<Crash> = lines.iter().flat_map(|l| detector.feed(l, now)).collect();
    found.extend(detector.finish_all());
    found.sort_by(|a, b| a.time.cmp(&b.time));
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Result<Request> {
        Request::read(&line.split(' ').map(String::from).collect::<Vec<_>>())
    }

    #[test]
    fn opens_the_window_unless_a_command_is_given() {
        let wants = |line: &str| wants(&line.split(' ').map(String::from).collect::<Vec<_>>());
        assert!(wants("devices") && wants("command") && wants("--help"));
        assert!(!wants("") && !wants("-psn_0_12345"));
    }

    #[test]
    fn reads_options_anywhere() {
        let request = read("logs --device Office --errors -n 5").unwrap();
        assert_eq!((request.name.as_str(), request.device.as_deref(), request.lines), ("logs", Some("Office"), 5));
        assert!(request.errors && !request.follow);
        assert!(read("logs --nothing").is_err());
        assert!(read("logs --lines many").is_err());
    }

    #[test]
    fn types_any_text() {
        let request = read("type --device Office -- hello --all").unwrap();
        assert_eq!(request.words, ["--", "hello", "--all"]);
        assert_eq!(request.device.as_deref(), Some("Office"));
    }

    #[test]
    fn checks_numbers() {
        assert_eq!(read("tap 10 20").unwrap().numbers("").unwrap(), [10, 20]);
        assert!(read("tap 10").unwrap().numbers::<2>("tap <x> <y>").unwrap_err().to_string().contains("tap <x> <y>"));
        assert!(read("tap 10 -5").unwrap().numbers::<2>("").is_err());
    }

    #[test]
    fn help_names_every_command() {
        for name in NAMES {
            assert!(HELP.contains(&format!("droiddock {name}")), "{name}");
        }
    }
}
