//! The toasts about no session this interface raises (#859; toasts.md,
//! "Toasts not about a session"): the first-run toast naming the command
//! palette's key, `Drawers hidden` at start-up, a problem with a saved
//! file, `Bell on` and `Bell off`, `Chrome on` and `Chrome off` while the
//! drawers are hidden, and, while they are, each notice the status
//! drawer's error slot would have shown (CHR-05), and the link toasts
//! (LNK-08), and the start's tip (#2082). Each goes through the
//! library's queue, which merges identical ones.
use super::*;
use library::toast::Kind;
use preferences::{Choice, Number, Switch};

/// A start's one hint about the monitor itself.
#[derive(Clone, Copy, Debug)]
pub(super) enum Hint {
    FirstRun,
    Tip(tips::Tip),
}

impl Hint {
    /// What is saved once it has shown, its tips having `shown` before.
    fn shown(self, shown: tips::Showings) -> Choice {
        match self {
            Self::FirstRun => Choice::Switch(Switch::FirstRunHintShown, true),
            Self::Tip(tip) => {
                let showings = shown[tip as usize].saturating_add(1);
                Choice::Number(Number::Tip(tip), showings)
            }
        }
    }
}

impl Interface {
    /// Raises a toast of `kind` saying `text`, about no session.
    /// A copy the copy command pulled goes to the host as one clipboard
    /// write, and the notice says it was sent: the monitor cannot tell
    /// whether the host honours the write (#476 item 9, ADR 0023). Each
    /// run of the user's copy command queues one write, of a copy no larger
    /// than the clipboard limit allows (ADR 0023), and no session or relay
    /// starts a run. The
    /// write is never dropped for a host that has yet to take its output:
    /// the user asked for it (#1905).
    pub(super) fn copied(&mut self, text: &[u8]) {
        let write = crate::clipboard::write(text);
        self.output.queue(&write);
        let sent = crate::clipboard::sent(write.len());
        let now = library::Clock::now(&library::System);
        self.monitor.notify(now, sent);
    }

    pub(super) fn notice(&mut self, kind: Kind, text: String) {
        let notice = library::Toasting::Notice(kind, text);
        self.ask(library::Action::Look(library::Look::Toast(notice)));
    }

    /// Keys typed into `id`, or text pasted, may not have arrived: a toast
    /// says so (#2114; toasts.md, "Keys that may not have arrived").
    pub(super) fn unconfirmed(&mut self, id: library::SessionAt) {
        let doubt = library::Toasting::Unconfirmed(id);
        self.ask(library::Action::Look(library::Look::Toast(doubt)));
    }

    /// Makes `choice` and saves it; a failed save is a notice (saved-files.md,
    /// "Writing"), and the choice holds for the rest of the run.
    pub(super) fn choose(&mut self, choice: Choice) {
        self.device.preferences.choose(choice);
        if let Some(problem) = self.device.preferences.problem() {
            let problem = problem.to_owned();
            self.notice(Kind::Notice, problem);
        }
    }

    /// The toasts a start raises: the first-run toast while key `hints`
    /// are on and it has not shown before (KEY-10), `Drawers hidden` when
    /// the drawers start hidden with key hints on, and the first problem of
    /// each saved file, the key bindings' `bindings` problem included.
    pub(super) fn started(&mut self, hints: bool, bindings: Option<String>) {
        if hints {
            self.hints();
        }
        let problem = self.device.preferences.problem().map(str::to_owned);
        for problem in problem.into_iter().chain(bindings) {
            self.notice(Kind::Notice, problem);
        }
    }

    /// The first-run toast until it has shown, and the drawers-hidden
    /// notice while they are hidden.
    fn hints(&mut self) {
        let choices = self.device.preferences.choices();
        let palette = self.first_key(Command::Consumer(ConsumerCommand::Palette));
        if let Some(key) = palette.filter(|_| !choices.first_run_hint_shown) {
            self.notice(Kind::Hint, format!("Press {key} for commands"));
            self.hint = Some(Hint::FirstRun);
        }
        let hide = Command::Consumer(ConsumerCommand::HideDrawers);
        let keys = self.keymap.spelled(hide, self.mode).join(", ");
        if choices.drawers_hidden && !keys.is_empty() {
            self.notice(Kind::Notice, format!("Drawers hidden: {keys} shows them"));
        }
    }

    /// The start's tip, if tips are on, with what it depends on (toasts.md,
    /// "Tips"; #2082): none in a start with the first-run toast, or that
    /// could not read the counts. Tips about a key are for key `hints` on.
    pub(super) fn share(&mut self, hints: bool, tips: Option<tips::Start>) {
        let due = self.hint.is_none() && !self.device.preferences.unread();
        let Some(start) = tips.filter(|_| due) else {
            return;
        };
        let key = |command| self.first_key(command).filter(|_| hints);
        let shown = self.device.preferences.choices().tips;
        if let Some((tip, text)) = tips::choose(start, shown, key) {
            self.hint = Some(Hint::Tip(tip));
            self.device.screen.tip(text.clone());
            self.monitor.tip(text, tips::HOLD);
        }
    }

    /// The first key of `command`, spelled for the key mode.
    fn first_key(&self, command: Command) -> Option<String> {
        self.keymap.spelled(command, self.mode).into_iter().next()
    }

    /// A frame draws the full title of the toast that began at `titling`,
    /// if any: when that is the start's hint, [`Self::hinted`] knows it by
    /// this once the frame has been written.
    pub(super) fn hinting(&mut self, titling: Option<Instant>) {
        let shown = self.monitor.toasts().shown();
        if shown.is_some_and(|toast| toast.kind == Kind::Hint) {
            self.hint_drawn = titling.or(self.hint_drawn);
        }
    }

    /// The title of the toast that began at `toast` has been written. When
    /// it is the start's hint, it has shown, whatever toast has taken its
    /// place since (#2568):
    /// `first_run_hint_shown` is saved, so the first-run toast never shows
    /// again (KEY-10), or the tip counts one more showing (TST-10), once a
    /// start. In a run that saves nothing, as its preferences file could not
    /// be read, that is not said again for a choice the user did not make
    /// (#1259).
    pub(super) fn hinted(&mut self, toast: Instant) {
        let drawn = self.hint_drawn == Some(toast);
        let Some(hint) = self.hint.take_if(|_| drawn) else {
            return;
        };
        let choice = hint.shown(self.device.preferences.choices().tips);
        if self.device.preferences.unread() {
            self.device.preferences.hold(choice);
        } else {
            self.choose(choice);
        }
    }

    /// "Toggle bell": turns the bell on or off, saves it, and says so
    /// (TST-07).
    pub(super) fn toggle_bell(&mut self) {
        let bell = !self.device.preferences.choices().bell;
        self.choose(Choice::Switch(Switch::Bell, bell));
        let said = ["Bell off", "Bell on"][usize::from(bell)];
        self.notice(Kind::Notice, said.to_owned());
    }

    /// "Toggle chrome" while the drawers are hidden says what it chose
    /// (chrome.md, "Hiding every drawer").
    pub(super) fn chrome_toggled(&mut self) {
        let chrome = self.device.chrome();
        if chrome.hidden {
            let said = ["Chrome off", "Chrome on"][usize::from(chrome.on)];
            self.notice(Kind::Notice, said.to_owned());
        }
    }

    /// A notice for each relay whose link went down, or that marked this
    /// home as no longer remembered, and for the store notice when it
    /// starts (toasts.md, "Link toasts").
    pub(super) fn link_toasts(&mut self) {
        let relays = self.monitor.relays();
        let notice = self.monitor.store_notice();
        let toasts = self.watch.heard(&relays, notice.as_deref());
        toasts
            .into_iter()
            .for_each(|toast| self.ask(library::Action::Look(library::Look::Toast(toast))));
    }

    /// While the drawers are hidden, a notice the error slot would show,
    /// `slot`, is a toast instead, once each time it appears (CHR-05).
    pub(super) fn slot_notice(&mut self, slot: Option<String>) {
        let hidden = self.device.chrome().hidden;
        let slot = slot.filter(|_| hidden);
        if slot != self.said {
            self.said.clone_from(&slot);
            if let Some(text) = slot {
                self.notice(Kind::Notice, text);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{Runtime, Stopping, started_tipping, started_with};
    use super::{Choice, Kind, Switch, tips};
    use climon2_core::protocol::TerminalSize;
    use climon2_monitor::command::{Command, ConsumerCommand};

    /// The toasts shown and waiting, each kind and text.
    fn toasts(interface: &super::Interface) -> Vec<(Kind, String)> {
        let toasts = interface.monitor.toasts();
        let all = toasts.shown().into_iter().chain(toasts.waiting());
        all.map(|toast| (toast.kind, toast.label.clone())).collect()
    }

    /// A home whose preferences file says `saved`, if anything.
    fn home(saved: Option<&str>) -> (tempfile::TempDir, std::path::PathBuf) {
        let directory = tempfile::tempdir().unwrap();
        let home = std::fs::canonicalize(directory.path()).unwrap();
        if let Some(saved) = saved {
            std::fs::write(home.join("monitor-preferences.toml"), saved).unwrap();
        }
        (directory, home)
    }

    /// The saved choices in `home`.
    fn saved(home: &std::path::Path) -> crate::preferences::Choices {
        let layout = climon2_core::layout::HomeLayout::at(home).unwrap();
        let patience = &mut climon2_platform::patience::Patience::default();
        crate::preferences::Preferences::read(&layout, patience).choices()
    }

    /// With every toast step immediate, a frame drawn and written to the
    /// host shows the toast's whole title at once.
    const INSTANT: &[u8] = b"[tui.animation_ms]\ntoast_border = 0\ntoast_fade = 0\n";

    /// Draws a frame, and the host takes it whole.
    fn written(interface: &mut super::Interface) {
        interface.output = crate::host::Output::default();
        interface.show().unwrap();
        interface.hand_on().unwrap();
        interface.output = crate::host::Output::default();
        interface.hand_on().unwrap();
    }

    /// KEY-10 (Monitor supplement): a fresh home with key hints on raises
    /// one first-run toast naming the palette's key for the key mode, the
    /// prefix as its digit; once its title has been written the preference
    /// is saved and a restart raises none. With key hints off, or the
    /// preference saved, there is none.
    #[test]
    fn key_10_the_first_run_toast_shows_once_while_hints_are_on() {
        let (_directory, home) = home(None);
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, INSTANT), runtime);
        let interface = &mut stopping.0;
        let hint = (Kind::Hint, "Press Ctrl+P for commands".to_owned());
        assert_eq!(toasts(interface), [hint]);
        assert!(!saved(&home).first_run_hint_shown);
        written(interface);
        assert!(saved(&home).first_run_hint_shown);
        drop(stopping);
        let runtime = Runtime::prepared(&home);
        let again = Stopping(started_with(&home, INSTANT), runtime);
        assert_eq!(toasts(&again.0), []);
        drop(again);
        let prefixed = "version = 1\nkey_mode = \"prefixed\"\n";
        let (_directory, home) = home_with(prefixed);
        let runtime = Runtime::prepared(&home);
        let stopping = Stopping(started_with(&home, b""), runtime);
        let hint = (
            Kind::Hint,
            "Press Ctrl+5 then Ctrl+P for commands".to_owned(),
        );
        assert_eq!(toasts(&stopping.0), [hint]);
        drop(stopping);
        let (_directory, home) = home_with("version = 1\n");
        let runtime = Runtime::prepared(&home);
        let off = b"[tui]\nshow_key_hints = false\n";
        let stopping = Stopping(started_with(&home, off), runtime);
        assert_eq!(toasts(&stopping.0), []);
    }

    /// TST-04 (Monitor supplement): a toast showing when the host narrows
    /// too far to hold it is erased and put back in the queue, to show
    /// again in full later.
    #[test]
    fn tst_04_a_toast_the_host_has_no_room_for_goes_back_to_the_queue() {
        let (_directory, home) = home(None);
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, INSTANT), runtime);
        let interface = &mut stopping.0;
        let hint = (Kind::Hint, "Press Ctrl+P for commands".to_owned());
        let shown = |interface: &super::Interface| {
            let toasts = interface.monitor.toasts();
            toasts.shown().map(|toast| toast.label.clone())
        };
        written(interface);
        assert_eq!(shown(interface), Some(hint.1.clone()));
        let narrow = climon2_core::protocol::TerminalSize { cols: 8, rows: 12 };
        interface.device.screen.resize(narrow);
        written(interface);
        assert_eq!(shown(interface), None);
        assert_eq!(toasts(interface), [hint]);
    }

    fn home_with(saved: &str) -> (tempfile::TempDir, std::path::PathBuf) {
        home(Some(saved))
    }

    /// SET-08 (Monitor supplement, #975): a saved key bindings file with
    /// more than one problem raises one notice toast at start-up, naming the
    /// first; one that only holds what this release does not know raises
    /// none.
    #[test]
    fn set08_the_saved_key_bindings_files_problem_is_one_toast() {
        let toasts_with = |bindings: &str| {
            let (_directory, home) = home_with("version = 1\nfirst_run_hint_shown = true\n");
            std::fs::write(home.join("keybindings.toml"), bindings).unwrap();
            let runtime = Runtime::prepared(&home);
            let stopping = Stopping(started_with(&home, b""), runtime);
            toasts(&stopping.0)
        };
        let unknown = "version = 9\nlater = 1\n[bindings]\n\"some.later\" = [\"F13\"]\n";
        assert_eq!(toasts_with(unknown), []);
        let problem =
            "Saved key bindings: exit: invalid key string \"F13\"; using defaults for exit";
        assert_eq!(
            toasts_with(&format!("{unknown}exit = \"F13\"\npalette = 3\n")),
            [(Kind::Notice, problem.to_owned())]
        );
    }

    /// SET-06, SET-08 (Monitor supplement, #1259): a start that can read
    /// neither saved file says so once for each, beside the first-run toast
    /// of the defaults it uses. That toast having shown is not saved, with
    /// nothing more to say; a choice the user makes is one notice.
    #[test]
    fn set06_a_run_that_cannot_read_its_files_says_so_and_saves_nothing() {
        let (_directory, home) = home(None);
        let files = ["monitor-preferences.toml", "keybindings.toml"].map(|name| home.join(name));
        for file in &files {
            std::fs::create_dir(file).unwrap();
        }
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, INSTANT), runtime);
        let interface = &mut stopping.0;
        let starts = [
            "Press Ctrl+P for commands",
            "Monitor preferences: cannot read monitor-preferences.toml: ",
            "Saved key bindings: cannot read keybindings.toml: ",
        ];
        let said = |interface: &super::Interface| -> Vec<String> {
            toasts(interface)
                .into_iter()
                .map(|(_, text)| text)
                .collect()
        };
        let matches = |said: &[String]| {
            said.len() == starts.len() && said.iter().zip(starts).all(|(a, b)| a.starts_with(b))
        };
        assert!(matches(&said(interface)), "{:?}", said(interface));
        drop(stopping);

        // With one file unreadable the queue has room, so a notice of the
        // first-run toast's save would show.
        std::fs::remove_dir(&files[1]).unwrap();
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, INSTANT), runtime);
        let interface = &mut stopping.0;
        let before = said(interface);
        assert_eq!(before.len(), 2, "{before:?}");
        written(interface);
        let choices = interface.device.preferences.choices();
        assert!(choices.first_run_hint_shown);
        assert_eq!(said(interface), before);
        drop(stopping);

        // With key hints off there is room in the queue for what a choice
        // says.
        let runtime = Runtime::prepared(&home);
        let off = b"[tui]\nshow_key_hints = false\n";
        let mut stopping = Stopping(started_with(&home, off), runtime);
        let interface = &mut stopping.0;
        interface.choose(Choice::Switch(Switch::Bell, false));
        let why = "Could not save preferences: monitor-preferences.toml could not be read when the monitor started";
        assert_eq!(said(interface).last().map(String::as_str), Some(why));
        assert!(!interface.device.preferences.choices().bell);
        assert!(files[0].is_dir() && !files[1].exists());
    }

    /// TST-07 (Monitor supplement): "Toggle bell" turns the bell off and
    /// on, saves it and says `Bell off` and `Bell on`; with it off a toast's
    /// bell is not rung.
    #[test]
    fn tst_07_toggle_bell_saves_the_choice_and_says_it() {
        let (_directory, home) = home_with("version = 1\nfirst_run_hint_shown = true\n");
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, b""), runtime);
        let interface = &mut stopping.0;
        let bell = Command::Consumer(ConsumerCommand::Bell);
        interface.command(bell);
        assert!(!saved(&home).bell);
        interface.output = crate::host::Output::default();
        interface.delivered(climon2_monitor::Event::Bell);
        assert!(!interface.output.pending().contains(&0x07));
        interface.command(bell);
        assert!(saved(&home).bell);
        interface.delivered(climon2_monitor::Event::Bell);
        assert!(interface.output.pending().ends_with(b"\x07"));
        let said = |text: &str| (Kind::Notice, text.to_owned());
        assert_eq!(toasts(interface), [said("Bell off"), said("Bell on")]);
    }

    /// CHR-04, CHR-05 (Monitor supplement): a monitor starting with its
    /// drawers hidden and key hints on says how to show them; while hidden
    /// each notice the error slot would show is a toast, once each time it
    /// appears, and Toggle chrome says what it chose; shown, none is.
    #[test]
    fn chr_05_while_hidden_notices_are_toasts() {
        let hidden = "version = 1\nfirst_run_hint_shown = true\ndrawers_hidden = true\n";
        let (_directory, home) = home_with(hidden);
        let runtime = Runtime::prepared(&home);
        let mut stopping = Stopping(started_with(&home, b""), runtime);
        let interface = &mut stopping.0;
        let said = |text: &str| (Kind::Notice, text.to_owned());
        assert_eq!(
            toasts(interface),
            [said("Drawers hidden: Ctrl+O shows them")]
        );
        let jump = "No sessions need attention";
        interface.slot_notice(Some(jump.to_owned()));
        interface.slot_notice(Some(jump.to_owned()));
        interface.command(Command::Consumer(ConsumerCommand::Chrome));
        let expected = [
            said("Drawers hidden: Ctrl+O shows them"),
            said(jump),
            said("Chrome off"),
        ];
        assert_eq!(toasts(interface), expected);
        interface.slot_notice(None);
        interface.slot_notice(Some("x".to_owned()));
        interface.choose(Choice::Switch(Switch::DrawersHidden, false));
        interface.slot_notice(Some("y".to_owned()));
        interface.command(Command::Consumer(ConsumerCommand::Chrome));
        let mut expected = expected.to_vec();
        expected.truncate(2);
        assert_eq!(toasts(interface)[..2], expected);
    }

    /// An interface on `home` with `config`, on a host 120 columns wide,
    /// whose random number chooses the first tip that applies.
    fn tipping(home: &std::path::Path, config: &[u8]) -> Stopping {
        let runtime = Runtime::prepared(home);
        let size = TerminalSize {
            cols: 120,
            rows: 30,
        };
        let tips = tips::Start {
            vscode: false,
            random: 0,
        };
        Stopping(started_tipping(home, config, size, Some(tips)), runtime)
    }

    const JUMP: &str = "Press Ctrl+F to jump to a session that needs attention";
    const SNAPSHOT: &str =
        "Toggle snapshot mode, in the command palette, freezes the screen to copy text from it";

    fn hint(text: &str) -> [(Kind, String); 1] {
        [(Kind::Hint, text.to_owned())]
    }

    /// TST-09 and TST-10 (Monitor supplement, #2082): a start after the
    /// first-run toast shares one tip, held for 8 seconds, naming its
    /// command's key for the key mode; it is counted once its text has been
    /// written, once a start, and after its second showing another comes.
    #[test]
    fn tst_09_a_start_shares_a_tip_and_counts_it_once_written() {
        let (_directory, home) = home_with("version = 1\nfirst_run_hint_shown = true\n");
        for count in 1..=2 {
            let mut stopping = tipping(&home, INSTANT);
            let interface = &mut stopping.0;
            assert_eq!(toasts(interface), hint(JUMP));
            assert_eq!(saved(&home).tips[0], count - 1);
            written(interface);
            assert_eq!(saved(&home).tips, [count, 0, 0, 0, 0]);
            written(interface);
            assert_eq!(saved(&home).tips[0], count);
            let now = interface.clock.now();
            let showing = interface.monitor.toasts().showing(now).unwrap();
            assert_eq!(showing.timings.hold.as_secs(), 8);
        }
        assert_eq!(
            toasts(&tipping(&home, INSTANT).0),
            hint("Press Ctrl+E to name and colour a session")
        );
        let prefixed = "version = 1\nkey_mode = \"prefixed\"\nfirst_run_hint_shown = true\n";
        let (_directory, home) = home_with(prefixed);
        let said = "Press Ctrl+5 then Ctrl+F to jump to a session that needs attention";
        assert_eq!(toasts(&tipping(&home, INSTANT).0), hint(said));
    }

    /// TST-09 (Monitor supplement, #2082): the start of the first-run toast
    /// shares no tip, and counts none. With key hints off there is no
    /// first-run toast, and only a tip that names no key; showing it does
    /// not save that the first-run toast has shown.
    #[test]
    fn tst_09_no_tip_with_the_first_run_toast_and_none_about_a_key_without_hints() {
        let (_directory, home) = home(None);
        let mut stopping = tipping(&home, INSTANT);
        assert_eq!(toasts(&stopping.0), hint("Press Ctrl+P for commands"));
        written(&mut stopping.0);
        let choices = saved(&home);
        assert!(choices.first_run_hint_shown);
        assert_eq!(choices.tips, [0; 5]);
        drop(stopping);

        let (_directory, home) = home_with("version = 1\n");
        let off = [b"tui.show_key_hints = false\n", INSTANT].concat();
        let mut stopping = tipping(&home, &off);
        assert_eq!(toasts(&stopping.0), hint(SNAPSHOT));
        written(&mut stopping.0);
        let choices = saved(&home);
        assert!(!choices.first_run_hint_shown);
        assert_eq!(choices.tips, [0, 0, 1, 0, 0]);
    }

    /// TST-10 (Monitor supplement, #2082): a start that could not read the
    /// preferences file shares no tip, as it cannot tell which have shown.
    #[test]
    fn tst_10_a_run_that_cannot_read_the_counts_shares_no_tip() {
        let (_directory, home) = home(None);
        std::fs::create_dir(home.join("monitor-preferences.toml")).unwrap();
        let off = [b"tui.show_key_hints = false\n", INSTANT].concat();
        let stopping = tipping(&home, &off);
        let kinds = toasts(&stopping.0).into_iter().map(|(kind, _)| kind);
        assert_eq!(kinds.collect::<Vec<_>>(), [Kind::Notice]);
        let toasts = stopping.0.monitor.toasts();
        assert!(
            toasts
                .shown()
                .is_some_and(|toast| toast.kind == Kind::Notice)
        );
        assert!(stopping.0.hint.is_none());
    }

    /// TST-09 (Monitor supplement, #2082): a notice takes a tip off the
    /// screen. Before the tip's text was written it does not count.
    #[test]
    fn tst_10_a_tip_another_toast_replaces_before_it_was_written_is_not_counted() {
        let (_directory, home) = home_with("version = 1\nfirst_run_hint_shown = true\n");
        let mut stopping = tipping(&home, INSTANT);
        let interface = &mut stopping.0;
        interface.notice(Kind::Notice, "Bell off".to_owned());
        written(interface);
        let bell = [(Kind::Notice, "Bell off".to_owned())];
        assert_eq!(toasts(interface), bell);
        assert_eq!(saved(&home).tips, [0; 5]);
    }

    /// TST-10 (Monitor supplement, #2568): a notice takes a tip off the
    /// screen after the host took the frame with the tip's text, and before
    /// the monitor heard that it had. The tip has shown, so it counts, once.
    #[test]
    fn tst_10_a_tip_another_toast_replaces_as_it_is_written_is_counted() {
        let (_directory, home) = home_with("version = 1\nfirst_run_hint_shown = true\n");
        let mut stopping = tipping(&home, INSTANT);
        let interface = &mut stopping.0;
        interface.output = crate::host::Output::default();
        interface.show().unwrap();
        interface.hand_on().unwrap();
        assert_eq!(toasts(interface), hint(JUMP));
        assert_eq!(saved(&home).tips, [0; 5], "the host has yet to take it");
        interface.notice(Kind::Notice, "Bell off".to_owned());
        interface.show().unwrap();
        let bell = [(Kind::Notice, "Bell off".to_owned())];
        assert_eq!(toasts(interface), bell);
        interface.output = crate::host::Output::default();
        interface.hand_on().unwrap();
        assert_eq!(saved(&home).tips, [1, 0, 0, 0, 0]);
        written(interface);
        assert_eq!(saved(&home).tips, [1, 0, 0, 0, 0]);
    }
}
