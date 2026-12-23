//! What `c2 web pair` does with each thing it is told and each key: a
//! pure function, which the command carries out at its terminal and its
//! connection ([`super::converse`]).
use super::{
    Input,
    approval::{Approval, Frame, Size, Verdict},
    choice::{self, Choice},
    invitation::Invitation,
};
use crate::{json, supplied::Supplied};
use climon2_core::config::web::Origin;
use serde_json::{Value, json};

pub(crate) const NOT_UNDERSTOOD: &str =
    "the web monitor sent something this command does not understand; no browser was paired";
/// What the place of a newer pairing is told of the one it replaced.
const REPLACED_ANOTHER: &str =
    "This pairing took the place of one that was under way, whose code no longer works.\n";
pub(crate) const WENT_AWAY: &str = "the web monitor went away before the pairing ended";
/// Why nothing was started when the terminal's input ended at the
/// question.
pub(crate) const NOT_CHOSEN: &str = "no address was chosen, so no pairing was started";

/// How the command ends.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Outcome {
    /// A browser is paired.
    Paired,
    /// Nobody is paired, and why.
    Failed(String),
    /// A signal stopped the command.
    Stopped(u32),
}

/// What the dialogue does next.
#[derive(Debug, Eq, PartialEq)]
pub(crate) enum Step {
    /// Shows text on the terminal.
    Say(String),
    /// Shows a question on the terminal, and reads the line that answers
    /// it. What was typed before the question was shown is dropped.
    Ask(String),
    /// Sends a message to the web monitor.
    Send(Value),
    /// Draws the approval dialog, opening it first when it is not open.
    Draw(Frame),
    /// Closes the approval dialog, when it is open: the terminal is as it
    /// was before.
    Close,
    /// Ends the command.
    End(Outcome),
}

/// How far the dialogue has come.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Stage {
    /// The opening was sent. The address is the one held, or is still to
    /// be chosen.
    Opening(Choice),
    /// The user is asked which of these public addresses to pair at.
    Choosing(Vec<Origin>),
    /// `pair` was sent, for this address.
    Starting(String),
    /// The code is shown: a browser is waited for.
    Waiting,
    /// The approval dialog is open.
    Deciding(Approval),
    /// The approval or the cancellation was sent, with the name held.
    Ending(Supplied),
}

/// The dialogue of one `c2 web pair` with its web monitor and its user.
/// Pure: it reads and writes nothing itself.
#[derive(Debug)]
pub(crate) struct Dialogue {
    stage: Stage,
    /// This command's build.
    build: &'static str,
}

/// The text of the member `name` of `message`.
fn text<'a>(message: &'a Value, name: &str) -> Option<&'a str> {
    message.get(name)?.as_str()
}

/// The whole minutes the `code` message `message` says its code is good
/// for. None when it does not say.
fn good_for_minutes(message: &Value) -> Option<u64> {
    Some(message.get("expires_ms")?.as_u64()? / 60_000)
}

/// The text of the QR code that the `code` message `message` holds: none
/// at `localhost`. None when the message does not say.
fn link(message: &Value) -> Option<Option<&str>> {
    match message.get("link")? {
        Value::Null => Some(None),
        link => link.as_str().map(Some),
    }
}

/// The pairing code of the `code` message `message`, in its two groups.
fn code(message: &Value) -> Option<String> {
    grouped(text(message, "code")?, 8, char::is_ascii_alphanumeric)
}

/// What the `code` message `message` has its command show for a pairing
/// at `address`. None when the message is not understood.
fn invitation<'a>(message: &'a Value, address: &'a str) -> Option<Invitation<'a>> {
    Some(Invitation {
        code: code(message)?,
        address,
        minutes: good_for_minutes(message)?,
        replaced: replaced_another(message)?,
        link: link(message)?,
    })
}

/// What the `code` message `message` has its command say of a pairing it
/// replaced: a line when it took another's place, and nothing when it took
/// none. None when the message does not say which.
fn replaced_another(message: &Value) -> Option<&'static str> {
    let replaced = message.get("replaced")?.as_bool()?;
    Some(if replaced { REPLACED_ANOTHER } else { "" })
}

/// `digits` in two groups, when it is `length` characters that `allowed`
/// admits: a code or a check number as the user reads it.
fn grouped(digits: &str, length: usize, allowed: fn(&char) -> bool) -> Option<String> {
    let exact = digits.chars().count() == length && digits.chars().all(|digit| allowed(&digit));
    let (first, second) = digits.split_at_checked(length / 2)?;
    exact.then(|| format!("{first} {second}"))
}

impl Dialogue {
    /// The dialogue of a command of `build`, for the address that
    /// `choice` holds or leaves to the user.
    pub(crate) fn at(choice: Choice, build: &'static str) -> Self {
        Self {
            stage: Stage::Opening(choice),
            build,
        }
    }

    /// The opening: this command states its build.
    pub(crate) fn open(&self) -> Step {
        Step::Send(json!({ "type": "hello", "build": self.build }))
    }

    /// What `input` leads to, in a terminal of `size`.
    pub(crate) fn take(&mut self, input: Input, size: Size) -> Vec<Step> {
        match input {
            Input::Told(message) => {
                let told = self.told(&message, size);
                told.unwrap_or_else(|| ended(NOT_UNDERSTOOD))
            }
            Input::Lost => ended(WENT_AWAY),
            Input::Stopped(signal) => stopped(signal),
            other => self.at_terminal(other, size),
        }
    }

    /// What follows something that happened at the terminal: keys, its
    /// user gone, which cancels, or a new size.
    fn at_terminal(&mut self, input: Input, size: Size) -> Vec<Step> {
        match input {
            Input::Keys(bytes) => self.keyed(&bytes, size),
            Input::Left => self.left(),
            _ => self.drawn(size),
        }
    }

    /// The terminal's input ended. At the question nothing is started,
    /// and at the dialog the pairing is cancelled.
    fn left(&mut self) -> Vec<Step> {
        match self.stage {
            Stage::Choosing(_) => ended(NOT_CHOSEN),
            _ => self.decided(Verdict::Cancel),
        }
    }

    /// What a message of the web monitor leads to. None when it is not
    /// one that is in order.
    fn told(&mut self, message: &Value, size: Size) -> Option<Vec<Step>> {
        match (
            self.stage.clone(),
            text(message, "type").unwrap_or_default(),
        ) {
            (Stage::Opening(choice), "hello") => self.greeted(message, choice),
            (Stage::Starting(address), "code") => self.coded(message, &address, size),
            (Stage::Waiting, "check") => self.checked(message, size),
            (_, kind) => self.over(kind, message),
        }
    }

    /// What any other message leads to: once the opening is done, `ended`
    /// ends the pairing as it says. Nothing else is in order.
    fn over(&mut self, kind: &str, message: &Value) -> Option<Vec<Step>> {
        if let Stage::Opening(_) = self.stage {
            return None;
        }
        (kind == "ended").then(|| self.ended(message)).flatten()
    }

    /// The web monitor answered the opening. One of another build is not
    /// asked for anything: its messages may mean something else.
    fn greeted(&mut self, message: &Value, choice: Choice) -> Option<Vec<Step>> {
        let version = Supplied::new(text(message, "version")?);
        if text(message, "build")? != self.build {
            return Some(ended(&format!(
                "the web monitor that is running is climon2 {version}, another version than \
                 this command's ({}); stop it and start c2 web again to pair a browser",
                env!("CARGO_PKG_VERSION")
            )));
        }
        Some(self.settled(choice))
    }

    /// What follows the opening: the pairing is started for the address
    /// that is settled, or the user is asked which of several.
    fn settled(&mut self, choice: Choice) -> Vec<Step> {
        match choice {
            Choice::At(address) => self.started(address),
            Choice::Among(served) => {
                let question = choice::question(&served);
                self.stage = Stage::Choosing(served);
                vec![Step::Ask(question)]
            }
        }
    }

    /// The address is settled: the pairing is started for it.
    fn started(&mut self, address: String) -> Vec<Step> {
        let pair = json!({ "type": "pair", "address": address });
        self.stage = Stage::Starting(address);
        vec![Step::Send(pair)]
    }

    /// The user answered the question with `line`: a number of the list
    /// starts the pairing for its address, and anything else is asked
    /// again.
    fn chose(&mut self, line: &[u8], served: &[Origin]) -> Vec<Step> {
        match choice::answered(line, served) {
            Some(address) => self.started(address.to_string()),
            None => vec![Step::Ask(choice::again(served))],
        }
    }

    /// The pairing is started for `address`: the code is shown as a
    /// terminal of `size` can show it, with the QR code of a public
    /// address, and that the pairing took another's place, when it did.
    fn coded(&mut self, message: &Value, address: &str, size: Size) -> Option<Vec<Step>> {
        let said = invitation(message, address)?.text(size);
        self.stage = Stage::Waiting;
        Some(vec![Step::Say(said)])
    }

    /// A browser entered the code: the approval dialog opens with its
    /// check number, the address it used and the name it suggested.
    fn checked(&mut self, message: &Value, size: Size) -> Option<Vec<Step>> {
        let members = ["check_number", "address", "suggested_name"];
        let [number, address, suggested] = json::texts(message, members)?;
        let number = grouped(number, 6, char::is_ascii_digit)?;
        let (address, suggested) = (Supplied::new(address), Supplied::name(suggested)?);
        self.stage = Stage::Deciding(Approval::new(address, number, suggested));
        Some(self.drawn(size))
    }

    /// The approval dialog as a terminal of `size` shows it now. Nothing
    /// while it is not open.
    fn drawn(&mut self, size: Size) -> Vec<Step> {
        match &mut self.stage {
            Stage::Deciding(approval) => vec![Step::Draw(approval.frame(size))],
            _ => Vec::new(),
        }
    }

    /// What the user typed or clicked, in a terminal of `size`. Only the
    /// question and the open dialog take it: anything else is dropped.
    fn keyed(&mut self, bytes: &[u8], size: Size) -> Vec<Step> {
        match &self.stage {
            Stage::Choosing(served) => self.chose(bytes, &served.clone()),
            Stage::Deciding(_) => self.pressed(bytes, size),
            _ => Vec::new(),
        }
    }

    /// What the user typed or clicked at the open dialog. The first key
    /// that decides ends the dialog, and what follows it is dropped too.
    fn pressed(&mut self, bytes: &[u8], size: Size) -> Vec<Step> {
        let Stage::Deciding(approval) = &mut self.stage else {
            return Vec::new();
        };
        match approval.take(bytes, size) {
            Some(verdict) => self.decided(verdict),
            None => self.drawn(size),
        }
    }

    /// The user decided, or left, which cancels: the dialog closes and
    /// the web monitor is told. Nothing while the dialog is not open.
    fn decided(&mut self, verdict: Verdict) -> Vec<Step> {
        let Stage::Deciding(approval) = &self.stage else {
            return Vec::new();
        };
        let name = approval.name();
        let message = match verdict {
            Verdict::Approve(name) => json!({ "type": "approve", "name": name.text() }),
            Verdict::Cancel => json!({ "type": "cancel" }),
            Verdict::Interrupt => return stopped(INTERRUPT),
        };
        self.stage = Stage::Ending(name);
        vec![Step::Close, Step::Send(message)]
    }

    /// The pairing ended.
    fn ended(&mut self, message: &Value) -> Option<Vec<Step>> {
        let result = text(message, "result")?;
        if result != "paired" {
            return Some(ended(unpaired(result)));
        }
        let Stage::Ending(name) = &self.stage else {
            return None;
        };
        let id = text(message, "browser")?;
        let hexadecimal = id.len() == 8 && id.chars().all(|digit| digit.is_ascii_hexdigit());
        hexadecimal.then(|| {
            vec![
                Step::Say(format!("Paired {name} (browser ID {id}).\n")),
                Step::End(Outcome::Paired),
            ]
        })
    }
}

/// The signal that Ctrl+C is.
const INTERRUPT: u32 = 2;

/// The steps that end the command as failed for `reason`, on a line of
/// its own, with the dialog closed first.
fn ended(reason: &str) -> Vec<Step> {
    vec![
        Step::Close,
        Step::Say("\n".to_owned()),
        Step::End(Outcome::Failed(reason.to_owned())),
    ]
}

/// The steps that end the command as stopped by `signal`. Its connection
/// closes with it, which cancels the pairing.
fn stopped(signal: u32) -> Vec<Step> {
    vec![
        Step::Close,
        Step::Say("\n".to_owned()),
        Step::End(Outcome::Stopped(signal)),
    ]
}

/// Why a pairing paired nobody, for each result that says so.
const UNPAIRED: [(&str, &str); 7] = [
    (
        "full",
        "32 browsers are paired already, and no more can be; no browser was paired. Revoke \
         one first: c2 web revoke <browser>",
    ),
    (
        "unanswered",
        "nobody approved the browser within five minutes, so the pairing ended; no browser \
         was paired",
    ),
    ("expired", "the pairing code expired; no browser was paired"),
    (
        "cancelled",
        "the pairing was cancelled; no browser was paired",
    ),
    (
        "replaced",
        "a newer pairing took this one's place; no browser was paired",
    ),
    (
        "wrong_codes",
        "five wrong codes were entered, so the pairing was cancelled; no browser was paired",
    ),
    (
        "failed",
        "the browser could not be saved, so it was not paired; the web monitor's log says why",
    ),
];

/// Why a pairing that ended as `result` paired nobody.
fn unpaired(result: &str) -> &'static str {
    let known = UNPAIRED.iter().find(|(word, _)| *word == result);
    known.map_or("the pairing ended; no browser was paired", |(_, why)| why)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{
        super::approval::tests::{WIDE, approval, shown},
        *,
    };

    pub(crate) const BUILD: &str = "0123456789abcdef";
    const HERE: &str = "http://localhost:7280";

    pub(crate) fn dialogue() -> Dialogue {
        Dialogue::at(Choice::At(HERE.to_owned()), BUILD)
    }

    pub(crate) fn hello(build: &str) -> Input {
        Input::Told(json!({ "type": "hello", "build": build, "version": "0.1.0" }))
    }

    pub(crate) fn code() -> Input {
        code_of(false)
    }

    /// The `code` message of a pairing that took the place of one under
    /// way, when `replaced`.
    fn code_of(replaced: bool) -> Input {
        Input::Told(json!({
            "type": "code",
            "code": "7KQ2M4XP",
            "expires_ms": 120_000,
            "link": null,
            "replaced": replaced,
        }))
    }

    pub(crate) fn check(name: &str) -> Input {
        Input::Told(json!({
            "type": "check",
            "check_number": "041977",
            "suggested_name": name,
            "address": HERE,
        }))
    }

    pub(crate) fn ended(result: &str) -> Input {
        Input::Told(json!({ "type": "ended", "result": result }))
    }

    pub(crate) fn paired() -> Input {
        Input::Told(json!({ "type": "ended", "result": "paired", "browser": "9ce2277e" }))
    }

    pub(crate) fn keys(bytes: &[u8]) -> Input {
        Input::Keys(bytes.to_vec())
    }

    pub(crate) fn say(text: &str) -> Step {
        Step::Say(text.to_owned())
    }

    /// The steps that end the command as failed for `reason`.
    pub(crate) fn failed(reason: &str) -> Vec<Step> {
        vec![
            Step::Close,
            say("\n"),
            Step::End(Outcome::Failed(reason.to_owned())),
        ]
    }

    /// The steps that end the command as stopped by `signal`.
    pub(crate) fn stopped_by(signal: u32) -> Vec<Step> {
        vec![Step::Close, say("\n"), Step::End(Outcome::Stopped(signal))]
    }

    /// The steps that close the dialog and send `message`.
    fn closing(message: Value) -> Vec<Step> {
        vec![Step::Close, Step::Send(message)]
    }

    fn approve(name: &str) -> Vec<Step> {
        closing(json!({ "type": "approve", "name": name }))
    }

    fn cancel() -> Vec<Step> {
        closing(json!({ "type": "cancel" }))
    }

    /// A dialogue that took `inputs`.
    fn after(inputs: impl IntoIterator<Item = Input>) -> Dialogue {
        let mut dialogue = dialogue();
        for input in inputs {
            dialogue.take(input, WIDE);
        }
        dialogue
    }

    /// A dialogue whose approval dialog is open for a browser that calls
    /// itself Safari.
    fn deciding() -> Dialogue {
        after([hello(BUILD), code(), check("Safari")])
    }

    /// The one frame that `steps` draw.
    fn frame(steps: &[Step]) -> &Frame {
        match steps {
            [Step::Draw(frame)] => frame,
            other => panic!("{other:?} draw no one frame"),
        }
    }

    /// WCMD-03: the whole dialogue. The code is shown in two groups with
    /// the address to open. Then the dialog opens with the check number in
    /// two groups, the address the browser used and its name; and only
    /// pressing Approve approves, under the name the user typed.
    #[test]
    fn the_dialogue_shows_the_code_then_the_dialog_and_approves_on_approve() {
        let mut dialogue = dialogue();
        assert_eq!(
            dialogue.open(),
            Step::Send(json!({ "type": "hello", "build": BUILD }))
        );
        assert_eq!(
            dialogue.take(hello(BUILD), WIDE),
            [Step::Send(json!({ "type": "pair", "address": HERE }))]
        );
        assert_eq!(
            dialogue.take(code(), WIDE),
            [say("Pairing code: 7KQ2 M4XP\n\n\
                 Open http://localhost:7280 in the browser to pair, and enter the code there.\n\
                 The code is good for 2 minutes and for one browser. Ctrl+C cancels.\n\
                 Waiting for the browser...\n")]
        );
        let opened = dialogue.take(check("Safari, iPhone"), WIDE);
        assert_eq!(frame(&opened), &approval("Safari, iPhone").frame(WIDE));
        let lines = shown(frame(&opened));
        assert_eq!(lines[2], "  Address it used: \"http://localhost:7280\"");
        assert_eq!(lines[3], "  Check number:    041 977");
        assert_eq!(lines[10], "  [  Approve  ]   [> Cancel <]");

        let erase = [0x7f; 14];
        dialogue.take(keys(&erase), WIDE);
        let typed = dialogue.take(keys(b"  My phone "), WIDE);
        assert_eq!(shown(frame(&typed))[7], "  Name: \"  My phone \"");
        let chosen = dialogue.take(keys(b"\t"), WIDE);
        assert_eq!(shown(frame(&chosen))[10], "  [> Approve <]   [  Cancel  ]");
        assert_eq!(dialogue.take(keys(b"\r"), WIDE), approve("My phone"));
        assert_eq!(
            dialogue.take(paired(), WIDE),
            [
                say("Paired \"My phone\" (browser ID 9ce2277e).\n"),
                Step::End(Outcome::Paired)
            ]
        );
    }

    /// Approving needs no typing: the browser's own name is offered as it
    /// is, and a click on Approve, or Tab and Enter, approves under it.
    #[test]
    fn the_suggested_name_is_approved_as_it_is() {
        for pressed in [&b"\t\r"[..], b"\x1b[D\r", b"\x1b[<0;5;11M\x1b[<0;5;11m"] {
            assert_eq!(
                deciding().take(keys(pressed), WIDE),
                approve("Safari"),
                "{pressed:?}"
            );
        }
    }

    /// Enter alone, Escape, a click on Cancel and input that ends each
    /// cancel, and typing `yes` approves nothing.
    #[test]
    fn nothing_but_a_press_of_approve_approves() {
        for cancels in [
            &b"\r"[..],
            b"\x1b",
            b"\x1b[<0;20;11M\x1b[<0;20;11m",
            b"yes\r",
            b"y\r",
        ] {
            assert_eq!(
                deciding().take(keys(cancels), WIDE),
                cancel(),
                "{cancels:?}"
            );
        }
        assert_eq!(deciding().take(Input::Left, WIDE), cancel());
        let mut dialogue = deciding();
        let typed = dialogue.take(keys(b"yes"), WIDE);
        assert_eq!(shown(frame(&typed))[7], "  Name: \"Safariyes\"");
        assert!(matches!(dialogue.stage, Stage::Deciding(_)));
        // A click in a terminal too small to show the buttons whole presses
        // nothing.
        let small = Size {
            columns: 20,
            rows: 24,
        };
        let mut dialogue = deciding();
        let clicked = dialogue.take(keys(b"\x1b[<0;5;11M\x1b[<0;5;11m"), small);
        assert!(!frame(&clicked).clickable);
        assert!(matches!(dialogue.stage, Stage::Deciding(_)));
    }

    /// What follows the key that decided is dropped: it neither approves
    /// after a cancel nor is sent anywhere.
    #[test]
    fn what_follows_a_decision_is_dropped() {
        let mut dialogue = deciding();
        assert_eq!(dialogue.take(keys(b"\r\t\r"), WIDE), cancel());
        for later in [
            keys(b"\t\r"),
            keys(b"\x1b[<0;5;11M\x1b[<0;5;11m"),
            Input::Left,
        ] {
            assert_eq!(dialogue.take(later, WIDE), []);
        }
        assert_eq!(dialogue.take(Input::Resized, WIDE), []);
    }

    /// What is typed or clicked before the dialog is open is dropped, and
    /// approves nothing: the dialog still opens with Cancel chosen.
    #[test]
    fn what_is_typed_before_the_dialog_is_open_is_dropped() {
        let stages = [vec![], vec![hello(BUILD)], vec![hello(BUILD), code()]];
        for taken in stages {
            let mut dialogue = after(taken);
            let before = dialogue.stage.clone();
            for input in [keys(b"\t\r"), keys(b"yes\r"), Input::Left, Input::Resized] {
                assert_eq!(dialogue.take(input, WIDE), [], "{before:?}");
            }
            assert_eq!(dialogue.stage, before);
        }
        let mut dialogue = after([hello(BUILD), code(), keys(b"\t"), keys(b"\t\r")]);
        let opened = dialogue.take(check("Safari"), WIDE);
        assert_eq!(shown(frame(&opened))[10], "  [  Approve  ]   [> Cancel <]");
    }

    /// Ctrl+C in the dialog, and a signal at any time, end the command as a
    /// shell reports them, with the dialog closed first. Nothing is sent:
    /// the connection that closes with the command cancels the pairing.
    #[test]
    fn ctrl_c_and_a_signal_end_the_command() {
        assert_eq!(deciding().take(keys(b"\x03"), WIDE), stopped_by(2));
        assert_eq!(deciding().take(keys(b"\t\x03\r"), WIDE), stopped_by(2));
        let stages = [
            vec![],
            vec![hello(BUILD), code()],
            vec![hello(BUILD), code(), check("Safari")],
            vec![hello(BUILD), code(), check("Safari"), keys(b"\t\r")],
        ];
        for taken in stages {
            for signal in [1, 2, 15] {
                let stopped = after(taken.iter().map(clone)).take(Input::Stopped(signal), WIDE);
                assert_eq!(stopped, stopped_by(signal));
            }
        }
    }

    fn clone(input: &Input) -> Input {
        match input {
            Input::Told(message) => Input::Told(message.clone()),
            Input::Keys(bytes) => Input::Keys(bytes.clone()),
            other => panic!("{other:?}"),
        }
    }

    /// A terminal that changes size has the dialog drawn again for its new
    /// size.
    #[test]
    fn a_resized_terminal_has_the_dialog_drawn_again() {
        let mut dialogue = deciding();
        let narrow = Size {
            columns: 20,
            rows: 30,
        };
        let drawn = dialogue.take(Input::Resized, narrow);
        assert_eq!(frame(&drawn), &approval("Safari").frame(narrow));
        assert!(!frame(&drawn).clickable);
    }

    /// Keys that come from a terminal that has changed its size, before
    /// the dialog is drawn for the new size, approve nothing: the dialog is
    /// drawn again, with Cancel chosen. Too small to show it, the terminal
    /// is told so, and enlarged again it shows the dialog as it opened.
    #[test]
    fn keys_from_a_resized_terminal_approve_nothing() {
        let small = Size { rows: 10, ..WIDE };
        let mut dialogue = deciding();
        dialogue.take(keys(b"\t"), WIDE);
        let drawn = dialogue.take(keys(b"\r"), small);
        assert!(!frame(&drawn).clickable);
        assert_eq!(
            shown(frame(&drawn))[0],
            "The terminal is too small to approve here."
        );
        assert_eq!(drawn.len(), 1, "nothing is sent: {drawn:?}");
        let drawn = dialogue.take(keys(b"\t\r"), WIDE);
        assert_eq!(drawn.len(), 1, "nothing is sent: {drawn:?}");
        assert_eq!(shown(frame(&drawn))[10], "  [  Approve  ]   [> Cancel <]");
        let approved = dialogue.take(keys(b"\t\r"), WIDE);
        assert_eq!(
            approved,
            [
                Step::Close,
                Step::Send(json!({ "type": "approve", "name": "Safari" }))
            ]
        );
    }

    /// A web monitor of another build is asked for nothing: the command
    /// ends naming the version that runs, cleaned.
    #[test]
    fn a_web_monitor_of_another_build_is_asked_for_nothing() {
        let other = json!({
            "type": "hello", "build": "fedcba9876543210", "version": "0.2.0\u{1b}[2J",
        });
        let reason = format!(
            "the web monitor that is running is climon2 \"0.2.0[2J\", another version than \
             this command's ({}); stop it and start c2 web again to pair a browser",
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(dialogue().take(Input::Told(other), WIDE), failed(&reason));
    }

    /// Each ending that pairs nobody ends the command with its reason,
    /// whenever it comes once the opening is done: the dialog is closed
    /// first.
    #[test]
    fn each_ending_that_pairs_nobody_has_its_reason() {
        for (result, reason) in [
            ("expired", "the pairing code expired; no browser was paired"),
            (
                "cancelled",
                "the pairing was cancelled; no browser was paired",
            ),
            (
                "replaced",
                "a newer pairing took this one's place; no browser was paired",
            ),
            (
                "wrong_codes",
                "five wrong codes were entered, so the pairing was cancelled; no browser was \
                 paired",
            ),
            (
                "unanswered",
                "nobody approved the browser within five minutes, so the pairing ended; no \
                 browser was paired",
            ),
            (
                "failed",
                "the browser could not be saved, so it was not paired; the web monitor's log \
                 says why",
            ),
            (
                "full",
                "32 browsers are paired already, and no more can be; no browser was paired. \
                 Revoke one first: c2 web revoke <browser>",
            ),
            ("later", "the pairing ended; no browser was paired"),
        ] {
            let stages = [
                vec![hello(BUILD)],
                vec![hello(BUILD), code()],
                vec![hello(BUILD), code(), check("Safari")],
                vec![hello(BUILD), code(), check("Safari"), keys(b"\t\r")],
                vec![hello(BUILD), code(), check("Safari"), keys(b"\r")],
            ];
            for taken in stages {
                assert_eq!(
                    after(taken).take(ended(result), WIDE),
                    failed(reason),
                    "{result}"
                );
            }
        }
    }

    /// M15: a pairing that took the place of one under way says so where
    /// it was started, beside its code; one that took no other's place
    /// says nothing of it.
    #[test]
    fn a_pairing_that_took_anothers_place_says_so() {
        let mut dialogue = after([hello(BUILD)]);
        assert_eq!(
            dialogue.take(code_of(true), WIDE),
            [say("Pairing code: 7KQ2 M4XP\n\n\
                 Open http://localhost:7280 in the browser to pair, and enter the code there.\n\
                 The code is good for 2 minutes and for one browser. Ctrl+C cancels.\n\
                 This pairing took the place of one that was under way, whose code no longer \
                 works.\n\
                 Waiting for the browser...\n")]
        );
        let opened = dialogue.take(check("Safari"), WIDE);
        assert_eq!(
            frame(&opened),
            &approval("Safari").frame(WIDE),
            "it goes on"
        );
    }

    /// A message that is out of order, or not shaped as this command
    /// expects, ends the command: it pairs nobody and says so. The browser
    /// is reported as paired only after an approval was sent.
    #[test]
    fn a_message_that_is_not_understood_ends_the_command() {
        let told = |message: Value| Input::Told(message);
        let approved = || vec![hello(BUILD), code(), check("Safari"), keys(b"\t\r")];
        let checked = |number: Value, name: Value, address: Value| {
            told(json!({
                "type": "check", "check_number": number, "suggested_name": name, "address": address,
            }))
        };
        let coded = |code: &str| {
            told(
                json!({ "type": "code", "code": code, "expires_ms": 1, "link": null, "replaced": false }),
            )
        };
        let replaced = |replaced: Value| {
            told(json!({
                "type": "code", "code": "7KQ2M4XP", "expires_ms": 1, "link": null,
                "replaced": replaced,
            }))
        };
        let linked = |link: Value| {
            told(json!({
                "type": "code", "code": "7KQ2M4XP", "expires_ms": 1, "link": link,
                "replaced": false,
            }))
        };
        let cases = [
            (vec![], code()),
            (vec![], ended("expired")),
            (vec![], told(json!({ "build": BUILD, "version": "1" }))),
            (vec![], told(json!({ "type": "hello", "build": BUILD }))),
            (vec![], told(json!({ "type": "hello", "version": "1" }))),
            (
                vec![],
                told(json!({ "type": "hello", "build": 7, "version": "1" })),
            ),
            (vec![], told(json!("hello"))),
            (vec![hello(BUILD)], hello(BUILD)),
            (vec![hello(BUILD)], check("Safari")),
            (
                vec![hello(BUILD)],
                told(json!({ "type": "code", "expires_ms": 1, "link": null, "replaced": false })),
            ),
            (
                vec![hello(BUILD)],
                told(
                    json!({ "type": "code", "code": "7KQ2M4XP", "link": null, "replaced": false }),
                ),
            ),
            (
                vec![hello(BUILD)],
                told(json!({
                    "type": "code", "code": "7KQ2M4XP", "expires_ms": "1", "link": null,
                    "replaced": false,
                })),
            ),
            (
                vec![hello(BUILD)],
                told(json!({ "type": "code", "code": "7KQ2M4XP", "expires_ms": 1, "link": null })),
            ),
            (
                vec![hello(BUILD)],
                told(json!({
                    "type": "code", "code": "7KQ2M4XP", "expires_ms": 1, "replaced": false,
                })),
            ),
            (vec![hello(BUILD)], linked(json!(7))),
            (vec![hello(BUILD)], linked(json!(false))),
            (
                vec![hello(BUILD)],
                linked(json!(["https://web.example.com"])),
            ),
            (vec![hello(BUILD)], replaced(json!("true"))),
            (vec![hello(BUILD)], replaced(json!(1))),
            (vec![hello(BUILD)], replaced(Value::Null)),
            (vec![hello(BUILD)], coded("7KQ2M4X")),
            (vec![hello(BUILD)], coded("7KQ2M4XPQ")),
            (vec![hello(BUILD)], coded("7KQ2\u{1b}4XP")),
            (vec![hello(BUILD)], coded("7KQ2M4X\u{e9}")),
            (vec![hello(BUILD), code()], code()),
            (vec![hello(BUILD), code()], paired()),
            (
                vec![hello(BUILD), code()],
                checked(json!("04197"), json!("S"), json!(HERE)),
            ),
            (
                vec![hello(BUILD), code()],
                checked(json!("0419777"), json!("S"), json!(HERE)),
            ),
            (
                vec![hello(BUILD), code()],
                checked(json!("04197a"), json!("S"), json!(HERE)),
            ),
            (
                vec![hello(BUILD), code()],
                checked(json!(41977), json!("S"), json!(HERE)),
            ),
            (
                vec![hello(BUILD), code()],
                checked(json!("041977"), json!(""), json!(HERE)),
            ),
            (
                vec![hello(BUILD), code()],
                told(json!({ "type": "check", "check_number": "041977", "address": HERE })),
            ),
            (
                vec![hello(BUILD), code()],
                told(json!({ "type": "check", "check_number": "041977", "suggested_name": "S" })),
            ),
            (vec![hello(BUILD), code(), check("Safari")], check("Safari")),
            (vec![hello(BUILD), code(), check("Safari")], paired()),
            (
                vec![hello(BUILD), code(), check("Safari"), keys(b"\t")],
                paired(),
            ),
            (approved(), told(json!({ "type": "ended" }))),
            (
                approved(),
                told(json!({ "type": "ended", "result": "paired" })),
            ),
            (
                approved(),
                told(json!({ "type": "ended", "result": "paired", "browser": "9ce2277" })),
            ),
            (
                approved(),
                told(json!({ "type": "ended", "result": "paired", "browser": "9ce2277e0" })),
            ),
            (
                approved(),
                told(json!({ "type": "ended", "result": "paired", "browser": "9ce2277g" })),
            ),
            (approved(), told(json!({ "type": "unpaired" }))),
            (approved(), told(json!(null))),
        ];
        for (taken, input) in cases {
            let shown = format!("{input:?}");
            assert_eq!(
                after(taken).take(input, WIDE),
                failed(NOT_UNDERSTOOD),
                "{shown}"
            );
        }
        assert_eq!(after(approved()).take(Input::Lost, WIDE), failed(WENT_AWAY));
    }

    /// Text that came from a browser is cleaned before the dialog shows it,
    /// and shown in quotes.
    #[test]
    fn text_from_a_browser_is_cleaned_before_it_is_shown() {
        let mut dialogue = after([hello(BUILD), code()]);
        let hostile = json!({
            "type": "check",
            "check_number": "041977",
            "suggested_name": "\u{1b}[2JEvil\"\r\nApprove",
            "address": "http://localhost:7280\r\n\u{1b}[1A",
        });
        let opened = dialogue.take(Input::Told(hostile), WIDE);
        let lines = shown(frame(&opened));
        assert_eq!(lines[2], "  Address it used: \"http://localhost:7280[1A\"");
        assert_eq!(lines[7], "  Name: \"[2JEvil\\\"Approve\"");
        assert_eq!(
            dialogue.take(keys(b"\t\r"), WIDE),
            approve("[2JEvil\"Approve")
        );
    }

    /// Groups of half the length each, and nothing for text of another
    /// length or with a character that is not allowed.
    #[test]
    fn a_code_is_grouped_only_when_it_is_whole() {
        let digit: fn(&char) -> bool = char::is_ascii_digit;
        assert_eq!(grouped("041977", 6, digit).as_deref(), Some("041 977"));
        assert_eq!(grouped("12345678", 8, digit).as_deref(), Some("1234 5678"));
        for other in [
            "",
            "04197",
            "0419777",
            "04197x",
            "\u{ff10}\u{ff14}\u{ff11}\u{ff19}\u{ff17}\u{ff17}",
            "\u{e9}4197",
            "0\u{e9}197",
        ] {
            assert_eq!(grouped(other, 6, digit), None, "{other}");
        }
    }
}
