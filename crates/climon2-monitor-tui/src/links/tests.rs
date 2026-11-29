//! The links dialog's keys, forms and drawing (#512; #474), as its user
//! meets them: what each key asks the monitor for, what each answer does
//! to the form, and what the dialog shows.
use super::*;
use crate::router::{Begin, Pasted};
use climon2_monitor::{Offers, Paired, Pin, PublicKey};
use ratatui::{buffer::Buffer, layout::Rect, style::Modifier};
use unicode_width::UnicodeWidthStr;

fn prefix() -> ControlKey {
    ControlKey::from_byte(0x1d).unwrap()
}

fn key(bytes: &[u8]) -> Routed {
    Routed::Key(Key::Bytes(bytes.to_vec()))
}

fn typed(text: &str) -> Vec<Routed> {
    text.bytes().map(|byte| key(&[byte])).collect()
}

const UP: Routed = Routed::Key(Key::Cursor(b'A'));
const DOWN: Routed = Routed::Key(Key::Cursor(b'B'));
const RIGHT: Routed = Routed::Key(Key::Cursor(b'C'));
const LEFT: Routed = Routed::Key(Key::Cursor(b'D'));
const ESCAPE: Routed = Routed::Key(Key::Escape);

fn enter() -> Routed {
    key(b"\r")
}

fn relay(byte: u8, name: &str, offers: Offers) -> RelayView {
    let relay = PublicKey::from_bytes([byte; 32]);
    RelayView {
        relay,
        name: name.to_owned(),
        state: "Linked",
        release: Some("0.4.2".to_owned()),
        address: format!("10.0.0.{byte}:7222"),
        last_linked: "2026-11-28".to_owned(),
        fingerprint: relay.fingerprint(),
        paired: "2026-11-27".to_owned(),
        down: None,
        offers,
    }
}

const DIALLED: Offers = Offers {
    disconnect: true,
    reconnect: false,
    pair_again: false,
};

fn relays() -> Vec<RelayView> {
    let mut lost = relay(2, "yak", DIALLED);
    lost.state = "Link lost";
    lost.down = Some("link lost; redialling, next attempt in 3s".to_owned());
    lost.offers.reconnect = true;
    let mut forgot = relay(3, "pi", Offers::default());
    forgot.state = "Pair again";
    forgot.offers.pair_again = true;
    vec![relay(1, "buildbox", DIALLED), lost, forgot]
}

fn opened() -> LinksDialog {
    let mut dialog = LinksDialog::new(prefix());
    dialog.open();
    dialog
}

/// Each input in turn, and what each asked for.
fn inputs(dialog: &mut LinksDialog, input: &[Routed], relays: &[RelayView]) -> Vec<Linking> {
    input
        .iter()
        .filter_map(|input| dialog.input(input, relays))
        .collect()
}

/// Each row of `buffer`, wide characters once, and the text of its
/// reversed cells.
fn drawn(buffer: &Buffer) -> (Vec<String>, String) {
    let area = buffer.area;
    let mut reversed = String::new();
    let lines = (area.y..area.bottom())
        .map(|y| {
            let mut line = String::new();
            let mut skip = 0;
            for x in area.x..area.right() {
                let cell = &buffer[(x, y)];
                if cell.modifier.contains(Modifier::REVERSED) {
                    reversed.push_str(cell.symbol());
                }
                if skip > 0 {
                    skip -= 1;
                    continue;
                }
                skip = cell.symbol().width().saturating_sub(1);
                line.push_str(cell.symbol());
            }
            line.trim_end().to_owned()
        })
        .collect();
    (lines, reversed)
}

fn rendered(
    dialog: &LinksDialog,
    relays: &[RelayView],
    cols: u16,
    rows: u16,
) -> (Vec<String>, String) {
    let area = Rect::new(0, 0, cols, rows);
    let mut buffer = Buffer::empty(area);
    dialog.render(relays, area, &mut buffer);
    drawn(&buffer)
}

/// The lines inside the box titled `title`, without its borders or the
/// spaces that pad them.
fn boxed(lines: &[String], title: &str) -> Vec<String> {
    let cells: Vec<Vec<char>> = lines.iter().map(|line| line.chars().collect()).collect();
    let top = format!("┌{title}");
    let (row, left) = lines
        .iter()
        .enumerate()
        .find_map(|(row, line)| {
            let at = line.find(&top)?;
            Some((row, line[..at].chars().count()))
        })
        .unwrap_or_else(|| panic!("no box {title:?} in {lines:#?}"));
    let right = (left + 1..cells[row].len())
        .find(|column| cells[row][*column] == '┐')
        .unwrap();
    cells[row + 1..]
        .iter()
        .take_while(|line| line.get(left) != Some(&'└'))
        .map(|line| {
            let inner: String = line[left + 1..right.min(line.len())].iter().collect();
            inner.trim().to_owned()
        })
        .collect()
}

/// The lines inside the links dialog, with no form open.
fn inside(lines: &[String]) -> Vec<String> {
    boxed(lines, " Links ")
}

/// The lines inside the open form, titled `title`.
fn in_form(lines: &[String], title: &str) -> Vec<String> {
    boxed(lines, title)
}

/// DLG-01 (#474, items 1 and 4): prefix+l opens the dialog, and only
/// Escape, or with Escape as the prefix the prefix twice, closes it; a
/// selection closes it too. Opening it again changes nothing.
#[test]
fn dlg_01_escape_closes_the_dialog_and_opening_it_again_changes_nothing() {
    let mut dialog = LinksDialog::new(prefix());
    assert!(!dialog.is_open());
    dialog.open();
    dialog.said = Some("kept".to_owned());
    dialog.open();
    assert_eq!(dialog.said.as_deref(), Some("kept"));
    assert!(inputs(&mut dialog, &[key(b"x"), RIGHT, enter()], &relays()).is_empty());
    assert!(dialog.is_open());
    dialog.input(&ESCAPE, &relays());
    assert!(!dialog.is_open());
    dialog.open();
    assert_eq!(dialog.said, None);
    dialog.input(&key(b"\x1b"), &relays());
    assert!(!dialog.is_open(), "the prefix twice, when it is Escape");
    dialog.open();
    dialog.input(&key(b"p"), &relays());
    dialog.close();
    assert!(!dialog.is_open());
    assert_eq!(dialog.form, None, "a selection closes the form too");
}

/// DLG-01 (#474, item 4): Up and Down move the highlight, which stays on
/// its relay however the rows change; `d` disconnects and `r` reconnects
/// the highlighted relay only when that applies, at once.
#[test]
fn dlg_01_the_highlighted_relay_is_disconnected_or_reconnected_at_once() {
    let mut dialog = opened();
    let listed = relays();
    let key_of = |index: usize| listed[index].relay;
    assert_eq!(
        inputs(&mut dialog, &[key(b"r"), key(b"d")], &listed),
        [Linking::Relay(key_of(0), Change::Disconnect)]
    );
    let asked = inputs(&mut dialog, &[DOWN, key(b"d"), key(b"r")], &listed);
    assert_eq!(
        asked,
        [
            Linking::Relay(key_of(1), Change::Disconnect),
            Linking::Relay(key_of(1), Change::Reconnect)
        ]
    );
    let asked = inputs(&mut dialog, &[DOWN, DOWN, key(b"d"), key(b"r")], &listed);
    assert!(asked.is_empty(), "pair again offers neither");
    let asked = inputs(&mut dialog, &[UP, UP, UP, key(b"d")], &listed);
    assert_eq!(asked, [Linking::Relay(key_of(0), Change::Disconnect)]);
    dialog.input(&DOWN, &listed);
    let reordered = [listed[2].clone(), listed[1].clone()];
    assert_eq!(
        inputs(&mut dialog, &[key(b"d")], &reordered),
        [Linking::Relay(key_of(1), Change::Disconnect)],
        "the highlight follows its relay"
    );
    let gone = [listed[2].clone()];
    assert!(inputs(&mut dialog, &[key(b"d")], &gone).is_empty());
    assert!(inputs(&mut dialog, &[key(b"d"), key(b"e"), key(b"\x1b[3~")], &[]).is_empty());
    assert_eq!(dialog.form, None, "nothing to edit or forget");
}

/// PAIR-01, PAIR-04 and PAIR-09 for the dialog (#474, items 6, 7 and
/// 10): `p` asks for an address and a PIN, typed, pasted or edited with
/// Backspace; a PIN that is not 8 digits or a missing address is refused
/// before anything is asked for. While it pairs, keys wait. A failure
/// says why and the form stays to try again.
#[test]
fn pair_04_the_pair_form_refuses_bad_input_and_says_why_a_pairing_failed() {
    let mut dialog = opened();
    let listed = relays();
    dialog.input(&key(b"p"), &listed);
    assert!(inputs(&mut dialog, &[enter()], &listed).is_empty());
    let Some(Form::Pair(pairing)) = &dialog.form else {
        panic!("{:?}", dialog.form);
    };
    assert_eq!(pairing.error.as_deref(), Some(forms::NO_ADDRESS));
    let pasted = Routed::Paste(Pasted {
        begin: Begin::Started,
        bytes: b"relay.example:72222".to_vec(),
        ends: true,
    });
    let mut keys = vec![pasted, key(b"\x7f"), key(b"\t")];
    keys.extend(typed("1234 567"));
    keys.push(enter());
    assert!(inputs(&mut dialog, &keys, &listed).is_empty());
    let Some(Form::Pair(pairing)) = &dialog.form else {
        panic!();
    };
    assert_eq!(pairing.error.as_deref(), Some(forms::NOT_A_PIN));
    let mut keys = typed("8");
    keys.push(enter());
    let asked = inputs(&mut dialog, &keys, &listed);
    let pin = Pin::parse("12345678").unwrap();
    let pair = Linking::Pair {
        address: "relay.example:7222".to_owned(),
        pin,
    };
    assert_eq!(asked, [pair]);
    assert!(inputs(&mut dialog, &[enter(), ESCAPE, key(b"9")], &listed).is_empty());
    assert!(matches!(&dialog.form, Some(Form::Pair(pairing)) if pairing.pairing));

    dialog.heard(&LinkNews::Unpaired(
        "the relay at relay.example:7222 has no link invitation open".to_owned(),
    ));
    let Some(Form::Pair(pairing)) = &dialog.form else {
        panic!();
    };
    assert!(!pairing.pairing);
    assert_eq!(pairing.pin.text(), "1234 5678", "the form stays filled");
    let (lines, _) = rendered(&dialog, &listed, 100, 30);
    let form = in_form(&lines, " Pair with a relay ");
    assert!(
        form.contains(&"the relay at relay.example:7222 has no link invitation open".to_owned()),
        "{form:?}"
    );
    assert!(form.contains(&"PIN      •••••••••".to_owned()), "{form:?}");
    assert!(!lines.concat().contains("1234"), "the PIN is never drawn");
    dialog.input(&ESCAPE, &listed);
    assert_eq!(dialog.form, None);
    assert!(dialog.is_open(), "Escape leaves the form, not the dialog");
}

fn paired(known: bool) -> Paired {
    let relay = PublicKey::from_bytes([4; 32]);
    Paired {
        name: "buildbox-2".to_owned(),
        fingerprint: relay.fingerprint(),
        relay,
        suggested: "buildbox".to_owned(),
        known,
    }
}

/// PAIR-01 and PAIR-09 for the dialog (#474, items 8 and 9): a new relay
/// is named next, its suggested name filled in beside its fingerprint.
/// Enter keeps the name typed; a taken name is refused and asked for
/// again; the name it is remembered by closes the form with nothing asked.
#[test]
fn pair_09_a_new_relay_is_named_and_a_taken_name_is_asked_for_again() {
    let mut dialog = opened();
    let listed = relays();
    dialog.input(&key(b"p"), &listed);
    dialog.heard(&LinkNews::Paired(paired(false)));
    let (lines, _) = rendered(&dialog, &listed, 100, 30);
    let form = in_form(&lines, " Name the relay ");
    let print = paired(false).fingerprint;
    for line in [
        "Paired. The relay suggests the name buildbox.".to_owned(),
        format!("Its key fingerprint is {print}:"),
        "Name  buildbox".to_owned(),
        "Enter Keep this name  Esc Keep buildbox-2".to_owned(),
    ] {
        assert!(form.contains(&line), "{line:?} in {form:?}");
    }
    let rename = |name: &str| {
        Linking::Relay(
            paired(false).relay,
            Change::Edit {
                name: Some(name.to_owned()),
                address: None,
            },
        )
    };
    assert_eq!(
        inputs(&mut dialog, &[enter()], &listed),
        [rename("buildbox")]
    );
    dialog.heard(&LinkNews::Refused(
        "another relay is already named buildbox".to_owned(),
    ));
    let (lines, _) = rendered(&dialog, &listed, 100, 30);
    let named = in_form(&lines, " Name the relay ");
    assert!(named.contains(&"another relay is already named buildbox".to_owned()));
    let mut keys = vec![key(b"\x7f"); 8];
    keys.extend(typed("buildbox-2"));
    keys.push(enter());
    assert!(inputs(&mut dialog, &keys, &listed).is_empty());
    assert_eq!(dialog.form, None);
    assert_eq!(dialog.highlighted, Some(paired(false).relay));

    dialog.input(&key(b"p"), &listed);
    dialog.heard(&LinkNews::Paired(paired(false)));
    let mut keys = vec![key(b"\x7f")];
    keys.extend(typed("t"));
    keys.push(enter());
    assert_eq!(inputs(&mut dialog, &keys, &listed), [rename("buildbot")]);
    dialog.heard(&LinkNews::Changed);
    assert_eq!(dialog.form, None);
    dialog.input(&key(b"p"), &listed);
    dialog.heard(&LinkNews::Paired(paired(false)));
    dialog.input(&ESCAPE, &listed);
    assert_eq!(
        dialog.form, None,
        "Escape keeps the name it is remembered by"
    );
}

/// PAIR-09 for the dialog (#474, item 10): pairing again with a relay
/// that forgot this hub monitor asks only for the PIN, at its remembered
/// address, and says once it has paired.
#[test]
fn pair_09_pair_again_asks_only_for_the_pin() {
    let mut dialog = opened();
    let listed = relays();
    let mut keys = vec![DOWN, DOWN, key(b"p"), key(b"\t")];
    keys.extend(typed("8765-4321"));
    keys.push(enter());
    let asked = inputs(&mut dialog, &keys, &listed);
    let again = Linking::Pair {
        address: "10.0.0.3:7222".to_owned(),
        pin: Pin::parse("87654321").unwrap(),
    };
    assert_eq!(asked, [again]);
    let (lines, _) = rendered(&dialog, &listed, 100, 30);
    let form = in_form(&lines, " Pair again ");
    assert!(
        form.contains(&"Pair again with pi at 10.0.0.3:7222".to_owned()),
        "{form:?}"
    );
    assert!(form.contains(&"Pairing with the relay at 10.0.0.3:7222...".to_owned()));
    assert!(
        form.contains(&"Enter Pair  Esc Cancel".to_owned()),
        "{form:?}"
    );
    dialog.heard(&LinkNews::Paired(paired(true)));
    assert_eq!(dialog.form, None);
    assert_eq!(dialog.said, Some(paired(true).to_string()));
}

/// DLG-02 (#474, items 9 and 11): `e` edits the name and the address in
/// one form, Tab moving between them; a refusal stays with why, and a
/// change closes it.
#[test]
fn dlg_02_one_form_edits_the_name_and_the_address() {
    let mut dialog = opened();
    let listed = relays();
    let mut keys = vec![DOWN, key(b"e"), key(b"\x7f")];
    keys.extend(typed("k2"));
    keys.extend([key(b"\t"), key(b"\x7f")]);
    keys.extend(typed("3"));
    keys.extend([UP]);
    keys.extend(typed("!"));
    keys.push(enter());
    let asked = inputs(&mut dialog, &keys, &listed);
    let edit = Linking::Relay(
        listed[1].relay,
        Change::Edit {
            name: Some("yak2!".to_owned()),
            address: Some("10.0.0.2:7223".to_owned()),
        },
    );
    assert_eq!(asked, [edit]);
    dialog.heard(&LinkNews::Refused(
        "another relay is already named yak2!".to_owned(),
    ));
    let (lines, _) = rendered(&dialog, &listed, 100, 30);
    let form = in_form(&lines, " Edit the relay ");
    for line in [
        "Name     yak2!",
        "Address  10.0.0.2:7223",
        "another relay is already named yak2!",
        "Enter Save  Tab Next field  Esc Cancel",
    ] {
        assert!(form.contains(&line.to_owned()), "{line:?} in {form:?}");
    }
    dialog.heard(&LinkNews::Changed);
    assert_eq!(dialog.form, None);
    dialog.input(&key(b"e"), &listed);
    dialog.input(&ESCAPE, &listed);
    assert_eq!(dialog.form, None);
}

/// DLG-02 (#474, item 13): Del asks to forget the highlighted relay,
/// Cancel focused, saying what forgetting does; Tab, Left and Right move
/// the focus, Enter acts on it and Escape cancels.
#[test]
fn dlg_02_forget_asks_first_with_cancel_focused() {
    let mut dialog = opened();
    let listed = relays();
    let del = key(b"\x1b[3~");
    assert!(inputs(&mut dialog, &[del.clone(), enter()], &listed).is_empty());
    assert_eq!(dialog.form, None, "Enter on Cancel");
    dialog.input(&del, &listed);
    let (lines, reversed) = rendered(&dialog, &listed, 100, 30);
    let form = in_form(&lines, " Forget the relay ");
    for line in [
        "Forget buildbox?",
        "Its link closes now if one is up, its sessions leave the list,",
        "and linking with it again needs a new PIN.",
        "[ Cancel ]  [ Forget ]",
    ] {
        assert!(form.contains(&line.to_owned()), "{line:?} in {form:?}");
    }
    assert!(reversed.ends_with("[ Cancel ]"), "{reversed}");
    let moves = [key(b"\t"), key(b"\t"), RIGHT, LEFT, RIGHT, RIGHT, key(b"z")];
    assert!(inputs(&mut dialog, &moves, &listed).is_empty());
    let (_, reversed) = rendered(&dialog, &listed, 100, 30);
    assert!(reversed.ends_with("[ Forget ]"), "{reversed}");
    let asked = inputs(&mut dialog, &[enter()], &listed);
    assert_eq!(asked, [Linking::Relay(listed[0].relay, Change::Forget)]);
    assert_eq!(dialog.form, None);
    dialog.input(&del, &listed);
    dialog.input(&ESCAPE, &listed);
    assert_eq!(dialog.form, None);
    dialog.input(&del, &listed);
    dialog.heard(&LinkNews::Refused("no".to_owned()));
    assert!(
        matches!(dialog.form, Some(Form::Forget(_))),
        "nothing to say"
    );
}

/// What the table says of a change asked for with no form open: why it
/// was refused, or nothing once one is made.
#[test]
fn the_table_says_why_a_change_was_refused() {
    let mut dialog = opened();
    dialog.heard(&LinkNews::Refused(
        "this relay is no longer remembered".to_owned(),
    ));
    assert_eq!(
        dialog.said.as_deref(),
        Some("this relay is no longer remembered")
    );
    dialog.heard(&LinkNews::Changed);
    assert_eq!(dialog.said, None);
    dialog.heard(&LinkNews::Unpaired("late".to_owned()));
    assert_eq!(dialog.said.as_deref(), Some("late"));
    dialog.heard(&LinkNews::Paired(paired(false)));
    assert_eq!(dialog.said, Some(paired(false).to_string()));
    assert_eq!(dialog.form, None);
}

/// DLG-01 (#474, items 2 to 5): the table's headings and rows, the
/// highlighted one reversed; the detail strip with the fingerprint, the
/// pairing date and, while its link is down, why and what happens next;
/// the key bar with the actions that apply; and with no relays, how to
/// get a PIN.
#[test]
fn dlg_01_the_table_the_detail_strip_and_the_key_bar() {
    let mut dialog = opened();
    let mut listed = relays();
    listed[2].release = None;
    let (lines, reversed) = rendered(&dialog, &listed, 110, 20);
    let shown = inside(&lines);
    let print = listed[0].fingerprint.clone();
    assert_eq!(
        shown,
        [
            "NAME                  STATE         VERSION           ADDRESS                       LAST LINKED",
            "buildbox              Linked        0.4.2             10.0.0.1:7222                 2026-11-28",
            "yak                   Link lost     0.4.2             10.0.0.2:7222                 2026-11-28",
            "pi                    Pair again    -                 10.0.0.3:7222                 2026-11-28",
            "",
            &format!("Key fingerprint {print}  Paired 2026-11-27"),
            "",
            &format!(
                "p Pair  d Disconnect  e Edit  {} Forget  Esc Close",
                crate::selector::DELETE_KEY
            ),
        ]
    );
    assert!(reversed.starts_with("buildbox"), "{reversed}");
    assert_eq!(
        lines
            .iter()
            .filter(|line| line.contains("┌ Links ─"))
            .count(),
        1
    );
    dialog.input(&DOWN, &listed);
    let (lines, _) = rendered(&dialog, &listed, 110, 20);
    let shown = inside(&lines);
    assert!(shown.contains(&"link lost; redialling, next attempt in 3s".to_owned()));
    assert!(shown.contains(&format!(
        "p Pair  d Disconnect  r Reconnect  e Edit  {} Forget  Esc Close",
        crate::selector::DELETE_KEY
    )));
    dialog.input(&DOWN, &listed);
    let (lines, _) = rendered(&dialog, &listed, 110, 20);
    assert!(
        inside(&lines)
            .iter()
            .any(|line| line.starts_with("p Pair again  e Edit"))
    );

    let (lines, _) = rendered(&opened(), &[], 110, 20);
    assert_eq!(
        inside(&lines),
        [
            "No relays are remembered.",
            "A relay serves another machine's sessions to this monitor.",
            "To pair with one, run c2 relay on that machine and press p there",
            "for a PIN, then press p here and type the relay's address and PIN.",
            "",
            "",
            "p Pair  Esc Close",
        ]
    );
    let (lines, _) = rendered(&LinksDialog::new(prefix()), &listed, 110, 20);
    assert!(
        lines.iter().all(String::is_empty),
        "a closed dialog draws nothing"
    );
}

/// With Escape as the prefix, the prefix twice cancels, and the key bar
/// and the forms say so; with Enter as the prefix, the forms name it
/// twice to submit. A narrow host clips every line.
#[test]
fn the_keys_named_follow_the_prefix_and_lines_are_clipped() {
    let escape = ControlKey::from_byte(0x1b).unwrap();
    let mut dialog = LinksDialog::new(escape);
    dialog.open();
    let (lines, _) = rendered(&dialog, &[], 110, 20);
    assert!(inside(&lines).contains(&"p Pair  Ctrl+[ then Ctrl+[ Close".to_owned()));
    let enter_prefix = ControlKey::from_byte(b'\r').unwrap();
    let mut dialog = LinksDialog::new(enter_prefix);
    dialog.open();
    dialog.input(&key(b"p"), &[]);
    let (lines, _) = rendered(&dialog, &[], 110, 20);
    let form = in_form(&lines, " Pair with a relay ");
    assert!(
        form.contains(&"Ctrl+M then Ctrl+M Pair  Tab Next field  Esc Cancel".to_owned()),
        "{form:?}"
    );
    let mut dialog = opened();
    let listed = relays();
    let (lines, _) = rendered(&dialog, &listed, 30, 20);
    assert!(lines.iter().all(|line| line.width() <= 30));
    assert!(inside(&lines).iter().any(|line| line.ends_with('…')));
    dialog.input(&key(b"\x1b[3~"), &listed);
    let (lines, _) = rendered(&dialog, &listed, 30, 20);
    assert!(lines.iter().all(|line| line.width() <= 30));
    assert!(in_form(&lines, " Forget the relay ").contains(&"Forget buildbox?".to_owned()));
}

/// Focus reports, unknown prefix keys and keypad keys do nothing in the
/// dialog.
#[test]
fn the_dialog_takes_only_keys_and_pastes() {
    let mut dialog = opened();
    let listed = relays();
    for input in [
        Routed::Focus(true),
        Routed::Unknown(0x1d, Key::Bytes(b"q".to_vec())),
        Routed::Key(Key::Keypad(b'p')),
    ] {
        assert_eq!(dialog.input(&input, &listed), None);
    }
    assert!(dialog.is_open());
    assert_eq!(dialog.form, None, "a keypad key is not a letter");
}
