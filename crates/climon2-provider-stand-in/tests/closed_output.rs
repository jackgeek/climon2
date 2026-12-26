//! What becomes of a stand-in whose output the plugin closed. The test is
//! alone in its process: a child that another test forks holds this one's end
//! of the pipe until it execs, and a write to a pipe held open succeeds.

mod support;

use climon2_provider_stand_in::End;
use support::{script, start, tailscale};

#[test]
fn a_program_whose_output_was_closed_ends() {
    let (_folder, provider) = tailscale();
    let run = r#""run": [{ "wait": "closed" }, { "stdout": "up\n" }], "then": "stays""#;
    provider.answer(&[], script(run));
    let (mut child, stdout) = start(provider.path(), &[]);
    drop(stdout);
    let call = provider.wait_for_call(&[], 1);
    call.release("closed");
    assert_eq!(child.wait().unwrap().code(), Some(1));
    assert_eq!(call.end(), Some(End::OutputClosed));
}
