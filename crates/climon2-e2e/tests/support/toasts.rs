//! The toasts a packaged monitor showed, whole, each with its colour, for a
//! suite that holds the whole list of them. With no animation and no hold a
//! toast shows whole in one frame and is gone, so it is looked for in every
//! frame the host received ([`super::frames`]), however slow the machine is.
use super::frames;
use climon2_test_term::{Terminal, give_up};
use serde_json::{Value, json};

/// Settings that show each toast whole in one frame at `position`.
pub fn one_frame(position: &str) -> Value {
    json!({
        "animations": false,
        "animation_ms": { "toast_hold": 0 },
        "toast": { "position": position },
    })
}

/// What a link toast says of the relay `name`: its chip, a space, then the
/// label.
pub fn said(name: &str, label: &str) -> String {
    format!(" {name}  {label}")
}

/// What the toast in `frame` says, if it shows one: three rows with a
/// rounded line round one line of text, which no dialog is.
fn toast(frame: &str) -> Option<String> {
    let lines: Vec<Vec<char>> = frame.lines().map(|line| line.chars().collect()).collect();
    lines.windows(3).find_map(|rows| {
        let corners = rows[0].iter().enumerate().filter(|(_, cell)| **cell == '╭');
        corners.map(|(left, _)| left).find_map(|left| {
            let edge = rows[0][left + 1..].iter().take_while(|cell| **cell == '─');
            let right = left + 1 + edge.count();
            let across = |row: &[char]| row.get(left..=right).map(String::from_iter);
            let edge = "─".repeat(right - left - 1);
            let whole = across(&rows[0])? == format!("╭{edge}╮")
                && across(&rows[2])? == format!("╰{edge}╯");
            let line = across(&rows[1]).filter(|_| whole)?;
            let text = line.strip_prefix("│ ")?.strip_suffix(" │")?;
            Some(text.to_owned())
        })
    })
}

/// The toasts `monitor` has shown, in turn. The same toast in two frames
/// one after the other is one.
pub fn toasts(monitor: &Terminal) -> Vec<String> {
    let frames = frames::since(monitor, 0);
    let mut shown: Vec<_> = frames.iter().map(|frame| toast(frame)).collect();
    shown.dedup();
    shown.into_iter().flatten().collect()
}

/// Waits until `monitor` has shown a toast saying `text`.
pub fn toasted(monitor: &Terminal, text: &str) {
    let shown = give_up::poll_for(|| {
        toasts(monitor)
            .iter()
            .any(|toast| toast == text)
            .then_some(())
    });
    assert!(
        shown.is_some(),
        "no toast {text:?} after {:?}:\n{}",
        toasts(monitor),
        monitor.screen()
    );
}

/// Whether the rounded line of a toast saying `text` was written in the
/// foreground `colour` on the host's own background and with no other
/// style: neither bold, reversed nor filled.
pub fn bordered(monitor: &Terminal, text: &str, colour: u8) -> bool {
    let edge = "─".repeat(text.chars().count() + 2);
    let received = String::from_utf8_lossy(&monitor.received()).into_owned();
    let line = |left: char, right: char| format!("\x1b[0;{colour};49m{left}{edge}{right}");
    received.contains(&line('╭', '╮')) && received.contains(&line('╰', '╯'))
}
