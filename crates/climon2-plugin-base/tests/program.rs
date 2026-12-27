//! The program a plugin is: this test run again as the sample plugin, and
//! held to the checks every first-party plugin passes.
mod checks;
mod sample;

use checks::Shipped;
use climon2_plugin_base::Kind;
use sample::{SAMPLE, Sample};
use std::{
    env,
    panic::catch_unwind,
    process::{Command, ExitCode},
};

/// Set for this program run as the sample plugin.
const PLUGIN: &str = "CLIMON2_TEST_SAMPLE_PLUGIN";

fn sample() -> Command {
    let mut command = Command::new(env::current_exe().unwrap());
    command.env(PLUGIN, "1");
    command
}

fn main() -> ExitCode {
    if env::var_os(PLUGIN).is_some() {
        return climon2_plugin_base::main::<Sample>(&SAMPLE);
    }
    checks::does_nothing_by_hand(&sample, "sample");
    checks::hello_agrees_with_the_file(&sample, &SAMPLE, METADATA);
    checks::takes_its_options_and_no_other(&sample, &SAMPLE);
    a_host_that_breaks_the_contract_ends_it();
    the_shipped_list_is_kept();
    println!("the sample plugin passed");
    ExitCode::SUCCESS
}

const METADATA: &str = r#"web = true
link = ["hub", "relay"]

[options.public]
description = "Let \"anyone\" in"
default = false

[options.mark]
description = "A file to write once everything is down"
example = "/tmp/down"

[options.port]
description = "Not used any more"
default = 443
retired = true

[options.names]
description = "Not used yet"
example = ["ada", "bob"]
"#;

/// The host's line is not repeated: it may hold anything.
fn a_host_that_breaks_the_contract_ends_it() {
    let output = checks::run(&sample, &["serve"], "hunter2\n");
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let said = String::from_utf8(output.stderr).unwrap();
    let expected = "climon2-transport-sample: \
                    a line on standard input is no message of the contract\n";
    assert_eq!(said, expected);
}

fn shipped(key: &'static str, kind: Kind, narrows: bool) -> Shipped {
    Shipped { key, kind, narrows }
}

/// FP-03's checker fails for each way a list can be broken.
fn the_shipped_list_is_kept() {
    let kept = || {
        vec![
            shipped("public", Kind::Flag, false),
            shipped("mark", Kind::Text, true),
            shipped("port", Kind::Port, false),
            shipped("names", Kind::Texts, false),
        ]
    };
    checks::keeps_every_option_ever_shipped(&SAMPLE, &kept());
    let fails = |change: fn(&mut Vec<Shipped>), why: &str| {
        let mut list = kept();
        change(&mut list);
        let check = move || checks::keeps_every_option_ever_shipped(&SAMPLE, &list);
        let failure = catch_unwind(std::panic::AssertUnwindSafe(check)).unwrap_err();
        let said = failure.downcast_ref::<String>().unwrap();
        assert!(said.contains(why), "{said}");
    };
    fails(|list| list[0].key = "renamed", "the option renamed is gone");
    fails(|list| list[0].kind = Kind::Text, "public changed its type");
    fails(|list| list[2].narrows = true, "port narrows access");
    fails(|list| list.truncate(2), "add the new option port");
}
