//! One exchange with a host, from its `hello` to its `stop`, without pipes
//! and without a clock: lines in, lines out, at times the caller gives.
use crate::{
    Ask, Code, End, Host, Options, Plugin, Prompt, Reply, RequestId, Run, RunEnd, Serving, Stream,
    Trouble, options::is_port,
};
use serde::Deserialize;
use serde_json::{Map, Value, json};
use std::time::Duration;

/// What a plugin does once its host has started it. It is dropped when the
/// host stops the plugin or is gone, wherever it is. The loop then ends
/// every program it ran through [`Host::run`]; anything else it started, it
/// takes down itself.
pub trait Transport: Sized {
    /// Takes the options, each already known and of its kind, and starts
    /// nothing yet.
    ///
    /// # Errors
    ///
    /// When it does not accept them: what is wrong, naming the option. The
    /// host shows it as `bad-options`.
    fn new(serving: Serving, options: Options) -> Result<Self, String>;

    /// Does what `event` asks at the time `now`. It never waits.
    fn turn(&mut self, now: Duration, event: Event, host: &mut Host);

    /// When it wants [`Event::Due`], if it waits for a time.
    fn wakes(&self) -> Option<Duration>;
}

/// What happened to a started plugin.
#[derive(Debug, Eq, PartialEq)]
pub enum Event {
    /// The host has its acknowledgement of `start`: it may act, and speak.
    Started,
    /// The time it asked to be woken at has come.
    Due,
    /// At the hub end: where can this relay be dialled?
    Resolve(Resolve),
    /// At the hub end: the relay of this handle is no longer wanted, and
    /// what was started for it alone is to be taken down.
    Release(String),
    /// A program it runs printed a line.
    Printed {
        run: Run,
        stream: Stream,
        /// Without its line ending, and cut at 65,536 bytes. Untrusted in
        /// form.
        line: String,
    },
    /// A program it ran has ended, and everything it printed has been told.
    Ended { run: Run, end: RunEnd },
    /// What became of a prompt it sent and did not withdraw or replace.
    Answered { prompt: Prompt, reply: Reply },
}

/// The host's question about one relay.
#[derive(Debug, Eq, PartialEq)]
pub struct Resolve {
    /// What the answer names.
    pub request: RequestId,
    /// The relay's handle, compared whole.
    pub relay: String,
    /// The relay's address as the user stored it. Untrusted in form.
    pub address: String,
    /// The user's name for the relay, for messages.
    pub label: String,
}

/// A host's line that is no message of the contract: the exchange ends.
#[derive(Debug, Eq, PartialEq)]
pub struct Broken;

/// Whether the exchange goes on.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Next {
    Goes,
    Ends,
}

/// One line of the host. An answer has no `method`.
#[derive(Deserialize)]
struct Line {
    id: Option<i64>,
    method: Option<String>,
    #[serde(default)]
    params: Map<String, Value>,
    result: Option<Value>,
    error: Option<Value>,
}

/// What `hello` asked for, which says what `start` must carry.
#[derive(Clone, Copy)]
enum Asked {
    Web,
    Link(End),
}

enum Phase<T> {
    Fresh,
    Greeted(Asked),
    Started(Serving, T),
}

/// One exchange of `plugin` with its host.
pub struct Session<T> {
    plugin: &'static Plugin,
    phase: Phase<T>,
    host: Host,
}

impl<T: Transport> Session<T> {
    pub fn new(plugin: &'static Plugin) -> Self {
        Self {
            plugin,
            phase: Phase::Fresh,
            host: Host::default(),
        }
    }

    /// Takes one line of the host at the time `now`.
    ///
    /// # Errors
    ///
    /// When it is no message of the contract.
    pub fn hear(&mut self, now: Duration, line: &[u8]) -> Result<Next, Broken> {
        let line: Line = serde_json::from_slice(line).map_err(|_| Broken)?;
        let Some(method) = line.method else {
            self.answered(now, line);
            return Ok(Next::Goes);
        };
        Ok(match line.id {
            Some(id) => self.request(now, RequestId(id), &method, line.params),
            None => self.notified(now, &method, &line.params),
        })
    }

    /// An answer of the host's. One to no prompt that is open is nothing.
    fn answered(&mut self, now: Duration, line: Line) {
        let answered = line
            .id
            .and_then(|id| self.host.answered(id, line.result, line.error.as_ref()));
        if let Some((prompt, reply)) = answered {
            self.turn(now, Event::Answered { prompt, reply });
        }
    }

    fn notified(&mut self, now: Duration, method: &str, params: &Map<String, Value>) -> Next {
        match method {
            "stop" => return Next::Ends,
            "release" => self.release(now, params),
            _ => {}
        }
        Next::Goes
    }

    /// Tells the transport at `now` what became of a program it runs.
    pub fn ran(&mut self, now: Duration, event: Event) {
        self.turn(now, event);
    }

    /// The next thing the transport asked of the loop, which whoever calls
    /// this now does.
    pub fn asked(&mut self) -> Option<Ask> {
        self.host.asked()
    }

    /// Wakes the transport at `now`, if that is when it asked to be.
    pub fn wake(&mut self, now: Duration) {
        if self.wakes().is_some_and(|due| due <= now) {
            self.turn(now, Event::Due);
        }
    }

    /// When [`Session::wake`] next has something to do.
    pub fn wakes(&self) -> Option<Duration> {
        match &self.phase {
            Phase::Started(_, transport) => transport.wakes(),
            _ => None,
        }
    }

    /// The lines said to the host since this was last asked.
    pub fn said(&mut self) -> Vec<u8> {
        self.host.take()
    }

    fn request(
        &mut self,
        now: Duration,
        id: RequestId,
        method: &str,
        params: Map<String, Value>,
    ) -> Next {
        let done = match method {
            "hello" => self.hello(id, &params),
            "start" => self.start(now, id, params),
            "resolve" => self.resolve(now, id, &params),
            _ => {
                self.host.unknown(id);
                Ok(())
            }
        };
        done.map_or_else(|trouble| self.refuse(id, &trouble), |()| Next::Goes)
    }

    fn refuse(&mut self, id: RequestId, trouble: &Trouble) -> Next {
        self.host.refuse(id, trouble);
        match trouble.code {
            Code::UnsupportedVersion => Next::Ends,
            _ => Next::Goes,
        }
    }

    fn hello(&mut self, id: RequestId, params: &Map<String, Value>) -> Result<(), Trouble> {
        let Phase::Fresh = self.phase else {
            return Err(internal("hello came twice"));
        };
        let versions = params.get("versions").and_then(Value::as_array);
        let versions = versions.ok_or_else(|| internal("hello has no versions"))?;
        if !versions.contains(&json!(1)) {
            let speaks = "this plugin speaks version 1";
            return Err(Trouble::new(Code::UnsupportedVersion, speaks));
        }
        let asked = Asked::by(params).ok_or_else(|| internal("hello has no role it knows"))?;
        self.host.answer(id, self.plugin.hello());
        self.phase = Phase::Greeted(asked);
        Ok(())
    }

    fn start(
        &mut self,
        now: Duration,
        id: RequestId,
        params: Map<String, Value>,
    ) -> Result<(), Trouble> {
        let Phase::Greeted(asked) = self.phase else {
            return Err(internal("start came out of order"));
        };
        let (serving, transport) = self.take_options(asked, params)?;
        self.host.answer(id, json!({}));
        self.phase = Phase::Started(serving, transport);
        self.turn(now, Event::Started);
        Ok(())
    }

    /// A transport for what `start` carries.
    fn take_options(
        &self,
        asked: Asked,
        mut params: Map<String, Value>,
    ) -> Result<(Serving, T), Trouble> {
        let serving = asked.serving(&params);
        let serving = serving.ok_or_else(|| internal("start has no port"))?;
        let Some(Value::Object(written)) = params.remove("options") else {
            return Err(internal("start has no options"));
        };
        let transport = Options::judge(self.plugin.options, written)
            .and_then(|options| T::new(serving, options))
            .map_err(|wrong| Trouble::new(Code::BadOptions, wrong))?;
        Ok((serving, transport))
    }

    fn resolve(
        &mut self,
        now: Duration,
        id: RequestId,
        params: &Map<String, Value>,
    ) -> Result<(), Trouble> {
        let Phase::Started(Serving::Hub, _) = self.phase else {
            return Err(internal("resolve came out of order"));
        };
        let resolve = Resolve::read(id, params);
        let resolve = resolve.ok_or_else(|| internal("resolve lacks a field"))?;
        self.turn(now, Event::Resolve(resolve));
        Ok(())
    }

    /// A notification has no answer, so one that names no relay is nothing.
    fn release(&mut self, now: Duration, params: &Map<String, Value>) {
        if let (Phase::Started(Serving::Hub, _), Some(relay)) = (&self.phase, text(params, "relay"))
        {
            self.turn(now, Event::Release(relay.to_owned()));
        }
    }

    fn turn(&mut self, now: Duration, event: Event) {
        if let Phase::Started(_, transport) = &mut self.phase {
            transport.turn(now, event, &mut self.host);
        }
    }
}

impl Asked {
    fn by(params: &Map<String, Value>) -> Option<Self> {
        match text(params, "role")? {
            "web" => Some(Self::Web),
            "link" => text(params, "end").and_then(End::named).map(Self::Link),
            _ => None,
        }
    }

    /// What `start` asks to be served. A missing port is an error, never
    /// any port.
    fn serving(self, params: &Map<String, Value>) -> Option<Serving> {
        let port = port(params);
        match self {
            Self::Web => port.map(|port| Serving::Web { port }),
            Self::Link(End::Relay) => port.map(|port| Serving::Relay { port }),
            Self::Link(End::Hub) => Some(Serving::Hub),
        }
    }
}

impl Resolve {
    fn read(request: RequestId, params: &Map<String, Value>) -> Option<Self> {
        let field = |name| text(params, name).map(str::to_owned);
        Some(Self {
            request,
            relay: field("relay")?,
            address: field("address")?,
            label: field("label")?,
        })
    }
}

fn port(params: &Map<String, Value>) -> Option<u16> {
    is_port(params.get("port")?.as_u64()?)
}

fn text<'a>(params: &'a Map<String, Value>, name: &str) -> Option<&'a str> {
    params.get(name)?.as_str()
}

fn internal(message: &str) -> Trouble {
    Trouble::new(Code::Internal, message)
}
