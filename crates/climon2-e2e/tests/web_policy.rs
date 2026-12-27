//! #1367 (spec #1300): what a web view reports of its content security
//! policy, at the Web layer: the packaged web monitor and browser
//! stand-ins, with no browser. The scenario is WREQ-17 of the web monitor
//! acceptance documents (`docs/for-humans/behaviour/web-monitor/`).
//! Every expectation is written here from that row, the web view
//! protocol's page of `policy_violation` and resolutions #1014 (item 10)
//! and #1132 (item 10), never taken from the code under test.

#[cfg(unix)]
#[allow(dead_code)]
mod support;
#[cfg(windows)]
#[allow(dead_code)]
#[path = "windows/mod.rs"]
mod support;

use climon2_test_term::{
    browser::{Request, Visitor},
    browser_signin::Socket,
};
use serde_json::{Value, json};
use support::{
    Package,
    library::archive,
    web::{pair, quiet, stopped_clock_logging},
};

#[cfg(windows)]
climon2_test_term::console_interrupter!();

/// A report that the browser refused something from `blocked` under the
/// rule `directive`.
fn report(directive: &str, blocked: &str) -> String {
    json!({ "type": "policy_violation", "directive": directive, "blocked": blocked }).to_string()
}

/// The records of `log` that are of a policy violation, each from its
/// message on.
fn records(log: &str) -> Vec<&str> {
    let of_a_violation = log.lines().filter_map(|line| {
        let at = line.find("policy violation")?;
        assert!(line.contains(" INFO "), "{line}");
        Some(&line[at..])
    });
    of_a_violation.collect()
}

/// Reads what `view` is told until its first messages are over.
fn greeted(view: &mut Socket) -> Value {
    loop {
        let message = view.message();
        if message["type"] == "pairing" {
            return message;
        }
    }
}

/// WREQ-17 (A10, D10), evidence for THR-09: a web view reports a
/// violation twice in one way and once in another, with control
/// characters, a path and a query in the blocked address. The log holds
/// one record for each distinct case, with the browser ID, the rule and
/// the origin alone, cleaned, and nothing else of what was sent. The
/// repeated one is counted, and the count leaves as one record when the
/// minute is over and not a millisecond before, whether or not the web
/// view is still connected then. The web view that reported and a web
/// view of another browser are told nothing and stay, and the terminal
/// says nothing of it. No path of the web monitor
/// takes a report, and its policy names no address to report to. A
/// release archive has no clock to move, so this does not run against
/// one.
#[test]
fn wreq_17_a_reported_violation_is_one_cleaned_record_for_each_case_then_a_count() {
    if archive() {
        return;
    }
    let package = Package::new();
    let (mut web, clock) = stopped_clock_logging(&package, "", Some("info"));
    let (laptop, phone) = (
        pair(&package, &web, "Laptop"),
        pair(&package, &web, "Phone"),
    );
    let (mut reporting, mut other) = (laptop.view(), phone.view());
    greeted(&mut reporting);
    greeted(&mut other);

    let unseen = "a\u{1b}[31mb\r\n\u{7}c";
    let first = format!("https://oth{unseen}er.example/left/behind?kept=nowhere#at-all");
    reporting.say(&report("img-src", &first));
    reporting.say(&report("connect-src", "wss://other.example:8443/socket"));
    reporting.say(&report("img-src", "https://otha[31mbcer.example/again"));
    assert!(
        quiet(&mut reporting),
        "a report has no answer, and its web view stays"
    );
    assert!(quiet(&mut other), "nobody else is told");

    let id = laptop.browser_id();
    let reported = |directive: &str, blocked: &str| {
        format!(
            "policy violation reported browser=\"{id}\" directive=\"{directive}\" \
             blocked=\"{blocked}\""
        )
    };
    let listed = [
        reported("img-src", "https://otha[31mbcer.example"),
        reported("connect-src", "wss://other.example:8443"),
    ];
    web.move_clock(&clock, 59_999);
    assert_eq!(records(&web.log()), listed);
    web.move_clock(&clock, 60_000);
    let log = web.log();
    let [first, second] = &listed;
    let counted = "policy violations counted count=1";
    assert_eq!(records(&log), [first, second, counted]);
    for sent in ["left", "behind", "nowhere", "at-all", "again", "socket"] {
        assert!(!log.contains(sent), "{sent}");
    }
    assert!(!log.contains('\u{1b}') && !log.contains('\u{7}'), "{log}");
    // A minute without a report leaves no count.
    web.move_clock(&clock, 120_000);
    assert_eq!(records(&web.log()).len(), 3);

    // No path takes a report, and no answer names where to send one.
    let visitor = Visitor::at(web.addresses()[0]);
    let host = laptop.local();
    for path in ["/csp-report", "/report", "/policy_violation"] {
        let posted = Request::new("POST", path)
            .host(host)
            .origin(&laptop.origin())
            .header("Content-Type: application/csp-report")
            .body(br#"{"csp-report":{"blocked-uri":"https://other.example"}}"#);
        assert!(visitor.ask(&posted).status.starts_with("404 "), "{path}");
    }
    let document = visitor.ask(&Request::new("GET", "/").host(host));
    let policy = document.header("Content-Security-Policy").expect("policy");
    assert!(!policy.contains("report"), "{policy}");
    for header in ["Reporting-Endpoints", "Report-To"] {
        assert_eq!(document.header(header), None, "{header}");
    }
    assert_eq!(records(&web.log()).len(), 3);

    let output = web.stopped();
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(!printed.contains("violation"), "{printed}");
    assert_eq!(output.status.code(), Some(143));
    package.assert_clean();
}
