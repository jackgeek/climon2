//! What `c2 web pair` shows once its pairing is started (resolution
//! #1142, item 10): the pairing code and the address to open and, for a
//! public address, a QR code of that address with the code after a `#`,
//! with the typed code beside it. A pairing at `localhost` has a typed
//! code only. Pure: it draws text for the command to write.
//!
//! The QR code is drawn with half-block characters in colours of its
//! own, black on white, so that a camera reads it whatever colours the
//! terminal has (ADR 0025). It is drawn only when the terminal shows
//! all of it at once, with the code beside it and the line below it; a
//! smaller terminal gets the typed code alone and is told why. It is
//! not drawn again when the terminal changes its size.
use super::approval::Size;
use qrcode::{QrCode, render::unicode::Dense1x2};

/// Black characters on a white background, and the terminal's own
/// colours again.
const BLACK_ON_WHITE: &str = "\u{1b}[30;47m";
const OWN_COLOURS: &str = "\u{1b}[0m";
/// What begins the pairing code where it is shown.
const CODE: &str = "Pairing code: ";
/// The columns between the QR code and the pairing code beside it.
const GAP: usize = 2;
/// The rows below the QR code that must show with it: the line that says
/// the command waits, and the one the cursor is left on.
const BELOW: usize = 2;

/// What a started pairing has its command show.
#[derive(Debug)]
pub(crate) struct Invitation<'a> {
    /// The pairing code in its two groups.
    pub(crate) code: String,
    /// The address the pairing is for.
    pub(crate) address: &'a str,
    /// The whole minutes the code is good for.
    pub(crate) minutes: u64,
    /// A line that says the pairing took another's place, or nothing.
    pub(crate) replaced: &'static str,
    /// The text of the QR code, which only a public address has.
    pub(crate) link: Option<&'a str>,
}

/// A QR code as rows of half-block characters, its quiet zone included.
#[derive(Debug, Eq, PartialEq)]
struct Drawn(Vec<String>);

/// The QR code of `link`. None when `link` is more than a QR code holds.
fn drawn(link: &str) -> Option<Drawn> {
    let code = QrCode::new(link.as_bytes()).ok()?;
    let image = code.render::<Dense1x2>().quiet_zone(true).build();
    Some(Drawn(image.lines().map(str::to_owned).collect()))
}

impl Drawn {
    /// The columns the QR code takes with the pairing code beside it.
    fn columns(&self, code: &str) -> usize {
        let wide = self.0.first().map(|row| row.chars().count());
        let wide = wide.unwrap_or_default();
        wide + GAP + CODE.len() + code.len()
    }

    /// The rows the QR code takes with what is shown below it.
    fn rows(&self) -> usize {
        self.0.len() + BELOW
    }

    /// Whether a terminal of `size` shows the whole QR code at once, with
    /// `code` beside it.
    fn fits(&self, code: &str, size: Size) -> bool {
        self.columns(code) <= usize::from(size.columns) && self.rows() <= usize::from(size.rows)
    }

    /// The rows as they are written, each in the QR code's own colours,
    /// with `code` beside the middle one.
    fn text(&self, code: &str) -> String {
        let middle = self.0.len() / 2;
        let mut text = String::new();
        for (index, row) in self.0.iter().enumerate() {
            text.push_str(&format!("{BLACK_ON_WHITE}{row}{OWN_COLOURS}"));
            if index == middle {
                text.push_str(&format!("{}{CODE}{code}", " ".repeat(GAP)));
            }
            text.push('\n');
        }
        text
    }
}

impl Invitation<'_> {
    /// What a terminal of `size` is shown.
    pub(crate) fn text(&self, size: Size) -> String {
        match self.link.and_then(drawn) {
            Some(drawn) if drawn.fits(&self.code, size) => self.scanned(&drawn),
            Some(drawn) => self.typed(&self.too_small(&drawn)),
            None => self.typed(""),
        }
    }

    /// The line that says why no QR code is shown.
    fn too_small(&self, drawn: &Drawn) -> String {
        format!(
            "This terminal is too small to show the QR code, which needs {} columns and {} \
             rows.\n",
            drawn.columns(&self.code),
            drawn.rows()
        )
    }

    /// The lines that say how long the code is good, and that the pairing
    /// took another's place, when it did.
    fn terms(&self) -> String {
        format!(
            "The code is good for {} minutes and for one browser. Ctrl+C cancels.\n{}",
            self.minutes, self.replaced
        )
    }

    /// The typed code alone, with `note` on why, when there is a reason.
    fn typed(&self, note: &str) -> String {
        format!(
            "{CODE}{}\n\n\
             Open {} in the browser to pair, and enter the code there.\n\
             {note}{}Waiting for the browser...\n",
            self.code,
            self.address,
            self.terms()
        )
    }

    /// The QR code with the typed code beside it.
    fn scanned(&self, drawn: &Drawn) -> String {
        format!(
            "To pair a phone or a tablet, scan the QR code with it.\n\
             Or open {} in the browser to pair, and enter the code there.\n\
             {}{}Waiting for the browser...\n",
            self.address,
            self.terms(),
            drawn.text(&self.code)
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{
        super::{
            Input,
            approval::tests::WIDE,
            choice::Choice,
            dialogue::{
                Dialogue, Step,
                tests::{BUILD, hello},
            },
        },
        *,
    };
    use serde_json::json;

    pub(crate) const LINK: &str = "https://web.example.com/#pair=7KQ2M4XP";

    fn size(columns: u16, rows: u16) -> Size {
        Size { columns, rows }
    }

    fn invitation(link: Option<&'static str>) -> Invitation<'static> {
        Invitation {
            code: "7KQ2 M4XP".to_owned(),
            address: "https://web.example.com",
            minutes: 2,
            replaced: "",
            link,
        }
    }

    /// The QR code of [`LINK`] as it is drawn: 29 modules a side in a
    /// quiet zone of four, two rows of modules to a row of characters. A
    /// QR reader that is no part of climon2 read this drawing as
    /// [`LINK`] when the test was written.
    const DRAWING: [&str; 19] = [
        "                                     ",
        "                                     ",
        "    █▀▀▀▀▀█ █   █▄▄▀  ▀▄  █▀▀▀▀▀█    ",
        "    █ ███ █ ▀▄▀▀▀▀ ▀ ▄▄▄█ █ ███ █    ",
        "    █ ▀▀▀ █ ▀ ▀█▄     ▀▀▄ █ ▀▀▀ █    ",
        "    ▀▀▀▀▀▀▀ ▀▄█▄█▄█ █ ▀ █ ▀▀▀▀▀▀▀    ",
        "    █  █▀█▀▀▀▀▄▀ █▄ ▀▀██ ▀ ▄█ ██▀    ",
        "    █ ▄█ ▄▀▀▄▀ ███ █▄▄▀▄█▄▄▀ ▄▀ ▄    ",
        "    █  ▄▄▀▀ █▄████▄█    █▄█▀▄▄▄▄█    ",
        "    ▀▄ ▀  ▀▀▄█▀▀▄▀ ▀▄ █▀▀▀▄ ▄ █ █    ",
        "    ▄▄▄▄▀▀▀▄▀█▀██▄█▀▀▄▄▄█  ▀▄▀▄▄     ",
        "    ██▀ ▀ ▀█▄▀█▀  ▄█ ▀▀█▀█▀▄██▄ ▀    ",
        "    ▀▀  ▀▀▀▀█ █▀█▀█ ▀█▄ █▀▀▀██▀▀     ",
        "    █▀▀▀▀▀█ █ ▄▀▄ ██▀█▀██ ▀ █▀       ",
        "    █ ███ █ █▄▀█▀▀▀█   ███▀▀▀▀  █    ",
        "    █ ▀▀▀ █  █▄█▀█▄▀ ▀██ █ █▀▄█▀█    ",
        "    ▀▀▀▀▀▀▀ ▀▀▀  ▀▀ ▀ ▀▀▀   ▀▀       ",
        "                                     ",
        "                                     ",
    ];

    /// `text` without the sequences that set its colours.
    fn plain(text: &str) -> String {
        text.replace(BLACK_ON_WHITE, "").replace(OWN_COLOURS, "")
    }

    /// C10: a pairing at `localhost` has a typed code only: the code in
    /// its two groups, the address to open and how long the code is good.
    /// A pairing that took another's place says so.
    #[test]
    fn a_pairing_at_localhost_has_a_typed_code_only() {
        let mut here = invitation(None);
        here.address = "http://localhost:7280";
        assert_eq!(
            here.text(size(80, 24)),
            "Pairing code: 7KQ2 M4XP\n\n\
             Open http://localhost:7280 in the browser to pair, and enter the code there.\n\
             The code is good for 2 minutes and for one browser. Ctrl+C cancels.\n\
             Waiting for the browser...\n"
        );
        here.replaced = "This pairing took another's place.\n";
        here.minutes = 3;
        let text = here.text(size(80, 24));
        assert!(
            text.ends_with(
                "The code is good for 3 minutes and for one browser. Ctrl+C cancels.\n\
                 This pairing took another's place.\nWaiting for the browser...\n"
            ),
            "{text}"
        );
        assert!(!text.contains('\u{1b}'), "{text:?}");
    }

    /// C10: a public address has a QR code of its link, drawn in black
    /// on white whatever the terminal's colours, each row ended in the
    /// terminal's own colours, with the typed code beside its middle row
    /// and the waiting line below it.
    #[test]
    fn a_public_address_has_a_qr_code_with_the_typed_code_beside_it() {
        assert_eq!(drawn(LINK).unwrap().0, DRAWING);
        let text = invitation(Some(LINK)).text(size(80, 24));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[..3],
            [
                "To pair a phone or a tablet, scan the QR code with it.",
                "Or open https://web.example.com in the browser to pair, and enter the code there.",
                "The code is good for 2 minutes and for one browser. Ctrl+C cancels.",
            ]
        );
        assert_eq!(lines.len(), 3 + 19 + 1);
        for (index, row) in DRAWING.iter().enumerate() {
            let beside = if index == 9 {
                "  Pairing code: 7KQ2 M4XP"
            } else {
                ""
            };
            let coloured = format!("\u{1b}[30;47m{row}\u{1b}[0m{beside}");
            assert_eq!(lines[3 + index], coloured, "row {index}");
        }
        assert_eq!(lines[22], "Waiting for the browser...");
        assert!(text.ends_with("...\n"));

        let mut replaced = invitation(Some(LINK));
        replaced.replaced = "This pairing took another's place.\n";
        let text = plain(&replaced.text(size(80, 24)));
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[3], "This pairing took another's place.");
        assert_eq!(lines[4], DRAWING[0]);
        assert_eq!(lines.len(), 4 + 19 + 1);
    }

    /// The QR code is drawn only on a terminal that shows all of it at
    /// once, with the code beside it and the two rows below it: 62
    /// columns and 21 rows for this one. A terminal a column narrower or
    /// a row shorter gets the typed code alone, and is told why.
    #[test]
    fn a_terminal_too_small_for_the_qr_code_gets_the_typed_code_alone() {
        let scanned = |columns, rows| {
            let text = invitation(Some(LINK)).text(size(columns, rows));
            (text.contains(BLACK_ON_WHITE), text)
        };
        for (columns, rows) in [(62, 21), (63, 22), (300, 100), (62, 100), (300, 21)] {
            assert!(scanned(columns, rows).0, "{columns} by {rows}");
        }
        for (columns, rows) in [(61, 21), (62, 20), (61, 100), (300, 20), (1, 1), (0, 0)] {
            let (drawn, text) = scanned(columns, rows);
            assert!(!drawn, "{columns} by {rows}");
            assert_eq!(
                text,
                "Pairing code: 7KQ2 M4XP\n\n\
                 Open https://web.example.com in the browser to pair, and enter the code \
                 there.\n\
                 This terminal is too small to show the QR code, which needs 62 columns and \
                 21 rows.\n\
                 The code is good for 2 minutes and for one browser. Ctrl+C cancels.\n\
                 Waiting for the browser...\n"
            );
        }
    }

    /// A longer address has a larger QR code, which needs a larger
    /// terminal. A link that no QR code holds is not drawn, and the typed
    /// code is shown with no reason that would not be true.
    #[test]
    fn a_longer_link_needs_a_larger_terminal() {
        let long = "https://a-rather-long-host-name.tunnels.example.net:8443/#pair=7KQ2M4XP";
        let drawing = drawn(long).unwrap();
        assert_eq!((drawing.0.len(), drawing.0[0].chars().count()), (23, 45));
        assert!(drawing.0.iter().all(|row| row.chars().count() == 45));
        assert_eq!((drawing.columns("7KQ2 M4XP"), drawing.rows()), (70, 25));
        assert!(drawing.fits("7KQ2 M4XP", size(70, 25)));
        assert!(!drawing.fits("7KQ2 M4XP", size(69, 25)));
        assert!(!drawing.fits("7KQ2 M4XP", size(70, 24)));
        let text = invitation(Some(long)).text(size(80, 24));
        assert!(
            text.contains("which needs 70 columns and 25 rows.\n"),
            "{text}"
        );
        // The middle row of 23 is the twelfth.
        let text = invitation(Some(long)).text(size(80, 25));
        let beside = text
            .lines()
            .position(|line| line.ends_with("  Pairing code: 7KQ2 M4XP"));
        assert_eq!(beside, Some(3 + 11));

        let endless: &'static str = Box::leak("https://web.example.com/#".repeat(200).into());
        assert_eq!(drawn(endless), None);
        let text = invitation(Some(endless)).text(size(300, 300));
        assert!(text.starts_with("Pairing code: 7KQ2 M4XP\n\nOpen https://web.example.com in"));
        assert!(!text.contains("too small"), "{text}");
        assert!(!text.contains('\u{1b}'), "{text:?}");
    }

    /// What a dialogue for a public address says when it is told its
    /// code with the text of the QR code, in a terminal of `size`.
    fn said(size: Size) -> String {
        let address = "https://web.example.com".to_owned();
        let mut dialogue = Dialogue::at(Choice::At(address), BUILD);
        dialogue.take(hello(BUILD), WIDE);
        let code = json!({
            "type": "code",
            "code": "7KQ2M4XP",
            "expires_ms": 120_000,
            "link": LINK,
            "replaced": false,
        });
        match dialogue.take(Input::Told(code), size).as_slice() {
            [Step::Say(text)] => text.clone(),
            other => panic!("{other:?}"),
        }
    }

    /// WCMD-03 (C10): the command draws the QR code that the web monitor
    /// gave the text of, as the terminal's size at that moment allows.
    #[test]
    fn the_command_draws_the_qr_code_it_is_told_the_text_of() {
        assert_eq!(said(WIDE), invitation(Some(LINK)).text(WIDE));
        assert!(said(WIDE).contains(BLACK_ON_WHITE));
        let small = size(40, 10);
        assert_eq!(said(small), invitation(Some(LINK)).text(small));
        assert!(said(small).contains("This terminal is too small to show the QR code"));
    }
}
