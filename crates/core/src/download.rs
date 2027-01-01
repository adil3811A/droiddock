//! Downloads a package, carries on after an interruption, and refuses a file
//! whose checksum is wrong.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError};
use std::sync::Arc;
use std::time::{Duration, Instant};

use sha1::{Digest, Sha1};
use sha2::Sha256;

use crate::error::{Context, Error, Result};

/// Lets another part of the app stop a download.
#[derive(Debug, Clone, Default)]
pub struct Cancel(Arc<AtomicBool>);

impl Cancel {
    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

pub struct Download<'a> {
    pub url: &'a str,
    pub size: u64,
    /// SHA-1 for Google's files, as Google lists them. SHA-256 for DroidDock's own.
    pub checksum: &'a str,
}

const TRIES: u32 = 5;
/// A connection that sends nothing for this long is gone.
const SILENCE: Duration = Duration::from_secs(30);

/// Downloads into `dir` and returns the checked file. A half-finished file
/// from an earlier try is continued, not started again.
pub fn download(what: &Download, dir: &Path, cancel: &Cancel, mut progress: impl FnMut(u64)) -> Result<PathBuf> {
    fs::create_dir_all(dir).context("The download folder could not be made")?;
    let name = what.url.rsplit('/').next().filter(|n| !n.is_empty()).unwrap_or("download");
    let done = dir.join(name);
    if done.is_file() && matches_checksum(&done, what.checksum)? {
        progress(what.size);
        return Ok(done);
    }
    let part = dir.join(format!("{name}.{}.part", &what.checksum[..what.checksum.len().min(8)]));
    let mut tries = 0;
    loop {
        let before = part.metadata().map_or(0, |m| m.len());
        match fetch(what, &part, cancel, &mut progress) {
            Ok(()) => break,
            Err(e) if cancel.is_cancelled() => return Err(e),
            Err(e) => {
                let moved = part.metadata().map_or(0, |m| m.len()) > before;
                tries = if moved { 1 } else { tries + 1 };
                if tries >= TRIES {
                    return Err(e);
                }
                std::thread::sleep(Duration::from_millis(400) * tries);
            }
        }
    }
    if !matches_checksum(&part, what.checksum)? {
        fs::remove_file(&part).ok();
        return Err(Error::new("The downloaded file was damaged, so it was thrown away. Try the download again"));
    }
    fs::rename(&part, &done).context("The downloaded file could not be saved")?;
    Ok(done)
}

fn fetch(what: &Download, part: &Path, cancel: &Cancel, progress: &mut impl FnMut(u64)) -> Result<()> {
    let mut have = part.metadata().map_or(0, |m| m.len());
    if what.size > 0 && have > what.size {
        fs::remove_file(part).ok();
        have = 0;
    }
    if what.size > 0 && have == what.size {
        return Ok(());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .build()
        .into();
    let mut request = agent.get(what.url);
    if have > 0 {
        request = request.header("Range", format!("bytes={have}-"));
    }
    let response =
        request.call().context("The download did not start. Check your internet connection and try again")?;
    // A server that ignores the range sends the whole file from the start.
    let continues = response.status() == 206;
    if !continues {
        have = 0;
    }
    let mut file = OpenOptions::new()
        .create(true)
        .write(true)
        .append(continues)
        .truncate(!continues)
        .open(part)
        .context("The download could not be saved. Check that there is free disk space")?;
    let parts = read_aside(response.into_body().into_reader());
    let mut heard = Instant::now();
    progress(have);
    loop {
        if cancel.is_cancelled() {
            return Err(Error::new("The download was stopped. It continues from here next time"));
        }
        let part = match parts.recv_timeout(Duration::from_millis(200)) {
            Ok(part) => part.context("The download was interrupted. Try again to continue it")?,
            Err(RecvTimeoutError::Timeout) if heard.elapsed() < SILENCE => continue,
            Err(RecvTimeoutError::Timeout) => {
                return Err(Error::new("The download stands still. Check your internet connection and try again"));
            }
            Err(RecvTimeoutError::Disconnected) => break,
        };
        heard = Instant::now();
        file.write_all(&part).context("The download could not be saved. Check that there is free disk space")?;
        have += part.len() as u64;
        progress(have);
    }
    if what.size > 0 && have < what.size {
        return Err(Error::new("The download was interrupted. Try again to continue it"));
    }
    Ok(())
}

/// Reads on a thread of its own. A read from a dead connection can wait for
/// ever, and the download still has to notice that, or be stopped.
fn read_aside(mut body: impl Read + Send + 'static) -> Receiver<std::io::Result<Vec<u8>>> {
    let (sender, parts) = sync_channel(4);
    std::thread::spawn(move || {
        let mut buffer = vec![0u8; 128 * 1024];
        loop {
            let part = body.read(&mut buffer).map(|n| buffer[..n].to_vec());
            let last = !matches!(&part, Ok(p) if !p.is_empty());
            if last && part.is_ok() || sender.send(part).is_err() || last {
                return;
            }
        }
    });
    parts
}

fn matches_checksum(file: &Path, checksum: &str) -> Result<bool> {
    // The length says which kind it is.
    let found = match checksum.len() {
        64 => hash_file::<Sha256>(file)?,
        _ => hash_file::<Sha1>(file)?,
    };
    Ok(found.eq_ignore_ascii_case(checksum))
}

fn hash_file<H: Digest>(file: &Path) -> Result<String> {
    let mut file = File::open(file).context("The downloaded file could not be read")?;
    let mut hash = H::new();
    let mut buffer = vec![0u8; 256 * 1024];
    loop {
        let n = file.read(&mut buffer).context("The downloaded file could not be read")?;
        if n == 0 {
            return Ok(hex(&hash.finalize()));
        }
        hash.update(&buffer[..n]);
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    /// A small web server that drops the connection halfway on the first try.
    fn flaky_server(body: Vec<u8>, drops: usize) -> (String, std::thread::JoinHandle<Vec<Option<u64>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/tool.zip", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut ranges = vec![];
            for turn in 0..=drops {
                let (mut stream, _) = listener.accept().unwrap();
                let mut from = None;
                for line in BufReader::new(stream.try_clone().unwrap()).lines() {
                    let line = line.unwrap().to_ascii_lowercase();
                    if let Some(range) = line.strip_prefix("range: bytes=") {
                        from = range.trim_end_matches('-').parse().ok();
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                ranges.push(from);
                let start = from.unwrap_or(0) as usize;
                let status = if from.is_some() { "206 Partial Content" } else { "200 OK" };
                let rest = &body[start..];
                write!(stream, "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", rest.len())
                    .unwrap();
                let send = if turn < drops { rest.len() / 2 } else { rest.len() };
                stream.write_all(&rest[..send]).unwrap();
            }
            ranges
        });
        (url, handle)
    }

    fn sha(data: &[u8]) -> String {
        hex(&Sha1::digest(data))
    }

    #[test]
    fn continues_after_an_interruption() {
        let body: Vec<u8> = (0..1_000_000u32).map(|i| (i % 251) as u8).collect();
        let sum = sha(&body);
        let (url, server) = flaky_server(body.clone(), 1);
        let dir = tempfile::tempdir().unwrap();
        let what = Download { url: &url, size: body.len() as u64, checksum: &sum };
        let mut last = 0;
        let file = download(&what, dir.path(), &Cancel::default(), |n| last = n).unwrap();
        assert_eq!(fs::read(file).unwrap(), body);
        assert_eq!(last, body.len() as u64);
        let ranges = server.join().unwrap();
        assert_eq!(ranges[0], None);
        assert!(ranges[1].unwrap() > 0, "the second try should not start from zero");
    }

    #[test]
    fn throws_away_a_damaged_file() {
        let (url, server) = flaky_server(b"not what was promised".to_vec(), 0);
        let dir = tempfile::tempdir().unwrap();
        let what = Download { url: &url, size: 21, checksum: &sha(b"the real file") };
        let error = download(&what, dir.path(), &Cancel::default(), |_| {}).unwrap_err();
        assert!(error.to_string().contains("damaged"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        server.join().unwrap();
    }

    #[test]
    fn knows_both_kinds_of_checksum() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a");
        fs::write(&file, b"done").unwrap();
        assert!(matches_checksum(&file, &sha(b"done").to_uppercase()).unwrap());
        assert!(matches_checksum(&file, &hex(&Sha256::digest(b"done"))).unwrap());
        assert!(!matches_checksum(&file, &hex(&Sha256::digest(b"other"))).unwrap());
        assert!(!matches_checksum(&file, "").unwrap());
    }

    #[test]
    fn uses_a_finished_download_again() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("tool.zip"), b"done").unwrap();
        let what = Download { url: "http://127.0.0.1:1/tool.zip", size: 4, checksum: &sha(b"done") };
        assert!(download(&what, dir.path(), &Cancel::default(), |_| {}).is_ok());
    }

    #[test]
    fn can_be_stopped_while_the_connection_is_silent() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file.zip", listener.local_addr().unwrap());
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nhalf").unwrap();
            std::thread::sleep(Duration::from_secs(3)); // and then nothing
        });
        let (dir, cancel) = (tempfile::tempdir().unwrap(), Cancel::default());
        let stop = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            stop.cancel();
        });
        let start = Instant::now();
        let what = Download { url: &url, size: 100, checksum: "00000000" };
        let error = download(&what, dir.path(), &cancel, |_| {}).unwrap_err();
        assert!(error.to_string().contains("was stopped"), "{error}");
        assert!(start.elapsed() < Duration::from_secs(2));
        server.join().unwrap();
    }
}
