//! The steps. Each writes what the new look would write and records what
//! the host sent back; see the research document for what each one decides.

use crate::b64;
use crate::replies::{self, Replies, Token};
use crate::term::Term;
use crate::util::{emit, hex, now_ms, shown, Args};
use serde_json::{json, Value};
use std::path::PathBuf;

const STEPS: [&str; 8] = [
    "env",
    "queries",
    "colours",
    "glyphs",
    "title",
    "mouse",
    "paste",
    "clipboard",
];

struct Run {
    term: Term,
    sync: Option<PathBuf>,
    hold: u64,
    wait: u64,
    by_hand: bool,
    replies: Replies,
}

pub fn run(a: &Args) {
    let out = a.get("out").expect("--out <file.jsonl> is required");
    std::env::set_var("PROBE_OUT", out);
    let mut steps = a.words();
    if steps.is_empty() || steps == ["all"] {
        steps = STEPS.iter().map(|s| s.to_string()).collect();
    }
    let mut run = Run {
        term: Term::open(),
        sync: a.get("sync").map(PathBuf::from),
        hold: a.n("hold", 6000),
        wait: a.n("wait", 120_000),
        by_hand: a.flag("by-hand"),
        replies: Replies::default(),
    };
    emit(
        json!({"probe": "start", "steps": steps, "raw": run.term.is_raw(), "by_hand": run.by_hand}),
    );
    for step in &steps {
        match step.as_str() {
            "env" => env(),
            "queries" => queries(&mut run),
            "colours" => colours(&mut run),
            "glyphs" => glyphs(&mut run),
            "title" => title(&mut run),
            "mouse" => mouse(&mut run),
            "paste" => paste(&mut run),
            "clipboard" => clipboard(&mut run),
            other => panic!("unknown step {other:?}; the steps are {STEPS:?}"),
        }
    }
    emit(json!({"probe": "end"}));
}

impl Run {
    /// Waits for the sampler (`<sync>/<name>.done`) or, without one, holds
    /// the screen. Everything the host sends meanwhile is kept, each chunk
    /// tagged with the gesture the sampler named in `<sync>/gesture`.
    fn pause(&mut self, name: &str, extra: Value) -> Vec<Value> {
        let mut ready = json!({"ready": name});
        if let (Value::Object(r), Value::Object(e)) = (&mut ready, extra) {
            r.extend(e);
        }
        emit(ready);
        if !self.term.is_raw() {
            // A dry run feeds a terminal library, not a terminal: mark where
            // each pause falls so the feeder can sample there.
            self.term
                .write(format!("\x1b]9999;c2probe-mark={name}\x07").as_bytes());
        }
        let start = now_ms();
        let limit = if self.sync.is_some() {
            self.wait
        } else {
            self.hold
        } as f64;
        let mut got = Vec::new();
        while now_ms() - start < limit {
            if let Some(dir) = &self.sync {
                if dir.join(format!("{name}.done")).exists() {
                    break;
                }
            }
            let bytes = self.term.read(50);
            if !bytes.is_empty() {
                got.push(self.chunk(&bytes, self.gesture()));
            }
        }
        if self.sync.is_some() && now_ms() - start >= limit {
            emit(json!({"step": name, "sampler": "gave up waiting"}));
        }
        got
    }

    fn gesture(&self) -> String {
        let Some(dir) = &self.sync else {
            return String::new();
        };
        std::fs::read_to_string(dir.join("gesture"))
            .unwrap_or_default()
            .trim()
            .to_string()
    }

    fn chunk(&self, bytes: &[u8], gesture: String) -> Value {
        let tokens = replies::tokens(bytes);
        let mice: Vec<Value> = tokens.iter().filter_map(replies::mouse).collect();
        let other: Vec<String> = tokens
            .iter()
            .filter(|t| replies::mouse(t).is_none())
            .map(token_text)
            .collect();
        json!({"t_ms": now_ms(), "gesture": gesture, "mouse": mice, "other": other, "order": ordered(bytes)})
    }

    fn write_expect(&self, name: &str, expect: &Value) {
        if let Some(dir) = &self.sync {
            std::fs::write(dir.join(format!("{name}.expect.json")), expect.to_string()).unwrap();
        }
    }
}

fn token_text(t: &Token) -> String {
    match t {
        Token::Other(b) => shown(b),
        Token::Csi(p, f) => shown(&[b"\x1b[".as_slice(), p, &[*f]].concat()),
        Token::Osc(b) => format!("OSC {}", shown(b)),
        Token::Dcs(b) => format!("DCS {}", shown(b)),
    }
}

/// Everything in `bytes` in the order it arrived: each mouse report as
/// `mouse <button> <press|release|motion>`, anything else as it was sent.
/// `mouse` and `other` in a chunk lose the order between the two.
pub fn ordered(bytes: &[u8]) -> Vec<String> {
    replies::tokens(bytes)
        .iter()
        .map(|t| match replies::mouse(t) {
            Some(m) => {
                let what = if m["motion"] == true {
                    "motion"
                } else if m["release"] == true {
                    "release"
                } else {
                    "press"
                };
                format!("mouse {} {what}", m["button"].as_str().unwrap_or("?"))
            }
            None => token_text(t),
        })
        .collect()
}

fn env() {
    let names = [
        "TERM",
        "COLORTERM",
        "TERM_PROGRAM",
        "TERM_PROGRAM_VERSION",
        "WT_SESSION",
        "WT_PROFILE_ID",
        "VSCODE_INJECTION",
        "VSCODE_SHELL_INTEGRATION",
        "TERM_SESSION_ID",
        "TMUX",
        "LANG",
    ];
    let vars: serde_json::Map<String, Value> = names
        .iter()
        .map(|n| {
            (
                n.to_string(),
                std::env::var(n).map(Value::String).unwrap_or(Value::Null),
            )
        })
        .collect();
    emit(json!({"step": "env", "vars": vars, "os": std::env::consts::OS}));
}

/// The monitor's own host queries (docs/tui/terminal-queries.md), with a
/// DECRQSS for SGR after a 24-bit colour inserted before primary DA: a
/// host that answers it says which colour form it kept.
fn queries(run: &mut Run) {
    let mut asked = Vec::new();
    for index in 0..16 {
        asked.extend_from_slice(format!("\x1b]4;{index};?\x1b\\").as_bytes());
    }
    asked.extend_from_slice(b"\x1b]10;?\x1b\\\x1b]11;?\x1b\\\x1b[?u\x1b[?1036$p");
    asked.extend_from_slice(b"\x1b[0;38;2;1;2;3m\x1bP$qm\x1b\\\x1b[0m\x1b[c");
    let start = now_ms();
    run.term.write(&asked);
    let mut got = Vec::new();
    let mut arrivals = Vec::new();
    while now_ms() - start < 2000.0 {
        let bytes = run.term.read(50);
        if !bytes.is_empty() {
            arrivals.push(json!({"after_ms": (now_ms() - start).round(), "bytes": bytes.len()}));
            got.extend_from_slice(&bytes);
            if replies::read(&got).da1.is_some() {
                break;
            }
        }
    }
    let r = replies::read(&got);
    emit(json!({
        "step": "queries", "asked": shown(&asked), "raw": shown(&got), "arrivals": arrivals,
        "palette_answered": r.palette.iter().filter(|c| c.is_some()).count(),
        "palette": r.palette.iter().map(|c| c.map(hex)).collect::<Vec<_>>(),
        "foreground": r.foreground.map(hex), "background": r.background.map(hex),
        "sgr_reported": r.sgr, "kitty": r.kitty, "da1": r.da1, "osc_bel_terminated": r.bel_terminated,
    }));
    run.replies = r;
}

fn sgr_fg(c: [u8; 3]) -> String {
    format!("\x1b[38;2;{};{};{}m", c[0], c[1], c[2])
}

fn sgr_bg(c: [u8; 3]) -> String {
    format!("\x1b[48;2;{};{};{}m", c[0], c[1], c[2])
}

/// `from` moved `share` of the way toward `to`, rounded per channel, as
/// the monitor's `mix.rs` does.
pub fn mix(from: [u8; 3], to: [u8; 3], share: f64) -> [u8; 3] {
    let ch = |i: usize| {
        (f64::from(from[i]) + (f64::from(to[i]) - f64::from(from[i])) * share).round() as u8
    };
    [ch(0), ch(1), ch(2)]
}

/// The look's colours, from the host's reported colours, or from Windows
/// Terminal's default scheme (Campbell) when a reply is missing.
pub fn look_colours(r: &Replies) -> (Vec<(String, [u8; 3])>, bool) {
    let fg = r.foreground.unwrap_or([0xcc, 0xcc, 0xcc]);
    let bg = r.background.unwrap_or([0x0c, 0x0c, 0x0c]);
    let green = r.palette[2].unwrap_or([0x13, 0xa1, 0x0e]);
    let assumed = r.foreground.is_none() || r.background.is_none() || r.palette[2].is_none();
    let list = vec![
        ("fixed-a".to_string(), [0x3a, 0x5f, 0x81]),
        ("fixed-b".to_string(), [0x81, 0x5f, 0x3a]),
        ("highlight-22".to_string(), mix(bg, fg, 0.22)),
        ("fill-30".to_string(), mix(bg, green, 0.30)),
        ("gray-line-35".to_string(), mix(fg, bg, 0.35)),
        ("backdrop-50".to_string(), mix(bg, [0; 3], 0.50)),
        ("backdrop-40".to_string(), mix(bg, [0; 3], 0.40)),
    ];
    (list, assumed)
}

/// Each colour as a background bar of spaces and, one blue step away so
/// the two can be told apart, a foreground bar of full blocks.
fn colours(run: &mut Run) {
    let (list, assumed) = look_colours(&run.replies);
    let mut out = String::from("\x1b[?1049h\x1b[?25l\x1b[0m\x1b[2J\x1b[H");
    out.push_str("c2probe colours: background bar, then foreground bar (blue +-1)\r\n\r\n");
    let mut expect = Vec::new();
    for (name, c) in &list {
        let f = [c[0], c[1], c[2] ^ 1];
        out.push_str(&format!(
            "\x1b[0m{name:<14}{}{:30}\x1b[0m  {}{}\x1b[0m\r\n",
            sgr_bg(*c),
            "",
            sgr_fg(f),
            "\u{2588}".repeat(30)
        ));
        expect.push(json!({"name": format!("{name}-bg"), "rgb": hex(*c)}));
        expect.push(json!({"name": format!("{name}-fg"), "rgb": hex(f)}));
    }
    // Text (not a block glyph) in a colour of low contrast with its
    // background, as a status label on a quiet fill is: a host that
    // enforces a minimum contrast (VS Code's default 4.5) redraws it in
    // another colour, and its exact pixels go missing.
    let (text_bg, text_fg) = ([0x30, 0x38, 0x40], [0x4a, 0x52, 0x60]);
    out.push_str(&format!(
        "\x1b[0m{:<14}{}{}\x1b[1m{}\x1b[0m\r\n",
        "low-contrast",
        sgr_bg(text_bg),
        sgr_fg(text_fg),
        "HHHHHHHHHHHHHHHHHHHHHHHHHHHHHH"
    ));
    expect.push(json!({"name": "low-contrast-text-bg", "rgb": hex(text_bg)}));
    expect.push(json!({"name": "low-contrast-text-fg", "rgb": hex(text_fg)}));
    run.term.write(out.as_bytes());
    let expect = json!({"colours": expect, "assumed_defaults": assumed});
    run.write_expect("colours", &expect);
    let got = run.pause("colours", json!({"expect": expect}));
    run.term.write(b"\x1b[0m\x1b[?25h\x1b[?1049l");
    emit(json!({"step": "colours", "input": got}));
}

pub const SHEET_BG: [u8; 3] = [0x10, 0x20, 0x30];
pub const FRAME: [u8; 3] = [0xf0, 0xa0, 0x00];
pub const SOLID: [u8; 3] = [0x00, 0xc0, 0xf0];
pub const EIGHTHS: [u8; 3] = [0xf0, 0x40, 0xc0];

/// The glyph sheet: a session frame in half blocks (12 by 5 cells), a
/// solid 6 by 3 rectangle of full blocks, the eighth blocks one cell apart,
/// and, for the eye only, a rounded dialog line and a scroll bar.
pub fn sheet() -> String {
    let at = |row: u16, col: u16| format!("\x1b[{row};{col}H");
    let mut s = format!("\x1b[?1049h\x1b[?25l{}\x1b[2J", sgr_bg(SHEET_BG));
    s.push_str(&format!("{}c2probe glyphs", at(1, 3)));
    s.push_str(&sgr_fg(FRAME));
    s.push_str(&format!("{}{}", at(3, 3), "\u{2584}".repeat(12)));
    for row in 4..7 {
        s.push_str(&format!("{}\u{2588}{}\u{2588}", at(row, 3), " ".repeat(10)));
    }
    s.push_str(&format!("{}{}", at(7, 3), "\u{2580}".repeat(12)));
    s.push_str(&sgr_fg(SOLID));
    for row in 3..6 {
        s.push_str(&format!("{}{}", at(row, 20), "\u{2588}".repeat(6)));
    }
    s.push_str(&sgr_fg(EIGHTHS));
    for (i, g) in "\u{2581}\u{2582}\u{2583}\u{2584}\u{2585}\u{2586}\u{2587}\u{2588}"
        .chars()
        .enumerate()
    {
        s.push_str(&format!("{}{g}", at(10, 3 + 2 * i as u16)));
    }
    s.push_str("\x1b[39m");
    s.push_str(&format!(
        "{}\u{256d}\u{2500} Dialog \u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{256e}",
        at(12, 3)
    ));
    s.push_str(&format!("{}\u{2502}              \u{2502}", at(13, 3)));
    s.push_str(&format!("{}\u{2570}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{2500}\u{256f}", at(14, 3)));
    for (i, g) in ["\u{2581}", "\u{2588}", "\u{2588}", "\u{2594}"]
        .iter()
        .enumerate()
    {
        s.push_str(&format!("{}{g}", at(12 + i as u16, 22)));
    }
    s
}

fn glyphs(run: &mut Run) {
    run.term.write(sheet().as_bytes());
    let expect = json!({"sheet_bg": hex(SHEET_BG), "frame": hex(FRAME), "solid": hex(SOLID), "eighths": hex(EIGHTHS)});
    run.write_expect("glyphs", &expect);
    let got = run.pause("glyphs", json!({"expect": expect}));
    run.term.write(b"\x1b[0m\x1b[?25h\x1b[?1049l");
    emit(json!({"step": "glyphs", "input": got}));
}

/// The title stack as the monitor would use it, nested once more inside
/// the alternate screen. Each mark says what the host should show if it
/// keeps a title stack; the sampler records what it shows.
fn title(run: &mut Run) {
    let marks: [(&str, &[u8], &str); 6] = [
        (
            "title-1",
            b"\x1b[22;0t\x1b]2;c2probe title A\x07",
            "c2probe title A",
        ),
        (
            "title-2",
            b"\x1b[?1049h\x1b[22;0t\x1b]2;\xf0\x9f\x94\x97 climon2 (2)\x07",
            "\u{1f517} climon2 (2)",
        ),
        (
            "title-3",
            b"\x1b]2;\xf0\x9f\x94\x97 climon2\x07",
            "\u{1f517} climon2",
        ),
        ("title-4", b"\x1b[23;0t", "c2probe title A"),
        ("title-5", b"\x1b[?1049l", "c2probe title A"),
        ("title-6", b"\x1b[23;0t", "(the title before the probe)"),
    ];
    for (name, bytes, expected) in marks {
        run.term.write(bytes);
        let got = run.pause(name, json!({"wrote": shown(bytes), "with_stack": expected}));
        emit(json!({"step": name, "input": got}));
    }
}

const GESTURES: [(&str, &str); 7] = [
    ("click", "Click inside the box."),
    ("alt-click", "Hold Alt and click inside the box."),
    ("shift-click", "Hold Shift and click inside the box."),
    ("alt-drag", "Hold Alt and drag across the box."),
    ("right-click", "Right-click inside the box."),
    (
        "shift-drag",
        "Hold Shift and drag across the words in the box.",
    ),
    (
        "copy",
        "Press Ctrl+C (copies a host selection, if there is one).",
    ),
];

/// The monitor's mouse modes (button, drag, SGR), a box to aim at, and
/// every report that comes back, tagged with its gesture.
fn mouse(run: &mut Run) {
    let mut out =
        String::from("\x1b[?1049h\x1b[?25l\x1b[0m\x1b[2J\x1b[?1000h\x1b[?1002h\x1b[?1006h");
    out.push_str("\x1b[1;3Hc2probe mouse: SGR mouse reporting is on");
    let target = [0xff, 0x00, 0xff];
    for row in 4..10 {
        out.push_str(&format!(
            "\x1b[{row};5H{}\x1b[30m{:40}\x1b[0m",
            sgr_bg(target),
            if row == 6 {
                "   c2probe-shift-drag-words   "
            } else {
                ""
            }
        ));
    }
    run.term.write(out.as_bytes());
    let mut got = Vec::new();
    if run.by_hand {
        for (gesture, prompt) in GESTURES {
            run.term
                .write(format!("\x1b[12;3H\x1b[2K{prompt} Then press Enter.").as_bytes());
            let start = now_ms();
            while now_ms() - start < run.wait as f64 {
                let bytes = run.term.read(50);
                if bytes.is_empty() {
                    continue;
                }
                got.push(run.chunk(&bytes, gesture.to_string()));
                if bytes.contains(&b'\r') {
                    break;
                }
            }
            if gesture == "copy" {
                got.extend(run.pause("mouse-copied", json!({})));
            }
        }
    } else {
        got = run.pause(
            "mouse",
            json!({"target": hex(target), "gestures": GESTURES.map(|g| g.0)}),
        );
    }
    run.term
        .write(b"\x1b[?1006l\x1b[?1002l\x1b[?1000l\x1b[0m\x1b[?25h\x1b[?1049l");
    emit(json!({"step": "mouse", "input": got}));
}

/// What a right-click paste would put on the clipboard: one short line,
/// then three lines with Windows line ends.
pub const PASTES: [(&str, &str); 2] = [
    ("paste-one-line", "c2probe line 1"),
    (
        "paste-three-lines",
        "c2probe line 1\r\nc2probe line 2\r\nc2probe line 3",
    ),
];

/// The monitor's mouse modes with bracketed paste (2004) on, as the monitor
/// has them. For each text the sampler puts it on the clipboard
/// (`<name>-set`) and right-clicks in the box (`<name>`); every chunk's
/// `order` shows whether the host pasted, how it framed the text, and where
/// the paste fell between the button's press and release.
fn paste(run: &mut Run) {
    let mut out = String::from(
        "\x1b[?1049h\x1b[?25l\x1b[0m\x1b[2J\x1b[?1000h\x1b[?1002h\x1b[?1006h\x1b[?2004h",
    );
    out.push_str("\x1b[1;3Hc2probe paste: SGR mouse reporting and bracketed paste are on");
    let target = [0xff, 0x00, 0xff];
    for row in 4..10 {
        out.push_str(&format!("\x1b[{row};5H{}{:40}\x1b[0m", sgr_bg(target), ""));
    }
    run.term.write(out.as_bytes());
    for (name, text) in PASTES {
        run.pause(&format!("{name}-set"), json!({"clipboard": text}));
        let got = if run.by_hand {
            run.term.write(
                b"\x1b[12;3H\x1b[2KRight-click inside the box, wait a second, then press Enter.",
            );
            let mut got = Vec::new();
            let start = now_ms();
            while now_ms() - start < run.wait as f64 {
                let bytes = run.term.read(50);
                if bytes.is_empty() {
                    continue;
                }
                got.push(run.chunk(&bytes, name.to_string()));
                // A pasted line end is not the person's Enter.
                if bytes == b"\r" {
                    break;
                }
            }
            got
        } else {
            run.pause(name, json!({"target": hex(target), "clipboard": text}))
        };
        emit(json!({"step": name, "clipboard": text, "input": got}));
    }
    run.term
        .write(b"\x1b[?2004l\x1b[?1006l\x1b[?1002l\x1b[?1000l\x1b[0m\x1b[?25h\x1b[?1049l");
}

/// `size` bytes of printable ASCII that say their own size.
pub fn payload(size: usize) -> Vec<u8> {
    let head = format!("c2probe-{size}:");
    let tail = b"0123456789abcdefghijklmnopqrstuvwxyz"
        .iter()
        .copied()
        .cycle();
    head.bytes().chain(tail).take(size).collect()
}

pub fn print_payload(a: &Args) {
    use std::io::Write;
    let size = a.n("size", 0) as usize;
    std::io::stdout().write_all(&payload(size)).unwrap();
}

/// One OSC 52 write per size, BEL-terminated as the monitor writes it:
/// 1 KiB, exactly the 64 KiB cap, and 100,000 bytes to see the host's own
/// limit. The sampler sets a sentinel before each and reads the clipboard
/// after.
fn clipboard(run: &mut Run) {
    for size in [1024usize, 65_536, 100_000] {
        let before = format!("clipboard-{size}-before");
        run.pause(&before, json!({"size": size}));
        let coded = b64::encode(&payload(size));
        let start = now_ms();
        run.term.write(format!("\x1b]52;c;{coded}\x07").as_bytes());
        let wrote_ms = now_ms() - start;
        let got = run.pause(
            &format!("clipboard-{size}"),
            json!({"size": size, "base64_bytes": coded.len()}),
        );
        emit(
            json!({"step": format!("clipboard-{size}"), "write_ms": wrote_ms.round(), "input": got}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_order_of_a_paste_between_press_and_release() {
        let got = ordered(b"\x1b[<2;5;5M\x1b[200~c2probe line 1\x1b[201~\x1b[<2;5;5m");
        assert_eq!(
            got,
            vec![
                "mouse right press",
                "\\e[200~",
                "c2probe line 1",
                "\\e[201~",
                "mouse right release"
            ]
        );
        assert_eq!(ordered(b"\x1b[<32;5;5M"), vec!["mouse left motion"]);
    }

    #[test]
    fn payload_has_its_size_and_says_it() {
        let p = payload(65_536);
        assert_eq!(p.len(), 65_536);
        assert!(p.starts_with(b"c2probe-65536:0123"));
        assert!(p.iter().all(|b| b.is_ascii_graphic()));
    }

    #[test]
    fn mixes_like_the_monitor() {
        assert_eq!(mix([0x0c; 3], [0xcc; 3], 0.22), [0x36; 3]);
        assert_eq!(mix([0xcc; 3], [0x0c; 3], 0.35), [0x89; 3]);
        assert_eq!(mix([0x0c; 3], [0; 3], 0.5), [6; 3]);
    }

    #[test]
    fn falls_back_to_campbell_and_says_so() {
        let (list, assumed) = look_colours(&Replies::default());
        assert!(assumed);
        assert_eq!(
            list.iter().find(|(n, _)| n == "highlight-22").unwrap().1,
            [0x36; 3]
        );
        let mut r = Replies::default();
        r.foreground = Some([255; 3]);
        r.background = Some([0; 3]);
        r.palette[2] = Some([0, 200, 0]);
        let (list, assumed) = look_colours(&r);
        assert!(!assumed);
        assert_eq!(
            list.iter().find(|(n, _)| n == "fill-30").unwrap().1,
            [0, 60, 0]
        );
    }
}
