//! What the Windows pages say of the web monitor (#1442), held to what they
//! speak of:
//!
//! - `qualification.md`, "Web monitor scenarios", names the Windows forms, the
//!   scenarios of the browser set, the measurements that are not run and the
//!   checklist's items for the web monitor: each of them, and no other
//!   scenario.
//! - `quality.md`, "The web monitor's Windows platform files", lists every
//!   Windows platform file of the seams that the web monitor's own code uses.
//! - `quality.md`, "Evidence records", gives the range of the IDs that
//!   `qualification.md` lists.
use super::{super::sources::cells, Layer, Scenario, capitalised, is_id, on_windows::pairs};
use std::collections::BTreeSet;

/// What a Windows platform file's name ends with.
const WINDOWS: &str = ".windows.rs";

/// The section of `page` under the heading line `heading`, up to the next
/// heading of its level or a higher one.
fn section<'a>(page: &'a str, heading: &str) -> Option<&'a str> {
    let level = heading.split(' ').next()?.len();
    let start = page.find(&format!("\n{heading}\n"))? + heading.len() + 2;
    let ends = |line: &str| {
        let marks = line.bytes().take_while(|byte| *byte == b'#').count();
        (1..=level).contains(&marks) && line[marks..].starts_with(' ')
    };
    let mut end = start;
    for line in page[start..].split_inclusive('\n') {
        if ends(line) {
            break;
        }
        end += line.len();
    }
    Some(&page[start..end])
}

/// The items of the manual checklist of `qualification` that are about the
/// web monitor.
fn checklist(qualification: &str) -> impl Iterator<Item = &str> {
    let rows = qualification.lines().filter_map(cells);
    rows.filter_map(|row| match row[..] {
        [id, check, result, "Host manual", _] => {
            (check.contains("web") || result.contains("web")).then_some(id.trim_matches('`'))
        }
        _ => None,
    })
}

/// What is wrong with the section "Web monitor scenarios" of `qualification`,
/// given `criteria`, acceptance.md, and the scenarios.
fn scenario_problems(qualification: &str, criteria: &str, scenarios: &[Scenario]) -> Vec<String> {
    let Some(section) = section(qualification, "## Web monitor scenarios") else {
        return vec!["there is no section \"Web monitor scenarios\"".to_owned()];
    };
    let windows = self::section(criteria, "## Windows").unwrap_or_default();
    let set = pairs(windows, |head| is_id(head) && !head.ends_with("-W"));
    let own = scenarios
        .iter()
        .filter(|one| one.id.ends_with("-W") || one.layers.contains(&Layer::Measure));
    let wanted: BTreeSet<&str> = own
        .map(|one| one.id.as_str())
        .chain(set.into_iter().map(|(id, _)| id))
        .chain(checklist(qualification))
        .collect();
    let named: BTreeSet<&str> = capitalised(section).filter(|word| is_id(word)).collect();
    let missing = wanted.difference(&named);
    let missing = missing.map(|id| format!("the section does not name {id}"));
    let other = named.difference(&wanted);
    let other = other.map(|id| format!("the section names {id}, which is none of its scenarios"));
    missing.chain(other).collect()
}

/// The modules of `climon2-platform` that `source` names, its inline tests
/// left out.
fn seams(source: &str) -> BTreeSet<&str> {
    let shipped = source.split("#[cfg(test)]\nmod tests").next();
    let uses = shipped.unwrap_or_default().split("climon2_platform::");
    uses.skip(1)
        .flat_map(|rest| match rest.strip_prefix('{') {
            Some(group) => heads(group),
            None => vec![first_word(rest)],
        })
        .filter(|name| !name.is_empty())
        .collect()
}

/// The first word of each item of the `use` group that `group` opens with.
fn heads(group: &str) -> Vec<&str> {
    let (mut heads, mut from, mut depth) = (Vec::new(), 0, 0);
    for (at, c) in group.char_indices() {
        match (c, depth) {
            ('}', 0) => {
                heads.push(first_word(&group[from..at]));
                break;
            }
            (',', 0) => {
                heads.push(first_word(&group[from..at]));
                from = at + 1;
            }
            ('{', _) => depth += 1,
            ('}', _) => depth -= 1,
            _ => {}
        }
    }
    heads
}

/// The name that `text` starts with.
fn first_word(text: &str) -> &str {
    let text = text.trim_start();
    let end = text.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'));
    &text[..end.unwrap_or(text.len())]
}

/// What is wrong with the list of files in `quality`, given the `seams` that
/// the web monitor uses and the source `files` of `climon2-platform`: it
/// leaves out a Windows file of one, or names a file that is not there.
fn file_problems(quality: &str, seams: &BTreeSet<&str>, files: &BTreeSet<String>) -> Vec<String> {
    let heading = "### The web monitor's Windows platform files";
    let Some(section) = section(quality, heading) else {
        return vec![format!("there is no section {heading:?}")];
    };
    let rows = section.lines().filter_map(cells);
    let listed: BTreeSet<&str> = rows
        .filter_map(|row| row.first().map(|cell| cell.trim_matches('`')))
        .filter(|name| name.ends_with(WINDOWS))
        .collect();
    let seam = |file: &str| {
        file.split('.')
            .next()
            .is_some_and(|name| seams.contains(name))
    };
    let of_seams = files.iter().map(String::as_str);
    let of_seams = of_seams.filter(|file| file.ends_with(WINDOWS) && seam(file));
    let missing = of_seams.filter(|file| !listed.contains(file));
    let missing = missing.map(|file| format!("{file} is not listed"));
    let gone = listed.iter().filter(|file| !files.contains(**file));
    let gone = gone.map(|file| format!("there is no file {file}"));
    missing.chain(gone).collect()
}

/// The ranges of IDs, `WIN` and `WINM`, that `quality` must give for the rows
/// of `qualification`, and does not.
fn range_problems(quality: &str, qualification: &str) -> Vec<String> {
    let ids = |family: &str| {
        let rows = qualification.lines().filter_map(cells);
        rows.filter(|row| row[0].trim_matches('`').starts_with(family))
            .count()
    };
    let ranges = ["WIN-", "WINM-"].map(|family| {
        let last = ids(family);
        format!("| `{family}01` to `{family}{last:02}` |")
    });
    let missing = ranges.into_iter().filter(|range| !quality.contains(range));
    missing.map(|range| format!("no row {range}")).collect()
}

#[cfg(test)]
mod tests {
    use super::{super::tests as documents, *};
    use std::{fs, path::Path};

    const QUALIFICATION: &str = "docs/for-humans/windows/qualification.md";
    const QUALITY: &str = "docs/for-humans/windows/quality.md";
    const NONE: [&str; 0] = [];

    /// A Windows checkout may turn each line ending into CRLF.
    fn page(path: &str) -> String {
        documents::read(path).replace("\r\n", "\n")
    }

    /// The text of every Rust file under `folder`, one after the other,
    /// without files of tests alone.
    fn sources(folder: &Path, texts: &mut Vec<String>) {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, texts);
            } else if path.extension().is_some_and(|kind| kind == "rs")
                && !path.ends_with("tests.rs")
            {
                let text = fs::read_to_string(&path).unwrap();
                texts.push(text.replace("\r\n", "\n"));
            }
        }
    }

    /// #1442: the qualification page says which scenarios of the web monitor
    /// a Windows release must pass, and names no other.
    #[test]
    fn the_windows_qualification_page_names_the_web_monitors_scenarios() {
        let problems = scenario_problems(
            &page(QUALIFICATION),
            &page(super::super::CRITERIA),
            &documents::documented(),
        );
        assert_eq!(problems, NONE);
    }

    /// #1442: the quality page lists the Windows files that the web monitor
    /// rests on. A seam that it comes to use fails here until its files are
    /// listed.
    #[test]
    fn the_windows_quality_page_lists_the_web_monitors_platform_files() {
        let mut texts = Vec::new();
        sources(
            &documents::root().join("crates/climon2-web/src"),
            &mut texts,
        );
        let seams = texts.iter().flat_map(|text| seams(text)).collect();
        let files = fs::read_dir(documents::root().join("crates/climon2-platform/src")).unwrap();
        let name = |file: fs::DirEntry| file.file_name().into_string().unwrap();
        let files = files.map(|file| name(file.unwrap())).collect();
        assert_eq!(file_problems(&page(QUALITY), &seams, &files), NONE);
    }

    #[test]
    fn the_windows_quality_page_gives_the_range_of_the_windows_ids() {
        assert_eq!(range_problems(&page(QUALITY), &page(QUALIFICATION)), NONE);
    }

    const PAGE: &str = "# Page

## Web monitor scenarios

WREQ-01-W, `WSIGN-04`, WMEAS-01, WINM-02. See A-1.

### More

And WINM-03.

## Manual checklist

| `WINM-01` | Detach | It is listed | Host manual | VS Code |
| `WINM-02` | Run `c2 web` | It serves | Host manual | VS Code |
| `WINM-03` | Upgrade | The web monitor restarts | Host manual | VS Code |
";

    const CRITERIA: &str = "# Criteria

| WREQ-07 | of another section |

## Windows

| WREQ-01-W | Windows differs. |
| WSIGN-04 | All of it. |

## Limits
";

    fn listed() -> Vec<Scenario> {
        vec![
            documents::scenario("WREQ-01", &[Layer::Web]),
            documents::scenario("WREQ-01-W", &[Layer::Web]),
            documents::scenario("WMEAS-01", &[Layer::Measure]),
        ]
    }

    #[test]
    fn a_section_that_names_each_of_its_scenarios_has_no_problem() {
        assert_eq!(scenario_problems(PAGE, CRITERIA, &listed()), NONE);
        assert_eq!(
            scenario_problems("# Page\n", CRITERIA, &listed()),
            ["there is no section \"Web monitor scenarios\""]
        );
    }

    #[test]
    fn a_scenario_left_out_or_named_wrongly_is_a_problem() {
        for id in ["WREQ-01-W", "WSIGN-04", "WMEAS-01", "WINM-02", "WINM-03"] {
            let (head, rows) = PAGE.split_once("## Manual").unwrap();
            let without = format!("{}## Manual{rows}", head.replace(id, "it"));
            assert_eq!(
                scenario_problems(&without, CRITERIA, &listed()),
                [format!("the section does not name {id}")]
            );
        }
        for id in ["WINM-01", "WREQ-01", "WREQ-07"] {
            let more = PAGE.replace("See A-1", id);
            assert_eq!(
                scenario_problems(&more, CRITERIA, &listed()),
                [format!(
                    "the section names {id}, which is none of its scenarios"
                )]
            );
        }
    }

    #[test]
    fn the_seams_of_a_source_are_what_it_names_outside_its_tests() {
        let source =
            "use climon2_platform::{\n    clock,\n    home_lock::{self, Held},\n    memo::Memo,\n};
fn f() { climon2_platform::process::stop(1, 2); }
#[cfg(test)]\nmod tests { use climon2_platform::pty; }\n";
        assert_eq!(
            seams(source),
            BTreeSet::from(["clock", "home_lock", "memo", "process"])
        );
        assert_eq!(
            seams("use climon2_platform::peer;"),
            BTreeSet::from(["peer"])
        );
    }

    #[test]
    fn a_platform_file_left_out_and_one_that_is_gone_are_problems() {
        let seams = BTreeSet::from(["memo", "clock"]);
        let files = [
            "memo.rs",
            "memo.windows.rs",
            "memo.unix.rs",
            "pty.windows.rs",
        ];
        let files = files.map(str::to_owned).into();
        let quality =
            "\n### The web monitor's Windows platform files\n\n| `memo.windows.rs` | A |\n";
        assert_eq!(file_problems(quality, &seams, &files), NONE);
        let other = quality.replace("memo.w", "memos.w");
        assert_eq!(
            file_problems(&other, &seams, &files),
            [
                "memo.windows.rs is not listed",
                "there is no file memos.windows.rs"
            ]
        );
        assert_eq!(
            file_problems("", &seams, &files),
            ["there is no section \"### The web monitor's Windows platform files\""]
        );
    }

    #[test]
    fn a_range_that_ends_elsewhere_is_a_problem() {
        let rows = format!("{PAGE}| `WIN-01` | a | b | Contract |\n");
        let quality = "| `WIN-01` to `WIN-01` | a |\n| `WINM-01` to `WINM-03` | b |\n";
        assert_eq!(range_problems(quality, &rows), NONE);
        assert_eq!(
            range_problems(&quality.replace("WINM-03", "WINM-02"), &rows),
            ["no row | `WINM-01` to `WINM-03` |"]
        );
    }
}
