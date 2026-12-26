//! PRM-01, PRM-06 and WIRE-08 (Host): what becomes of an open prompt when
//! its plugin's process ends. A stop, a kill, a crash and a contract break
//! each withdraw it, and nothing answers it. A restarted plugin begins
//! with no prompt, and a reply to the old process's prompt reaches nobody.
use crate::{
    prompts::{answers, open},
    support::{
        harness::{EVERYTHING, Harness},
        kept::Kept,
        stand_in::{StandIn, Stop},
    },
};
use climon2_plugin_host::{
    Answer, Crash, Event, FIRST_DELAY, Prompt, PromptNumber, Reply, STOP_WITHIN, Standing, State,
};
use serde_json::json;

/// The host's last message, written here by hand.
const STOP: &str = "{\"jsonrpc\":\"2.0\",\"method\":\"stop\"}\n";

fn line(typed: &str) -> Reply {
    Reply::Line(Answer::line(typed).unwrap())
}

/// A plugin that ignores `stop`, with its request 7 open as an `ask`.
fn asking() -> (Harness, Prompt) {
    let mut harness = Harness::loaded(StandIn::exact().stop(Stop::Ignores));
    harness
        .plugin
        .borrow_mut()
        .request(7, "ask", &json!({"text": "Token?", "hidden": true}));
    let events = harness.turn();
    let prompt = harness.host.prompt().unwrap().clone();
    assert_eq!(events, [Event::Prompted(prompt.number())]);
    (harness, prompt)
}

/// No prompt waits, the reply to `prompt` is refused and the plugin was
/// written nothing for its request.
fn unanswered(harness: &mut Harness, prompt: &Prompt, written: &[&str]) {
    assert_eq!(harness.host.prompt(), None);
    assert!(!harness.host.answer(prompt.number(), line("to nobody")));
    assert!(!harness.host.answer(prompt.number(), Reply::Cancelled));
    assert_eq!(answers(harness), written);
}

/// WIRE-08: after `stop` the host answers no open prompt. The prompt is
/// gone at once, the surface is told on the next turn, and the plugin is
/// written nothing after `stop`, however long it lingers.
#[test]
fn wire_08_a_stop_withdraws_the_open_prompt_and_answers_nothing() {
    let (mut harness, prompt) = asking();
    harness.host.stop(harness.now);
    assert_eq!(harness.host.state(), &State::Stopped);
    unanswered(&mut harness, &prompt, &[STOP]);
    harness.host.cannot_prompt();
    assert_eq!(harness.turn(), [Event::Unprompted(prompt.number())]);
    assert_eq!(harness.turn(), []);
    unanswered(&mut harness, &prompt, &[STOP]);
    assert_eq!(harness.pass(STOP_WITHIN), []);
    assert!(harness.killed());
    unanswered(&mut harness, &prompt, &[STOP]);
}

/// WIRE-08: nothing a plugin writes after `stop` opens a prompt, withdraws
/// one or gets an answer.
#[test]
fn wire_08_a_stopped_plugin_opens_no_prompt() {
    let mut harness = Harness::loaded(StandIn::exact().stop(Stop::Ignores));
    harness.host.stop(harness.now);
    let mut plugin = harness.plugin.borrow_mut();
    plugin.request(8, "show", &json!({"text": "Sign in"}));
    plugin.request(9, "ask", &json!({"text": "Token?", "hidden": false}));
    plugin.notify("prompt-done", &json!({}));
    drop(plugin);
    assert_eq!(harness.turn(), []);
    assert_eq!(harness.host.prompt(), None);
    assert_eq!(answers(&harness), [STOP]);
    assert!(!harness.killed());
}

/// A kill with no warning withdraws the open prompt too, and writes the
/// plugin nothing at all.
#[test]
fn a_kill_withdraws_the_open_prompt() {
    let (mut harness, prompt) = asking();
    harness.host.kill();
    assert!(harness.killed());
    assert_eq!(harness.host.state(), &State::Stopped);
    unanswered(&mut harness, &prompt, &[]);
    assert_eq!(harness.turn(), [Event::Unprompted(prompt.number())]);
    assert_eq!(harness.turn(), []);
    unanswered(&mut harness, &prompt, &[]);
}

/// The plugin a host keeps sends `method` as its request `id`, and the
/// host takes a turn.
fn sends(kept: &mut Kept, id: i64, method: &str) -> Vec<Event> {
    let params = json!({"text": "Token?", "hidden": true});
    kept.last().borrow_mut().request(id, method, &params);
    kept.turn()
}

/// The number of the prompt that waits at the plugin a host keeps.
fn waiting(kept: &mut Kept) -> Option<PromptNumber> {
    let host = kept.plugin.host()?;
    host.prompt().map(Prompt::number)
}

/// What the stand-in started last was written after `hello` and `start`.
fn written(kept: &Kept) -> Vec<String> {
    kept.last().borrow().heard[2..].to_vec()
}

/// PRM-06: a plugin that crashes or breaks the contract with a prompt open
/// is restarted with none. The surface is told in the turn of the crash,
/// and a reply to the old process's prompt is refused by the new one,
/// which is written nothing of it.
#[test]
fn a_restarted_plugin_starts_with_no_prompt() {
    for (bytes, crash) in [
        (&b""[..], Crash::Exited),
        (
            &b"\r\n"[..],
            Crash::Broke(climon2_plugin_host::Violation::ControlByte),
        ),
    ] {
        let mut kept = Kept::loaded(EVERYTHING, []);
        let events = sends(&mut kept, 7, "ask");
        let old = waiting(&mut kept).unwrap();
        assert_eq!(events, [Event::Prompted(old)]);

        kept.last().borrow_mut().say(bytes);
        assert_eq!(kept.crash(), [Event::Unprompted(old)], "{crash:?}");
        assert_eq!(kept.standing(), Standing::Restarting(crash));
        assert_eq!(waiting(&mut kept), None);
        assert_eq!(kept.pass(FIRST_DELAY), []);
        kept.load();
        assert_eq!(kept.starts(), 2);

        assert_eq!(waiting(&mut kept), None);
        let mut host = kept.plugin.host().unwrap();
        assert!(!host.answer(old, line("xyzzy-7c1")));
        assert!(!host.answer(old, Reply::Cancelled));
        assert_eq!(written(&kept), [""; 0]);
        assert!(!kept.nth(0).borrow().heard.concat().contains("xyzzy"));

        let events = sends(&mut kept, 7, "ask");
        let new = waiting(&mut kept).unwrap();
        assert_eq!(events, [Event::Prompted(new)]);
        assert_ne!(new, old);
        assert!(!kept.plugin.host().unwrap().answer(old, line("xyzzy-7c1")));
        assert!(
            kept.plugin
                .host()
                .unwrap()
                .answer(new, line("for the new one"))
        );
        assert!(written(&kept)[0].contains("\"id\":7,\"result\":{\"answer\":\"for the new one\"}"));
    }
}

/// Stopping a kept plugin withdraws its open prompt, and so does killing
/// it.
#[test]
fn stopping_a_kept_plugin_withdraws_its_prompt() {
    for kill in [false, true] {
        let mut kept = Kept::loaded(EVERYTHING, []);
        sends(&mut kept, 7, "show");
        let prompt = waiting(&mut kept).unwrap();
        if kill {
            kept.plugin.kill();
        } else {
            kept.plugin.stop(kept.now);
        }
        assert_eq!(waiting(&mut kept), None);
        assert!(!kept.plugin.finished());
        assert_eq!(kept.turn(), [Event::Unprompted(prompt)]);
        assert!(kept.plugin.finished());
        assert_eq!(kept.turn(), []);
        assert_eq!(kept.standing(), Standing::Stopped);
        assert!(!kept.last().borrow().heard.concat().contains("\"id\":7"));
    }
}

/// PRM-01: a host that cannot prompt cannot after a restart either. Each
/// process is answered `unsupported`, and no prompt ever waits, whether
/// the host said so while its plugin ran or while a restart waited.
#[test]
fn prm_01_a_host_that_cannot_prompt_cannot_after_a_restart() {
    let unsupported = "\"data\":{\"code\":\"unsupported\"}";
    let mut kept = Kept::loaded(EVERYTHING, []);
    sends(&mut kept, 7, "ask");
    kept.plugin.cannot_prompt();
    assert_eq!(waiting(&mut kept), None);
    assert!(written(&kept)[0].contains(unsupported));
    for start in 2..4 {
        kept.crash();
        kept.plugin.cannot_prompt();
        kept.pass(FIRST_DELAY * 4);
        kept.load();
        assert_eq!(kept.starts(), start);
        assert_eq!(written(&kept), [""; 0]);
        assert_eq!(sends(&mut kept, 3, "show"), []);
        assert_eq!(waiting(&mut kept), None);
        assert_eq!(written(&kept).len(), 1);
        assert!(written(&kept)[0].contains(unsupported));
    }

    let mut kept = Kept::loaded(EVERYTHING, []);
    kept.crash();
    kept.pass(FIRST_DELAY);
    kept.load();
    let events = sends(&mut kept, 3, "show");
    assert_eq!(events, [Event::Prompted(waiting(&mut kept).unwrap())]);
}

/// A prompt opened by `open` goes with a stop as one opened by any plugin
/// does: the shared helper and this file's agree.
#[test]
fn a_show_goes_with_a_stop_too() {
    let (mut harness, prompt) = open("show", &json!({"text": "Sign in"}));
    harness.host.stop(harness.now);
    assert_eq!(harness.turn(), [Event::Unprompted(prompt.number())]);
    assert_eq!(harness.host.prompt(), None);
}
