//! `c2 monitor list`, `edit`, `disconnect` and `reconnect` (spec #488,
//! CM7, CM16-23; #513; spec #705, as amended on 2026-12-08). `list` prints
//! the remembered relays, one row for each running monitor of the home, as
//! a table or as JSON. The other three each change a remembered relay through the
//! monitor library, ask nothing, dial nothing, print nothing on success and
//! exit 0 once the store is written. Every failure is the climon2 error
//! code, with its reason.
use climon2_core::{calendar, exit::CLIMON2_ERROR, monitor::Edit};
use climon2_monitor::{
    Error, Startup,
    listing::{self, Listed, Monitored},
    remembered::{self, Refused},
};
use std::io::Write;
use unicode_width::UnicodeWidthStr;

/// Prints the relays this home remembers, with each running monitor's
/// view of them: a table, or one line of JSON. A running monitor's status
/// file it cannot use is logged to the CLI's general log.
pub(crate) fn list(json: bool) -> Result<u32, Error> {
    let listed = logged(listing::list)?;
    let listed = listed.map_err(|error| Error::new(CLIMON2_ERROR, error))?;
    let text = [table, as_json][usize::from(json)](&listed);
    let written = std::io::stdout().lock().write_all(text.as_bytes());
    written.map_err(|error| Error::new(CLIMON2_ERROR, error))?;
    Ok(0)
}

/// The columns of the table (#793; resolution #779, item 4), TRANSPORT
/// after ADDRESS (#2404; #938, item 44).
const HEADERS: [&str; 8] = [
    "NAME",
    "MONITOR",
    "STATE",
    "VERSION",
    "ADDRESS",
    "TRANSPORT",
    "LAST LINKED",
    "FINGERPRINT",
];

/// The relays as a table, each column as wide as its widest cell and two
/// spaces apart; `-` for what is not known.
fn table(listed: &[Listed]) -> String {
    if listed.is_empty() {
        return "No relays are remembered.\n".to_owned();
    }
    let rows: Vec<[String; 8]> = listed.iter().flat_map(rows).collect();
    let mut widths = HEADERS.map(str::width);
    for row in &rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = (*width).max(cell.width());
        }
    }
    let lines = std::iter::once(HEADERS.map(str::to_owned)).chain(rows);
    lines.map(|row| line(&row, &widths)).collect()
}

/// A relay's rows: one for each running monitor, by process ID, or one
/// with `-` under MONITOR when the store marks it or no monitor runs. Each
/// repeats the relay's name, address, transport, last link and fingerprint.
fn rows(listed: &Listed) -> Vec<[String; 8]> {
    if listed.monitors.is_empty() {
        return vec![cells(listed, None, &listed.state, &None)];
    }
    let row = |monitored: &Monitored| {
        let process = monitored.process.map(|process| process.to_string());
        cells(listed, process, &monitored.state, &monitored.version)
    };
    listed.monitors.iter().map(row).collect()
}

/// One row's cells: `listed`, as the monitor whose process ID is `process`
/// shows it in `state` with `version`.
fn cells(
    listed: &Listed,
    process: Option<String>,
    state: &Option<String>,
    version: &Option<String>,
) -> [String; 8] {
    let known = |value: &Option<String>| value.clone().unwrap_or_else(|| "-".to_owned());
    [
        listed.name.clone(),
        known(&process),
        known(state),
        known(version),
        listed.address.clone(),
        known(&listed.transport),
        listed
            .last_linked_at
            .map_or_else(|| "never".to_owned(), calendar::date),
        listed.fingerprint.clone(),
    ]
}

/// One line of the table: each cell padded to its column but the last.
fn line(cells: &[String; 8], widths: &[usize; 8]) -> String {
    let mut line = String::new();
    for (cell, width) in cells.iter().zip(widths) {
        line.push_str(cell);
        line.push_str(&" ".repeat(width - cell.width() + 2));
    }
    let mut line = line.trim_end().to_owned();
    line.push('\n');
    line
}

/// The relays as one line of JSON, times in seconds since the Unix epoch:
/// each relay's store fields, its state, release and why as the store says
/// them, and a `monitors` array of what each running monitor shows.
fn as_json(listed: &[Listed]) -> String {
    let relays: Vec<_> = listed
        .iter()
        .map(|listed| {
            let monitors: Vec<_> = listed.monitors.iter().map(monitor_json).collect();
            serde_json::json!({
                "name": listed.name,
                "state": listed.state,
                "version": null,
                "address": listed.address,
                "transport": listed.transport,
                "last_linked_at": listed.last_linked_at,
                "fingerprint": listed.fingerprint,
                "paired_at": listed.paired_at,
                "why": listed.why,
                "monitors": monitors,
            })
        })
        .collect();
    format!("{}\n", serde_json::Value::Array(relays))
}

/// One running monitor's view of a relay, as JSON.
fn monitor_json(monitored: &Monitored) -> serde_json::Value {
    serde_json::json!({
        "pid": monitored.process,
        "instance": monitored.instance,
        "state": monitored.state,
        "version": monitored.version,
        "why": monitored.why,
        "transport_state": monitored.transport_state,
        "transport_why": monitored.transport_why,
        "linked_through": monitored.linked_through,
    })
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
    logged(change)?.map_err(|refused| Error::new(CLIMON2_ERROR, refused))?;
    Ok(0)
}

/// Runs `command` in this home, logging to the CLI's general log at the
/// level `CLIMON2_LOG` sets (R1, R14).
fn logged<T>(command: impl FnOnce(&climon2_core::layout::HomeLayout) -> T) -> Result<T, Error> {
    let startup = Startup::read_command()?;
    let filter = std::env::var("CLIMON2_LOG").ok();
    let dispatch = startup.log.dispatch(filter.as_deref())?;
    Ok(crate::logging::everywhere(&dispatch, || {
        command(&startup.home)
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 2026-11-28 12:00:00 UTC.
    const NOON: u64 = 20_785 * 86_400 + 12 * 3600;
    const PRINT: &str = "630d:cd29:66c4:3366:9112:5448:bbb2:5b4f";

    fn listed(name: &str, state: Option<&str>, monitors: Vec<Monitored>) -> Listed {
        Listed {
            name: name.to_owned(),
            state: state.map(str::to_owned),
            address: "buildbox.lan:7222".to_owned(),
            transport: Some("foo".to_owned()).filter(|_| name == "buildbox"),
            last_linked_at: Some(NOON).filter(|_| name != "yak"),
            fingerprint: PRINT.to_owned(),
            paired_at: NOON - 86_400,
            why: state.map(str::to_lowercase),
            monitors,
        }
    }

    fn monitored(process: Option<u32>, state: Option<&str>, version: Option<&str>) -> Monitored {
        let text = |text: Option<&str>| text.map(str::to_owned);
        Monitored {
            process,
            instance: process.map(|process| format!("{process:032x}")),
            state: text(state),
            version: text(version),
            why: state
                .filter(|state| *state != "Linked")
                .map(str::to_lowercase),
            ..Monitored::default()
        }
    }

    /// CMD-04 (#779, items 1 to 4) and TLK-14 (D44): one row for each running monitor of a
    /// relay, by process ID, each repeating the relay's name, address,
    /// transport, last link and fingerprint; one row with `-` under MONITOR for a relay the
    /// store marks or no monitor shows; each column as wide as its widest
    /// cell and two spaces apart, `-` for what is not known and `never`
    /// for a relay that never linked.
    #[test]
    fn cmd_04_the_table_has_a_row_per_running_monitor() {
        let table = table(&[
            listed(
                "buildbox",
                None,
                vec![
                    monitored(Some(812), Some("Linked"), Some("1.2.3")),
                    monitored(Some(4031), Some("Relay full"), None),
                    monitored(None, None, None),
                ],
            ),
            listed("yak", None, Vec::new()),
            listed("örnsköldsvik", Some("Pair again"), Vec::new()),
        ]);
        assert_eq!(
            table,
            format!(
                "NAME          MONITOR  STATE       VERSION  ADDRESS            TRANSPORT  LAST LINKED  FINGERPRINT\n\
                 buildbox      812      Linked      1.2.3    buildbox.lan:7222  foo        2026-11-28   {PRINT}\n\
                 buildbox      4031     Relay full  -        buildbox.lan:7222  foo        2026-11-28   {PRINT}\n\
                 buildbox      -        -           -        buildbox.lan:7222  foo        2026-11-28   {PRINT}\n\
                 yak           -        -           -        buildbox.lan:7222  -          never        {PRINT}\n\
                 örnsköldsvik  -        Pair again  -        buildbox.lan:7222  -          2026-11-28   {PRINT}\n"
            )
        );
    }

    #[test]
    fn cmd_04_a_home_with_no_relay_says_so() {
        assert_eq!(table(&[]), "No relays are remembered.\n");
        assert_eq!(as_json(&[]), "[]\n");
    }

    /// CMD-04 (#779, item 4) and TLK-14 (D45): JSON keeps each relay's store fields, its
    /// state, release and why carrying only what the store says, and adds
    /// a `monitors` array; `null` for what is not known.
    #[test]
    fn cmd_04_json_adds_the_monitors_to_the_store_fields() {
        let text = as_json(&[
            listed(
                "buildbox",
                None,
                vec![Monitored {
                    transport_state: Some("Retrying".to_owned()),
                    transport_why: Some("not ready yet".to_owned()),
                    linked_through: Some("the stored address".to_owned()),
                    ..monitored(Some(812), Some("Link lost"), None)
                }],
            ),
            listed("laptop", Some("Disconnected"), Vec::new()),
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
                    "state": null,
                    "version": null,
                    "address": "buildbox.lan:7222",
                    "transport": "foo",
                    "last_linked_at": NOON,
                    "fingerprint": PRINT,
                    "paired_at": NOON - 86_400,
                    "why": null,
                    "monitors": [{
                        "pid": 812,
                        "instance": format!("{:032x}", 812),
                        "state": "Link lost",
                        "version": null,
                        "why": "link lost",
                        "transport_state": "Retrying",
                        "transport_why": "not ready yet",
                        "linked_through": "the stored address",
                    }],
                },
                {
                    "name": "laptop",
                    "state": "Disconnected",
                    "version": null,
                    "address": "buildbox.lan:7222",
                    "transport": null,
                    "last_linked_at": NOON,
                    "fingerprint": PRINT,
                    "paired_at": NOON - 86_400,
                    "why": "disconnected",
                    "monitors": [],
                },
            ])
        );
    }
}
