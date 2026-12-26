//! What a plugin says to its host: each message as the one line the
//! contract gives it, in order.
use serde_json::{Value, json};

/// A code of the contract's closed list that a plugin may send.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Code {
    UnsupportedVersion,
    Unsupported,
    BadOptions,
    NotSignedIn,
    ProviderMissing,
    ProviderError,
    NotReady,
    Internal,
}

impl Code {
    fn word(self) -> &'static str {
        const WORDS: [&str; 8] = [
            "unsupported-version",
            "unsupported",
            "bad-options",
            "not-signed-in",
            "provider-missing",
            "provider-error",
            "not-ready",
            "internal",
        ];
        WORDS[self as usize]
    }
}

/// What is wrong: a code the host has a sentence for, and what the plugin
/// adds to it, for the user to read as the end of that sentence.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Trouble {
    pub code: Code,
    /// Never a secret, and never text that tells the user to pipe a script
    /// into a shell.
    pub message: String,
}

impl Trouble {
    pub fn new(code: Code, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// How the transport is doing. `Up` reports no addresses yet: the tickets
/// that bring a transport up give it theirs.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum State {
    Starting,
    SignInNeeded,
    Up,
    /// Not up, and the plugin goes on trying.
    Retrying(Trouble),
    /// Not up, and the plugin has given up.
    Failed(Trouble),
}

impl State {
    fn params(&self) -> Value {
        let (state, trouble) = match self {
            Self::Starting => return json!({"state": "starting"}),
            Self::SignInNeeded => return json!({"state": "sign-in-needed"}),
            Self::Up => return json!({"state": "up"}),
            Self::Retrying(trouble) => ("retrying", trouble),
            Self::Failed(trouble) => ("failed", trouble),
        };
        json!({"state": state, "code": trouble.code.word(), "message": trouble.message})
    }
}

/// The id of a request the host waits for an answer to.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RequestId(pub(crate) i64);

/// The host, to speak to. What is said is kept until the loop writes it.
#[derive(Default)]
pub struct Host {
    said: Vec<u8>,
}

impl Host {
    /// Says how the transport is doing now. It replaces what was said last.
    pub fn state(&mut self, state: &State) {
        self.say(json!({"method": "state", "params": state.params()}));
    }

    /// Answers `request` with what is wrong.
    pub fn refuse(&mut self, request: RequestId, trouble: &Trouble) {
        self.error(request, -32000, trouble);
    }

    /// Answers a request this plugin does not know.
    pub(crate) fn unknown(&mut self, request: RequestId) {
        let trouble = Trouble::new(Code::Unsupported, "Method not found");
        self.error(request, -32601, &trouble);
    }

    pub(crate) fn answer(&mut self, request: RequestId, result: Value) {
        self.say(json!({"id": request.0, "result": result}));
    }

    fn error(&mut self, request: RequestId, number: i64, trouble: &Trouble) {
        let data = json!({"code": trouble.code.word()});
        let error = json!({"code": number, "message": trouble.message, "data": data});
        self.say(json!({"id": request.0, "error": error}));
    }

    fn say(&mut self, mut message: Value) {
        message["jsonrpc"] = "2.0".into();
        self.said.extend_from_slice(message.to_string().as_bytes());
        self.said.push(b'\n');
    }

    pub(crate) fn take(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.said)
    }
}
