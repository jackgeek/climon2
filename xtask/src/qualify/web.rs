//! The web monitor's acceptance documents
//! (docs/for-humans/behaviour/web-monitor/; #1328, spec #1300), read so
//! that these checks can hold the repository to them:
//!
//! - **The security goals table** (`acceptance.md`, "Security goals"): every
//!   goal of the threat model has a row, every row names scenarios that the
//!   four scenario documents list, and a goal not marked as shown in a
//!   browser only has a scenario at the Web layer.
//! - **The places on Windows** (`acceptance.md`, "Windows"): `on_windows`.
//! - **The Windows pages** (docs/for-humans/windows/): `windows_pages`.
//! - **The crate READMEs' claims**: a README row that names a web monitor
//!   scenario names the layers it proves, each one the scenario requires,
//!   and tests that exist.
//!
//! Qualification does not record these scenarios yet: only the checks read
//! them.

mod on_windows;
mod windows_pages;

use super::sources::{cells, tests};
use std::collections::{BTreeMap, BTreeSet};

/// The four documents that hold the web monitor's scenarios, in the order
/// the folder's README lists them.
const DOCUMENTS: [&str; 4] = [
    "docs/for-humans/behaviour/web-monitor/acceptance-access.md",
    "docs/for-humans/behaviour/web-monitor/acceptance-sessions.md",
    "docs/for-humans/behaviour/web-monitor/acceptance-interface.md",
    "docs/for-humans/behaviour/web-monitor/acceptance-commands.md",
];
/// The rules of evidence, which hold the security goals table.
const CRITERIA: &str = "docs/for-humans/behaviour/web-monitor/acceptance.md";
const THREAT_MODEL: &str = "docs/for-humans/threat-model.md";

/// A layer a web monitor scenario can require (`acceptance.md`, "Evidence
/// policy").
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Layer {
    Contract,
    Web,
    Page,
    Measure,
}

impl Layer {
    const ALL: [Self; 4] = [Self::Contract, Self::Web, Self::Page, Self::Measure];

    fn name(self) -> &'static str {
        match self {
            Self::Contract => "Contract",
            Self::Web => "Web",
            Self::Page => "Page",
            Self::Measure => "Measure",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|layer| layer.name() == name)
    }
}

/// One scenario row: its ID and the layers it must pass at. `all_browsers`
/// is a `Page, all` row's: its Page layer runs in all three browsers.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Scenario {
    id: String,
    layers: BTreeSet<Layer>,
    all_browsers: bool,
}

/// Whether `text` is a web monitor scenario ID: `W` and one to six more
/// capitals, a hyphen and two digits, such as `WSIGN-04` or `WTOAST-01`,
/// and `-W` after them for a Windows form, such as `WREQ-01-W`.
fn is_id(text: &str) -> bool {
    let text = text.strip_suffix("-W").unwrap_or(text);
    let Some((family, number)) = text.split_once('-') else {
        return false;
    };
    let family = family.starts_with('W')
        && (2..=7).contains(&family.len())
        && family.bytes().all(|b| b.is_ascii_uppercase());
    family && number.len() == 2 && number.bytes().all(|b| b.is_ascii_digit())
}

/// Whether `text` was meant as an ID, well formed or not: capitals, a
/// hyphen and a digit, so that `WSIGN-4` and `Wsign-04` are caught rather
/// than read as prose.
fn looks_like_id(text: &str) -> bool {
    let Some((family, number)) = text.split_once('-') else {
        return false;
    };
    family.starts_with(|c: char| c.is_ascii_uppercase())
        && family.bytes().all(|b| b.is_ascii_alphabetic())
        && number.starts_with(|c: char| c.is_ascii_digit())
}

/// The ID's family: `WSIGN` of `WSIGN-04`.
fn family(id: &str) -> &str {
    id.split_once('-').map_or(id, |(family, _)| family)
}

/// The words of `text` that start with a capital: the IDs it names, and
/// any capitalised word beside them. Hyphens join a word.
fn capitalised(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter(|word| word.starts_with(|c: char| c.is_ascii_uppercase()))
}

/// A layers cell: `Web`, `Contract, Web`, `Page, all`. `all` follows
/// `Page` alone, last, once.
fn layers(id: &str, cell: &str) -> Result<(BTreeSet<Layer>, bool), String> {
    let (cell, all_browsers) = all_browsers(cell);
    let mut layers = BTreeSet::new();
    for name in cell.split(',').map(str::trim) {
        let layer = Layer::parse(name).ok_or_else(|| format!("{id}: unknown layer {name:?}"))?;
        if !layers.insert(layer) {
            return Err(format!("{id}: layer {name} is named twice"));
        }
    }
    Ok((layers, all_browsers))
}

/// A layers cell without its closing `all`, and whether `Page` had one.
fn all_browsers(cell: &str) -> (&str, bool) {
    match cell.strip_suffix(", all") {
        Some(rest) if rest.ends_with("Page") => (rest, true),
        _ => (cell, false),
    }
}

/// The scenario of a row whose first cell was meant as an ID.
fn scenario(id: &str, row: &[&str]) -> Result<Scenario, String> {
    if !is_id(id) {
        return Err(format!("malformed scenario ID {id}"));
    }
    let [_, _, _, _, cell] = row else {
        return Err(format!(
            "{id}: a scenario row has five cells: ID, setup and action, result, decisions and layers"
        ));
    };
    let (layers, all_browsers) = layers(id, cell)?;
    Ok(Scenario {
        id: id.to_owned(),
        layers,
        all_browsers,
    })
}

/// Every scenario row of `document`: each table row whose first cell was
/// meant as an ID. Headers and other tables are not scenarios.
fn rows(document: &str) -> Result<Vec<Scenario>, String> {
    document
        .lines()
        .filter_map(|line| {
            let row = cells(line)?;
            let id = row[0].trim_matches('`');
            looks_like_id(id).then(|| scenario(id, &row))
        })
        .collect()
}

/// The scenarios of the four documents, each given with its path, in
/// order. A malformed row, an ID listed twice or a Windows form with no
/// scenario of its own is an error naming the document.
fn scenarios(documents: &[(&str, &str)]) -> Result<Vec<Scenario>, String> {
    let mut scenarios = Vec::new();
    for (path, document) in documents {
        let rows = rows(document).map_err(|error| format!("{path}: {error}"))?;
        add(path, rows, &mut scenarios)?;
    }
    windows_forms(&scenarios)?;
    Ok(scenarios)
}

/// Appends `rows`, read from `path`, to `scenarios`: an ID already there is
/// an error.
fn add(path: &str, rows: Vec<Scenario>, scenarios: &mut Vec<Scenario>) -> Result<(), String> {
    for row in rows {
        if scenarios.iter().any(|seen| seen.id == row.id) {
            return Err(format!("{path}: scenario {} is listed twice", row.id));
        }
        scenarios.push(row);
    }
    Ok(())
}

/// An error naming the first Windows form whose scenario is not listed.
fn windows_forms(scenarios: &[Scenario]) -> Result<(), String> {
    let ids: BTreeSet<&str> = scenarios
        .iter()
        .map(|scenario| scenario.id.as_str())
        .collect();
    let orphan = ids.iter().find(|id| {
        id.strip_suffix("-W")
            .is_some_and(|base| !ids.contains(base))
    });
    match orphan {
        Some(form) => Err(format!("{form} is a Windows form of no scenario")),
        None => Ok(()),
    }
}

/// Every goal the threat model defines, as `(THR-01, Revocation)`, from
/// the lines that open one: `<a id="thr-01"></a>**THR-01 Revocation.**`.
fn defined_goals(threat_model: &str) -> Vec<(String, String)> {
    threat_model
        .lines()
        .filter(|line| line.starts_with("<a id=\"thr-"))
        .filter_map(|line| {
            let (_, bold) = line.split_once("**")?;
            let (title, _) = bold.split_once(".**")?;
            let (id, name) = title.split_once(' ')?;
            Some((id.to_owned(), name.to_owned()))
        })
        .collect()
}

/// One row of the security goals table.
#[derive(Debug)]
struct GoalRow<'a> {
    id: &'a str,
    name: &'a str,
    /// The capitalised words of its Scenarios cell, IDs or meant as IDs.
    scenarios: Vec<&'a str>,
    /// What its Browser only cell says: empty or `Yes`.
    browser_only: &'a str,
}

/// The rows of the security goals table: the three-cell rows whose first
/// cell is a goal.
fn goal_rows(criteria: &str) -> Vec<GoalRow<'_>> {
    criteria
        .lines()
        .filter_map(cells)
        .filter_map(|row| match row[..] {
            [goal, scenarios, browser_only] if goal.starts_with("THR-") => {
                let (id, name) = goal.split_once(' ').unwrap_or((goal, ""));
                Some(GoalRow {
                    id,
                    name,
                    scenarios: capitalised(scenarios).collect(),
                    browser_only,
                })
            }
            _ => None,
        })
        .collect()
}

/// Whether a goal's row marks it as shown in a browser only.
fn browser_only(row: &GoalRow<'_>) -> Result<bool, String> {
    match row.browser_only {
        "" => Ok(false),
        "Yes" => Ok(true),
        other => Err(format!(
            "{}: Browser only says {other:?}, not Yes or nothing",
            row.id
        )),
    }
}

/// The scenarios a goal's row names, and a problem for each word meant as
/// an ID that names none.
fn named<'s>(
    row: &GoalRow<'_>,
    scenarios: &BTreeMap<&str, &'s Scenario>,
) -> (Vec<&'s Scenario>, Vec<String>) {
    let goal = row.id;
    let mut named = Vec::new();
    let mut problems = Vec::new();
    for id in &row.scenarios {
        match scenarios.get(id) {
            Some(scenario) => named.push(*scenario),
            None if is_id(id) => problems.push(format!(
                "{goal} names {id}, which no acceptance document lists"
            )),
            None => problems.push(format!("{goal} names {id}, which is not a scenario ID")),
        }
    }
    (named, problems)
}

/// The goal's problem if its scenarios miss the layer it needs: Web, or
/// Page for a goal shown in a browser only.
fn coverage(goal: &str, browser_only: bool, named: &[&Scenario]) -> Option<String> {
    let at = |layer| {
        named
            .iter()
            .any(|scenario| scenario.layers.contains(&layer))
    };
    match (browser_only, at(Layer::Web), at(Layer::Page)) {
        (false, false, _) => Some(format!(
            "{goal} has no scenario at the Web layer and is not marked browser only"
        )),
        (true, _, false) => Some(format!(
            "{goal} is marked browser only and has no scenario at the Page layer"
        )),
        _ => None,
    }
}

/// What is wrong with one goal's row, given every scenario by ID.
fn row_problems(row: &GoalRow<'_>, scenarios: &BTreeMap<&str, &Scenario>) -> Vec<String> {
    let mut problems = Vec::new();
    let browser_only = browser_only(row).unwrap_or_else(|problem| {
        problems.push(problem);
        false
    });
    if row.scenarios.is_empty() {
        problems.push(format!("{} has no scenario", row.id));
    }
    let (named, unknown) = named(row, scenarios);
    problems.extend(unknown);
    problems.extend(coverage(row.id, browser_only, &named));
    problems
}

/// The problem with how many rows the table gives the goal `id` named
/// `name`, and with the name they give it: none if one row names it so.
fn rows_of(id: &str, name: &str, rows: &[GoalRow<'_>]) -> Option<String> {
    let listed: Vec<&GoalRow<'_>> = rows.iter().filter(|row| row.id == id).collect();
    match listed[..] {
        [] => Some(format!(
            "{id} {name} has no row in the security goals table"
        )),
        [row] if row.name != name => Some(format!(
            "{id} is {name:?} in the threat model and {:?} in the table",
            row.name
        )),
        [_] => None,
        _ => Some(format!("{id} has {} rows in the table", listed.len())),
    }
}

/// Everything wrong with the security goals table of `criteria` against
/// the goals `threat_model` defines and the scenarios: a goal with no row,
/// or two, or another name; a row for no goal; and each row's own
/// problems. Nothing wrong is an empty list.
fn goal_problems(threat_model: &str, criteria: &str, scenarios: &[Scenario]) -> Vec<String> {
    let by_id: BTreeMap<&str, &Scenario> = scenarios
        .iter()
        .map(|scenario| (scenario.id.as_str(), scenario))
        .collect();
    let goals = defined_goals(threat_model);
    let rows = goal_rows(criteria);
    let mut problems: Vec<String> = goals
        .iter()
        .filter_map(|(id, name)| rows_of(id, name, &rows))
        .collect();
    for row in &rows {
        if !goals.iter().any(|(id, _)| id == row.id) {
            problems.push(format!("{} is not a goal of the threat model", row.id));
        }
        problems.extend(row_problems(row, &by_id));
    }
    problems
}

/// One README row's claim of one scenario: the layers it says its tests
/// prove, whether they only supplement the scenario's evidence (a crate's
/// own tests of a part, which prove no layer), and the tests.
#[derive(Clone, Debug, Eq, PartialEq)]
struct Claim {
    id: String,
    layers: BTreeSet<Layer>,
    supplement: bool,
    tests: Vec<String>,
}

/// The claims of one README row whose first cell names a scenario of a
/// web monitor family before its first colon: `WREQ-01 Web: …` or
/// `WREQ-02 and WREQ-03 Contract, Web: …`. Every ID before the colon
/// takes every layer named there, and is a supplement if the word
/// `supplement` is there: `WKEY-03 (Library supplement, #1320): …`. The
/// tests are the backticked test names of the row's other cells. None if the row names no such scenario.
fn row_claims(row: &[&str], families: &BTreeSet<&str>) -> Option<Vec<Claim>> {
    let (first, rest) = row.split_first()?;
    let head = first.split(':').next().unwrap_or_default();
    let ids: Vec<&str> = capitalised(head)
        .filter(|word| families.contains(family(word)))
        .collect();
    if ids.is_empty() {
        return None;
    }
    let layers: BTreeSet<Layer> = head
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter_map(Layer::parse)
        .collect();
    let supplement = head.contains("supplement");
    let tests = tests(&rest.join(" | "));
    Some(
        ids.into_iter()
            .map(|id| Claim {
                id: id.to_owned(),
                layers: layers.clone(),
                supplement,
                tests: tests.clone(),
            })
            .collect(),
    )
}

/// What is wrong with the scenario a claim names: none listed, or layers
/// it does not require.
fn scenario_problems(claim: &Claim, scenarios: &BTreeMap<&str, &Scenario>) -> Vec<String> {
    let id = &claim.id;
    match scenarios.get(id.as_str()) {
        None => vec![format!("claims {id}, which no acceptance document lists")],
        Some(scenario) => claim
            .layers
            .difference(&scenario.layers)
            .map(|layer| {
                format!(
                    "claims {id} at {}, a layer it does not require",
                    layer.name()
                )
            })
            .collect(),
    }
}

/// What is wrong with a claim's tests: none, or one whose path ends in a
/// name not in `defined`.
fn test_problems(claim: &Claim, defined: &BTreeSet<String>) -> Vec<String> {
    let id = &claim.id;
    if claim.tests.is_empty() {
        return vec![format!("claims {id} with no test")];
    }
    claim
        .tests
        .iter()
        .filter(|test| {
            let path = test.trim_end_matches("::*");
            !defined.contains(path.rsplit("::").next().unwrap_or(path))
        })
        .map(|test| format!("claims {id} with `{test}`, which no crate defines"))
        .collect()
}

/// What is wrong with one claim, given every scenario by ID and every name
/// a test path can end in.
fn claim_problems(
    claim: &Claim,
    scenarios: &BTreeMap<&str, &Scenario>,
    defined: &BTreeSet<String>,
) -> Vec<String> {
    let mut problems = scenario_problems(claim, scenarios);
    if claim.layers.is_empty() && !claim.supplement {
        problems.push(format!("claims {} at no layer", claim.id));
    }
    problems.extend(test_problems(claim, defined));
    problems
}

/// Every web monitor claim of `readme`, and everything wrong with them,
/// each problem starting with `source`. `defined` holds every function and
/// module name, and every Rust file's stem, a test path can end in.
fn readme_claims(
    readme: &str,
    source: &str,
    scenarios: &[Scenario],
    defined: &BTreeSet<String>,
) -> (Vec<Claim>, Vec<String>) {
    let by_id: BTreeMap<&str, &Scenario> = scenarios
        .iter()
        .map(|scenario| (scenario.id.as_str(), scenario))
        .collect();
    let families: BTreeSet<&str> = scenarios
        .iter()
        .map(|scenario| family(&scenario.id))
        .collect();
    let claims: Vec<Claim> = readme
        .lines()
        .filter_map(cells)
        .filter_map(|row| row_claims(&row, &families))
        .flatten()
        .collect();
    let problems = claims
        .iter()
        .flat_map(|claim| claim_problems(claim, &by_id, defined))
        .map(|problem| format!("{source}: {problem}"))
        .collect();
    (claims, problems)
}

/// The names `source`, Rust code, defines with `fn` or `mod`.
fn definitions(source: &str) -> Vec<&str> {
    let words: Vec<&str> = source
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|word| !word.is_empty())
        .collect();
    words
        .windows(2)
        .filter(|pair| matches!(pair[0], "fn" | "mod"))
        .map(|pair| pair[1])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::Path};

    pub(super) fn root() -> &'static Path {
        Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
    }

    pub(super) fn read(path: &str) -> String {
        fs::read_to_string(root().join(path)).unwrap()
    }

    /// The scenarios of the repository's four documents.
    pub(super) fn documented() -> Vec<Scenario> {
        let texts = DOCUMENTS.map(read);
        let documents: Vec<(&str, &str)> = DOCUMENTS
            .iter()
            .zip(&texts)
            .map(|(path, text)| (*path, text.as_str()))
            .collect();
        scenarios(&documents).unwrap()
    }

    /// Every name a test path in the repository can end in: what each Rust
    /// file under `crates/` and `xtask/` defines, and each file's stem.
    fn defined() -> BTreeSet<String> {
        fn walk(directory: &Path, defined: &mut BTreeSet<String>) {
            for entry in fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    walk(&path, defined);
                } else if path.extension().is_some_and(|extension| extension == "rs") {
                    let source = fs::read_to_string(&path).unwrap();
                    defined.extend(definitions(&source).into_iter().map(str::to_owned));
                    defined.insert(path.file_stem().unwrap().to_string_lossy().into_owned());
                }
            }
        }
        let mut defined = BTreeSet::new();
        walk(&root().join("crates"), &mut defined);
        walk(&root().join("xtask/src"), &mut defined);
        defined
    }

    pub(super) fn scenario(id: &str, layers: &[Layer]) -> Scenario {
        Scenario {
            id: id.into(),
            layers: layers.iter().copied().collect(),
            all_browsers: false,
        }
    }

    /// EV6 (spec #1300, Testing Decisions): every goal of the threat model
    /// has a row in the security goals table, and each row names scenarios
    /// of the four documents, one at the Web layer unless it is marked as
    /// shown in a browser only, in which case one at the Page layer.
    #[test]
    fn every_security_goal_has_a_web_scenario_or_is_shown_in_a_browser_only() {
        let problems = goal_problems(&read(THREAT_MODEL), &read(CRITERIA), &documented());
        assert_eq!(problems, Vec::<String>::new());
        assert_eq!(goal_rows(&read(CRITERIA)).len(), 19, "THR-01 to THR-19");
    }

    /// The four documents' scenario rows are well formed, with known
    /// layers, no ID twice and every Windows form beside its scenario. The
    /// spec counts 187 scenarios; with their Windows forms there are more.
    #[test]
    fn the_web_monitor_documents_list_well_formed_scenarios() {
        let scenarios = documented();
        let plain = scenarios.iter().filter(|s| !s.id.ends_with("-W")).count();
        assert!(plain >= 187, "{plain} scenarios");
        assert!(scenarios.iter().any(|s| s.all_browsers));
        assert!(scenarios.iter().any(|s| s.layers.contains(&Layer::Measure)));
    }

    /// The `xtask` check of the crate READMEs learns the four web monitor
    /// documents: every README row naming a web monitor scenario claims
    /// layers the scenario requires, with tests that exist. `climon2-web`'s
    /// README lists the scenarios executed so far.
    #[test]
    fn crate_readmes_claim_web_scenarios_at_their_layers_with_real_tests() {
        let scenarios = documented();
        let defined = defined();
        let mut claimed = BTreeSet::new();
        let mut problems = Vec::new();
        for readme in super::super::readmes(root()).unwrap() {
            let source = readme.strip_prefix(root()).unwrap().display().to_string();
            let text = fs::read_to_string(&readme).unwrap();
            let (claims, found) = readme_claims(&text, &source, &scenarios, &defined);
            problems.extend(found);
            claimed.extend(claims.into_iter().map(|claim| (source.clone(), claim.id)));
        }
        assert_eq!(problems, Vec::<String>::new());
        let web = "crates/climon2-web/README.md".to_owned();
        for id in ["WREQ-01", "WLIFE-01", "WCMD-08"] {
            assert!(claimed.contains(&(web.clone(), id.to_owned())), "{id}");
        }
    }

    #[test]
    fn ids_are_w_families_with_two_digits_and_an_optional_windows_form() {
        for id in ["WREQ-01", "WUI-12", "WTOAST-03", "WREQ-01-W"] {
            assert!(is_id(id), "{id}");
        }
        for id in [
            "REQ-01",
            "WREQ-1",
            "WREQ-001",
            "Wreq-01",
            "WREQ01",
            "WREQ-01-X",
            "W-01",
            "WABCDEFG-01",
        ] {
            assert!(!is_id(id), "{id}");
        }
        assert!(looks_like_id("WSIGN-4") && looks_like_id("Wsign-04") && !looks_like_id("ID"));
        assert!(!looks_like_id("W1-01") && !looks_like_id("WREQ-x"));
    }

    #[test]
    fn rows_give_their_layers_and_whether_every_browser_runs_them() {
        let document = "| Layer | Required meaning |
|---|---|
| Web | The packaged web monitor. |

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WREQ-01 | Start. | Listens. | R1-3 | Web |
| `WREQ-10` | Frame. | Refused. | A11 | Page, all |
| WREQ-11 | Load. | One origin. | A4 | Contract, Web, Page, all |
| WMEAS-01 | Connect 16. | Inside. | M3 | Measure |
";
        let read = scenarios(&[("a.md", document)]).unwrap();
        let mut all = scenario("WREQ-10", &[Layer::Page]);
        all.all_browsers = true;
        let mut both = scenario("WREQ-11", &[Layer::Contract, Layer::Web, Layer::Page]);
        both.all_browsers = true;
        assert_eq!(
            read,
            [
                scenario("WREQ-01", &[Layer::Web]),
                all,
                both,
                scenario("WMEAS-01", &[Layer::Measure]),
            ]
        );
    }

    /// The document check's cases that must fail.
    #[test]
    fn malformed_documents_fail_naming_the_document() {
        let row = |id: &str, layers: &str| format!("| {id} | S. | R. | D | {layers} |\n");
        let fails = |documents: &[(&str, &str)], error: &str| {
            assert_eq!(scenarios(documents).unwrap_err(), error);
        };
        fails(
            &[("a.md", &row("WSIGN-4", "Web"))],
            "a.md: malformed scenario ID WSIGN-4",
        );
        fails(
            &[("a.md", "| WSIGN-04 | S. | R. | Web |\n")],
            "a.md: WSIGN-04: a scenario row has five cells: ID, setup and action, result, decisions and layers",
        );
        fails(
            &[("a.md", &row("WSIGN-04", "Browser"))],
            "a.md: WSIGN-04: unknown layer \"Browser\"",
        );
        fails(
            &[("a.md", &row("WSIGN-04", ""))],
            "a.md: WSIGN-04: unknown layer \"\"",
        );
        fails(
            &[("a.md", &row("WSIGN-04", "Web, all"))],
            "a.md: WSIGN-04: unknown layer \"all\"",
        );
        fails(
            &[("a.md", &row("WSIGN-04", "Page, all, all"))],
            "a.md: WSIGN-04: unknown layer \"all\"",
        );
        fails(
            &[("a.md", &row("WSIGN-04", "Web, Web"))],
            "a.md: WSIGN-04: layer Web is named twice",
        );
        let one = row("WSIGN-04", "Web");
        fails(
            &[("a.md", &one), ("b.md", &one)],
            "b.md: scenario WSIGN-04 is listed twice",
        );
        fails(
            &[("a.md", &row("WSIGN-05-W", "Web"))],
            "WSIGN-05-W is a Windows form of no scenario",
        );
        let form = format!("{one}{}", row("WSIGN-04-W", "Web"));
        assert_eq!(scenarios(&[("a.md", &form)]).unwrap().len(), 2);
    }

    const THREATS: &str = "## Security goals

<a id=\"thr-01\"></a>**THR-01 Revocation.** The user can revoke.

<a id=\"thr-02\"></a>**THR-02 Nothing kept in the browser.** The web view stores.

See [THR-01](#thr-01).
";

    fn web_and_page() -> Vec<Scenario> {
        vec![
            scenario("WREV-01", &[Layer::Web, Layer::Page]),
            scenario("WLOSS-05", &[Layer::Page]),
            scenario("WACC-01", &[Layer::Contract]),
        ]
    }

    fn table(rows: &str) -> String {
        format!("| Goal | Scenarios | Browser only |\n|---|---|---|\n{rows}")
    }

    #[test]
    fn the_threat_model_defines_its_goals_where_it_opens_them() {
        assert_eq!(
            defined_goals(THREATS),
            [
                ("THR-01".to_owned(), "Revocation".to_owned()),
                (
                    "THR-02".to_owned(),
                    "Nothing kept in the browser".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn a_table_with_a_web_scenario_or_a_browser_only_mark_for_each_goal_passes() {
        let rows = table(
            "| THR-01 Revocation | WREV-01, and the blanket check | |
| THR-02 Nothing kept in the browser | WLOSS-05, WACC-01 | Yes |
",
        );
        assert_eq!(
            goal_problems(THREATS, &rows, &web_and_page()),
            Vec::<String>::new()
        );
    }

    /// The goals check's cases that must fail, each naming the goal.
    #[test]
    fn a_goal_without_a_web_scenario_or_a_row_fails() {
        let check = |rows: &str| goal_problems(THREATS, &table(rows), &web_and_page());
        let browser = "| THR-02 Nothing kept in the browser | WLOSS-05 | Yes |\n";
        let with = |revocation: &str| check(&format!("{revocation}{browser}"));
        assert_eq!(
            with("| THR-01 Revocation | WLOSS-05, WACC-01 | |\n"),
            ["THR-01 has no scenario at the Web layer and is not marked browser only"]
        );
        assert_eq!(
            with("| THR-01 Revocation | and the blanket check | |\n"),
            [
                "THR-01 has no scenario",
                "THR-01 has no scenario at the Web layer and is not marked browser only"
            ]
        );
        assert_eq!(
            with("| THR-01 Revocation | WREV-01, WREV-99 | |\n"),
            ["THR-01 names WREV-99, which no acceptance document lists"]
        );
        assert_eq!(
            with("| THR-01 Revocation | WREV-01, WREV-1 | |\n"),
            ["THR-01 names WREV-1, which is not a scenario ID"]
        );
        assert_eq!(
            with("| THR-01 Revocation | WACC-01 | No |\n"),
            [
                "THR-01: Browser only says \"No\", not Yes or nothing",
                "THR-01 has no scenario at the Web layer and is not marked browser only"
            ]
        );
        assert_eq!(
            with("| THR-01 Revocations | WREV-01 | |\n"),
            ["THR-01 is \"Revocation\" in the threat model and \"Revocations\" in the table"]
        );
        assert_eq!(
            check(browser),
            ["THR-01 Revocation has no row in the security goals table"]
        );
        let revocation = "| THR-01 Revocation | WREV-01 | |\n";
        assert_eq!(
            check(&format!("{revocation}{revocation}{browser}")),
            ["THR-01 has 2 rows in the table"]
        );
        assert_eq!(
            check(&format!(
                "{revocation}| THR-02 Nothing kept in the browser | WACC-01 | Yes |\n"
            )),
            ["THR-02 is marked browser only and has no scenario at the Page layer"]
        );
        assert_eq!(
            check(&format!(
                "{revocation}{browser}| THR-20 Extra | WREV-01 | |\n"
            )),
            ["THR-20 is not a goal of the threat model"]
        );
    }

    fn names(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|name| (*name).to_owned()).collect()
    }

    #[test]
    fn readme_rows_claim_their_scenarios_at_the_layers_named_before_the_colon() {
        let readme = "| Scenario | Named test |
|---|---|
| WREV-01 Web: revoked at once | `wrev_01_closes` (`climon2-e2e/tests/web.rs`) |
| WREV-01 and WACC-01 Contract, Web: both (WLOSS-05 elsewhere) | `web::wacc_01::*` |
| LIB-01 Library: the monitor's | `installed_library_loads` |
| WIN-01 Contract: Windows | `win_01_closes` |
| Module | `start` |
";
        let (claims, problems) = readme_claims(
            readme,
            "x/README.md",
            &web_and_page(),
            &names(&["wrev_01_closes", "wacc_01"]),
        );
        let claim = |id: &str, layers: &[Layer], test: &str| Claim {
            id: id.into(),
            layers: layers.iter().copied().collect(),
            supplement: false,
            tests: vec![test.into()],
        };
        let both = [Layer::Contract, Layer::Web];
        assert_eq!(
            claims,
            [
                claim("WREV-01", &[Layer::Web], "wrev_01_closes"),
                claim("WREV-01", &both, "web::wacc_01::*"),
                claim("WACC-01", &both, "web::wacc_01::*"),
            ]
        );
        assert_eq!(
            problems,
            [
                "x/README.md: claims WREV-01 at Contract, a layer it does not require",
                "x/README.md: claims WACC-01 at Web, a layer it does not require",
            ]
        );
    }

    /// The README check's cases that must fail, each naming the README.
    #[test]
    fn a_claim_of_an_unknown_scenario_or_test_or_with_no_layer_fails() {
        let check = |row: &str| {
            readme_claims(
                row,
                "x/README.md",
                &web_and_page(),
                &names(&["wrev_01_closes"]),
            )
            .1
        };
        assert_eq!(
            check("| WREV-02 Web: | `wrev_01_closes` |\n"),
            ["x/README.md: claims WREV-02, which no acceptance document lists"]
        );
        assert_eq!(
            check("| WREV-01: revoked | `wrev_01_closes` |\n"),
            ["x/README.md: claims WREV-01 at no layer"]
        );
        assert_eq!(
            check("| WREV-01 (Library supplement, #1): part | `wrev_01_closes` |\n"),
            Vec::<String>::new()
        );
        assert_eq!(
            check("| WREV-01 (Library supplement, #1): part | `wrev_01_gone` |\n"),
            ["x/README.md: claims WREV-01 with `wrev_01_gone`, which no crate defines"]
        );
        assert_eq!(
            check("| WREV-01 Web: revoked | none yet |\n"),
            ["x/README.md: claims WREV-01 with no test"]
        );
        assert_eq!(
            check("| WREV-01 Web: revoked | `wrev_01_gone` |\n"),
            ["x/README.md: claims WREV-01 with `wrev_01_gone`, which no crate defines"]
        );
        assert_eq!(
            check("| WLOSS-05 Web: | `wrev_01_closes` |\n"),
            ["x/README.md: claims WLOSS-05 at Web, a layer it does not require"]
        );
    }

    #[test]
    fn definitions_are_the_names_after_fn_and_mod() {
        let source = "mod support;\n#[test]\nfn wreq_01_listens() { let fn_name = 1; }\npub(crate) fn run<T>() {}\n// the last fn\n";
        assert_eq!(definitions(source), ["support", "wreq_01_listens", "run"]);
    }
}
