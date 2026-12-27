//! climon2's own plugins, packaged: the Plugin layer of FP-01, FP-02,
//! FP-06, FP-07, OUT-01, TS-01, TS-02, TS-04, TS-05, TS-06, WPLG-08's
//! refusal and PLG-01's version folder. The host's real start code runs the executable a release
//! ships from a version folder, and only the provider's program is a
//! stand-in. The plugin runs on the system's
//! clock, so a test here waits for what it says and never for a time, and
//! bears an answer that comes too late: it finds a run of the provider's
//! program by its state and never by its number. The times are held to in
//! the plugin's own tests.
use crate::{
    host_gone::{HUB, Host},
    support::{Kept, PORT, Scenario, playing, sentence},
};
use climon2_platform::link_socket;
use climon2_plugin_host::{
    Address, Candidates, Event, Facts, HostPort, PromptKind, Reach, Reads, Reply, Report, Serving,
    Snapshot, Standing, Unresolved, WebAddress,
};
use climon2_plugin_stand_in::{EVERYTHING, wait_for};
use climon2_provider_stand_in::{Call, Program, ProviderStandIn, Script};
use serde_json::json;
use std::{
    env, fs,
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const ROLES: [Serving; 3] = [
    Serving::Web { port: PORT },
    Serving::Relay { port: PORT },
    Serving::Hub,
];

/// `tailscale` packaged, with a provider stand-in, and `options` in its
/// options file after the `program` that names the stand-in.
struct Tailscale {
    // Dropped before the scenario, which then finds nothing of it running.
    provider: ProviderStandIn,
    scenario: Scenario,
    executable: PathBuf,
}

impl Tailscale {
    fn new(options: &str) -> Self {
        let scenario = Scenario::new();
        let executable = scenario.package("tailscale");
        let provider = scenario.provider(Program::Tailscale);
        let program = provider.path().to_str().unwrap();
        let options = format!("program = '{program}'\n{options}");
        fs::write(scenario.home().join("transport-tailscale.toml"), options).unwrap();
        Self {
            provider,
            scenario,
            executable,
        }
    }

    /// The provider plays its version 1.104.2, and `status` when it is
    /// asked for its status from now on.
    fn plays(&self, status: &str) {
        self.provider.answer(&["version"], script("version"));
        self.provider.answer(&["status", "--json"], script(status));
    }

    /// The same, and `tailscale serve` and `tailscale funnel` serve.
    fn serves_with(&self, status: &str) {
        self.plays(status);
        self.provider.answer(&["serve"], script("serve-https"));
        self.provider.answer(&["funnel"], script("funnel"));
    }

    fn start(&self, serving: Serving) -> Kept {
        let snapshot = Snapshot::take(&self.scenario.layout());
        self.scenario.start_named("tailscale", &snapshot, serving)
    }

    /// Takes turns until the sentence its user reads begins with `begins`,
    /// and gives it whole.
    fn says(&self, plugin: &mut Kept, begins: &str) -> String {
        self.scenario.says(plugin, "tailscale", begins)
    }

    /// Takes turns until the plugin is up at the relay end or in the web
    /// role, and gives where it says the relay or the web monitor is reached.
    fn reached(&self, plugin: &mut Kept) -> Vec<Address> {
        let mut reached = None;
        self.scenario
            .until(plugin, "the port to be reached", |plugin, _| {
                if let Standing::Running(Report::Up(up)) = plugin.standing() {
                    assert!(!up.unusable);
                    reached = Some(up.addresses);
                }
                reached.is_some()
            });
        reached.unwrap()
    }

    /// Every run of the provider's program that was asked to serve.
    fn serves(&self) -> Vec<Vec<String>> {
        let calls = self.provider.calls().into_iter();
        let arguments = calls.map(|call| call.arguments().to_vec());
        let serves = |arguments: &Vec<String>| {
            ["version", "status"]
                .iter()
                .all(|read| arguments[0] != *read)
        };
        arguments.filter(serves).collect()
    }

    /// Takes turns until the plugin's prompt that waits, beside the state
    /// `Sign-in needed`, has the words `text` and the address `url`.
    fn prompted(&self, plugin: &mut Kept, text: &str, url: Option<&str>) {
        self.scenario.until(plugin, "the prompt", |plugin, _| {
            plugin.standing() == SIGN_IN_NEEDED && shows(plugin, text, url)
        });
    }

    /// The one sign-in that goes on.
    fn login(&self) -> Call {
        playing(&self.provider, LOGIN, 1).remove(0)
    }

    /// The candidates for `address` once Tailscale runs, as `host port`.
    /// Whenever a status came late the plugin answers `not-ready`, and is
    /// asked again.
    fn dialled(&self, plugin: &mut Kept, address: &str) -> Vec<String> {
        let mut asked = 0;
        let mut dialled = None;
        self.scenario
            .until(plugin, "the relay to be answered for", |plugin, events| {
                let answers: Vec<_> = events.iter().filter_map(answer).collect();
                match answers.last() {
                    Some(Ok(candidates)) => dialled = Some(candidates.clone()),
                    Some(Err(why)) => assert!(format!("{why:?}").contains("NotReady"), "{why:?}"),
                    None => {}
                }
                let up = matches!(plugin.standing(), Standing::Running(Report::Up(_)));
                if dialled.is_none() && up && answers.len() == asked {
                    asked += 1;
                    self.ask(plugin, address);
                }
                dialled.is_some()
            });
        let candidates = dialled.unwrap();
        assert!(!candidates.unusable);
        let shown = candidates.addresses.iter();
        shown
            .map(|to| format!("{} {}", to.host(), to.port()))
            .collect()
    }

    /// Why the plugin gives no candidates for `address`.
    fn refused(&self, plugin: &mut Kept, address: &str) -> String {
        self.ask(plugin, address);
        let events = self
            .scenario
            .until(plugin, "the relay to be refused", |_, events| {
                events.iter().any(|event| answer(event).is_some())
            });
        let refusal = events.iter().find_map(answer).unwrap();
        format!("{:?}", refusal.as_ref().expect_err("no relay is reached"))
    }

    /// Asks where the relay at `address` is, and no longer for an earlier
    /// one.
    fn ask(&self, plugin: &mut Kept, address: &str) {
        const RELAY: u64 = 7;
        let mut host = plugin.host().unwrap();
        host.release(RELAY);
        assert!(host.resolve(self.scenario.now, RELAY, address, "my box"));
    }
}

/// The answer to a question about a relay, if `event` is one.
fn answer(event: &Event) -> Option<&Result<Candidates, Unresolved>> {
    match event {
        Event::Resolved { answer, .. } => Some(answer),
        _ => None,
    }
}

/// Whether the plugin's prompt that waits has the words `text` and the
/// address `url`.
fn shows(plugin: &mut Kept, text: &str, url: Option<&str>) -> bool {
    let host = plugin.host().unwrap();
    let Some(prompt) = host.prompt() else {
        return false;
    };
    let heading = "From the transport plugin tailscale, not from climon2:";
    assert_eq!(prompt.heading(), heading);
    let PromptKind::Show {
        url: shown,
        code: None,
    } = prompt.kind()
    else {
        panic!("the prompt is {prompt:?}");
    };
    prompt.text() == text && shown.as_deref() == url
}

const SIGN_IN_NEEDED: Standing = Standing::Running(Report::SignInNeeded);

const LOGIN: &[&str] = &["login"];

/// The address the script `login` prints, and what the user reads above
/// it.
const ADDRESS: &str = "https://login.tailscale.com/a/1a2b3c4d5e6f";
const SIGN_IN: &str =
    "Sign in to Tailscale at this address to connect this machine to your tailnet.";

/// A script the plugin's own tests play too.
fn script(name: &str) -> Script {
    Script::read(&script_file(name))
}

fn script_file(name: &str) -> PathBuf {
    let packages = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
    let scripts = packages.join("climon2-transport-tailscale/tests/scripts");
    scripts.join(format!("{name}.json"))
}

/// The plugin serves every role and end its metadata file states: the host
/// accepts its `hello`, its acknowledgement and all it says, and it ends
/// when it is told to with no time passing.
#[test]
fn fp_01_the_packaged_plugin_is_loaded_in_every_role_and_end() {
    for serving in ROLES {
        let packaged = Tailscale::new("");
        packaged.serves_with("status-certified");
        let mut plugin = packaged.start(serving);
        match serving {
            Serving::Hub => packaged.scenario.ready(&mut plugin),
            _ => drop(packaged.reached(&mut plugin)),
        }
        packaged.scenario.runs_once(&packaged.executable);
        plugin.stop(packaged.scenario.now);
        packaged.scenario.finish(&mut plugin);
    }
}

#[test]
fn fp_02_the_users_options_are_accepted_and_an_unknown_one_is_named() {
    let packaged = Tailscale::new("https_port = 8443\nfunnel = true\n");
    packaged.serves_with("status-certified");
    let mut plugin = packaged.start(ROLES[0]);
    let both = on_the_web("https://my-laptop.tail0a1b2.ts.net:8443", Reach::Open);
    assert_eq!(packaged.reached(&mut plugin), both);
    plugin.stop(packaged.scenario.now);
    packaged.scenario.finish(&mut plugin);

    let port = "https_port must be a port number from 1 to 65535";
    for (options, says) in [
        ("funel = true\n", "unknown option funel"),
        ("funnel = \"yes\"\n", "funnel must be true or false"),
        ("funnel = \"true\"\n", "funnel must be true or false"),
        ("funnel = 1\n", "funnel must be true or false"),
        ("https_port = 0\n", port),
        ("https_port = 65536\n", port),
        ("https_port = \"443\"\n", port),
    ] {
        let packaged = Tailscale::new(options);
        let mut plugin = packaged.start(ROLES[0]);
        packaged.scenario.finish(&mut plugin);
        let expected = format!(
            "its options in transport-tailscale.toml were not accepted; \
             the plugin says \"{says}\""
        );
        assert_eq!(sentence(&plugin), expected);
        assert!(packaged.provider.calls().is_empty());
    }
}

/// The web monitor as a browser reaches it at `origin`, which the user's own
/// devices alone can read.
fn on_the_web(origin: &str, reach: Reach) -> Vec<Address> {
    let facts = Facts {
        reads: Some(Reads::Devices),
        reach: Some(reach),
    };
    vec![Address::Web(WebAddress::read(origin).unwrap(), facts)]
}

/// TS-01 and FP-06: with an options file that opens nothing, one foreground
/// `tailscale serve` over HTTPS leads to the web monitor's port on loopback,
/// and the facts say that the tailnet alone gets in. `https_port` moves it,
/// and `funnel = true` alone makes it `tailscale funnel`, which the facts
/// say is open. The address is the status's: the commands print another.
#[test]
fn ts_01_fp_06_the_web_monitor_is_served_to_the_tailnet_unless_funnel_is_true() {
    let origin = "https://my-laptop.tail0a1b2.ts.net";
    let at_8443 = "https://my-laptop.tail0a1b2.ts.net:8443";
    for (options, command, port, origin, reach) in [
        ("", "serve", 443, origin, Reach::Gated),
        ("funnel = false\n", "serve", 443, origin, Reach::Gated),
        ("https_port = 8443\n", "serve", 8443, at_8443, Reach::Gated),
        ("funnel = true\n", "funnel", 443, origin, Reach::Open),
    ] {
        let packaged = Tailscale::new(options);
        packaged.serves_with("status-certified");
        let mut plugin = packaged.start(Serving::Web { port: PORT });
        assert_eq!(packaged.reached(&mut plugin), on_the_web(origin, reach));
        assert!(plugin.host().unwrap().prompt().is_none());
        playing(&packaged.provider, &[command], 1);
        plugin.stop(packaged.scenario.now);
        packaged.scenario.finish(&mut plugin);
        playing(&packaged.provider, &[command], 0);
        let expected = [
            command,
            &format!("--https={port}"),
            &format!("http://127.0.0.1:{PORT}"),
        ];
        assert!(packaged.serves().iter().all(|serve| *serve == expected));
    }
}

/// TS-05, web role: the page that enables certificates is shown, and nothing
/// serves before a certificate name is in the status. Dismissed, the state
/// says the same; either way it serves once there is one.
#[test]
fn ts_05_the_web_role_asks_for_certificates_and_serves_once_there_are() {
    let says = "HTTPS certificates must be enabled for your tailnet before Tailscale can \
                serve the web monitor. This page says how.";
    let page = "https://tailscale.com/docs/how-to/set-up-https-certificates";
    for dismissed in [true, false] {
        let packaged = Tailscale::new("");
        packaged.serves_with("status-running");
        let mut plugin = packaged.start(Serving::Web { port: PORT });
        let scenario = &packaged.scenario;
        scenario.until(&mut plugin, "the prompt", |plugin, _| {
            shows(plugin, says, Some(page))
        });
        if dismissed {
            let mut host = plugin.host().unwrap();
            let number = host.prompt().unwrap().number();
            assert!(host.answer(number, Reply::Dismissed));
            let why = format!("its provider reported a fault; the plugin says \"{says} {page}\"");
            assert_eq!(packaged.says(&mut plugin, &why), why);
        }
        assert_eq!(packaged.serves(), [[""; 0]; 0]);
        packaged.plays("status-certified");
        let reached = on_the_web("https://my-laptop.tail0a1b2.ts.net", Reach::Gated);
        assert_eq!(packaged.reached(&mut plugin), reached);
        assert!(plugin.host().unwrap().prompt().is_none());
        playing(&packaged.provider, &["serve"], 1);
        plugin.stop(scenario.now);
        scenario.finish(&mut plugin);
        playing(&packaged.provider, &["serve"], 0);
        let serve = ["serve", "--https=443", &format!("http://127.0.0.1:{PORT}")];
        assert!(packaged.serves().iter().all(|run| *run == serve));
    }
}

/// What the user reads when Tailscale does not let them serve a port. Windows
/// has no operator to set, and there it is Tailscale's own line.
const DENIED: &str = if cfg!(windows) {
    "Tailscale did not serve the port: \
     sending serve config: Access denied: serve config denied"
} else {
    "Tailscale does not let this user serve a port. \
     Run once: sudo tailscale set --operator=$USER"
};

/// TS-06: each refusal as its user reads it. A tailnet that does not allow
/// Funnel is served in no other way.
#[test]
fn ts_06_each_refusal_is_a_sentence_and_opens_nothing() {
    let taken = "Tailscale did not serve the port: sending serve config: updating config: \
                 listener already exists for port 443";
    let forbidden = "Your tailnet's policy does not let this machine use Funnel, which the \
                     option funnel = true asks for. See https://tailscale.com/s/no-funnel";
    let certified = "status-certified";
    for (options, status, serve, says, command) in [
        ("", certified, "serve-denied", DENIED, Some("serve")),
        ("", certified, "serve-https-taken", taken, Some("serve")),
        (
            "funnel = true\n",
            certified,
            "serve-denied",
            DENIED,
            Some("funnel"),
        ),
        (
            "funnel = true\n",
            "status-certified-no-funnel",
            "funnel",
            forbidden,
            None,
        ),
    ] {
        let packaged = Tailscale::new(options);
        packaged.plays(status);
        for command in ["serve", "funnel"] {
            packaged.provider.answer(&[command], script(serve));
        }
        let mut plugin = packaged.start(Serving::Web { port: PORT });
        let why = format!("its provider reported a fault; the plugin says \"{says}\"");
        assert_eq!(packaged.says(&mut plugin, &why), why);
        plugin.stop(packaged.scenario.now);
        packaged.scenario.finish(&mut plugin);
        let mut commands: Vec<_> = packaged
            .serves()
            .into_iter()
            .map(|run| run[0].clone())
            .collect();
        commands.dedup();
        assert_eq!(commands, Vec::from_iter(command));
    }
}

/// WPLG-08: another Windows user holds Tailscale, before the plugin asks for
/// its status or only once it serves. The user reads Tailscale's own line,
/// which says who, and nothing of an operator to set, in every role. It goes
/// on by itself when Tailscale is free.
#[test]
fn wplg_08_tailscale_held_by_another_windows_user_is_told_in_its_own_words() {
    let held = "401 Unauthorized: Tailscale already in use by MY-PC\\alice, pid 4321";
    let reported =
        |says: &str| format!("its provider reported a fault; the plugin says \"{says}\"");
    let status = reported(&format!(
        "Tailscale did not answer: failed to connect to local tailscaled (which appears \
         to be running as tailscaled.exe, pid 1234). Got error: {held}"
    ));
    let serve = reported(&format!(
        "Tailscale did not serve the port: \
         error getting serve config: getting serve config: {held}"
    ));
    for serving in ROLES {
        let packaged = Tailscale::new("");
        packaged.serves_with("status-in-use");
        packaged.provider.answer(&["serve"], script("serve-in-use"));
        let mut plugin = packaged.start(serving);
        assert_eq!(packaged.says(&mut plugin, &status), status);
        assert!(plugin.host().unwrap().prompt().is_none());
        packaged.plays("status-certified");
        if serving == Serving::Hub {
            packaged.scenario.ready(&mut plugin);
        } else {
            assert_eq!(packaged.says(&mut plugin, &serve), serve);
            packaged.serves_with("status-certified");
            packaged.reached(&mut plugin);
        }
        plugin.stop(packaged.scenario.now);
        packaged.scenario.finish(&mut plugin);
    }
}

/// TS-03: a machine of the tailnet comes back as its addresses, IPv4 first,
/// with MagicDNS off, and any other host as it is. No relay is answered for
/// while Tailscale is stopped, `ready` follows when it runs, and nothing the
/// plugin runs forwards anything.
#[test]
fn ts_03_the_hub_end_resolves_a_machine_of_the_tailnet_once_tailscale_runs() {
    let packaged = Tailscale::new("");
    packaged.plays("status-stopped");
    let mut plugin = packaged.start(Serving::Hub);
    let stopped = "its provider reported a fault; \
                   the plugin says \"Tailscale is turned off on this machine; \
                   turn it on in its app or with: tailscale up\"";
    assert_eq!(packaged.says(&mut plugin, stopped), stopped);
    let my_pc = "my-pc.tail0a1b2.ts.net:7222";
    let refused = packaged.refused(&mut plugin, my_pc);
    assert!(refused.contains("NotReady"), "{refused}");

    packaged.plays("status-running-no-magicdns");
    packaged.scenario.ready(&mut plugin);
    let addresses = ["100.64.0.7 7222", "fd7a:115c:a1e0::7 7222"];
    assert_eq!(packaged.dialled(&mut plugin, my_pc), addresses);
    let elsewhere = packaged.dialled(&mut plugin, "relay.example:7420");
    assert_eq!(elsewhere, ["relay.example 7420"]);
    plugin.stop(packaged.scenario.now);
    packaged.scenario.finish(&mut plugin);
    for call in packaged.provider.calls() {
        let arguments = call.arguments();
        let reads = [&["version"][..], &["status", "--json"]];
        assert!(reads.iter().any(|read| arguments == *read), "{arguments:?}");
    }
}

/// A relay on `port` as its hub dials it through the tailnet: this
/// machine's name in the scripted status, and the port.
fn in_the_tailnet(port: u16) -> Vec<Address> {
    let place = json!({"host": "my-laptop.tail0a1b2.ts.net", "port": port});
    vec![Address::Dial(HostPort::read(&place).unwrap())]
}

/// TS-02, TS-05 and FP-06: a relay on loopback is forwarded on the same port
/// of the tailnet by one `tailscale serve` in the foreground, which nothing
/// opens wider, and which ends with the plugin. With `funnel = true` it is
/// the same. The scripted tailnet has no HTTPS certificates, and the user is
/// prompted for nothing.
#[test]
fn ts_02_a_relay_on_loopback_is_forwarded_on_the_tailnet_alone() {
    for options in ["", "funnel = true\nhttps_port = 8443\n"] {
        let relay = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = relay.local_addr().unwrap().port();
        let packaged = Tailscale::new(options);
        packaged.plays("status-running");
        packaged.provider.answer(&["serve"], script("serve"));
        let mut plugin = packaged.start(Serving::Relay { port });
        assert_eq!(packaged.reached(&mut plugin), in_the_tailnet(port));
        assert!(plugin.host().unwrap().prompt().is_none());
        playing(&packaged.provider, &["serve"], 1);
        plugin.stop(packaged.scenario.now);
        packaged.scenario.finish(&mut plugin);
        playing(&packaged.provider, &["serve"], 0);
        let forward = [
            "serve",
            &format!("--tcp={port}"),
            &format!("tcp://127.0.0.1:{port}"),
        ];
        assert!(packaged.serves().iter().all(|serve| *serve == forward));
    }
}

/// TS-02: a relay that listens at the machine's tailnet address, or at every
/// address, is reported and nothing is started for it. The scripted machine
/// has this one's own address in the tailnet, so that a relay can listen
/// there.
#[test]
fn ts_02_a_relay_in_the_tailnet_itself_is_reported_and_not_forwarded() {
    let running = fs::read_to_string(script_file("status-running")).unwrap();
    let here = running.replace("100.64.0.5", "127.0.0.1");
    assert_ne!(here, running);
    for listens in ["127.0.0.1:0", "0.0.0.0:0"] {
        // Bound as the relay binds it.
        let relay = link_socket::listen(listens.parse().unwrap()).unwrap();
        let port = relay.local_address().unwrap().port();
        let packaged = Tailscale::new("funnel = true\n");
        packaged.plays("status-running");
        let status = Script::parse(&here).unwrap();
        packaged.provider.answer(&["status", "--json"], status);
        let mut plugin = packaged.start(Serving::Relay { port });
        assert_eq!(packaged.reached(&mut plugin), in_the_tailnet(port));
        assert!(plugin.host().unwrap().prompt().is_none());
        plugin.stop(packaged.scenario.now);
        packaged.scenario.finish(&mut plugin);
        assert_eq!(packaged.serves(), [[""; 0]; 0]);
    }
}

/// TS-06's first refusal, at the relay end: the sentence its user reads.
#[test]
fn a_refused_forward_says_what_its_user_can_do() {
    let packaged = Tailscale::new("");
    packaged.plays("status-running");
    packaged.provider.answer(&["serve"], script("serve-denied"));
    let mut plugin = packaged.start(Serving::Relay { port: PORT });
    let refused = format!("its provider reported a fault; the plugin says \"{DENIED}\"");
    assert_eq!(packaged.says(&mut plugin, &refused), refused);
    plugin.stop(packaged.scenario.now);
    packaged.scenario.finish(&mut plugin);
}

/// TS-04: the states follow the scripted status, the sign-in address
/// reaches the user as a prompt of the host's and is withdrawn when the
/// login completes, and the plugin never turns Tailscale on or off. The
/// host shows no message beside `Sign-in needed`: the prompt says why.
#[test]
fn ts_04_a_signed_out_machine_is_signed_in_through_a_prompt() {
    let packaged = Tailscale::new("");
    packaged.plays("status-running");
    packaged.provider.answer(LOGIN, script("login"));
    let mut plugin = packaged.start(Serving::Hub);
    packaged.scenario.ready(&mut plugin);

    packaged.plays("status-needs-login");
    packaged.prompted(&mut plugin, SIGN_IN, Some(ADDRESS));
    assert_eq!(packaged.login().arguments(), LOGIN);

    // An expired key: the sign-in ends, none is run for it, and the state
    // stays.
    packaged.plays("status-expired-key");
    let scenario = &packaged.scenario;
    scenario.until(&mut plugin, "the prompt to go", |plugin, _| {
        let prompts = plugin.host().unwrap().prompt().is_some();
        !prompts && plugin.standing() == SIGN_IN_NEEDED
    });
    playing(&packaged.provider, LOGIN, 0);

    packaged.plays("status-needs-approval");
    let waits =
        "Tailscale is waiting for an administrator of your tailnet to approve this machine.";
    packaged.prompted(&mut plugin, waits, None);

    packaged.plays("status-stopped");
    let begins = "its provider reported a fault; the plugin says \"Tailscale ";
    let stopped = format!("{begins}is turned off on this machine");
    packaged.says(&mut plugin, &stopped);
    assert!(plugin.host().unwrap().prompt().is_none());
    packaged.plays("status-no-service");
    packaged.says(&mut plugin, &format!("{begins}did not answer: "));

    // Signed out again, and this time the login completes.
    packaged.plays("status-needs-login");
    packaged.prompted(&mut plugin, SIGN_IN, Some(ADDRESS));
    let login = packaged.login();
    login.release("signed-in");
    login.wait_for_end();
    packaged.plays("status-running");
    scenario.ready(&mut plugin);
    assert!(plugin.host().unwrap().prompt().is_none());

    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);
    for call in packaged.provider.calls() {
        let arguments = call.arguments();
        let known = [&["version"][..], &["status", "--json"], LOGIN];
        assert!(
            known.iter().any(|known| arguments == *known),
            "{arguments:?}"
        );
    }
}

/// FP-07: two plugins run for one home and wait for the same sign-in.
/// The login is completed through one; the other notices, withdraws its
/// prompt and ends the sign-in it had started. A sign-in that is still
/// going on when its plugin is stopped ends with it.
#[test]
fn fp_07_two_instances_for_one_home_and_a_sign_in_completed_by_one() {
    let packaged = Tailscale::new("");
    packaged.plays("status-needs-login");
    packaged.provider.answer(LOGIN, script("login"));
    let mut plugins = [(); 2].map(|()| packaged.start(Serving::Hub));
    for plugin in &mut plugins {
        packaged.prompted(plugin, SIGN_IN, Some(ADDRESS));
    }
    let login = playing(&packaged.provider, LOGIN, 2).remove(0);
    login.release("signed-in");
    login.wait_for_end();
    packaged.plays("status-running");
    let scenario = &packaged.scenario;
    for plugin in &mut plugins {
        scenario.ready(plugin);
        assert!(plugin.host().unwrap().prompt().is_none());
    }
    playing(&packaged.provider, LOGIN, 0);

    // Signed out again: each starts a sign-in, which ends with its plugin.
    packaged.plays("status-needs-login");
    for plugin in &mut plugins {
        packaged.prompted(plugin, SIGN_IN, Some(ADDRESS));
    }
    // Which sign-in is whose is not known: both go on until either stops.
    playing(&packaged.provider, LOGIN, 2);
    for plugin in &mut plugins {
        plugin.stop(scenario.now);
        scenario.finish(plugin);
    }
    for login in packaged.provider.calls() {
        login.wait_for_end();
    }
}

/// FP-04, but for the 60 seconds, which are the plugin's own tests': the
/// sentence the user reads.
#[test]
fn fp_04_a_program_that_is_too_old_is_told_with_what_to_do() {
    let packaged = Tailscale::new("");
    packaged.plays("status-running");
    let old = script("version-too-old");
    packaged.provider.answer(&["version"], old);
    let mut plugin = packaged.start(Serving::Hub);
    let begins = "the program it drives is missing or too old; \
                  the plugin says \"tailscale is version 1.104.1, older than 1.104.2; install";
    let why = packaged.says(&mut plugin, begins);
    assert!(why.contains("set the option program"), "{why}");
    let refused = packaged.refused(&mut plugin, "my-pc:7222");
    assert!(refused.contains("NotReady"), "{refused}");
    plugin.stop(packaged.scenario.now);
    packaged.scenario.finish(&mut plugin);
}

/// FP-05: a plugin whose options name no program finds the one on `PATH`,
/// and never the one in its working directory, which is the home. Its host
/// is then killed while the program runs, and both are gone.
#[test]
fn fp_05_the_program_is_found_on_path_and_ends_with_a_host_that_is_killed() {
    let packaged = Tailscale::new("");
    let scenario = &packaged.scenario;
    fs::remove_file(scenario.home().join("transport-tailscale.toml")).unwrap();
    let decoy = ProviderStandIn::install(Program::Tailscale, &scenario.home());
    packaged.plays("status-running");
    let hangs = r#"{"program": "tailscale", "source": {"by-hand": "a hung program"},
        "run": [], "then": "stays"}"#;
    let status = &["status", "--json"];
    let provider = &packaged.provider;
    provider.answer(status, Script::parse(hangs).unwrap());
    let mut command = Host::command(scenario, &["tailscale"]);
    let path = [PathBuf::from("."), scenario.elsewhere()];
    command
        .env("PATH", env::join_paths(path).unwrap())
        .env(HUB, "1");
    let host = Host::start(command);
    let call = provider.wait_for_call(status, 1);
    host.kill();
    call.wait_for_end();
    wait_for("the plugin to be gone", || {
        scenario.processes().is_empty().then_some(())
    });
    assert!(decoy.calls().is_empty());
}

/// OUT-01: the installed files run as nobody but their user.
#[cfg(unix)]
#[test]
fn out_01_the_installed_plugin_is_not_privileged() {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    let packaged = Tailscale::new("");
    let ours = fs::metadata(packaged.scenario.home()).unwrap().uid();
    for entry in fs::read_dir(packaged.scenario.version()).unwrap() {
        let metadata = entry.unwrap().metadata().unwrap();
        assert_eq!(metadata.permissions().mode() & 0o7022, 0);
        assert_eq!(metadata.uid(), ours);
    }
}

/// OUT-01: the program run by hand starts no provider, on `PATH` or anywhere.
#[test]
fn out_01_the_installed_plugin_does_nothing_by_hand() {
    let packaged = Tailscale::new("");
    let about = "climon2-transport-tailscale is a climon2 transport plugin: climon2 starts it.\n";
    for (arguments, said) in [(&[][..], about), (&["login"], about), (&["serve"], "")] {
        let output = Command::new(&packaged.executable)
            .args(arguments)
            .env("PATH", packaged.scenario.elsewhere())
            .stdin(Stdio::null())
            .output()
            .unwrap();
        assert_eq!(String::from_utf8(output.stdout).unwrap(), said);
        assert!(output.stderr.is_empty());
    }
    assert!(packaged.provider.calls().is_empty());
}

/// PLG-01: a file with the reserved name in the home's `plugins` folder is
/// never run, with the plugin in the version folder and without it.
#[test]
fn plg_01_a_reserved_name_is_run_from_the_version_folder_alone() {
    let packaged = Tailscale::new("");
    let scenario = &packaged.scenario;
    let plugins = scenario.plugins();
    scenario.stand_in.install(&plugins, "tailscale", EVERYTHING);
    packaged.serves_with("status-certified");
    let mut plugin = packaged.start(ROLES[0]);
    packaged.reached(&mut plugin);
    plugin.stop(scenario.now);
    scenario.finish(&mut plugin);

    fs::remove_file(&packaged.executable).unwrap();
    let plugin = packaged.start(ROLES[0]);
    assert_eq!(sentence(&plugin), "not installed");
    assert!(scenario.never_started());
}

/// Its host is killed and can say nothing: the plugin sees its input close
/// and is gone, on every system.
#[test]
fn a_packaged_plugin_ends_with_a_host_that_is_killed() {
    let packaged = Tailscale::new("");
    let host = Host::start(Host::command(&packaged.scenario, &["tailscale"]));
    assert_eq!(host.said, ["tailscale: loaded"]);
    packaged.scenario.runs_once(&packaged.executable);
    host.kill();
    wait_for("the plugin to be gone", || {
        packaged.scenario.processes().is_empty().then_some(())
    });
}
