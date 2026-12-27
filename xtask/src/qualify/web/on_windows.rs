//! Where each Web scenario of the web monitor runs on Windows (#1440): the
//! two tables of `acceptance.md`, "Windows", held to the scenario documents,
//! to the steps of check.yml's `windows-test` job and to the tests. Every
//! scenario at the Web layer has a place: a test file that this job runs and
//! that has a test of it there, or a Windows form that has one and a reason.
use super::{
    super::sources::{cells, hooked_only, is_test_fn},
    Layer, Scenario, capitalised, is_id,
};
use std::collections::{BTreeMap, BTreeSet};

/// What a step sets that runs its tests against the release zip, whose
/// programs have no test hooks.
const ZIP: &str = "CLIMON2_E2E_ARCHIVE";

/// The rows of two cells of `criteria` whose first cell, without its
/// backticks, passes `first`.
pub(super) fn pairs(criteria: &str, first: impl Fn(&str) -> bool) -> Vec<(&str, &str)> {
    let rows = criteria.lines().filter_map(cells);
    let rows = rows.filter_map(|row| match row[..] {
        [head, rest] => Some((head.trim_matches('`'), rest)),
        _ => None,
    });
    rows.filter(|(head, _)| first(head)).collect()
}

/// The rows of the table of places: a test file of the Web layer without its
/// `.rs`, and what its row names.
fn places(criteria: &str) -> Vec<(&str, Vec<&str>)> {
    pairs(criteria, |head| {
        head.starts_with("web") && head.ends_with(".rs")
    })
    .into_iter()
    .map(|(file, ids)| (file.trim_end_matches(".rs"), capitalised(ids).collect()))
    .collect()
}

/// The Web scenarios of `scenarios` that no row of `places` names, and what
/// the rows name that is no Web scenario. A scenario that has a Windows form
/// has its place where the form has one.
fn unplaced(places: &[(&str, Vec<&str>)], scenarios: &[Scenario]) -> Vec<String> {
    let web = scenarios
        .iter()
        .filter(|one| one.layers.contains(&Layer::Web));
    let web: BTreeSet<&str> = web.map(|one| one.id.as_str()).collect();
    let named: BTreeSet<&str> = places.iter().flat_map(|(_, ids)| ids).copied().collect();
    let placed = |id: &str| named.contains(id) || named.contains(format!("{id}-W").as_str());
    let missing = web.iter().filter(|id| !placed(id));
    let missing = missing.map(|id| format!("{id} is a Web scenario with no place on Windows"));
    let unknown = named.difference(&web);
    let unknown = unknown.map(|id| format!("{id} has a place on Windows and is no Web scenario"));
    missing.chain(unknown).collect()
}

/// What is wrong with the reasons that `criteria` gives for the Windows forms
/// of `scenarios`: a form without one, and a reason for what is no form.
fn unreasoned(criteria: &str, scenarios: &[Scenario]) -> Vec<String> {
    let forms = scenarios.iter().map(|one| one.id.as_str());
    let forms: BTreeSet<&str> = forms.filter(|id| id.ends_with("-W")).collect();
    let rows = pairs(criteria, |head| is_id(head) && head.ends_with("-W"));
    let reasons: BTreeMap<&str, &str> = rows.into_iter().collect();
    let missing = forms.iter().filter(|form| {
        let reason = reasons.get(*form);
        reason.is_none_or(|reason| reason.is_empty())
    });
    let missing = missing.map(|form| format!("{form} has no reason"));
    let unknown = reasons.keys().filter(|form| !forms.contains(*form));
    let unknown = unknown.map(|form| format!("{form} has a reason and is no Windows form"));
    missing.chain(unknown).collect()
}

/// The steps of the job `name` of `workflow`, each its lines as one text
/// without comments.
fn steps(workflow: &str, name: &str) -> Vec<String> {
    let start = format!("  {name}:");
    let job = workflow.lines().skip_while(|line| *line != start).skip(1);
    let job = job.take_while(|line| line.is_empty() || line.starts_with("    "));
    let mut steps = Vec::new();
    for line in job.filter(|line| !line.trim_start().starts_with('#')) {
        if line.starts_with("      - ") {
            steps.push(String::new());
        }
        if let Some(step) = steps.last_mut() {
            step.push_str(line);
            step.push('\n');
        }
    }
    steps
}

/// Whether `step` has Cargo run the test file `file` of the Web layer.
fn runs(step: &str, file: &str) -> bool {
    step.lines()
        .filter(|line| line.contains("cargo test ") && !line.contains("--no-run"))
        .any(|line| {
            let words: Vec<&str> = line.split_whitespace().collect();
            words.windows(2).any(|pair| pair == ["--test", file])
        })
}

/// What is wrong with how `steps` run `file`, whose tests are `source`: no
/// step does, or it has a test that needs a hook and only the zip's programs,
/// which have none, are given to it.
fn unrun(file: &str, source: &str, steps: &[String]) -> Option<String> {
    let runs: Vec<&String> = steps.iter().filter(|step| runs(step, file)).collect();
    if runs.is_empty() {
        return Some(format!("no step of the Windows Test job runs {file}"));
    }
    let hooked = !hooked_only(source).expect("Rust").is_empty();
    let zip_only = runs.iter().all(|step| step.contains(ZIP));
    (hooked && zip_only).then(|| {
        format!("{file} has a test that needs a test hook, and runs on Windows on the zip only")
    })
}

/// Whether `attributes` leave what they are on out of a Windows build. Any
/// `cfg` but `cfg(windows)` is taken to.
fn not_on_windows(attributes: &[syn::Attribute]) -> bool {
    attributes.iter().any(|attribute| {
        let windows = |cfg: syn::Path| cfg.is_ident("windows");
        attribute.path().is_ident("cfg") && !attribute.parse_args().is_ok_and(windows)
    })
}

/// The scenarios that the tests of `source` which run on Windows say they are
/// of.
fn shown(source: &str) -> BTreeSet<String> {
    let file = syn::parse_file(source).expect("a test file is Rust");
    if not_on_windows(&file.attrs) {
        return BTreeSet::new();
    }
    shown_by(&file.items)
}

/// As [`shown`], for `items` and those of the modules among them.
fn shown_by(items: &[syn::Item]) -> BTreeSet<String> {
    let of = |item: &syn::Item| match item {
        syn::Item::Mod(module) if !not_on_windows(&module.attrs) => module
            .content
            .as_ref()
            .map_or_else(BTreeSet::new, |(_, items)| shown_by(items)),
        syn::Item::Fn(test) if is_test_fn(test) && !not_on_windows(&test.attrs) => {
            let named = named(&test.sig.ident.to_string());
            named.into_iter().chain(headed(&test.attrs)).collect()
        }
        _ => BTreeSet::new(),
    };
    items.iter().flat_map(of).collect()
}

/// The scenario that a test's name starts with: `WREQ-01-W` of
/// `wreq_01_w_no_other_program`.
fn named(test: &str) -> Option<String> {
    let mut words = test.split('_');
    let id = format!("{}-{}", words.next()?, words.next()?).to_uppercase();
    let form = if words.next() == Some("w") { "-W" } else { "" };
    Some(id + form).filter(|id| is_id(id))
}

/// The scenarios that a test's comment names before its first colon:
/// `WCMD-04 (C3), WPUSH-11 (N33): what it shows`.
fn headed(attributes: &[syn::Attribute]) -> Vec<String> {
    let lines = attributes.iter().filter_map(|attribute| {
        let syn::Meta::NameValue(comment) = &attribute.meta else {
            return None;
        };
        let syn::Expr::Lit(line) = &comment.value else {
            return None;
        };
        match &line.lit {
            syn::Lit::Str(line) if comment.path.is_ident("doc") => Some(line.value()),
            _ => None,
        }
    });
    let comment = lines.collect::<Vec<_>>().join("\n");
    let head = comment.split(':').next().unwrap_or_default();
    let ids = capitalised(head).filter(|word| is_id(word));
    ids.map(str::to_owned).collect()
}

/// What is wrong with one row of the table of places: its file, whose tests
/// are `source`, does not run on Windows or shows a scenario there that the
/// row names no more than in name.
fn row_problems(file: &str, ids: &[&str], source: &str, steps: &[String]) -> Vec<String> {
    let shown = shown(source);
    let unshown = ids.iter().filter(|id| !shown.contains(**id));
    let unshown = unshown.map(|id| format!("{file} has no test of {id} that runs on Windows"));
    unrun(file, source, steps)
        .into_iter()
        .chain(unshown)
        .collect()
}

/// Everything wrong with the two tables of `criteria`, given the scenarios,
/// the workflow check.yml and what gives a test file's source.
fn problems(
    criteria: &str,
    scenarios: &[Scenario],
    workflow: &str,
    source: impl Fn(&str) -> Option<String>,
) -> Vec<String> {
    let places = places(criteria);
    let steps = steps(workflow, "windows-test");
    let mut problems = unplaced(&places, scenarios);
    problems.extend(unreasoned(criteria, scenarios));
    for (file, ids) in &places {
        match source(file) {
            Some(source) => problems.extend(row_problems(file, ids, &source, &steps)),
            None => problems.push(format!("there is no test file {file}")),
        }
    }
    problems
}

#[cfg(test)]
mod tests {
    use super::{super::tests as documents, *};

    /// Every scenario that the acceptance documents list at the Web layer
    /// runs in the Windows Test job, or its Windows form does, for a reason
    /// that is stated. A new scenario fails here until it has a place.
    #[test]
    fn every_web_scenario_has_a_place_on_windows() {
        let source = |file: &str| {
            let path = format!("crates/climon2-e2e/tests/{file}.rs");
            std::fs::read_to_string(documents::root().join(path)).ok()
        };
        let problems = problems(
            &documents::read(super::super::CRITERIA),
            &documents::documented(),
            &documents::read(".github/workflows/check.yml").replace("\r\n", "\n"),
            source,
        );
        assert_eq!(problems, Vec::<String>::new());
    }

    const CRITERIA: &str = "| Test file | Scenarios |
|---|---|
| `web_a.rs` | WREQ-01-W, WREQ-02 |

| Windows form | Why |
|---|---|
| WREQ-01-W | Windows differs. |
";

    const WORKFLOW: &str = "jobs:
  windows-test:
    steps:
      - uses: actions/checkout@v4
      # cargo test --test web_b
      - name: On the zip
        run: |
          CLIMON2_E2E_ARCHIVE=\"a.zip\"
          cargo test --locked -p climon2-e2e --test web_a --no-fail-fast
  other:
    steps:
      - run: cargo test --test web_b
";

    const TESTS: &str = "/// WREQ-02 (R1): it answers, as WREQ-03 does.
#[test]
fn it_answers() {}
#[cfg(windows)]
#[test]
fn wreq_01_w_nobody_binds() {}
#[cfg(unix)]
#[test]
fn wreq_04_on_unix() {}
";

    fn listed() -> Vec<Scenario> {
        let web = ["WREQ-01", "WREQ-01-W", "WREQ-02"];
        let web = web.map(|id| documents::scenario(id, &[Layer::Contract, Layer::Web]));
        let page = documents::scenario("WUI-01", &[Layer::Page]);
        web.into_iter().chain([page]).collect()
    }

    fn found(criteria: &str, scenarios: &[Scenario], workflow: &str, tests: &str) -> Vec<String> {
        problems(criteria, scenarios, workflow, |file| {
            (file == "web_a").then(|| tests.to_owned())
        })
    }

    #[test]
    fn tables_that_place_each_web_scenario_have_no_problem() {
        let none = Vec::<String>::new();
        assert_eq!(found(CRITERIA, &listed(), WORKFLOW, TESTS), none);
    }

    #[test]
    fn a_scenario_without_a_place_and_a_place_without_a_scenario_are_problems() {
        let mut more = listed();
        more.push(documents::scenario("WREQ-09", &[Layer::Web]));
        assert_eq!(
            found(CRITERIA, &more, WORKFLOW, TESTS),
            ["WREQ-09 is a Web scenario with no place on Windows"]
        );
        let fewer = &listed()[..2];
        assert_eq!(
            found(CRITERIA, fewer, WORKFLOW, TESTS),
            ["WREQ-02 has a place on Windows and is no Web scenario"]
        );
    }

    #[test]
    fn a_windows_form_without_a_reason_and_a_reason_without_a_form_are_problems() {
        for unsaid in [
            CRITERIA.replace("Windows differs.", ""),
            CRITERIA.replace("| WREQ-01-W | Windows differs. |\n", ""),
        ] {
            assert_eq!(
                found(&unsaid, &listed(), WORKFLOW, TESTS),
                ["WREQ-01-W has no reason"]
            );
        }
        let more = format!("{CRITERIA}| WREQ-02-W | So. |\n");
        assert_eq!(
            found(&more, &listed(), WORKFLOW, TESTS),
            ["WREQ-02-W has a reason and is no Windows form"]
        );
    }

    #[test]
    fn a_file_that_is_missing_or_that_no_windows_step_runs_is_a_problem() {
        let more = CRITERIA.replace("|\n\n", "|\n| `web_b.rs` | WREQ-02 |\n\n");
        assert_eq!(
            found(&more, &listed(), WORKFLOW, TESTS),
            ["there is no test file web_b"]
        );
        for workflow in [
            WORKFLOW.replace("--test web_a", "--test web_ab"),
            WORKFLOW.replace("--no-fail-fast", "--no-run"),
        ] {
            assert_eq!(
                found(CRITERIA, &listed(), &workflow, TESTS),
                ["no step of the Windows Test job runs web_a"]
            );
        }
    }

    /// Such a test returns at once on the zip, and proves nothing there.
    #[test]
    fn a_test_that_needs_a_hook_and_runs_on_the_zip_only_is_a_problem() {
        let hooked = format!("{TESTS}#[test]\nfn on_a_clock() {{ if archive() {{ return; }} }}\n");
        assert_eq!(
            found(CRITERIA, &listed(), WORKFLOW, &hooked),
            ["web_a has a test that needs a test hook, and runs on Windows on the zip only"]
        );
        let step = "      - run: cargo test --test web_a\n  other:";
        let both = WORKFLOW.replace("  other:", step);
        let none = Vec::<String>::new();
        assert_eq!(found(CRITERIA, &listed(), &both, &hooked), none);
    }

    #[test]
    fn a_scenario_whose_tests_do_not_run_on_windows_is_a_problem() {
        let unix = TESTS.replace("#[test]\nfn it", "#[cfg(unix)]\n#[test]\nfn it");
        let of_2 = "web_a has no test of WREQ-02 that runs on Windows";
        assert_eq!(found(CRITERIA, &listed(), WORKFLOW, &unix), [of_2]);
        let whole = format!("#![cfg(any(target_os = \"macos\", target_os = \"linux\"))]\n{TESTS}");
        let of_1 = "web_a has no test of WREQ-01-W that runs on Windows";
        assert_eq!(found(CRITERIA, &listed(), WORKFLOW, &whole), [of_1, of_2]);
        // Named further on in a comment, or in a function that is no test.
        for named in [
            TESTS
                .replace("it answers, as WREQ-03", "it answers")
                .replace("WREQ-02 (R1)", "R1"),
            TESTS.replace("#[test]\nfn it", "fn it"),
        ] {
            assert_eq!(found(CRITERIA, &listed(), WORKFLOW, &named), [of_2]);
        }
    }

    /// A module's tests count as the file's do, unless Windows leaves it out.
    #[test]
    fn the_tests_of_a_module_show_their_scenarios() {
        let inside = |on: &str| shown(&format!("#[cfg({on})]\nmod own {{\n{TESTS}}}\n"));
        assert_eq!(inside("windows"), shown(TESTS));
        assert_eq!(inside("unix"), BTreeSet::new());
    }

    #[test]
    fn a_test_shows_what_its_name_and_the_head_of_its_comment_name() {
        assert_eq!(
            shown(TESTS),
            ["WREQ-01-W", "WREQ-02"].map(String::from).into()
        );
        assert_eq!(named("wreq_02_with_words"), Some("WREQ-02".to_owned()));
        for other in ["wreq", "we_02x", "wreq_2_x"] {
            assert_eq!(named(other), None, "{other}");
        }
    }
}
