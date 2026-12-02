//! `c2 monitor list`, `edit`, `disconnect` and `reconnect` (spec #488,
//! CM7, CM16-23; #513). `list` prints the remembered relays as a table or
//! as JSON. The other three each change a remembered relay through the
//! monitor library, ask nothing, dial nothing, print nothing on success and
//! exit 0 once the store is written. Every failure is the climon2 error
//! code, with its reason.
use climon2_core::{calendar, exit::CLIMON2_ERROR, monitor::Edit};
use climon2_monitor::{
    Error, Startup,
    listing::{self, Listed},
    remembered::{self, Refused},
};
use std::io::Write;
use unicode_width::UnicodeWidthStr;

/// Prints the relays this home remembers: a table, or one line of JSON.
/// What it warns of, such as a running monitor's damaged status file, goes
/// to the CLI's general log, at the level `CLIMON2_LOG` sets (R1).
pub(crate) fn list(json: bool) -> Result<u32, Error> {
    let startup = Startup::read_command()?;
    let filter = std::env::var("CLIMON2_LOG").ok();
    let dispatch = startup.log.dispatch(filter.as_deref())?;
    let listed = crate::logging::everywhere(&dispatch, || listing::list(&startup.home));
    let listed = listed.map_err(|error| Error::new(CLIMON2_ERROR, error))?;
    let text = [table, as_json][usize::from(json)](&listed);
    let written = std::io::stdout().lock().write_all(text.as_bytes());
    written.map_err(|error| Error::new(CLIMON2_ERROR, error))?;
    Ok(0)
}

/// The columns of the table (CM21).
const HEADERS: [&str; 6] = [
    "NAME",
    "STATE",
    "VERSION",
    "ADDRESS",
    "LAST LINKED",
    "FINGERPRINT",
];

/// The relays as a table, each column as wide as its widest cell and two
/// spaces apart; `-` for what is not known.
fn table(listed: &[Listed]) -> String {
    if listed.is_empty() {
        return "No relays are remembered.\n".to_owned();
    }
    let rows: Vec<[String; 6]> = listed.iter().map(cells).collect();
    let mut widths = HEADERS.map(str::width);
    for row in &rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.width());
        }
    }
    let lines = std::iter::once(HEADERS.map(str::to_owned)).chain(rows);
    lines.map(|row| line(&row, &widths)).collect()
}

/// One row's cells.
fn cells(listed: &Listed) -> [String; 6] {
    let known = |value: &Option<String>| value.clone().unwrap_or_else(|| "-".to_owned());
    [
        listed.name.clone(),
        known(&listed.state),
        known(&listed.version),
        listed.address.clone(),
        listed
            .last_linked_at
            .map_or_else(|| "never".to_owned(), calendar::date),
        listed.fingerprint.clone(),
    ]
}

/// One line of the table: each cell padded to its column but the last.
fn line(cells: &[String; 6], widths: &[usize; 6]) -> String {
    let mut line = String::new();
    for (cell, width) in cells.iter().zip(widths) {
        line.push_str(cell);
        line.push_str(&" ".repeat(width - cell.width() + 2));
    }
    let mut line = line.trim_end().to_owned();
    line.push('\n');
    line
}

/// The relays as one line of JSON: the table's fields, with times in
/// seconds since the Unix epoch, plus the pairing date and why a link is
/// down (CM21).
fn as_json(listed: &[Listed]) -> String {
    let relays: Vec<_> = listed
        .iter()
        .map(|listed| {
            serde_json::json!({
                "name": listed.name,
                "state": listed.state,
                "version": listed.version,
                "address": listed.address,
                "last_linked_at": listed.last_linked_at,
                "fingerprint": listed.fingerprint,
                "paired_at": listed.paired_at,
                "why": listed.why,
            })
        })
        .collect();
    format!("{}\n", serde_json::Value::Array(relays))
}

/// Edits the remembered relay `relay` names, as `edit` says.
pub(crate) fn edit(relay: &str, edit: &Edit) -> Result<u32, Error> {
    changed(|home| remembered::edit(home, relay, edit))
}

/// Disconnects the remembered relay `relay` names.
pub(crate) fn disconnect(relay: &str) -> Result<u32, Error> {
    changed(|home| remembered::disconnect(home, relay))
}

/// Reconnects the remembered relay `relay` names.
pub(crate) fn reconnect(relay: &str) -> Result<u32, Error> {
    changed(|home| remembered::reconnect(home, relay))
}

/// Makes `change` in this home's store, logging what it did to the CLI's
/// general log, at the level `CLIMON2_LOG` sets (R1, R14): 0 once it is
/// written.
fn changed(
    change: impl FnOnce(&climon2_core::layout::HomeLayout) -> Result<(), Refused>,
) -> Result<u32, Error> {
    let startup = Startup::read_command()?;
    let filter = std::env::var("CLIMON2_LOG").ok();
    let dispatch = startup.log.dispatch(filter.as_deref())?;
    crate::logging::everywhere(&dispatch, || change(&startup.home))
        .map_err(|refused| Error::new(CLIMON2_ERROR, refused))?;
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-11-28 12:00:00 UTC.
    const NOON: u64 = 20_785 * 86_400 + 12 * 3600;

    fn listed(name: &str, state: Option<&str>, version: Option<&str>) -> Listed {
        Listed {
            name: name.to_owned(),
            state: state.map(str::to_owned),
            version: version.map(str::to_owned),
            address: "buildbox.lan:7222".to_owned(),
            last_linked_at: version.map(|_| NOON),
            fingerprint: "630d:cd29:66c4:3366:9112:5448:bbb2:5b4f".to_owned(),
            paired_at: NOON - 86_400,
            why: state
                .filter(|state| *state != "Linked")
                .map(str::to_lowercase),
        }
    }

    /// CM21 (CMD-04): the table's columns, each as wide as its widest
    /// cell and two spaces apart, with `-` for what is not known and
    /// `never` for a relay that never linked.
    #[test]
    fn cmd_04_the_table_has_the_six_columns() {
        let table = table(&[
            listed("buildbox", Some("Linked"), Some("1.2.3")),
            listed("yak", None, None),
            listed("örnsköldsvik", Some("Pair again"), Some("10.20.30")),
        ]);
        assert_eq!(
            table,
            "NAME          STATE       VERSION   ADDRESS            LAST LINKED  FINGERPRINT\n\
             buildbox      Linked      1.2.3     buildbox.lan:7222  2026-11-28   630d:cd29:66c4:3366:9112:5448:bbb2:5b4f\n\
             yak           -           -         buildbox.lan:7222  never        630d:cd29:66c4:3366:9112:5448:bbb2:5b4f\n\
             örnsköldsvik  Pair again  10.20.30  buildbox.lan:7222  2026-11-28   630d:cd29:66c4:3366:9112:5448:bbb2:5b4f\n"
        );
    }

    #[test]
    fn cmd_04_a_home_with_no_relay_says_so() {
        assert_eq!(table(&[]), "No relays are remembered.\n");
        assert_eq!(as_json(&[]), "[]\n");
    }

    /// CM21 (CMD-04): JSON gives the same fields, times in seconds, with
    /// the pairing date and why a link is down; `null` for what is not
    /// known.
    #[test]
    fn cmd_04_json_adds_the_pairing_date_and_why() {
        let text = as_json(&[
            listed("buildbox", Some("Link lost"), Some("1.2.3")),
            listed("yak", None, None),
        ]);
        assert!(
            text.ends_with("]\n") && text.matches('\n').count() == 1,
            "{text}"
        );
        let parsed: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(
            parsed,
            serde_json::json!([
                {
                    "name": "buildbox",
                    "state": "Link lost",
                    "version": "1.2.3",
                    "address": "buildbox.lan:7222",
                    "last_linked_at": NOON,
                    "fingerprint": "630d:cd29:66c4:3366:9112:5448:bbb2:5b4f",
                    "paired_at": NOON - 86_400,
                    "why": "link lost",
                },
                {
                    "name": "yak",
                    "state": null,
                    "version": null,
                    "address": "buildbox.lan:7222",
                    "last_linked_at": null,
                    "fingerprint": "630d:cd29:66c4:3366:9112:5448:bbb2:5b4f",
                    "paired_at": NOON - 86_400,
                    "why": null,
                },
            ])
        );
    }
}
