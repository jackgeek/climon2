//! Signing the user in to dev tunnels, through the host's prompts and in
//! no other way. The plugin runs `devtunnel user login -d`, shows the
//! address and the code that prints, and never sees the login itself:
//! `devtunnel` keeps it in its own store.
//!
//! The code goes to the user in the prompt and nowhere else: no state, no
//! line of standard error and no file holds it.
use crate::{
    offer::{self, Offer},
    program::DEVTUNNEL,
    settings::Account,
    user::Standing,
    watch::Seen,
};
use climon2_plugin_base::{Event, Host, Prompt, Reply, Run, RunEnd, Show, Stopping};
use std::path::Path;

/// What the user is told while nobody is signed in.
#[derive(Clone, Eq, PartialEq)]
enum Notice {
    /// Where to sign in, and the code to type there.
    Code(Offer),
    /// `devtunnel` printed nothing that can be shown.
    Unshown,
    /// The sign-in ended with nobody signed in: its code is of no use any
    /// more.
    Spent,
    /// The user backed out, or the host has nowhere to prompt. It is never
    /// shown: the state carries it.
    Declined,
}

impl Account {
    fn name(self) -> &'static str {
        match self {
            Self::Microsoft => "Microsoft",
            Self::GitHub => "GitHub",
        }
    }

    /// The arguments of the sign-in by device code: no other way of
    /// signing in is ever asked for.
    fn login(self) -> &'static [&'static str] {
        match self {
            Self::Microsoft => &["user", "login", "-d"],
            Self::GitHub => &["user", "login", "-d", "-g"],
        }
    }

    /// What the user types to sign in without this plugin.
    fn yourself(self) -> String {
        format!("Sign in with: devtunnel {}", self.login().join(" "))
    }
}

impl Notice {
    fn text(&self, account: Account) -> String {
        let yourself = account.yourself();
        match self {
            Self::Code(_) => format!(
                "Sign in to dev tunnels with your {} account: \
                 open this address and enter the code.",
                account.name()
            ),
            Self::Unshown => format!(
                "devtunnel gave no sign-in address and code that can be shown here. {yourself}"
            ),
            Self::Spent => format!("The sign-in did not complete. {yourself}"),
            Self::Declined => yourself,
        }
    }

    fn show(&self, account: Account) -> Show {
        let offer = match self {
            Self::Code(offer) => Some(offer.clone()),
            _ => None,
        };
        let (address, code) = offer.map(|offer| (offer.address, offer.code)).unzip();
        Show {
            text: self.text(account),
            address,
            code,
        }
    }
}

/// What a run that called itself a success still has to show: a login.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Claim {
    /// It ended, and the look being taken then may be older than the login.
    Made,
    /// One look since then showed nobody signed in.
    Doubted,
}

/// The sign-in, from the plugin's start to its end.
pub struct SignIn {
    account: Account,
    /// The run of `devtunnel user login -d`, while there is one.
    login: Option<Run>,
    /// Whether the user has had their sign-in since they were last signed
    /// in. It is offered once: a user who backs out is not asked again.
    offered: bool,
    /// The claim of the last run, until a look bears it out or not.
    claim: Option<Claim>,
    /// What the user was last told.
    told: Option<Notice>,
    open: Option<Prompt>,
    /// Whether the host has nowhere to show a prompt.
    mute: bool,
}

impl SignIn {
    pub fn new(account: Account) -> Self {
        Self {
            account,
            login: None,
            offered: false,
            claim: None,
            told: None,
            open: None,
            mute: false,
        }
    }

    /// Takes what a look at the login showed, with the program that said
    /// so. A look that showed nothing leaves the sign-in as it is.
    pub fn saw(&mut self, seen: &Seen, program: Option<&Path>, host: &mut Host) {
        match seen {
            Ok(Standing::SignedOut) => self.signed_out(program, host),
            Ok(Standing::SignedIn) => self.over(host),
            Err(_) => {}
        }
    }

    fn signed_out(&mut self, program: Option<&Path>, host: &mut Host) {
        if self.offered {
            self.doubt(host);
            return;
        }
        self.offered = true;
        if self.mute {
            self.told = Some(Notice::Declined);
            return;
        }
        self.login = program.map(|program| {
            let mut command = DEVTUNNEL.command(program);
            command.args(self.account.login());
            host.run(command, Stopping::Interrupt)
        });
    }

    /// Nobody is signed in after a sign-in was offered: the second look
    /// that says so after a run claimed a login shows that there is none.
    fn doubt(&mut self, host: &mut Host) {
        match self.claim {
            Some(Claim::Made) => self.claim = Some(Claim::Doubted),
            Some(Claim::Doubted) => self.came_to_nothing(host),
            None => {}
        }
    }

    /// Takes what `event` says of the run of `devtunnel user login -d` or
    /// of the open prompt.
    pub fn turn(&mut self, event: &Event, host: &mut Host) {
        match event {
            Event::Printed { run, line, .. } if Some(*run) == self.login => {
                self.printed(line, host);
            }
            Event::Ended { run, end } if Some(*run) == self.login => self.ended(*end, host),
            Event::Answered { prompt, reply } if Some(*prompt) == self.open => {
                self.answered(reply, host);
            }
            _ => {}
        }
    }

    /// Why the user is not shown a code, for the state.
    pub fn message(&self) -> Option<String> {
        let notice = self.told.as_ref()?;
        let waits = !matches!(notice, Notice::Code(_));
        waits.then(|| notice.text(self.account))
    }

    /// Somebody is signed in: nothing of the sign-in is left, and the next
    /// time nobody is, it is offered again.
    fn over(&mut self, host: &mut Host) {
        self.end_login(host);
        if let Some(prompt) = self.open.take() {
            host.withdraw(prompt);
        }
        self.told = None;
        self.claim = None;
        self.offered = false;
    }

    fn end_login(&mut self, host: &mut Host) {
        if let Some(run) = self.login.take() {
            host.end(run);
        }
    }

    fn printed(&mut self, line: &str, host: &mut Host) {
        match offer::read(line, self.account) {
            Some(Ok(offer)) => self.tell(Notice::Code(offer), host),
            Some(Err(offer::NotShown)) => {
                self.end_login(host);
                self.tell(Notice::Unshown, host);
            }
            None => {}
        }
    }

    /// The run ended by itself. With a login, a look says so.
    fn ended(&mut self, end: RunEnd, host: &mut Host) {
        self.login = None;
        if end == RunEnd::Exited(Some(0)) {
            self.claim = Some(Claim::Made);
        } else {
            self.came_to_nothing(host);
        }
    }

    /// The run is over and signed nobody in: a code it gave is withdrawn.
    fn came_to_nothing(&mut self, host: &mut Host) {
        self.claim = None;
        let notice = match self.told {
            Some(Notice::Code(_)) => Notice::Spent,
            _ => Notice::Unshown,
        };
        self.tell(notice, host);
    }

    fn answered(&mut self, reply: &Reply, host: &mut Host) {
        self.open = None;
        match reply {
            Reply::Unsupported => {
                self.mute = true;
                self.decline(host);
            }
            Reply::Cancelled | Reply::Refused => {
                // Backing out of a notice abandons nothing.
                if let Some(Notice::Code(_)) = self.told {
                    self.decline(host);
                }
            }
            Reply::Dismissed | Reply::Typed(_) => {}
        }
    }

    /// The user does not want the sign-in, or cannot be shown it: its run
    /// ends at once, and no other begins while nobody is signed in.
    fn decline(&mut self, host: &mut Host) {
        self.end_login(host);
        self.claim = None;
        self.told = Some(Notice::Declined);
    }

    /// Tells the user `notice`, once: what they have read is not shown
    /// again.
    fn tell(&mut self, notice: Notice, host: &mut Host) {
        if self.told.as_ref() == Some(&notice) {
            return;
        }
        if !self.mute {
            // It takes the place of the prompt that is open.
            self.open = Some(host.show(&notice.show(self.account)));
        }
        self.told = Some(notice);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Another part of the plugin may prompt too: what becomes of its
    /// prompt is nothing to the sign-in.
    #[test]
    fn an_answer_to_another_prompt_is_not_the_sign_ins() {
        let account = Account::Microsoft;
        let mut host = Host::default();
        let other = host.show(&Notice::Unshown.show(account));
        let mut sign_in = SignIn::new(account);
        sign_in.tell(Notice::Spent, &mut host);
        let own = sign_in.open.expect("a prompt of its own");
        assert_ne!(own, other);
        for (prompt, left) in [(other, (Some(own), false)), (own, (None, true))] {
            let reply = Reply::Unsupported;
            let answered = Event::Answered { prompt, reply };
            sign_in.turn(&answered, &mut host);
            assert_eq!((sign_in.open, sign_in.mute), left);
        }
    }
}
