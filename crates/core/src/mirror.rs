//! The live screen: runs the scrcpy server on the device and reads the video
//! it sends. Nothing is installed on the device.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::{mpsc, oneshot};
use tokio::time::{sleep, timeout, Instant};

use crate::adb::Adb;
use crate::control::Control;
use crate::error::{Context, Error, Result};

const SERVER: &[u8] = include_bytes!("../../../vendor/scrcpy/scrcpy-server-v5.2");
const SERVER_VERSION: &str = "5.2";
const START_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Codec {
    H264,
    /// For a computer without an H.264 decoder. The device works harder.
    Vp8,
}

impl Codec {
    fn name(self) -> &'static str {
        match self {
            Codec::H264 => "h264",
            Codec::Vp8 => "vp8",
        }
    }

    fn id(self) -> u32 {
        match self {
            Codec::H264 => 0x6832_3634,
            Codec::Vp8 => 0x0076_7038,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Options {
    /// The longest side of the picture, in dots. 0 keeps the device's own size.
    pub max_size: u32,
    pub fps: u32,
    pub bit_rate: u32,
    pub codec: Codec,
    pub control: bool,
    /// Keeps the picture upright the way it started, for a recording.
    pub lock_rotation: bool,
}

impl Options {
    /// A picture no larger than it is shown, so a weak laptop has less to do.
    pub fn live(max_size: u32, fps: u32, codec: Codec) -> Self {
        let max_size = max_size.clamp(480, 2560).div_ceil(8) * 8;
        // About 2 Mbit/s for a small picture and 8 for a large one.
        let bit_rate = (max_size * 3200).clamp(2_000_000, 8_000_000) / 30 * fps.clamp(30, 45);
        Options { max_size, fps, bit_rate, codec, control: true, lock_rotation: false }
    }

    pub fn recording() -> Self {
        Options {
            max_size: 1920,
            fps: 60,
            bit_rate: 8_000_000,
            codec: Codec::H264,
            control: false,
            lock_rotation: true,
        }
    }

    fn arguments(&self, id: u32) -> String {
        let mut args = format!(
            "{SERVER_VERSION} scid={id:08x} log_level=info tunnel_forward=true audio=false cleanup=false \
             clipboard_autosync=false video_codec={} max_fps={} video_bit_rate={}",
            self.codec.name(),
            self.fps,
            self.bit_rate
        );
        if self.max_size > 0 {
            args += &format!(" max_size={}", self.max_size);
        }
        if !self.control {
            args += " control=false";
        }
        if self.lock_rotation {
            args += " capture_orientation=@";
        }
        args
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Packet {
    /// The picture starts, or changes size because the device was turned.
    Size {
        width: u32,
        height: u32,
    },
    /// Settings that the decoder needs before the next full picture.
    Config(Vec<u8>),
    Frame {
        time: u64,
        key: bool,
        data: Vec<u8>,
    },
}

pub struct Mirror {
    video: BufReader<TcpStream>,
    control: Option<ControlSender>,
    server: tokio::task::JoinHandle<()>,
    /// Tells if the phone refuses clicks and keys.
    pub input_refused: Option<oneshot::Receiver<()>>,
}

pub const INPUT_REFUSED: &str = "In the phone's Developer options, switch on \"USB debugging (Security settings)\". Xiaomi, Redmi and POCO phones need it for clicks and typing";

/// Sends clicks and keys. Cheap to copy, and keeps them in order.
#[derive(Debug, Clone)]
pub struct ControlSender(mpsc::UnboundedSender<Vec<u8>>);

impl ControlSender {
    pub fn send(&self, message: &Control) -> Result<()> {
        self.0.send(message.to_bytes()).ok().context("The live screen has stopped")
    }
}

impl Mirror {
    pub async fn start(adb: &Adb, serial: &str, options: &Options) -> Result<Self> {
        let id: u32 = rand::random::<u32>() & 0x7fff_ffff;
        let path = format!("/data/local/tmp/droiddock-{id:08x}.jar");
        adb.push(serial, SERVER, &path, 0o644).await?;
        let command = format!("CLASSPATH={path} app_process / com.genymobile.scrcpy.Server {}", options.arguments(id));
        let output = adb.exec(serial, &command).await?;
        let said = Arc::new(Mutex::new(VecDeque::new()));
        let (refused, input_refused) = oneshot::channel();
        let server = tokio::spawn(read_output(output, said.clone(), refused));
        let started = Self::connect(adb, serial, id, options, &server).await;
        // The running server keeps its own copy, so nothing is left behind.
        adb.shell(serial, &format!("rm -f {path}")).await.ok();
        match started {
            Ok((video, control)) => Ok(Mirror { video, control, server, input_refused: Some(input_refused) }),
            Err(e) => {
                sleep(Duration::from_millis(100)).await;
                server.abort();
                let said = said.lock().unwrap();
                let reason = said.iter().rev().find(|l: &&String| l.contains("ERROR") || l.contains("Exception"));
                Err(match reason {
                    Some(line) => Error::new(format!("The device could not show its screen ({line})")),
                    None => e,
                })
            }
        }
    }

    async fn connect(
        adb: &Adb,
        serial: &str,
        id: u32,
        options: &Options,
        server: &tokio::task::JoinHandle<()>,
    ) -> Result<(BufReader<TcpStream>, Option<ControlSender>)> {
        let socket = format!("localabstract:scrcpy_{id:08x}");
        let until = Instant::now() + START_TIMEOUT;
        let mut video = loop {
            if let Ok(mut stream) = adb.open(serial, &socket).await {
                // One byte arrives once the server really listens.
                let mut hello = [0u8; 1];
                if matches!(timeout(START_TIMEOUT, stream.read_exact(&mut hello)).await, Ok(Ok(_))) {
                    break stream;
                }
            }
            if Instant::now() > until || server.is_finished() {
                return Err(Error::new("The device did not show its screen. Unlock it and try again"));
            }
            sleep(Duration::from_millis(60)).await;
        };
        let control = match options.control {
            true => Some(adb.open(serial, &socket).await?),
            false => None,
        };
        let mut head = [0u8; 64 + 4];
        timeout(START_TIMEOUT, video.read_exact(&mut head))
            .await
            .context("The device did not show its screen. Unlock it and try again")?
            .context("The device stopped showing its screen")?;
        let codec = u32::from_be_bytes(head[64..].try_into().unwrap());
        if codec != options.codec.id() {
            return Err(Error::new("The device cannot send its screen in this form"));
        }
        Ok((BufReader::with_capacity(64 * 1024, video), control.map(start_control)))
    }

    pub fn control(&self) -> Option<&ControlSender> {
        self.control.as_ref()
    }

    /// The next part of the video. Waits while nothing moves on the screen.
    pub async fn next(&mut self) -> Result<Packet> {
        read_packet(&mut self.video).await
    }
}

impl Drop for Mirror {
    fn drop(&mut self) {
        // Closing the connections makes the server on the device stop.
        self.server.abort();
    }
}

async fn read_packet(stream: &mut (impl AsyncReadExt + Unpin)) -> Result<Packet> {
    const GONE: &str = "The device stopped showing its screen";
    let mut head = [0u8; 12];
    stream.read_exact(&mut head).await.context(GONE)?;
    let first = u64::from_be_bytes(head[..8].try_into().unwrap());
    let last = u32::from_be_bytes(head[8..].try_into().unwrap());
    if first >> 63 == 1 {
        return Ok(Packet::Size { width: first as u32, height: last });
    }
    if last > 32 * 1024 * 1024 {
        return Err(Error::new(GONE));
    }
    let mut data = vec![0; last as usize];
    stream.read_exact(&mut data).await.context(GONE)?;
    if first >> 62 & 1 == 1 {
        return Ok(Packet::Config(data));
    }
    Ok(Packet::Frame { time: first & ((1 << 61) - 1), key: first >> 61 & 1 == 1, data })
}

fn start_control(stream: TcpStream) -> ControlSender {
    let (sender, mut messages) = mpsc::unbounded_channel::<Vec<u8>>();
    let (mut from_device, mut to_device) = stream.into_split();
    tokio::spawn(async move {
        while let Some(message) = messages.recv().await {
            if to_device.write_all(&message).await.is_err() {
                break;
            }
        }
    });
    // The device answers now and then. Nothing here needs the answers, but
    // leaving them unread would block it.
    tokio::spawn(async move { tokio::io::copy(&mut from_device, &mut tokio::io::sink()).await });
    ControlSender(sender)
}

async fn read_output(stream: TcpStream, said: Arc<Mutex<VecDeque<String>>>, refused: oneshot::Sender<()>) {
    let mut lines = BufReader::new(stream).lines();
    let mut refused = Some(refused);
    while let Ok(Some(line)) = lines.next_line().await {
        if std::env::var_os("DROIDDOCK_VERBOSE").is_some() {
            eprintln!("{line}");
        }
        if line.contains("INJECT_EVENTS") {
            refused.take().map(|r| r.send(()));
        }
        let mut said = said.lock().unwrap();
        if said.len() == 30 {
            said.pop_front();
        }
        said.push_back(line);
    }
}

/// App names by package, such as `com.example.list` to `Shopping list`.
/// Android has no plain command for this, so the scrcpy server is asked.
pub async fn app_names(adb: &Adb, serial: &str) -> Result<Vec<(String, String)>> {
    let path = format!("/data/local/tmp/droiddock-{:08x}.jar", rand::random::<u32>() >> 1);
    adb.push(serial, SERVER, &path, 0o644).await?;
    let command = format!(
        "CLASSPATH={path} app_process / com.genymobile.scrcpy.Server {SERVER_VERSION} list_apps=true cleanup=false 2>&1; rm -f {path}"
    );
    let out = adb.shell_with_timeout(serial, &command, Duration::from_secs(60)).await?;
    Ok(parse_app_names(&out.text()))
}

fn parse_app_names(text: &str) -> Vec<(String, String)> {
    let mut list = vec![];
    let mut long_name: Option<String> = None;
    for line in text.lines() {
        // A long name stands alone, with its package on the next line.
        if let Some(name) = long_name.take() {
            if line.trim().contains('.') && !line.trim().contains(' ') {
                list.push((line.trim().to_string(), name));
                continue;
            }
        }
        let Some(rest) = line.strip_prefix(" * ").or_else(|| line.strip_prefix(" - ")) else { continue };
        match rest.trim_end().rsplit_once(' ') {
            Some((name, package)) if rest.len() > 30 && package.contains('.') => {
                list.push((package.to_string(), name.trim().to_string()));
            }
            _ => long_name = Some(rest.trim().to_string()),
        }
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn reads_every_kind_of_packet() {
        let mut bytes = vec![0x80, 0, 0, 0, 0, 0, 4, 0x38, 0, 0, 9, 0x60];
        bytes.extend([0x40, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 2, 0xaa, 0xbb]);
        bytes.extend([0x20, 0, 0, 0, 0, 0, 0, 9, 0, 0, 0, 1, 0xcc]);
        let mut stream = &bytes[..];
        assert_eq!(read_packet(&mut stream).await.unwrap(), Packet::Size { width: 1080, height: 2400 });
        assert_eq!(read_packet(&mut stream).await.unwrap(), Packet::Config(vec![0xaa, 0xbb]));
        assert_eq!(read_packet(&mut stream).await.unwrap(), Packet::Frame { time: 9, key: true, data: vec![0xcc] });
        assert!(read_packet(&mut stream).await.is_err());
    }

    #[test]
    fn asks_for_no_more_than_is_shown() {
        let live = Options::live(1001, 30, Codec::H264);
        assert_eq!((live.max_size, live.control), (1008, true));
        let text = live.arguments(0x1234);
        assert!(text.starts_with("5.2 scid=00001234 "), "{text}");
        assert!(text.contains(" audio=false ") && text.contains(" max_size=1008"));
        assert!(Options::recording().arguments(1).ends_with("max_size=1920 control=false capture_orientation=@"));
    }

    #[test]
    fn reads_app_names() {
        let text = "[server] INFO: List of apps:\n * Settings                       com.android.settings\n - Shopping list                  com.example.shopping\n - A really long name for a small app\n                                  com.example.long\n";
        assert_eq!(
            parse_app_names(text),
            [
                ("com.android.settings".to_string(), "Settings".to_string()),
                ("com.example.shopping".into(), "Shopping list".into()),
                ("com.example.long".into(), "A really long name for a small app".into()),
            ]
        );
    }
}
