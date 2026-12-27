//! Test-only: the monitor library's terminal model for the Page layer's
//! harness, which is not written in Rust (WREQ-19). It draws the bytes of
//! its standard input into the model that the library keeps of each session,
//! and says where in the picture each character came to be. It is never
//! shipped.
//!
//! `climon2-page-model <columns> <rows>` prints one JSON array with one
//! array for each row, which holds `[column, text]` for each cell that is
//! neither blank nor the second one of a wide character: the character and
//! its combining characters, at its column counted from 0.
use climon2_vt::{
    Geometry, Limits, Model, Parser,
    view::{Content, Screen},
};
use serde_json::{Value, json};
use std::{
    io::{self, Read as _},
    process::ExitCode,
};

fn main() -> ExitCode {
    let sizes: Vec<u16> = std::env::args()
        .skip(1)
        .filter_map(|size| size.parse().ok())
        .collect();
    let &[columns, rows] = &sizes[..] else {
        eprintln!("climon2-page-model: the columns and the rows, as its source says");
        return ExitCode::from(2);
    };
    let mut bytes = Vec::new();
    match io::stdin().read_to_end(&mut bytes) {
        Ok(_) => {}
        Err(error) => {
            eprintln!("climon2-page-model: {error}");
            return ExitCode::FAILURE;
        }
    }
    println!("{}", drawn(columns, rows, &bytes));
    ExitCode::SUCCESS
}

/// The picture that `bytes` draw on a screen of `columns` by `rows`.
fn drawn(columns: u16, rows: u16, bytes: &[u8]) -> Value {
    let geometry = Geometry::for_host(columns, rows).expect("a size a session can have");
    let limits = Limits {
        bytes: 1 << 30,
        history_rows: 0,
        history_bytes: usize::MAX,
    };
    let mut model = Model::new(geometry, limits).expect("room for the model");
    model
        .feed(&mut Parser::new(), bytes)
        .expect("room for the picture");
    let view = model.view();
    let rows = match view.screen() {
        Screen::Normal { rows, .. } | Screen::Alternate { rows } => rows,
    };
    let row = |row: climon2_vt::view::Row<'_>| -> Vec<Value> {
        let cells = row.cells().enumerate();
        let texts = cells.filter_map(|(column, cell)| match cell.content {
            Content::Narrow(glyph) | Content::Wide(glyph) => {
                let combining = glyph.combining.iter();
                let text: String = std::iter::once(&glyph.character).chain(combining).collect();
                (text != " ").then(|| json!([column, text]))
            }
            Content::Spacer => None,
        });
        texts.collect()
    };
    rows.iter().map(row).collect::<Vec<_>>().into()
}
