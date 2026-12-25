//! A snapshot of a session as it goes to a web view (web view protocol,
//! `snapshot_take` and Parts): its screen and history as plain text, which
//! the monitor library took ([`crate::library`]), cut into messages. No
//! part is made before it is sent, so that nothing waits here twice.
use crate::socket::MESSAGE_MOST;
use serde_json::json;
use std::{fmt, sync::Arc};

/// A session's screen and history as plain text. The monitor library counts
/// its memory until it is dropped.
pub(crate) trait Plain: fmt::Debug + Send + Sync {
    /// The row at `index`, from the top, and whether its text goes on in
    /// the next one. None after the last.
    fn row(&self, index: usize) -> Option<(&str, bool)>;

    /// Whether older history was left out.
    fn older_omitted(&self) -> bool;
}

/// Who holds a snapshot: the web view's place in the exchange, and the loop
/// while it makes a part of it.
pub(crate) type Snapshot = Arc<dyn Plain>;

/// The most bytes of text that one row of a part has. No session has rows
/// of so many characters, but a program may put any number of marks on one:
/// such a row goes as several, each of which goes on in the next.
const PIECE_MOST: usize = 8192;

/// The room in a message beside its rows.
const BESIDE_ROWS: usize = 128;

/// How far a snapshot was sent: the row that is next, and how many of its
/// bytes went.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(crate) struct Place {
    row: usize,
    byte: usize,
}

/// The next row of a part, from `place` in `snapshot`, as it is written,
/// and the place after it. None after the last.
fn piece(snapshot: &dyn Plain, place: Place) -> Option<(String, Place)> {
    let (text, wraps) = snapshot.row(place.row)?;
    let rest = &text[place.byte..];
    let end = rest.floor_char_boundary(PIECE_MOST);
    let cut = end < rest.len();
    let after = match cut {
        true => Place {
            byte: place.byte + end,
            ..place
        },
        false => Place {
            row: place.row + 1,
            byte: 0,
        },
    };
    let row = json!({ "text": &rest[..end], "wrapped": cut || wraps });
    Some((row.to_string(), after))
}

/// The `part` message with the number `number` for the request `id`: as
/// many rows of `snapshot` from `place` as fit one message, which `place` is
/// after from now on. Gives whether it is the last too.
pub(crate) fn part(
    snapshot: &dyn Plain,
    place: &mut Place,
    id: u64,
    number: u32,
) -> (String, bool) {
    let mut rows = String::new();
    while let Some((row, after)) = piece(snapshot, *place) {
        if rows.len() + row.len() > MESSAGE_MOST - BESIDE_ROWS {
            break;
        }
        rows.push_str(&row);
        rows.push(',');
        *place = after;
    }
    rows.pop();
    let last = snapshot.row(place.row).is_none();
    let part =
        format!(r#"{{"type":"part","id":{id},"number":{number},"rows":[{rows}],"last":{last}}}"#);
    (part, last)
}

#[cfg(test)]
pub(crate) mod tests {
    // WMSG-05 of the web monitor acceptance documents, in the crate. Each
    // expectation is written from the web view protocol's Parts and its page
    // of `part`.
    use super::*;
    use serde_json::Value;

    /// A snapshot that a test makes: rows, and whether each wraps.
    #[derive(Debug, Default)]
    pub(crate) struct Rows {
        pub(crate) rows: Vec<(String, bool)>,
        pub(crate) older_omitted: bool,
    }

    impl Plain for Rows {
        fn row(&self, index: usize) -> Option<(&str, bool)> {
            let row = self.rows.get(index);
            row.map(|(text, wraps)| (text.as_str(), *wraps))
        }

        fn older_omitted(&self) -> bool {
            self.older_omitted
        }
    }

    /// `count` rows of `text`, none of which wraps.
    pub(crate) fn rows(count: usize, text: &str) -> Rows {
        Rows {
            rows: vec![(text.to_owned(), false); count],
            older_omitted: false,
        }
    }

    /// Every part of `rows` for the request 7, as it is read, and the bytes
    /// of each.
    fn parts(rows: &Rows) -> Vec<(Value, usize)> {
        let mut place = Place::default();
        let mut parts = Vec::new();
        for number in 0..100 {
            let (text, last) = part(rows, &mut place, 7, number);
            let read: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(read["last"], last);
            parts.push((read, text.len()));
            if last {
                return parts;
            }
        }
        panic!("there is no last part");
    }

    /// A row as a part has it.
    fn row(text: &str, wrapped: bool) -> Value {
        json!({ "text": text, "wrapped": wrapped })
    }

    /// The rows go in their order, the empty ones too, with whether each
    /// wraps, and what a message writes in another way is read as it was.
    #[test]
    fn wmsg_05_a_snapshot_that_fits_is_one_part() {
        let texts = [("one \"two\" \\", true), ("", false), ("日e\u{301}", false)];
        let rows = Rows {
            rows: texts.map(|(text, wraps)| (text.to_owned(), wraps)).into(),
            older_omitted: true,
        };
        let part = json!({
            "type": "part", "id": 7, "number": 0, "last": true,
            "rows": texts.map(|(text, wraps)| row(text, wraps)),
        });
        let parts = parts(&rows);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].0, part);
    }

    /// What needs more than one message goes in parts that are numbered from
    /// 0, each as full as whole rows make it and none over 65,536 bytes,
    /// whatever a message makes of its text. Together they are all rows.
    #[test]
    fn wmsg_05_no_part_of_a_snapshot_is_over_the_message_limit() {
        // The largest row there is, once as it is and once with six bytes
        // written for each of its own.
        for (text, most_rows) in [("x".repeat(500), 1000), ("\u{1}".repeat(8192), 20)] {
            let parts = parts(&rows(most_rows, &text));
            assert!(parts.len() > 2, "{}", parts.len());
            let size = serde_json::to_string(&row(&text, false)).unwrap().len();
            let mut all = 0;
            for (number, (part, bytes)) in parts.iter().enumerate() {
                assert_eq!(part["number"], number);
                let rows = part["rows"].as_array().unwrap();
                assert!(rows.iter().all(|one| *one == row(&text, false)));
                assert!(*bytes <= 65_536, "{bytes}");
                let full = *bytes + size + 128 > 65_536;
                assert!(full || part["last"] == true, "{bytes}");
                all += rows.len();
            }
            assert_eq!(all, most_rows);
        }
    }

    /// Rows that take all the room a message has for them go in one part,
    /// and with one byte more the last goes in the next.
    #[test]
    fn wmsg_05_a_part_is_filled_to_the_last_byte() {
        let beside = row("", false).to_string().len();
        // Seven rows of 8,192 bytes, each with a comma after it.
        let left = 65_536 - 128 - 7 * (8192 + beside + 1) - beside;
        for (more, counts) in [(0, vec![8]), (1, vec![7, 1])] {
            let mut rows = rows(7, &"x".repeat(8192));
            rows.rows.push(("x".repeat(left + more), false));
            let parts = parts(&rows);
            let sent = parts
                .iter()
                .map(|(part, _)| part["rows"].as_array().unwrap().len());
            assert_eq!(sent.collect::<Vec<_>>(), counts);
        }
    }

    /// The numbers at their largest leave the rows their room.
    #[test]
    fn wmsg_05_a_part_with_the_largest_numbers_fits() {
        let rows = rows(1, "");
        let (text, _) = part(&rows, &mut Place::default(), u64::MAX, u32::MAX);
        let beside = text.len() - row("", false).to_string().len();
        assert!(beside + "false".len() - "true".len() <= BESIDE_ROWS);
    }

    /// A row with more text than a row can have columns for goes as several,
    /// cut between whole characters, each of which goes on in the next. The
    /// last goes on when the row does.
    #[test]
    fn wmsg_05_a_row_of_many_marks_is_cut_between_whole_characters() {
        for wraps in [true, false] {
            let long = format!("e{}", "\u{301}".repeat(5000));
            let rows = Rows {
                rows: vec![("before".to_owned(), false), (long.clone(), wraps)],
                older_omitted: false,
            };
            let [(part, _)] = &parts(&rows)[..] else {
                panic!("one part");
            };
            let sent = part["rows"].as_array().unwrap();
            let texts = sent.iter().map(|row| row["text"].as_str().unwrap());
            let texts: Vec<_> = texts.collect();
            assert_eq!(texts.len(), 3);
            assert_eq!(texts[0], "before");
            assert_eq!(texts[1].len(), 8191, "a mark is two bytes");
            assert_eq!(texts[1..].concat(), long);
            let wrapped: Vec<_> = sent.iter().map(|row| &row["wrapped"]).collect();
            assert_eq!(wrapped, [false, true, wraps]);
        }
        // One that is exactly as long as a row of a part may be is whole.
        let parts = parts(&rows(1, &"x".repeat(8192)));
        assert_eq!(parts[0].0["rows"], json!([row(&"x".repeat(8192), false)]));
    }
}
