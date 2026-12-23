//! How the note wraps to its field (annotations.md, "Layout") and to the
//! sessions list's annotations pane, and a question to its box: each of its
//! lines breaks after a space where one fits, otherwise inside the word,
//! and the spaces at a break hang past the row's end. Pure.
use std::ops::Range;
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// The variation selector that asks for a character's emoji form.
const EMOJI: char = '\u{fe0f}';

/// The rows `text` takes in a field `width` cells wide, as byte ranges:
/// one or more for each of its lines, whose line feeds are in none.
pub(crate) fn rows(text: &str, width: usize) -> Vec<Range<usize>> {
    let mut rows = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        rows.extend(broken(line, width).map(|row| start + row.start..start + row.end));
        start += line.len() + 1;
    }
    rows
}

/// The rows `line`, which has no line feed, takes.
fn broken(line: &str, width: usize) -> impl Iterator<Item = Range<usize>> {
    let mut starts = vec![0];
    // Where the word being read starts, and the row's cells before `at`.
    let (mut word, mut cells) = (0, 0);
    for (at, character) in line.char_indices() {
        let wide = wide(character, &line[at + character.len_utf8()..]);
        if matches!(character, ' ' | '\t') {
            word = at + 1;
        } else {
            while cells + wide > width {
                let start = starts[starts.len() - 1];
                if start == at {
                    break;
                }
                let next = [at, word][usize::from(word > start)];
                starts.push(next);
                cells = self::cells(&line[next..at]);
            }
        }
        cells += wide;
    }
    let ends: Vec<_> = starts[1..].iter().copied().chain([line.len()]).collect();
    starts.into_iter().zip(ends).map(|(start, end)| start..end)
}

/// The cells `character` takes before `rest`: in its emoji form, which a
/// selector after it asks for and which can be wider, as many as that does.
fn wide(character: char, rest: &str) -> usize {
    if rest.starts_with(EMOJI) {
        return format!("{character}{EMOJI}").width();
    }
    character.width().unwrap_or(1)
}

/// The cells `text` takes on a row, a tab being drawn as a space.
pub(super) fn cells(text: &str) -> usize {
    drawn(text).width()
}

/// `text` as a row shows it: each tab as a space.
pub(crate) fn drawn(text: &str) -> String {
    text.replace('\t', " ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wrapped(text: &str, width: usize) -> Vec<&str> {
        rows(text, width)
            .into_iter()
            .map(|row| &text[row])
            .collect()
    }

    /// ANN-02 (pure supplement, #1493): a long line breaks after a space,
    /// a word longer than the field inside the word, and a wide character
    /// is never split; every line has a row, an empty one too.
    #[test]
    fn ann_02_the_note_wraps_at_spaces_and_inside_long_words() {
        assert_eq!(wrapped("", 5), [""]);
        assert_eq!(wrapped("ab\n\ncd", 5), ["ab", "", "cd"]);
        assert_eq!(wrapped("abcde", 5), ["abcde"]);
        assert_eq!(wrapped("ab cde fg", 5), ["ab ", "cde ", "fg"]);
        assert_eq!(wrapped("ab cd ef", 5), ["ab cd ", "ef"]);
        assert_eq!(wrapped("abcdefgh", 3), ["abc", "def", "gh"]);
        assert_eq!(wrapped("a bcdefgh", 3), ["a ", "bcd", "efg", "h"]);
        assert_eq!(wrapped("ab\tcde", 5), ["ab\t", "cde"]);
        assert_eq!(wrapped("abc\td", 3), ["abc\t", "d"]);
        assert_eq!(wrapped("界界界", 5), ["界界", "界"]);
        assert_eq!(wrapped("a bbb界", 4), ["a ", "bbb", "界"]);
        assert_eq!(wrapped("abc   d", 3), ["abc   ", "d"]);
        assert_eq!(wrapped("ab", 0), ["a", "b"]);
    }

    /// ANN-02 and DRW-02 (pure supplement, #1491): a character in its emoji
    /// form takes two cells, so no row is wider than its field; a combining
    /// mark takes none and stays with its letter.
    #[test]
    fn ann_02_a_row_is_as_wide_as_its_text_shows() {
        let heart = "❤\u{fe0f}";
        let two = heart.repeat(2);
        assert_eq!(wrapped(&heart.repeat(3), 5), [two.as_str(), heart]);
        assert_eq!(wrapped(&heart.repeat(2), 4), [two.as_str()]);
        assert_eq!(wrapped("❤❤❤", 2), ["❤❤", "❤"]);
        assert_eq!(wrapped("e\u{301}e\u{301}e", 2), ["e\u{301}e\u{301}", "e"]);
    }

    /// ANN-02 (pure supplement, #1493): a tab, which a paste can bring
    /// into the note, takes and shows one space.
    #[test]
    fn ann_02_a_tab_shows_as_a_space() {
        assert_eq!((drawn("a\tb").as_str(), cells("a\t界")), ("a b", 4));
    }
}
