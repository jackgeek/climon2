//! Splits what the host sent into sequences, and reads the ones the probes
//! ask about: colour replies, DECRQSS, primary device attributes, the kitty
//! keyboard reply and SGR mouse reports.

use serde_json::{json, Value};

/// One sequence, or one run of other bytes, as the host sent it.
#[derive(Debug, PartialEq)]
pub enum Token {
    Osc(Vec<u8>),
    Dcs(Vec<u8>),
    /// Parameters and intermediates, then the final byte.
    Csi(Vec<u8>, u8),
    Other(Vec<u8>),
}

/// Splits `input` into tokens. An unfinished sequence at the end is kept
/// as `Other`, so nothing is lost.
pub fn tokens(input: &[u8]) -> Vec<Token> {
    let mut out = Vec::new();
    let mut other = Vec::new();
    let mut i = 0;
    while i < input.len() {
        match sequence(&input[i..]) {
            Some((token, used)) => {
                if !other.is_empty() {
                    out.push(Token::Other(std::mem::take(&mut other)));
                }
                out.push(token);
                i += used;
            }
            None => {
                other.push(input[i]);
                i += 1;
            }
        }
    }
    if !other.is_empty() {
        out.push(Token::Other(other));
    }
    out
}

fn sequence(s: &[u8]) -> Option<(Token, usize)> {
    if s.len() < 2 || s[0] != 0x1b {
        return None;
    }
    match s[1] {
        b']' | b'P' => {
            let body = &s[2..];
            let (len, term) = string_end(body)?;
            let content = body[..len].to_vec();
            let token = if s[1] == b']' {
                Token::Osc(content)
            } else {
                Token::Dcs(content)
            };
            Some((token, 2 + len + term))
        }
        b'[' => {
            let at = s[2..].iter().position(|b| (0x40..=0x7e).contains(b))?;
            Some((Token::Csi(s[2..2 + at].to_vec(), s[2 + at]), 3 + at))
        }
        _ => None,
    }
}

/// The length of a string's content and of its terminator, BEL or ST.
fn string_end(body: &[u8]) -> Option<(usize, usize)> {
    for (i, b) in body.iter().enumerate() {
        if *b == 0x07 {
            return Some((i, 1));
        }
        if *b == 0x1b && body.get(i + 1) == Some(&b'\\') {
            return Some((i, 2));
        }
    }
    None
}

/// `rgb:` with 1 to 4 hex digits per channel, scaled to 8 bits.
pub fn rgb(spec: &str) -> Option<[u8; 3]> {
    let parts: Vec<&str> = spec.strip_prefix("rgb:")?.split('/').collect();
    if parts.len() != 3 {
        return None;
    }
    let mut out = [0u8; 3];
    for (slot, part) in out.iter_mut().zip(&parts) {
        if part.is_empty() || part.len() > 4 {
            return None;
        }
        let v = u32::from_str_radix(part, 16).ok()?;
        let max = (1u32 << (4 * part.len())) - 1;
        *slot = ((v * 255 + max / 2) / max) as u8;
    }
    Some(out)
}

/// What the host's replies to the colour and capability queries say.
#[derive(Debug, Default, PartialEq)]
pub struct Replies {
    pub palette: [Option<[u8; 3]>; 16],
    pub foreground: Option<[u8; 3]>,
    pub background: Option<[u8; 3]>,
    /// The SGR DECRQSS reported back, when it was answered as valid.
    pub sgr: Option<String>,
    pub kitty: Option<String>,
    pub da1: Option<String>,
    /// OSC replies that ended with BEL rather than ST.
    pub bel_terminated: usize,
}

pub fn read(input: &[u8]) -> Replies {
    let mut r = Replies::default();
    let mut i = 0;
    while i < input.len() {
        let rest = &input[i..];
        if rest.starts_with(b"\x1b]") {
            if let Some((len, term)) = string_end(&rest[2..]) {
                if term == 1 {
                    r.bel_terminated += 1;
                }
                osc(&mut r, &String::from_utf8_lossy(&rest[2..2 + len]));
            }
        }
        i += 1;
    }
    for t in tokens(input) {
        match t {
            Token::Dcs(body) => {
                let body = String::from_utf8_lossy(&body).to_string();
                if let Some(sgr) = body.strip_prefix("1$r") {
                    r.sgr = Some(sgr.to_string());
                }
            }
            Token::Csi(params, b'c') if params.first() == Some(&b'?') => {
                r.da1 = Some(String::from_utf8_lossy(&params).to_string());
            }
            Token::Csi(params, b'u') if params.first() == Some(&b'?') => {
                r.kitty = Some(String::from_utf8_lossy(&params).to_string());
            }
            _ => {}
        }
    }
    r
}

fn osc(r: &mut Replies, body: &str) {
    let mut parts = body.splitn(3, ';');
    match (parts.next(), parts.next(), parts.next()) {
        (Some("4"), Some(index), Some(spec)) => {
            if let (Ok(i), Some(c)) = (index.parse::<usize>(), rgb(spec)) {
                if i < 16 {
                    r.palette[i] = Some(c);
                }
            }
        }
        (Some("10"), Some(spec), None) => r.foreground = rgb(spec),
        (Some("11"), Some(spec), None) => r.background = rgb(spec),
        _ => {}
    }
}

/// An SGR mouse report, `CSI < b ; x ; y M` or `m`.
pub fn mouse(token: &Token) -> Option<Value> {
    let Token::Csi(params, fin) = token else {
        return None;
    };
    if params.first() != Some(&b'<') || !matches!(fin, b'M' | b'm') {
        return None;
    }
    let text = String::from_utf8_lossy(&params[1..]).to_string();
    let n: Vec<u32> = text
        .split(';')
        .map(|p| p.parse().ok())
        .collect::<Option<_>>()?;
    let [b, x, y] = n[..] else { return None };
    let button = match (b & 0b11, b & 64) {
        (_, 64) => "wheel",
        (0, _) => "left",
        (1, _) => "middle",
        (2, _) => "right",
        _ => "none",
    };
    Some(json!({
        "button": button, "x": x, "y": y,
        "release": *fin == b'm', "motion": b & 32 != 0,
        "shift": b & 4 != 0, "alt": b & 8 != 0, "ctrl": b & 16 != 0, "code": b,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_one_to_four_digits() {
        assert_eq!(rgb("rgb:0c0c/0c0c/0c0c"), Some([12, 12, 12]));
        assert_eq!(rgb("rgb:ff/80/00"), Some([255, 128, 0]));
        assert_eq!(rgb("rgb:f/0/8"), Some([255, 0, 136]));
        assert_eq!(rgb("rgb:ffff/0000/8000"), Some([255, 0, 128]));
        assert_eq!(rgb("rgb:12345/0/0"), None);
        assert_eq!(rgb("#ffffff"), None);
    }

    #[test]
    fn reads_every_reply_in_one_burst() {
        let input = b"\x1b]4;0;rgb:0c0c/0c0c/0c0c\x1b\\\x1b]4;2;rgb:1313/a1a1/0e0e\x07\x1b]10;rgb:cccc/cccc/cccc\x1b\\\x1b]11;rgb:0c0c/0c0c/0c0c\x1b\\\x1bP1$r0;38:2::1:2:3m\x1b\\\x1b[?0u\x1b[?61;4;6;7;14;21;22;23;24;28;32;42c";
        let r = read(input);
        assert_eq!(r.palette[0], Some([12, 12, 12]));
        assert_eq!(r.palette[2], Some([0x13, 0xa1, 0x0e]));
        assert_eq!(r.palette[1], None);
        assert_eq!(r.foreground, Some([0xcc; 3]));
        assert_eq!(r.background, Some([12; 3]));
        assert_eq!(r.sgr.as_deref(), Some("0;38:2::1:2:3m"));
        assert_eq!(r.kitty.as_deref(), Some("?0"));
        assert_eq!(r.da1.as_deref(), Some("?61;4;6;7;14;21;22;23;24;28;32;42"));
        assert_eq!(r.bel_terminated, 1);
    }

    #[test]
    fn an_invalid_decrqss_is_not_an_sgr() {
        assert_eq!(read(b"\x1bP0$r\x1b\\").sgr, None);
    }

    #[test]
    fn splits_text_and_keeps_an_unfinished_tail() {
        let t = tokens(b"ab\x1b[<0;3;4Mc\x1b]52");
        assert_eq!(t[0], Token::Other(b"ab".to_vec()));
        assert_eq!(t[1], Token::Csi(b"<0;3;4".to_vec(), b'M'));
        assert_eq!(t[2], Token::Other(b"c\x1b]52".to_vec()));
    }

    #[test]
    fn reads_modifiers_from_mouse_reports() {
        let m = mouse(&Token::Csi(b"<8;10;5".to_vec(), b'M')).unwrap();
        assert_eq!(
            (
                m["button"].as_str(),
                m["alt"].as_bool(),
                m["shift"].as_bool()
            ),
            (Some("left"), Some(true), Some(false))
        );
        let m = mouse(&Token::Csi(b"<6;1;1".to_vec(), b'm')).unwrap();
        assert_eq!(
            (
                m["button"].as_str(),
                m["shift"].as_bool(),
                m["release"].as_bool()
            ),
            (Some("right"), Some(true), Some(true))
        );
        let m = mouse(&Token::Csi(b"<40;2;2".to_vec(), b'M')).unwrap();
        assert_eq!(
            (m["motion"].as_bool(), m["alt"].as_bool()),
            (Some(true), Some(true))
        );
        assert_eq!(mouse(&Token::Csi(b"?1;2".to_vec(), b'M')), None);
    }
}
