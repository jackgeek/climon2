//! Signing this machine in to its tailnet, through the host's prompts and
//! in no other way. The plugin runs `tailscale login`, shows the address
//! that prints, and never sees the login itself: Tailscale keeps it.
//!
//! What `tailscale login` prints is untrusted in form. Only a line that is
//! Tailscale's own sign-in address, whole, is ever shown, and every other
//! word the user reads is this file's.
use crate::{program::TAILSCALE, status::Standing};
use climon2_plugin_base::{Address, Event, Host, Prompt, Reply, Run, RunEnd, Show, Stopping};
use std::{env::consts::OS, path::Path, time::Duration};

/// How long after a sign-in that did not work, or that the user backed out
/// of, the next one may begin.
const AGAIN: Duration = Duration::from_secs(60);

/// How many statuses in a row that do not come end a sign-in. One that is
/// late, as on a busy machine, says nothing of the sign-in the user is in the
/// middle of.
const MISSED: u32 = 3;

/// The host of every address Tailscale signs a machine in at.
const SIGN_IN_HOST: &str = "login.tailscale.com";

/// The most characters after `/a/` in such an address.
const LONGEST_TICKET: usize = 64;

/// What the user is told while this machine is not in its tailnet.
#[derive(Clone, Debug, Eq, PartialEq)]
enum Notice {
    /// Where to sign in.
    Address(Address),
    /// Tailscale refused this user the sign-in.
    Denied,
    /// No address can be shown, so the user signs in with Tailscale itself.
    ByHand,
    /// Signed in, and an administrator of the tailnet has yet to say yes.
    Unapproved,
}

impl Notice {
    fn text(&self) -> &'static str {
        match self {
            Self::Address(_) => {
                "Sign in to Tailscale at this address to connect this machine to your tailnet."
            }
            Self::Denied => "Tailscale does not let this user sign in. Run: sudo tailscale login",
            Self::ByHand => {
                "Tailscale gave no sign-in address that can be shown here. \
                 Sign in with: tailscale login"
            }
            Self::Unapproved => {
                "Tailscale is waiting for an administrator of your tailnet to approve this machine."
            }
        }
    }

    fn show(&self) -> Show {
        let address = match self {
            Self::Address(address) => Some(address.clone()),
            _ => None,
        };
        Show {
            text: self.text().to_owned(),
            address,
            code: None,
        }
    }

    /// Why a run of `tailscale login` on `system` came to nothing. Only
    /// Unix has `sudo`.
    fn failed(denied: bool, system: &str) -> Self {
        if denied && system != "windows" {
            Self::Denied
        } else {
            Self::ByHand
        }
    }
}

/// The sign-in, from the plugin's start to its end.
#[derive(Default)]
pub struct SignIn {
    /// The run of `tailscale login`, while there is one.
    login: Option<Run>,
    /// Whether that run said that this user may not sign in.
    denied: bool,
    /// When the next run may begin, after one that did not work.
    again: Option<Duration>,
    /// How many statuses did not come since the last one that did.
    missed: u32,
    /// What the user was last told, by a prompt that is open or that they
    /// have read.
    told: Option<Notice>,
    open: Option<Prompt>,
    /// Whether the host has nowhere to show a prompt.
    mute: bool,
}

impl SignIn {
    /// Takes how Tailscale stands at `now`, with the program that said so
    /// if one did.
    pub fn saw(
        &mut self,
        now: Duration,
        standing: &Standing,
        program: Option<&Path>,
        host: &mut Host,
    ) {
        self.missed = 0;
        match standing {
            Standing::SignedOut => self.signed_out(now, program, host),
            Standing::Unapproved => {
                self.end_login(host);
                self.again = None;
                self.tell(Notice::Unapproved, host);
            }
            _ => self.over(host),
        }
    }

    /// Takes that Tailscale gave no status. The sign-in goes on until it has
    /// given none [`MISSED`] times in a row.
    pub fn unanswered(&mut self, host: &mut Host) {
        self.missed += 1;
        if self.missed == MISSED {
            self.over(host);
        }
    }

    fn signed_out(&mut self, now: Duration, program: Option<&Path>, host: &mut Host) {
        if self.told == Some(Notice::Unapproved) {
            self.forget(host);
        }
        let due = self.again.is_none_or(|due| due <= now);
        if self.login.is_none() && due && !self.mute {
            self.login = program.map(|program| {
                let mut command = TAILSCALE.command(program);
                // Nothing more: no flag widens what the sign-in gives.
                command.arg("login");
                host.run(command, Stopping::Interrupt)
            });
            self.denied = false;
            self.again = None;
        }
    }

    /// Takes what `event` says of the run of `tailscale login` or of the
    /// open prompt.
    pub fn turn(&mut self, now: Duration, event: &Event, host: &mut Host) {
        match event {
            Event::Answered { prompt, reply } => self.answered(now, *prompt, reply, host),
            event => self.ran(now, event, host),
        }
    }

    fn ran(&mut self, now: Duration, event: &Event, host: &mut Host) {
        match event {
            Event::Printed { run, line, .. } if Some(*run) == self.login => {
                self.printed(now, line, host);
            }
            Event::Ended { run, end } if Some(*run) == self.login => {
                self.login = None;
                self.again = Some(now + AGAIN);
                if *end != RunEnd::Exited(Some(0)) {
                    self.tell(Notice::failed(self.denied, OS), host);
                }
            }
            _ => {}
        }
    }

    /// Why the user is not asked to sign in, for the state.
    pub fn message(&self) -> Option<String> {
        let notice = self.told.as_ref()?;
        let waits = !matches!(notice, Notice::Address(_));
        waits.then(|| notice.text().to_owned())
    }

    /// The sign-in is not needed, or cannot go on: nothing of it is left.
    pub fn over(&mut self, host: &mut Host) {
        self.end_login(host);
        self.forget(host);
        self.again = None;
    }

    fn forget(&mut self, host: &mut Host) {
        if let Some(prompt) = self.open.take() {
            host.withdraw(prompt);
        }
        self.told = None;
    }

    fn end_login(&mut self, host: &mut Host) {
        if let Some(run) = self.login.take() {
            host.end(run);
        }
    }

    /// Ends the run, which the next begins [`AGAIN`] after `now`.
    fn give_up(&mut self, now: Duration, host: &mut Host) {
        self.end_login(host);
        self.again = Some(now + AGAIN);
    }

    fn printed(&mut self, now: Duration, line: &str, host: &mut Host) {
        let line = line.trim();
        if line.contains("Access denied") {
            self.denied = true;
        }
        if let Some(address) = sign_in_address(line) {
            self.tell(Notice::Address(address), host);
        } else if names_a_place(line) {
            // An address, and not one this plugin shows.
            self.give_up(now, host);
            self.tell(Notice::ByHand, host);
        }
    }

    fn answered(&mut self, now: Duration, prompt: Prompt, reply: &Reply, host: &mut Host) {
        // The host has nowhere to show any prompt, whoever asked.
        self.mute |= *reply == Reply::Unsupported;
        if self.open != Some(prompt) {
            return;
        }
        self.open = None;
        match reply {
            Reply::Unsupported => self.end_login(host),
            Reply::Cancelled | Reply::Refused => self.abandoned(now, host),
            Reply::Dismissed | Reply::Typed(_) => {}
        }
    }

    /// The user does not want what the prompt asked, or never saw it. A
    /// sign-in ends with its address; a notice asked nothing.
    fn abandoned(&mut self, now: Duration, host: &mut Host) {
        if let Some(Notice::Address(_)) = self.told {
            self.told = None;
            self.give_up(now, host);
        }
    }

    /// Tells the user `notice`, once: what they have read is not shown
    /// again.
    fn tell(&mut self, notice: Notice, host: &mut Host) {
        if self.told.as_ref() == Some(&notice) {
            return;
        }
        if !self.mute {
            // It takes the place of the prompt that is open.
            self.open = Some(host.show(&notice.show()));
        }
        self.told = Some(notice);
    }
}

/// `line` as the address Tailscale signs a machine in at, when the whole
/// of it is one: `https://login.tailscale.com/a/` and a ticket of letters
/// and digits.
fn sign_in_address(line: &str) -> Option<Address> {
    let address = Address::parse(line)?;
    let ticket = address.after_host().strip_prefix("/a/")?;
    let fits = (1..=LONGEST_TICKET).contains(&ticket.len())
        && ticket.bytes().all(|byte| byte.is_ascii_alphanumeric());
    (address.host() == SIGN_IN_HOST && fits).then_some(address)
}

/// Whether `line` is one word that names a place of any kind.
fn names_a_place(line: &str) -> bool {
    line.contains("://") && !line.contains(char::is_whitespace)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Another part of the plugin may prompt too: what becomes of its
    /// prompt is nothing to the sign-in, but for a host that has nowhere to
    /// show any.
    #[test]
    fn an_answer_to_another_prompt_is_not_the_sign_ins() {
        let mut host = Host::default();
        let other = host.show(&Notice::ByHand.show());
        let mut sign_in = SignIn::default();
        let now = Duration::from_secs(1);
        sign_in.saw(now, &Standing::Unapproved, None, &mut host);
        let own = sign_in.open.expect("a prompt of its own");
        assert_ne!(own, other);
        for (prompt, reply, left) in [
            (other, Reply::Dismissed, (Some(own), false)),
            (other, Reply::Unsupported, (Some(own), true)),
            (own, Reply::Dismissed, (None, true)),
        ] {
            let answered = Event::Answered { prompt, reply };
            sign_in.turn(now, &answered, &mut host);
            assert_eq!((sign_in.open, sign_in.mute), left);
        }
    }

    /// `sudo` is named where there is one, and only for a refusal.
    #[test]
    fn a_refusal_names_sudo_on_unix_alone() {
        for system in ["linux", "macos"] {
            assert_eq!(Notice::failed(true, system), Notice::Denied);
            assert_eq!(Notice::failed(false, system), Notice::ByHand);
        }
        assert_eq!(Notice::failed(true, "windows"), Notice::ByHand);
        assert_eq!(Notice::failed(false, "windows"), Notice::ByHand);
        assert!(Notice::Denied.text().contains("sudo tailscale login"));
        assert!(!Notice::ByHand.text().contains("sudo"));
    }
}
