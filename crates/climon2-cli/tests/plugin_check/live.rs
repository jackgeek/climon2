//! KIT-04 in this process: `--live` on a screen the test reads and types
//! at, with a clock it moves. The plugin is the exact stand-in, a real
//! program, and says what the test tells it to.
use crate::support::{SECRET, Setup, exact, failures};
use climon2_cli::plugin::check::{
    Check, Findings, Verdict,
    live::{self, Console, Look, Run as Asked},
};
use climon2_plugin_host::{Role, TransportAddress};
use climon2_plugin_stand_in::{Behaviour, Defect, GiveUp, Resolve, Run, Start};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    collections::VecDeque,
    io::Read,
    net::{Ipv4Addr, TcpStream},
    time::Duration,
};

const BEGAN: Duration = Duration::from_secs(1000);
const SECOND: Duration = Duration::from_secs(1);
const HEADING: &str = "From the transport plugin foo, not from climon2:";
const STOPPING: &str = "Stopping it. Press Ctrl+C again to end it at once";

/// What the test does once the screen shows a text it waits for: it tells
/// the plugin something, moves the clock or types.
type Act<'a> = Box<dyn FnMut(&Run) -> Look + 'a>;

struct Screen<'a> {
    setup: &'a Setup,
    prompts: bool,
    shown: String,
    /// How much of what is shown an earlier step was for.
    seen: usize,
    steps: VecDeque<(&'a str, Act<'a>)>,
    give_up: GiveUp,
}

impl Console for Screen<'_> {
    fn prompts(&self) -> bool {
        self.prompts
    }

    fn look(&mut self, _wait: Duration) -> Look {
        self.give_up.unless_hung(&self.shown);
        let nothing = Look::Typed(Vec::new());
        let Some((awaited, _)) = self.steps.front() else {
            return nothing;
        };
        let Some(at) = self.shown[self.seen..].find(awaited) else {
            return nothing;
        };
        self.seen += at + awaited.len();
        let (_, mut act) = self.steps.pop_front().unwrap();
        act(&self.setup.stand_in.wait_for_run(1))
    }

    fn draw(&mut self, text: &str) {
        self.shown.push_str(text);
    }
}

/// One live run of the setup's plugin, and what is to happen in it.
struct Scene<'a> {
    setup: &'a Setup,
    role: Role,
    address: Option<&'a str>,
    prompts: bool,
    timed: bool,
    clock: &'a Cell<Duration>,
    steps: VecDeque<(&'a str, Act<'a>)>,
}

/// What it came to.
struct Seen {
    /// All that was shown after the lines that introduce the run.
    shown: String,
    introduced: String,
    findings: Findings,
    status: Option<u32>,
}

fn scene<'a>(setup: &'a Setup, role: Role, clock: &'a Cell<Duration>) -> Scene<'a> {
    clock.set(BEGAN);
    Scene {
        setup,
        role,
        address: None,
        prompts: true,
        timed: true,
        clock,
        steps: VecDeque::new(),
    }
}

impl<'a> Scene<'a> {
    fn about(mut self, address: &'a str) -> Self {
        self.address = Some(address);
        self
    }

    /// Once `awaited` is shown, the test does `act`.
    fn once(mut self, awaited: &'a str, mut act: impl FnMut(&Run) + 'a) -> Self {
        let act: Act = Box::new(move |run| {
            act(run);
            Look::Typed(Vec::new())
        });
        self.steps.push_back((awaited, act));
        self
    }

    /// Once `awaited` is shown, the user types `keys`.
    fn typing(mut self, awaited: &'a str, keys: &'a str) -> Self {
        let act: Act = Box::new(move |_| Look::Typed(keys.as_bytes().to_vec()));
        self.steps.push_back((awaited, act));
        self
    }

    /// Once `awaited` is shown, this ends the command.
    fn ended_by(mut self, awaited: &'a str, status: u32) -> Self {
        self.steps
            .push_back((awaited, Box::new(move |_| Look::Stop(status))));
        self
    }

    /// Runs it. What is not awaited to the end is a failed test.
    fn run(self) -> Seen {
        let address = self
            .address
            .map(|text| TransportAddress::read(text).unwrap());
        let asked = Asked {
            role: self.role,
            address,
            others: Vec::new(),
        };
        let mut screen = Screen {
            setup: self.setup,
            prompts: self.prompts,
            shown: String::new(),
            seen: 0,
            steps: self.steps,
            give_up: GiveUp::new(),
        };
        let (home, places) = self.setup.found();
        let name = climon2_core::plugin::PluginName::parse("foo").unwrap();
        let mut clock = || self.clock.get();
        let ended = live::live(
            &home,
            &places,
            &name,
            &asked,
            &mut screen,
            &mut clock,
            self.timed,
        );
        let ended = ended.unwrap();
        let awaited: Vec<&str> = screen.steps.iter().map(|(awaited, _)| *awaited).collect();
        assert!(
            awaited.is_empty(),
            "never shown: {awaited:?}\n{}",
            screen.shown
        );
        assert_eq!(self.setup.stand_in.left_running(), [""; 0]);
        self.setup.has_printed(&screen.shown);
        self.setup.has_printed(&ended.findings.to_string());
        let (introduced, shown) = screen.shown.split_once("\r\n\r\n").unwrap();
        Seen {
            introduced: introduced.trim_start().to_owned(),
            shown: shown.replace("\r\n", "\n"),
            findings: ended.findings,
            status: ended.status,
        }
    }
}

fn state(run: &Run, params: Value) {
    run.notify("state", &params);
}

fn up(run: &Run, addresses: Value) {
    state(run, json!({"state": "up", "addresses": addresses}));
}

fn request(run: &Run, id: u64, method: &str, params: Value) {
    run.send(&json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
}

/// What the host answered to the plugin's request `id`.
fn answered(setup: &Setup, id: u64) -> Value {
    let heard = setup.stand_in.wait_for_run(1).heard();
    let mut heard = heard.iter().map(|line| serde_json::from_str(line).unwrap());
    let answer = heard.find(|line: &Value| line["id"] == id && line["method"].is_null());
    answer.unwrap()
}

/// The checks that were made and held.
fn passed(findings: &Findings) -> Vec<Check> {
    let passed = findings
        .verdicts()
        .filter(|(_, verdict)| **verdict == Verdict::Passed);
    passed.map(|(check, _)| check).collect()
}

fn verdict(findings: &Findings, of: Check) -> &Verdict {
    findings
        .verdicts()
        .find(|(check, _)| *check == of)
        .unwrap()
        .1
}

/// The checks of a run in which all went well, without those of what its
/// plugin never sent.
const ALWAYS: [Check; 6] = [
    Check::LiveStart,
    Check::LiveOrder,
    Check::LiveMessages,
    Check::KeepsRunning,
    Check::LiveStop,
    Check::LiveLeftRunning,
];

fn held(seen: &Seen, more: &[Check]) {
    let mut expected = [&ALWAYS[..], more].concat();
    expected.sort();
    assert_eq!(passed(&seen.findings), expected, "{}", seen.findings);
    assert_eq!(failures(&seen.findings), []);
}

/// KIT-04 in the web role: a real `start` with the user's options and a port
/// only climon2 has, each prompt in the terminal, and every state and
/// address, two states in one write included.
#[test]
fn kit_04_the_web_role_shows_every_state_address_and_prompt() {
    let (setup, clock) = (Setup::installed(), Cell::default());
    setup.write_options(&format!("token = \"{SECRET}\"\n"));
    setup
        .stand_in
        .always(Behaviour::exact().knowing(&["token"]));
    let later = |seconds| clock.set(BEGAN + seconds * SECOND);
    let port = Cell::new(0);
    let seen = scene(&setup, Role::Web, &clock)
        .once("Started", |run| {
            let start = run.wait_for_message("start");
            assert_eq!(start["params"]["options"], json!({"token": SECRET}));
            port.set(start["params"]["port"].as_u64().unwrap());
            later(2);
            state(run, json!({"state": "sign-in-needed"}));
            let show = json!({"text": "Sign in.", "url": "https://a.example/x", "code": "AB-1"});
            request(run, 7, "show", show);
        })
        .typing("Enter Done  Esc Cancel", "\r")
        .once("\r\n", |run| {
            later(65);
            let message = "it is \"off\"\u{1b}[2J";
            let retrying =
                json!({"state": "retrying", "code": "provider-missing", "message": message});
            let retrying = json!({"jsonrpc": "2.0", "method": "state", "params": retrying});
            let starting =
                json!({"jsonrpc": "2.0", "method": "state", "params": {"state": "starting"}});
            run.say(format!("{retrying}\n{starting}\n").as_bytes());
        })
        .once("Starting", |run| {
            let facts =
                json!({"origin": "https://a.example", "reads": "devices", "reach": "gated"});
            up(run, json!([facts, {"origin": "https://b.example:8443"}]));
            let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port.get() as u16)).unwrap();
            // Nothing is said on it, so it ends only by being closed.
            std::thread::spawn(move || stream.read(&mut [0]));
        })
        .ended_by("b.example:8443", 130)
        .run();
    let port = port.get();
    assert_eq!(
        seen.introduced,
        format!(
            "Running it in the web role, with your options and its real provider. Press Ctrl+C to stop it.\r\n\
             It makes port {port} of this machine reachable. Only this command listens there, and it closes every connection."
        )
    );
    assert_eq!(
        seen.shown,
        format!(
            "  0:00  Started: it accepted your options\n  \
               0:02  Sign-in needed\n\
             {HEADING}\n  Sign in.\n  Open  https://a.example/x\n  Code  AB-1\nEnter Done  Esc Cancel\n  \
               1:05  Retrying: the program it drives is missing or too old; the plugin says \"it is 'off'[2J\"\n  \
               1:05  Starting\n  \
               1:05  Up\n          \
                       https://a.example  (read by your devices only, gated by the provider)\n          \
                       https://b.example:8443  (read by a third party, open to anyone)\n  \
               1:05  {STOPPING}\n"
        )
    );
    assert_eq!(answered(&setup, 7)["result"], json!({}));
    assert_eq!(seen.status, None, "Ctrl+C is how the run ends");
    held(&seen, &[Check::States, Check::Addresses, Check::Prompts]);
}

/// The port is climon2's own and leads nowhere: a connection to it is
/// closed with nothing said.
#[test]
fn kit_04_the_port_leads_nowhere() {
    let (setup, clock) = (Setup::installed(), Cell::default());
    let (closed, close) = std::sync::mpsc::channel();
    let ended = Cell::new(false);
    let mut scene = scene(&setup, Role::Web, &clock).once("Started", |run| {
        let start = run.wait_for_message("start");
        let port = start["params"]["port"].as_u64().unwrap();
        let address = (Ipv4Addr::LOCALHOST, u16::try_from(port).unwrap());
        let mut stream = TcpStream::connect(address).unwrap();
        let closed = closed.clone();
        std::thread::spawn(move || {
            // Closed, or reset: either way nothing was said.
            let said = stream.read(&mut [0]).unwrap_or(0);
            closed.send(said).unwrap();
        });
    });
    scene.prompts = true;
    let stops: Act = Box::new(|run| {
        let said =
            climon2_plugin_stand_in::wait_for("the connection to close", || close.try_recv().ok());
        assert_eq!(said, 0);
        ended.set(true);
        assert!(!run.gone());
        Look::Stop(130)
    });
    // The turns that close it come between the two steps.
    scene = scene.once("options", |run| state(run, json!({"state": "starting"})));
    scene = scene.once("Starting", |run| state(run, json!({"state": "starting"})));
    scene.steps.push_back(("Starting", stops));
    scene.run();
    assert!(ended.get());
}

/// KIT-04 at the relay end: both forms of address, and an `up` that has
/// none.
#[test]
fn kit_04_the_relay_end_shows_both_forms_of_address() {
    let (setup, clock) = (Setup::installed(), Cell::default());
    let seen = scene(&setup, Role::Relay, &clock)
        .once("Started", |run| {
            assert!(run.wait_for_message("start")["params"]["port"].is_u64());
            up(run, json!([]));
        })
        .once("it gave no address that can be used", |run| {
            up(
                run,
                json!([{"host": "::1", "port": 7420}, {"transport": "tunnel-7f3a.euw"}]),
            );
        })
        .ended_by("euw", 130)
        .run();
    assert!(seen.introduced.starts_with("Running it as the relay end, "));
    let shown = "  0:00  Up\n          it gave no address that can be used\n  \
                   0:00  Up\n          [::1]:7420\n          tunnel-7f3a.euw\n";
    assert!(seen.shown.contains(shown), "{}", seen.shown);
    held(&seen, &[Check::States, Check::Addresses]);
}

/// KIT-04 at the hub end: the address the user gave is asked about, and
/// again once the plugin says it is ready or up.
#[test]
fn kit_04_the_hub_end_resolves_the_address() {
    let (setup, clock) = (Setup::installed(), Cell::default());
    setup.stand_in.always(exact().resolving(Resolve::Silent));
    let refuse = |run: &Run, id: u64| {
        let error = json!({"code": -32000, "message": "wait", "data": {"code": "not-ready"}});
        run.send(&json!({"jsonrpc": "2.0", "id": id, "error": error}));
    };
    // The question numbered `id`: `hello` and `start` are 1 and 2.
    let question = |id: u64| {
        climon2_plugin_stand_in::wait_for("a question", || {
            let heard = setup.stand_in.wait_for_run(1).heard();
            let mut heard = heard.iter().map(|line| serde_json::from_str(line).unwrap());
            heard.find(|line: &Value| line["method"] == "resolve" && line["id"] == id)
        })
    };
    let seen = scene(&setup, Role::Hub, &clock)
        .about("my-pc:7222")
        .once("Started", |run| state(run, json!({"state": "starting"})))
        .once("Starting", |run| {
            let resolve = question(3);
            assert_eq!(resolve["params"]["address"], "my-pc:7222");
            assert_eq!(resolve["params"]["label"], "check");
            refuse(run, 3);
        })
        .once("\"wait\"", |run| state(run, json!({"state": "up"})))
        .once("Up", |run| state(run, json!({"state": "starting"})))
        .once("Starting", |run| {
            // Asked again, now that it is up.
            question(4);
            refuse(run, 4);
        })
        .once("\"wait\"", |run| run.notify("ready", &json!({})))
        .once("Ready", |run| state(run, json!({"state": "up"})))
        .once("Up", |run| {
            // And now that it is ready.
            question(5);
            let candidates =
                json!([{"host": "100.64.0.1", "port": 7222}, {"host": "b", "port": 1}]);
            let result = json!({"candidates": candidates});
            run.send(&json!({"jsonrpc": "2.0", "id": 5, "result": result}));
        })
        .ended_by("or b:1", 130);
    let seen = seen.run();
    assert!(seen.introduced.ends_with("Press Ctrl+C to stop it."));
    let refused = "Asked where my-pc:7222 is: not ready yet; the plugin says \"wait\"";
    assert_eq!(seen.shown.matches(refused).count(), 2, "{}", seen.shown);
    assert!(
        seen.shown
            .contains("Ready: it says a relay's address is worth asking about now")
    );
    let found = "Asked where my-pc:7222 is: dial 100.64.0.1:7222, or b:1";
    assert!(seen.shown.contains(found), "{}", seen.shown);
    held(&seen, &[Check::States, Check::Resolved]);
}

/// A run at the hub end with no address asks nothing and says how to.
#[test]
fn kit_04_the_hub_end_asks_nothing_without_an_address() {
    let (setup, clock) = (Setup::installed(), Cell::default());
    let seen = scene(&setup, Role::Hub, &clock)
        .once("Started", |run| up(run, json!([])))
        .once("Up", |run| run.notify("ready", &json!({})))
        .ended_by("Ready", 130)
        .run();
    let how = "To ask it where a relay is: --address <the relay's address>.";
    assert!(seen.introduced.ends_with(how), "{}", seen.introduced);
    let run = setup.stand_in.wait_for_run(1);
    assert!(!run.heard().iter().any(|line| line.contains("\"resolve\"")));
    assert!(
        !seen
            .findings
            .verdicts()
            .any(|(check, _)| check == Check::Resolved)
    );
    held(&seen, &[Check::States]);
}

/// What `answer` to the question of an address is judged as and shown as.
fn resolving(answer: Resolve) -> (Vec<Check>, Verdict, String) {
    let (setup, clock) = (Setup::installed(), Cell::default());
    setup.stand_in.always(exact().resolving(answer));
    let seen = scene(&setup, Role::Hub, &clock)
        .about("box:1")
        .ended_by("Asked where box:1 is: ", 130)
        .run();
    let line = seen.shown.split_once("box:1 is: ").unwrap().1;
    let line = line.lines().next().unwrap().to_owned();
    let verdict = verdict(&seen.findings, Check::Resolved).clone();
    (failures(&seen.findings), verdict, line)
}

#[test]
fn kit_04_an_answer_about_an_address_is_held_to_its_form() {
    let none = Verdict::Skipped("it gave no address");
    let unusable = "it reported an address climon2 cannot use";
    let (failed, verdict, line) = resolving(Resolve::Exact);
    assert_eq!((failed, verdict), (vec![], Verdict::Passed));
    assert_eq!(line, "dial box:1");
    let (failed, verdict, line) = resolving(Resolve::Candidates(json!([])));
    assert_eq!((failed, verdict), (vec![], none));
    assert_eq!(line, "it offers no address");
    let candidates = json!([{"host": "a b", "port": 1}, {"host": "b", "port": 2}]);
    let (failed, verdict, line) = resolving(Resolve::Candidates(candidates));
    assert_eq!(failed, [Check::Resolved]);
    assert_eq!(verdict, Verdict::Failed(unusable.to_owned()));
    assert_eq!(line, format!("dial b:2; {unusable}"));
}

/// An answer has 30 seconds, on the clock of the run, and any time at all
/// when no deadline is checked.
#[test]
fn kit_04_an_answer_about_an_address_has_thirty_seconds() {
    for (after, timed, late) in [
        (29_999, true, false),
        (30_000, true, true),
        (3_600_000, false, false),
    ] {
        let (setup, clock) = (Setup::installed(), Cell::default());
        setup.stand_in.always(exact().resolving(Resolve::Silent));
        let mut scene = scene(&setup, Role::Hub, &clock)
            .about("box:1")
            .once("Started", |run| state(run, json!({"state": "starting"})))
            .once("Starting", |run| {
                run.wait_for_message("resolve");
                clock.set(BEGAN + Duration::from_millis(after));
                state(run, json!({"state": "starting"}));
            })
            .once("Starting", |run| {
                run.offer(&json!([{"host": "a", "port": 1}]));
            })
            .ended_by("Asked where box:1 is: ", 130);
        scene.timed = timed;
        let seen = scene.run();
        let line = ["dial a:1", "no answer within 30 seconds"][usize::from(late)];
        assert!(seen.shown.contains(line), "{}", seen.shown);
        assert_eq!(
            failures(&seen.findings),
            [Check::Resolved][..usize::from(late)]
        );
        let untimed = Verdict::Skipped("the time is not checked with --no-deadlines");
        let stop = [untimed, Verdict::Passed][usize::from(timed)].clone();
        assert_eq!(*verdict(&seen.findings, Check::LiveStop), stop);
    }
}

/// Each thing out of form that the host passes over is shown, and is the
/// one failure.
#[test]
fn kit_04_what_is_out_of_form_is_shown_and_fails() {
    let origin = |at: u8| json!({"origin": format!("https://{at}.example")});
    let five: Vec<Value> = (0..5).map(origin).collect();
    let unknown = "It sent a `state` climon2 does not know, which changes nothing";
    let cases: [(Value, Check, &str, &str); 7] = [
        (
            json!({"state": "resting"}),
            Check::States,
            unknown,
            "a `state` that names none of them",
        ),
        (
            json!({}),
            Check::States,
            unknown,
            "a `state` that names none of them",
        ),
        (
            json!({"state": "failed"}),
            Check::States,
            "Failed: the plugin failed",
            "a `failed` with no code",
        ),
        (
            json!({"state": "failed", "code": "tired"}),
            Check::States,
            "Failed: the plugin failed",
            "a code that is not in the contract",
        ),
        (
            json!({"state": "retrying", "code": "tired"}),
            Check::States,
            "Retrying: the plugin failed",
            "a code that is not in the contract",
        ),
        (
            json!({"state": "up", "addresses": [{"origin": "http://a.example"}]}),
            Check::Addresses,
            "Up: it reported an address climon2 cannot use",
            "it reported an address climon2 cannot use",
        ),
        (
            json!({"state": "up", "addresses": five}),
            Check::Addresses,
            "https://3.example",
            "5 addresses",
        ),
    ];
    for (params, check, shown, why) in cases {
        let (setup, clock) = (Setup::installed(), Cell::default());
        let seen = scene(&setup, Role::Web, &clock)
            .once("Started", |run| state(run, params.clone()))
            .ended_by(shown, 130)
            .run();
        assert_eq!(failures(&seen.findings), [check], "{params}");
        assert_eq!(
            *verdict(&seen.findings, check),
            Verdict::Failed(why.to_owned())
        );
        assert!(!seen.shown.contains("tired"));
    }
}

/// A code beside a state that has none is ignored, as the contract says, and
/// so are the addresses a hub end gives.
#[test]
fn kit_04_what_the_contract_ignores_is_no_failure() {
    let (setup, clock) = (Setup::installed(), Cell::default());
    let addresses = json!([1, 2, 3, 4, 5]);
    let seen = scene(&setup, Role::Hub, &clock)
        .once("Started", |run| {
            state(
                run,
                json!({"state": "up", "code": "tired", "addresses": addresses}),
            );
        })
        .once("Up", |run| state(run, json!({"state": "retrying"})))
        .once("Retrying", |run| {
            state(run, json!({"state": "failed", "code": "internal"}))
        })
        .ended_by("Failed", 130)
        .run();
    held(&seen, &[Check::States]);
}

#[test]
fn kit_04_a_prompt_out_of_form_is_shown_as_refused_and_fails() {
    let (setup, clock) = (Setup::installed(), Cell::default());
    let why = "hidden must be true or false";
    let seen = scene(&setup, Role::Web, &clock)
        .once("Started", |run| {
            request(run, 5, "ask", json!({"text": "Who?"}))
        })
        .ended_by(why, 130)
        .run();
    let line = format!("It sent a prompt climon2 cannot show: {why}\n");
    assert!(seen.shown.contains(&line), "{}", seen.shown);
    assert_eq!(failures(&seen.findings), [Check::Prompts]);
    assert_eq!(answered(&setup, 5)["error"]["code"], -32602);
}

/// PRM-04 here: a state that comes while an answer is typed is written above
/// it. What was typed before a prompt answers nothing, a hidden answer is
/// never shown, and a prompt its plugin takes back says so.
#[test]
fn kit_04_a_prompt_stays_at_the_foot_of_the_screen() {
    let (setup, clock) = (Setup::installed(), Cell::default());
    let seen = scene(&setup, Role::Web, &clock)
        .once("Started", |run| {
            request(run, 5, "ask", json!({"text": "Token?", "hidden": true}));
        })
        .typing("", "too soon\r")
        .typing("Answer (hidden): ", SECRET)
        .once(&"•".repeat(SECRET.len()), |run| {
            state(run, json!({"state": "sign-in-needed"}))
        })
        .typing("•", "\r")
        .once("\r\n", |run| {
            request(run, 6, "ask", json!({"text": "Sure?", "hidden": false}));
        })
        .once("Answer: ", |run| run.notify("prompt-done", &json!({})))
        .once("no longer needs an answer", |run| {
            request(run, 7, "ask", json!({"text": "Really?", "hidden": false}));
        })
        .ended_by("Answer: ", 130)
        .run();
    let dots = "•".repeat(SECRET.len());
    assert_eq!(
        seen.shown,
        format!(
            "  0:00  Started: it accepted your options\n\
             {HEADING}\n  Token?\nAnswer (hidden): {dots}\n  \
               0:00  Sign-in needed\nAnswer (hidden): {dots}\n\
             {HEADING}\n  Sure?\nAnswer: \n\
             climon2: transport foo no longer needs an answer\n\
             {HEADING}\n  Really?\nAnswer: \n  \
               0:00  {STOPPING}\n"
        )
    );
    assert_eq!(answered(&setup, 5)["result"], json!({"answer": SECRET}));
    held(&seen, &[Check::States, Check::Prompts]);
}

/// With no terminal a prompt is answered `unsupported`, and the user is told
/// that they will see none.
#[test]
fn kit_04_with_no_terminal_a_prompt_is_unsupported() {
    let (setup, clock) = (Setup::installed(), Cell::default());
    let mut scene = scene(&setup, Role::Web, &clock)
        .once("Started", |run| {
            request(run, 5, "ask", json!({"text": "Who?", "hidden": false}));
            state(run, json!({"state": "sign-in-needed"}));
        })
        .ended_by("Sign-in needed", 143);
    scene.prompts = false;
    let seen = scene.run();
    let told = "There is no terminal here, so a question or a sign-in message of the plugin's is not shown.";
    assert!(seen.introduced.ends_with(told), "{}", seen.introduced);
    assert!(!seen.shown.contains("Who?"));
    assert_eq!(answered(&setup, 5)["error"]["data"]["code"], "unsupported");
    assert_eq!(seen.status, Some(143));
    held(&seen, &[Check::States]);
}

/// A plugin that refuses `start` ends the run, which says why in the words
/// every surface shows.
#[test]
fn kit_04_a_refused_start_is_shown_and_fails() {
    let (setup, clock) = (Setup::installed(), Cell::default());
    setup.write_options("regoin = 1\n");
    let seen = scene(&setup, Role::Web, &clock).run();
    let why = "its options in transport-foo.toml were not accepted; the plugin says \
               \"unknown option regoin\"";
    assert_eq!(seen.shown, format!("  0:00  Not loaded: {why}\n"));
    assert_eq!(failures(&seen.findings), [Check::LiveStart]);
    assert_eq!(
        *verdict(&seen.findings, Check::LiveStart),
        Verdict::Failed(why.to_owned())
    );
    let reached = [Check::LiveStop, Check::LiveLeftRunning];
    assert_eq!(passed(&seen.findings), reached);
    assert_eq!(seen.status, None);
}

/// A plugin that breaks the contract or goes away is shown and is not
/// started again.
#[test]
fn kit_04_a_plugin_that_ends_by_itself_ends_the_run() {
    type Case = (Behaviour, fn(&Run), Check, &'static str);
    let nothing: fn(&Run) = |_| {};
    let broke = "it broke the contract";
    let cases: [Case; 5] = [
        (
            exact(),
            Run::crash,
            Check::KeepsRunning,
            "Stopped by itself: it exited unexpectedly",
        ),
        (
            exact(),
            |run| run.say(b"oops\n"),
            Check::LiveMessages,
            "Stopped by itself: it broke the contract",
        ),
        (
            exact().with(Defect::StatesFirst),
            nothing,
            Check::LiveOrder,
            "Not loaded: it broke the contract",
        ),
        (
            exact().hello(climon2_plugin_stand_in::Hello::Raw(b"hi\n".to_vec())),
            nothing,
            Check::LiveMessages,
            "Not loaded: it broke the contract",
        ),
        (
            exact().start(Start::Exits),
            nothing,
            Check::LiveStart,
            "Not loaded: it exited unexpectedly",
        ),
    ];
    for (behaviour, act, check, shown) in cases {
        let (setup, clock) = (Setup::installed(), Cell::default());
        setup.stand_in.always(behaviour);
        let mut scene = scene(&setup, Role::Web, &clock);
        if shown.starts_with("Stopped") {
            scene = scene.once("Started", act);
        }
        let seen = scene.run();
        assert!(seen.shown.contains(shown), "{}", seen.shown);
        assert!(!seen.shown.contains(STOPPING));
        assert_eq!(failures(&seen.findings), [check], "{}", seen.findings);
        assert!(
            !passed(&seen.findings).contains(&Check::KeepsRunning),
            "{broke}"
        );
        assert_eq!(setup.stand_in.runs().len(), 1);
    }
}

/// A plugin that hangs at `stop` has 5 seconds, on the clock of the run. A
/// second Ctrl+C kills it at once, and says nothing of how it stops.
#[test]
fn kit_04_ctrl_c_leaves_nothing_running() {
    let (setup, clock) = (Setup::installed(), Cell::default());
    setup.stand_in.always(exact().with(Defect::HangsAtStop));
    let seen = scene(&setup, Role::Web, &clock)
        .ended_by("Started", 130)
        .once(STOPPING, |run| {
            run.wait_for_message("stop");
            clock.set(BEGAN + 5 * SECOND);
        })
        .run();
    assert_eq!(failures(&seen.findings), [Check::LiveStop]);
    let late = "it was still running after 5 seconds".to_owned();
    assert_eq!(
        *verdict(&seen.findings, Check::LiveStop),
        Verdict::Failed(late)
    );

    let (setup, clock) = (Setup::installed(), Cell::default());
    setup
        .stand_in
        .always(exact().with(Defect::HangsAtStop).with_child());
    let mut scene = scene(&setup, Role::Web, &clock)
        .ended_by("Started", 130)
        // The terminal closing is no second Ctrl+C.
        .ended_by(STOPPING, 129)
        .ended_by("", 130);
    scene.timed = false;
    let seen = scene.run();
    assert_eq!(failures(&seen.findings), []);
    let stop = verdict(&seen.findings, Check::LiveStop);
    assert_eq!(*stop, Verdict::Skipped("it was not left to stop by itself"));
}

/// What a plugin leaves behind is killed too, and fails.
#[test]
fn kit_04_a_process_left_behind_fails_and_is_killed() {
    let (setup, clock) = (Setup::installed(), Cell::default());
    setup.stand_in.always(exact().with(Defect::LeavesAProcess));
    let seen = scene(&setup, Role::Web, &clock)
        .once("Started", |run| {
            run.wait_for_child();
        })
        .ended_by("", 130)
        .run();
    assert_eq!(failures(&seen.findings), [Check::LiveLeftRunning]);
}

/// A plugin that goes away while it is asked about an address has answered
/// nothing: it is told of once, as what ended the run.
#[test]
fn kit_04_a_plugin_that_ends_while_it_is_asked_is_told_of_once() {
    let (setup, clock) = (Setup::installed(), Cell::default());
    setup.stand_in.always(exact().resolving(Resolve::Silent));
    let seen = scene(&setup, Role::Hub, &clock)
        .about("box:1")
        .once("Started", |run| state(run, json!({"state": "starting"})))
        .once("Starting", |run| {
            run.wait_for_message("resolve");
            run.crash();
        })
        .run();
    let shown = "  0:00  Started: it accepted your options\n  0:00  Starting\n  \
                   0:00  Stopped by itself: it exited unexpectedly\n";
    assert_eq!(seen.shown, shown);
    assert_eq!(failures(&seen.findings), [Check::KeepsRunning]);
    let none = Verdict::Skipped("it gave no address");
    assert_eq!(*verdict(&seen.findings, Check::Resolved), none);
}

/// What a plugin writes to its standard error is shown nowhere.
#[test]
fn kit_04_standard_error_is_not_shown() {
    let (setup, clock) = (Setup::installed(), Cell::default());
    let seen = scene(&setup, Role::Web, &clock)
        .once("Started", |run| {
            let number = run.complain(b"debug noise\n", 1);
            climon2_plugin_stand_in::wait_for("the complaint", || run.done(number).then_some(()));
            state(run, json!({"state": "starting"}));
        })
        .once("Starting", |run| state(run, json!({"state": "starting"})))
        .ended_by("Starting", 130)
        .run();
    assert!(!seen.shown.contains("noise"), "{}", seen.shown);
    held(&seen, &[Check::States]);
}
