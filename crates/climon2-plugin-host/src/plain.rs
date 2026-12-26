//! Making a plugin's text plain (#905, items 33, 36 and 42; #938, item 8).
//! Whatever a plugin writes for a person to read is untrusted: an error's
//! message, a prompt's text, a line of its standard error. The host shows
//! or logs it only without the characters that are not text of their own:
//! control characters, characters that draw nothing, and those that turn
//! the direction of the text around them. This is the one place that says
//! which they are.

/// The characters, other than control characters, that draw nothing or
/// change how the text around them is drawn, as inclusive ranges: the
/// assigned ones Unicode says a display may leave out, the line and
/// paragraph separators and the annotation marks.
///
/// The joiners U+200C and U+200D and the variation selectors are among
/// them. Some languages are written more correctly with them, but they
/// draw nothing themselves, and the promise that no unseen character of a
/// plugin's reaches a surface has no exception. Text without them stays
/// readable.
const UNSEEN: [(char, char); 18] = [
    ('\u{ad}', '\u{ad}'),
    ('\u{34f}', '\u{34f}'),
    ('\u{61c}', '\u{61c}'),
    ('\u{115f}', '\u{1160}'),
    ('\u{17b4}', '\u{17b5}'),
    ('\u{180b}', '\u{180f}'),
    ('\u{200b}', '\u{200f}'),
    ('\u{2028}', '\u{202e}'),
    ('\u{2060}', '\u{206f}'),
    ('\u{3164}', '\u{3164}'),
    ('\u{fe00}', '\u{fe0f}'),
    ('\u{feff}', '\u{feff}'),
    ('\u{ffa0}', '\u{ffa0}'),
    ('\u{fff9}', '\u{fffb}'),
    ('\u{1bca0}', '\u{1bca3}'),
    ('\u{1d173}', '\u{1d17a}'),
    ('\u{e0000}', '\u{e007f}'),
    ('\u{e0100}', '\u{e01ef}'),
];

/// Every character Unicode gives the property of a quotation mark, and
/// those drawn like a double one, as inclusive ranges.
const QUOTATION_MARKS: [(char, char); 19] = [
    ('"', '"'),
    ('\u{ab}', '\u{ab}'),
    ('\u{bb}', '\u{bb}'),
    ('\u{2ba}', '\u{2ba}'),
    ('\u{2dd}', '\u{2dd}'),
    ('\u{2ee}', '\u{2ee}'),
    ('\u{5f4}', '\u{5f4}'),
    ('\u{2018}', '\u{201f}'),
    ('\u{2033}', '\u{2034}'),
    ('\u{2036}', '\u{2037}'),
    ('\u{2039}', '\u{203a}'),
    ('\u{2e42}', '\u{2e42}'),
    ('\u{3003}', '\u{3003}'),
    ('\u{300c}', '\u{300f}'),
    ('\u{301d}', '\u{301f}'),
    ('\u{fe41}', '\u{fe44}'),
    ('\u{ff02}', '\u{ff02}'),
    ('\u{ff07}', '\u{ff07}'),
    ('\u{ff62}', '\u{ff63}'),
];

fn within(ranges: &[(char, char)], character: char) -> bool {
    let holds = |(first, last): &(char, char)| (*first..=*last).contains(&character);
    ranges.iter().any(holds)
}

fn unseen(character: char) -> bool {
    character.is_control() || within(&UNSEEN, character)
}

/// `text` without the characters that are not text of their own: what a
/// log may hold of a plugin's line.
pub(crate) fn seen(text: &str) -> String {
    text.chars()
        .filter(|character| !unseen(*character))
        .collect()
}

/// A plugin's `words` as one paragraph: each run of white space and line
/// breaks is one space, there is none at either end, and no character is
/// one that is not text of its own.
pub(crate) fn paragraph(words: &str) -> String {
    let spaced = words.chars().map(|character| {
        if character.is_whitespace() {
            ' '
        } else {
            character
        }
    });
    let seen: String = spaced.filter(|character| !unseen(*character)).collect();
    let words: Vec<&str> = seen.split(' ').filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

/// A plugin's `words` as they may stand between a pair of the host's own
/// quotation marks: their first `longest` characters that are text of
/// their own, with an apostrophe in place of every quotation mark, so
/// that nothing in them reads as the end of the quotation.
pub(crate) fn quotable(words: &str, longest: usize) -> String {
    let kept = words.chars().filter(|character| !unseen(*character));
    let unquoted = kept.map(|character| {
        if within(&QUOTATION_MARKS, character) {
            '\''
        } else {
            character
        }
    });
    unquoted.take(longest).collect()
}
