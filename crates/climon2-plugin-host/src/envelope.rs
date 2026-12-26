//! The envelope (#905, items 5, 6, 13 and 32 to 34): each line is a request,
//! a notification or an answer of a strict subset of JSON-RPC 2.0.
use crate::Violation;
use serde::Serialize;
use serde_json::{Map, Value};

/// What a request and its answer share. The host counts its own up from 1.
pub type Id = i64;

const JSON_RPC: &str = "2.0";

/// JSON-RPC's own number for "method not found".
const METHOD_NOT_FOUND: i64 = -32601;

/// The most characters of a plugin's error message the host keeps.
const LONGEST_MESSAGE: usize = 500;

/// One message a plugin sent.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Message {
    Request {
        id: Id,
        method: String,
        params: Value,
    },
    Notification {
        method: String,
        params: Value,
    },
    Answer {
        id: Id,
        answer: Result<Value, Fault>,
    },
}

/// An error answer, as the host reads it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Fault {
    /// What the host acts on.
    pub code: Code,
    /// The plugin's own words for the user, made safe to show inside
    /// quotes, if it sent any.
    pub says: Option<String>,
}

/// The closed list of error codes (#905, item 32).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Code {
    UnsupportedVersion,
    Unsupported,
    BadOptions,
    NotSignedIn,
    ProviderMissing,
    ProviderError,
    NotReady,
    Cancelled,
    Internal,
}

/// Each code by its word on the wire.
const CODES: [(&str, Code); 9] = [
    ("unsupported-version", Code::UnsupportedVersion),
    ("unsupported", Code::Unsupported),
    ("bad-options", Code::BadOptions),
    ("not-signed-in", Code::NotSignedIn),
    ("provider-missing", Code::ProviderMissing),
    ("provider-error", Code::ProviderError),
    ("not-ready", Code::NotReady),
    ("cancelled", Code::Cancelled),
    ("internal", Code::Internal),
];

impl Code {
    /// This code's word on the wire.
    fn word(self) -> &'static str {
        CODES[self as usize].0
    }

    /// The code `word` names. One the host does not know reads as
    /// [`Code::Internal`].
    fn named(word: &str) -> Self {
        let known = CODES.iter().find(|(known, _)| *known == word);
        known.map_or(Self::Internal, |(_, code)| *code)
    }
}

/// The message on `line`. Fields the contract does not name are ignored.
pub(crate) fn read(line: &str) -> Result<Message, Violation> {
    let fields = serde_json::from_str(line).map_err(|_| Violation::NotJson);
    fields.and_then(message)
}

/// What kind of message the object with `fields` is, if it is one.
fn message(mut fields: Map<String, Value>) -> Result<Message, Violation> {
    let versioned = fields.get("jsonrpc").and_then(Value::as_str) == Some(JSON_RPC);
    let id = fields.remove("id").map(|id| id.as_i64());
    let method = fields.remove("method").map(named);
    match (versioned, method, id) {
        (true, Some(Some(method)), Some(Some(id))) => Ok(request_read(id, method, fields)),
        (true, Some(Some(method)), None) => Ok(notification(method, fields)),
        (true, None, Some(Some(id))) => answer(id, fields),
        _ => Err(Violation::NotAMessage),
    }
}

/// The method `given` names, if it is a name.
fn named(given: Value) -> Option<String> {
    match given {
        Value::String(method) => Some(method),
        _ => None,
    }
}

/// A request without `params` carries nothing.
fn request_read(id: Id, method: String, mut fields: Map<String, Value>) -> Message {
    let params = fields.remove("params").unwrap_or_default();
    Message::Request { id, method, params }
}

/// A notification without `params` carries nothing.
fn notification(method: String, mut fields: Map<String, Value>) -> Message {
    let params = fields.remove("params").unwrap_or_default();
    Message::Notification { method, params }
}

/// An answer is a result or an error, never both and never neither.
fn answer(id: Id, mut fields: Map<String, Value>) -> Result<Message, Violation> {
    let answer = match (fields.remove("result"), fields.remove("error")) {
        (Some(result), None) => Ok(result),
        (None, Some(Value::Object(error))) => Err(error_read(&error)),
        _ => return Err(Violation::NotAMessage),
    };
    Ok(Message::Answer { id, answer })
}

/// Of an error the host reads its code from the closed list and its
/// message, and nothing else. An error without a code is an unknown one.
fn error_read(error: &Map<String, Value>) -> Fault {
    let code = error.get("data").and_then(|data| data.get("code"));
    let code = code.and_then(Value::as_str).unwrap_or_default();
    fault(code, error.get("message"))
}

/// The error `code` names with the plugin's `message` beside it, wherever
/// a plugin sent the two.
pub(crate) fn fault(code: &str, message: Option<&Value>) -> Fault {
    let says = message.and_then(Value::as_str).map(shown);
    Fault {
        code: Code::named(code),
        says: says.filter(|says| !says.is_empty()),
    }
}

/// A plugin's words as they may be shown: no control characters, no more
/// than [`LONGEST_MESSAGE`] characters, and no quotation mark, since the
/// host shows them inside a pair of its own.
fn shown(words: &str) -> String {
    let kept = words.chars().filter(|character| !character.is_control());
    let plain = kept.map(|character| if character == '"' { '\'' } else { character });
    plain.take(LONGEST_MESSAGE).collect()
}

#[derive(Serialize)]
struct Request<'a, P> {
    jsonrpc: &'static str,
    id: Id,
    method: &'a str,
    params: &'a P,
}

#[derive(Serialize)]
struct Notice<'a, P> {
    jsonrpc: &'static str,
    method: &'a str,
    params: &'a P,
}

#[derive(Serialize)]
struct Refused {
    jsonrpc: &'static str,
    id: Id,
    error: Error,
}

#[derive(Serialize)]
struct Error {
    code: i64,
    message: &'static str,
    data: Data,
}

#[derive(Serialize)]
struct Data {
    code: &'static str,
}

/// The line that asks `method` of a plugin.
pub(crate) fn request<P: Serialize>(id: Id, method: &str, params: &P) -> String {
    line(&Request {
        jsonrpc: JSON_RPC,
        id,
        method,
        params,
    })
}

/// The line that tells a plugin `method`, which it does not answer.
pub(crate) fn notice<P: Serialize>(method: &str, params: &P) -> String {
    line(&Notice {
        jsonrpc: JSON_RPC,
        method,
        params,
    })
}

/// The line that answers a request the host does not know (#905, item 13).
pub(crate) fn not_found(id: Id) -> String {
    refusal(id, METHOD_NOT_FOUND, "Method not found", Code::Unsupported)
}

/// The line that answers a plugin's request `id` with an error: JSON-RPC's
/// `number`, the host's own `message` and a code of the closed list.
pub(crate) fn refusal(id: Id, number: i64, message: &'static str, code: Code) -> String {
    line(&Refused {
        jsonrpc: JSON_RPC,
        id,
        error: Error {
            code: number,
            message,
            data: Data { code: code.word() },
        },
    })
}

#[derive(Serialize)]
struct Answered<'a, R> {
    jsonrpc: &'static str,
    id: Id,
    result: &'a R,
}

/// The line that answers a plugin's request `id` with `result`.
pub(crate) fn result<R: Serialize>(id: Id, result: &R) -> String {
    line(&Answered {
        jsonrpc: JSON_RPC,
        id,
        result,
    })
}

/// `message` as one line. JSON escapes every control character, so the
/// line holds no carriage return and no line feed but its last byte.
fn line<M: Serialize>(message: &M) -> String {
    let mut line = serde_json::to_string(message).expect("the host's own messages are JSON");
    line.push('\n');
    line
}
