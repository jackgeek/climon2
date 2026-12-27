//! What qualification reads from the repository (#122): the acceptance
//! matrix's scenarios, the crate READMEs' scenario-to-test claims, and which
//! packaged tests only run on hook-enabled debug builds.

use super::{Layer, Platform};
use std::collections::BTreeSet;

/// One acceptance-matrix scenario: its ID, setup, required result and
/// required layers (docs/for-humans/behaviour/monitor/acceptance.md), the
/// platforms it is required on, and, for a manual checklist item
/// (docs/for-humans/windows/qualification.md), the hosts each needing a
/// passed record.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Scenario {
    pub(crate) id: String,
    pub(crate) setup: String,
    pub(crate) expected: String,
    pub(crate) layers: Vec<Layer>,
    pub(crate) platforms: Vec<Platform>,
    /// Empty except for a checklist item.
    pub(crate) hosts: Vec<String>,
}

impl Scenario {
    /// Whether it is a manual checklist item: a release candidate publishes
    /// without it.
    pub(crate) fn is_checklist(&self) -> bool {
        !self.hosts.is_empty()
    }
}

/// Whether `text` is a scenario ID: three or four capitals, a hyphen and two
/// digits, such as `ENT-01` or `PERF-01`, and `-W` after them for a
/// scenario's Windows form, such as `RLY-02-W` (#553).
pub(crate) fn is_id(text: &str) -> bool {
    let text = text.strip_suffix("-W").unwrap_or(text);
    let Some((prefix, number)) = text.split_once('-') else {
        return false;
    };
    let capitals =
        (3..=4).contains(&prefix.len()) && prefix.bytes().all(|b| b.is_ascii_uppercase());
    capitals && number.len() == 2 && number.bytes().all(|b| b.is_ascii_digit())
}

/// A Markdown table row's cells, trimmed, or none for any other line.
pub(crate) fn cells(line: &str) -> Option<Vec<&str>> {
    let inner = line.strip_prefix('|')?.strip_suffix('|')?;
    Some(inner.split('|').map(str::trim).collect())
}

/// One scenario row of a matrix: its ID, setup, required result, layer
/// names and hosts (a checklist item's fifth cell; empty otherwise).
struct Row<'a> {
    id: &'a str,
    setup: &'a str,
    expected: &'a str,
    layers: Vec<&'a str>,
    hosts: &'a str,
}

/// A table row's cells as a scenario's ID, setup, required result, layers
/// and hosts, or none if the row has another shape.
type Shape = for<'a> fn(&[&'a str]) -> Option<[&'a str; 5]>;

/// The monitor matrix's shape (ID, setup, required result, layers) and the
/// Windows checklist's, a fifth cell naming its hosts.
fn matrix_shape<'a>(row: &[&'a str]) -> Option<[&'a str; 5]> {
    match *row {
        [id, setup, expected, layers] => Some([id, setup, expected, layers, ""]),
        [id, setup, expected, layers, hosts] => Some([id, setup, expected, layers, hosts]),
        _ => None,
    }
}

/// The monitor-link matrix's shape: ID, setup, required result, the
/// decisions it proves, layers.
fn link_shape<'a>(row: &[&'a str]) -> Option<[&'a str; 5]> {
    match *row {
        [id, setup, expected, _, layers] => Some([id, setup, expected, layers, ""]),
        _ => None,
    }
}

/// Every table row of `matrix` that has `shape` and whose first cell is a
/// scenario ID.
fn rows(matrix: &str, shape: Shape) -> impl Iterator<Item = Row<'_>> {
    matrix.lines().filter_map(cells).filter_map(move |row| {
        let [id, setup, expected, layers, hosts] = shape(&row)?;
        let id = id.trim_matches('`');
        is_id(id).then(|| Row {
            id,
            setup,
            expected,
            layers: layers.split(',').map(str::trim).collect(),
            hosts,
        })
    })
}

/// An error if `id` is already listed in `scenarios` or `others`.
fn once(id: &str, scenarios: &[Scenario], others: &BTreeSet<&str>) -> Result<(), String> {
    let listed = others.contains(id) || scenarios.iter().any(|scenario| scenario.id == id);
    if listed {
        return Err(format!("scenario {id} is listed twice"));
    }
    Ok(())
}

/// `row`'s scenario, required on `platforms` at `layers`.
fn scenario(row: &Row<'_>, layers: Vec<Layer>, platforms: &[Platform]) -> Scenario {
    Scenario {
        id: row.id.to_owned(),
        setup: row.setup.to_owned(),
        expected: row.expected.to_owned(),
        layers,
        platforms: platforms.to_vec(),
        hosts: row
            .hosts
            .split(',')
            .map(str::trim)
            .filter(|host| !host.is_empty())
            .map(str::to_owned)
            .collect(),
    }
}

/// Appends every scenario of `matrix` to `scenarios`, in document order,
/// each required on `platforms`: each row of the [`matrix_shape`]. An unknown layer or an ID
/// already listed, here or before, is an error, never skipped.
pub(crate) fn scenarios(
    matrix: &str,
    platforms: &[Platform],
    scenarios: &mut Vec<Scenario>,
) -> Result<(), String> {
    for row in rows(matrix, matrix_shape) {
        once(row.id, scenarios, &BTreeSet::new())?;
        let layers = row
            .layers
            .iter()
            .map(|&name| {
                Layer::parse(name).ok_or_else(|| format!("{}: unknown layer {name:?}", row.id))
            })
            .collect::<Result<Vec<_>, _>>()?;
        scenarios.push(scenario(&row, layers, platforms));
    }
    Ok(())
}

/// A monitor-link layer's name: the matrix's layers, and `Link`, which only
/// the link crates' own tests prove (none if `name` is `Link`).
fn link_layer(id: &str, name: &str) -> Result<Option<Layer>, String> {
    match (name, Layer::parse(name)) {
        ("Link", _) => Ok(None),
        (_, Some(layer)) => Ok(Some(layer)),
        (_, None) => Err(format!("{id}: unknown layer {name:?}")),
    }
}

/// Appends the monitor-link scenarios that `platforms` qualify
/// (docs/for-humans/behaviour/monitor-link/acceptance.md, "What Windows
/// runs"; #553): each with a Relay or Pair layer, at those layers alone,
/// unless a Windows form (its ID and `-W`) replaces it. Their other layers
/// are proven by the crates' own tests on every platform. Every row's ID
/// counts, recorded or not: one already listed, here or before, is an
/// error, as is an unknown layer.
pub(crate) fn link_scenarios(
    matrix: &str,
    platforms: &[Platform],
    scenarios: &mut Vec<Scenario>,
) -> Result<(), String> {
    let rows: Vec<Row<'_>> = rows(matrix, link_shape).collect();
    let mut seen = BTreeSet::new();
    for row in &rows {
        once(row.id, scenarios, &seen)?;
        seen.insert(row.id);
    }
    for row in &rows {
        let mut layers = Vec::new();
        for name in &row.layers {
            layers.extend(link_layer(row.id, name)?);
        }
        layers.retain(|layer| matches!(layer, Layer::Relay | Layer::Pair));
        let replaced = seen.contains(format!("{}-W", row.id).as_str());
        if !layers.is_empty() && !replaced {
            scenarios.push(scenario(row, layers, platforms));
        }
    }
    Ok(())
}

/// What one README row claims for one scenario: the layers its tests
/// prove, or that they only supplement them (a pure supplement proves no
/// layer, docs/for-humans/behaviour/monitor/acceptance.md "Contract"), and the tests.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Claim {
    pub(crate) id: String,
    pub(crate) layers: Vec<Layer>,
    pub(crate) supplement: bool,
    pub(crate) tests: Vec<String>,
    /// The README the row is in.
    pub(crate) source: String,
}

/// The claims of every scenario-to-test row in `readme` (at `source`) that
/// names a scenario of `ids`. Each ID's layers are named between it and the
/// next ID, before any colon: `DEL-01 (Monitor, Fault: …)` or
/// `LIB-03 Library and Fault: …`. An ID that names none takes the next
/// one's, as in `LIB-03, LIB-04 and LIB-05 Library: …`. Tests are the
/// backticked test names of the row's other cells.
pub(crate) fn claims(readme: &str, source: &str, ids: &BTreeSet<String>) -> Vec<Claim> {
    let mut claims = Vec::new();
    for row in readme.lines().filter_map(cells) {
        let Some((first, rest)) = row.split_first() else {
            continue;
        };
        let tests = tests(&rest.join(" | "));
        if tests.is_empty() {
            continue;
        }
        for (id, layers, supplement) in attributed(first, ids) {
            claims.push(Claim {
                id,
                layers,
                supplement,
                tests: tests.clone(),
                source: source.to_owned(),
            });
        }
    }
    claims
}

/// Each known ID in `cell` with the layers it names (or the next ID's) and
/// whether it is only a supplement.
fn attributed(cell: &str, ids: &BTreeSet<String>) -> Vec<(String, Vec<Layer>, bool)> {
    let found = occurrences(cell, ids);
    let mut attributed: Vec<(String, Vec<Layer>, bool)> = Vec::new();
    let mut inherited = (Vec::new(), false);
    for (index, (id, end)) in found.iter().enumerate().rev() {
        let next = found
            .get(index + 1)
            .map_or(cell.len(), |(_, end)| *end - found[index + 1].0.len());
        let named = named(&cell[*end..next]);
        if !named.0.is_empty() || named.1 {
            inherited = named;
        }
        attributed.push((id.clone(), inherited.0.clone(), inherited.1));
    }
    attributed.reverse();
    attributed
}

/// Every known scenario ID in `cell`, with the byte offset just past it.
fn occurrences(cell: &str, ids: &BTreeSet<String>) -> Vec<(String, usize)> {
    let mut found = Vec::new();
    let bytes = cell.as_bytes();
    for (start, _) in cell.char_indices() {
        let boundary = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        // The longest ID that starts here: `RLY-02-W`, not `RLY-02`, in
        // `RLY-02-W` (#553).
        let candidate = ids
            .iter()
            .filter(|id| boundary && cell[start..].starts_with(id.as_str()))
            .max_by_key(|id| id.len());
        let end = candidate.map(|id| start + id.len());
        let after =
            end.is_some_and(|end| bytes.get(end).is_none_or(|b| !b.is_ascii_alphanumeric()));
        if let (Some(id), Some(end), true) = (candidate, end, after) {
            found.push((id.clone(), end));
        }
    }
    found
}

/// The layers `scope` names before its first colon, and whether it calls
/// itself a supplement.
fn named(scope: &str) -> (Vec<Layer>, bool) {
    let head = scope.split(':').next().unwrap_or_default();
    let layers = Layer::ALL
        .into_iter()
        .filter(|layer| head.contains(layer.name()))
        .collect();
    (layers, head.contains("supplement"))
}

/// The backticked test names in `cell`: snake-case paths, optionally ending
/// in `::*`; file names, crate names and other code are not tests.
pub(crate) fn tests(cell: &str) -> Vec<String> {
    cell.split('`')
        .skip(1)
        .step_by(2)
        .filter(|token| is_test(token))
        .map(str::to_owned)
        .collect()
}

fn is_test(token: &str) -> bool {
    let path = token.strip_suffix("::*").unwrap_or(token);
    let snake = |segment: &str| {
        !segment.is_empty()
            && segment.starts_with(|c: char| c.is_ascii_lowercase() || c == '_')
            && segment
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    };
    let named = path.contains('_') || path.len() < token.len();
    named && path.split("::").all(snake)
}

/// The tests of `source` (a Rust test file) that return at once when
/// `CLIMON2_E2E_ARCHIVE` names a release archive: they only run on
/// hook-enabled debug builds, so passing against an archive proves nothing.
pub(crate) fn hooked_only(source: &str) -> Result<BTreeSet<String>, String> {
    let file = syn::parse_file(source).map_err(|error| error.to_string())?;
    let tests = file.items.iter().filter_map(|item| match item {
        syn::Item::Fn(function) if is_test_fn(function) => Some(function),
        _ => None,
    });
    Ok(tests
        .filter(|function| returns_for_archive(function))
        .map(|function| function.sig.ident.to_string())
        .collect())
}

pub(crate) fn is_test_fn(function: &syn::ItemFn) -> bool {
    function
        .attrs
        .iter()
        .any(|attribute| attribute.path().is_ident("test"))
}

/// Whether the function's first statement is `if <archive> { return; }`.
fn returns_for_archive(function: &syn::ItemFn) -> bool {
    let Some(syn::Stmt::Expr(syn::Expr::If(first), _)) = function.block.stmts.first() else {
        return false;
    };
    let condition = quote::ToTokens::to_token_stream(&first.cond).to_string();
    let archive = condition.contains("CLIMON2_E2E_ARCHIVE") || condition.ends_with("archive ()");
    let returns = matches!(
        first.then_branch.stmts.as_slice(),
        [syn::Stmt::Expr(syn::Expr::Return(_), _)]
    );
    archive && returns && first.else_branch.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(list: &[&str]) -> BTreeSet<String> {
        list.iter().map(|id| (*id).to_owned()).collect()
    }

    fn parsed(matrix: &str, platforms: &[Platform]) -> Result<Vec<Scenario>, String> {
        let mut parsed = Vec::new();
        scenarios(matrix, platforms, &mut parsed).map(|()| parsed)
    }

    fn scenario(id: &str, setup: &str, expected: &str, layers: &[Layer]) -> Scenario {
        Scenario {
            id: id.into(),
            setup: setup.into(),
            expected: expected.into(),
            layers: layers.to_vec(),
            platforms: Platform::ALL.to_vec(),
            hosts: Vec::new(),
        }
    }

    /// The matrix's rows become scenarios with their layers, required on the
    /// given platforms; rows of other tables, the header and the separator
    /// are not scenarios.
    #[test]
    fn matrix_rows_become_scenarios_with_their_layers() {
        let matrix = "| Layer | Required meaning |
|---|---|
| Contract | Deterministic. |

| ID | Setup and action | Required observable result | Layers |
|---|---|---|---|
| ENT-01 | Start it. | It opens. | Monitor |
| PERF-01 | Run. | Report. | Measure |
| FOC-02 | Copy. | Recorded. | Monitor, Host manual |
";
        assert_eq!(
            parsed(matrix, &Platform::ALL).unwrap(),
            [
                scenario("ENT-01", "Start it.", "It opens.", &[Layer::Monitor]),
                scenario("PERF-01", "Run.", "Report.", &[Layer::Measure]),
                scenario(
                    "FOC-02",
                    "Copy.",
                    "Recorded.",
                    &[Layer::Monitor, Layer::HostManual]
                ),
            ]
        );
    }

    /// A checklist item's fifth cell names the hosts each needing a passed
    /// record (#330); a scenario without one is no checklist item.
    #[test]
    fn checklist_rows_name_their_hosts() {
        let matrix = "| ID | Item | Required result | Layer | Hosts |
|---|---|---|---|---|
| WINM-02 | Detach. | Restored. | Host manual | Windows Terminal, VS Code |
| WINM-12 | Reload. | Survives. | Host manual | VS Code |
| `WIN-01` | Close. | 129. | Contract |
";
        let windows = [Platform::WindowsX86_64];
        let read = parsed(matrix, &windows).unwrap();
        let hosts: Vec<(&str, Vec<String>, bool)> = read
            .iter()
            .map(|scenario| {
                (
                    scenario.id.as_str(),
                    scenario.hosts.clone(),
                    scenario.is_checklist(),
                )
            })
            .collect();
        assert_eq!(
            hosts,
            [
                (
                    "WINM-02",
                    vec!["Windows Terminal".into(), "VS Code".into()],
                    true
                ),
                ("WINM-12", vec!["VS Code".into()], true),
                ("WIN-01", vec![], false),
            ]
        );
        assert!(read.iter().all(|scenario| scenario.platforms == windows));
        assert_eq!(read[0].layers, [Layer::HostManual]);
    }

    /// An unknown layer or a scenario listed twice, in one document or
    /// across two, is an error.
    #[test]
    fn unknown_layers_and_repeated_ids_are_errors() {
        let unknown = "| ENT-01 | a | b | Monitor, Smoke |
";
        assert_eq!(
            parsed(unknown, &Platform::ALL),
            Err("ENT-01: unknown layer \"Smoke\"".to_owned())
        );
        let twice = "| ENT-01 | a | b | Monitor |
| ENT-01 | c | d | Fault |
";
        assert_eq!(
            parsed(twice, &Platform::ALL),
            Err("scenario ENT-01 is listed twice".to_owned())
        );
        let mut both = parsed(
            "| ENT-01 | a | b | Monitor |
",
            &Platform::ALL,
        )
        .unwrap();
        assert_eq!(
            scenarios(
                "| ENT-01 | c | d | Fault |
",
                &[Platform::WindowsX86_64],
                &mut both
            ),
            Err("scenario ENT-01 is listed twice".to_owned())
        );
    }

    /// The monitor-link scenarios Windows records (#553): those with a Relay
    /// or Pair layer, at those layers alone, a Windows form in place of its
    /// scenario, from rows of ID, setup, result, decisions and layers.
    #[test]
    fn link_scenarios_are_their_relay_and_pair_layers() {
        let matrix = "| ID | Setup | Required result | Decisions | Layers |
| PAIR-01 | a | b | P1 | Link, Pair |
| PAIR-05 | c | d | P2 | Link, Fault |
| RLY-02 | e | f | X1 | Relay, Pair |
| RLY-02-W | g | h | X1, M | Contract, Relay, Pair |
| SEC-08 | i | j | T1 | Link |
| WLNK-03 | k | l | M | Contract, Relay |
| LIM-01 | m | n | Relay, Pair |
";
        let windows = [Platform::WindowsX86_64];
        let mut read = Vec::new();
        link_scenarios(matrix, &windows, &mut read).unwrap();
        let got: Vec<(&str, &str, &str, &[Layer])> = read
            .iter()
            .map(|scenario| {
                let (id, setup) = (scenario.id.as_str(), scenario.setup.as_str());
                (id, setup, scenario.expected.as_str(), &scenario.layers[..])
            })
            .collect();
        assert_eq!(
            got,
            [
                ("PAIR-01", "a", "b", &[Layer::Pair][..]),
                ("RLY-02-W", "g", "h", &[Layer::Relay, Layer::Pair][..]),
                ("WLNK-03", "k", "l", &[Layer::Relay][..]),
            ]
        );
        assert!(read.iter().all(|scenario| scenario.platforms == windows));
        assert!(read.iter().all(|scenario| scenario.hosts.is_empty()));
    }

    /// Every monitor-link row's ID counts against the IDs already read, and
    /// against its own document, whether or not Windows records it; an
    /// unknown layer is an error.
    #[test]
    fn a_link_id_defined_twice_or_an_unknown_layer_is_an_error() {
        let windows = [Platform::WindowsX86_64];
        let link = |matrix: &str, read: &mut Vec<Scenario>| link_scenarios(matrix, &windows, read);
        let mut monitor = parsed(
            "| LIM-01 | a | b | Measure |
",
            &Platform::ALL,
        )
        .unwrap();
        let unrecorded = "| LIM-01 | c | d | L4 | Link |
";
        assert_eq!(
            link(unrecorded, &mut monitor),
            Err("scenario LIM-01 is listed twice".to_owned())
        );
        let within = "| SEC-08 | a | b | T1 | Link |
| SEC-08 | c | d | T2 | Pair |
";
        assert_eq!(
            link(within, &mut Vec::new()),
            Err("scenario SEC-08 is listed twice".to_owned())
        );
        let mut read = Vec::new();
        link(
            "| PAIR-01 | a | b | P1 | Pair |
",
            &mut read,
        )
        .unwrap();
        assert_eq!(
            scenarios(
                "| PAIR-01 | c | d | Pair |
",
                &windows,
                &mut read
            ),
            Err("scenario PAIR-01 is listed twice".to_owned())
        );
        assert_eq!(
            link(
                "| SEC-08 | a | b | T1 | Link, Wire |
",
                &mut Vec::new()
            ),
            Err("SEC-08: unknown layer \"Wire\"".to_owned())
        );
        assert_eq!(read.len(), 1);
    }

    /// IDs are three or four capitals, a hyphen and two digits.
    #[test]
    fn scenario_ids_have_their_exact_shape() {
        for id in ["ENT-01", "PERF-01", "DOC-02", "RLY-02-W", "WLNK-03"] {
            assert!(is_id(id), "{id}");
        }
        for not in [
            "EN-01",
            "PERFS-01",
            "ENT-1",
            "ENT-001",
            "ent-01",
            "ENT01",
            "ENT-0a",
            "RLY-02-X",
            "RLY-02-WW",
            "RLY-W",
        ] {
            assert!(!is_id(not), "{not}");
        }
    }

    /// Each ID takes the layers named after it, before its colon, or the
    /// next ID's when it names none; a supplement proves no layer.
    #[test]
    fn readme_rows_claim_layers_per_id() {
        let known = ids(&[
            "DEL-01", "DEL-02", "LIB-03", "LIB-04", "REC-01", "COM-05", "DOC-01",
        ]);
        let readme = "\
| Scenario | Named test |
|---|---|
| DEL-01 (Monitor: default Cancel), DEL-02 (Fault: a rejected Kill) (#117) | `a_held_kill` (e2e, Fault peers) |
| LIB-03, LIB-04 Library and Fault: Monitor-free text | `create_runs`, `snapshot` (`instance.rs`) |
| REC-01, COM-05 (pure supplement over the fake library): Monitor | `retried_after_cleanup` (`src/supervisor.rs`) |
| DOC-01: null handles are rejected | `rejects_nulls` |
| #74 risk proof | `cargo_builds` |
| DEL-01 (Monitor) | no test named |
";
        let claims = claims(readme, "crates/x/README.md", &known);
        let summary: Vec<_> = claims
            .iter()
            .map(|claim| {
                (
                    claim.id.as_str(),
                    claim.layers.clone(),
                    claim.supplement,
                    claim.tests.clone(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                (
                    "DEL-01",
                    vec![Layer::Monitor],
                    false,
                    vec!["a_held_kill".to_owned()]
                ),
                (
                    "DEL-02",
                    vec![Layer::Fault],
                    false,
                    vec!["a_held_kill".to_owned()]
                ),
                (
                    "LIB-03",
                    vec![Layer::Library, Layer::Fault],
                    false,
                    vec!["create_runs".to_owned()]
                ),
                (
                    "LIB-04",
                    vec![Layer::Library, Layer::Fault],
                    false,
                    vec!["create_runs".to_owned()]
                ),
                (
                    "REC-01",
                    vec![],
                    true,
                    vec!["retried_after_cleanup".to_owned()]
                ),
                (
                    "COM-05",
                    vec![],
                    true,
                    vec!["retried_after_cleanup".to_owned()]
                ),
                ("DOC-01", vec![], false, vec!["rejects_nulls".to_owned()]),
            ]
        );
        assert!(
            claims
                .iter()
                .all(|claim| claim.source == "crates/x/README.md")
        );
    }

    /// An ID inside a longer word, or one the matrix does not list, claims
    /// nothing.
    #[test]
    fn only_whole_known_ids_claim() {
        let known = ids(&["LIM-04"]);
        let readme = "| XLIM-04 (Monitor), LIM-045 (Fault), LIM-09 (Monitor) | `a_test` |\n";
        assert!(claims(readme, "r", &known).is_empty());
        let readme = "| – LIM-04 (Monitor) – | `a_test` |\n";
        assert_eq!(claims(readme, "r", &known).len(), 1);
        // A Windows form is its own ID, not its scenario's (#553).
        let known = ids(&["RLY-02", "RLY-02-W"]);
        let readme = "| RLY-02-W Pair: the form | `a_test` |\n";
        let claimed = claims(readme, "r", &known);
        assert_eq!(claimed.len(), 1);
        assert_eq!(claimed[0].id, "RLY-02-W");
    }

    /// Test names are backticked snake-case paths, globs included; files,
    /// crates, settings and code are not.
    #[test]
    fn only_snake_case_test_names_are_tests() {
        let cell = "`a_test`, `matrix::tests::the_case`, `workload::tests::*` \
                    (`src/x.rs`, `climon2-e2e`, `tests/build.rs`), `ui.fps`, `Foo_bar`, \
                    `snapshot`, `ESC [ 3 ~`, `a test`";
        assert_eq!(
            tests(cell),
            ["a_test", "matrix::tests::the_case", "workload::tests::*"]
        );
    }

    /// A test whose first statement returns when an archive is named is
    /// hooked only; one that checks later, branches, or is not a test is
    /// not.
    #[test]
    fn tests_returning_at_once_for_an_archive_are_hooked_only() {
        let source = r#"
            #[test]
            fn hooked_by_variable() {
                if std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some() {
                    return;
                }
                run();
            }
            #[test]
            fn hooked_by_helper() {
                if archive() {
                    return;
                }
            }
            #[test]
            fn checks_later() {
                run();
                if archive() {
                    return;
                }
            }
            #[test]
            fn branches() {
                if archive() {
                    return;
                } else {
                    run();
                }
            }
            #[test]
            fn does_more() {
                if archive() {
                    skip();
                    return;
                }
            }
            #[test]
            fn other_condition() {
                if ready() {
                    return;
                }
            }
            fn helper() {
                if archive() {
                    return;
                }
            }
        "#;
        assert_eq!(
            hooked_only(source).unwrap(),
            ids(&["hooked_by_helper", "hooked_by_variable"])
        );
        assert!(hooked_only("fn (").is_err());
    }
}
