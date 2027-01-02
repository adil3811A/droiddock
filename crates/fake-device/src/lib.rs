//! A stand-in for adb with pretend devices behind it. It answers the way a
//! real adb server and a real phone do, so DroidDock's own code runs in tests
//! from end to end. It is never part of the app that people download.

use std::collections::{HashMap, HashSet};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use tokio::time::sleep;

pub mod video;

use video::Video;

#[derive(Debug, Clone)]
pub struct FakeDevice {
    pub serial: String,
    /// `device`, `unauthorized` or `offline`, as adb says it.
    pub state: String,
    pub hardware_id: String,
    pub maker: String,
    pub model: String,
    pub android: String,
    pub api: u32,
    pub own_name: String,
    pub avd: Option<String>,
    pub booted: bool,
    /// The app that is open, with its process number. Empty for none.
    pub package: String,
    pub pid: u32,
    pub app_name: String,
    pub memory_kb: u64,
    /// Share of the processor, from 0 to 100.
    pub cpu: u64,
    pub clock: String,
    pub on_its_side: bool,
}

impl FakeDevice {
    pub fn phone(serial: &str, hardware_id: &str) -> Self {
        FakeDevice {
            serial: serial.into(),
            state: "device".into(),
            hardware_id: hardware_id.into(),
            maker: "samsung".into(),
            model: "SM-A146P".into(),
            android: "14".into(),
            api: 34,
            own_name: "Office phone".into(),
            avd: None,
            booted: true,
            package: "com.example.shopping".into(),
            pid: 4321,
            app_name: "Shopping list".into(),
            memory_kb: 145_408,
            cpu: 11,
            clock: "01-02 00:54:00".into(),
            on_its_side: false,
        }
    }

    pub fn emulator(port: u16, avd: &str) -> Self {
        FakeDevice {
            maker: "Google".into(),
            model: "sdk_gphone64_x86_64".into(),
            own_name: "sdk_gphone64_x86_64".into(),
            avd: Some(avd.into()),
            ..Self::phone(&format!("emulator-{port}"), "EMULATOR36X1X9X0")
        }
    }
}

#[derive(Default)]
struct Shared {
    devices: Vec<FakeDevice>,
    /// Lines written to each device's log since it was added.
    logs: HashMap<String, Vec<String>>,
    /// Everything DroidDock asked a device to run.
    commands: Vec<(String, String)>,
    /// Mouse and keyboard messages that arrived on the live screen.
    controls: Vec<u8>,
    pushed: Vec<(String, usize)>,
    mdns: Vec<(String, String, String)>,
    /// Password that the phone accepts, and what it is called afterwards.
    pairing: Option<(String, String)>,
    /// Addresses that answer, and the device behind each.
    wireless: HashMap<String, FakeDevice>,
    videos: Vec<Arc<Video>>,
    /// The screens that are sent as VP8.
    vp8_screens: HashSet<String>,
    refuse_codec: Option<String>,
    streams: usize,
    ticks: HashMap<String, (u64, u64)>,
}

#[derive(Clone)]
pub struct FakeAdb {
    shared: Arc<Mutex<Shared>>,
    changed: Arc<watch::Sender<u64>>,
    address: SocketAddr,
}

impl FakeAdb {
    pub async fn start() -> Self {
        Self::start_at(0).await.expect("a free port")
    }

    pub async fn start_at(port: u16) -> std::io::Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port)).await?;
        let fake =
            FakeAdb { shared: Arc::default(), changed: Arc::new(watch::channel(0).0), address: listener.local_addr()? };
        let server = fake.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                stream.set_nodelay(true).ok();
                let server = server.clone();
                tokio::spawn(async move { server.serve(stream).await.ok() });
            }
        });
        Ok(fake)
    }

    pub fn address(&self) -> SocketAddr {
        self.address
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        self.shared.lock().unwrap()
    }

    fn change<T>(&self, change: impl FnOnce(&mut Shared) -> T) -> T {
        let out = change(&mut self.lock());
        self.changed.send_modify(|n| *n += 1);
        out
    }

    // ---- what a test can do ----

    /// Plugs a device in, or changes one that is there.
    pub fn plug_in(&self, device: FakeDevice) {
        self.change(|s| {
            s.devices.retain(|d| d.serial != device.serial);
            s.devices.push(device);
        });
    }

    pub fn unplug(&self, serial: &str) {
        self.change(|s| {
            s.devices.retain(|d| d.serial != serial);
            s.logs.remove(serial);
        });
    }

    pub fn update(&self, serial: &str, change: impl FnOnce(&mut FakeDevice)) {
        self.change(|s| s.devices.iter_mut().find(|d| d.serial == serial).map(change));
    }

    /// Writes a line to the device's log, in logcat's own form.
    pub fn log(&self, serial: &str, line: &str) {
        self.change(|s| s.logs.entry(serial.into()).or_default().push(line.into()));
    }

    pub fn commands(&self) -> Vec<String> {
        self.lock().commands.iter().map(|(_, c)| c.clone()).collect()
    }

    pub fn controls(&self) -> Vec<u8> {
        self.lock().controls.clone()
    }

    pub fn pushed(&self) -> Vec<(String, usize)> {
        self.lock().pushed.clone()
    }

    /// How many live screens are open right now.
    pub fn streams(&self) -> usize {
        self.lock().streams
    }

    /// Shows a video as the phone's screen. One of each kind can be there; the
    /// phone then refuses only a kind it has none of.
    pub fn play(&self, video: Video) {
        self.change(|s| {
            s.videos.retain(|v| v.vp8 != video.vp8);
            s.videos.push(Arc::new(video));
        });
    }

    /// Makes the phone unable to send its screen in one form.
    pub fn refuse_codec(&self, codec: &str) {
        self.change(|s| s.refuse_codec = Some(codec.into()));
    }

    /// The phone scanned a code: it shows up on the Wi-Fi, ready to pair.
    pub fn announce_pairing(&self, name: &str, password: &str, lasting_name: &str, address: &str) {
        self.change(|s| {
            s.pairing = Some((password.into(), lasting_name.into()));
            s.mdns.push((name.into(), "_adb-tls-pairing._tcp".into(), address.into()));
        });
    }

    /// The phone is on the Wi-Fi and answers at this address.
    pub fn announce_connect(&self, lasting_name: &str, address: &str, device: FakeDevice) {
        self.change(|s| {
            s.mdns.push((lasting_name.into(), "_adb-tls-connect._tcp".into(), address.into()));
            s.wireless.insert(address.into(), device);
        });
    }

    pub fn leave_wifi(&self, address: &str) {
        self.change(|s| {
            s.mdns.retain(|m| m.2 != address);
            s.wireless.remove(address);
            s.devices.retain(|d| d.serial != address);
        });
    }

    // ---- what adb does ----

    async fn serve(&self, mut stream: TcpStream) -> std::io::Result<()> {
        let mut device: Option<String> = None;
        loop {
            let request = read_request(&mut stream).await?;
            if let Some(serial) = request.strip_prefix("host:transport:") {
                let state = self.lock().devices.iter().find(|d| d.serial == serial).map(|d| d.state.clone());
                match state.as_deref() {
                    Some("device") => okay(&mut stream).await?,
                    Some(other) => return fail(&mut stream, &format!("device {other}.")).await,
                    None => return fail(&mut stream, &format!("device '{serial}' not found")).await,
                }
                device = Some(serial.into());
                continue;
            }
            return match device {
                Some(serial) => self.device_service(stream, &serial, &request).await,
                None => self.host_service(stream, &request).await,
            };
        }
    }

    async fn host_service(&self, mut stream: TcpStream, request: &str) -> std::io::Result<()> {
        if request == "host:track-devices" {
            okay(&mut stream).await?;
            let mut changes = self.changed.subscribe();
            let mut last = None;
            loop {
                let list = self.device_list();
                if last.as_ref() != Some(&list) {
                    block(&mut stream, &list).await?;
                    last = Some(list);
                }
                if changes.changed().await.is_err() {
                    return Ok(());
                }
            }
        }
        let answer = match request {
            "host:version" => "0029".to_string(),
            "host:devices" => self.device_list(),
            "host:mdns:services" => self.lock().mdns.iter().map(|(n, k, a)| format!("{n}\t{k}\t{a}\n")).collect(),
            _ => {
                if let Some(rest) = request.strip_prefix("host:pair:") {
                    let (password, address) = rest.split_once(':').unwrap_or_default();
                    let pairing = self.change(|s| {
                        s.mdns.retain(|m| m.2 != address);
                        s.pairing.take()
                    });
                    match pairing {
                        Some((right, name)) if right == password => {
                            format!("Successfully paired to {address} [guid={name}]")
                        }
                        _ => "Failed: Wrong password or connection was dropped.".into(),
                    }
                } else if let Some(address) = request.strip_prefix("host:connect:") {
                    let known = self.lock().wireless.get(address).cloned();
                    match known {
                        Some(device) => {
                            self.plug_in(FakeDevice { serial: address.into(), ..device });
                            format!("connected to {address}")
                        }
                        None => format!("failed to connect to {address}"),
                    }
                } else if let Some(address) = request.strip_prefix("host:disconnect:") {
                    self.unplug(address);
                    format!("disconnected {address}")
                } else {
                    return fail(&mut stream, "unknown host service").await;
                }
            }
        };
        okay(&mut stream).await?;
        block(&mut stream, &answer).await
    }

    fn device_list(&self) -> String {
        self.lock().devices.iter().map(|d| format!("{}\t{}\n", d.serial, d.state)).collect()
    }

    async fn device_service(&self, mut stream: TcpStream, serial: &str, request: &str) -> std::io::Result<()> {
        if let Some(name) = request.strip_prefix("localabstract:scrcpy_") {
            return self.screen(stream, name).await;
        }
        okay(&mut stream).await?;
        if let Some(command) = request.strip_prefix("shell,v2,raw:") {
            self.lock().commands.push((serial.into(), command.into()));
            let (out, code) = self.run(serial, command);
            for chunk in out.chunks(32 * 1024) {
                shell_packet(&mut stream, 1, chunk).await?;
            }
            return shell_packet(&mut stream, 3, &[code]).await;
        }
        if let Some(command) = request.strip_prefix("exec:") {
            self.lock().commands.push((serial.into(), command.into()));
            if command.contains("dev.droiddock.SetLocation") {
                while stream.write_all(b"ok\n").await.is_ok() {
                    sleep(Duration::from_millis(100)).await;
                }
                self.change(|s| s.commands.push((serial.into(), "the location program ended".into())));
                return Ok(());
            }
            if command.starts_with("logcat") {
                return self.write_log(stream, serial, command).await;
            }
            if command.contains("com.genymobile.scrcpy.Server") {
                return self.screen_server(stream, command).await;
            }
            return stream.write_all(&self.run(serial, command).0).await;
        }
        if request == "sync:" {
            return self.take_file(stream).await;
        }
        Ok(())
    }

    /// The device's side of a shell command.
    fn run(&self, serial: &str, command: &str) -> (Vec<u8>, u8) {
        let mut shared = self.lock();
        let Some(d) = shared.devices.iter().find(|d| d.serial == serial).cloned() else { return (vec![], 1) };
        let text = if command.contains("ro.serialno") {
            format!(
                "{}\n{}\n{}\n{}\n{}\n{}\n\n{}\n{}\n",
                d.hardware_id,
                d.maker,
                d.model,
                d.android,
                d.api,
                d.avd.unwrap_or_default(),
                if d.booted { "1" } else { "" },
                d.own_name
            )
        } else if command.contains("echo \"app $p\"") {
            let pinned = command.strip_prefix("p='").and_then(|c| c.split('\'').next());
            let package = pinned.unwrap_or(&d.package);
            let ticks = shared.ticks.entry(d.serial).or_default();
            ticks.0 += d.cpu;
            ticks.1 += 100;
            if package == d.package && !package.is_empty() {
                format!(
                    "app {package}\nprocess {pid} {package}\ncpu  {all} 0 0 0 0 0 0 0 0 0\nown {pid} (ping) S 1 1 0 0 -1 0 0 0 0 0 {own} 0 0 0 20 0\n            TOTAL PSS:   {mem}            TOTAL RSS:   250000\n",
                    pid = d.pid,
                    all = ticks.1,
                    own = ticks.0,
                    mem = d.memory_kb,
                )
            } else {
                format!("app {package}\n")
            }
        } else if command.contains("list_apps=true") {
            format!("[server] INFO: List of apps:\n - {:<30} {}\n", d.app_name, d.package)
        } else if command.starts_with("date") {
            d.clock + "\n"
        } else if command == format!("cat /proc/{}/cmdline", d.pid) {
            format!("{}\0\0\0", d.package)
        } else if command.contains("dumpsys window displays") {
            let now = if d.on_its_side { "1200x540" } else { "540x1200" };
            format!("1\n  Display: mDisplayId=0\n    init=540x1200 420dpi cur={now} app={now}\n")
        } else if command == "screencap -p" {
            return (b"\x89PNG\r\n\x1a\nnot really a picture".to_vec(), 0);
        } else {
            String::new()
        };
        (text.into_bytes(), 0)
    }

    async fn write_log(&self, mut stream: TcpStream, serial: &str, command: &str) -> std::io::Result<()> {
        // `-T '<time>'` asks for lines from that moment on.
        let since = command.split("-T '").nth(1).and_then(|t| t.split('\'').next()).unwrap_or_default().to_string();
        let mut changes = self.changed.subscribe();
        let mut sent = 0;
        loop {
            let lines: Vec<String> = {
                let shared = self.lock();
                if !shared.devices.iter().any(|d| d.serial == serial) {
                    return Ok(());
                }
                shared.logs.get(serial).map(|l| l[sent..].to_vec()).unwrap_or_default()
            };
            sent += lines.len();
            for line in lines.into_iter().filter(|l| l.as_str() >= since.as_str()) {
                stream.write_all(format!("{line}\n").as_bytes()).await?;
            }
            if changes.changed().await.is_err() {
                return Ok(());
            }
        }
    }

    async fn take_file(&self, mut stream: TcpStream) -> std::io::Result<()> {
        let mut path = String::new();
        let mut size = 0;
        loop {
            let mut head = [0u8; 8];
            stream.read_exact(&mut head).await?;
            let len = u32::from_le_bytes(head[4..].try_into().unwrap()) as usize;
            if &head[..4] == b"DONE" {
                break;
            }
            let mut data = vec![0; len];
            stream.read_exact(&mut data).await?;
            match &head[..4] {
                b"SEND" => path = String::from_utf8_lossy(&data).into(),
                _ => size += len,
            }
        }
        self.lock().pushed.push((path, size));
        stream.write_all(b"OKAY\0\0\0\0").await
    }

    // ---- the live screen, as the scrcpy server sends it ----

    async fn screen_server(&self, mut stream: TcpStream, command: &str) -> std::io::Result<()> {
        let refused = self.lock().refuse_codec.clone();
        let codec =
            command.split("video_codec=").nth(1).and_then(|c| c.split(' ').next()).unwrap_or("h264").to_string();
        let vp8 = codec == "vp8";
        let missing = {
            let shared = self.lock();
            !shared.videos.is_empty() && shared.videos.iter().all(|v| v.vp8 != vp8)
        };
        if missing || refused.as_deref() == Some(&codec) {
            return stream.write_all(b"[server] ERROR: Could not create default video encoder\n").await;
        }
        let Some(id) = command.split("scid=").nth(1).and_then(|c| c.split(' ').next()) else { return Ok(()) };
        {
            let mut shared = self.lock();
            if vp8 {
                shared.vp8_screens.insert(id.to_string());
            }
            shared.ticks.insert(format!("screen {id}"), (0, u64::from(command.contains("control=false"))));
        }
        println!("The phone sends its screen as {codec}");
        stream.write_all(b"[server] INFO: Device: [samsung] samsung SM-A146P (Android 14)\n").await?;
        // Runs until DroidDock closes the connection.
        stream.read_u8().await.ok();
        self.lock().ticks.remove(&format!("screen {id}"));
        Ok(())
    }

    async fn screen(&self, mut stream: TcpStream, id: &str) -> std::io::Result<()> {
        let key = format!("screen {id}");
        let turn = {
            let mut shared = self.lock();
            shared.ticks.get_mut(&key).map(|t| {
                t.0 += 1;
                t.0
            })
        };
        match turn {
            None => fail(&mut stream, "closed").await,
            Some(1) => {
                okay(&mut stream).await?;
                self.change(|s| s.streams += 1);
                let result = self.send_video(stream, id).await;
                self.change(|s| s.streams -= 1);
                result
            }
            Some(_) => {
                okay(&mut stream).await?;
                let mut buffer = [0u8; 4096];
                loop {
                    let n = stream.read(&mut buffer).await?;
                    if n == 0 {
                        return Ok(());
                    }
                    self.change(|s| s.controls.extend(&buffer[..n]));
                }
            }
        }
    }

    async fn send_video(&self, stream: TcpStream, id: &str) -> std::io::Result<()> {
        let video = {
            let shared = self.lock();
            let vp8 = shared.vp8_screens.contains(id);
            let found = shared.videos.iter().find(|v| v.vp8 == vp8).cloned();
            found.unwrap_or_else(|| Arc::new(Video::tiny()))
        };
        let (mut closed, mut out) = stream.into_split();
        let send = async {
            let mut name = [0u8; 65];
            name[1..13].copy_from_slice(b"Office phone");
            out.write_all(&name).await?;
            out.write_all(&video.codec_id().to_be_bytes()).await?;
            out.write_all(&[0x80, 0, 0, 0]).await?;
            out.write_all(&video.width.to_be_bytes()).await?;
            out.write_all(&video.height.to_be_bytes()).await?;
            packet(&mut out, 1 << 62, &video.config).await?;
            if video.still {
                return self.send_still(&mut out, &video).await;
            }
            let start = Instant::now();
            let mut time = 0u64;
            loop {
                for frame in &video.frames {
                    let flag = if frame.key { 1 << 61 } else { 0 };
                    packet(&mut out, time | flag, &frame.data).await?;
                    time += 1_000_000 / u64::from(video.fps);
                    let due = start + Duration::from_micros(time);
                    sleep(due.saturating_duration_since(Instant::now())).await;
                }
                if !video.repeat {
                    return std::future::pending().await;
                }
            }
        };
        let mut nothing = [0u8; 1];
        tokio::select! {
            result = send => result,
            _ = closed.read(&mut nothing) => Ok(()),
        }
    }

    async fn send_still(&self, out: &mut (impl AsyncWriteExt + Unpin), video: &Video) -> std::io::Result<()> {
        let mut changes = self.changed.subscribe();
        let pictures: Vec<&video::Frame> = video.frames.iter().filter(|f| f.key).collect();
        let (mut turn, mut seen) = (0, usize::MAX);
        loop {
            // A tap is two messages of 32 bytes: down and up.
            let taps = self.lock().controls.len() / 64;
            if taps != seen {
                seen = taps;
                packet(out, (turn as u64 * 33_333) | 1 << 61, &pictures[turn % pictures.len()].data).await?;
                turn += 1;
            }
            if changes.changed().await.is_err() {
                return Ok(());
            }
        }
    }
}

async fn packet(out: &mut (impl AsyncWriteExt + Unpin), head: u64, data: &[u8]) -> std::io::Result<()> {
    out.write_all(&head.to_be_bytes()).await?;
    out.write_all(&(data.len() as u32).to_be_bytes()).await?;
    out.write_all(data).await
}

async fn read_request(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).await?;
    let len = usize::from_str_radix(&String::from_utf8_lossy(&len), 16).unwrap_or(0);
    let mut body = vec![0; len];
    stream.read_exact(&mut body).await?;
    Ok(String::from_utf8_lossy(&body).into())
}

async fn okay(stream: &mut TcpStream) -> std::io::Result<()> {
    stream.write_all(b"OKAY").await
}

async fn block(stream: &mut TcpStream, text: &str) -> std::io::Result<()> {
    stream.write_all(format!("{:04x}{text}", text.len()).as_bytes()).await
}

async fn fail(stream: &mut TcpStream, reason: &str) -> std::io::Result<()> {
    stream.write_all(b"FAIL").await?;
    block(stream, reason).await
}

async fn shell_packet(stream: &mut TcpStream, kind: u8, data: &[u8]) -> std::io::Result<()> {
    stream.write_all(&[kind]).await?;
    stream.write_all(&(data.len() as u32).to_le_bytes()).await?;
    stream.write_all(data).await
}
