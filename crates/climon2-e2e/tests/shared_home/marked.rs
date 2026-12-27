//! HOME-09 at the Fault layer (#782; spec #705 as amended on 2026-12-08):
//! a linked monitor keeps its link when the home's record is marked as
//! forgotten by the relay, and its link ends only with the relay's own
//! Close. A link peer stand-in plays the relay, so the test decides when
//! that Close comes; the test plays the monitor of the home that was told
//! "not paired", and marks the record as that monitor does. In a test
//! build the monitor's links stand still with the stand-in's ([`Still`]), so
//! no silence ends the link. No wait here has a bound on real time, so a
//! release archive runs it too.
use super::*;
use climon2_link::{Link, Next, RelayClose, RelayEnd};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use support::{pair::pair_piped, stand_in::StandInRelay};

/// The warning a linked monitor logs once for each link when the record
/// says the relay forgot the home.
const KEPT: &str = "relay link kept, though the record says the relay forgot this home";

/// A stand-in that keeps each link up until `close` is raised, then closes
/// it as a relay that no longer remembers the hub home does.
fn forgetting(close: &Arc<AtomicBool>) -> StandInRelay {
    let close = Arc::clone(close);
    StandInRelay::serving(move || {
        let close = Arc::clone(&close);
        let mut closed = false;
        Box::new(move |end: &mut RelayEnd| {
            let established = matches!(end.link(), Link::Established(_));
            if closed || !established || !close.load(Ordering::Relaxed) {
                return Next::Wait;
            }
            closed = true;
            end.close(RelayClose::NotPaired).unwrap();
            Next::Step
        })
    })
}

/// Marks the record of the one relay `hub` remembers as forgotten by the
/// relay, as a monitor answered "not paired" does, replacing the file
/// whole, owner-only as the store keeps it, so that no look finds it half
/// written.
fn mark(hub: &Package) {
    let mut file = links_file(hub, "relays.json").unwrap();
    file["relays"][0]["forgotten_by_relay"] = Value::from(true);
    let folder = support::pair::links(hub);
    let written = folder.join(".relays.json.marked");
    fs::write(&written, file.to_string()).unwrap();
    // The store reads only an owner-only file.
    let owner_only = std::os::unix::fs::PermissionsExt::from_mode(0o600);
    fs::set_permissions(&written, owner_only).unwrap();
    fs::rename(&written, folder.join("relays.json")).unwrap();
}

/// HOME-09 at the Fault layer (#782): with a monitor linked, the record is
/// marked. The monitor keeps its link, shows `Pair again` and logs one
/// warning. When the relay's Close "not paired" arrives the link ends,
/// and the monitor dials no more.
#[test]
fn home_09_a_linked_monitor_keeps_its_link_through_the_mark_until_the_relays_close() {
    let close = Arc::new(AtomicBool::new(false));
    let relay = forgetting(&close);
    let hub = Package::new();
    let pin = format!("{}\n", relay.pin());
    let output = pair_piped(&hub, &relay.address().to_string(), &pin, &[]);
    assert_eq!(output.status.code(), Some(0), "{output:?}");
    rename(&hub, &["yak"]);
    let still = Still::new();
    let mut monitor = framed_monitor_in(&hub, json!({}), &still.hook());
    dialog_says(&mut monitor, "yak", "Linked", LINKED_BUTTONS);
    says(&hub, "monitor", "relay linked", 1);

    mark(&hub);
    dialog_says(
        &mut monitor,
        "yak",
        "Pair again",
        "[ P Pair again ] [ E Edit ]",
    );
    says(&hub, "monitor", KEPT, 1);
    assert_eq!(
        times(&hub, "monitor", "relay link ended"),
        0,
        "the mark ended it"
    );
    let dials = relay.dials();

    close.store(true, Ordering::Relaxed);
    says(&hub, "monitor", "relay not dialled again", 1);
    let ended = format!(
        "relay link ended relay=\"yak\" {}",
        why("the relay no longer remembers this monitor")
    );
    says(&hub, "monitor", &ended, 1);
    dialog_says(
        &mut monitor,
        "yak",
        "Pair again",
        "[ P Pair again ] [ E Edit ]",
    );
    assert_eq!(times(&hub, "monitor", KEPT), 1, "one warning");
    assert_eq!(relay.dials(), dials, "dialled again");
    assert_eq!(record(&hub)["forgotten_by_relay"], true);
    leave(monitor);
    relay.finish();
    hub.assert_clean();
}
