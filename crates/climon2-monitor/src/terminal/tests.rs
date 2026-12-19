//! The session terminal's unit tests, by what they cover: control and
//! its restorations, answers and reports, and the model's limits and
//! history.
use super::*;

const LIMITS: Limits = Limits {
    bytes: 64 << 20,
    history_rows: 1000,
};

fn authority(period: u64, restoration: u64) -> Authority {
    Authority {
        generation: 1,
        period,
        restoration,
    }
}

fn geometry(cols: u16, rows: u16) -> Geometry {
    Geometry::for_host(cols, rows).unwrap()
}

fn screen(terminal: &Terminal) -> Option<Vec<String>> {
    terminal.view().map(|view| {
        let climon2_vt::view::Screen::Normal { rows, .. } = view.screen() else {
            panic!("the normal screen");
        };
        rows.iter()
            .map(|row| {
                let text: String = row
                    .cells()
                    .map(|cell| match cell.content {
                        climon2_vt::view::Content::Narrow(glyph)
                        | climon2_vt::view::Content::Wide(glyph) => glyph.character,
                        climon2_vt::view::Content::Spacer => ' ',
                    })
                    .collect();
                text.trim_end().to_owned()
            })
            .collect()
    })
}

/// A terminal granted period 2 at 10x3 that applied restoration 3
/// holding `text`; Ready for it has been returned.
fn restored(text: &[u8]) -> Terminal {
    let mut parser = Parser::new();
    let mut terminal = Terminal::new(LIMITS);
    let held = authority(2, 3);
    assert_eq!(terminal.acquire(), Request::Acquire);
    terminal.present(&mut parser, Presentation::Granted(held, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Begin(held, geometry(10, 3)));
    terminal.present(&mut parser, Presentation::Display(text.to_vec()));
    assert_eq!(
        terminal.present(&mut parser, Presentation::Complete),
        Some(Request::Ready(held))
    );
    terminal
}

/// The text of `view`'s normal-screen row `index`, narrow characters
/// only, trailing blanks trimmed.
fn row_text(view: &View<'_>, index: usize) -> String {
    let climon2_vt::view::Screen::Normal { rows, .. } = view.screen() else {
        panic!("the normal screen");
    };
    let text: String = rows
        .get(index)
        .unwrap()
        .cells()
        .filter_map(|cell| match cell.content {
            climon2_vt::view::Content::Narrow(glyph) => Some(glyph.character),
            _ => None,
        })
        .collect();
    text.trim_end().to_owned()
}

mod answers;
mod control;
mod model;
mod presenting;
