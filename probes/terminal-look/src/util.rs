//! Arguments, the wall clock, JSON records and readable bytes.

use serde_json::{json, Value};
use std::io::Write;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Args(Vec<String>);

impl Args {
    pub fn new(v: &[String]) -> Self {
        Args(v.to_vec())
    }
    pub fn get(&self, k: &str) -> Option<String> {
        let key = format!("--{k}");
        let at = self.0.iter().position(|s| *s == key)?;
        self.0.get(at + 1).cloned()
    }
    pub fn n(&self, k: &str, d: u64) -> u64 {
        self.get(k).map(|v| v.parse().expect(k)).unwrap_or(d)
    }
    pub fn flag(&self, k: &str) -> bool {
        self.0.iter().any(|s| *s == format!("--{k}"))
    }
    /// The words that are neither an option nor an option's value.
    pub fn words(&self) -> Vec<String> {
        let valued = [
            "--out", "--sync", "--hold", "--wait", "--png", "--expect", "--rgb", "--tag",
        ];
        let mut out = Vec::new();
        let mut skip = false;
        for s in &self.0 {
            if skip {
                skip = false;
            } else if valued.contains(&s.as_str()) {
                skip = true;
            } else if !s.starts_with("--") {
                out.push(s.clone());
            }
        }
        out
    }
}

pub fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs_f64()
        * 1000.0
}

/// Appends one JSON line to `--out`, adding the wall clock.
pub fn emit(mut v: Value) {
    if let Value::Object(m) = &mut v {
        m.insert("t_ms".into(), json!(now_ms()));
    }
    let path = std::env::var("PROBE_OUT").expect("--out is required: stdout is the terminal");
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .expect("open --out");
    f.write_all(format!("{v}\n").as_bytes()).unwrap();
}

/// Bytes as readable text: printable ASCII and valid UTF-8 as they are,
/// ESC as `\e`, BEL as `\a`, other control bytes as `\xNN`.
pub fn shown(bytes: &[u8]) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '\x1b' => out.push_str("\\e"),
            '\x07' => out.push_str("\\a"),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 || c == '\x7f' => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

pub fn hex(rgb: [u8; 3]) -> String {
    format!("{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    let s = s.trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    let at = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([at(0)?, at(2)?, at(4)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_control_bytes_readably() {
        assert_eq!(
            shown(b"\x1b]11;rgb:0c0c/0c0c/0c0c\x1b\\"),
            "\\e]11;rgb:0c0c/0c0c/0c0c\\e\\\\"
        );
        assert_eq!(shown(b"\x1b[?62;4c\x07\x03"), "\\e[?62;4c\\a\\x03");
        assert_eq!(shown("\u{1f517} x".as_bytes()), "\u{1f517} x");
    }

    #[test]
    fn words_skip_option_values() {
        let a = Args::new(&[
            "--out".into(),
            "o".into(),
            "title".into(),
            "--hold".into(),
            "5".into(),
            "mouse".into(),
            "--by-hand".into(),
        ]);
        assert_eq!(a.words(), vec!["title", "mouse"]);
        assert_eq!(a.n("hold", 0), 5);
        assert!(a.flag("by-hand"));
    }

    #[test]
    fn hex_round_trips() {
        assert_eq!(parse_hex("#3a5f81"), Some([0x3a, 0x5f, 0x81]));
        assert_eq!(hex([0x3a, 0x5f, 0x81]), "3a5f81");
        assert_eq!(parse_hex("3a5f8"), None);
    }
}
