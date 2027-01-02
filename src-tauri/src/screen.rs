//! Carries the live screen from a device to the window.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use droiddock_core::control::Control;
use droiddock_core::error::{Context, Result};
use droiddock_core::h264;
use droiddock_core::hub::Hub;
use droiddock_core::mirror::{Codec, ControlSender, Options, Packet};
use tauri::ipc::{Channel, InvokeResponseBody};

// The first byte of each message to the window says what follows.
const SIZE: u8 = 0;
const CODEC: u8 = 1;
const FULL: u8 = 2;
const CHANGE: u8 = 3;
const ENDED: u8 = 4;

struct Open {
    task: tauri::async_runtime::JoinHandle<()>,
    control: ControlSender,
}

#[derive(Default)]
pub struct Screens {
    open: Mutex<HashMap<u32, Open>>,
    last: AtomicU32,
}

impl Screens {
    pub async fn open(
        &self,
        hub: &Hub,
        device: &str,
        size: u32,
        fps: u32,
        codec: Codec,
        to: Channel<InvokeResponseBody>,
    ) -> Result<u32> {
        let mut mirror = hub.mirror(device, &Options::live(size, fps, codec)).await?;
        let control = mirror.control().cloned().context("The device does not take clicks")?;
        let task = tauri::async_runtime::spawn(async move {
            let mut packer = Packer::new(codec);
            loop {
                let message = match mirror.next().await {
                    Ok(packet) => packer.pack(packet),
                    Err(_) => vec![vec![ENDED]],
                };
                for bytes in message {
                    let last = bytes[0] == ENDED;
                    if to.send(InvokeResponseBody::Raw(bytes)).is_err() || last {
                        return;
                    }
                }
            }
        });
        let id = self.last.fetch_add(1, Ordering::Relaxed) + 1;
        self.lock().insert(id, Open { task, control });
        Ok(id)
    }

    pub fn close(&self, id: u32) {
        if let Some(open) = self.lock().remove(&id) {
            open.task.abort();
        }
    }

    pub fn close_all(&self) {
        self.lock().drain().for_each(|(_, open)| open.task.abort());
    }

    pub fn control(&self, id: u32, message: &Control) -> Result<()> {
        self.lock().get(&id).context("The live screen is closed")?.control.send(message)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Open>> {
        self.open.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// Puts each part of the video in the form that the window reads.
struct Packer {
    codec: Codec,
}

impl Packer {
    fn new(codec: Codec) -> Self {
        Packer { codec }
    }

    fn pack(&mut self, packet: Packet) -> Vec<Vec<u8>> {
        match packet {
            Packet::Size { width, height } => {
                let mut out = vec![SIZE];
                out.extend(width.to_be_bytes());
                out.extend(height.to_be_bytes());
                let mut all = vec![out];
                if self.codec == Codec::Vp8 {
                    all.push(settings("vp8", &[]));
                }
                all
            }
            Packet::Config(config) => match (h264::codec_name(&config), h264::description(&config)) {
                (Some(name), Some(description)) => vec![settings(&name, &description)],
                _ => vec![],
            },
            Packet::Frame { time, key, data } => {
                let data = if self.codec == Codec::H264 { h264::with_lengths(&data) } else { data };
                let mut out = Vec::with_capacity(9 + data.len());
                out.push(if key { FULL } else { CHANGE });
                out.extend(time.to_be_bytes());
                out.extend(data);
                vec![out]
            }
        }
    }
}

/// The name of the codec, a zero, and then the description for H.264. Some
/// decoders, such as the one on Fedora, do not play H.264 without it.
fn settings(name: &str, description: &[u8]) -> Vec<u8> {
    [&[CODEC], name.as_bytes(), &[0], description].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_h264_to_the_window() {
        let config = vec![0, 0, 1, 0x67, 0x64, 0, 0x28, 1, 0, 0, 1, 0x68, 5];
        let mut packer = Packer::new(Codec::H264);
        assert_eq!(packer.pack(Packet::Size { width: 1, height: 256 }), [[0, 0, 0, 0, 1, 0, 0, 1, 0]]);
        let description = [1, 0x64, 0, 0x28, 0xff, 0xe1, 0, 5, 0x67, 0x64, 0, 0x28, 1, 1, 0, 2, 0x68, 5];
        assert_eq!(packer.pack(Packet::Config(config)), [[&b"\x01avc1.640028\0"[..], &description].concat()]);
        let full = packer.pack(Packet::Frame { time: 7, key: true, data: vec![0, 0, 0, 1, 0x65, 9] });
        assert_eq!(full, [[2, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 0, 2, 0x65, 9]]);
        let change = packer.pack(Packet::Frame { time: 8, key: false, data: vec![0, 0, 1, 0x41] });
        assert_eq!(change, [[3, 0, 0, 0, 0, 0, 0, 0, 8, 0, 0, 0, 1, 0x41]]);
    }

    #[test]
    fn vp8_goes_as_it_is() {
        let mut packer = Packer::new(Codec::Vp8);
        assert_eq!(packer.pack(Packet::Size { width: 1, height: 1 })[1], b"\x01vp8\0");
        let full = packer.pack(Packet::Frame { time: 7, key: true, data: vec![0, 0, 1, 5] });
        assert_eq!(full, [[2, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0, 1, 5]]);
    }
}
