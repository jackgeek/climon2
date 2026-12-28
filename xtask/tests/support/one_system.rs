//! What each test file is compiled for, read from the sources, and which test
//! programs each job of `check.yml` runs (`xtask/tests/one_system_tests.rs`).

use crate::sources::{module_base, module_files};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
};
use syn::{Attribute, Item, Meta, Token, punctuated::Punctuated};

pub type Systems = BTreeSet<&'static str>;

const ALL: [&str; 3] = ["linux", "macos", "windows"];

/// The name a package's unit tests go by here, which no file in `tests/` has.
const UNIT: &str = "(unit tests)";

/// A test file: the systems it is compiled for, and the test programs that
/// include it, each as its package and its name.
#[derive(Default)]
pub struct Compiled {
    pub systems: Systems,
    pub programs: BTreeSet<(String, String)>,
}

/// Whether a `cfg` predicate holds on `system`; `None` when that depends on
/// more than the operating system.
fn holds(predicate: &Meta, system: &str) -> Option<bool> {
    match predicate {
        Meta::Path(path) if path.is_ident("test") => Some(true),
        Meta::Path(path) if path.is_ident("unix") => Some(system != "windows"),
        Meta::Path(path) if path.is_ident("windows") => Some(system == "windows"),
        Meta::NameValue(pair) if pair.path.is_ident("target_os") => {
            let syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(name),
                ..
            }) = &pair.value
            else {
                return None;
            };
            Some(name.value() == system)
        }
        Meta::List(list) => {
            let parts: Vec<_> = list
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .ok()?
                .iter()
                .map(|part| holds(part, system))
                .collect();
            // `any` holds when one part does; `all` fails when one part does.
            let settled = match list.path.get_ident()?.to_string().as_str() {
                "not" => return parts[0].map(|holds| !holds),
                "any" => true,
                "all" => false,
                _ => return None,
            };
            if parts.contains(&Some(settled)) {
                Some(settled)
            } else if parts.contains(&None) {
                None
            } else {
                Some(!settled)
            }
        }
        _ => None,
    }
}

/// Those of `systems` that `attrs` compile their item for.
fn within(systems: &Systems, attrs: &[Attribute]) -> Systems {
    let predicates: Vec<Meta> = attrs
        .iter()
        .filter(|attribute| attribute.path().is_ident("cfg"))
        .map(|attribute| attribute.parse_args().expect("a cfg predicate"))
        .collect();
    systems
        .iter()
        .copied()
        .filter(|system| {
            predicates
                .iter()
                .all(|predicate| holds(predicate, system) != Some(false))
        })
        .collect()
}

fn attributes(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(item) => &item.attrs,
        Item::Enum(item) => &item.attrs,
        Item::ExternCrate(item) => &item.attrs,
        Item::Fn(item) => &item.attrs,
        Item::ForeignMod(item) => &item.attrs,
        Item::Impl(item) => &item.attrs,
        Item::Macro(item) => &item.attrs,
        Item::Mod(item) => &item.attrs,
        Item::Static(item) => &item.attrs,
        Item::Struct(item) => &item.attrs,
        Item::Trait(item) => &item.attrs,
        Item::Type(item) => &item.attrs,
        Item::Union(item) => &item.attrs,
        Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

/// An empty `main`, all that a program with its own `main` is on a system it
/// does not test.
fn stub(item: &Item) -> bool {
    matches!(item, Item::Fn(item) if item.sig.ident == "main" && item.block.stmts.is_empty())
}

/// What a file's items are compiled for: `tests` for its test functions alone,
/// `items` for everything but a stub `main`.
#[derive(Default)]
struct Contents {
    tests: Systems,
    items: Systems,
}

/// Reads one test program's files into `found`.
struct Program<'a> {
    root: &'a Path,
    name: (String, String),
    found: &'a mut BTreeMap<String, Compiled>,
}

impl Program<'_> {
    fn file(&mut self, path: &Path, by_path: bool, systems: &Systems) {
        let text =
            fs::read_to_string(path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let file =
            syn::parse_file(&text).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
        let systems = within(systems, &file.attrs);
        let mut contents = Contents::default();
        let folder = path.parent().unwrap();
        let base = module_base(path, by_path);
        self.items(&file.items, (folder, &base), &systems, &mut contents);
        // A file whose tests all carry one system's condition is that system's,
        // whatever its imports are compiled for.
        let compiled_for = if contents.tests.is_empty() {
            contents.items
        } else {
            contents.tests
        };
        let name = path.strip_prefix(self.root).unwrap().to_str().unwrap();
        let entry = self.found.entry(name.to_owned()).or_default();
        entry.systems.extend(compiled_for);
        entry.programs.insert(self.name.clone());
    }

    fn items(
        &mut self,
        items: &[Item],
        (folder, base): (&Path, &Path),
        systems: &Systems,
        contents: &mut Contents,
    ) {
        for item in items.iter().filter(|item| !stub(item)) {
            let attrs = attributes(item);
            let systems = within(systems, attrs);
            contents.items.extend(&systems);
            match item {
                Item::Fn(_) if attrs.iter().any(|a| a.path().is_ident("test")) => {
                    contents.tests.extend(&systems);
                }
                Item::Mod(module) => {
                    let name = module.ident.to_string();
                    if let Some((_, items)) = &module.content {
                        let base = base.join(name);
                        self.items(items, (&base, &base), &systems, contents);
                    } else if !systems.is_empty() {
                        for (file, by_path) in module_files((folder, base), &name, attrs) {
                            self.file(&file, by_path, &systems);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}

fn rust_files(folder: &Path, deep: bool, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(folder).into_iter().flatten() {
        let path = entry.unwrap().path();
        if path.is_dir() && deep {
            rust_files(&path, deep, found);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            found.push(path);
        }
    }
}

/// Each test file of `package`, by its path from `root`: the files of its
/// `tests/` folder with every module they include, and its `*.<os>.tests.rs`
/// unit test files, whose suffix says what they are compiled for.
pub fn test_files(root: &Path, package: &Path) -> BTreeMap<String, Compiled> {
    let mut found = BTreeMap::new();
    let name = package.file_name().unwrap().to_str().unwrap();
    let mut programs = Vec::new();
    rust_files(&package.join("tests"), false, &mut programs);
    for path in programs {
        let program = path.file_stem().unwrap().to_str().unwrap();
        Program {
            root,
            name: (name.to_owned(), program.to_owned()),
            found: &mut found,
        }
        // A crate root's modules are beside it, as a `#[path]` file's are.
        .file(&path, true, &ALL.into());
    }
    let mut sources = Vec::new();
    rust_files(&package.join("src"), true, &mut sources);
    for path in sources {
        let path = path.strip_prefix(root).unwrap().to_str().unwrap();
        let suffix = path
            .strip_suffix(".tests.rs")
            .and_then(|stem| stem.rsplit_once('.'));
        let systems: Systems = match suffix {
            Some((_, "unix")) => ["linux", "macos"].into(),
            Some((_, os)) => ALL.into_iter().filter(|system| *system == os).collect(),
            None => continue,
        };
        let programs = [(name.to_owned(), UNIT.to_owned())].into();
        found.insert(path.to_owned(), Compiled { systems, programs });
    }
    found
}

/// The jobs of `check.yml`, each with its lines and its `cargo test` commands.
pub struct Jobs(Vec<(String, String, Vec<String>)>);

impl Jobs {
    pub fn read(text: &str) -> Self {
        let body = text.split("\njobs:\n").nth(1).expect("the jobs");
        let mut jobs: Vec<(String, Vec<&str>)> = Vec::new();
        for line in body.lines().filter(|line| !line.trim().starts_with('#')) {
            match line.strip_prefix("  ").and_then(|l| l.strip_suffix(':')) {
                Some(name) if !name.starts_with(' ') => jobs.push((name.to_owned(), Vec::new())),
                _ => jobs.last_mut().expect("a job").1.push(line),
            }
        }
        let steps = |lines: &[&str]| -> Vec<String> {
            // A job's steps may be another job's, by anchor.
            let shared = lines
                .iter()
                .find_map(|line| line.strip_prefix("    steps: *"));
            let owner = shared.map(|anchor| {
                let anchor = format!("    steps: &{anchor}");
                jobs.iter()
                    .find(|(_, lines)| lines.contains(&anchor.as_str()))
                    .expect("the anchor's job")
            });
            let tests = lines
                .iter()
                .find_map(|line| line.trim().strip_prefix("TESTS: "))
                .unwrap_or_default();
            owner
                .map_or(lines, |(_, lines)| lines)
                .iter()
                .map(|line| line.trim().trim_start_matches("run: "))
                .filter(|run| {
                    run.starts_with("cargo test ") || run.starts_with("cargo xtask test ")
                })
                .filter(|run| !run.contains("--no-run"))
                .map(|run| run.replace("--test \"$TESTS\"", "$TESTS"))
                .map(|run| {
                    // macOS's `TESTS` is one name, Windows's one `--test` each.
                    let tests = if tests.starts_with("--test") {
                        tests.to_owned()
                    } else {
                        format!("--test {tests}")
                    };
                    run.replace("$TESTS", &tests)
                })
                .collect()
        };
        Self(
            jobs.iter()
                .map(|(name, lines)| (name.clone(), lines.join("\n"), steps(lines)))
                .collect(),
        )
    }

    /// The jobs in `system`'s `tier` that run the test program. An archive job
    /// is none of them: it also needs a change to packaging.
    pub fn running(&self, system: &str, tier: &str, package: &str, program: &str) -> Vec<&str> {
        let output = format!("needs.platforms.outputs.{system}");
        self.0
            .iter()
            .filter(|(_, lines, _)| {
                (lines.contains(&format!("{output} == '{tier}'"))
                    || lines.contains(&format!("{output} != 'off'")))
                    && !lines.contains("needs.archive-scope")
            })
            .filter(|(_, _, runs)| runs.iter().any(|run| covers(run, package, program)))
            .map(|(name, _, _)| name.as_str())
            .collect()
    }

    pub fn run(&self, system: &str, tier: &str, package: &str, program: &str) -> bool {
        !self.running(system, tier, package, program).is_empty()
    }
}

/// Whether a `cargo test` command runs a package's test program.
fn covers(run: &str, package: &str, program: &str) -> bool {
    let words: Vec<_> = run.split_whitespace().collect();
    let names = |flag: &str, name: &str| words.windows(2).any(|pair| pair == [flag, name]);
    let picks = words
        .iter()
        .any(|word| ["--test", "--lib", "--bin"].contains(word));
    (words.contains(&"--workspace") || names("-p", package))
        && (!picks || names("--test", program) || (program == UNIT && words.contains(&"--lib")))
}
