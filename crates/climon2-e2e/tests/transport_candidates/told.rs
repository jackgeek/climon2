//! #2407 (spec #2370, What the user sees; resolution #938, item 50) at the
//! Monitor layer: the packaged monitor raises a notice toast only when a
//! transport needs its user (PLG-05, TLK-15). Every frame the host received
//! is looked at, so each test holds the whole list of the toasts that
//! showed. The plugin is the plugin stand-in as a real program.
use super::*;
use climon2_test_term::dialog::LINKS;
use support::{
    frames,
    links_dialog::{close, open, row, shows},
    pair::framed_themed_monitor,
    remote::{enter, finish, watched},
    toasts::{bordered, one_frame, said, toasted, toasts},
};

/// The foreground of a notice toast's rounded line, bright black, as the
/// monitor writes it: a failure's is red.
const NOTICE: u8 = 90;

impl Paired {
    /// The hub's framed monitor, whose toasts each show whole in one frame.
    fn toasting(&self) -> Terminal {
        let look = one_frame("bottom-right");
        framed_themed_monitor(&self.hub, look, &self.still.monitor())
    }
}

/// TLK-15 at the Monitor layer (D50-51): a link plugin goes through every
/// state while the monitor shows a session. A toast is raised as its prompt
/// starts waiting, as it becomes `Failed`, and as the relay enters `No
/// transport`, which says that the plugin is not loaded too: one cause, one
/// toast. The other states show in the links dialog alone, nothing is
/// raised again as the plugin fails again or is looked at a minute later,
/// no toast has a word of the plugin's, and the links slot stays as it was.
/// A release archive has no clock to hold the plugin's restart back, so
/// this runs only on the workspace's hooked build.
#[test]
fn tlk_15_only_what_needs_the_user_raises_a_toast() {
    let paired = Paired::new();
    if paired.still.monitor_clock().is_none() {
        return;
    }
    watched(&paired.hub, "Alpha");
    paired.through_foo_at(TRANSPORT_ADDRESS);
    let silent = Behaviour::exact().resolving(Resolve::Silent);
    paired.stand_in.next(silent);
    let mut monitor = paired.toasting();
    let run = paired.stand_in.wait_for_run(1);
    asked(&run, 1);
    enter(&mut monitor, "Alpha");
    let slot = |screen: &str| {
        let band = screen.lines().next().unwrap_or_default();
        band.contains("Alpha") && band.contains("●○ local")
    };
    monitor.wait_for_screen(slot).unwrap();
    let entered = monitor.received_total();

    open(&mut monitor);
    let state = |state: &str| {
        let words = json!({"state": state, "code": "provider-error", "message": "spcaf"});
        run.notify("state", &words);
    };
    let mut says = |state: &str| {
        shows(&mut monitor, LINKS, &[&format!("Transport foo · {state}")]);
    };
    says("Starting");
    state("sign-in-needed");
    says("Sign-in needed");
    let ask = json!({"text": "spcaf", "hidden": false});
    run.send(&json!({"jsonrpc": "2.0", "id": 7, "method": "ask", "params": ask}));
    says("Sign-in needed · S answers its question");
    run.notify("prompt-done", &json!({}));
    for (word, shown) in [
        ("up", "Up"),
        ("retrying", "Retrying: its provider reported a fault"),
        ("failed", "Failed: its provider reported a fault"),
        ("retrying", "Retrying: its provider reported a fault"),
        ("failed", "Failed: its provider reported a fault"),
    ] {
        state(word);
        says(shown);
    }
    run.crash();
    says("Restarting");
    row(&mut monitor, &["yak", "Link lost"]);

    let plugins = paired.hub.isolation.climon2_home().join("plugins");
    fs::remove_dir_all(plugins).unwrap();
    paired.still.next_minute(&paired.hub);
    row(&mut monitor, &["yak", "No transport"]);
    let line = "Transport foo · Not loaded: not installed";
    shows(&mut monitor, LINKS, &[line]);
    let lost = said("yak", "No transport");
    toasted(&monitor, &lost);
    // The next look, a minute later, has ended once the one after it is
    // waited for.
    paired.still.next_minute(&paired.hub);
    paired.still.next_minute(&paired.hub);
    row(&mut monitor, &["yak", "No transport"]);
    close(&mut monitor);

    let of_plugin = ["transport foo: sign-in needed", "transport foo: failed"];
    for text in of_plugin {
        assert!(bordered(&monitor, text, NOTICE), "{text:?} is no notice");
    }
    assert_eq!(toasts(&monitor), [of_plugin[0], of_plugin[1], &lost]);
    let frames = frames::since(&monitor, entered);
    let moved = frames.iter().find(|frame| !slot(frame));
    assert_eq!(moved, None, "the links slot changed");

    leave(monitor);
    finish(&paired.hub);
    paired.ended();
}

/// PLG-05 at the Monitor layer (D4-6): a plugin that is not installed, and
/// one that others may write, is not loaded. The link is made at the stored
/// address all the same, and one notice toast says that the plugin is not
/// loaded, never a failure toast.
#[test]
fn plg_05_a_plugin_not_loaded_is_a_notice_and_the_stored_address_is_dialled() {
    for exposed in [false, true] {
        let paired = Paired::new();
        paired.through_foo_at(&paired.relay.listen().to_string());
        let plugins = paired.hub.isolation.climon2_home().join("plugins");
        let why = if exposed {
            let program = plugins.join("climon2-transport-foo");
            fs::set_permissions(program, fs::Permissions::from_mode(0o775)).unwrap();
            "writable by group or"
        } else {
            fs::remove_dir_all(plugins).unwrap();
            "not installed"
        };
        let mut monitor = paired.toasting();
        paired.linked(&mut monitor);
        let text = "transport foo: not loaded";
        toasted(&monitor, text);
        open(&mut monitor);
        // The line is cut to the dialog's width in its reason.
        let state = format!("Transport foo · Not loaded: {why}");
        let through = "· linked through the stored address";
        let line = |line: &str| line.contains(&state) && line.contains(through);
        let said = |screen: &str| screen.lines().any(line);
        if monitor.wait_for_screen(said).is_err() {
            panic!("{state:?} never shown:\n{}", monitor.screen());
        }
        close(&mut monitor);
        assert_eq!(toasts(&monitor), [text]);
        assert!(bordered(&monitor, text, NOTICE), "it is no notice");
        assert_eq!(paired.stand_in.runs().len(), 0);
        paired.finish(monitor);
    }
}
