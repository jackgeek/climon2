//! The configuration guide's settings block and its "Settings no longer
//! used" table are generated from the config registry (#1057; resolutions
//! #968 and #973, "The guide"). The block is what `c2 config --defaults`
//! prints, without its three header lines, which name the version that
//! printed them. The table lists every retired setting: its path, the
//! release it was retired in, and what replaced it.
//!
//! A changed default, description or setting fails here until the guide
//! shows it. Rewrite the two generated parts with
//! `CLIMON2_CONFIG_GUIDE=write cargo test -p climon2-core --test config_guide`
//! and commit the diff.
use std::{env, fs, path::PathBuf};

use climon2_core::config::{
    registry::{self, Replacement, Retired, SettingDefault},
    view::{Form, Request, Shown, render},
};

const SETTINGS: (&str, &str) = (
    "<!-- The settings below are generated from the config registry. -->",
    "<!-- End of the generated settings. -->",
);
const RETIRED: (&str, &str) = (
    "<!-- The table below is generated from the config registry. -->",
    "<!-- End of the generated table. -->",
);
const REWRITE: &str = "CLIMON2_CONFIG_GUIDE=write cargo test -p climon2-core --test config_guide";

fn guide_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/for-humans/guide/configuration.md")
}

/// What `c2 config --defaults` prints after its header.
fn defaults() -> String {
    let request = Request {
        version: "",
        file: "",
        path: None,
        shown: Shown::Defaults,
        form: Form::Text,
        // Never refuses: the defaults hold a session's terminal model, and
        // no file is read.
        held: Ok,
    };
    let text = render(&request, None).unwrap().text;
    let (header, settings) = text.split_once("\n\n").unwrap();
    assert!(
        header.lines().all(|line| line.starts_with("# ")),
        "{header}"
    );
    with_unix_example(settings)
}

/// `settings` with the example folder of Linux and macOS: the guide is one
/// text for every platform, and Windows shows a folder of its own (#134).
fn with_unix_example(settings: &str) -> String {
    let directory = registry::find("runtime.directory").unwrap();
    let SettingDefault::Unset { example, .. } = directory.default else {
        panic!("runtime.directory has a default");
    };
    let example: toml::Table = format!("example = {example}").parse().unwrap();
    let shown = example["example"].to_string();
    assert!(settings.contains(&shown), "{settings}");
    settings.replace(&shown, "\"/home/you/.c2-run\"")
}

fn settings_block() -> String {
    format!("```toml\n{}```\n", defaults())
}

fn replaced_by(retired: &Retired) -> String {
    match retired.replaced_by {
        Some(Replacement::Setting(path)) => format!("`{path}`"),
        Some(Replacement::Text(text)) => text.to_owned(),
        None => "nothing".to_owned(),
    }
}

fn retired_table() -> String {
    let rows = registry::retired().iter().map(|retired| {
        format!(
            "| `{}` | {} | {} |\n",
            retired.path,
            retired.retired_in,
            replaced_by(retired)
        )
    });
    let head = "| Setting | No longer used since | Replaced by |\n|---|---|---|\n";
    std::iter::once(head.to_owned()).chain(rows).collect()
}

/// `guide` with the text between `markers` replaced by `generated`.
fn with_generated(guide: &str, markers: (&str, &str), generated: &str) -> String {
    let (before, rest) = guide
        .split_once(&format!("{}\n", markers.0))
        .unwrap_or_else(|| panic!("the guide lacks the line {}", markers.0));
    let (_, after) = rest
        .split_once(markers.1)
        .unwrap_or_else(|| panic!("the guide lacks the line {}", markers.1));
    format!("{before}{}\n\n{generated}\n{}{after}", markers.0, markers.1)
}

fn generated_guide(guide: &str) -> String {
    let guide = with_generated(guide, SETTINGS, &settings_block());
    with_generated(&guide, RETIRED, &retired_table())
}

#[test]
fn the_guide_shows_every_setting_and_every_retired_one_as_the_registry_renders_them() {
    let path = guide_path();
    let guide = fs::read_to_string(&path).unwrap();
    let generated = generated_guide(&guide);
    if env::var_os("CLIMON2_CONFIG_GUIDE").is_some_and(|value| value == "write") {
        fs::write(&path, &generated).unwrap();
        return;
    }
    assert!(
        guide == generated,
        "docs/for-humans/guide/configuration.md differs from the config registry. \
         Rewrite its generated parts with `{REWRITE}`, then read the diff."
    );
}

#[test]
fn the_settings_block_is_every_default_and_no_retired_setting() {
    let block = defaults();
    assert!(block.starts_with("[client]\n"), "{block}");
    for setting in registry::settings() {
        let key = setting.path.rsplit_once('.').unwrap().1;
        assert!(block.contains(key), "{}", setting.path);
    }
    for retired in registry::retired() {
        assert!(!block.contains(retired.path), "{}", retired.path);
    }
}

#[test]
fn the_retired_table_has_a_row_for_each_retired_setting() {
    let table = retired_table();
    assert_eq!(table.lines().count(), registry::retired().len() + 2);
    assert!(table.contains("| `monitor.show_key_hints` | 0.1.0 | `tui.show_key_hints` |\n"));
    assert!(table.contains("| `client.clipboard` | 0.1.0 | nothing |\n"));
    assert!(table.contains("| `monitor.bell` | 0.1.0 | the monitor's \"Toggle bell\" command |\n"));
}

#[test]
fn rewriting_replaces_only_the_text_between_the_markers() {
    let guide = format!(
        "intro\n{}\nSTALE block\n{}\nmiddle\n{}\nSTALE table\n{}\nend\n",
        SETTINGS.0, SETTINGS.1, RETIRED.0, RETIRED.1
    );
    let rewritten = generated_guide(&guide);
    assert!(rewritten.starts_with(&format!("intro\n{}\n\n```toml\n[client]\n", SETTINGS.0)));
    assert!(rewritten.contains(&format!(
        "```\n\n{}\nmiddle\n{}\n\n| Setting |",
        SETTINGS.1, RETIRED.0
    )));
    assert!(rewritten.ends_with(&format!("| nothing |\n\n{}\nend\n", RETIRED.1)));
    assert!(!rewritten.contains("STALE"));
    assert_eq!(generated_guide(&rewritten), rewritten);
}
