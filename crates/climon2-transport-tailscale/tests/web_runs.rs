//! The web role over pipes, with no host's code: a provider stand-in plays
//! `tailscale` 1.104.2, and the plugin's clock is the test's.
//! `tests/web.rs` holds it to its times.
mod support;

use climon2_provider_stand_in::End;
use serde_json::{Value, json};
use std::time::Duration;
use support::{
    CERTIFICATES, CERTIFICATES_PAGE, NOTHING, TARGET, Web, done, not_the_operator, retrying,
    script, show, state, uncertified, up_on,
};

const ORIGIN: &str = "https://my-laptop.tail0a1b2.ts.net";

/// TS-01 and FP-06: one foreground command, which ends with the plugin, told
/// to stop or not. With no option it is the one for the tailnet alone.
#[test]
fn ts_01_fp_06_one_command_serves_in_the_foreground_and_ends_with_the_plugin() {
    let at_8443 = &format!("{ORIGIN}:8443");
    for (options, script, command, origin, reach) in [
        (
            json!({}),
            "serve-https",
            ["serve", "--https=443", TARGET],
            ORIGIN,
            "gated",
        ),
        (
            json!({"https_port": 8443}),
            "serve-https",
            ["serve", "--https=8443", TARGET],
            at_8443,
            "gated",
        ),
        (
            json!({"funnel": true}),
            "funnel",
            ["funnel", "--https=443", TARGET],
            ORIGIN,
            "open",
        ),
    ] {
        for stop in [true, false] {
            let mut web = Web::new("status-certified", script, options.clone());
            assert_eq!(web.served.next(), up_on(origin, reach));
            let serve = web.provider.wait_for_call(&command[..1], 1);
            web.becomes("status-certified");
            assert_eq!(web.served.idle(), NOTHING);
            assert_eq!(serve.end(), None);
            assert_eq!(web.serves(), [command]);
            if stop {
                web.served.notify("stop", json!({}));
            }
            web.finish();
            assert_ne!(serve.wait_for_end(), End::Exited(0));
        }
    }
}

/// TS-05: the certificates are asked for and nothing is served; then they
/// appear, with the prompt still open or dismissed.
#[test]
fn ts_05_the_certificates_are_asked_for_and_then_it_serves() {
    for dismiss in [true, false] {
        let mut web = Web::new("status-running", "serve-https", json!({}));
        let prompt = web.served.next();
        assert_eq!(prompt, show(1, CERTIFICATES, Some(CERTIFICATES_PAGE)));
        let follows = if dismiss {
            web.served.answer(&prompt, json!({"result": {}}));
            assert_eq!(web.served.next(), uncertified());
            state(json!({"state": "starting"}))
        } else {
            done()
        };
        web.becomes("status-running");
        assert_eq!(web.served.idle(), NOTHING);
        assert_eq!(web.serves(), [[""; 0]; 0]);
        web.becomes("status-certified");
        assert_eq!(web.served.next(), follows);
        assert_eq!(web.served.next(), up_on(ORIGIN, "gated"));
        web.finish();
    }
}

/// TS-06: each refusal as its user reads it. It is served a second later,
/// when Tailscale lets it.
#[test]
fn ts_06_a_refusal_is_a_provider_error_and_is_tried_again() {
    let unserved = "Tailscale did not serve the port: ";
    let taken = "sending serve config: updating config: listener already exists for port 443";
    let forbidden = "Funnel not available; \"funnel\" node attribute not set. \
                     See https://tailscale.com/s/no-funnel.";
    let funnel = json!({"funnel": true});
    let cases: [(Value, &str, String, &str); 3] = [
        (json!({}), "serve-denied", not_the_operator(), "gated"),
        (
            json!({}),
            "serve-https-taken",
            format!("{unserved}{taken}"),
            "gated",
        ),
        (
            funnel,
            "funnel-denied",
            format!("{unserved}{forbidden}"),
            "open",
        ),
    ];
    for (options, refusal, message, reach) in cases {
        let mut web = Web::new("status-certified", refusal, options);
        assert_eq!(web.served.next(), retrying("provider-error", &message));
        for command in ["serve", "funnel"] {
            web.provider.answer(&[command], script("serve-https"));
        }
        web.served.advance(Duration::from_secs(1));
        assert_eq!(web.served.next(), up_on(ORIGIN, reach));
        web.finish();
    }
}
