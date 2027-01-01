//! Mouse and keyboard messages for the live screen, in the form that the
//! scrcpy server (version 5.2) on the device reads.

use serde::Deserialize;

const KEYCODE: u8 = 0;
const TEXT: u8 = 1;
const TOUCH: u8 = 2;
const SCROLL: u8 = 3;
const BACK_OR_SCREEN_ON: u8 = 4;
const SET_CLIPBOARD: u8 = 9;
const ROTATE: u8 = 11;

/// The device takes at most this much text at once as typed text.
const TEXT_LIMIT: usize = 300;
const MOUSE: u64 = u64::MAX;

/// Where on the live screen, with the size of the picture it was clicked on.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Point {
    pub x: u32,
    pub y: u32,
    pub width: u16,
    pub height: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Touch {
    Down,
    Up,
    Move,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Control {
    Touch {
        touch: Touch,
        at: Point,
    },
    Scroll {
        at: Point,
        x: f32,
        y: f32,
    },
    /// A key goes down or up. `meta` holds Shift, Ctrl and so on.
    Key {
        down: bool,
        code: u32,
        #[serde(default)]
        repeat: u32,
        #[serde(default)]
        meta: u32,
    },
    Text {
        text: String,
    },
    /// Puts text on the device's clipboard and pastes it.
    Paste {
        text: String,
    },
    Back,
    Rotate,
}

impl Control {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = vec![];
        match self {
            Control::Touch { touch, at } => {
                let (action, pressure) = match touch {
                    Touch::Down => (0u8, u16::MAX),
                    Touch::Up => (1, 0),
                    Touch::Move => (2, u16::MAX),
                };
                out.extend([TOUCH, action]);
                out.extend(MOUSE.to_be_bytes());
                point(&mut out, at);
                out.extend(pressure.to_be_bytes());
                let primary = 1u32.to_be_bytes();
                let none = 0u32.to_be_bytes();
                out.extend(if *touch == Touch::Move { none } else { primary });
                out.extend(if *touch == Touch::Up { none } else { primary });
            }
            Control::Scroll { at, x, y } => {
                out.push(SCROLL);
                point(&mut out, at);
                for v in [x, y] {
                    let fixed = (v.clamp(-16.0, 16.0) / 16.0 * 32768.0).min(32767.0) as i16;
                    out.extend(fixed.to_be_bytes());
                }
                out.extend(0u32.to_be_bytes());
            }
            Control::Key { down, code, repeat, meta } => {
                out.extend([KEYCODE, u8::from(!down)]);
                for v in [code, repeat, meta] {
                    out.extend(v.to_be_bytes());
                }
            }
            // Plain keyboard letters are typed. Anything else, such as Hindi,
            // has no key on the device, so it goes in by pasting.
            Control::Text { text } if text.is_ascii() && text.len() <= TEXT_LIMIT => {
                out.push(TEXT);
                string(&mut out, text);
            }
            Control::Text { text } | Control::Paste { text } => {
                out.push(SET_CLIPBOARD);
                out.extend(0u64.to_be_bytes());
                out.push(1);
                string(&mut out, text);
            }
            Control::Back => {
                out.extend([BACK_OR_SCREEN_ON, 0, BACK_OR_SCREEN_ON, 1]);
            }
            Control::Rotate => out.push(ROTATE),
        }
        out
    }
}

fn point(out: &mut Vec<u8>, at: &Point) {
    out.extend(at.x.to_be_bytes());
    out.extend(at.y.to_be_bytes());
    out.extend(at.width.to_be_bytes());
    out.extend(at.height.to_be_bytes());
}

fn string(out: &mut Vec<u8>, text: &str) {
    const LIMIT: usize = (1 << 18) - 14;
    let mut end = text.len().min(LIMIT);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    out.extend((end as u32).to_be_bytes());
    out.extend(&text.as_bytes()[..end]);
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: Point = Point { x: 100, y: 200, width: 1080, height: 1920 };

    // The expected bytes follow scrcpy's own tests for the same messages.
    #[test]
    fn touch_has_the_form_the_device_expects() {
        let bytes = Control::Touch { touch: Touch::Down, at: AT }.to_bytes();
        let expected = [
            2, 0, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0, 0, 100, 0, 0, 0, 200, 0x04, 0x38, 0x07, 0x80,
            0xff, 0xff, 0, 0, 0, 1, 0, 0, 0, 1,
        ];
        assert_eq!(bytes, expected);
        let up = Control::Touch { touch: Touch::Up, at: AT }.to_bytes();
        assert_eq!((up[1], &up[22..24], &up[28..]), (1, &[0, 0][..], &[0, 0, 0, 0][..]));
    }

    #[test]
    fn scroll_has_the_form_the_device_expects() {
        let bytes = Control::Scroll { at: AT, x: 16.0, y: -16.0 }.to_bytes();
        assert_eq!(bytes.len(), 21);
        assert_eq!(bytes[13..17], [0x7f, 0xff, 0x80, 0x00]);
    }

    #[test]
    fn keys_and_text() {
        let enter = Control::Key { down: true, code: 66, repeat: 5, meta: 0x41 }.to_bytes();
        assert_eq!(enter, [0, 0, 0, 0, 0, 66, 0, 0, 0, 5, 0, 0, 0, 0x41]);
        assert_eq!(Control::Text { text: "hi".into() }.to_bytes(), [1, 0, 0, 0, 2, b'h', b'i']);
        assert_eq!(Control::Rotate.to_bytes(), [11]);
        assert_eq!(Control::Back.to_bytes(), [4, 0, 4, 1]);
    }

    #[test]
    fn text_without_keys_is_pasted() {
        let bytes = Control::Text { text: "नमस्ते".into() }.to_bytes();
        assert_eq!(bytes[..10], [9, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(&bytes[14..], "नमस्ते".as_bytes());
    }

    #[test]
    fn long_text_is_cut_between_letters() {
        let bytes = Control::Paste { text: "न".repeat(100_000) }.to_bytes();
        assert!(bytes.len() <= 1 << 18);
        assert!(std::str::from_utf8(&bytes[14..]).is_ok());
    }

    #[test]
    fn reads_messages_from_the_screen() {
        let json = r#"{"type":"touch","touch":"move","at":{"x":1,"y":2,"width":3,"height":4}}"#;
        let message: Control = serde_json::from_str(json).unwrap();
        assert_eq!(message, Control::Touch { touch: Touch::Move, at: Point { x: 1, y: 2, width: 3, height: 4 } });
    }
}
