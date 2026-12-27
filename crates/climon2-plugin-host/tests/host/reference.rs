//! DOCS-03 (Docs): the contract reference is whole, and what it says in
//! numbers and in the host's words is what the host does (#2438). The
//! transcripts' tests hold its examples.
use crate::support::{
    Installed, metadata, name,
    reference::{bare, page, pages, rows},
};
use climon2_core::plugin::PluginName;
use climon2_platform::plugin_process::MOST_READ;
use climon2_plugin_host::{
    AtHello, AtStart, Code, Exposed, Exposure, FIRST_DELAY, File, HELLO_WITHIN, HostPort, How,
    LONGEST_ANSWER, LONGEST_DELAY, LONGEST_DIAGNOSTIC, LONGEST_LINE, LONGEST_PROMPT_CODE,
    LONGEST_PROMPT_TEXT, LONGEST_PROMPT_URL, LONGEST_PROVIDER, MOST_ADDRESSES, MOST_CANDIDATES,
    MOST_DIAGNOSTICS, MOST_UNWRITTEN, NotLoaded, Part, RESOLVE_WITHIN, Refusal, Role, START_WITHIN,
    STEADY_AFTER, STOP_WITHIN, TransportAddress, Unchecked, Violation,
};
use serde_json::{Value, json};
use std::{collections::BTreeSet, time::Duration};

/// DOCS-03: beside the messages, which WIRE-14 holds to the contents, the
/// reference has a page for each thing an author needs, and its first page
/// names the contract's version and how much of it is built.
#[test]
fn docs_03_every_page_of_the_reference_exists() {
    let pages = pages();
    for wanted in [
        "errors.md",
        "files.md",
        "limits.md",
        "metadata-file.md",
        "options-file.md",
        "rules.md",
        "starting-and-stopping.md",
    ] {
        assert!(pages.iter().any(|page| page == wanted), "{wanted}");
    }
    let first = page("README.md");
    assert!(first.contains("This is contract version 1"));
    assert!(first.contains("**Status: "));
}

/// The text between the first code marks of a cell.
fn quoted(cell: &str) -> &str {
    cell.split('`').nth(1).unwrap_or_default()
}

/// DOCS-03: the error codes' page gives each code the host's own sentence.
#[test]
fn docs_03_each_code_has_the_hosts_sentence() {
    let codes = [
        ("unsupported-version", Code::UnsupportedVersion),
        ("unsupported", Code::Unsupported),
        ("bad-options", Code::BadOptions),
        ("not-signed-in", Code::NotSignedIn),
        ("provider-missing", Code::ProviderMissing),
        ("provider-error", Code::ProviderError),
        ("not-ready", Code::NotReady),
        ("internal", Code::Internal),
    ];
    let shown = rows(&page("errors.md"), "## The codes");
    let of = |word: &str| shown.iter().find(|row| bare(&row[0]) == word).unwrap();
    for (word, code) in codes {
        let sentence = quoted(&of(word)[2]).replace("<name>", "foo");
        assert_eq!(sentence, code.sentence(&name("foo")), "{word}");
    }
    assert!(of("cancelled")[2].starts_with("None."));
    assert_eq!(shown.len(), codes.len() + 1);
}

/// Every reason of the host's own for a plugin that is not loaded.
fn reasons() -> Vec<NotLoaded> {
    let files = [File::Executable, File::Metadata];
    let parts = [Part::Executable, Part::Metadata, Part::Folder];
    let faults = files
        .into_iter()
        .flat_map(|file| [Refusal::Missing(file), Refusal::NotRegular(file)])
        .chain(parts.into_iter().flat_map(|part| {
            [How::OwnedByAnother, How::Writable].map(|how| Refusal::Replaceable(part, how))
        }))
        .chain(
            [
                Exposure::Link,
                Exposure::NoAccessList,
                Exposure::OwnedBy("<account>".to_owned()),
                Exposure::ChangeableBy("<account>".to_owned()),
            ]
            .map(|how| {
                let path = "<path>".into();
                Refusal::Exposed(Exposed { path, how })
            }),
        )
        .chain([Refusal::Unchecked(Unchecked::Unreadable)]);
    let hello = [
        AtHello::NoAnswer,
        AtHello::AnotherName,
        AtHello::NoVersion,
        AtHello::Failed,
        AtHello::Exited,
    ];
    faults
        .map(NotLoaded::Files)
        .chain([Role::Web, Role::Hub, Role::Relay].map(NotLoaded::Lacks))
        .chain(hello.map(NotLoaded::AtHello))
        .chain([AtStart::NoAnswer, AtStart::Exited].map(NotLoaded::AtStart))
        .chain([
            NotLoaded::MetadataUnreadable,
            NotLoaded::BadOptions(name("foo")),
            NotLoaded::BrokeContract(Violation::NotJson),
        ])
        .collect()
}

/// DOCS-03: the errors' page lists the sentence for every reason a plugin
/// is not loaded, and no sentence the host does not have.
#[test]
fn docs_03_every_not_loaded_sentence_is_listed() {
    let listed = rows(&page("errors.md"), "## Why a plugin is not loaded");
    let listed: Vec<String> = listed
        .iter()
        .map(|row| bare(&row[0]).replace("<name>", "foo"))
        .collect();
    let said: BTreeSet<String> = reasons().iter().map(NotLoaded::to_string).collect();
    assert_eq!(listed.iter().cloned().collect::<BTreeSet<_>>(), said);
    assert_eq!(listed.len(), said.len(), "one is listed twice");
}

/// `number` as the reference writes it, in groups of three digits.
fn grouped(number: usize) -> String {
    let digits = number.to_string();
    let groups = digits.as_bytes().rchunks(3).rev();
    let groups: Vec<&str> = groups.map(|it| std::str::from_utf8(it).unwrap()).collect();
    groups.join(",")
}

/// The longest text of `x`, up to 999 characters, that `takes` takes.
fn longest(takes: impl Fn(&str) -> bool) -> usize {
    let mut taken = (1..1_000).filter(|count| takes(&"x".repeat(*count)));
    taken.next_back().unwrap()
}

/// A DNS name of `length` characters, in labels of at most 63.
fn dns_name(length: usize) -> String {
    let dot = |at| if at % 64 == 63 { '.' } else { 'x' };
    (0..length).map(dot).collect()
}

fn dialled(host: &str) -> bool {
    HostPort::read(&json!({"host": host, "port": 1})).is_some()
}

/// DOCS-03: each limit and deadline of the limits' page is the one the host
/// keeps. A file's cap, the length of an error's message and the whole
/// numbers of an options file have tests of their own, in bytes.
#[test]
fn docs_03_the_limits_are_the_hosts() {
    let page = page("limits.md");
    let table = |heading: &str| rows(&page, heading);
    let holds = |heading: &str, what: &str, limit: String| {
        let table = table(heading);
        let row = table.iter().find(|row| row[0].contains(what));
        let shown = &row.expect(what)[1];
        let shown = shown.replace("[bytes](../TERMS.md#byte)", "bytes");
        assert_eq!(shown, limit, "{what}");
    };
    let seconds = |time: Duration| {
        let plural = if time.as_secs() == 1 { "" } else { "s" };
        format!("{} second{plural}", time.as_secs())
    };
    for (what, time) in [
        ("hello", HELLO_WITHIN),
        ("start", START_WITHIN),
        ("resolve", RESOLVE_WITHIN),
        ("stop", STOP_WITHIN),
        ("First", FIRST_DELAY),
        ("Longest", LONGEST_DELAY),
        ("starts over", STEADY_AFTER),
    ] {
        holds(
            "## Deadlines",
            if what == "start" { "Acknowledge" } else { what },
            seconds(time),
        );
    }
    let mut host = (1..300).filter(|length| dialled(&dns_name(*length)));
    let characters = |number: usize| format!("{} characters", grouped(number));
    let bytes = |number: usize| format!("{} bytes", grouped(number));
    let transport = longest(|text| TransportAddress::read(text).is_some());
    let named = longest(|text| PluginName::parse(text).is_some());
    for (heading, what, limit) in [
        ("## Messages", "One line", bytes(LONGEST_LINE)),
        ("## Messages", "not yet read", bytes(MOST_UNWRITTEN)),
        ("## Messages", "in one read", bytes(MOST_READ)),
        ("## Messages", "Addresses", MOST_ADDRESSES.to_string()),
        ("## Messages", "Candidates", MOST_CANDIDATES.to_string()),
        (
            "## Messages",
            "A `host`",
            characters(host.next_back().unwrap()),
        ),
        ("## Messages", "One label", characters(longest(dialled))),
        ("## Messages", "A transport address", characters(transport)),
        ("## Messages", "[provider]", characters(LONGEST_PROVIDER)),
        ("## Prompts", "`text`", characters(LONGEST_PROMPT_TEXT)),
        ("## Prompts", "`url`", characters(LONGEST_PROMPT_URL)),
        ("## Prompts", "`code`", characters(LONGEST_PROMPT_CODE)),
        ("## Prompts", "`answer`", characters(LONGEST_ANSWER)),
        ("## Files", "[name]", characters(named)),
        ("## Standard error", "One line", bytes(LONGEST_DIAGNOSTIC)),
        ("## Standard error", "Lines kept", bytes(MOST_DIAGNOSTICS)),
    ] {
        holds(heading, what, limit);
    }
}

/// The lines of the first block of `page` marked `language`.
fn block(page: &str, language: &str) -> String {
    let after = page.split_once(&format!("```{language}\n")).unwrap().1;
    after.split_once("```").unwrap().0.to_owned()
}

/// DOCS-03: the host hands the options file of the example over as the
/// message shown under it says.
#[test]
fn docs_03_the_example_options_file_becomes_the_example_message() {
    let page = page("options-file.md");
    let installed = Installed::new();
    installed.write_options(block(&page, "toml"));
    let options = installed.snapshot().of(&name("foo")).unwrap();
    let message: Value = serde_json::from_str(&block(&page, "json")).unwrap();
    assert_eq!(json!(options), message["params"]["options"]);
}

/// DOCS-03: the example metadata file is one the host reads, and declares
/// each option as the page says.
#[test]
fn docs_03_the_example_metadata_file_is_read() {
    let text = block(&page("metadata-file.md"), "toml");
    let roles: Vec<Role> = metadata(&text).roles().collect();
    assert_eq!(roles, [Role::Web, Role::Hub, Role::Relay]);
    let file: toml::Table = toml::from_str(&text).unwrap();
    for (key, option) in file["options"].as_table().unwrap() {
        assert!(option["description"].is_str(), "{key}");
        let values = ["default", "example"].map(|word| option.get(word).is_some());
        assert_eq!(values.iter().filter(|given| **given).count(), 1, "{key}");
    }
}

/// The rules for authors by number: the start of each one's title, and
/// whether the host enforces it. Other pages, `c2 plugin check` and other
/// people's documents cite the numbers, so a line here is never renumbered
/// or given to another rule. A new rule is a new line.
const RULES: [(usize, &str, &str); 34] = [
    (1, "Write only messages to stdout", "Host"),
    (2, "Keep the order", "Host"),
    (3, "Answer `hello` truthfully", "Host"),
    (4, "Do nothing because of `hello`", "Author"),
    (5, "Let the contract grow", "Author"),
    (6, "Never read a missing required field", "Author"),
    (7, "Use a capability only when", "Author"),
    (8, "Report a sign-in the whole plugin needs", "Author"),
    (9, "Use `not-signed-in` only", "Author"),
    (10, "Report a provider program that is missing", "Author"),
    (11, "Keep the transport up yourself", "Author"),
    (12, "Answer a `resolve` you cannot answer yet", "Author"),
    (13, "Do not press the user", "Author"),
    (14, "Take your options only from `start`", "Author"),
    (15, "Refuse an option you do not know", "Author"),
    (16, "Never change an option's name", "Author"),
    (17, "Never drop an option", "Author"),
    (18, "Never ignore an option that narrows access", "Author"),
    (19, "Declare every option", "Author"),
    (20, "Take the closing of stdin as", "Author"),
    (21, "Take down everything you started", "Host"),
    (22, "Survive a kill at any time", "Author"),
    (23, "Run only when started with `serve`", "Author"),
    (24, "Do not rely on the working directory", "Author"),
    (25, "Expect [several of your processes]", "Author"),
    (26, "The credential rule", "Author"),
    (27, "Private by default", "Author"),
    (28, "Safe for anyone to run", "Author"),
    (29, "No control interface of your own", "Author"),
    (30, "A helper program gives nothing on its own", "Author"),
    (31, "Never decide who gets in", "Author"),
    (32, "Carry no [session]", "Author"),
    (33, "In the [web role]", "Author"),
    (34, "Say what is weak", "Author"),
];

/// DOCS-03: each rule for authors keeps its number, its place to link to
/// and who keeps it.
#[test]
fn docs_03_the_rules_keep_their_numbers() {
    let page = page("rules.md");
    let shown = page.lines().filter(|line| line.starts_with("| <a id="));
    let mut shown: Vec<Vec<&str>> = shown
        .map(|line| line.trim_matches('|').split(" | ").map(str::trim).collect())
        .collect();
    shown.sort_by_key(|row| row[0].rsplit('>').next().unwrap().parse::<usize>().unwrap());
    assert_eq!(shown.len(), RULES.len());
    for (row, (number, title, kept_by)) in shown.iter().zip(RULES) {
        assert_eq!(row[0], format!("<a id=\"rule-{number}\"></a>{number}"));
        assert!(row[1].starts_with(&format!("**{title}")), "{number}");
        assert_eq!(row[2], kept_by, "{number}");
    }
}
