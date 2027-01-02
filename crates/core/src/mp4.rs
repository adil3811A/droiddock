//! Writes a screen recording as an ordinary MP4 file that any player opens.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::error::{Context, Error, Result};
use crate::h264;

/// Ticks for each second. The device counts in millionths of a second.
const TIMESCALE: u32 = 90_000;

pub struct Recorder {
    path: PathBuf,
    file: BufWriter<File>,
    size: (u32, u32),
    config: Vec<u8>,
    data_start: u64,
    position: u64,
    frames: Vec<Frame>,
}

struct Frame {
    offset: u64,
    size: u32,
    time: u64,
    key: bool,
}

const UNSAVED: &str = "The recording could not be saved. Check that there is free disk space";

impl Recorder {
    pub fn create(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).context(UNSAVED)?;
        }
        let mut file = BufWriter::new(File::create(path).context(UNSAVED)?);
        let mut head = vec![];
        boxed(&mut head, b"ftyp", |b| b.extend(b"isom\0\0\x02\0isomiso2avc1mp41"));
        // The size of the video part is filled in at the end.
        head.extend([0, 0, 0, 1]);
        head.extend(b"mdat");
        head.extend([0; 8]);
        file.write_all(&head).context(UNSAVED)?;
        let position = head.len() as u64;
        Ok(Recorder {
            path: path.into(),
            file,
            size: (0, 0),
            config: vec![],
            data_start: position,
            position,
            frames: vec![],
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn set_size(&mut self, width: u32, height: u32) {
        if self.frames.is_empty() {
            self.size = (width, height);
        }
    }

    pub fn set_config(&mut self, config: &[u8]) {
        if self.frames.is_empty() {
            self.config = config.to_vec();
        }
    }

    pub fn add(&mut self, time: u64, key: bool, data: &[u8]) -> Result<()> {
        if self.frames.is_empty() && !key {
            return Ok(());
        }
        let mut sample = Vec::with_capacity(data.len() + 16);
        for unit in h264::units(data).into_iter().filter(|u| !matches!(h264::kind(u), h264::SPS | h264::PPS)) {
            sample.extend((unit.len() as u32).to_be_bytes());
            sample.extend(unit);
        }
        if sample.is_empty() {
            return Ok(());
        }
        self.file.write_all(&sample).context(UNSAVED)?;
        self.frames.push(Frame { offset: self.position, size: sample.len() as u32, time, key });
        self.position += sample.len() as u64;
        Ok(())
    }

    /// Completes the file. `end` is how long the recording ran, in millionths
    /// of a second, because a still screen sends no new pictures.
    pub fn finish(mut self, end: u64) -> Result<PathBuf> {
        if self.frames.is_empty() {
            drop(self.file);
            std::fs::remove_file(&self.path).ok();
            return Err(Error::new("The recording was too short, so nothing was saved"));
        }
        let index = self.index(end)?;
        self.file.write_all(&index).context(UNSAVED)?;
        self.file.seek(SeekFrom::Start(self.data_start - 8)).context(UNSAVED)?;
        let size = self.position - self.data_start + 16;
        self.file.write_all(&size.to_be_bytes()).context(UNSAVED)?;
        self.file.flush().context(UNSAVED)?;
        Ok(self.path)
    }

    fn index(&self, end: u64) -> Result<Vec<u8>> {
        let units = h264::units(&self.config);
        let find = |kind| units.iter().find(|u| h264::kind(u) == kind).copied();
        let (sps, pps) = find(h264::SPS).zip(find(h264::PPS)).context("The recording could not be completed")?;
        let first = self.frames[0].time;
        let ticks = |micros: u64| micros * u64::from(TIMESCALE) / 1_000_000;
        let mut times: Vec<u64> = self.frames.iter().map(|f| ticks(f.time.saturating_sub(first))).collect();
        times.push(ticks(end).max(times.last().unwrap() + 1));
        let lengths: Vec<u32> = times.windows(2).map(|w| w[1].saturating_sub(w[0]) as u32).collect();
        let duration = lengths.iter().map(|&l| u64::from(l)).sum::<u64>() as u32;
        let (width, height) = self.size;
        let count = self.frames.len() as u32;

        let mut out = vec![];
        boxed(&mut out, b"moov", |b| {
            boxed(b, b"mvhd", |b| {
                put(b, &[0, 0, 0, TIMESCALE, duration, 0x0001_0000, 0x0100_0000, 0, 0]);
                put(b, &MATRIX);
                put(b, &[0, 0, 0, 0, 0, 0, 2]);
            });
            boxed(b, b"trak", |b| {
                boxed(b, b"tkhd", |b| {
                    put(b, &[3, 0, 0, 1, 0, duration, 0, 0, 0, 0]);
                    put(b, &MATRIX);
                    put(b, &[width << 16, height << 16]);
                });
                boxed(b, b"mdia", |b| {
                    boxed(b, b"mdhd", |b| put(b, &[0, 0, 0, TIMESCALE, duration, 0x55c4_0000]));
                    boxed(b, b"hdlr", |b| {
                        put(b, &[0, 0]);
                        b.extend(b"vide");
                        put(b, &[0, 0, 0]);
                        b.extend(b"Screen\0");
                    });
                    boxed(b, b"minf", |b| {
                        boxed(b, b"vmhd", |b| put(b, &[1, 0, 0]));
                        boxed(b, b"dinf", |b| {
                            boxed(b, b"dref", |b| {
                                put(b, &[0, 1]);
                                boxed(b, b"url ", |b| put(b, &[1]));
                            })
                        });
                        boxed(b, b"stbl", |b| {
                            boxed(b, b"stsd", |b| {
                                put(b, &[0, 1]);
                                boxed(b, b"avc1", |b| {
                                    put(b, &[0, 1, 0, 0, 0, 0, width << 16 | height, 0x0048_0000, 0x0048_0000, 0]);
                                    b.extend(1u16.to_be_bytes());
                                    b.extend([0; 32]);
                                    b.extend([0, 24, 0xff, 0xff]);
                                    boxed(b, b"avcC", |b| {
                                        b.extend([1, sps[1], sps[2], sps[3], 0xff, 0xe1]);
                                        b.extend((sps.len() as u16).to_be_bytes());
                                        b.extend(sps);
                                        b.push(1);
                                        b.extend((pps.len() as u16).to_be_bytes());
                                        b.extend(pps);
                                    });
                                });
                            });
                            boxed(b, b"stts", |b| {
                                put(b, &[0, count]);
                                lengths.iter().for_each(|&l| put(b, &[1, l]));
                            });
                            boxed(b, b"stss", |b| {
                                let keys: Vec<u32> =
                                    (1..).zip(&self.frames).filter(|(_, f)| f.key).map(|(n, _)| n).collect();
                                put(b, &[0, keys.len() as u32]);
                                put(b, &keys);
                            });
                            boxed(b, b"stsc", |b| put(b, &[0, 1, 1, 1, 1]));
                            boxed(b, b"stsz", |b| {
                                put(b, &[0, 0, count]);
                                self.frames.iter().for_each(|f| put(b, &[f.size]));
                            });
                            boxed(b, b"co64", |b| {
                                put(b, &[0, count]);
                                self.frames.iter().for_each(|f| b.extend(f.offset.to_be_bytes()));
                            });
                        });
                    });
                });
            });
        });
        Ok(out)
    }
}

const MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

fn put(out: &mut Vec<u8>, values: &[u32]) {
    values.iter().for_each(|v| out.extend(v.to_be_bytes()));
}

fn boxed(out: &mut Vec<u8>, name: &[u8; 4], fill: impl FnOnce(&mut Vec<u8>)) {
    let start = out.len();
    out.extend([0; 4]);
    out.extend(name);
    fill(out);
    let size = (out.len() - start) as u32;
    out[start..start + 4].copy_from_slice(&size.to_be_bytes());
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: [u8; 17] = [0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x1f, 0x11, 0, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80];

    /// Walks the boxes of a file and returns their names.
    fn boxes(data: &[u8]) -> Vec<(String, usize)> {
        let mut list = vec![];
        let mut at = 0;
        while at + 8 <= data.len() {
            let mut size = u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize;
            if size == 1 {
                size = u64::from_be_bytes(data[at + 8..at + 16].try_into().unwrap()) as usize;
            }
            list.push((String::from_utf8_lossy(&data[at + 4..at + 8]).into(), size));
            at += size;
        }
        assert_eq!(at, data.len(), "the boxes fill the file exactly");
        list
    }

    #[test]
    fn writes_a_complete_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/screen.mp4");
        let mut recorder = Recorder::create(&path).unwrap();
        recorder.set_size(1080, 2400);
        recorder.set_config(&CONFIG);
        recorder.add(5, false, &[0, 0, 1, 0x41, 1]).unwrap(); // before the first full picture
        recorder.add(1_000_000, true, &[0, 0, 0, 1, 0x65, 1, 2, 3]).unwrap();
        recorder.add(1_033_333, false, &[0, 0, 0, 1, 0x41, 4]).unwrap();
        let saved = recorder.finish(2_000_000).unwrap();
        let data = std::fs::read(saved).unwrap();
        let names: Vec<String> = boxes(&data).into_iter().map(|b| b.0).collect();
        assert_eq!(names, ["ftyp", "mdat", "moov"]);
        let at = data.windows(4).position(|w| w == b"mvhd").unwrap();
        let duration = u32::from_be_bytes(data[at + 20..at + 24].try_into().unwrap());
        assert_eq!(duration, 2 * TIMESCALE, "a still screen counts too");
    }

    #[test]
    fn leaves_no_empty_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("screen.mp4");
        assert!(Recorder::create(&path).unwrap().finish(10).is_err());
        assert!(!path.exists());
    }
}
