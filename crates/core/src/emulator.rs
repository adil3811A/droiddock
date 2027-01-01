//! Starts an emulator, and talks to a running one through its own local port.

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::process::Child;
use tokio::sync::oneshot;
use tokio::time::timeout;

use crate::avd::Avd;
use crate::error::{Context, Error, Result};
use crate::sdk::Sdk;

/// The emulator program's options. Its screen is shown inside DroidDock, so
/// it opens no window of its own.
pub fn arguments(avd: &Avd) -> Vec<String> {
    let mut args: Vec<String> = ["-avd", &avd.id, "-no-window", "-no-boot-anim"].map(Into::into).into();
    if !avd.quick_start {
        args.push("-no-snapshot".into());
    }
    args
}

pub struct Running {
    child: Child,
    output: tokio::task::JoinHandle<Vec<String>>,
}

/// An emulator that stays on after this program ends. The terminal command
/// uses this.
pub struct Left {
    child: Child,
    output: PathBuf,
}

pub fn start_and_leave(sdk: &Sdk, avd: &Avd) -> Result<Left> {
    const FAILED: &str = "The emulator could not be started";
    let mut command = prepare(sdk, avd)?;
    #[cfg(unix)]
    command.process_group(0); // Ctrl+C in the terminal does not reach it
                              // A file, because nobody is left to read a pipe later.
    let output = avd.dir.join("droiddock-output.txt");
    let file = std::fs::File::create(&output).context(FAILED)?;
    let copy = file.try_clone().context(FAILED)?;
    let child = command.stdout(file).stderr(copy).spawn().context(FAILED)?;
    Ok(Left { child, output })
}

impl Left {
    /// Why it stopped, if it did.
    pub fn stopped(&mut self) -> Option<Error> {
        self.child.try_wait().ok()??;
        let text = std::fs::read(&self.output).unwrap_or_default();
        let lines: Vec<String> = String::from_utf8_lossy(&text).lines().map(|l| l.trim().to_string()).collect();
        Some(explain_failure(&lines[lines.len().saturating_sub(60)..]))
    }
}

fn prepare(sdk: &Sdk, avd: &Avd) -> Result<tokio::process::Command> {
    let program = sdk.emulator().context("The Android Emulator is not installed yet")?;
    if !avd.image_dir.is_empty() && !sdk.root.join(&avd.image_dir).is_dir() {
        return Err(Error::new(format!(
            "Android {} is missing on this computer. Create the emulator again to download it",
            avd.android()
        )));
    }
    let mut command = crate::process::command(&program);
    command.args(arguments(avd)).env("ANDROID_HOME", &sdk.root).env("ANDROID_SDK_ROOT", &sdk.root);
    command.env("ANDROID_AVD_HOME", &avd.home);
    // DroidDock's own window does without 3D graphics on some computers. The
    // emulator should not.
    if std::env::var("GALLIUM_DRIVER").is_ok_and(|d| d == "softpipe") {
        command.env_remove("GALLIUM_DRIVER");
    }
    Ok(command)
}

impl Running {
    pub fn start(sdk: &Sdk, avd: &Avd) -> Result<Self> {
        let mut command = prepare(sdk, avd)?;
        let mut child = command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("The emulator could not be started")?;
        let out = BufReader::new(child.stdout.take().expect("piped"));
        let err = BufReader::new(child.stderr.take().expect("piped"));
        // Keep the last lines: they say why, if it stops.
        let output = tokio::spawn(async move {
            let (a, b) = tokio::join!(last_lines(out), last_lines(err));
            a.into_iter().chain(b).collect()
        });
        Ok(Running { child, output })
    }

    /// Waits until the emulator program ends. Gives a reason if it failed.
    /// Ends it at once when told to, which is only for one that is starting.
    pub async fn wait(mut self, end: oneshot::Receiver<()>) -> Option<Error> {
        let status = tokio::select! {
            status = self.child.wait() => status,
            Ok(()) = end => {
                end_process(&mut self.child).await;
                return None;
            }
        };
        let lines = timeout(Duration::from_secs(2), self.output).await.ok().and_then(|r| r.ok()).unwrap_or_default();
        match status {
            Ok(s) if s.success() => None,
            _ => Some(explain_failure(&lines)),
        }
    }
}

async fn end_process(child: &mut Child) {
    // On Windows the program that was started has a child that does the work.
    if let (true, Some(id)) = (cfg!(windows), child.id()) {
        crate::process::command("taskkill").args(["/T", "/F", "/PID", &id.to_string()]).status().await.ok();
    }
    child.kill().await.ok();
}

/// The console of a running emulator, found by asking each one for its name.
/// This works before Android itself answers.
pub async fn find_console(ports: impl IntoIterator<Item = u16>, avd: &Avd) -> Option<Console> {
    for port in ports {
        let Ok(mut console) = Console::open(port).await else { continue };
        let name = console.run("avd name").await.unwrap_or_default();
        if name.lines().any(|l| l.trim() == avd.id) {
            return Some(console);
        }
    }
    None
}

async fn last_lines(mut reader: impl AsyncBufReadExt + Unpin) -> Vec<String> {
    let mut lines = std::collections::VecDeque::new();
    let mut line = vec![];
    while reader.read_until(b'\n', &mut line).await.is_ok_and(|n| n > 0) {
        if lines.len() == 60 {
            lines.pop_front();
        }
        lines.push_back(String::from_utf8_lossy(&line).trim().to_string());
        line.clear();
    }
    lines.into()
}

/// Puts the emulator's own error output into plain words.
fn explain_failure(lines: &[String]) -> Error {
    let all = lines.join("\n").to_lowercase();
    let has = |words: &str| all.contains(words);
    if has("/dev/kvm") && has("permission") {
        return Error::new(
            "Linux does not let you use its virtual machine feature (KVM) yet. Add yourself to the kvm group, sign out and in, and start the emulator again",
        );
    }
    if has("kvm is not installed")
        || has("/dev/kvm is not found")
        || has("requires hardware acceleration")
        || has("hypervisor")
    {
        return Error::new(
            "This computer's virtualization is switched off or missing, and the emulator needs it. Turn it on in the BIOS settings, or use a physical phone",
        );
    }
    if has("not enough disk space") || has("no space left") {
        return Error::new("There is not enough free disk space to start the emulator. Free some space and try again");
    }
    if has("running multiple emulators with the same avd") {
        return Error::new("This emulator is already running");
    }
    if has("cannot find avd system path") || has("broken avd system path") || has("system image") {
        return Error::new("The emulator's Android files are missing. Create the emulator again to download them");
    }
    let last =
        lines.iter().rev().find(|l| l.to_lowercase().contains("error") || l.contains("FATAL") || l.contains("PANIC"));
    Error::new(match last.or(lines.last()) {
        Some(line) if !line.is_empty() => format!("The emulator stopped while starting: {line}"),
        _ => "The emulator stopped while starting".into(),
    })
}

/// The command port of a running emulator. It answers only on this computer.
pub struct Console {
    stream: TcpStream,
}

impl Console {
    pub async fn open(port: u16) -> Result<Self> {
        let token = dirs::home_dir().map(|h| h.join(".emulator_console_auth_token"));
        let token = token.and_then(|t| std::fs::read_to_string(t).ok()).unwrap_or_default();
        Self::open_with(port, token.trim()).await
    }

    async fn open_with(port: u16, token: &str) -> Result<Self> {
        let stream = timeout(Duration::from_secs(3), TcpStream::connect(("127.0.0.1", port)))
            .await
            .context("The emulator is not answering")?
            .context("The emulator is not answering")?;
        let mut console = Console { stream };
        console.answer().await?;
        if !token.is_empty() {
            console.run(&format!("auth {token}")).await?;
        }
        Ok(console)
    }

    pub async fn run(&mut self, command: &str) -> Result<String> {
        self.stream.write_all(format!("{command}\r\n").as_bytes()).await.context("The emulator is not answering")?;
        self.answer().await
    }

    /// Reads up to the line `OK`, or the line that starts with `KO`.
    async fn answer(&mut self) -> Result<String> {
        let read = async {
            let mut text = Vec::new();
            let mut buffer = [0u8; 1024];
            loop {
                let n = self.stream.read(&mut buffer).await.context("The emulator is not answering")?;
                if n == 0 {
                    return Err(Error::new("The emulator closed the connection"));
                }
                text.extend(&buffer[..n]);
                let so_far = String::from_utf8_lossy(&text).replace('\r', "");
                if !so_far.ends_with('\n') {
                    continue;
                }
                if let Some(reason) = so_far.lines().find_map(|l| l.strip_prefix("KO")) {
                    return Err(Error::new(format!("The emulator refused{reason}")));
                }
                if so_far.lines().any(|l| l == "OK") {
                    return Ok(so_far.lines().take_while(|l| *l != "OK").collect::<Vec<_>>().join("\n"));
                }
            }
        };
        timeout(Duration::from_secs(5), read).await.context("The emulator is not answering")?
    }

    /// Shuts the emulator down. It saves its state first if quick start is on.
    pub async fn kill(mut self) -> Result<()> {
        // The connection may close before an answer comes, which is fine.
        self.stream.write_all(b"kill\r\n").await.context("The emulator is not answering")?;
        timeout(Duration::from_secs(5), self.answer()).await.ok();
        Ok(())
    }

    pub async fn set_location(&mut self, latitude: f64, longitude: f64) -> Result<()> {
        // The emulator wants the longitude first.
        self.run(&format!("geo fix {longitude:.6} {latitude:.6}")).await.map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::net::TcpListener;

    fn avd(quick_start: bool) -> Avd {
        Avd {
            id: "Test".into(),
            name: "Test".into(),
            model: "Phone".into(),
            api: Some(35),
            quick_start,
            dir: "/tmp/Test.avd".into(),
            image_dir: String::new(),
            home: "/tmp".into(),
        }
    }

    #[test]
    fn starts_fresh_unless_quick_start_is_on() {
        assert!(arguments(&avd(false)).contains(&"-no-snapshot".to_string()));
        assert!(!arguments(&avd(true)).iter().any(|a| a.contains("snapshot")));
        assert!(arguments(&avd(true)).contains(&"-no-window".to_string()));
    }

    #[test]
    fn says_what_to_do_when_virtualization_is_missing() {
        let lines = [
            "ERROR | x86_64 emulation currently requires hardware acceleration!",
            "CPU acceleration status: /dev/kvm is not found",
        ];
        let text = explain_failure(&lines.map(String::from)).to_string();
        assert!(text.contains("use a physical phone"), "{text}");
        let lines = ["This user doesn't have permissions to use KVM (/dev/kvm)."];
        assert!(explain_failure(&lines.map(String::from)).to_string().contains("kvm group"));
    }

    #[tokio::test]
    async fn speaks_to_the_console() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = tokio::spawn(async move {
            let (mut s, _) = listener.accept().await.unwrap();
            s.write_all(b"Android Console: Authentication required\r\nOK\r\n").await.unwrap();
            let mut lines = vec![];
            let (r, mut w) = s.split();
            let mut r = BufReader::new(r).lines();
            while let Ok(Some(line)) = r.next_line().await {
                let bad = line.contains("999");
                lines.push(line);
                w.write_all(if bad { b"KO: wrong place\r\n" } else { b"OK\r\n" }).await.unwrap();
            }
            lines
        });
        let mut console = Console::open_with(port, "secret").await.unwrap();
        console.set_location(19.076, 72.8777).await.unwrap();
        assert!(console.set_location(999.0, 0.0).await.unwrap_err().to_string().contains("wrong place"));
        drop(console);
        assert_eq!(server.await.unwrap()[..2], ["auth secret", "geo fix 72.877700 19.076000"]);
    }
}
