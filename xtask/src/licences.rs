//! The licence texts every release archive carries, beside its `LICENSE`
//! (#2084): one text file that names each third-party crate built into the
//! archive's programs, with the licence texts and copyright notices the crate
//! ships.
//!
//! The crates are the normal dependencies of the archive's packages, as
//! `Cargo.lock` and each of the archive's targets resolve them. Development
//! and build dependencies stay out, and so do procedural macros and what they
//! need: those run in the compiler. `verify` holds the file to what the build
//! then compiled for the target, which Cargo reports on its own.
//!
//! A crate must ship a text of the licences it declares. For one that does
//! not, `pins/crate-licences/<name>-<version>.txt` supplies the text of its
//! own upstream repository, under a first line `Source: https://…`.
//!
//! The Rust standard library is no crate in `Cargo.lock`. Its texts, and those
//! of the crates it is built from, are checked in under `pins/std-licences`
//! for one compiler (#2126), and the file ends with them. A pinned compiler
//! other than that one fails the check: `tools/std-licences.py` collects the
//! texts of the new one.
//!
//! What the platform's linker and C runtime put into the programs is neither.
//! What of it asks for a text is under `pins/runtime-licences` (#2214), read
//! from linker maps and bound to the same compiler; the file ends with it.
//!
//! The file depends on `Cargo.lock` and the repository alone: no path, date or
//! host shows in it.
use crate::{quality, release};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt, fs, io,
    path::{Path, PathBuf},
    process::Command,
};

/// The file's name in every archive.
pub(crate) const FILE: &str = "THIRD-PARTY-LICENSES.txt";
/// Where the texts are that crates do not ship themselves.
const SUPPLIED: &str = "pins/crate-licences";
/// Where the standard library's texts are, one folder for each crate, and the
/// index that names the crates and the compiler they belong to.
const STANDARD: &str = "pins/std-licences";
/// The same for the code of others in the C runtime the linker adds.
const RUNTIME: &str = "pins/runtime-licences";
/// Words that only the full text of each licence holds, on one line. A crate
/// of a licence not listed here fails the check until its words are added.
const FULL_TEXTS: &[(&str, &str)] = &[
    (
        "Apache-2.0",
        "TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION",
    ),
    (
        "BSD-2-Clause",
        "Redistributions in binary form must reproduce the above copyright notice",
    ),
    (
        "BSD-3-Clause",
        "endorse or promote products derived from this software without specific prior written \
         permission",
    ),
    (
        "CDLA-Permissive-2.0",
        "Community Data License Agreement - Permissive - Version 2.0",
    ),
    (
        "ISC",
        "Permission to use, copy, modify, and/or distribute this software for",
    ),
    (
        "MIT",
        "Permission is hereby granted, free of charge, to any person obtaining a copy",
    ),
    ("Unicode-3.0", "UNICODE LICENSE V3"),
    (
        "Zlib",
        "Permission is granted to anyone to use this software for any purpose",
    ),
];
/// How the name of a file that holds a licence or a notice begins.
const NAMES: &[&str] = &[
    "license",
    "licence",
    "unlicense",
    "copying",
    "copyright",
    "notice",
    "authors",
];
/// The extensions of source code, which such a name does not make a licence.
const SOURCE: &[&str] = &["rs", "c", "h", "py", "sh", "js", "ts", "toml"];

/// A third-party crate at one version.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(crate) struct Crate {
    name: String,
    version: String,
}

impl fmt::Display for Crate {
    fn fmt(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        write!(formatter, "{} {}", self.name, self.version)
    }
}

/// A crate's licence expression and its texts, each under the name of the
/// file it comes from.
struct Licensed {
    expression: String,
    texts: Vec<(String, String)>,
}

/// What a compiler and its linker put into programs beside the crates.
struct Standard {
    /// What `rustc --version` says of the compiler.
    compiler: String,
    /// The standard library's crates.
    crates: BTreeMap<Crate, Licensed>,
    /// The code of others in the C runtime.
    runtime: BTreeMap<Crate, Licensed>,
}

/// The text of [`FILE`] for the archive that holds `packages` built for
/// `targets`.
pub(crate) fn text(root: &Path, packages: &[(&str, &str)], targets: &[&str]) -> io::Result<String> {
    let crates = linked(root, packages, targets)?;
    let standard = standard(root, &compiler(root)?, targets)?;
    Ok(render(&crates, &standard))
}

/// The third-party crates built into `packages` for `targets`.
fn linked(
    root: &Path,
    packages: &[(&str, &str)],
    targets: &[&str],
) -> io::Result<BTreeMap<Crate, Licensed>> {
    let metadata = cargo(root, &["metadata", "--locked", "--format-version", "1"])?;
    let metadata: Value = serde_json::from_str(&metadata)?;
    let sources = third_party(&metadata);
    let supplied = root.join(SUPPLIED);
    let crates = shipped(root, packages, targets)?.into_iter();
    every(crates.filter_map(|shipped| {
        let package = sources.get(&shipped)?; // None is one of the workspace's own.
        Some(licensed(package, &shipped, &supplied).map(|licensed| (shipped, licensed)))
    }))
}

/// All of `crates`, or every problem among them in one error.
fn every(
    crates: impl Iterator<Item = io::Result<(Crate, Licensed)>>,
) -> io::Result<BTreeMap<Crate, Licensed>> {
    let mut problems = Vec::new();
    let crates = crates
        .filter_map(|made| made.map_err(|error| problems.push(error.to_string())).ok())
        .collect();
    if problems.is_empty() {
        Ok(crates)
    } else {
        Err(io::Error::other(problems.join("\n")))
    }
}

/// What `compiler` and its linker add for `targets`, from the texts checked in
/// for it.
fn standard(root: &Path, compiler: &str, targets: &[&str]) -> io::Result<Standard> {
    let library = index(
        root,
        STANDARD,
        compiler,
        "Collect its texts with `python3 tools/std-licences.py`",
    )?;
    let runtime = index(
        root,
        RUNTIME,
        compiler,
        "Read the linker maps again, as docs/for-humans/distribution.md says, then correct that \
         folder and its index.json",
    )?;
    let mut packages = Vec::new();
    for target in targets {
        packages.extend(built_for(&library, target)?);
    }
    let added =
        entries(&runtime).filter(|package| targets.iter().any(|target| is_for(package, target)));
    Ok(Standard {
        compiler: compiler.to_owned(),
        crates: every(
            packages
                .into_iter()
                .map(|package| checked_in(root, STANDARD, package)),
        )?,
        runtime: every(added.map(|package| checked_in(root, RUNTIME, package)))?,
    })
}

/// The index of the texts checked in under `folder`, which must be those of
/// `compiler`; if they are not, `remedy` says what to do.
fn index(root: &Path, folder: &str, compiler: &str, remedy: &str) -> io::Result<Value> {
    let index = fs::read_to_string(root.join(folder).join("index.json"))?;
    let index: Value = serde_json::from_str(&index)?;
    let pinned = index["rustc"].as_str().unwrap_or_default();
    if pinned == compiler {
        return Ok(index);
    }
    Err(io::Error::other(format!(
        "{folder} holds the licence texts for {pinned}, but the compiler is {compiler}. {remedy}"
    )))
}

fn entries(index: &Value) -> impl Iterator<Item = &Value> {
    index["crates"].as_array().into_iter().flatten()
}

/// The crate that `package`, an entry of the index of `folder`, names, with its
/// texts.
fn checked_in(root: &Path, folder: &str, package: &Value) -> io::Result<(Crate, Licensed)> {
    let named = named(package);
    let texts = format!("{folder}/{}-{}/Cargo.toml", named.name, named.version);
    let mut package = package.clone();
    package["manifest_path"] = root.join(texts).to_string_lossy().into();
    let licensed = licensed(&package, &named, &root.join(SUPPLIED))?;
    Ok((named, licensed))
}

/// The crates of `index` that the standard library for `target` is built from.
fn built_for<'a>(index: &'a Value, target: &str) -> io::Result<Vec<&'a Value>> {
    let built: Vec<_> = entries(index)
        .filter(|package| is_for(package, target))
        .collect();
    if built.is_empty() {
        return Err(io::Error::other(format!(
            "{STANDARD} holds no texts for {target}: add it to TARGETS in tools/std-licences.py \
             and run that"
        )));
    }
    Ok(built)
}

fn is_for(package: &Value, target: &str) -> bool {
    let mut targets = package["targets"].as_array().into_iter().flatten();
    targets.any(|built| built == target)
}

/// What `rustc --version` says of the compiler that builds the workspace.
fn compiler(root: &Path) -> io::Result<String> {
    let output = quality::output(Command::new("rustc").arg("--version").current_dir(root))?;
    let version = String::from_utf8(output.stdout).map_err(io::Error::other)?;
    Ok(version.trim_end().to_owned())
}

/// Fails unless `text` covers what was built for `target` in `build`: it must
/// name every third-party crate among `messages`, the build's own reports, and
/// hold the texts of the standard library the compiler links in and of what the
/// linker adds.
pub(crate) fn verify(
    root: &Path,
    text: &str,
    messages: &str,
    build: &Path,
    target: &str,
) -> io::Result<()> {
    verify_crates(text, messages, &build.join(target))?;
    let standard = standard(root, &compiler(root)?, &[target])?;
    let missing: Vec<_> = standard
        .crates
        .iter()
        .chain(&standard.runtime)
        .filter(|(named, licensed)| !holds(text, named, licensed))
        .map(|(named, _)| named.to_string())
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{FILE} lacks the texts of {}, which {} and its linker put into programs for \
             {target}",
            missing.join(", "),
            standard.compiler
        )))
    }
}

/// Whether `text` names a crate and holds each of its texts whole.
fn holds(text: &str, named: &Crate, licensed: &Licensed) -> bool {
    let name = named.to_string();
    let mut texts = licensed.texts.iter();
    text.lines().any(|line| line == name) && texts.all(|(_, part)| text.contains(part.as_str()))
}

/// Fails unless `text` names every third-party crate among `messages` that was
/// compiled into `folder`, a target's output. What runs on the build host is
/// compiled into another folder.
fn verify_crates(text: &str, messages: &str, folder: &Path) -> io::Result<()> {
    let built = built(messages, folder)?;
    if built.is_empty() {
        return Err(io::Error::other(format!(
            "the build reported no third-party crate in {}",
            folder.display()
        )));
    }
    let named: BTreeSet<_> = text.lines().collect();
    let missing: Vec<_> = built
        .iter()
        .map(Crate::to_string)
        .filter(|built| !named.contains(built.as_str()))
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{FILE} lacks {}, which the release build compiled",
            missing.join(", ")
        )))
    }
}

/// The third-party crates `messages`, Cargo's JSON build messages, put in
/// `folder`.
fn built(messages: &str, folder: &Path) -> io::Result<BTreeSet<Crate>> {
    let mut crates = BTreeSet::new();
    for line in messages.lines() {
        let message: Value = serde_json::from_str(line)?;
        let id = message["package_id"].as_str().unwrap_or_default();
        if is_output(&message, folder) && !id.starts_with("path+") {
            crates.insert(identified(id)?);
        }
    }
    Ok(crates)
}

fn is_output(message: &Value, folder: &Path) -> bool {
    message["filenames"].as_array().is_some_and(|files| {
        files
            .iter()
            .filter_map(Value::as_str)
            .any(|file| Path::new(file).starts_with(folder))
    })
}

/// The crate a package id such as `registry+https://…#anyhow@1.0.104` names.
fn identified(id: &str) -> io::Result<Crate> {
    let (name, version) = id
        .rsplit_once('#')
        .and_then(|(_, package)| package.split_once('@'))
        .ok_or_else(|| io::Error::other(format!("unexpected package id {id}")))?;
    Ok(Crate {
        name: name.to_owned(),
        version: version.to_owned(),
    })
}

fn cargo(root: &Path, args: &[&str]) -> io::Result<String> {
    let output = quality::output(release::cargo(root).args(args))?;
    String::from_utf8(output.stdout).map_err(io::Error::other)
}

/// Every package in `metadata` that is not the workspace's own.
fn third_party(metadata: &Value) -> BTreeMap<Crate, &Value> {
    let packages = metadata["packages"].as_array().into_iter().flatten();
    packages
        .filter(|package| !package["source"].is_null())
        .map(|package| (named(package), package))
        .collect()
}

/// The crate that `package`, an object of a crate's metadata, describes.
fn named(package: &Value) -> Crate {
    let field = |name: &str| package[name].as_str().unwrap_or_default().to_owned();
    Crate {
        name: field("name"),
        version: field("version"),
    }
}

/// Every crate built into `packages` for `targets`, the workspace's own
/// included. Each package is resolved alone, as the release builds it.
fn shipped(
    root: &Path,
    packages: &[(&str, &str)],
    targets: &[&str],
) -> io::Result<BTreeSet<Crate>> {
    let mut crates = BTreeSet::new();
    for target in targets {
        for (package, _) in packages {
            let tree = cargo(
                root,
                &[
                    "tree",
                    "--locked",
                    "--package",
                    package,
                    "--target",
                    target,
                    "--edges",
                    "normal,no-proc-macro",
                    "--prefix",
                    "none",
                    "--format",
                    "{p}",
                ],
            )?;
            crates.extend(tree.lines().filter_map(listed));
        }
    }
    Ok(crates)
}

/// The crate a `cargo tree` line such as `anyhow v1.0.104 (*)` names.
fn listed(line: &str) -> Option<Crate> {
    let mut words = line.split(' ');
    Some(Crate {
        name: words.next()?.to_owned(),
        version: words.next()?.strip_prefix('v')?.to_owned(),
    })
}

/// `named`'s licence texts: those in its `package`'s folder, and the one in
/// the folder `supplied` if there is one.
fn licensed(package: &Value, named: &Crate, supplied: &Path) -> io::Result<Licensed> {
    let manifest = Path::new(package["manifest_path"].as_str().unwrap_or_default());
    let folder = manifest.parent().expect("a manifest is in a folder");
    let mut files = BTreeSet::new();
    find(folder, &mut files)?;
    files.extend(
        package["license_file"]
            .as_str()
            .map(|file| folder.join(file)),
    );
    let mut texts = Vec::new();
    for file in files {
        let name = file.strip_prefix(folder).unwrap_or(&file);
        let name = name.to_string_lossy().replace('\\', "/");
        texts.push((name, read(&file)?));
    }
    texts.extend(supplied_text(named, supplied)?);
    let expression = package["license"].as_str().unwrap_or("see its text");
    if let Some(lacking) = lacking(expression, &texts) {
        return Err(io::Error::other(format!(
            "{named} ships no full text of its licence, {lacking}. If it does and the licence is \
             new here, add its words to FULL_TEXTS in xtask/src/licences.rs. If not, put the text \
             its upstream repository has in {SUPPLIED}/{}-{}.txt, under a first line \
             `Source: https://…`",
            named.name, named.version
        )));
    }
    Ok(Licensed {
        expression: expression.to_owned(),
        texts,
    })
}

/// Adds to `files` every licence or notice file in `folder` and below it: a
/// crate can hold code of others, with its licence beside that code.
fn find(folder: &Path, files: &mut BTreeSet<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            find(&path, files)?;
        } else if is_licence(&path) {
            files.insert(path);
        }
    }
    Ok(())
}

fn is_licence(file: &Path) -> bool {
    let lower = |part: Option<&std::ffi::OsStr>| {
        part.unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase()
    };
    let name = lower(file.file_name());
    let folder = lower(file.parent().and_then(Path::file_name));
    (NAMES.iter().any(|start| name.starts_with(start)) || folder == "licenses")
        && !SOURCE.contains(&lower(file.extension()).as_str())
}

/// `file`'s text with LF line endings and no blank lines around it.
fn read(file: &Path) -> io::Result<String> {
    let text = fs::read_to_string(file)
        .map_err(|error| io::Error::new(error.kind(), format!("{}: {error}", file.display())))?;
    let text = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    Ok(text.trim_matches('\n').to_owned())
}

/// The text supplied for `named`, under the address it was taken from.
fn supplied_text(named: &Crate, folder: &Path) -> io::Result<Option<(String, String)>> {
    let file = folder.join(format!("{}-{}.txt", named.name, named.version));
    if !file.try_exists()? {
        return Ok(None);
    }
    let text = read(&file)?;
    let (source, text) = text
        .strip_prefix("Source: ")
        .filter(|text| text.starts_with("https://"))
        .and_then(|text| text.split_once('\n'))
        .ok_or_else(|| {
            io::Error::other(format!(
                "{} does not begin with a line `Source: https://…`",
                file.display()
            ))
        })?;
    Ok(Some((
        source.to_owned(),
        text.trim_matches('\n').to_owned(),
    )))
}

/// The part of the licence `expression` that `texts` hold no full text for.
/// Of licences offered as a choice, one text is enough.
fn lacking<'a>(expression: &'a str, texts: &[(String, String)]) -> Option<&'a str> {
    let texts: Vec<_> = texts.iter().map(|(_, text)| one_line(text)).collect();
    let held = |licence: &str| {
        FULL_TEXTS
            .iter()
            .filter(|(name, _)| *name == licence)
            .any(|(_, words)| texts.iter().any(|text| text.contains(words)))
    };
    expression
        .split(" AND ")
        .find(|choice| !choice.split([' ', '/', '(', ')']).any(held))
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The texts of a file, each different one once under its number.
#[derive(Default)]
struct Texts<'a> {
    numbers: BTreeMap<&'a str, usize>,
    written: String,
}

impl<'a> Texts<'a> {
    fn number(&mut self, text: &'a str) -> usize {
        let next = self.numbers.len() + 1;
        let number = *self.numbers.entry(text).or_insert(next);
        if number == next {
            self.written
                .push_str(&format!("\n{:=<79}\nText {number}\n\n{text}\n", ""));
        }
        number
    }
}

/// The file: every crate with the numbers of its texts, then the standard
/// library's and the C runtime's in the same way, then each different text
/// once.
fn render(crates: &BTreeMap<Crate, Licensed>, standard: &Standard) -> String {
    let mut texts = Texts::default();
    let crates = list(crates, &mut texts);
    let library = list(&standard.crates, &mut texts);
    let runtime = runtime(&standard.runtime, &mut texts);
    format!(
        "The programs in this archive are built from climon2, whose licence is in LICENSE,\n\
         and from the third-party crates below, published on https://crates.io. Under each\n\
         crate and its version are the licence it declares and the files with its licence\n\
         texts and copyright notices. The texts follow the lists, each different one once.\n\
         {crates}\n\
         {:=<79}\n\
         The programs also hold the Rust standard library, `std` below, as it comes with\n\
         {},\n\
         and the crates that library is itself built from.\n\
         {library}{runtime}{}",
        "", standard.compiler, texts.written
    )
}

/// The section on the C runtime, empty if it holds no code of others.
fn runtime<'a>(crates: &'a BTreeMap<Crate, Licensed>, texts: &mut Texts<'a>) -> String {
    if crates.is_empty() {
        return String::new();
    }
    format!(
        "\n{:=<79}\n\
         The programs also hold parts of Microsoft's C runtime. These parts of it are the\n\
         work of others, as found in the versions named.\n\
         {}",
        "",
        list(crates, texts)
    )
}

fn list<'a>(crates: &'a BTreeMap<Crate, Licensed>, texts: &mut Texts<'a>) -> String {
    let mut list = String::new();
    for (named, licensed) in crates {
        list.push_str(&format!("\n{named}\n    {}\n", licensed.expression));
        for (file, text) in &licensed.texts {
            list.push_str(&format!("    {file}: text {}\n", texts.number(text)));
        }
    }
    list
}

#[cfg(test)]
mod tests;
