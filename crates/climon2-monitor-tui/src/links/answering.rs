//! What a relay's transport plugin asks its user (#2406; links-dialog.md,
//! "Answering a transport plugin"), in a box of its own over the dialog.
//! Nothing but its command opens it. The words in it and the answer are the
//! library's [`PromptBox`]'s, which the relay's dashboard draws too; here it
//! gets the dialog's room and keys, and the frames its user has seen: no
//! input counts before one has shown the box as it is.
//!
//! An answer may be a secret: nothing here has a debug print that holds it,
//! and [`Did`] hands it on.
use super::{Form, LinksDialog};
use crate::{
    dialog,
    mouse::Gesture,
    press::{Press, press},
    router::{Key, Routed},
};
use climon2_core::utf8::whole_characters;
use climon2_monitor::{Prompt, PromptBox, PromptNumber, Reply, Room, Stroke, truncate};
use ratatui::{buffer::Buffer, layout::Rect, style::Style, text::Line};
use std::cell::Cell;
use unicode_width::UnicodeWidthStr;

/// The box's most cells across: the dialog's.
const WIDEST: u16 = super::draw::WIDEST;

/// The open box.
pub(super) struct Answering {
    open: PromptBox,
    /// The start of a character of a paste, whose rest its next part has.
    partial: Vec<u8>,
    /// The room the last frame gave the box: none until a frame has shown
    /// it as it is now.
    seen: Cell<Option<Room>>,
}

/// What the user's input in the box asks for.
pub(crate) enum Did {
    /// To hand the plugin whose prompt this is their reply.
    Reply(PromptNumber, Reply),
    /// To copy the message's address.
    Copy(String),
}

impl LinksDialog {
    /// Answer transport prompt: opens the box on `prompt`, in place of any
    /// form but one whose pairing waits on that, or closes it with none.
    pub(crate) fn answer(&mut self, prompt: Option<Prompt>) {
        let form = self.form.take();
        self.form = form.filter(Form::is_pairing);
        self.said = None;
        self.answering = prompt.map(|prompt| Answering::on(PromptBox::new(prompt, true)));
    }

    /// Whether the box is open: it takes every key and paste.
    pub(crate) fn answering(&self) -> bool {
        self.answering.is_some()
    }

    /// Input for the open box: what its user did, once they have. A box
    /// that closes leaves the table under it to the next frame, so nothing
    /// typed with the key that closed it runs a relay command.
    pub(crate) fn prompted(&mut self, input: &Routed) -> Option<Did> {
        let answering = self.answering.as_mut()?;
        if let Some(address) = answering.copied(input) {
            return Some(Did::Copy(address));
        }
        let replied = answering.take(input)?;
        self.closed();
        replied.map(|(to, reply)| Did::Reply(to, reply))
    }

    /// The box follows its prompt, which still `waits` or not. A question
    /// that is gone is emptied and says so; a message that is gone closes,
    /// and the dialog's message line says so.
    pub(crate) fn follow_prompt(&mut self, waits: impl FnOnce(PromptNumber) -> bool) {
        let Some(answering) = self.answering.take() else {
            return;
        };
        let plugin = answering.open.plugin().to_owned();
        self.answering = answering.still(waits);
        if self.answering.is_none() {
            self.closed();
            let said = format!("transport {plugin} no longer needs an answer");
            // A form over the table has a pairing, which goes on.
            self.said = self.form.is_none().then_some(said);
        }
    }

    /// The pairing under way waits on `prompt`, or on none.
    pub(crate) fn pairing_asks(&mut self, prompt: Option<&Prompt>) {
        self.asked = prompt.map(|prompt| Asked {
            plugin: prompt.plugin().to_string(),
            drawn: Cell::default(),
        });
    }

    /// What `input` does while a pairing runs, which is to be drawn as
    /// waiting on its plugin first: `answers` says whether it is the key
    /// that opens what the plugin asks.
    pub(crate) fn waiting(&self, input: &Routed, answers: bool) -> Option<Waiting> {
        let asked = self.asked.as_ref()?;
        if answers || asked.clicked(input) {
            return Some(Waiting::Answer);
        }
        (press(input) == Some(Press::Cancel)).then_some(Waiting::GiveUp)
    }

    /// Its user gave up the pairing under way: the form stays filled.
    pub(crate) fn given_up(&mut self) {
        self.asked = None;
        if let Some(Form::Pair(pairing)) = &mut self.form {
            pairing.pairing = false;
        }
    }

    fn closed(&mut self) {
        self.answering = None;
        self.bar.get_mut().covered();
    }
}

/// What the plugin of the pairing under way asks, as the form says so.
pub(super) struct Asked {
    plugin: String,
    /// Where the last frame drew that.
    drawn: Cell<Rect>,
}

impl Asked {
    /// The line that says so, in the words of a relay's transport line,
    /// `asking`.
    pub(super) fn line(&self, asking: &str) -> String {
        format!("Transport {}{asking}", self.plugin)
    }

    /// Draws `line` from the left of `row`, which takes the click.
    pub(super) fn draw(&self, line: &str, row: Rect, buffer: &mut Buffer) {
        let shown = truncate(line, row.width.into());
        buffer.set_string(row.x, row.y, &shown, Style::new());
        self.drawn.set(Rect {
            width: dialog::cells(shown.width()),
            ..row
        });
    }

    fn clicked(&self, input: &Routed) -> bool {
        let Routed::Mouse(mouse) = input else {
            return false;
        };
        let on = self.drawn.get().contains(mouse.host_cell().into());
        on && mouse.gesture() == Gesture::Click
    }
}

/// What the user does while a pairing waits on its plugin's prompt.
pub(crate) enum Waiting {
    /// They open the prompt.
    Answer,
    /// They give the pairing up.
    GiveUp,
}

impl Answering {
    /// The box `open`, which no frame has shown.
    fn on(open: PromptBox) -> Self {
        Self {
            open,
            partial: Vec::new(),
            seen: Cell::new(None),
        }
    }

    fn still(self, waits: impl FnOnce(PromptNumber) -> bool) -> Option<Self> {
        let mut gone = false;
        let open = self.open.still(|number| {
            gone = !waits(number);
            !gone
        })?;
        if gone {
            return Some(Self::on(open));
        }
        Some(Self { open, ..self })
    }

    /// The address to copy, if `input` is the key that asks for it: a
    /// pasted letter is none.
    fn copied(&self, input: &Routed) -> Option<String> {
        let Routed::Key(Key::Bytes(key)) = input else {
            return None;
        };
        let address = self.open.address(self.seen.get()?)?;
        key.eq_ignore_ascii_case(b"c").then(|| address.to_owned())
    }

    /// Takes `input`: what it replied, if it closes the box.
    fn take(&mut self, input: &Routed) -> Option<climon2_monitor::Replied> {
        let room = self.seen.get()?;
        let press = press(input)?;
        let Some(text) = self.text(press, input) else {
            return self.open.take(stroke(press)?, room);
        };
        self.open.take(Stroke::Text(&text), room)
    }

    /// The text that `input` gives, which means `press`, if it gives any.
    fn text(&mut self, press: Press<'_>, input: &Routed) -> Option<String> {
        match (press, input) {
            (_, Routed::Paste(pasted)) => Some(self.pasted(&pasted.bytes, pasted.ends)),
            (Press::Text(typed), _) => Some(String::from_utf8_lossy(typed).into_owned()),
            _ => None,
        }
    }

    /// The whole characters of a paste up to the end of `part`, less those
    /// given before. A paste comes in parts that end anywhere.
    fn pasted(&mut self, part: &[u8], ends: bool) -> String {
        self.partial.extend_from_slice(part);
        let whole = whole_characters(&self.partial);
        let whole: Vec<u8> = self.partial.drain(..whole).collect();
        if ends {
            self.partial.clear();
        }
        String::from_utf8_lossy(&whole).into_owned()
    }

    /// Draws the box centred over whatever `buffer` holds, as wide as the
    /// dialog and as tall as it needs and `under`, the host below the band,
    /// allows; returns where.
    pub(super) fn draw(&self, look: dialog::Look, under: Rect, buffer: &mut Buffer) -> Rect {
        let whole = Rect {
            width: dialog::across(under.width, WIDEST),
            height: dialog::tallest(under, u16::MAX),
            ..Rect::ZERO
        };
        let text = dialog::inside(whole, true, look.lined).text;
        let room = Room {
            cells: text.width.into(),
            rows: text.height.into(),
        };
        self.seen.set(Some(room));
        let rows = self.open.rows(room);
        let frame = dialog::frame_rows(true, look.lined);
        let height = dialog::cells(rows.len()).saturating_add(frame);
        let area = dialog::centred(under, (whole.width, height.min(whole.height)));
        let title = format!("transport {}", self.open.plugin());
        let content = look.ask(area, &title, buffer);
        for (row, line) in content.text.rows().zip(&rows) {
            let line = Line::raw(truncate(line, room.cells));
            buffer.set_line(row.x, row.y, &line, row.width);
        }
        area
    }
}

/// What each key that does anything in the box does.
const STROKES: [(Press<'static>, Stroke<'static>); 6] = [
    (Press::Cancel, Stroke::Escape),
    (Press::Enter, Stroke::Enter),
    (Press::Back, Stroke::Backspace),
    (Press::Up, Stroke::Up),
    (Press::Down, Stroke::Down),
    (Press::Space, Stroke::Text(" ")),
];

/// What `press` does in the box, if anything.
fn stroke(press: Press<'_>) -> Option<Stroke<'static>> {
    let mut strokes = STROKES.into_iter();
    strokes.find_map(|(pressed, stroke)| (pressed == press).then_some(stroke))
}

/// The prompts the host's code makes for every surface's tests.
#[cfg(test)]
#[path = "../../../climon2-plugin-host/tests/checks/prompted.rs"]
mod prompted;

#[cfg(test)]
mod tests {
    use super::{super::tests::*, prompted::kind, *};
    use crate::{
        dialog::tests::BARE,
        router::{Begin, Pasted},
    };
    use climon2_monitor::{RelayView, TransportView, command::ConsumerCommand};
    use serde_json::json;

    const HEADING: &str = "From the transport plugin foo, not from climon2:";
    const URL: &str = "https://login.example/a/1b2c";
    const SMALL: [&str; 2] = ["Enlarge the terminal", "Esc Cancel"];

    /// Three relays, the plugin of the first asking something.
    fn asking() -> Vec<RelayView> {
        let mut relays = relays();
        relays[0].offers.answer = true;
        relays[0].transport = Some(TransportView {
            name: "foo".to_owned(),
            state: Some(climon2_monitor::Condition::SignInNeeded),
            why: None,
            linked_through: None,
            dials_stored: false,
        });
        relays
    }

    /// The dialog with its box open on `prompt`, and a frame drawn.
    fn on(prompt: Prompt) -> LinksDialog {
        let mut dialog = opened();
        rendered(&dialog, &asking(), 100, 30);
        dialog.answer(Some(prompt));
        shown(&dialog);
        dialog
    }

    fn question(hidden: bool) -> LinksDialog {
        on(prompted::ask("Which account?", hidden))
    }

    fn sign_in() -> Prompt {
        prompted::show(&json!({"text": "Sign in.", "url": URL, "code": "ABCD"}))
    }

    /// The rows of the box that a new frame shows on a wide host.
    fn shown(dialog: &LinksDialog) -> Vec<String> {
        let (lines, _) = rendered(dialog, &asking(), 100, 30);
        boxed(&lines, " transport foo ")
    }

    fn paste(bytes: &[u8], begin: Begin, ends: bool) -> Routed {
        let bytes = bytes.to_vec();
        Routed::Paste(Pasted { begin, bytes, ends })
    }

    /// What each of `inputs` did, in turn.
    fn did(dialog: &mut LinksDialog, inputs: &[Routed]) -> Vec<Did> {
        let inputs = inputs.iter();
        inputs.filter_map(|input| dialog.prompted(input)).collect()
    }

    /// The kind of the one reply `input` gives.
    fn replied(dialog: &mut LinksDialog, input: &Routed) -> &'static str {
        match dialog.prompted(input) {
            Some(Did::Reply(_, reply)) => kind(&reply),
            Some(Did::Copy(_)) => "copy",
            None => "nothing",
        }
    }

    /// PRM-02 and PRM-06 (pure supplement, #2406; #938, items 16 and 20):
    /// a relay whose plugin asks something has the Answer button, and its
    /// transport line ends with the key; no other relay has either. The
    /// button and the key ask for the relay's prompt and open nothing
    /// themselves.
    #[test]
    fn prm_02_only_a_relay_whose_plugin_asks_can_be_answered() {
        let listed = asking();
        let mut dialog = opened();
        let last = |dialog: &LinksDialog| {
            let lines = inside(&rendered(dialog, &listed, 110, 30).0);
            lines.last().unwrap().clone()
        };
        assert_eq!(
            last(&dialog),
            "[ P Pair ] [ E Edit ] [ D Disconnect ] [ S Answer ] [ Del Forget ] [ Esc Close ]"
        );
        let strip = "Transport foo · Sign-in needed · S answers its question";
        let lines = inside(&rendered(&dialog, &listed, 110, 30).0);
        assert!(lines.contains(&strip.to_owned()), "{lines:#?}");
        let wanted = Some(super::super::Asks::Prompt(listed[0].relay));
        assert_eq!(
            dialog.run(ConsumerCommand::Answer, Some(&listed[0])),
            wanted
        );
        assert!(dialog.on_table(), "it opens nothing itself");
        for _ in 0..4 {
            dialog.input(&key(b"\t"), &listed);
        }
        assert_eq!(dialog.input(&enter(), &listed), wanted);
        dialog.input(&DOWN, &listed);
        assert!(!last(&dialog).contains("Answer"));

        let mut plain = LinksDialog::new(prefix(), &keymap(), false);
        plain.open();
        let lines = inside(&rendered(&plain, &listed, 110, 30).0);
        let unkeyed = "Transport foo · Sign-in needed · it asks a question";
        assert!(lines.contains(&unkeyed.to_owned()), "{lines:#?}");
        // The state's words give way, and never what opens the prompt.
        let mut long = listed.clone();
        let transport = long[0].transport.as_mut().unwrap();
        transport.why = Some("x".repeat(500));
        let lines = inside(&rendered(&opened(), &long, 80, 30).0);
        let ends = |line: &String| line.ends_with("xx… · S answers its question");
        assert!(lines.iter().any(ends), "{lines:#?}");
    }

    /// PRM-02 and PRM-06 (pure supplement): the box is over the dialog,
    /// titled with the plugin's name, and opens with climon2's line. It
    /// takes every key, a click outside leaves it, and Escape answers
    /// `cancelled` and leaves the table.
    #[test]
    fn prm_02_the_box_names_its_plugin_and_escape_cancels() {
        let mut dialog = question(false);
        let keys = "Enter Send  Esc Cancel";
        let rows = |answer| [HEADING, "Which account?", "", answer, "", keys];
        assert_eq!(shown(&dialog), rows("Answer  ▏"));
        assert!(dialog.answering() && dialog.typing() && !dialog.on_table());
        let (_, drawn) = painted(&dialog, &asking(), 100, 30);
        assert!(drawn.confirmation.is_some(), "a toast keeps clear");
        assert_eq!(drawn.area, drawn.confirmation);
        for text in ["s", "a", "m", " ", "c"] {
            assert!(did(&mut dialog, &typed(text)).is_empty());
        }
        did(&mut dialog, &[key(b"\x7f"), key(b"\t"), LEFT]);
        assert_eq!(shown(&dialog), rows("Answer  sam ▏"));
        assert_eq!(replied(&mut dialog, &ESCAPE), "cancelled");
        assert!(dialog.on_table());
        let mut dialog = question(false);
        assert_eq!(replied(&mut dialog, &enter()), "line");
        let mut dialog = on(sign_in());
        assert_eq!(replied(&mut dialog, &enter()), "dismissed");
    }

    /// PRM-02 (pure supplement): input counts only once a frame has shown
    /// the box, and what follows the key that closes it runs no relay
    /// command until one has shown the table.
    #[test]
    fn prm_02_nothing_typed_before_the_box_is_seen_answers_it() {
        let listed = asking();
        let mut dialog = opened();
        rendered(&dialog, &listed, 100, 30);
        assert!(dialog.relay(&listed).is_some());
        dialog.answer(Some(prompted::ask("Which account?", false)));
        let early = [typed("x").remove(0), enter(), ESCAPE];
        assert!(did(&mut dialog, &early).is_empty());
        assert_eq!(shown(&dialog)[3], "Answer  ▏");
        assert_eq!(replied(&mut dialog, &enter()), "line");
        assert_eq!(dialog.relay(&listed), None, "the table is not seen yet");
        rendered(&dialog, &listed, 100, 30);
        assert!(dialog.relay(&listed).is_some());
    }

    /// PRM-06 (pure supplement): a hidden answer is dots. A paste stays one
    /// wherever its parts end, within a character too, and none of its
    /// text is a key.
    #[test]
    fn prm_06_a_paste_is_the_same_wherever_its_parts_end() {
        let text = "é€\rc".as_bytes();
        for cut in 0..=text.len() {
            let mut plain = question(false);
            let mut hidden = question(true);
            for dialog in [&mut plain, &mut hidden] {
                let (first, rest) = text.split_at(cut);
                let parts = [
                    paste(first, Begin::Started, false),
                    paste(rest, Begin::Continued, true),
                ];
                assert!(did(dialog, &parts).is_empty());
            }
            assert_eq!(shown(&plain)[3], "Answer  é€c▏", "cut at {cut}");
            assert_eq!(shown(&hidden)[3], "Answer  •••▏", "cut at {cut}");
        }
        // A paste that ends within a character leaves nothing to the next.
        let mut dialog = question(false);
        let halves = [
            paste(&"é".as_bytes()[..1], Begin::Started, true),
            paste(b"x", Begin::Started, true),
        ];
        assert!(did(&mut dialog, &halves).is_empty());
        assert_eq!(shown(&dialog)[3], "Answer  x▏");
    }

    /// #938, item 20 (pure supplement): `C` copies a message's address and
    /// leaves the box open; a pasted one does not, nor does any key before
    /// the message is seen. In a question it is a letter.
    #[test]
    fn prm_06_c_copies_a_messages_address() {
        let mut dialog = on(sign_in());
        let whole = [
            HEADING,
            "Sign in.",
            &format!("Open  {URL}"),
            "Code  ABCD",
            "",
            "Enter Done  C Copy address  Esc Cancel",
        ];
        assert_eq!(shown(&dialog), whole);
        for letter in ["c", "C"] {
            match &did(&mut dialog, &typed(letter))[..] {
                [Did::Copy(address)] => assert_eq!(address, URL),
                other => panic!("{} for {letter}", other.len()),
            }
        }
        let others = [paste(b"c", Begin::Started, true), key(b"x"), DOWN];
        assert!(did(&mut dialog, &others).is_empty());
        assert_eq!(shown(&dialog), whole);
        dialog.answer(Some(sign_in()));
        assert!(did(&mut dialog, &typed("c")).is_empty(), "not seen yet");
    }

    /// PRM-02 (pure supplement): a question withdrawn while it is answered
    /// says so and is emptied. What is typed on goes nowhere, and Enter
    /// closes the box once a frame has shown it. A message withdrawn closes,
    /// and the dialog says so.
    #[test]
    fn prm_02_a_prompt_that_is_gone_says_so_and_takes_no_answer() {
        let mut dialog = question(false);
        did(&mut dialog, &typed("sam"));
        dialog.follow_prompt(|_| true);
        assert_eq!(shown(&dialog)[3], "Answer  sam▏");
        dialog.follow_prompt(|_| false);
        assert!(did(&mut dialog, &[enter(), ESCAPE]).is_empty());
        assert!(dialog.answering(), "its user has not seen that yet");
        let note = "The plugin no longer asks this. What you typed is gone.";
        assert_eq!(shown(&dialog), [note, "", "Esc Close"]);
        dialog.follow_prompt(|_| false);
        assert!(did(&mut dialog, &typed("sam")).is_empty());
        assert!(dialog.answering());
        assert_eq!(replied(&mut dialog, &enter()), "nothing");
        assert!(dialog.on_table());

        let mut dialog = on(sign_in());
        dialog.follow_prompt(|_| false);
        assert!(dialog.on_table());
        assert_eq!(dialog.relay(&asking()), None, "the table is not seen yet");
        let said = "transport foo no longer needs an answer".to_owned();
        let lines = inside(&rendered(&dialog, &asking(), 100, 30).0);
        assert!(lines.contains(&said), "{lines:#?}");
        dialog.follow_prompt(|_| panic!("no box is open"));
        dialog.answer(Some(sign_in()));
        assert_eq!(dialog.said, None);
        dialog.answer(None);
        assert!(dialog.on_table(), "the prompt went before it opened");
    }

    /// PRM-02 (pure supplement): closing the dialog, or another relay
    /// command, closes the box with no reply and drops what was typed: the
    /// prompt opened again is empty. The box takes the place of a form.
    #[test]
    fn prm_02_a_box_left_open_is_dropped_with_what_was_typed() {
        let listed = asking();
        let mut dialog = question(false);
        did(&mut dialog, &typed("sam"));
        dialog.close();
        dialog.open();
        assert!(dialog.on_table());
        dialog.edit(&listed[0]);
        dialog.answer(Some(prompted::ask("Which account?", false)));
        assert_eq!(shown(&dialog)[3], "Answer  ▏");
        assert_eq!(dialog.form, None);
        dialog.run(ConsumerCommand::Pair, None);
        assert!(!dialog.answering() && !dialog.on_table());
    }

    /// PRM-06 (pure supplement): at every size of host, climon2's line is
    /// whole above the plugin's words, or none of them shows and only
    /// Escape counts.
    #[test]
    fn prm_06_climon2s_line_is_there_at_every_size() {
        let words = "word ".repeat(60);
        let mut both = [false; 2];
        for (cols, rows) in (1..70).flat_map(|cols| (1..26).map(move |rows| (cols, rows))) {
            let mut dialog = opened();
            dialog.answer(Some(prompted::ask(words.trim(), false)));
            let (lines, _) = rendered(&dialog, &asking(), cols, rows);
            // Words break where the row ends, so only their letters count.
            let screen = lines.concat().replace(['│', ' '], "");
            let whole = screen.contains(&HEADING.replace(' ', ""));
            assert!(
                whole || !screen.contains("wordword"),
                "{cols} by {rows}: {lines:#?}"
            );
            assert!(did(&mut dialog, &typed("x")).is_empty());
            let sends = replied(&mut dialog, &enter()) == "line";
            assert_eq!(sends, whole, "{cols} by {rows}: {lines:#?}");
            both[usize::from(sends)] = true;
        }
        assert_eq!(both, [true; 2], "some are too small and some are not");

        let mut dialog = question(true);
        let (lines, _) = rendered(&dialog, &asking(), 100, 7);
        assert_eq!(boxed(&lines, " transport foo "), SMALL);
        assert_eq!(replied(&mut dialog, &ESCAPE), "cancelled");
    }

    /// CHR-08 (pure supplement): with chrome off the box has its title as a
    /// heading, whose row the prompt does not get: one row less, and there
    /// is no room for it.
    #[test]
    fn prm_06_the_box_is_drawn_without_chrome() {
        let bare = |rows| {
            let area = Rect::new(0, 0, 100, rows);
            let mut buffer = Buffer::empty(area);
            let listed = asking();
            let look = crate::links::Look {
                relays: &listed,
                theme: crate::theme::Theme::new(None),
                dialog: BARE,
            };
            let shown = question(false).render(look, area, &mut buffer);
            let place = shown.confirmation.map(|area| (area.x, area.height));
            let lines = drawn(&buffer).0.into_iter();
            let lines: Vec<String> = lines.map(|line| line.trim().to_owned()).collect();
            (place, lines)
        };
        let (place, lines) = bare(7);
        assert_eq!(place, Some((4, 7)));
        assert_eq!(lines[..2], ["transport foo", HEADING]);
        assert_eq!(lines[6], "Enter Send  Esc Cancel");
        let (_, lines) = bare(6);
        assert!(lines.contains(&SMALL[0].to_owned()), "{lines:#?}");
    }

    /// The pairing form, its pairing under way.
    fn pairing(hints: bool) -> LinksDialog {
        let mut dialog = LinksDialog::new(prefix(), &keymap(), hints);
        dialog.open();
        dialog.pair(None);
        let mut keys = typed("yak.example\t\t12345678");
        keys.push(enter());
        assert_eq!(inputs(&mut dialog, &keys, &[]).len(), 1);
        assert!(dialog.pairing());
        dialog
    }

    fn form(dialog: &LinksDialog) -> Vec<String> {
        inside(&rendered(dialog, &[], 100, 30).0)
    }

    fn does(dialog: &LinksDialog, input: &Routed, answers: bool) -> &'static str {
        match dialog.waiting(input, answers) {
            Some(Waiting::Answer) => "answer",
            Some(Waiting::GiveUp) => "give up",
            None => "nothing",
        }
    }

    /// A click on the first cell of `text`, `past` cells on.
    fn click(dialog: &LinksDialog, text: &str, past: usize) -> Routed {
        let (lines, _) = rendered(dialog, &[], 100, 30);
        let mut found = lines.iter().enumerate();
        let at = found.find_map(|(row, line)| Some((row, line[..line.find(text)?].width())));
        let (row, column) = at.unwrap_or_else(|| panic!("no {text} in {lines:#?}"));
        Routed::Mouse(crate::mouse::Mouse {
            code: 0,
            column: u16::try_from(column + past + 1).unwrap(),
            row: u16::try_from(row + 1).unwrap(),
            released: false,
        })
    }

    /// PRM-02 and TLK-14 (#2405): while a pairing waits on what its plugin
    /// asks, the form says so in the words of a relay's transport line; the
    /// command's key or a click on that line opens it and Escape gives the
    /// pairing up. No other input does anything, and none of these does once
    /// the pairing waits on no question.
    #[test]
    fn prm_02_a_pairing_form_says_that_its_plugin_asks() {
        let line = "Transport foo · S answers its question";
        let mut dialog = pairing(true);
        assert!(!form(&dialog).contains(&line.to_owned()));
        assert_eq!(does(&dialog, &ESCAPE, false), "nothing");
        assert_eq!(does(&dialog, &key(b"s"), true), "nothing");
        dialog.pairing_asks(Some(&sign_in()));
        let lines = form(&dialog);
        let at = lines.iter().position(|said| said == line);
        let above = &lines[at.unwrap_or_else(|| panic!("{lines:#?}")) - 1];
        assert_eq!(above, "Pairing with the relay at yak.example...");
        assert_eq!(does(&dialog, &ESCAPE, false), "give up");
        assert_eq!(does(&dialog, &key(b"s"), true), "answer");
        assert_eq!(does(&dialog, &key(b"9"), false), "nothing");
        let last = line.width() - 1;
        for past in [0, last] {
            let on = click(&dialog, line, past);
            assert_eq!(does(&dialog, &on, false), "answer", "{past}");
        }
        for beside in [
            click(&dialog, line, last + 1),
            click(&dialog, "Pairing with", 0),
        ] {
            assert_eq!(does(&dialog, &beside, false), "nothing");
        }
        let on = click(&dialog, line, 0);
        let Routed::Mouse(pressed) = on else {
            unreachable!()
        };
        let released = Routed::Mouse(crate::mouse::Mouse {
            released: true,
            ..pressed
        });
        assert_eq!(does(&dialog, &released, false), "nothing");
        dialog.pairing_asks(None);
        assert_eq!(does(&dialog, &on, false), "nothing");
        assert!(!form(&dialog).contains(&line.to_owned()));

        let mut plain = pairing(false);
        plain.pairing_asks(Some(&sign_in()));
        let line = "Transport foo · it asks a question".to_owned();
        assert!(form(&plain).contains(&line));
    }

    /// PRM-02 (#2405): the box opens over the pairing form, which keeps what
    /// it holds and hears what the pairing came to; the box closes and no
    /// other than the form is left. A pairing given up leaves the form
    /// filled, to try again.
    #[test]
    fn prm_02_the_box_opens_over_the_pairing_form() {
        let mut dialog = pairing(true);
        dialog.pairing_asks(Some(&sign_in()));
        dialog.answer(Some(sign_in()));
        assert!(dialog.answering() && dialog.pairing());
        let (_, told) = painted(&dialog, &[], 100, 30);
        assert!(told.cursor.is_none(), "the form's field is under the box");
        assert!(told.confirmation.is_some());
        dialog.follow_prompt(|_| false);
        assert!(!dialog.answering() && dialog.pairing());
        assert_eq!(dialog.said, None, "the pairing goes on");
        dialog.answer(Some(sign_in()));
        dialog.heard(&climon2_monitor::LinkNews::Unpaired("no".to_owned()));
        assert!(dialog.answering() && !dialog.pairing());

        let mut dialog = pairing(true);
        dialog.pairing_asks(Some(&sign_in()));
        dialog.given_up();
        assert!(!dialog.pairing());
        let lines = form(&dialog);
        assert!(
            lines
                .iter()
                .any(|line| line.starts_with("Address    [ yak.example "))
        );
        assert!(!lines.concat().contains("Pairing with"), "{lines:#?}");
        assert_eq!(inputs(&mut dialog, &[enter()], &[]).len(), 1, "again");
        assert_eq!(does(&dialog, &ESCAPE, false), "nothing", "a new pairing");
    }
}
