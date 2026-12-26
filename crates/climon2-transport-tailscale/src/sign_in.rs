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
            Event::Answered { prompt, reply } if Some(*prompt) == self.open => {
                self.open = None;
                self.answered(now, reply, host);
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
    fn over(&mut self, host: &mut Host) {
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

    fn answered(&mut self, now: Duration, reply: &Reply, host: &mut Host) {
        match reply {
            Reply::Unsupported => {
                self.mute = true;
                self.end_login(host);
            }
            Reply::Cancelled | Reply::Refused => {
                if let Some(Notice::Address(_)) = self.told {
                    // The user does not want this sign-in, or never saw it.
                    self.told = None;
                    self.give_up(now, host);
                }
            }
            Reply::Dismissed | Reply::Typed(_) => {}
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
