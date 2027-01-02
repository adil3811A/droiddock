//! Video for the pretend live screen.

#[derive(Debug, Clone)]
pub struct Frame {
    pub key: bool,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone)]
pub struct Video {
    pub vp8: bool,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    /// Starts again at the end, as long as somebody watches.
    pub repeat: bool,
    pub config: Vec<u8>,
    pub frames: Vec<Frame>,
    /// Sends nothing until the screen is touched, and then just one picture,
    /// as a phone does while nothing moves. Picture 0 and the last take turns.
    pub still: bool,
}

impl Video {
    pub(crate) fn codec_id(&self) -> u32 {
        if self.vp8 {
            0x0076_7038
        } else {
            0x6832_3634
        }
    }

    /// A few bytes in the right form, for tests that only follow the data.
    pub fn tiny() -> Self {
        Video {
            vp8: false,
            width: 1080,
            height: 2400,
            fps: 30,
            repeat: false,
            still: false,
            config: vec![0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x1f, 0x11, 0, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80],
            frames: (0..6u8)
                .map(|n| Frame { key: n == 0, data: vec![0, 0, 0, 1, if n == 0 { 0x65 } else { 0x41 }, n + 1, 7] })
                .collect(),
        }
    }

    /// Reads a raw H.264 file, as `ffmpeg -f h264` writes it.
    pub fn from_h264(data: &[u8], width: u32, height: u32, fps: u32) -> Self {
        let mut starts: Vec<usize> =
            data.windows(3).enumerate().filter(|(_, w)| w == &[0, 0, 1]).map(|(i, _)| i).collect();
        starts.push(data.len());
        let mut config = vec![];
        let mut frames: Vec<Frame> = vec![];
        let mut waiting = vec![];
        for pair in starts.windows(2) {
            let unit = &data[pair[0]..pair[1]];
            let (kind, first_part) = (unit[3] & 0x1f, unit.get(4).is_some_and(|b| b & 0x80 != 0));
            match kind {
                7 | 8 if frames.is_empty() => config.extend(unit),
                7 | 8 => {}
                1 | 5 if first_part => {
                    let mut data = std::mem::take(&mut waiting);
                    data.extend(unit);
                    frames.push(Frame { key: kind == 5, data });
                }
                1 | 5 => {
                    if let Some(frame) = frames.last_mut() {
                        frame.data.extend(unit);
                    }
                }
                _ => waiting.extend(unit),
            }
        }
        Video { vp8: false, width, height, fps, repeat: true, still: false, config, frames }
    }

    /// Reads VP8 in an IVF file, as `ffmpeg -f ivf` writes it.
    pub fn from_ivf(data: &[u8], fps: u32) -> Self {
        let word = |at: usize| u32::from_le_bytes(data[at..at + 4].try_into().unwrap());
        let (width, height) = (word(12) & 0xffff, word(12) >> 16);
        let mut frames = vec![];
        let mut at = 32;
        while at + 12 <= data.len() {
            let size = word(at) as usize;
            let frame = data[at + 12..at + 12 + size].to_vec();
            frames.push(Frame { key: frame[0] & 1 == 0, data: frame });
            at += 12 + size;
        }
        Video { vp8: true, width, height, fps, repeat: true, still: false, config: vec![], frames }
    }
}
