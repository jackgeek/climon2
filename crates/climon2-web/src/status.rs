//! `c2 web status [-j]` (resolution #1142, items 7 and 11 to 13;
//! resolution #1134, item 40; resolution #1130, items 13 and 14): whether
//! the web monitor of the climon2 home runs, where, how notifications
//! stand, and how many web views and paired browsers it has against the
//! limits of both.
//!
//! - The state file says where a web monitor's command socket is, and only
//!   what answers there says that one runs ([`crate::question`]). A state
//!   file that a killed web monitor left behind names a socket on which
//!   nobody listens, so it reads as not running, whatever process has the
//!   killed one's process ID by now.
//! - The web monitor that answers must be the one the state file names, by
//!   its process ID and its start. Two climon2 homes may be given one
//!   runtime directory (`runtime.directory`): what one home's killed web
//!   monitor left could then name the socket of the other's.
//! - Everything that is shown comes from that one answer, so its parts
//!   never disagree, and the text and the JSON say the same.
//! - A state file that cannot be read, a web monitor that does not answer
//!   and one of another version leave it unknown: the command fails with
//!   the climon2 error code, and stops nothing.
//! - It reads no setting, so a `config.toml` that cannot be used does not
//!   keep it from answering, and it makes and changes no file.
use crate::{
    Error,
    browsers::MOST as BROWSERS_MOST,
    clock::{self, Clock},
    described::{ADDRESS, SENTENCE, TAG},
    list::{minute, other},
    push::Working,
    question::{self, Reply},
    revoke::failure,
    state::{self, Found, Running},
    transport::{Reach, Reader, Reported},
    views::MOST as WEB_VIEWS_MOST,
};
use climon2_core::{
    config::web::{Origin, WebSettings},
    layout::HomeLayout,
};
use climon2_platform::presentation;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    io::{self, Write},
    path::Path,
};

/// What the command exits with when no web monitor runs.
const NOT_RUNNING: u32 = 1;

const UNANSWERED: &str =
    "the web monitor did not answer, so whether it runs is not known. Nothing was stopped";

/// An address the web monitor is served at.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
struct Address {
    address: String,
    /// The transport that reported it. None for one that needs none, and
    /// for one the user listed.
    transport: Option<String>,
    /// Who can read its traffic, when the web monitor knows.
    reads: Option<Reader>,
    /// Who can reach it, when the web monitor knows.
    reach: Option<Reach>,
}

/// What stays as it is while a web monitor runs.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Facts {
    pid: u32,
    /// When it started, in seconds since the Unix epoch.
    since: u64,
    port: u16,
    addresses: Vec<Address>,
    /// The transport it was started with: `none`, or a plugin's name.
    transport: String,
}

/// How a web monitor stands: the answer to `status` on the command socket
/// (web-control protocol, status), and what the command shows.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Status {
    #[serde(flatten)]
    facts: Facts,
    /// How notifications stand, with each push host that is not known.
    notifications: Working,
    web_views: usize,
    web_views_most: usize,
    /// None when the file of paired browsers cannot be read.
    paired_browsers: Option<usize>,
    paired_browsers_most: usize,
}

impl Address {
    /// One that no transport reported, of which nothing is known.
    fn plain(address: String) -> Self {
        Self {
            address,
            transport: None,
            reads: None,
            reach: None,
        }
    }

    /// The one that a transport `reported`. None for a report that is no
    /// address: it is not served.
    fn reported(reported: &Reported) -> Option<Self> {
        Some(Self {
            address: reported.address.as_ref()?.to_string(),
            transport: Some(reported.transport.as_str().to_owned()),
            reads: reported.reads.clone(),
            reach: reported.reach,
        })
    }

    /// Its lines: the address with the transport that reported it, and who
    /// reads and reaches it.
    fn lines(&self) -> String {
        let transport = self.transport.as_ref();
        let tag = transport.map(|name| format!("{TAG}transport {name}"));
        format!(
            "{ADDRESS}{}{}\n{SENTENCE}{} · {}\n",
            self.address,
            tag.unwrap_or_default(),
            read(self.reads.as_ref()),
            reached(self.reach)
        )
    }
}

/// Who can read an address, in a few words: the worst when it is not known.
fn read(reads: Option<&Reader>) -> String {
    match reads {
        Some(Reader::Devices) => "read by your devices only".to_owned(),
        Some(Reader::Provider(provider)) => format!("read by {provider}"),
        None => "treat as readable by a third party".to_owned(),
    }
}

/// Who can reach an address, in a few words.
fn reached(reach: Option<Reach>) -> &'static str {
    match reach {
        Some(Reach::Gated) => "gated by the provider",
        Some(Reach::Open) => "open to anyone who knows it",
        None => "not known who can reach it",
    }
}

/// `localhost` on `port`, where every web monitor is served.
fn local(port: u16) -> String {
    format!("http://localhost:{port}")
}

impl Facts {
    /// Those of the web monitor `running` with the settings `web`, to which
    /// its transport `reported` addresses.
    pub(crate) fn of(running: &Running, web: &WebSettings, reported: &[Reported]) -> Self {
        let listed = web.addresses.iter().map(Origin::to_string);
        let plain = std::iter::once(local(running.port)).chain(listed);
        let reported = reported.iter().filter_map(Address::reported);
        Self {
            pid: running.pid,
            since: running.since,
            port: running.port,
            addresses: plain.map(Address::plain).chain(reported).collect(),
            transport: web.transport.name().to_owned(),
        }
    }

    /// The `status` message of that web monitor while it has `web_views`
    /// web views and `paired_browsers` paired browsers, and its
    /// notifications stand as `notifications` says.
    pub(crate) fn message(
        &self,
        web_views: usize,
        paired_browsers: Option<usize>,
        notifications: Working,
    ) -> String {
        let status = Status {
            facts: self.clone(),
            notifications,
            web_views,
            web_views_most: WEB_VIEWS_MOST,
            paired_browsers,
            paired_browsers_most: BROWSERS_MOST,
        };
        status.with("type", json!("status")).to_string()
    }

    /// The lines of its addresses. Of `localhost`, which is its first,
    /// there is nothing to say.
    fn served(&self) -> String {
        let local = local(self.port);
        let lines = self.addresses.iter().map(|one| {
            if one.address == local {
                format!("{ADDRESS}{local}\n")
            } else {
                one.lines()
            }
        });
        lines.collect()
    }
}

impl Status {
    /// What the answer `answer` says. None when it is no `status` message.
    fn said(answer: &Value) -> Option<Self> {
        Self::deserialize(answer).ok()
    }

    /// Its members, and `name` with `value`.
    fn with(&self, name: &str, value: Value) -> Value {
        let mut members = json!(self);
        members[name] = value;
        members
    }

    /// Whether it is that of the web monitor whose state file says `found`.
    fn is_of(&self, found: &Found) -> bool {
        (self.facts.pid, self.facts.since) == (found.pid, found.since)
    }

    /// As one line of JSON.
    fn line(&self) -> String {
        format!("{}\n", self.with("running", json!(true)))
    }

    /// As text, its start in the local time that `offset` gives.
    fn text(&self, offset: fn(u64) -> i64) -> String {
        let facts = &self.facts;
        format!(
            "running: process {}, since {}\nport: {}\n{}transport: {}\n{}{}\n",
            facts.pid,
            minute(facts.since, offset),
            facts.port,
            facts.served(),
            facts.transport,
            self.notifications.lines(),
            self.gauges()
        )
    }

    /// How full it is (resolution #1134, item 40).
    fn gauges(&self) -> String {
        let (views, views_most) = (self.web_views, self.web_views_most);
        let paired = self.paired_browsers.map_or_else(
            || "paired browsers not known: their file cannot be read".to_owned(),
            |paired| format!("{paired} of {} paired browsers", self.paired_browsers_most),
        );
        format!("{views} of {views_most} web views · {paired}")
    }
}

/// Runs `c2 web status` in the canonical climon2 home `home`, as JSON when
/// `json` is set. Returns 0 when its web monitor runs and 1 when none does.
/// When that is not known the command fails with the climon2 error code and
/// its reason.
pub(crate) fn status(home: &Path, json: bool) -> Result<u32, Error> {
    let folder = HomeLayout::at(home).map_err(failure)?.web();
    let mut clock = clock::web_clock();
    let form = Form {
        json,
        offset: presentation::utc_offset,
    };
    carried(&folder, form, clock.as_mut(), &mut io::stdout())
}

/// How the status is written: as one line of JSON, or as text with its
/// dates in local time, which `offset` gives for a date.
#[derive(Clone, Copy)]
struct Form {
    json: bool,
    offset: fn(u64) -> i64,
}

impl Form {
    /// How a web monitor that runs stands.
    fn running(self, status: &Status) -> String {
        if self.json {
            status.line()
        } else {
            status.text(self.offset)
        }
    }

    /// That none runs.
    fn not_running(self) -> String {
        if self.json {
            format!("{}\n", json!({ "running": false }))
        } else {
            "not running\n".to_owned()
        }
    }
}

/// Says on `said`, in the form `form`, how the web monitor of the `web`
/// folder `folder` stands, waiting for its answer by `clock`.
fn carried(
    folder: &Path,
    form: Form,
    clock: &mut dyn Clock,
    said: &mut dyn Write,
) -> Result<u32, Error> {
    let status = running(folder, clock)?;
    let (text, code) = match status {
        Some(status) => (form.running(&status), 0),
        None => (form.not_running(), NOT_RUNNING),
    };
    said.write_all(text.as_bytes())?;
    Ok(code)
}

/// How the web monitor stands that the `web` folder `folder` says is
/// running. None when it does not run.
fn running(folder: &Path, clock: &mut dyn Clock) -> Result<Option<Status>, Error> {
    let found = state::found(folder).map_err(|error| failure(state::unreadable(folder, &error)))?;
    let Some(found) = found else {
        return Ok(None);
    };
    let status = answered(question::ask(&found, question::STATUS, clock, None))?;
    Ok(status.filter(|status| status.is_of(&found)))
}

/// What `reply`, a web monitor's to the question how it stands, says: none
/// when no web monitor runs, and why it is not known otherwise.
fn answered(reply: Reply) -> Result<Option<Status>, Error> {
    match reply {
        Reply::NoneRuns => Ok(None),
        Reply::Said(answer) => {
            let status = Status::said(&answer);
            status.map(Some).ok_or_else(|| failure(UNANSWERED))
        }
        Reply::Silent(why) => Err(failure(why.as_deref().unwrap_or(UNANSWERED))),
        Reply::Other(version) => Err(other(&version, "how it stands")),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    // Each expectation is written from WCMD-02 of the web monitor
    // acceptance documents, from resolution #1142 (items 7, 11 and 13),
    // from resolution #1134 (item 40) and from the web-control protocol's
    // page of `status`.
    use super::*;
    use crate::key_files;
    use crate::{
        page,
        push::{Subscribers, tests::none},
        revoke::tests::{Folder, HELLO, Monitor, SECOND, Stepping, THEN, monitor},
    };
    use climon2_core::config::web::{PluginName, Transport};
    use std::{fs, time::Duration};

    /// An hour ahead of UTC.
    fn ahead(_: u64) -> i64 {
        3600
    }

    /// The facts of the stand-in that [`monitor`] makes, which is served at
    /// `localhost` alone.
    pub(crate) fn plain() -> Facts {
        Facts::of(&stand_in(), &WebSettings::default(), &[])
    }

    fn stand_in() -> Running {
        Running {
            pid: std::process::id(),
            port: 7280,
            since: THEN.as_secs(),
            started: 5,
            socket: "/not/used".to_owned(),
        }
    }

    /// The facts of a web monitor with one listed address, and four that
    /// its transport reported, of which one is no address.
    fn served() -> Facts {
        let running = Running {
            pid: 41873,
            ..stand_in()
        };
        let name = PluginName::parse("tailscale").unwrap();
        let web = WebSettings {
            addresses: vec![Origin::parse("https://web.example.com").unwrap()],
            transport: Transport::Plugin(name.clone()),
            ..WebSettings::default()
        };
        let taken = [
            (
                "https://box.example.net",
                Some(Reader::Devices),
                Some(Reach::Gated),
            ),
            (
                "https://abc.example.net",
                Some(Reader::Provider("Microsoft".to_owned())),
                Some(Reach::Open),
            ),
            ("https://quiet.example.net", None, None),
            ("http://no.example.net", None, None),
        ];
        let reported = taken.map(|(address, reads, reach)| Reported {
            transport: name.clone(),
            address: Origin::parse(address),
            reads,
            reach,
        });
        Facts::of(&running, &web, &reported)
    }

    /// What `c2 web status` did in `folder`, as JSON when `json` is set: how
    /// it ended, and what it said.
    fn run(folder: &Folder, json: bool, clock: &mut Stepping) -> (Result<u32, String>, String) {
        let form = Form {
            json,
            offset: ahead,
        };
        let mut said = Vec::new();
        let ended = carried(folder.path(), form, clock, &mut said);
        let ended = ended.map_err(|error| {
            assert_eq!(error.code, 125);
            error.to_string()
        });
        (ended, String::from_utf8(said).unwrap())
    }

    /// A stand-in for a web monitor of this command's build that runs in
    /// `folder` and answers one command with `answer`.
    fn answering(folder: &Folder, answer: String) -> Monitor {
        let hello = json!({ "type": "hello", "build": page::BUILD, "version": "0.4.0" });
        let lines = [hello.to_string(), answer].map(|line| &*Box::leak(line.into_boxed_str()));
        monitor(folder, Box::leak(Box::new(lines)))
    }

    const NONE: (&str, &str) = ("not running\n", "{\"running\":false}\n");

    /// Asserts that the command finds no web monitor in `folder`, in both
    /// forms, and waits for nothing.
    fn assert_none_runs(folder: &Folder) {
        let mut clock = Stepping::by(SECOND);
        for (json, said) in [(false, NONE.0), (true, NONE.1)] {
            assert_eq!(run(folder, json, &mut clock), (Ok(1), said.to_owned()));
        }
        assert_eq!(clock.read, 0, "nothing is waited for");
    }

    /// WCMD-02 (PS5): a home in which no web monitor ever ran, one whose
    /// web monitor was stopped, and one whose web monitor was killed, whose
    /// state file and socket are left, have none that runs. That the
    /// process ID in the file is one of a process that runs, as this test's
    /// is, changes nothing.
    #[test]
    fn wcmd_02_no_state_file_and_one_left_behind_are_not_running() {
        let folder = Folder::new();
        assert_none_runs(&folder);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
        let socket = folder.path().join("web.sock");
        let left = Running {
            socket: socket.to_str().unwrap().to_owned(),
            ..stand_in()
        };
        let state = state::StateFile::write(folder.path(), &left, &[]).unwrap();
        assert_none_runs(&folder);
        // A socket's file that nobody listens on.
        drop(climon2_platform::runtime::bind(&socket).unwrap());
        assert!(socket.exists());
        assert_none_runs(&folder);
        drop(state);
        assert_none_runs(&folder);
    }

    /// WCMD-07: whether a web monitor runs is not told by a socket in a
    /// folder that others than the user can reach. The command prints
    /// nothing, names the folder and fails.
    #[test]
    fn wcmd_07_a_socket_folder_others_can_reach_fails_the_command_by_name() {
        let (folder, runtime) = (Folder::new(), key_files::private_tempdir());
        let socket = runtime.path().join("web.sock");
        let _listener = climon2_platform::runtime::bind(&socket).unwrap();
        let running = Running {
            socket: socket.to_str().unwrap().to_owned(),
            ..stand_in()
        };
        let _state = state::StateFile::write(folder.path(), &running, &[]).unwrap();
        key_files::expose_folder(runtime.path());
        let why = format!(
            "cannot reach the web monitor: unsafe runtime directory {}: {}",
            runtime.path().display(),
            key_files::LOOSE
        );
        let mut clock = Stepping::by(SECOND);
        for json in [false, true] {
            let failed = (Err(why.clone()), String::new());
            assert_eq!(run(&folder, json, &mut clock), failed);
        }
    }

    /// WCMD-02 (C11, C13, M40): a web monitor that runs is asked how it
    /// stands, with the opening, and the text and the JSON say what it
    /// answered.
    #[test]
    fn wcmd_02_a_web_monitor_that_runs_says_how_it_stands() {
        let folder = Folder::new();
        let mut clock = Stepping::by(Duration::ZERO);
        let pid = std::process::id();
        for (json, expected) in [
            (
                false,
                format!(
                    "running: process {pid}, since 2026-12-17 {}\nport: 7280\n  \
                     http://localhost:7280\ntransport: none\n\
                     notifications: not offered. Notifications are turned off on the serving \
                     machine.\n\
                     3 of 16 web views · 5 of 32 paired browsers\n",
                    &minute(THEN.as_secs(), ahead)[11..]
                ),
            ),
            (
                true,
                format!(
                    "{{\"addresses\":[{{\"address\":\"http://localhost:7280\",\"reach\":null,\
                     \"reads\":null,\"transport\":null}}],\"notifications\":{{\"not_working\":[],\
                     \"offered\":false,\"on\":0,\"refused\":[],\
                     \"setting\":\"web.notifications.extra_push_hosts\",\
                     \"why\":\"Notifications are turned off on the serving machine.\"}},\
                     \"paired_browsers\":5,\
                     \"paired_browsers_most\":32,\"pid\":{pid},\"port\":7280,\"running\":true,\
                     \"since\":{},\"transport\":\"none\",\"web_views\":3,\
                     \"web_views_most\":16}}\n",
                    THEN.as_secs()
                ),
            ),
        ] {
            let off = Subscribers::none("Notifications are turned off on the serving machine.");
            let web = answering(&folder, plain().message(3, Some(5), off.working()));
            assert_eq!(run(&folder, json, &mut clock), (Ok(0), expected));
            let asked = format!(
                "{{\"build\":\"{}\",\"type\":\"hello\"}}\n{{\"type\":\"status\"}}\n",
                page::BUILD
            );
            assert_eq!(web.asked(), asked);
        }
    }

    /// C11: each address has who reads and who reaches it, as far as the
    /// web monitor knows, and the transport that reported it. A report that
    /// is no address is not served, so it is not named.
    #[test]
    fn an_address_says_who_reads_and_who_reaches_it() {
        let answer = serde_json::from_str(&served().message(0, None, none())).unwrap();
        let status = Status::said(&answer).unwrap();
        assert_eq!(answer["type"], "status");
        assert_eq!(
            status.text(ahead).split_once('\n').unwrap().1,
            "port: 7280\n  \
             http://localhost:7280\n  \
             https://web.example.com\n      \
             treat as readable by a third party · not known who can reach it\n  \
             https://box.example.net        transport tailscale\n      \
             read by your devices only · gated by the provider\n  \
             https://abc.example.net        transport tailscale\n      \
             read by Microsoft · open to anyone who knows it\n  \
             https://quiet.example.net        transport tailscale\n      \
             treat as readable by a third party · not known who can reach it\n\
             transport: tailscale\n\
             notifications: not offered. not in this test\n\
             0 of 16 web views · paired browsers not known: their file cannot be read\n"
        );
        let line: Value = serde_json::from_str(&status.line()).unwrap();
        assert_eq!(line["paired_browsers"], Value::Null);
        assert_eq!(
            line["addresses"][2],
            json!({
                "address": "https://box.example.net", "transport": "tailscale",
                "reads": "devices", "reach": "gated",
            })
        );
        assert_eq!(
            line["addresses"][3]["reads"],
            json!({ "provider": "Microsoft" })
        );
        assert_eq!(line["addresses"][3]["reach"], "open");
        assert_eq!(line["addresses"].as_array().unwrap().len(), 5);
    }

    /// PS5: what answers at the socket that a state file names is its web
    /// monitor only when it has that process ID and that start: another
    /// climon2 home's may be there after this one's was killed.
    #[test]
    fn another_homes_web_monitor_is_not_this_homes() {
        let folder = Folder::new();
        let mut clock = Stepping::by(Duration::ZERO);
        for another in [
            Running {
                pid: 1,
                ..stand_in()
            },
            Running {
                since: 5,
                ..stand_in()
            },
        ] {
            let facts = Facts::of(&another, &WebSettings::default(), &[]);
            let web = answering(&folder, facts.message(0, Some(0), none()));
            let none = (Ok(1), NONE.0.to_owned());
            assert_eq!(run(&folder, false, &mut clock), none);
            web.asked();
        }
    }

    /// WCMD-02 (C7): the command cannot tell, prints nothing and fails when
    /// the state file is damaged, when the web monitor does not answer
    /// within 5 seconds by the command's clock or answers what is no
    /// status, and when it is of another version, which is named.
    #[test]
    fn wcmd_02_what_cannot_be_told_fails_and_says_why() {
        let folder = Folder::new();
        let failed = |why: &str| (Err(why.to_owned()), String::new());

        let mut clock = Stepping::by(SECOND);
        let hello = json!({ "type": "hello", "build": page::BUILD, "version": "0.4.0" });
        let hello: &'static str = Box::leak(hello.to_string().into_boxed_str());
        let web = monitor(&folder, Box::leak(Box::new([hello])));
        assert_eq!(run(&folder, false, &mut clock), failed(UNANSWERED));
        // The start, and one reading for each second up to the fifth.
        assert_eq!((clock.read, clock.ended), (6, 4));
        web.asked();

        let web = answering(&folder, "{\"type\":\"status\",\"pid\":1}".to_owned());
        assert_eq!(run(&folder, true, &mut clock), failed(UNANSWERED));
        web.asked();

        let mut clock = Stepping::by(SECOND);
        let web = monitor(&folder, &[HELLO]);
        let version = format!(
            "the web monitor that runs is version \"0.4.0\" of climon2, and this command is \
             version \"{}\", so how it stands is not known. Stop that web monitor and start it \
             again",
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(run(&folder, false, &mut clock), failed(&version));
        web.asked();

        let file = folder.path().join("state.json");
        key_files::owner_only_file_anew(&file, "{");
        let damaged = format!(
            "cannot tell whether a web monitor runs: {}: the state file is damaged",
            file.display()
        );
        for json in [false, true] {
            assert_eq!(run(&folder, json, &mut clock), failed(&damaged));
        }
    }
}
