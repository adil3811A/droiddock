//! Talks to adb, Android's own connection tool.
//!
//! The adb program keeps a small server running on this computer. DroidDock
//! speaks to that server directly over a local connection, which is faster
//! than starting the adb program for every question.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

use crate::error::{Context, Error, Result};

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const SHELL_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone)]
pub struct Adb {
    server: SocketAddr,
    program: Option<PathBuf>,
}

/// One line of `adb devices`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdbDevice {
    pub serial: String,
    pub state: String,
}

impl AdbDevice {
    pub fn is_ready(&self) -> bool {
        self.state == "device"
    }

    /// Linux keeps the phone from being used, often until a rule allows it.
    pub fn is_blocked(&self) -> bool {
        self.state.starts_with("no permissions")
    }

    pub fn is_emulator(&self) -> bool {
        self.serial.starts_with("emulator-")
    }

    /// Wireless serials are an address or a name from Wi-Fi discovery.
    pub fn is_wireless(&self) -> bool {
        self.serial.contains(':') || self.serial.contains("._adb-tls-connect")
    }

    /// The port an emulator listens on for its own commands.
    pub fn console_port(&self) -> Option<u16> {
        self.serial.strip_prefix("emulator-")?.parse().ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellOutput {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub code: u8,
}

impl ShellOutput {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).replace("\r\n", "\n")
    }
}

/// A service that adb sees on the Wi-Fi.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdnsService {
    pub name: String,
    pub kind: String,
    pub address: String,
}

impl Adb {
    /// `program` is the adb file to start the server with, when it isn't running.
    pub fn new(program: Option<PathBuf>) -> Self {
        let port = std::env::var("ANDROID_ADB_SERVER_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(5037);
        Adb { server: SocketAddr::from(([127, 0, 0, 1], port)), program }
    }

    pub fn at(server: SocketAddr) -> Self {
        Adb { server, program: None }
    }

    pub fn program(&self) -> Option<&Path> {
        self.program.as_deref()
    }

    /// Starts the adb server unless one already answers.
    pub async fn ensure_server(&self) -> Result<()> {
        if self.query("host:version").await.is_ok() {
            return Ok(());
        }
        let program = self.program.as_ref().context("The Android tools are not installed yet")?;
        let mut command = crate::process::command(program);
        command.arg("-P").arg(self.server.port().to_string()).arg("start-server");
        // Pick up wireless phones with adb's built-in discovery.
        command.env("ADB_MDNS_OPENSCREEN", "1");
        let status = timeout(Duration::from_secs(20), command.status())
            .await
            .context("adb did not start in time. Restart DroidDock to try again")?
            .context("adb could not be started")?;
        if !status.success() {
            return Err(Error::new("adb could not be started. Another program may be using its port"));
        }
        self.query("host:version").await.map(|_| ())
    }

    async fn connect(&self) -> Result<TcpStream> {
        let stream = timeout(CONNECT_TIMEOUT, TcpStream::connect(self.server))
            .await
            .context("adb is not answering")?
            .context("adb is not running")?;
        stream.set_nodelay(true).ok();
        Ok(stream)
    }

    async fn request(&self, service: &str) -> Result<TcpStream> {
        let mut stream = self.connect().await?;
        send(&mut stream, service).await?;
        Ok(stream)
    }

    /// Asks the adb server one question and returns its answer.
    pub async fn query(&self, service: &str) -> Result<String> {
        let mut stream = self.request(service).await?;
        timeout(SHELL_TIMEOUT, read_block(&mut stream)).await.context("adb took too long to answer")?
    }

    /// Ends the adb server. The next question starts a new one.
    pub async fn stop_server(&self) {
        // It may end before it answers.
        self.query("host:kill").await.ok();
    }

    pub async fn devices(&self) -> Result<Vec<AdbDevice>> {
        Ok(parse_devices(&self.query("host:devices").await?))
    }

    /// Follows the list of connected devices. Each `next` waits for a change.
    pub async fn track_devices(&self) -> Result<DeviceTracker> {
        Ok(DeviceTracker { stream: self.request("host:track-devices").await? })
    }

    /// Opens a service on one device, such as a shell or a named socket.
    pub async fn open(&self, serial: &str, service: &str) -> Result<TcpStream> {
        let mut stream = self.request(&format!("host:transport:{serial}")).await?;
        send(&mut stream, service).await?;
        Ok(stream)
    }

    /// Runs a command on the device and waits for it to finish.
    pub async fn shell(&self, serial: &str, command: &str) -> Result<ShellOutput> {
        self.shell_with_timeout(serial, command, SHELL_TIMEOUT).await
    }

    pub async fn shell_with_timeout(&self, serial: &str, command: &str, limit: Duration) -> Result<ShellOutput> {
        let run = async {
            let mut stream = self.open(serial, &format!("shell,v2,raw:{command}")).await?;
            let mut out = ShellOutput { stdout: vec![], stderr: vec![], code: 255 };
            while let Some((kind, data)) = read_shell_packet(&mut stream).await? {
                match kind {
                    1 => out.stdout.extend(data),
                    2 => out.stderr.extend(data),
                    3 => out.code = data.first().copied().unwrap_or(255),
                    _ => {}
                }
            }
            Ok(out)
        };
        timeout(limit, run).await.context("The device took too long to answer")?
    }

    /// Like `shell`, but a failed command is an error and only its text comes back.
    pub async fn shell_text(&self, serial: &str, command: &str) -> Result<String> {
        let out = self.shell(serial, command).await?;
        if out.code != 0 {
            let reason = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let reason = if reason.is_empty() { out.text().trim().to_string() } else { reason };
            if reason.contains("INJECT_EVENTS") {
                return Err(Error::new(format!(
                    "The phone does not take clicks yet. {}",
                    crate::mirror::INPUT_REFUSED
                )));
            }
            return Err(Error::new(format!("The device refused: {reason}")));
        }
        Ok(out.text())
    }

    /// Starts a long-running command whose raw output is read as it comes.
    pub async fn exec(&self, serial: &str, command: &str) -> Result<TcpStream> {
        self.open(serial, &format!("exec:{command}")).await
    }

    /// Copies bytes to a file on the device.
    pub async fn push(&self, serial: &str, data: &[u8], path: &str, mode: u32) -> Result<()> {
        let mut stream = self.open(serial, "sync:").await?;
        let target = format!("{path},{mode}");
        sync_frame(&mut stream, b"SEND", target.as_bytes()).await?;
        for chunk in data.chunks(64 * 1024) {
            sync_frame(&mut stream, b"DATA", chunk).await?;
        }
        stream.write_all(b"DONE").await.context("The copy to the device stopped")?;
        stream.write_all(&0u32.to_le_bytes()).await.context("The copy to the device stopped")?;
        let mut head = [0u8; 8];
        stream.read_exact(&mut head).await.context("The copy to the device stopped")?;
        if &head[..4] == b"OKAY" {
            return Ok(());
        }
        let len = u32::from_le_bytes(head[4..].try_into().unwrap()).min(4096) as usize;
        let mut reason = vec![0; len];
        stream.read_exact(&mut reason).await.ok();
        Err(Error::new(format!("The device did not take the file: {}", String::from_utf8_lossy(&reason))))
    }

    /// Pairs with a phone. Returns the phone's lasting wireless name.
    pub async fn pair(&self, address: &str, password: &str) -> Result<Option<String>> {
        let answer = self.query(&format!("host:pair:{password}:{address}")).await?;
        if !answer.starts_with("Successfully paired") {
            return Err(Error::new(format!(
                "The phone did not accept the code. Make a new code and scan again. ({})",
                answer.trim()
            )));
        }
        Ok(answer.split_once("[guid=").and_then(|(_, r)| r.split_once(']')).map(|(g, _)| g.to_string()))
    }

    pub async fn connect_wireless(&self, address: &str) -> Result<()> {
        let answer = self.query(&format!("host:connect:{address}")).await?;
        if answer.starts_with("connected to") || answer.starts_with("already connected") {
            Ok(())
        } else {
            Err(Error::new(
                "The phone did not answer. Check that wireless debugging is on and that it is on the same Wi-Fi",
            ))
        }
    }

    pub async fn disconnect(&self, address: &str) -> Result<()> {
        self.query(&format!("host:disconnect:{address}")).await.map(|_| ())
    }

    pub async fn mdns_services(&self) -> Result<Vec<MdnsService>> {
        Ok(parse_mdns(&self.query("host:mdns:services").await?))
    }
}

pub struct DeviceTracker {
    stream: TcpStream,
}

impl DeviceTracker {
    pub async fn next(&mut self) -> Result<Vec<AdbDevice>> {
        Ok(parse_devices(&read_block(&mut self.stream).await?))
    }
}

async fn send<S: AsyncRead + AsyncWrite + Unpin>(stream: &mut S, service: &str) -> Result<()> {
    let message = format!("{:04x}{service}", service.len());
    stream.write_all(message.as_bytes()).await.context("adb closed the connection")?;
    let mut status = [0u8; 4];
    timeout(SHELL_TIMEOUT, stream.read_exact(&mut status))
        .await
        .context("adb took too long to answer")?
        .context("adb closed the connection")?;
    match &status {
        b"OKAY" => Ok(()),
        b"FAIL" => Err(explain(&read_block(stream).await?)),
        _ => Err(Error::new("adb gave an answer that DroidDock does not understand")),
    }
}

/// Turns adb's own error texts into something a person can act on.
fn explain(reason: &str) -> Error {
    if reason.contains("unauthorized") {
        Error::new("The phone has not allowed this computer yet. Unlock it and tap Allow")
    } else if reason.contains("not found") || reason.contains("offline") {
        Error::new("The device is no longer connected")
    } else {
        Error::new(format!("adb could not do that ({})", reason.trim()))
    }
}

async fn read_block<S: AsyncRead + Unpin>(stream: &mut S) -> Result<String> {
    let mut len = [0u8; 4];
    stream.read_exact(&mut len).await.context("adb closed the connection")?;
    let len = std::str::from_utf8(&len)
        .ok()
        .and_then(|s| usize::from_str_radix(s, 16).ok())
        .context("adb gave an answer that DroidDock does not understand")?;
    let mut body = vec![0; len];
    stream.read_exact(&mut body).await.context("adb closed the connection")?;
    Ok(String::from_utf8_lossy(&body).into_owned())
}

async fn read_shell_packet<S: AsyncRead + Unpin>(stream: &mut S) -> Result<Option<(u8, Vec<u8>)>> {
    let mut head = [0u8; 5];
    match stream.read_exact(&mut head).await {
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(e) => return Err(e).context("The device disconnected"),
    }
    let len = u32::from_le_bytes(head[1..].try_into().unwrap()) as usize;
    if len > 16 * 1024 * 1024 {
        return Err(Error::new("The device sent an answer that DroidDock does not understand"));
    }
    let mut data = vec![0; len];
    stream.read_exact(&mut data).await.context("The device disconnected")?;
    Ok(Some((head[0], data)))
}

async fn sync_frame(stream: &mut TcpStream, id: &[u8; 4], data: &[u8]) -> Result<()> {
    let mut frame = Vec::with_capacity(8 + data.len());
    frame.extend(id);
    frame.extend((data.len() as u32).to_le_bytes());
    frame.extend(data);
    stream.write_all(&frame).await.context("The copy to the device stopped")
}

fn parse_devices(text: &str) -> Vec<AdbDevice> {
    text.lines()
        .filter_map(|line| {
            let (serial, state) = line.split_once('\t').or_else(|| line.split_once(' '))?;
            Some(AdbDevice { serial: serial.trim().into(), state: state.trim().into() })
        })
        .collect()
}

fn parse_mdns(text: &str) -> Vec<MdnsService> {
    text.lines()
        .filter_map(|line| {
            let mut parts = line.split('\t');
            Some(MdnsService {
                name: parts.next()?.trim().into(),
                kind: parts.next()?.trim().trim_end_matches('.').into(),
                address: parts.next()?.trim().into(),
            })
        })
        .collect()
}

/// Makes any text safe to use as one word in a command on the device.
pub fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_device_list() {
        let list = parse_devices("emulator-5554\tdevice\nR58M\tunauthorized\n192.168.1.5:4242\toffline\n");
        assert_eq!(list.len(), 3);
        assert!(list[0].is_ready() && list[0].is_emulator());
        assert_eq!(list[0].console_port(), Some(5554));
        assert!(!list[1].is_ready() && !list[1].is_wireless());
        assert!(list[2].is_wireless());
    }

    #[test]
    fn reads_wifi_services() {
        let list = parse_mdns("droiddock-x1\t_adb-tls-pairing._tcp.\t192.168.1.5:37219\n");
        assert_eq!(list[0].name, "droiddock-x1");
        assert_eq!(list[0].kind, "_adb-tls-pairing._tcp");
        assert_eq!(list[0].address, "192.168.1.5:37219");
    }

    #[test]
    fn quotes_text_for_the_device() {
        assert_eq!(quote("it's; rm -rf /"), r"'it'\''s; rm -rf /'");
    }
}
