//! #860's Measure case (#946; CHR-12, DRW-11; chrome.md and
//! sessions-drawer.md, "Animation"): on the boundary geometry with its
//! largest population, the monitor's focused small sessions drawer moves to
//! large with `/` and back with Escape, once a second, fading its text out,
//! moving, and fading the new text in, over the session's cells, which fade
//! as the drawer covers them. Each change is timed from its key until its
//! end state shows with nothing faded. Meanwhile one row of the host is
//! watched for a faded cell, and the monitor's log for the overruns that
//! skip a change's fades. Every session writes in the background, s001
//! too, so the cells it covers hold text.

use super::{
    Bench, Fleet, Measured, NO_COLOURS, PROBE, Probes, Replies, SETUP, connected,
    drawer::{select, shows},
    host, logs,
    sampler::{Sampler, Watched},
    until,
};
use crate::harness::within::Within;
use crate::{
    evaluate::Probe,
    fades::{Fades, MOST_FPS, default_fps},
    matrix::Case,
    sample,
};
use climon2_core::config::tui::{DrawerWidths, Width};
use climon2_test_term::{
    Cell, Color, Terminal,
    drawer::{any, large},
    look::small_drawer,
};
use serde_json::{Value, json};
use std::{
    io,
    time::{Duration, Instant},
};

/// A host that answers the colour queries: a grey foreground on black, as
/// the packaged suites' (`sessions_drawer.rs`).
const REPLIES: &[(usize, [u8; 3])] = &[(256, [200, 200, 200]), (257, [0, 0, 0])];
/// Ctrl+S: opens the sessions drawer small, with focus in it.
const FOCUS: &str = "\x13";
/// `/` in the focused small drawer moves it to large, searching.
const ENLARGE: &str = "/";

/// The case's runs, each `monitor.limits` (or the defaults) and the
/// host's colour replies: with them at the default frame cap and at the
/// highest, then without them at the default, where nothing fades.
pub(super) fn runs() -> [(Option<Value>, Replies); 3] {
    [
        (None, REPLIES),
        (Some(json!({ "ui": { "fps": MOST_FPS } })), REPLIES),
        (None, NO_COLOURS),
    ]
}

/// The host a run's monitor paints on: its colour replies and the frame
/// cap the run's limits set.
pub(super) struct Host {
    colours: Replies,
    fps: u32,
}

impl Host {
    /// The host of a run with `limits` and `colours`.
    pub(super) fn of(limits: Option<&Value>, colours: Replies) -> Self {
        let set = limits.and_then(|limits| limits["ui"]["fps"].as_u64());
        let fps = set.map_or_else(default_fps, |fps| u32::try_from(fps).unwrap_or(u32::MAX));
        Self { colours, fps }
    }
}

/// The small sessions drawer's width at rest on a host `cols` wide: the
/// default settings', on a host wide enough not to show it collapsed. Its rule shows from the slide's first frames, so
/// that it shows at all does not say that it has stopped (#1920).
fn resting(cols: u16) -> usize {
    let widths = DrawerWidths::default();
    match widths.small {
        Width::Cells(cells) => cells.into(),
        Width::Percent(percent) => {
            let wanted = usize::from(cols) * usize::from(percent) / 100;
            wanted.max(widths.small_min.into())
        }
    }
}

/// Where a change heads.
#[derive(Clone, Copy)]
enum Toward {
    /// The large drawer, with `/`.
    Large,
    /// The small drawer at rest, this wide, with Escape.
    Small(usize),
}

/// Whether any of `cells` is faded: drawn in a direct colour, which with
/// these colour replies only a fade draws. The monitor's environment names
/// no 24-bit colour (`COLORTERM`), so nothing at rest is drawn in one: not a
/// dialog's line, its backdrop or the highlight.
fn faded(cells: &[Cell]) -> bool {
    cells
        .iter()
        .any(|cell| matches!(cell.foreground, Color::Rgb(..)))
}

/// Whether `screen` shows the end state a change heads for: the large
/// drawer drawn whole, or the small one at rest and no large one. Without
/// the colour replies, the large drawer's frame moves with its text
/// clipped inside, so the small drawer's rule shows before it is at rest.
fn ended(toward: Toward, screen: &str) -> bool {
    match toward {
        Toward::Large => large(screen).is_some(),
        Toward::Small(width) => small_drawer(screen) == Some(width) && !any(screen),
    }
}

/// One change toward `toward`: from its key until its end state shows on
/// `terminal` with nothing faded on `row`, and whether `row` showed a
/// faded cell meanwhile.
fn change(terminal: &mut Terminal, toward: Toward, row: usize) -> (Option<Duration>, bool) {
    let seen = std::cell::Cell::new(false);
    let start = Instant::now();
    let pressed = match toward {
        Toward::Large => terminal.send(ENLARGE),
        Toward::Small(_) => host::escape(terminal),
    };
    if pressed.is_err() {
        return (None, false);
    }
    let done = terminal.wait_for_screen_and_row_within(PROBE, row, |screen, cells| {
        let fading = faded(cells);
        seen.set(seen.get() || fading);
        ended(toward, screen) && !fading
    });
    (done.ok().map(|()| start.elapsed()), seen.get())
}

impl Bench {
    /// The monitor on `host`, ready, s001 selected and the small drawer
    /// focused; then each second one change between small and large.
    pub(super) fn fades(
        &self,
        case: &Case,
        fleet: &mut Fleet,
        probes: &mut Probes,
        on: Host,
    ) -> io::Result<Measured> {
        let spawned = Instant::now();
        let mut terminal = self.spawn_on(case, fleet, &["monitor"], on.colours)?;
        let live = fleet.live();
        let (admitted, ready) = connected(&fleet.baseline, &live, live.len() as u32, spawned);
        probes.record(Probe::Readiness, Some(ready));
        select(&mut terminal, "s001", false)?;
        let rest = resting(case.geometry.cols);
        terminal.send(FOCUS)?;
        terminal.wait_for_screen_within(SETUP, |screen| {
            ended(Toward::Small(rest), screen) && shows(screen, "s001", false)
        })?;
        let sampler = Sampler::start(
            Watched {
                clients: vec![host::pid(&terminal)],
                daemons: fleet.daemons(),
                relays: Vec::new(),
                expected: live.len() as u32,
            },
            fleet.baseline.clone(),
        );
        let home = fleet.user.climon2_home();
        let overruns = || Fades::overruns(&logs(&home, ""));
        let row = usize::from(case.geometry.rows) / 4;
        let mut fades = Fades {
            fps: on.fps,
            colour_replies: !on.colours.is_empty(),
            ..Fades::default()
        };
        let mark = terminal.received_total();
        let start = Instant::now();
        let mut second = 0u32;
        while start.elapsed() < self.window {
            until(start + Duration::from_secs(second.into()));
            let before = overruns();
            let toward = if second.is_multiple_of(2) {
                Toward::Large
            } else {
                Toward::Small(rest)
            };
            let (took, seen) = change(&mut terminal, toward, row);
            probes.record(Probe::DrawerChange, took);
            fades.changes += 1;
            fades.faded += u32::from(seen);
            fades.overran += u32::from(overruns() > before);
            second += 1;
        }
        let display_bytes = terminal.received_total() - mark;
        let components = sample::components(host::client(&terminal));
        probes.record(Probe::ExitStart, super::monitor::exit(&mut terminal));
        Ok(Measured {
            admitted: Some(admitted.len() as u32),
            relay: None,
            fades: Some(fades),
            sampled: sampler.finish(),
            components,
            display_bytes,
            notes: vec![format!(
                "#860: the focused small drawer moves to large with / and back with Escape once \
                 a second, the host {} the colour queries, at {} fps; row {row} is watched for \
                 faded cells and the monitor's log for overruns",
                if fades.colour_replies {
                    "answering"
                } else {
                    "answering none of"
                },
                on.fps
            )],
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The case's runs: colour replies at the default cap and at 120, then
    /// none at the default; each run's host reads its cap from its limits.
    #[test]
    fn the_fades_run_with_and_without_colour_replies_and_at_the_highest_cap() {
        let runs = runs();
        let hosts: Vec<(u32, bool)> = runs
            .iter()
            .map(|(limits, colours)| {
                let host = Host::of(limits.as_ref(), colours);
                (host.fps, !host.colours.is_empty())
            })
            .collect();
        assert_eq!(hosts, [(30, true), (120, true), (30, false)]);
    }

    /// The band over the small drawer `width` wide, and the row under it.
    fn small(width: usize) -> String {
        let (gap, rule) = (width - 7, "─".repeat(width));
        format!(" c2{:gap$}⌕ ≪  s001\n{rule}▄▄▄▄\n", "")
    }

    /// The large drawer is the end of `/`; the small drawer at rest with
    /// no large one, the end of Escape.
    #[test]
    fn each_change_ends_where_its_key_heads() {
        let sessions = small(23);
        assert!(ended(Toward::Small(23), &sessions));
        assert!(!ended(Toward::Small(30), &sessions));
        assert!(!ended(Toward::Large, &sessions));
        let moving = format!("{sessions}╭─ sessions ─╮\n");
        assert!(!ended(Toward::Small(23), &moving), "still moving");
    }

    /// The small drawer is waited for at the width it rests at, 15% of
    /// the host and at least 30 cells, not at one it slides through (#1920).
    #[test]
    fn the_small_drawer_rests_at_its_default_width() {
        assert_eq!([120, 500].map(resting), [30, 75]);
        assert!(ended(Toward::Small(resting(500)), &small(75)));
        assert!(!ended(Toward::Small(resting(500)), &small(22)), "sliding");
    }

    /// Only a direct colour is a fade: the default, ANSI and palette
    /// colours a frame at rest uses are not.
    #[test]
    fn a_faded_cell_is_drawn_in_a_direct_colour() {
        let cell = |foreground| Cell {
            foreground,
            ..Cell::default()
        };
        assert!(!faded(&[cell(Color::Default), cell(Color::Palette(8))]));
        assert!(faded(&[
            cell(Color::Default),
            cell(Color::Rgb(100, 100, 100))
        ]));
    }
}
