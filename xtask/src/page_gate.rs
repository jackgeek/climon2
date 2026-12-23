//! The quality gate for the web monitor's page, whose logic is TypeScript
//! (docs/for-humans/behaviour/web-monitor/acceptance.md, "The quality
//! gate"). It holds that logic to the rules of the shipped Rust: no
//! function's CRAP score passes the limit, and no mutant survives the page's
//! unit tests.
//!
//! The page's logic is every TypeScript file under `page/src` but those that
//! `page/drawing.txt` names. Bun, the pinned one that builds the page, runs
//! the unit tests of `page/tests` with coverage. The pinned crapper scores
//! each function. StrykerJS, pinned in `tools/page-gate`, runs the unit
//! tests as a plain command for each mutant, on Bun too. Everything happens
//! in a copy of the page under `target/page-gate`.
//!
//! All the logic is mutated each time, not only what changed: a mutant takes
//! milliseconds, so there is no choice of functions to get wrong, and a test
//! that grows weaker is caught as well as a function that changes.
//!
//! The gate also checks the types of all the web monitor's TypeScript
//! ([`types`]), and holds it to ESLint's rules: no comment turns that check
//! off, and no test uses a real timer ([`lint`]).
mod faults;
mod lint;
mod types;

#[allow(dead_code, reason = "the page's build uses the rest")]
#[path = "../../crates/climon2-web/builder/bun.rs"]
mod bun;

use serde_json::{Value, json};
use std::{
    env,
    ffi::OsStr,
    fs, io,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const BUN_PIN: &str = include_str!("../../pins/bun.txt");
/// The list of the page's drawing files, in its folder.
const DRAWING: &str = "drawing.txt";
/// What of a page the gate copies, where it has it.
const PAGE: [&str; 5] = ["package.json", "bun.lock", "bunfig.toml", "src", "tests"];
/// What of a page the type check copies besides: the page's build.
const BUILD: &str = "build.ts";
/// The type check's configurations, in the folder `types` of the tools.
const CONFIGURATIONS: [&str; 5] = [
    "base.json",
    "page.json",
    "unit-tests.json",
    "build.json",
    "page-tests.json",
];
/// The packages of StrykerJS, ESLint and TypeScript, and ESLint's rules.
const TOOLS: [&str; 4] = [
    "package.json",
    "bun.lock",
    "bunfig.toml",
    "eslint.config.js",
];
/// How long a mutant's test run may take past the unchanged one's before it
/// counts as hung, and so as caught: a thousand times what a run takes, so
/// that a slow machine never passes for a caught mutant.
const HUNG_MILLIS: u32 = 60_000;
/// The arguments with which Bun runs the unit tests. Its own limit on each
/// test, five seconds of real time, is put past every other one here: a slow
/// test must not fail, nor pass for a caught mutant.
const UNIT_TESTS: [&str; 3] = ["test", "./tests", "--timeout=600000"];
/// How the fault of a function above the CRAP limit starts.
const CRAP: &str = "CRAP score above the limit";
/// Crapper's status when a function's score is above the limit.
const ABOVE_LIMIT: i32 = 2;

/// Fails unless the web monitor's page passes the gate, and unless the gate
/// refuses what it should first. `crapper` is the pinned tool, `limit` the
/// CRAP limit, and `workers` how many mutants are tested at once.
pub(crate) fn check(
    root: &Path,
    crapper: impl Fn() -> Command,
    limit: &str,
    workers: &str,
) -> io::Result<()> {
    let gate = Gate::prepare(root, crapper, limit, workers)?;
    lint::check(root, |folder| gate.eslint(folder))?;
    let proof = gate.typed(root, &root.join(types::FIXTURE), "proof")?;
    let tree = gate.typed(root, root, "tree")?;
    types::check(root, &proof, &tree, |folder| gate.typescript(folder))?;
    prove(root, &gate)?;
    let page = root.join("crates/climon2-web/page");
    let verdict = gate.judge(&page, &drawing(&page)?)?;
    eprintln!(
        "The web monitor's page: {} mutants of its logic caught.",
        verdict.caught
    );
    if verdict.faults.is_empty() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "the web monitor's page:\n{}",
        verdict.faults.join("\n")
    )))
}

/// Fails unless the gate refuses a function that no test covers and a mutant
/// that no test catches, each named, and accepts both in files that are on
/// the list of drawing files. The fixture is one page; only the list
/// differs.
fn prove(root: &Path, gate: &Gate<impl Fn() -> Command>) -> io::Result<()> {
    let page = root.join("xtask/tests/fixtures/page-gate");
    let [uncovered, unchecked] = ["src/uncovered.ts", "src/unchecked.ts"];
    let survivor = |file| format!("SURVIVED {file}:");
    for (exempt, refused) in [
        (vec![uncovered, unchecked], vec![]),
        (vec![unchecked], vec![CRAP.to_owned(), survivor(uncovered)]),
        (vec![uncovered], vec![survivor(unchecked)]),
    ] {
        let exempt: Vec<_> = exempt.into_iter().map(PathBuf::from).collect();
        let faults = gate.judge(&page, &exempt)?.faults;
        if !as_expected(&faults, &refused) {
            return Err(io::Error::other(format!(
                "the page's gate proves nothing: with {exempt:?} exempt it should refuse \
                 {refused:?}, and it refused {faults:?}"
            )));
        }
    }
    eprintln!("Verified that the page's gate refuses an uncovered function and a survivor.");
    Ok(())
}

/// Whether `faults` are what a proof expects: one at least that starts with
/// each of `refused`, and no other.
fn as_expected(faults: &[String], refused: &[String]) -> bool {
    let of = |fault: &String, start: &String| fault.starts_with(start.as_str());
    refused
        .iter()
        .all(|start| faults.iter().any(|fault| of(fault, start)))
        && faults
            .iter()
            .all(|fault| refused.iter().any(|start| of(fault, start)))
}

/// What the gate found of one page.
#[derive(Default)]
struct Verdict {
    /// How many mutants the unit tests caught.
    caught: usize,
    /// What is wrong: a function above the CRAP limit, and each mutant that
    /// survives.
    faults: Vec<String>,
}

/// The gate's tools, ready to run.
struct Gate<'a, C> {
    bun: PathBuf,
    /// Holds StrykerJS, ESLint, TypeScript, Bun's package cache and the copies of the page.
    work: PathBuf,
    crapper: C,
    limit: &'a str,
    workers: &'a str,
}

impl<'a, C: Fn() -> Command> Gate<'a, C> {
    /// Installs StrykerJS, ESLint and TypeScript as their lockfile pins them, under
    /// `target`. Once they are there this downloads nothing.
    fn prepare(root: &Path, crapper: C, limit: &'a str, workers: &'a str) -> io::Result<Self> {
        let work = root.join("target/page-gate");
        let bun = bun::pinned(BUN_PIN, |name| env::var_os(name), &work.join("bun"))?;
        let gate = Self {
            bun,
            work,
            crapper,
            limit,
            workers,
        };
        copy(&root.join("tools/page-gate"), &gate.tools(), &TOOLS)?;
        gate.install(&gate.tools())?;
        Ok(gate)
    }

    fn tools(&self) -> PathBuf {
        self.work.join("tools")
    }

    /// Bun, to run in `folder`.
    fn bun(&self, folder: &Path) -> Command {
        let mut command = Command::new(&self.bun);
        command
            .current_dir(folder)
            .env("BUN_INSTALL_CACHE_DIR", self.work.join("cache"));
        command
    }

    /// Installs the packages of `folder` that its lockfile pins, running no
    /// script of theirs.
    fn install(&self, folder: &Path) -> io::Result<()> {
        bun::run(
            self.bun(folder)
                .args(["install", "--frozen-lockfile", "--ignore-scripts"])
                .args(["--no-progress", "--no-summary"]),
        )
    }

    /// ESLint with the gate's rules, to run in `folder`.
    fn eslint(&self, folder: &Path) -> Command {
        let tools = self.tools();
        let mut command = self.bun(folder);
        command
            .arg("--bun")
            .arg(tools.join("node_modules/eslint/bin/eslint.js"))
            .arg("--config")
            .arg(tools.join("eslint.config.js"));
        command
    }

    /// TypeScript's compiler, to run in `folder`.
    fn typescript(&self, folder: &Path) -> Command {
        let program = "node_modules/typescript/bin/tsc";
        let mut command = self.bun(folder);
        command.arg("--bun").arg(self.tools().join(program));
        command
    }

    /// Lays out the TypeScript of `from`, a tree with the repository's
    /// folders, to be checked: a copy below the tools, whose packages have
    /// the types of Bun, Node and Playwright, with the page's own packages
    /// and the configurations of `root`.
    fn typed(&self, root: &Path, from: &Path, name: &str) -> io::Result<PathBuf> {
        let to = self.tools().join("typed").join(name);
        if to.exists() {
            fs::remove_dir_all(&to)?;
        }
        let configurations = root.join("tools/page-gate/types");
        copy(&configurations, &to, &CONFIGURATIONS)?;
        let [web, e2e] = ["crates/climon2-web", "crates/climon2-e2e"];
        copy(&from.join(e2e), &to.join(e2e), &["browser"])?;
        let page = to.join(web).join("page");
        let of_page = [&PAGE[..], &[BUILD]].concat();
        copy(&from.join(web).join("page"), &page, &of_page)?;
        if page.join("bun.lock").exists() {
            self.install(&page)?;
        }
        Ok(to)
    }

    /// Judges the page of the folder `page`, whose files `drawing` are
    /// exempt.
    fn judge(&self, page: &Path, drawing: &[PathBuf]) -> io::Result<Verdict> {
        let logic = logic(page, drawing)?;
        if logic.is_empty() {
            eprintln!("The web monitor's page has no logic to qualify yet, only drawing code.");
            return Ok(Verdict::default());
        }
        let copied = self.work.join("page");
        if copied.exists() {
            fs::remove_dir_all(&copied)?;
        }
        copy(page, &copied, &PAGE)?;
        self.install(&copied)?;
        // Where crapper reads a TypeScript package's coverage.
        bun::run(
            self.bun(&copied)
                .args(UNIT_TESTS)
                .args(["--coverage", "--coverage-reporter=lcov"])
                .arg("--coverage-dir=coverage"),
        )?;
        let excessive = self.scores(&copied, &logic)?;
        let (caught, survivors) = self.mutate(&copied, &logic)?;
        let faults = excessive.into_iter().chain(survivors).collect();
        Ok(Verdict { caught, faults })
    }

    /// Crapper's report when a function of `logic` scores above the limit.
    fn scores(&self, page: &Path, logic: &[PathBuf]) -> io::Result<Option<String>> {
        let scored = (self.crapper)()
            .current_dir(page)
            .args(["--use-existing-coverage", "--threshold", self.limit])
            .args(logic)
            .output()?;
        above_limit(&scored)
    }

    /// How many mutants of `logic` the unit tests catch, and each that they
    /// do not.
    fn mutate(&self, page: &Path, logic: &[PathBuf]) -> io::Result<(usize, Vec<String>)> {
        let settings = stryker(&self.bun, logic, self.workers)?;
        fs::write(page.join("stryker.config.json"), settings.to_string())?;
        let program = "node_modules/@stryker-mutator/core/bin/stryker.js";
        bun::run(
            self.bun(page)
                .arg("--bun")
                .arg(self.tools().join(program))
                .arg("run"),
        )?;
        let report = fs::read_to_string(page.join("mutants.json"))?;
        judged(&serde_json::from_str(&report)?)
    }
}

/// Copies those of `names` that `from` has into `to`.
fn copy(from: &Path, to: &Path, names: &[&str]) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for name in names {
        let source = from.join(name);
        if source.exists() {
            bun::run(Command::new("cp").arg("-RL").arg(source).arg(to))?;
        }
    }
    Ok(())
}

/// The files that the page `page` lists as drawing code.
fn drawing(page: &Path) -> io::Result<Vec<PathBuf>> {
    let list = fs::read_to_string(page.join(DRAWING))?;
    let lines = list.lines().map(str::trim);
    Ok(lines
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(PathBuf::from)
        .collect())
}

/// The page's logic, by path below `page`: each TypeScript file under its
/// `src` that `drawing` does not name. A name there that is no such file
/// fails: it would exempt a later file nobody meant.
fn logic(page: &Path, drawing: &[PathBuf]) -> io::Result<Vec<PathBuf>> {
    let mut sources = Vec::new();
    scripts(page, Path::new("src"), &mut sources)?;
    sources.sort();
    if let Some(unknown) = drawing.iter().find(|name| !sources.contains(name)) {
        return Err(io::Error::other(format!(
            "{DRAWING} names {}, which is no TypeScript file of the page",
            unknown.display()
        )));
    }
    sources.retain(|source| !drawing.contains(source));
    Ok(sources)
}

/// Adds the TypeScript files in `folder` of `page`, and in every folder
/// below it, to `found`.
fn scripts(page: &Path, folder: &Path, found: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(page.join(folder))? {
        let path = folder.join(entry?.file_name());
        if page.join(&path).is_dir() {
            scripts(page, &path, found)?;
        } else if is_script(&path) {
            found.push(path);
        }
    }
    Ok(())
}

fn is_script(path: &Path) -> bool {
    matches!(
        path.extension().and_then(OsStr::to_str),
        Some("ts" | "tsx" | "mts" | "cts" | "js" | "jsx" | "mjs" | "cjs")
    )
}

/// What crapper's run says: nothing when every score is within the limit,
/// its report when one is not, and an error when it could not score them.
fn above_limit(scored: &Output) -> io::Result<Option<String>> {
    let printed = [&scored.stdout[..], &scored.stderr[..]].concat();
    let printed = String::from_utf8_lossy(&printed).into_owned();
    match scored.status.code() {
        Some(0) => Ok(None),
        Some(ABOVE_LIMIT) => Ok(Some(format!("{CRAP}:\n{printed}"))),
        _ => Err(io::Error::other(format!(
            "crapper failed with {}: {printed}",
            scored.status
        ))),
    }
}

/// StrykerJS's settings: every mutant of `logic`, `workers` at once, each
/// judged by a run of the unit tests as a plain command.
fn stryker(bun: &Path, logic: &[PathBuf], workers: &str) -> io::Result<Value> {
    let bun = bun.to_string_lossy();
    if bun.contains(['"', '$', '`', '\\']) {
        return Err(io::Error::other(format!(
            "Bun's path cannot be quoted for a shell: {bun}"
        )));
    }
    let workers: u32 = workers.parse().map_err(io::Error::other)?;
    Ok(json!({
        "testRunner": "command",
        "commandRunner": { "command": format!("\"{bun}\" {}", UNIT_TESTS.join(" ")) },
        "plugins": [],
        "mutate": logic,
        "concurrency": workers,
        "timeoutMS": HUNG_MILLIS,
        "reporters": ["json"],
        "jsonReporter": { "fileName": "mutants.json" },
        "tempDirName": "mutants",
    }))
}

/// How many mutants of StrykerJS's `report` the tests caught, and each that
/// they did not. A mutant that a comment in the source told StrykerJS to
/// leave out counts as not caught, as does any other outcome.
fn judged(report: &Value) -> io::Result<(usize, Vec<String>)> {
    let malformed = || io::Error::other("StrykerJS's report was not understood");
    let files = report["files"].as_object().ok_or_else(malformed)?;
    let mut caught = 0;
    let mut survivors = Vec::new();
    for (path, file) in files {
        for mutant in file["mutants"].as_array().ok_or_else(malformed)? {
            match mutant["status"].as_str().ok_or_else(malformed)? {
                "Killed" | "Timeout" => caught += 1,
                status => survivors.push(format!(
                    "{} {path}:{} {} -> {}",
                    status.to_uppercase(),
                    mutant["location"]["start"]["line"],
                    mutant["mutatorName"].as_str().unwrap_or("?"),
                    mutant["replacement"].as_str().unwrap_or("?"),
                )),
            }
        }
    }
    Ok((caught, survivors))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(files: &[&str]) -> tempfile::TempDir {
        let page = tempfile::tempdir().unwrap();
        for file in files {
            let path = page.path().join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        }
        page
    }

    fn paths(names: &[&str]) -> Vec<PathBuf> {
        names.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn every_script_of_the_page_is_logic_but_the_listed_drawing_files() {
        let page = page(&[
            "build.ts",
            "src/main.ts",
            "src/keys.ts",
            "src/deep/parts.mjs",
            "src/index.html",
            "tests/keys.test.ts",
        ]);
        let all = ["src/deep/parts.mjs", "src/keys.ts", "src/main.ts"];
        assert_eq!(logic(page.path(), &[]).unwrap(), paths(&all));
        let drawing = paths(&["src/main.ts"]);
        assert_eq!(logic(page.path(), &drawing).unwrap(), paths(&all[..2]));
        for stale in ["src/gone.ts", "main.ts", "src/index.html", "src/deep"] {
            let error = logic(page.path(), &paths(&[stale])).unwrap_err();
            assert!(error.to_string().contains(stale), "{error}");
        }
    }

    /// The page's own list names files that are there.
    #[test]
    fn the_pages_list_of_drawing_files_is_read_and_names_its_files() {
        let page = Path::new(env!("CARGO_MANIFEST_DIR")).join("../crates/climon2-web/page");
        let drawing = drawing(&page).unwrap();
        assert!(
            drawing.contains(&PathBuf::from("src/main.ts")),
            "{drawing:?}"
        );
        logic(&page, &drawing).unwrap();
    }

    #[test]
    fn only_a_caught_or_hung_mutant_counts_as_caught() {
        let mutant = |status: &str| {
            json!({
                "status": status,
                "mutatorName": "EqualityOperator",
                "replacement": "a <= b",
                "location": { "start": { "line": 7, "column": 3 } },
            })
        };
        let report = json!({ "files": { "src/keys.ts": { "mutants": [
            mutant("Killed"), mutant("Timeout"), mutant("Survived"), mutant("Ignored"),
        ] } } });
        let (caught, survivors) = judged(&report).unwrap();
        assert_eq!(caught, 2);
        assert_eq!(
            survivors,
            [
                "SURVIVED src/keys.ts:7 EqualityOperator -> a <= b",
                "IGNORED src/keys.ts:7 EqualityOperator -> a <= b",
            ]
        );
        for malformed in [json!({}), json!({ "files": { "a": {} } })] {
            assert!(judged(&malformed).is_err(), "{malformed}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn crappers_status_says_whether_a_score_is_above_the_limit() {
        use std::{os::unix::process::ExitStatusExt, process::ExitStatus};
        let run = |code: i32| Output {
            status: ExitStatus::from_raw(code << 8),
            stdout: b"scores".to_vec(),
            stderr: Vec::new(),
        };
        assert_eq!(above_limit(&run(0)).unwrap(), None);
        let above = above_limit(&run(2)).unwrap().unwrap();
        assert!(
            above.starts_with(CRAP) && above.ends_with("scores"),
            "{above}"
        );
        assert!(above_limit(&run(1)).is_err());
    }

    #[test]
    fn stryker_runs_the_unit_tests_as_a_plain_command_on_the_pinned_bun() {
        let settings = stryker(Path::new("/a b/bun"), &paths(&["src/keys.ts"]), "3").unwrap();
        assert_eq!(settings["testRunner"], "command");
        assert_eq!(
            settings["commandRunner"]["command"],
            "\"/a b/bun\" test ./tests --timeout=600000"
        );
        assert_eq!(settings["mutate"], json!(["src/keys.ts"]));
        assert_eq!(settings["concurrency"], 3);
        assert!(stryker(Path::new("/a$b/bun"), &[], "3").is_err());
    }

    #[test]
    fn a_proof_expects_each_of_its_faults_and_no_other() {
        let named = |names: &[&str]| names.iter().map(ToString::to_string).collect::<Vec<_>>();
        for (found, refused, expected) in [
            (&[][..], &[][..], true),
            (&["a"], &[], false),
            (&[], &["a"], false),
            (&["a 1", "a 2"], &["a"], true),
            (&["a", "b"], &["a"], false),
            (&["a"], &["a", "b"], false),
        ] {
            let judged = as_expected(&named(found), &named(refused));
            assert_eq!(judged, expected, "{found:?} for {refused:?}");
        }
    }
}
