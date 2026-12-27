//! A bounded plain-text snapshot of a session's screen and history (spec
//! #1300, "A bounded plain-text snapshot"; #1318), for a consumer's copy
//! panel: each row as plain text, saying whether it wraps. The screen
//! comes whole, then history from newest to oldest until the consumer's
//! byte limit, cut at whole rows, and the snapshot says whether older
//! history was left out. While a consumer holds it, its memory counts
//! against `memory.total_bytes`; a snapshot that would not fit what is
//! left of it is refused.
use climon2_vt::view::{History, Row, Rows, Screen, View};
use std::{
    mem,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
};

/// One row of a snapshot.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Line {
    /// Each character with its combining marks, a wide character once,
    /// trailing blanks trimmed. Where it [`wraps`](Self::wraps) they are
    /// kept: they lie between its text and what follows on the next row.
    pub text: Box<str>,
    /// The row's text goes on past its last column onto the next row.
    pub wraps: bool,
}

impl Line {
    fn of(row: Row<'_>) -> Self {
        Self {
            text: row.running_text().into_boxed_str(),
            wraps: row.wraps(),
        }
    }

    /// The memory the line holds: its text and the line itself. A
    /// snapshot's limit and its charge are the sum over its lines.
    pub fn bytes(&self) -> usize {
        self.text.len() + mem::size_of::<Self>()
    }
}

/// Why no snapshot was taken.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Refused {
    /// The session shows nothing to copy: it has no row, or its canvas
    /// shows no terminal content (the take control screen, nothing
    /// yet, or no content).
    NoContent,
    /// Its screen alone is over the limit.
    TooLarge,
    /// The monitor's memory budget has no room for it.
    NoRoom,
}

/// A session's screen and history as plain text, top row first. Its
/// memory counts against the monitor's budget until it is dropped.
#[derive(Debug)]
pub struct Snapshot {
    lines: Vec<Line>,
    left_out: bool,
    bytes: usize,
    held: Held,
}

impl Snapshot {
    /// A snapshot of `lines` that no monitor took, for a consumer's tests.
    #[cfg(feature = "test-hooks")]
    pub fn holding(lines: Vec<Line>, left_out: bool) -> Self {
        let bytes = lines.iter().map(Line::bytes).sum();
        Self {
            lines,
            left_out,
            bytes,
            held: Held(Arc::new(bytes.into())),
        }
    }

    /// The rows, top first: the history kept, oldest first, then the
    /// screen's rows. On the alternate screen, its rows alone.
    pub fn lines(&self) -> &[Line] {
        &self.lines
    }

    /// Whether older history was left out: cut at the limit, or discarded
    /// by the model before the snapshot was taken.
    pub fn left_out(&self) -> bool {
        self.left_out
    }

    /// The memory the snapshot holds, which is at most its limit.
    pub fn bytes(&self) -> usize {
        self.bytes
    }
}

impl Drop for Snapshot {
    fn drop(&mut self) {
        self.held.0.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

/// The bytes every snapshot not yet dropped holds together.
#[derive(Clone, Debug, Default)]
pub(crate) struct Held(Arc<AtomicUsize>);

impl Held {
    pub(crate) fn bytes(&self) -> usize {
        self.0.load(Ordering::Relaxed)
    }
}

/// Whether `bytes` are within `limit`; refused as having no room when they
/// are but are over `room`.
fn within(bytes: usize, limit: usize, room: usize) -> Result<bool, Refused> {
    match (bytes <= limit, bytes <= room) {
        (false, _) => Ok(false),
        (true, false) => Err(Refused::NoRoom),
        (true, true) => Ok(true),
    }
}

/// A snapshot of what `view` shows, at most `limit` bytes, charged to
/// `held`: its screen whole, refused as too large over the limit, then
/// history newest first while the next row fits. Refused as having no room
/// once it would be over `room`.
pub(crate) fn take(
    view: &View<'_>,
    limit: usize,
    room: usize,
    held: &Held,
) -> Result<Snapshot, Refused> {
    let (screen, history) = parts(view);
    let screen: Vec<Line> = screen.iter().map(Line::of).collect();
    let mut kept = Kept {
        lines: Vec::new(),
        bytes: screen.iter().map(Line::bytes).sum(),
        left_out: history.is_some_and(|history| history.truncated),
    };
    if !within(kept.bytes, limit, room)? {
        return Err(Refused::TooLarge);
    }
    let older = history.iter().flat_map(|history| history.rows.iter().rev());
    kept.older(older, limit, room)?;
    Ok(kept.snapshot(screen, held))
}

/// The active screen's rows, and the normal screen's history when it is
/// the active one.
fn parts<'a>(view: &View<'a>) -> (Rows<'a>, Option<History<'a>>) {
    match view.screen() {
        Screen::Normal { rows, history } => (rows, Some(history)),
        Screen::Alternate { rows } => (rows, None),
    }
}

/// What a snapshot keeps so far.
struct Kept {
    /// History rows, newest first.
    lines: Vec<Line>,
    /// The screen's rows and `lines` together.
    bytes: usize,
    left_out: bool,
}

impl Kept {
    /// Keeps each of `rows`, newest first, while it fits `limit`; any left
    /// are left out.
    fn older<'a>(
        &mut self,
        rows: impl Iterator<Item = Row<'a>>,
        limit: usize,
        room: usize,
    ) -> Result<(), Refused> {
        for row in rows {
            let line = Line::of(row);
            let bytes = self.bytes + line.bytes();
            if !within(bytes, limit, room)? {
                self.left_out = true;
                break;
            }
            self.bytes = bytes;
            self.lines.push(line);
        }
        Ok(())
    }

    /// The history kept, oldest first, above `screen`, charged to `held`.
    fn snapshot(mut self, screen: Vec<Line>, held: &Held) -> Snapshot {
        self.lines.reverse();
        self.lines.extend(screen);
        self.lines.shrink_to_fit();
        held.0.fetch_add(self.bytes, Ordering::Relaxed);
        Snapshot {
            lines: self.lines,
            left_out: self.left_out,
            bytes: self.bytes,
            held: held.clone(),
        }
    }
}

/// Snapshots of models fed terminal fixtures, every expectation written by
/// hand from the sequences' definitions (#1318).
#[cfg(test)]
mod tests {
    use super::*;
    use climon2_vt::{Geometry, Limits, Model, Parser};

    /// The memory a line takes beside its text.
    const ROW: usize = mem::size_of::<Line>();

    /// Room for anything these tests take.
    const ROOMY: usize = 1 << 30;

    /// A 4x2 model keeping at most `history_rows` rows, fed `bytes`.
    fn fed(history_rows: usize, bytes: &str) -> Model {
        let geometry = Geometry::for_host(4, 2).unwrap();
        let limits = Limits {
            bytes: 64 << 20,
            history_rows,
            history_bytes: usize::MAX,
        };
        let mut model = Model::new(geometry, limits).unwrap();
        model.feed(&mut Parser::new(), bytes.as_bytes()).unwrap();
        model
    }

    /// Five rows: `one`, `two`, `thre` wrapping onto `e`, then a wide
    /// character and an `e` with a combining acute accent. The screen shows
    /// the last two; history holds the first three.
    const FIVE: &str = "one\r\ntwo\r\nthree\r\n\u{4e2d}e\u{301}";

    /// The screen's two rows of [`FIVE`], and their bytes.
    const SCREEN: usize = (1 + ROW) + (6 + ROW);

    fn line(text: &str, wraps: bool) -> Line {
        Line {
            text: text.into(),
            wraps,
        }
    }

    /// What a snapshot of `model` within `limit` and `room` holds: its
    /// lines, whether older history was left out and its bytes.
    fn taken(
        model: &Model,
        limit: usize,
        room: usize,
    ) -> Result<(Vec<Line>, bool, usize), Refused> {
        let snapshot = take(&model.view(), limit, room, &Held::default())?;
        let lines = snapshot.lines().to_vec();
        Ok((lines, snapshot.left_out(), snapshot.bytes()))
    }

    /// The exact rows: history oldest first, then the screen, each row's
    /// plain text and whether it wraps; nothing left out, and the bytes are
    /// each row's text and its line.
    #[test]
    fn a_snapshot_holds_history_then_the_screen_as_plain_rows() {
        let all = SCREEN + (4 + ROW) + 2 * (3 + ROW);
        assert_eq!(
            taken(&fed(100, FIVE), all, ROOMY),
            Ok((
                vec![
                    line("one", false),
                    line("two", false),
                    line("thre", true),
                    line("e", false),
                    line("\u{4e2d}e\u{301}", false),
                ],
                false,
                all
            ))
        );
    }

    /// A row that wraps after a blank keeps it, so that the text that goes
    /// on over two rows is whole: `one`, a blank and `two` are no `onetwo`.
    /// The column that a wide character had no room in is no blank.
    #[test]
    fn a_row_that_wraps_keeps_the_blank_before_the_next() {
        let taken = |bytes| taken(&fed(100, bytes), ROOMY, ROOMY).unwrap().0;
        assert_eq!(taken("one two"), [line("one ", true), line("two", false)]);
        let wide = [line("one", true), line("\u{4e2d}", false)];
        assert_eq!(taken("one\u{4e2d}"), wide);
    }

    /// On the alternate screen, its rows alone: the normal screen's
    /// history is not shown, so nothing is left out.
    #[test]
    fn on_the_alternate_screen_a_snapshot_holds_its_rows_alone() {
        let model = fed(100, &format!("{FIVE}\x1b[?1049h\x1b[Hab\r\n  c"));
        let lines = vec![line("ab", false), line("  c", false)];
        let bytes = (2 + ROW) + (3 + ROW);
        assert_eq!(taken(&model, ROOMY, ROOMY), Ok((lines, false, bytes)));
    }

    /// The cut at the limit: history is kept newest first while the next
    /// whole row fits, and the rest is left out. One byte short of the next
    /// row keeps it out; at the limit exactly, everything is kept.
    #[test]
    fn history_is_cut_at_whole_rows_newest_first_at_the_limit() {
        let model = fed(100, FIVE);
        let rows = |limit| {
            taken(&model, limit, ROOMY).map(|(lines, left_out, bytes)| {
                let texts: Vec<_> = lines.iter().map(|line| line.text.to_string()).collect();
                (texts, left_out, bytes)
            })
        };
        let screen = || vec!["e".to_owned(), "\u{4e2d}e\u{301}".to_owned()];
        let with = |older: &[&str]| {
            let mut texts: Vec<String> = older.iter().map(|text| text.to_string()).collect();
            texts.extend(screen());
            texts
        };
        let thre = SCREEN + 4 + ROW;
        let two = thre + 3 + ROW;
        let one = two + 3 + ROW;
        assert_eq!(rows(SCREEN), Ok((screen(), true, SCREEN)));
        assert_eq!(rows(thre - 1), Ok((screen(), true, SCREEN)));
        assert_eq!(rows(thre), Ok((with(&["thre"]), true, thre)));
        assert_eq!(rows(two - 1), Ok((with(&["thre"]), true, thre)));
        assert_eq!(rows(two), Ok((with(&["two", "thre"]), true, two)));
        assert_eq!(rows(one - 1), Ok((with(&["two", "thre"]), true, two)));
        assert_eq!(rows(one), Ok((with(&["one", "two", "thre"]), false, one)));
    }

    /// History the model already discarded is left out, though every row it
    /// keeps fits.
    #[test]
    fn history_the_model_discarded_is_left_out() {
        let model = fed(1, FIVE);
        let lines = vec![
            line("thre", true),
            line("e", false),
            line("\u{4e2d}e\u{301}", false),
        ];
        let bytes = SCREEN + 4 + ROW;
        assert_eq!(taken(&model, ROOMY, ROOMY), Ok((lines, true, bytes)));
    }

    /// A screen over the limit alone is refused as too large, even with no
    /// room either; at the limit it is taken.
    #[test]
    fn a_screen_over_the_limit_is_refused_as_too_large() {
        let model = fed(100, FIVE);
        assert_eq!(taken(&model, SCREEN - 1, ROOMY), Err(Refused::TooLarge));
        assert_eq!(taken(&model, SCREEN - 1, 0), Err(Refused::TooLarge));
        assert!(taken(&model, SCREEN, SCREEN).is_ok());
    }

    /// The refusal with no room: a snapshot within its limit that would be
    /// over the room left is refused, whether its screen or its history
    /// takes it over; with exactly that room, it is taken.
    #[test]
    fn a_snapshot_over_the_room_left_is_refused() {
        let model = fed(100, FIVE);
        let thre = SCREEN + 4 + ROW;
        assert_eq!(taken(&model, ROOMY, SCREEN - 1), Err(Refused::NoRoom));
        assert_eq!(taken(&model, thre, thre - 1), Err(Refused::NoRoom));
        assert_eq!(
            taken(&model, thre, thre).map(|(_, _, bytes)| bytes),
            Ok(thre)
        );
        assert_eq!(
            taken(&model, SCREEN, SCREEN).map(|(_, _, bytes)| bytes),
            Ok(SCREEN)
        );
    }

    /// Each snapshot's bytes are held while it lives and released when it
    /// is dropped; a refused one holds nothing.
    #[test]
    fn a_snapshot_holds_its_bytes_until_it_is_dropped() {
        let model = fed(100, FIVE);
        let held = Held::default();
        let first = take(&model.view(), SCREEN, ROOMY, &held).unwrap();
        assert_eq!(held.bytes(), SCREEN);
        let second = take(&model.view(), ROOMY, ROOMY, &held).unwrap();
        assert_eq!(held.bytes(), SCREEN + second.bytes());
        assert!(take(&model.view(), ROOMY, 0, &held).is_err());
        drop(first);
        assert_eq!(held.bytes(), second.bytes());
        drop(second);
        assert_eq!(held.bytes(), 0);
    }
}
