//! A prompt for the unit tests of a surface that draws one (#2406), which
//! include this file by its path: only a host makes a prompt, so a host
//! reads it here from a plugin in memory. No process is started.
use climon2_core::plugin::PluginName;
use climon2_plugin_host::{Host, Metadata, Options, Pipes, Prompt, Read, Reply, Serving, Started};
use serde_json::{Value, json};
use std::{io, time::Duration};

/// A plugin's streams in memory: it says this, then nothing, and what it is
/// written is dropped.
struct Script(Vec<u8>);

impl Pipes for Script {
    fn write(&mut self, _: &[u8]) -> io::Result<()> {
        Ok(())
    }

    fn read(&mut self) -> Read {
        match std::mem::take(&mut self.0) {
            none if none.is_empty() => Read::Nothing,
            says => Read::Bytes(says),
        }
    }

    fn kill(&mut self) {}

    fn close(&mut self) {}

    fn diagnostics(&mut self) -> Read {
        Read::Nothing
    }
}

/// The prompt a host holds once its plugin `foo` has sent `method` with
/// `params`.
fn prompt(method: &str, params: &Value) -> Prompt {
    let hello = json!({"version": 1, "name": "foo", "plugin_version": "1.0.0",
        "web": false, "link": ["relay"], "capabilities": []});
    let says = [
        json!({"jsonrpc": "2.0", "id": 1, "result": hello}),
        json!({"jsonrpc": "2.0", "id": 2, "result": {}}),
        json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params}),
    ];
    let says = says.map(|line| format!("{line}\n")).concat();
    let started = Started {
        name: PluginName::parse("foo").unwrap(),
        serving: Serving::Relay { port: 7222 },
        metadata: Metadata::default(),
        options: Options::default(),
    };
    let mut host = Host::open(Script(says.into_bytes()), started, Duration::ZERO);
    host.turn(Duration::ZERO);
    let waiting = host.prompt().cloned();
    waiting.unwrap_or_else(|| panic!("no prompt: {:?}", host.state()))
}

/// The question `text`, its answer `hidden` or not.
pub fn ask(text: &str, hidden: bool) -> Prompt {
    prompt("ask", &json!({"text": text, "hidden": hidden}))
}

/// The message `params` say.
pub fn show(params: &Value) -> Prompt {
    prompt("show", params)
}

/// The kind of `reply`, with no word of an answer.
pub fn kind(reply: &Reply) -> &'static str {
    match reply {
        Reply::Dismissed => "dismissed",
        Reply::Line(_) => "line",
        Reply::Cancelled => "cancelled",
    }
}
