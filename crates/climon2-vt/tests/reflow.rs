mod support;

use climon2_vt::{Geometry, Vt};
use support::*;

/// What a fresh host of the session's size shows after the restoration:
/// its history, its screen, and its cursor's line and column.
fn shown(vt: &mut Vt) -> (Vec<String>, Vec<String>, (i32, usize)) {
    let geometry = vt.geometry();
    let bytes = restored(vt);
    let host = host(geometry.cols().into(), geometry.rows().into(), &bytes);
    let (line, column, _) = cursor(&host);
    let history = history(&host);
    let held = history.iter().skip_while(|row| row.is_empty());
    (held.cloned().collect(), screen(&host), (line, column))
}

fn rows(rows: [&str; 6]) -> Vec<String> {
    rows.map(str::to_owned).to_vec()
}

/// TRM-03 (crate case, #2031): a narrower session reflows as the engine,
/// upstream Alacritty, does: the screen's rows keep their distance from its
/// last row. A line above the cursor that wraps into two rows therefore
/// moves the session's first row into history, though the rows below the
/// cursor are free, and the cursor keeps its row of the screen; nothing is
/// lost, and the old width brings the row back.
#[test]
fn a_line_that_wraps_above_the_cursor_moves_the_first_row_into_history() {
    let mut vt = vt(12, 6, 100);
    feed(&mut vt, b"one two\r\nwwwwwwwwEND\r\nTAB");
    let wide = rows(["one two", "wwwwwwwwEND", "TAB", "", "", ""]);
    assert_eq!(shown(&mut vt), (vec![], wide.clone(), (2, 3)));

    vt.resize(Geometry::for_host(8, 6).unwrap());
    let narrow = rows(["wwwwwwww", "END", "TAB", "", "", ""]);
    assert_eq!(shown(&mut vt), (vec!["one two".into()], narrow, (2, 3)));

    vt.resize(Geometry::for_host(12, 6).unwrap());
    assert_eq!(shown(&mut vt), (vec![], wide, (2, 3)));
}

/// TRM-03 (crate case, #2031): the cursor's own line, wrapped, moves the
/// first row into history too, and the cursor stays after the text it
/// followed.
#[test]
fn the_cursors_line_wrapped_moves_the_first_row_into_history() {
    let mut vt = vt(12, 6, 100);
    feed(&mut vt, b"one two\r\nwwwwwwwwEND");
    vt.resize(Geometry::for_host(8, 6).unwrap());
    let narrow = rows(["wwwwwwww", "END", "", "", "", ""]);
    assert_eq!(shown(&mut vt), (vec!["one two".into()], narrow, (1, 3)));
}
