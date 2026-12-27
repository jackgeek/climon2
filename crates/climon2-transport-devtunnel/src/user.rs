//! What `devtunnel user show --json` answers: whether a user is signed in.
//! Nothing else of the answer is read, and nothing of it is kept.
use climon2_plugin_base::{Answer, Code, RunEnd, Trouble};
use serde::Deserialize;

/// The exit code with which any `devtunnel` command says that nobody is
/// signed in, or that the login has run out.
const LOGIN_REQUIRED: i32 = 3;

/// The one status that is a login.
const LOGGED_IN: &str = "Logged in";

/// The most characters of the program's own line that are passed on.
const LONGEST_LINE: usize = 300;

/// Whether a user is signed in to dev tunnels on this machine.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Standing {
    SignedIn,
    SignedOut,
}

/// The one field read. The answer names the user too, which is nothing to
/// this plugin.
#[derive(Deserialize)]
struct User {
    status: String,
}

/// What `answer` says of the user, or what is wrong, for the state
/// `retrying`.
pub fn standing(answer: &Answer) -> Result<Standing, Trouble> {
    if answer.end == Some(RunEnd::Exited(Some(LOGIN_REQUIRED))) {
        return Ok(Standing::SignedOut);
    }
    if !answer.succeeded() {
        return Err(silent(&answer.errors));
    }
    let user = object(&answer.output).and_then(|object| serde_json::from_str::<User>(object).ok());
    let user = user.ok_or_else(|| {
        let unknown = "devtunnel's answer is not in a form this plugin knows; \
                       it may be newer than this plugin understands";
        Trouble::new(Code::ProviderError, unknown)
    })?;
    // Every status but the one is no login: one that has run out too.
    Ok(if user.status == LOGGED_IN {
        Standing::SignedIn
    } else {
        Standing::SignedOut
    })
}

/// The JSON object in `output`, whatever the program prints around it.
fn object(output: &str) -> Option<&str> {
    let (begins, ends) = (output.find('{')?, output.rfind('}')?);
    output.get(begins..=ends)
}

/// The program gave no answer: its own first line says why, if it has one.
fn silent(errors: &str) -> Trouble {
    let said = errors.lines().map(str::trim).find(|line| !line.is_empty());
    let said = said.map(|line| line.chars().take(LONGEST_LINE).collect::<String>());
    let message = said.map_or_else(
        || "devtunnel did not answer".to_owned(),
        |said| format!("devtunnel did not answer: {said}"),
    );
    Trouble::new(Code::ProviderError, message)
}
