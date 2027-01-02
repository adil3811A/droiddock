//! The little that DroidDock needs to know about H.264 video: how to split a
//! stream into its parts and how to name its flavour.

/// Splits a stream at its start codes (00 00 01).
pub fn units(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = vec![];
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i..i + 3] == [0, 0, 1] {
            starts.push(i);
            i += 3;
        } else {
            i += 1;
        }
    }
    starts
        .iter()
        .enumerate()
        .map(|(n, &start)| {
            let end = starts.get(n + 1).copied().unwrap_or(data.len());
            let mut unit = &data[start + 3..end];
            // The zero in front of a four-byte start code belongs to the next part.
            while let [rest @ .., 0] = unit {
                unit = rest;
            }
            unit
        })
        .filter(|u| !u.is_empty())
        .collect()
}

pub fn kind(unit: &[u8]) -> u8 {
    unit[0] & 0x1f
}

pub const SPS: u8 = 7;
pub const PPS: u8 = 8;

/// The name a video decoder wants, such as `avc1.42c01f`.
pub fn codec_name(config: &[u8]) -> Option<String> {
    let sps = units(config).into_iter().find(|u| kind(u) == SPS && u.len() > 3)?;
    Some(format!("avc1.{:02x}{:02x}{:02x}", sps[1], sps[2], sps[3]))
}

/// The settings in the form that MP4 files and video decoders use ("avcC").
pub fn description(config: &[u8]) -> Option<Vec<u8>> {
    let units = units(config);
    let sps: Vec<_> = units.iter().filter(|u| kind(u) == SPS && u.len() > 3).collect();
    let pps: Vec<_> = units.iter().filter(|u| kind(u) == PPS).collect();
    let first = sps.first()?;
    if pps.is_empty() {
        return None;
    }
    // Each part of a picture starts with its length, in four bytes.
    let mut out = vec![1, first[1], first[2], first[3], 0xff];
    for (list, mark) in [(&sps, 0xe0), (&pps, 0)] {
        out.push(mark | list.len() as u8);
        for unit in list {
            out.extend((unit.len() as u16).to_be_bytes());
            out.extend(**unit);
        }
    }
    Some(out)
}

/// A picture with lengths in place of start codes, and without the settings,
/// which the description has.
pub fn with_lengths(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() + 16);
    for unit in units(data).into_iter().filter(|u| !matches!(kind(u), SPS | PPS)) {
        out.extend((unit.len() as u32).to_be_bytes());
        out.extend(unit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn describes_a_stream_the_way_decoders_want_it() {
        let data = [0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x1f, 9, 0, 0, 0, 1, 0x68, 1, 2, 0, 0, 1, 0x65, 7];
        let expected = [1, 0x42, 0xc0, 0x1f, 0xff, 0xe1, 0, 5, 0x67, 0x42, 0xc0, 0x1f, 9, 1, 0, 3, 0x68, 1, 2];
        assert_eq!(description(&data).unwrap(), expected);
        assert_eq!(description(&[0, 0, 1, 0x67, 0x42, 0xc0, 0x1f]), None, "without the picture settings");
        assert_eq!(with_lengths(&data), [0, 0, 0, 2, 0x65, 7]);
    }

    #[test]
    fn splits_a_stream() {
        let data = [0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x1f, 9, 0, 0, 0, 1, 0x68, 1, 2, 0, 0, 1, 0x65, 7];
        let parts = units(&data);
        assert_eq!(parts, [&[0x67, 0x42, 0xc0, 0x1f, 9][..], &[0x68, 1, 2], &[0x65, 7]]);
        assert_eq!(codec_name(&data).unwrap(), "avc1.42c01f");
        assert_eq!(codec_name(&[1, 2, 3]), None);
    }
}
