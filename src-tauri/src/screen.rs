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
    config: Vec<u8>,
}

impl Packer {
    fn new(codec: Codec) -> Self {
        Packer { codec, config: vec![] }
    }

    fn pack(&mut self, packet: Packet) -> Vec<Vec<u8>> {
        match packet {
            Packet::Size { width, height } => {
                let mut out = vec![SIZE];
                out.extend(width.to_be_bytes());
                out.extend(height.to_be_bytes());
                let mut all = vec![out];
                if self.codec == Codec::Vp8 {
                    all.push(name("vp8"));
                }
                all
            }
            Packet::Config(config) => {
                let message = h264::codec_name(&config).map(|n| name(&n));
                self.config = config;
                message.into_iter().collect()
            }
            Packet::Frame { time, key, data } => {
                let config = if key { std::mem::take(&mut self.config) } else { vec![] };
                if key {
                    // Every full picture carries the settings, so that the
                    // window can start from any of them.
                    self.config.clone_from(&config);
                }
                let mut out = Vec::with_capacity(9 + config.len() + data.len());
                out.push(if key { FULL } else { CHANGE });
                out.extend(time.to_be_bytes());
                out.extend(config);
                out.extend(data);
                vec![out]
            }
        }
    }
}

fn name(codec: &str) -> Vec<u8> {
    let mut out = vec![CODEC];
    out.extend(codec.as_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_full_picture_carries_the_settings() {
        let config = vec![0, 0, 1, 0x67, 0x64, 0, 0x28, 1, 0, 0, 1, 0x68, 5];
        let mut packer = Packer::new(Codec::H264);
        assert_eq!(packer.pack(Packet::Size { width: 1, height: 256 }), [[0, 0, 0, 0, 1, 0, 0, 1, 0]]);
        assert_eq!(packer.pack(Packet::Config(config.clone())), [b"\x01avc1.640028"]);
        for _ in 0..2 {
            let full = packer.pack(Packet::Frame { time: 7, key: true, data: vec![9] }).remove(0);
            assert_eq!(full[..9], [2, 0, 0, 0, 0, 0, 0, 0, 7]);
            assert_eq!(full[9..], [&config[..], &[9]].concat());
        }
        assert_eq!(packer.pack(Packet::Frame { time: 8, key: false, data: vec![1] }), [[3, 0, 0, 0, 0, 0, 0, 0, 8, 1]]);
    }

    #[test]
    fn vp8_needs_no_settings() {
        let mut packer = Packer::new(Codec::Vp8);
        assert_eq!(packer.pack(Packet::Size { width: 1, height: 1 })[1], b"\x01vp8");
    }
}
