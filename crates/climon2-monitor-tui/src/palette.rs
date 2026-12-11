//! The host's colours, as its replies to the colour queries give them
//! (#848; docs/tui/colours.md, "Querying the terminal's colours"): OSC 4
//! for a palette index, OSC 10 for the default foreground and OSC 11 for
//! the default background. Pure: the input router hands each reply over,
//! whenever it arrives. A colour no reply gave stays unknown.

/// A colour as 8-bit red, green and blue.
pub(crate) type Rgb = [u8; 3];

/// Which colour a reply gives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Slot {
    /// A palette index, 0 to 255.
    Index(u8),
    Foreground,
    Background,
}

/// One colour a host reply gives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Reply {
    pub(crate) slot: Slot,
    pub(crate) rgb: Rgb,
}

/// Bright black's palette index.
const BRIGHT_BLACK: usize = 8;

/// WCAG's least contrast ratio for normal text.
const READABLE: f64 = 4.5;

/// The colours the host has reported so far.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Palette {
    indexes: [Option<Rgb>; 16],
    foreground: Option<Rgb>,
    background: Option<Rgb>,
}

impl Palette {
    /// Keeps the colour `reply` gives; an index beyond the 16 ANSI
    /// colours is not kept, as nothing uses it.
    pub(crate) fn keep(&mut self, reply: Reply) {
        match reply.slot {
            Slot::Index(index) => {
                if let Some(kept) = self.indexes.get_mut(usize::from(index)) {
                    *kept = Some(reply.rgb);
                }
            }
            Slot::Foreground => self.foreground = Some(reply.rgb),
            Slot::Background => self.background = Some(reply.rgb),
        }
    }

    /// Whether bright black is too dark, or too pale, to read against the
    /// background: its contrast ratio is below WCAG's 4.5:1. False while
    /// either colour is unknown.
    pub(crate) fn bright_black_unreadable(&self) -> bool {
        let known = self.indexes[BRIGHT_BLACK].zip(self.background);
        known.is_some_and(|(muted, background)| contrast(muted, background) < READABLE)
    }
}

/// The colour a host reply's string gives: `body` is what follows `ESC ]`
/// up to its BEL or ST, such as `4;8;rgb:8080/8080/8080` or
/// `11;rgb:0/0/0`. None for any other string, or a colour it cannot read.
pub(crate) fn reply(body: &[u8]) -> Option<Reply> {
    let body = std::str::from_utf8(body).ok()?;
    let (code, rest) = body.split_once(';')?;
    let (slot, spec) = match code {
        "4" => {
            let (index, spec) = rest.split_once(';')?;
            (Slot::Index(decimal(index)?), spec)
        }
        "10" => (Slot::Foreground, rest),
        "11" => (Slot::Background, rest),
        _ => return None,
    };
    Some(Reply {
        slot,
        rgb: rgb(spec)?,
    })
}

/// A whole number of one to three digits, 0 to 255.
fn decimal(text: &str) -> Option<u8> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    text.parse().ok().filter(|_| digits)
}

/// `rgb:` and three channels of 1 to 4 hex digits each, split by `/`.
fn rgb(spec: &str) -> Option<Rgb> {
    let mut channels = spec.strip_prefix("rgb:")?.split('/').map(channel);
    let rgb = [channels.next()??, channels.next()??, channels.next()??];
    channels.next().is_none().then_some(rgb)
}

/// A channel of `n` hex digits with value `c`, as 8 bits:
/// `round(c * 255 / (16^n - 1))`.
fn channel(hex: &str) -> Option<u8> {
    let digits = (1..=4).contains(&hex.len()) && hex.bytes().all(|byte| byte.is_ascii_hexdigit());
    let value = u32::from_str_radix(hex, 16).ok().filter(|_| digits)?;
    let most = (1u32 << (4 * hex.len())) - 1;
    u8::try_from((value * 255 + most / 2) / most).ok()
}

/// WCAG's contrast ratio of two colours: the lighter's relative luminance
/// plus 0.05 over the darker's plus 0.05.
fn contrast(one: Rgb, other: Rgb) -> f64 {
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

/// WCAG's relative luminance of an sRGB colour.
fn luminance(rgb: Rgb) -> f64 {
    let linear = |channel: u8| {
        let channel = f64::from(channel) / 255.0;
        if channel <= 0.040_45 {
            channel / 12.92
        } else {
            ((channel + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index(index: u8, rgb: Rgb) -> Reply {
        Reply {
            slot: Slot::Index(index),
            rgb,
        }
    }

    /// CHR-09 (pure supplement; docs/tui/colours.md): OSC 4, 10 and 11
    /// replies give their colour, with 1 to 4 hex digits per channel
    /// scaled to 8 bits; anything else gives none.
    #[test]
    fn each_colour_reply_gives_its_colour() {
        let read = |body: &str| reply(body.as_bytes());
        assert_eq!(
            read("4;1;rgb:ffff/5555/5555"),
            Some(index(1, [0xff, 0x55, 0x55]))
        );
        assert_eq!(read("4;8;rgb:8/80/808"), Some(index(8, [0x88, 0x80, 0x80])));
        assert_eq!(read("4;255;rgb:0/0/0"), Some(index(255, [0, 0, 0])));
        assert_eq!(read("4;8;rgb:7fff/0/1"), Some(index(8, [0x7f, 0, 0x11])));
        let foreground = Reply {
            slot: Slot::Foreground,
            rgb: [0xc0, 0xc0, 0xc0],
        };
        assert_eq!(read("10;rgb:c0c0/c0c0/c0c0"), Some(foreground));
        let background = Reply {
            slot: Slot::Background,
            rgb: [0, 0, 0],
        };
        assert_eq!(read("11;rgb:0000/0000/0000"), Some(background));
        for unread in [
            "",
            "4",
            "4;8",
            "4;256;rgb:0/0/0",
            "4;;rgb:0/0/0",
            "4;x;rgb:0/0/0",
            "10;?",
            "11;rgb:0/0",
            "11;rgb:0/0/0/0",
            "11;rgb:00000/0/0",
            "11;rgb:/0/0",
            "11;rgb:g/0/0",
            "11;rgba:0/0/0/0",
            "12;rgb:0/0/0",
            "0;title",
            "52;c;aGk=",
        ] {
            assert_eq!(read(unread), None, "{unread:?}");
        }
        assert_eq!(reply(b"11;rgb:\xff/0/0"), None);
    }

    /// CHR-09 (pure supplement): bright black is unreadable only once the
    /// host reported it and the background and their contrast is below
    /// 4.5:1; another index changes nothing.
    #[test]
    fn bright_black_is_unreadable_below_the_wcag_ratio() {
        let mut palette = Palette::default();
        assert!(!palette.bright_black_unreadable());
        palette.keep(index(8, [0x44, 0x44, 0x44]));
        assert!(!palette.bright_black_unreadable(), "no background yet");
        let background = |rgb| Reply {
            slot: Slot::Background,
            rgb,
        };
        palette.keep(background([0, 0, 0]));
        assert!(palette.bright_black_unreadable(), "#444444 on black");
        palette.keep(index(8, [0x80, 0x80, 0x80]));
        assert!(!palette.bright_black_unreadable(), "#808080 on black");
        palette.keep(background([0xff, 0xff, 0xff]));
        assert!(palette.bright_black_unreadable(), "#808080 on white");
        palette.keep(index(7, [0, 0, 0]));
        palette.keep(index(200, [0, 0, 0]));
        assert!(palette.bright_black_unreadable());
        let mut foreground = Palette::default();
        foreground.keep(index(8, [0x44, 0x44, 0x44]));
        foreground.keep(Reply {
            slot: Slot::Foreground,
            rgb: [0, 0, 0],
        });
        assert!(!foreground.bright_black_unreadable(), "no background");
    }

    /// WCAG's ratio: 21 for black on white, 1 for a colour on itself, and
    /// the threshold between #767676 (4.54) and #777777 (4.48) on white.
    #[test]
    fn the_contrast_ratio_is_wcags() {
        let ratio = |one, other| (contrast(one, other) * 100.0).round() / 100.0;
        assert_eq!(ratio([0, 0, 0], [0xff; 3]), 21.0);
        assert_eq!(ratio([0xff; 3], [0, 0, 0]), 21.0);
        assert_eq!(ratio([0x12, 0x34, 0x56], [0x12, 0x34, 0x56]), 1.0);
        assert_eq!(ratio([0x76; 3], [0xff; 3]), 4.54);
        assert_eq!(ratio([0x77; 3], [0xff; 3]), 4.48);
        assert_eq!(ratio([0xff, 0, 0], [0xff; 3]), 4.0);
        assert_eq!(ratio([0, 0xff, 0], [0, 0, 0]), 15.3);
        assert_eq!(ratio([0, 0, 0xff], [0, 0, 0]), 2.44);
        assert_eq!(ratio([0x0a; 3], [0, 0, 0]), 1.06);
    }
}
