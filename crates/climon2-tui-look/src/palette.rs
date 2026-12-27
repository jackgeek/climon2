//! The host's colours, as its replies to the colour queries give them
//! (#848; docs/tui/colours.md, "Querying the terminal's colours"): OSC 4
//! for a palette index, OSC 10 for the default foreground and OSC 11 for
//! the default background. Pure: the input router hands each reply over,
//! whenever it arrives. A colour no reply gave stays unknown.
use crate::mix::{contrast, mix};

/// A colour as 8-bit red, green and blue.
pub(crate) type Rgb = [u8; 3];

/// The 16 ANSI colours in SGR order.
pub const ANSI: [ratatui::style::Color; 16] = [
    ratatui::style::Color::Black,
    ratatui::style::Color::Red,
    ratatui::style::Color::Green,
    ratatui::style::Color::Yellow,
    ratatui::style::Color::Blue,
    ratatui::style::Color::Magenta,
    ratatui::style::Color::Cyan,
    ratatui::style::Color::Gray,
    ratatui::style::Color::DarkGray,
    ratatui::style::Color::LightRed,
    ratatui::style::Color::LightGreen,
    ratatui::style::Color::LightYellow,
    ratatui::style::Color::LightBlue,
    ratatui::style::Color::LightMagenta,
    ratatui::style::Color::LightCyan,
    ratatui::style::Color::White,
];

/// Which colour a reply gives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Slot {
    /// A palette index, 0 to 255.
    Index(u8),
    Foreground,
    Background,
}

/// One colour a host reply gives.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reply {
    pub slot: Slot,
    pub rgb: Rgb,
}

/// Bright black's palette index.
const BRIGHT_BLACK: usize = 8;

/// The contrast ratios WCAG allows normal text.
const READABLE: std::ops::RangeFrom<f64> = 4.5..;

/// The colours the host has reported so far.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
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
        known.is_some_and(|(muted, background)| !READABLE.contains(&contrast(muted, background)))
    }
}

/// How far the drawer tint blends the background toward the foreground.
const TINT: f64 = 0.08;

/// How much of a filled label's colour its quiet fill mixes into the
/// background (docs/tui/colours.md, "Fill and brighten").
const FILL: f64 = 0.3;

/// How far the highlight moves what is behind its text toward the
/// foreground (docs/tui/colours.md, "Fill and brighten").
const BRIGHTEN: f64 = 0.22;

impl Palette {
    /// The drawer tint (chrome.md, "Chrome on and off"): the background
    /// blended 8% toward the foreground, each channel rounded; none while
    /// either is unknown.
    pub(crate) fn tint(&self) -> Option<Rgb> {
        let (foreground, background) = self.foreground.zip(self.background)?;
        Some(mix(background, foreground, TINT))
    }
}

impl Palette {
    /// The quiet fill behind text in `colour`: the background moved 30%
    /// toward that colour, each channel rounded; none while either RGB
    /// value is unknown.
    pub(crate) fn fill(&self, colour: ratatui::style::Color) -> Option<Rgb> {
        let (ink, background) = self.rgb(colour, Ground::Fore).zip(self.background)?;
        Some(mix(background, ink, FILL))
    }

    /// `colour`, drawn as `ground`, moved 22% toward the foreground, each
    /// channel rounded: the brightened fill, of the default background. None
    /// while either RGB value is unknown.
    pub(crate) fn brightened(&self, colour: ratatui::style::Color, ground: Ground) -> Option<Rgb> {
        let (behind, foreground) = self.rgb(colour, ground).zip(self.foreground)?;
        Some(mix(behind, foreground, BRIGHTEN))
    }

    /// The band behind a heading on `tint`, the drawer tint: halfway from
    /// there to the highlight, each channel rounded (keys.md, "Key bindings
    /// screen"). None while any of the RGB values is unknown.
    pub(crate) fn band(&self, tint: ratatui::style::Color) -> Option<Rgb> {
        let highlight = self.brightened(ratatui::style::Color::Reset, Ground::Back)?;
        let tint = self.rgb(tint, Ground::Back)?;
        Some(mix(tint, highlight, 0.5))
    }

    /// `colour`, an ANSI colour or RGB, `share` (0 to 1) of the way to the
    /// background, each channel rounded: a toast's fade (toasts.md,
    /// "Border colour"). None while either RGB value is unknown, when the
    /// fade is one step.
    pub(crate) fn faded(&self, colour: ratatui::style::Color, share: f64) -> Option<Rgb> {
        let (from, to) = self.rgb(colour, Ground::Fore).zip(self.background)?;
        Some(mix(from, to, share))
    }

    /// Whether both default colours are known, so any cell drawn in them or
    /// in an RGB colour can fade (#911).
    pub(crate) fn defaults(&self) -> bool {
        self.foreground.is_some() && self.background.is_some()
    }

    /// The RGB value of `colour`, drawn as a cell's foreground or its
    /// background, `ground`: the default colour is that ground's.
    pub(crate) fn rgb(&self, colour: ratatui::style::Color, ground: Ground) -> Option<Rgb> {
        use ratatui::style::Color;
        match colour {
            Color::Rgb(r, g, b) => Some([r, g, b]),
            Color::Reset => [self.foreground, self.background][ground as usize],
            colour => self.indexes.get(index(colour)?).copied().flatten(),
        }
    }
}

/// The palette index `colour` names: an indexed colour's, or a named ANSI
/// colour's.
fn index(colour: ratatui::style::Color) -> Option<usize> {
    match colour {
        ratatui::style::Color::Indexed(index) => Some(usize::from(index)),
        colour => ANSI.iter().position(|ansi| *ansi == colour),
    }
}

/// Which of a cell's colours a colour is.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum Ground {
    Fore,
    Back,
}

/// The colour a host reply's string gives: `body` is what follows `ESC ]`
/// up to its BEL or ST, such as `4;8;rgb:8080/8080/8080` or
/// `11;rgb:0/0/0`. None for any other string, or a colour it cannot read.
pub fn reply(body: &[u8]) -> Option<Reply> {
    let (slot, spec) = slot(std::str::from_utf8(body).ok()?)?;
    Some(Reply {
        slot,
        rgb: rgb(spec)?,
    })
}

/// The slots the host names by a code alone.
const NAMED: [(&str, Slot); 2] = [("10", Slot::Foreground), ("11", Slot::Background)];

/// The slot a reply's `body` names, and the colour after it.
fn slot(body: &str) -> Option<(Slot, &str)> {
    let (code, rest) = body.split_once(';')?;
    if code == "4" {
        return indexed(rest);
    }
    let (_, slot) = NAMED.into_iter().find(|(name, _)| *name == code)?;
    Some((slot, rest))
}

/// A palette index and the colour after it, as `8;rgb:...`.
fn indexed(rest: &str) -> Option<(Slot, &str)> {
    let (index, spec) = rest.split_once(';')?;
    Some((Slot::Index(decimal(index)?), spec))
}

/// A whole number of one to three digits, 0 to 255.
fn decimal(text: &str) -> Option<u8> {
    let digits = !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    text.parse().ok().filter(|_| digits)
}

/// `rgb:` and three channels of 1 to 4 hex digits each, split by `/`.
fn rgb(spec: &str) -> Option<Rgb> {
    let channels = spec.strip_prefix("rgb:")?.split('/').map(channel);
    let channels: Vec<u8> = channels.collect::<Option<_>>()?;
    channels.try_into().ok()
}

/// A channel of `n` hex digits with value `c`, as 8 bits:
/// `round(c * 255 / (16^n - 1))`.
fn channel(hex: &str) -> Option<u8> {
    let digits = (1..=4).contains(&hex.len()) && hex.bytes().all(|byte| byte.is_ascii_hexdigit());
    let value = u32::from_str_radix(hex, 16).ok().filter(|_| digits)?;
    let most = (1u32 << (4 * hex.len())) - 1;
    u8::try_from((value * 255 + most / 2) / most).ok()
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

    /// STA-09 (pure supplement, #1473): the quiet fill is the background
    /// moved 30% toward the label's colour, each channel rounded; the
    /// default foreground is the host's; none until both RGB values are
    /// known.
    #[test]
    fn the_fill_mixes_30_percent_of_the_colour_into_the_background() {
        use ratatui::style::Color;
        let mut palette = Palette::default();
        palette.keep(index(2, [0, 200, 100]));
        assert_eq!(palette.fill(Color::Green), None, "no background yet");
        palette.keep(Reply {
            slot: Slot::Background,
            rgb: [10, 20, 30],
        });
        assert_eq!(palette.fill(Color::Green), Some([7, 74, 51]));
        assert_eq!(palette.fill(Color::Rgb(250, 250, 250)), Some([82, 89, 96]));
        assert_eq!(palette.fill(Color::Red), None, "red unknown");
        assert_eq!(palette.fill(Color::Reset), None, "no foreground yet");
        palette.keep(Reply {
            slot: Slot::Foreground,
            rgb: [110, 120, 130],
        });
        assert_eq!(palette.fill(Color::Reset), Some([40, 50, 60]));
    }

    /// DRW-02 and SET-01 (pure supplement, #1477): the brightened fill is
    /// the background moved 22% toward the foreground, each channel rounded,
    /// lighter on a dark theme and darker on a light one; a label's fill
    /// moves as far from its own colour; none until both RGB values are
    /// known.
    #[test]
    fn the_brightened_fill_moves_22_percent_toward_the_foreground() {
        use ratatui::style::Color;
        let set = |slot, rgb| Reply { slot, rgb };
        let mut palette = Palette::default();
        let behind = |palette: &Palette| palette.brightened(Color::Reset, Ground::Back);
        palette.keep(set(Slot::Background, [10, 20, 30]));
        assert_eq!(behind(&palette), None, "no foreground yet");
        palette.keep(set(Slot::Foreground, [110, 120, 0]));
        assert_eq!(behind(&palette), Some([32, 42, 23]));
        let label = palette.brightened(Color::Rgb(0, 60, 200), Ground::Back);
        assert_eq!(label, Some([24, 73, 156]));
        assert_eq!(palette.brightened(Color::Yellow, Ground::Fore), None);
        palette.keep(index(3, [210, 20, 100]));
        let solid = palette.brightened(Color::Yellow, Ground::Fore);
        assert_eq!(solid, Some([188, 42, 78]));
        palette.keep(set(Slot::Background, [255; 3]));
        palette.keep(set(Slot::Foreground, [0; 3]));
        assert_eq!(behind(&palette), Some([199; 3]), "a light theme");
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

    /// CHR-08 (pure supplement): the tint blends the background 8% toward
    /// the foreground, on dark and light themes, once both are known.
    #[test]
    fn the_tint_blends_the_background_toward_the_foreground() {
        let mut palette = Palette::default();
        let reply = |slot, rgb| Reply { slot, rgb };
        palette.keep(reply(Slot::Background, [0, 0, 0]));
        assert_eq!(palette.tint(), None, "no foreground");
        palette.keep(reply(Slot::Foreground, [0xff, 0xc8, 0x64]));
        assert_eq!(palette.tint(), Some([20, 16, 8]));
        palette.keep(reply(Slot::Background, [0xff, 0xff, 0xff]));
        palette.keep(reply(Slot::Foreground, [0, 0x64, 0xff]));
        assert_eq!(palette.tint(), Some([235, 243, 255]));
        let mut light = Palette::default();
        light.keep(reply(Slot::Foreground, [0, 0, 0]));
        assert_eq!(light.tint(), None, "no background");
    }
}
