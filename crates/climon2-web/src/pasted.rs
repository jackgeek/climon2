//! What a session is typed for a text that a user pastes (web view
//! protocol, `part`). The monitor library brackets it as the program asked
//! (ADR 0012), and takes it as it is, so whatever may not be in a paste is
//! left out here: it holds text, tabs and the ends of lines.
//!
//! In a terminal the program that shows the terminal does this. In a browser
//! nobody does, and what a user copies from another page may hold characters
//! that they never saw.

/// The bytes that a paste of `text` types: every end of a line is one
/// carriage return, as the Enter key's, and no other control is left.
pub(crate) fn bytes(text: &str) -> Vec<u8> {
    let lines = text.replace("\r\n", "\r").replace('\n', "\r");
    let kept = lines.chars().filter(|character| match character {
        '\t' | '\r' => true,
        other => !other.is_control(),
    });
    kept.collect::<String>().into_bytes()
}

#[cfg(test)]
mod tests {
    // Each expectation is written from the web view protocol's page of
    // `part`.
    use super::*;

    /// Text and tabs are typed as they are, and each end of a line, however
    /// it is written, as one carriage return.
    #[test]
    fn wterm_05_a_line_end_is_a_carriage_return_and_text_is_left_as_it_is() {
        let text = "one\r\ntwo\nthree\rfour\t日本 😀\n\n\r\r\n";
        let typed = "one\rtwo\rthree\rfour\t日本 😀\r\r\r\r";
        assert_eq!(bytes(text), typed.as_bytes());
        assert_eq!(bytes(""), b"");
    }

    /// No other control is typed, in either set, so no paste holds a key, a
    /// control sequence or the end of a paste.
    #[test]
    fn wterm_05_no_other_control_is_typed() {
        let controls = ('\0'..='\u{1f}').chain('\u{7f}'..='\u{9f}');
        let controls = controls.filter(|control| !"\t\r\n".contains(*control));
        let all: Vec<char> = controls.collect();
        assert_eq!(all.len(), 32 - 3 + 33);
        for control in all {
            assert_eq!(bytes(&format!("a{control}b")), b"ab", "{control:?}");
        }
        assert_eq!(bytes("a\u{1b}[201~b"), b"a[201~b");
        assert_eq!(bytes("\u{a0}~ "), "\u{a0}~ ".as_bytes());
    }
}
