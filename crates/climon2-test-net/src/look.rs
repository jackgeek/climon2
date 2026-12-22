//! What the monitor's terminal interface draws, as a reader of its host's
//! screen text finds it: the header on the band, the small sessions
//! drawer, and a toast. Whoever waits for one of them reads it here: the
//! packaged suites and `climon2-measure`, through `climon2-test-term`,
//! whose `drawer` and `dialog` read the large sessions drawer and the
//! dialogs. The interface's own unit tests read the frames they draw with
//! these too, so a change of the look fails there at once, and not as a
//! measurement that waits for something no longer drawn (#1920).
//!
//! Screen text is its rows joined by line feeds, one character per host
//! column.

/// The header on the band, or the whole status bar with chrome off: the
/// top row after any small drawer's heading, ` c2 … ⌕ ≪ `, without the
/// blank cells before it.
pub fn header(screen: &str) -> &str {
    let band = screen.lines().next().unwrap_or_default();
    let heading = band.strip_prefix(" c2").map(str::trim_start);
    let header = heading.and_then(|marks| marks.strip_prefix("⌕ ≪"));
    header.unwrap_or(band).trim_start()
}

/// Whether the header names the session labelled `label`, a remote one
/// after its `machine: `.
pub fn names(screen: &str, label: &str) -> bool {
    let header = header(screen);
    let labelled = |text: &str| {
        text.strip_prefix(label)
            .is_some_and(|rest| rest.starts_with(' '))
    };
    let remote = header
        .split_once(": ")
        .is_some_and(|(machine, rest)| !machine.contains(' ') && labelled(rest));
    labelled(header) || remote
}

/// How many columns the small sessions drawer shows with chrome on: its
/// rule under the band's ` c2` heading, up to the session frame's `▄`.
pub fn small_drawer(screen: &str) -> Option<usize> {
    let mut rows = screen.lines();
    rows.next().filter(|band| band.starts_with(" c2"))?;
    let below = rows.next()?;
    let frame = below.trim_start_matches('─');
    let columns = below.chars().count() - frame.chars().count();
    (columns > 0 && frame.starts_with('▄')).then_some(columns)
}

/// Whether a toast has begun to show: its border is drawn clockwise from
/// its top-left corner, which the monitor draws nowhere else.
pub fn toast_begun(screen: &str) -> bool {
    screen.contains('┌')
}

/// Whether a toast says `text`: its line starts so after its border and a
/// blank cell. The large sessions drawer's search line can look the same.
pub fn toast_says(screen: &str, text: &str) -> bool {
    screen.contains(&format!("│ {text} "))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The header is the top row's text, after the small drawer's heading
    /// while it shows, with chrome on or off.
    #[test]
    fn the_header_follows_any_drawer_heading() {
        assert_eq!(header(" api    Running \n▄▄▄▄\n"), "api    Running ");
        assert_eq!(header(" c2     ⌕ ≪  api    Running \n"), "api    Running ");
        assert_eq!(header(" c2 ⌕ ≪ api    Running"), "api    Running");
        assert_eq!(header(" c2 notes    Running"), "c2 notes    Running");
        assert_eq!(header(""), "");
    }

    /// The whole label is named, a remote session's after its machine; no
    /// other row names one.
    #[test]
    fn the_header_names_the_whole_label() {
        assert!(names(" s001    Running ", "s001"));
        assert!(names(" c2     ⌕ ≪  s001    Running ", "s001"));
        assert!(!names(" s0012    Running ", "s001"));
        assert!(!names(" s001", "s001"), "cut short");
        assert!(names(" laptop: r006    Running ", "r006"));
        assert!(!names(" a b: r006    Running ", "r006"));
        assert!(!names(" laptop: r0061    Running ", "r006"));
        assert!(!names(" n001    Idle \n s001    Running ", "s001"));
    }

    /// The small drawer is as wide as its rule under its heading, up to
    /// the session frame.
    #[test]
    fn the_small_drawer_is_as_wide_as_its_rule() {
        let shown = " c2     ⌕ ≪  api\n────────────▄▄▄▄\n";
        assert_eq!(small_drawer(shown), Some(12));
        assert_eq!(small_drawer(" c2\n─▄▄▄\n"), Some(1), "just begun");
        assert_eq!(small_drawer(" api    Running\n▄▄▄▄\n"), None);
        assert_eq!(small_drawer(" c2 notes    Running\n▄▄▄▄\n"), None);
        assert_eq!(small_drawer("x\n────▄▄\n"), None, "no heading");
        assert_eq!(small_drawer(" c2 ⌕ ≪ api\n────top\n"), None, "chrome off");
        assert_eq!(small_drawer(" c2"), None);
    }

    /// A toast has begun with its first corner, before it says anything;
    /// it says its whole text.
    #[test]
    fn a_toast_begins_with_its_corner_and_then_says_its_text() {
        let begun = "xx┌───\nxx    \n";
        assert!(toast_begun(begun) && !toast_says(begun, "s001"));
        let whole = "┌──────┐\n│ s001 │\n└──────┘\n";
        assert!(toast_begun(whole) && toast_says(whole, "s001"));
        assert!(!toast_says(whole, "s00"));
        assert!(!toast_begun("╭─ sessions ─╮\n│ s001 │\n"));
    }
}
