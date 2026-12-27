//! #2401 (spec #2370, Link role; ADR 0028) at the Pair and Fault layers:
//! each packaged monitor owns its plugin processes, and no plugin costs an
//! established link. The plugins are the plugin stand-in as a real
//! program, exact or crashing, and the link is made silent by the on-path
//! proxy. The restart delays are those of WIRE-12, on the links' clock,
//! which stands still; a release archive has no such clock, and there they
//! run out in real time.
use super::*;
use climon2_platform::plugin_process::ENDS_WITH_HOST;
use climon2_plugin_stand_in::Stop;
use nix::{
    sys::signal::{Signal, kill},
    unistd::Pid,
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use support::pair::{disconnect, logged, pair_piped, times};

/// How long a silent link is kept, in milliseconds.
const SILENCE: u64 = 15_000;

impl Paired {
    /// One more relay the hub is paired with, which it knows as `oak`.
    fn oak(&self) -> RelayHome {
        let mut relay = self.still.relay();
        let pin = relay.mint();
        let address = relay.listen().to_string();
        let output = pair_piped(&self.hub, &address, &format!("{pin}\n"), &[]);
        assert_eq!(output.status.code(), Some(0), "{output:?}");
        rename(&self.hub, &["yak", "oak"]);
        relay
    }

    /// Writes that the relay at `index` is reached through `plugin`.
    fn through(&self, index: usize, plugin: &str) {
        self.edited(index, |record| record["transport"] = Value::from(plugin));
    }

    /// Installs the stand-in as `name` too.
    fn installs(&self, name: &str) {
        let plugins = self.hub.isolation.climon2_home().join("plugins");
        self.stand_in.install(&plugins, name, EVERYTHING);
    }

    /// Every run so far of the plugin `name`, the oldest first.
    fn runs(&self, name: &str) -> Vec<Run> {
        let file = format!("climon2-transport-{name}");
        let named = |run: &Run| run.started().program.ends_with(&file);
        let runs = self.stand_in.runs().into_iter();
        runs.filter(named).collect()
    }

    /// The first `count` runs of the plugin `name`, waited for.
    fn wait_for_runs(&self, name: &str, count: usize) -> Vec<Run> {
        give_up::wait_for(&format!("{count} runs of {name}"), || {
            let runs = self.runs(name);
            (runs.len() >= count).then_some(runs)
        })
    }

    /// Waits until the hub's log says that a plugin crashed for the
    /// `count`th time, then moves the links' clock, which stands at `at`,
    /// past its restart `delay`: a millisecond short of it nothing is
    /// started. Gives where the clock stands then. In a release archive
    /// real time passes instead.
    fn restarts(&self, name: &str, count: usize, at: u64, delay: u64) -> u64 {
        says(&self.hub, "monitor", "transport plugin crashed", count);
        let Some(clock) = self.still.monitor_clock() else {
            self.wait_for_runs(name, count + 1);
            return at;
        };
        let short = at + delay - 1;
        clock.set(short);
        let kept = format!("test hook: plugin wait kept at {short} ms on a clock standing still");
        says(&self.hub, "monitor", &kept, 1);
        assert_eq!(self.runs(name).len(), count, "{delay} ms");
        clock.set(at + delay);
        self.wait_for_runs(name, count + 1);
        at + delay
    }

    /// The hub's one link to `yak` is the one it first made.
    fn never_lost(&self) {
        assert_eq!(times(&self.hub, "monitor", "relay link ended"), 0);
        assert_eq!(times(&self.hub, "monitor", "relay linked"), 1);
    }
}

/// The messages of `method` that `run` has read so far.
fn told(run: &Run, method: &str) -> Vec<Value> {
    let lines = run.heard();
    let messages = lines
        .iter()
        .filter_map(|line| serde_json::from_str(line).ok());
    messages
        .filter(|message: &Value| message["method"] == method)
        .collect()
}

/// The handle `run` was first asked by for the relay `label`.
fn handle(run: &Run, label: &str) -> Value {
    let asked = resolves(run);
    let of = asked.iter().find(|asked| asked["params"]["label"] == label);
    of.expect("it was asked")["params"]["relay"].clone()
}

/// TLK-02 at the Pair layer (R2): a plugin that crashes while it is asked
/// contributes nothing, and the hub dials the stored address there and
/// then, a host and a port.
#[test]
fn tlk_02_a_plugin_that_crashes_when_asked_contributes_nothing() {
    let paired = Paired::new();
    let proxy = Proxy::faithful(paired.relay.listen());
    paired.through_foo_at(&proxy.address().to_string());
    let silent = Behaviour::exact().resolving(Resolve::Silent);
    paired.stand_in.next(silent);
    let mut monitor = paired.monitor();
    let run = paired.stand_in.wait_for_run(1);
    asked(&run, 1);
    assert_eq!(proxy.accepted(), Vec::<usize>::new());
    run.crash();
    paired.linked(&mut monitor);
    assert_eq!(proxy.accepted().len(), 1);
    drop(proxy);
    paired.finish(monitor);
}

/// TLK-09 at the Pair layer (O5, O7): two monitors of one home, each with
/// its own process of a plugin that two relays share. A disconnected
/// relay's path is released at both, and the plugin stays for the other
/// relay. That relay, its link lost, is moved to another transport: it is
/// asked about there, and the plugin it left, which nothing uses, is
/// stopped. A monitor that exits stops its own process alone.
#[test]
fn tlk_09_two_monitors_of_a_home_each_own_a_process_of_a_plugin() {
    let paired = Paired::new();
    let mut oak = paired.oak();
    paired.installs("bar");
    paired.through(0, "foo");
    paired.through(1, "foo");
    let mut monitors = [paired.monitor(), paired.monitor()];
    for monitor in &mut monitors {
        lists(
            monitor,
            &[&["Idle", "oak", RELAYED], &["Idle", "yak", RELAYED]],
        );
    }
    let foo = paired.wait_for_runs("foo", 2);
    for run in &foo {
        asked(run, 2);
        assert_eq!(told(run, "release"), Vec::<Value>::new());
    }
    assert_eq!(paired.runs("foo").len(), 2);
    assert_eq!(paired.runs("bar").len(), 0, "a plugin nobody uses");

    disconnect(&paired.hub, 0, true);
    for run in &foo {
        let released = run.wait_for_message("release");
        assert_eq!(released["params"]["relay"], handle(run, "yak"));
        assert_eq!(told(run, "stop"), Vec::<Value>::new());
        assert!(!run.gone());
    }

    // The link store's change ends each monitor's wait to dial again.
    oak.kill();
    for monitor in &mut monitors {
        lists(
            monitor,
            &[
                &["Link lost", "oak", RELAYED],
                &["Disconnected", "yak", RELAYED],
            ],
        );
    }
    paired.through(1, "bar");
    let bar = paired.wait_for_runs("bar", 2);
    for run in &bar {
        asked(run, 1);
    }
    for run in &foo {
        run.wait_until_gone();
        let released = told(run, "release");
        let handles: Vec<_> = released
            .iter()
            .map(|told| &told["params"]["relay"])
            .collect();
        assert_eq!(handles, [&handle(run, "yak"), &handle(run, "oak")]);
        assert_eq!(told(run, "stop").len(), 1);
    }

    let [first, second] = monitors;
    leave(first);
    give_up::wait_for("one monitor's plugin to end", || {
        bar.iter().any(Run::gone).then_some(())
    });
    assert_eq!(bar.iter().filter(|run| run.gone()).count(), 1);
    oak.start_again();
    oak.stop();
    assert_eq!(paired.runs("bar").len(), 2);
    paired.finish(second);
}

/// TLK-10 at the Pair and Fault layers (O8): linked through a plugin's
/// candidate, the link stays up while the plugin reports `failed`, breaks
/// the contract, and crashes, and is started again each time. Each new
/// process is asked nothing. The link then ends by its own rule alone:
/// the proxy goes silent, and 15 seconds on the links' clock after it last
/// heard the relay, and not a millisecond sooner, the hub loses it. Only
/// the redial after that asks the plugin again.
#[test]
fn tlk_10_a_link_outlives_its_plugin_and_ends_only_by_its_own_silence() {
    let paired = Paired::new();
    let silent = Arc::new(AtomicBool::new(false));
    let muted = Arc::clone(&silent);
    let proxy = Proxy::tampering(paired.relay.listen(), move |chunk, bytes| {
        if chunk.connection == 0 && muted.load(Ordering::SeqCst) {
            return Vec::new();
        }
        bytes.to_vec()
    });
    paired.through_foo_at(TRANSPORT_ADDRESS);
    let offers = candidates(&[proxy.address().to_string()]);
    for _ in 0..3 {
        let resolve = Resolve::Candidates(offers.clone());
        paired.stand_in.next(Behaviour::exact().resolving(resolve));
    }
    let mut monitor = paired.monitor();
    paired.linked(&mut monitor);

    let run = paired.stand_in.wait_for_run(1);
    run.notify("state", &json!({"state": "failed", "code": "internal"}));
    run.say(b"no message of the contract\n");
    run.wait_until_gone();
    let at = paired.restarts("foo", 1, 0, 1_000);
    let run = paired.stand_in.wait_for_run(2);
    run.wait_for_message("start");
    run.crash();
    let at = paired.restarts("foo", 2, at, 2_000);
    let run = paired.stand_in.wait_for_run(3);
    run.wait_for_message("start");
    paired.linked(&mut monitor);
    paired.never_lost();

    silent.store(true, Ordering::SeqCst);
    let at = lost_by_silence(&paired, at);
    lists(&mut monitor, &[&["Link lost", "yak", RELAYED]]);
    assert_eq!(resolves(&run), Vec::<Value>::new());
    if let Some(clock) = paired.still.monitor_clock() {
        let waits = format!("test hook: redial wait kept at {at} ms on a clock standing still");
        says(&paired.hub, "monitor", &waits, 1);
        clock.set(at + 5_000);
    }
    paired.linked(&mut monitor);
    assert_eq!(resolves(&run).len(), 1);
    assert_eq!(paired.stand_in.runs().len(), 3);
    drop(proxy);
    paired.finish(monitor);
}

/// The hub's link to a relay it no longer hears ends 15 seconds after it
/// last heard it, on the links' clock, which stood at `at` when the proxy
/// went silent: gives where it stands then. What was on its way at that
/// moment may still arrive, so when the last unit came is the hub's own
/// word, and the scenario counts again from a later one.
fn lost_by_silence(paired: &Paired, at: u64) -> u64 {
    let Some(clock) = paired.still.monitor_clock() else {
        return at;
    };
    let ended = || times(&paired.hub, "monitor", "relay link ended");
    let kept = |at| give_up::wait_for("the link kept", || last_heard(&paired.hub, at));
    let mut last = kept(at);
    loop {
        clock.set(last + SILENCE - 1);
        let heard = kept(last + SILENCE - 1);
        if heard > last {
            last = heard;
            continue;
        }
        assert_eq!(ended(), 0);
        let silent = last + SILENCE;
        clock.set(silent);
        let heard = give_up::wait_for("the link lost, or a later unit", || {
            let lost = (ended() == 1).then_some(None);
            lost.or_else(|| last_heard(&paired.hub, silent).map(Some))
        });
        let Some(heard) = heard else {
            return silent;
        };
        assert!(heard > last, "kept {SILENCE} ms after its last unit");
        last = heard;
    }
}

/// When the hub's link last heard a unit, as its log says at `at`.
fn last_heard(hub: &Package, at: u64) -> Option<u64> {
    let log = logged(hub, "monitor");
    let kept = format!("test hook: link kept at {at} ms, last heard at ");
    let (_, rest) = log.rsplit_once(&kept)?;
    rest.split(' ').next()?.parse().ok()
}

/// HST-06 at the Pair and Fault layers (W24, O8): a plugin that crashes
/// after every start is started again after 1, 2 and 4 seconds. The relay
/// linked through it stays linked, its new processes are asked nothing,
/// and the plugin of another relay keeps its one process.
#[test]
fn hst_06_a_plugin_that_crashes_after_every_start_costs_no_link_and_no_other_plugin() {
    let paired = Paired::new();
    let oak = paired.oak();
    paired.installs("bar");
    paired.through(0, "foo");
    paired.through(1, "bar");
    let mut monitor = paired.monitor();
    let both: [&[&str]; 2] = [&["Idle", "oak", RELAYED], &["Idle", "yak", RELAYED]];
    lists(&mut monitor, &both);
    let mut at = 0;
    for (count, delay) in [(1, 1_000), (2, 2_000), (3, 4_000)] {
        let run = paired.wait_for_runs("foo", count).remove(count - 1);
        run.wait_for_message("start");
        run.crash();
        at = paired.restarts("foo", count, at, delay);
    }
    lists(&mut monitor, &both);
    assert_eq!(times(&paired.hub, "monitor", "relay link ended"), 0);
    let foo = paired.runs("foo");
    let asked: Vec<_> = foo.iter().map(|run| resolves(run).len()).collect();
    assert_eq!(asked, [1, 0, 0, 0]);
    let bar = paired.runs("bar");
    assert_eq!((bar.len(), bar[0].gone()), (1, false));
    oak.stop();
    paired.finish(monitor);
}

/// #2401: a monitor that exits leaves nothing of a plugin behind. One that
/// ignores its `stop`, and the process it started, have ended with the
/// monitor, which waits out the contract's 5 seconds on the links' clock.
#[test]
fn a_monitor_that_exits_takes_a_plugin_that_ignores_its_stop_with_it() {
    let paired = Paired::new();
    paired.through(0, "foo");
    let ignores = Behaviour::exact().stop(Stop::Ignores).with_child();
    paired.stand_in.next(ignores);
    let mut monitor = paired.monitor();
    paired.linked(&mut monitor);
    let run = paired.stand_in.wait_for_run(1);
    let child = run.wait_for_child();
    monitor.send("\x1dx").unwrap();
    run.wait_for_closed_input();
    if let Some(clock) = paired.still.monitor_clock() {
        clock.set(5_000);
    }
    assert_eq!(monitor.wait_exit().unwrap(), 0, "{}", monitor.screen());
    run.wait_until_gone();
    child.wait_until_gone();
    paired.relay.stop();
    paired.hub.assert_clean();
}

/// #2401: a monitor that is killed, as a client that embeds the library
/// can end, tells its plugin nothing. The plugin's standard input closes
/// all the same, and one that obeys that ends with what it started; one
/// that ignores it is ended too where the system sees to that: Linux. On
/// macOS that is a known limit, and is not asserted.
#[test]
fn a_monitor_that_is_killed_leaves_no_plugin_behind() {
    let ignores = ENDS_WITH_HOST.then_some(Stop::Ignores);
    for stop in [Stop::Exact].into_iter().chain(ignores) {
        let paired = Paired::new();
        paired.through(0, "foo");
        let behaviour = Behaviour::exact().stop(stop).with_child();
        paired.stand_in.next(behaviour);
        let mut monitor = paired.monitor();
        paired.linked(&mut monitor);
        let run = paired.stand_in.wait_for_run(1);
        let child = run.wait_for_child();
        let pid = paired.hub.pid_of("climon2-monitor");
        kill(Pid::from_raw(pid), Signal::SIGKILL).unwrap();
        assert_eq!(monitor.wait_exit().unwrap(), 137);
        run.wait_until_gone();
        child.wait_until_gone();
        assert_eq!(told(&run, "stop"), Vec::<Value>::new());
        paired.relay.stop();
        paired.hub.assert_clean();
    }
}

/// #2401 (I1): a plugin with one of climon2's own names is found in the
/// version folder of the installed monitor, the one that holds the
/// program itself, and is started from there; the file of that name in the
/// home's `plugins` folder is not. `c2 plugin list` names the same path.
#[test]
fn a_plugin_of_climon2s_own_is_started_from_the_installed_version_folder() {
    let paired = Paired::of(Package::private());
    paired.installs("tailscale");
    let monitor_program = paired
        .hub
        .executable_home()
        .join(env!("CARGO_PKG_VERSION"))
        .join("climon2-monitor");
    let folder = monitor_program.canonicalize().unwrap();
    let folder = folder.parent().unwrap();
    let installed = paired.stand_in.install(folder, "tailscale", EVERYTHING);
    paired.through(0, "tailscale");
    let mut monitor = paired.monitor();
    paired.linked(&mut monitor);
    let runs = paired.stand_in.runs();
    let programs: Vec<_> = runs.iter().map(|run| run.started().program).collect();
    assert_eq!(programs, std::slice::from_ref(&installed));
    asked(&runs[0], 1);
    let listed = support::pair::piped(&paired.hub, &["plugin", "list", "--json"], "", &[]);
    let listed: Value = serde_json::from_slice(&listed.stdout).unwrap();
    let paths: Vec<_> = listed.as_array().unwrap().iter().collect();
    let own = paths.iter().find(|row| row["name"] == "tailscale").unwrap();
    assert_eq!(own["path"], installed.to_str().unwrap());
    paired.finish(monitor);
}
