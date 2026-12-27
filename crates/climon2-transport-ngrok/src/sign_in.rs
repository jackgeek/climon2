//! Asking the user for their authtoken, through the host's one hidden
//! prompt and in no other way. The answer becomes a [`Token`] and is not
//! kept here.
use crate::token::Token;
use climon2_plugin_base::{Event, Host, Prompt, Reply, Show, Typed, Typing};

/// Where the user finds their authtoken.
const PAGE: &str = "https://dashboard.ngrok.com/get-started/your-authtoken";

/// What is wrong with ngrok's login.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Wrong {
    Missing,
    Malformed,
    Revoked,
}

impl Wrong {
    /// What ngrok's error code `code` says of the login, if it is about the
    /// login.
    pub fn by(code: &str) -> Option<Self> {
        match code {
            "4018" => Some(Self::Missing),
            "105" => Some(Self::Malformed),
            "107" => Some(Self::Revoked),
            _ => None,
        }
    }

    fn sentence(self) -> &'static str {
        match self {
            Self::Missing => "ngrok has no authtoken.",
            Self::Malformed => "The authtoken is malformed: it is not in the form of one.",
            Self::Revoked => "The authtoken is not valid: it was reset or revoked.",
        }
    }
}

/// The sign-in, from the plugin's start to its end.
pub struct SignIn {
    /// Whether ngrok takes its authtoken from `NGROK_AUTHTOKEN`, so that one
    /// saved in its file would not be used.
    variable: bool,
    /// What the user was last asked about. They are asked once for it.
    asked: Option<Wrong>,
    open: Option<Prompt>,
    /// Whether the host has nowhere to show a prompt.
    mute: bool,
}

impl SignIn {
    pub fn new(variable: bool) -> Self {
        Self {
            variable,
            asked: None,
            open: None,
            mute: false,
        }
    }

    /// Takes in that ngrok's login is `wrong`: the user is asked, unless
    /// that is what they were last asked about.
    pub fn refused(&mut self, wrong: Wrong, host: &mut Host) {
        if self.asked != Some(wrong) {
            self.ask(wrong, host);
        }
    }

    /// Why ngrok has no login, and what the user can do about it without
    /// this plugin.
    pub fn message(&self, wrong: Wrong) -> String {
        let sentence = wrong.sentence();
        if self.by_variable(wrong) {
            return format!(
                "{sentence} It comes from the variable NGROK_AUTHTOKEN, which ngrok uses \
                 before its own configuration: correct or remove it, then start climon2 again."
            );
        }
        format!("{sentence} {}", yourself())
    }

    /// The authtoken, if `event` is the user's answer and holds one. An
    /// answer in no authtoken's form is run nowhere, and brings one fresh
    /// prompt that says so.
    pub fn turn(&mut self, event: &Event, host: &mut Host) -> Option<Token> {
        let Event::Answered { prompt, reply } = event else {
            return None;
        };
        if Some(*prompt) != self.open {
            return None;
        }
        self.open = None;
        match reply {
            Reply::Typed(typed) => return self.typed(typed, host),
            Reply::Unsupported => self.mute = true,
            Reply::Cancelled | Reply::Refused | Reply::Dismissed => {}
        }
        None
    }

    fn typed(&mut self, typed: &Typed, host: &mut Host) -> Option<Token> {
        let token = Token::read(typed);
        if token.is_none() {
            self.ask(Wrong::Malformed, host);
        }
        token
    }

    /// ngrok saved the user's authtoken. Whatever is wrong with that one is
    /// news to them.
    pub fn saved(&mut self) {
        self.asked = None;
    }

    /// ngrok did not save it. What it printed is not told: it may repeat the
    /// authtoken.
    pub fn unsaved(&mut self, host: &mut Host) {
        let text = format!("ngrok did not save the authtoken. {}", yourself());
        self.show(text, host);
    }

    /// ngrok has a login: nothing of the sign-in is left.
    pub fn over(&mut self, host: &mut Host) {
        self.asked = None;
        if let Some(prompt) = self.open.take() {
            host.withdraw(prompt);
        }
    }

    fn ask(&mut self, wrong: Wrong, host: &mut Host) {
        self.asked = Some(wrong);
        if self.by_variable(wrong) {
            self.show(self.message(wrong), host);
        } else if !self.mute {
            let text = format!(
                "{} Copy yours from {PAGE} and paste it here. ngrok saves it in its own \
                 configuration; climon2 does not keep it.",
                wrong.sentence()
            );
            self.open = Some(host.ask(&text, Typing::Hidden));
        }
    }

    fn show(&mut self, text: String, host: &mut Host) {
        if !self.mute {
            let show = Show {
                text,
                address: None,
                code: None,
            };
            self.open = Some(host.show(&show));
        }
    }

    /// Whether a wrong authtoken is the variable's, which no saved one
    /// takes the place of.
    fn by_variable(&self, wrong: Wrong) -> bool {
        self.variable && wrong != Wrong::Missing
    }
}

/// What the user types to sign in without this plugin.
fn yourself() -> String {
    format!("Save yours with: ngrok config add-authtoken TOKEN (it is on {PAGE})")
}
