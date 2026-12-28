//! The platform file rules (ADR 0003), checked on a tree of source files.
//!
//! A **platform file** is a source file whose name ends in an operating
//! system's suffix: `<source>.<os>.rs`, a part `<source>.<part>.<os>.rs`, or
//! its tests `<source>.<os>.tests.rs`, where `<os>` is one of
//! [`OPERATING_SYSTEMS`]. Every other file of `src` is **neutral**.
//!
//! - `condition`: a neutral file holds no `cfg`, `cfg!` or `cfg_attr` naming
//!   [`CONDITIONS`] or [`PLATFORM_FILE_CONDITIONS`] but its include block,
//!   and a platform file holds none naming [`CONDITIONS`].
//! - `std-os` and `crate`: a neutral file names no path under `std::os` and
//!   none of [`PLATFORM_CRATES`].
//! - `include`: a neutral file includes a platform file only in the
//!   decided shape, at its top level: `#[cfg(<condition>)]`,
//!   `#[path = "<source>.<os>.rs"]`, `mod <os>;` (or a test-only
//!   `#[cfg(all(test, <condition>))]`, `#[path = "<source>.<os>.tests.rs"]`,
//!   `mod <os>_tests;`), and `#[cfg(<condition>)] use <os> as os;`. Each
//!   suffix has one condition spelling. Only an exception module
//!   ([`EXCEPTION_MODULES`]) is `pub`.
//! - `included`: each platform file is included exactly once, from its
//!   neutral `<source>.rs` or, for a part or tests, its `<source>.<os>.rs`.
//! - `re-export`: a neutral file has no `pub use` from a platform module,
//!   by glob or by name.
//! - `exception`: a path through an exception module is written only in a
//!   platform file of that module's family.
//! - `test-file`: a top-level file of `climon2-platform/tests` named
//!   `<piece>_<os>.rs` has one file-level `#![cfg(<condition>)]`, spelled as
//!   its suffix is in `src`; any other file there holds no condition, and
//!   no file holds one below file level.
//! - `climb`: no `#[path]` climbs with `..` to a file under a `src` folder.
//!   The coverage report names such a file by the unresolved path
//!   (`src/a/../b.rs`), which the CRAP check and the mutator match to no
//!   source file, so the gates see it untested (#1803). The file goes beside
//!   or below the file that includes it.

use proc_macro2::{Spacing, TokenStream, TokenTree};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt,
};
use syn::{
    Attribute, ItemMod, ItemUse, Macro, UseTree, Visibility,
    spanned::Spanned,
    visit::{self, Visit},
};

/// Each suffix and the one way its condition is written.
pub const OPERATING_SYSTEMS: [(&str, &str); 4] = [
    ("linux", "target_os = \"linux\""),
    ("macos", "target_os = \"macos\""),
    ("windows", "windows"),
    ("unix", "unix"),
];

/// The names that make a condition a platform condition.
pub const CONDITIONS: [&str; 4] = ["unix", "windows", "target_os", "target_family"];

/// Names a condition may use only inside a platform file.
pub const PLATFORM_FILE_CONDITIONS: [&str; 2] = ["target_env", "target_arch"];

/// The crates only a platform file uses. `socket2` is allowed everywhere.
pub const PLATFORM_CRATES: [&str; 4] = ["libc", "windows_sys", "signal_hook", "nix"];

/// Each exception module (ADR 0003): its neutral file, its module, and the
/// suffixes of the platform files that may reach it.
pub const EXCEPTION_MODULES: [(&str, &str, [&str; 3]); 1] = [(
    "crates/climon2-platform/src/process.rs",
    "unix",
    ["unix", "linux", "macos"],
)];

/// The folder whose top-level test files the `test-file` rule reads.
pub const PLATFORM_TESTS: &str = "crates/climon2-platform/tests/";

const PAGE: &str = "(docs/for-humans/architecture/platform-files.md)";

/// One source file of the tree, by its path from the repository.
pub struct Source<'a> {
    pub path: &'a str,
    pub text: &'a str,
}

/// One kind of fault.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    Condition,
    StdOs,
    Crate,
    Include,
    Included,
    ReExport,
    Exception,
    TestFile,
    Climb,
}

impl Rule {
    pub fn name(self) -> &'static str {
        match self {
            Rule::Condition => "condition",
            Rule::StdOs => "std-os",
            Rule::Crate => "crate",
            Rule::Include => "include",
            Rule::Included => "included",
            Rule::ReExport => "re-export",
            Rule::Exception => "exception",
            Rule::TestFile => "test-file",
            Rule::Climb => "climb",
        }
    }

    /// Where the code goes instead.
    pub fn sentence(self) -> &'static str {
        match self {
            Rule::Condition | Rule::StdOs | Rule::Crate => {
                "platform-specific code goes in a platform file in climon2-platform, \
                 `<source>.<os>.rs` beside its neutral `<source>.rs`, behind a neutral \
                 interface; a neutral file's only platform condition is its include block, \
                 and a platform file holds none"
            }
            Rule::Include => {
                "a neutral `<source>.rs` includes `<source>.<os>.rs` at its top level as \
                 `#[cfg(<condition>)]`, `#[path = \"<source>.<os>.rs\"]`, `mod <os>;`, with \
                 `#[cfg(<condition>)] use <os> as os;` where needed, the condition spelled \
                 as its suffix requires (`.unix.rs` and others in climon2-platform)"
            }
            Rule::Included => {
                "include each platform file once: `<source>.<os>.rs` from `<source>.rs`, \
                 a part `<source>.<part>.<os>.rs` or tests `<source>.<os>.tests.rs` from \
                 `<source>.<os>.rs` in climon2-platform"
            }
            Rule::ReExport => {
                "declare each item once in the neutral `<source>.rs`, calling `os::…`; \
                 nothing in a platform file of climon2-platform is visible outside its module"
            }
            Rule::Exception => {
                "an exception module is reached only from a platform file of its family, \
                 such as `<source>.unix.rs` in climon2-platform"
            }
            Rule::TestFile => {
                "a test file of climon2-platform for one platform is `tests/<piece>_<os>.rs` \
                 with one file-level `#![cfg(<condition>)]`; a contract suite \
                 `tests/seam_<piece>.rs` has none, and no condition sits below file level"
            }
            Rule::Climb => {
                "a `#[path]` names a file beside or below the file that includes it, never \
                 with `..`: the coverage report keeps the unresolved path, and the CRAP check \
                 and the mutator then find no test reaching the file"
            }
        }
    }
}

/// One fault, at a line of a file.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fault {
    pub path: String,
    pub line: usize,
    pub rule: Rule,
    pub detail: String,
}

impl fmt::Display for Fault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "{}:{}: {}: {} {PAGE}",
            self.path,
            self.line,
            self.detail,
            self.rule.sentence()
        )
    }
}

/// Every fault in `tree`, by path and line.
pub fn faults(tree: &[Source]) -> Vec<Fault> {
    let mut found = Vec::new();
    let mut includes: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for source in tree {
        let file =
            syn::parse_file(source.text).unwrap_or_else(|error| panic!("{}: {error}", source.path));
        if let Some(name) = source.path.strip_prefix(PLATFORM_TESTS) {
            found.extend(test_file(source.path, name, &file));
            continue;
        }
        for target in included_files(source.path, &file) {
            includes
                .entry(target)
                .or_default()
                .push(source.path.to_owned());
        }
        let mut checker = Checker::new(source.path, &file);
        for item in &file.items {
            checker.visit_item(item);
        }
        for attribute in &file.attrs {
            checker.visit_attribute(attribute);
        }
        found.extend(checker.faults);
    }
    for source in tree {
        if !source.path.starts_with(PLATFORM_TESTS) && suffix(source.path).is_some() {
            found.extend(inclusion(source.path, includes.get(source.path)));
        }
    }
    found.sort();
    found
}

/// The operating system a file's name ends in, if it is a platform file.
pub fn suffix(path: &str) -> Option<&'static str> {
    let name = path.rsplit('/').next()?.strip_suffix(".rs")?;
    let name = name.strip_suffix(".tests").unwrap_or(name);
    let (_, os) = name.rsplit_once('.')?;
    OPERATING_SYSTEMS
        .iter()
        .find(|(known, _)| *known == os)
        .map(|(known, _)| *known)
}

fn spelling(os: &str) -> Option<&'static str> {
    OPERATING_SYSTEMS
        .iter()
        .find(|(known, _)| *known == os)
        .map(|(_, spelling)| *spelling)
}

fn folder(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// `path` with each `.` and `name/..` taken out.
fn normal(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "." | "" => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

fn path_attribute(attrs: &[Attribute]) -> Option<String> {
    attrs.iter().find_map(|attribute| match &attribute.meta {
        syn::Meta::NameValue(pair) if pair.path.is_ident("path") => match &pair.value {
            syn::Expr::Lit(syn::ExprLit {
                lit: syn::Lit::Str(path),
                ..
            }) => Some(path.value()),
            _ => None,
        },
        _ => None,
    })
}

/// The file each top-level `#[path]` module of `file` at `path` includes.
fn included_files(path: &str, file: &syn::File) -> Vec<String> {
    file.items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Mod(module) if module.content.is_none() => path_attribute(&module.attrs),
            _ => None,
        })
        .map(|target| normal(&format!("{}/{target}", folder(path))))
        .collect()
}

/// The files that may include the platform file at `path`.
fn includers(path: &str) -> Vec<String> {
    let folder = folder(path);
    let name = path.rsplit('/').next().unwrap_or(path);
    let name = name.strip_suffix(".rs").unwrap_or(name);
    if let Some(base) = name.strip_suffix(".tests") {
        let mut allowed = vec![format!("{folder}/{base}.rs")];
        if let Some((source, _)) = base.rsplit_once('.')
            && !source.contains('.')
        {
            allowed.push(format!("{folder}/{source}.rs"));
        }
        return allowed;
    }
    let (source, os) = name.rsplit_once('.').unwrap_or((name, ""));
    match source.split_once('.') {
        Some((source, _part)) => vec![format!("{folder}/{source}.{os}.rs")],
        None => vec![format!("{folder}/{source}.rs")],
    }
}

fn inclusion(path: &str, by: Option<&Vec<String>>) -> Option<Fault> {
    let by: &[String] = by.map_or(&[], Vec::as_slice);
    let allowed = includers(path);
    if let [only] = by
        && allowed.contains(only)
    {
        return None;
    }
    Some(Fault {
        path: path.to_owned(),
        line: 1,
        rule: Rule::Included,
        detail: format!(
            "included {} times ({}), not once from `{}`",
            by.len(),
            by.join(", "),
            allowed.join("` or `")
        ),
    })
}

/// Whether `tokens` name any of `names` as an identifier.
fn names(tokens: &TokenStream, names: &[&str]) -> bool {
    tokens.clone().into_iter().any(|token| match token {
        TokenTree::Ident(ident) => names.iter().any(|name| ident == name),
        TokenTree::Group(group) => self::names(&group.stream(), names),
        _ => false,
    })
}

/// The condition of a `cfg` or `cfg_attr` attribute, or `None`.
fn condition(attribute: &Attribute) -> Option<TokenStream> {
    let path = attribute.path();
    if !(path.is_ident("cfg") || path.is_ident("cfg_attr")) {
        return None;
    }
    match &attribute.meta {
        syn::Meta::List(list) => Some(list.tokens.clone()),
        _ => None,
    }
}

fn same(tokens: &TokenStream, spelling: &str) -> bool {
    spelling
        .parse::<TokenStream>()
        .is_ok_and(|expected| expected.to_string() == tokens.to_string())
}

fn is_cfg(attribute: &Attribute, spelling: &str) -> bool {
    attribute.path().is_ident("cfg")
        && condition(attribute).is_some_and(|tokens| same(&tokens, spelling))
}

/// The paths a token stream spells, `a::b::c`, each as its segments.
fn token_paths(tokens: &TokenStream, paths: &mut Vec<(Vec<String>, usize)>) {
    let mut current: Vec<String> = Vec::new();
    let mut line = 0;
    let mut joined = false;
    let mut colons = 0;
    for token in tokens.clone() {
        match token {
            TokenTree::Ident(ident) => {
                if !joined && !current.is_empty() {
                    paths.push((std::mem::take(&mut current), line));
                }
                if current.is_empty() {
                    line = ident.span().start().line;
                }
                current.push(ident.to_string());
                joined = false;
            }
            TokenTree::Punct(punct) if punct.as_char() == ':' => {
                colons += 1;
                if punct.spacing() == Spacing::Alone {
                    joined = colons == 2;
                    colons = 0;
                }
            }
            other => {
                if !current.is_empty() {
                    paths.push((std::mem::take(&mut current), line));
                }
                joined = false;
                colons = 0;
                if let TokenTree::Group(group) = other {
                    token_paths(&group.stream(), paths);
                }
            }
        }
    }
    if !current.is_empty() {
        paths.push((current, line));
    }
}

/// Every path a `use` tree names, each with the line of its leaf.
fn use_paths(tree: &UseTree, prefix: &mut Vec<String>, paths: &mut Vec<(Vec<String>, usize)>) {
    match tree {
        UseTree::Path(path) => {
            prefix.push(path.ident.to_string());
            use_paths(&path.tree, prefix, paths);
            prefix.pop();
        }
        UseTree::Name(name) => {
            let mut full = prefix.clone();
            full.push(name.ident.to_string());
            paths.push((full, name.ident.span().start().line));
        }
        UseTree::Rename(rename) => {
            let mut full = prefix.clone();
            full.push(rename.ident.to_string());
            paths.push((full, rename.ident.span().start().line));
        }
        UseTree::Glob(glob) => {
            let mut full = prefix.clone();
            full.push("*".to_owned());
            paths.push((full, glob.star_token.span().start().line));
        }
        UseTree::Group(group) => {
            for tree in &group.items {
                use_paths(tree, prefix, paths);
            }
        }
    }
}

fn first_segment(tree: &UseTree) -> Option<String> {
    match tree {
        UseTree::Path(path) if path.ident == "self" => first_segment(&path.tree),
        UseTree::Path(path) => Some(path.ident.to_string()),
        UseTree::Name(name) => Some(name.ident.to_string()),
        UseTree::Rename(rename) => Some(rename.ident.to_string()),
        _ => None,
    }
}

/// What a file is to the rules.
enum Kind {
    Neutral { stem: String },
    Platform(&'static str),
}

/// Reads one file of `src` for every rule but `included` and `test-file`.
struct Checker<'a> {
    path: &'a str,
    kind: Kind,
    /// How many inline modules deep the visit is.
    depth: usize,
    /// The modules of this file a `pub use` may not reach.
    platform_modules: BTreeSet<String>,
    faults: Vec<Fault>,
}

impl<'a> Checker<'a> {
    fn new(path: &'a str, file: &syn::File) -> Self {
        let kind = match suffix(path) {
            Some(os) => Kind::Platform(os),
            None => {
                let name = path.rsplit('/').next().unwrap_or(path);
                let stem = name.strip_suffix(".rs").unwrap_or(name).to_owned();
                Kind::Neutral { stem }
            }
        };
        let mut platform_modules: BTreeSet<String> = OPERATING_SYSTEMS
            .iter()
            .flat_map(|(os, _)| [(*os).to_owned(), format!("{os}_tests")])
            .collect();
        platform_modules.insert("os".to_owned());
        for item in &file.items {
            if let syn::Item::Mod(module) = item
                && module.attrs.iter().any(|attribute| {
                    condition(attribute).is_some_and(|tokens| names(&tokens, &CONDITIONS))
                })
            {
                platform_modules.insert(module.ident.to_string());
            }
        }
        Checker {
            path,
            kind,
            depth: 0,
            platform_modules,
            faults: Vec::new(),
        }
    }

    fn fault(&mut self, line: usize, rule: Rule, detail: String) {
        self.faults.push(Fault {
            path: self.path.to_owned(),
            line,
            rule,
            detail,
        });
    }

    fn platform_os(&self) -> Option<&'static str> {
        match self.kind {
            Kind::Platform(os) => Some(os),
            Kind::Neutral { .. } => None,
        }
    }

    fn forbidden_conditions(&self) -> Vec<&'static str> {
        let mut forbidden = CONDITIONS.to_vec();
        if self.platform_os().is_none() {
            forbidden.extend(PLATFORM_FILE_CONDITIONS);
        }
        forbidden
    }

    fn check_condition(&mut self, tokens: &TokenStream, line: usize, written: String) {
        if names(tokens, &self.forbidden_conditions()) {
            self.fault(line, Rule::Condition, format!("`{written}`"));
        }
    }

    fn check_path(&mut self, segments: &[String], line: usize) {
        let segments: Vec<&str> = segments.iter().map(String::as_str).collect();
        let written = segments.join("::");
        if self.platform_os().is_none() {
            if segments.starts_with(&["std", "os"]) {
                self.fault(line, Rule::StdOs, format!("`{written}`"));
            } else if segments
                .first()
                .is_some_and(|first| PLATFORM_CRATES.contains(first))
            {
                self.fault(line, Rule::Crate, format!("`{written}`"));
            }
        }
        for (file, module, family) in EXCEPTION_MODULES {
            let seam = file
                .rsplit('/')
                .next()
                .unwrap_or(file)
                .trim_end_matches(".rs");
            let through = segments.windows(2).any(|pair| pair == [seam, module]);
            let allowed = self.platform_os().is_some_and(|os| family.contains(&os));
            if through && !allowed {
                self.fault(line, Rule::Exception, format!("`{written}`"));
            }
        }
    }

    /// Whether a module declaration is an include of a platform file.
    fn is_include_mod(&self, module: &ItemMod) -> bool {
        let name = module.ident.to_string();
        module.content.is_none()
            && (OPERATING_SYSTEMS
                .iter()
                .any(|(os, _)| name == *os || name == format!("{os}_tests"))
                || module.attrs.iter().any(|attribute| {
                    condition(attribute)
                        .is_some_and(|tokens| names(&tokens, &self.forbidden_conditions()))
                })
                || path_attribute(&module.attrs).is_some_and(|target| suffix(&target).is_some()))
    }

    /// Whether an include module is in the decided shape.
    fn include_mod_shape(&self, stem: &str, module: &ItemMod) -> bool {
        let name = module.ident.to_string();
        let (os, tests) = match name.strip_suffix("_tests") {
            Some(os) => (os, true),
            None => (name.as_str(), false),
        };
        let Some(spelling) = spelling(os) else {
            return false;
        };
        let (condition, target) = if tests {
            (
                format!("all(test, {spelling})"),
                format!("{stem}.{os}.tests.rs"),
            )
        } else {
            (spelling.to_owned(), format!("{stem}.{os}.rs"))
        };
        let exception = EXCEPTION_MODULES
            .iter()
            .any(|(file, module, _)| *file == self.path && *module == os && !tests);
        let visible = match module.vis {
            Visibility::Inherited => true,
            Visibility::Public(_) => exception,
            Visibility::Restricted(_) => false,
        };
        let [cfg, path] = &module.attrs[..] else {
            return false;
        };
        visible
            && self.depth == 0
            && is_cfg(cfg, &condition)
            && path_attribute(std::slice::from_ref(path)).is_some_and(|written| written == target)
    }

    /// Whether a `use` names a platform module under another name.
    fn is_include_use(&self, item: &ItemUse) -> bool {
        matches!(&item.tree, UseTree::Rename(rename)
            if self.platform_modules.contains(&rename.ident.to_string()))
    }

    fn include_use_shape(&self, item: &ItemUse) -> bool {
        let UseTree::Rename(rename) = &item.tree else {
            return false;
        };
        let Some(spelling) = spelling(&rename.ident.to_string()) else {
            return false;
        };
        let [cfg] = &item.attrs[..] else {
            return false;
        };
        self.depth == 0
            && matches!(item.vis, Visibility::Inherited)
            && rename.rename == "os"
            && is_cfg(cfg, spelling)
    }

    /// A `climb` fault for each of `module`'s `#[path]`s, or `cfg_attr`
    /// paths, that climbs with
    /// `..` to a file under a `src` folder, naming where the file goes.
    fn check_climb(&mut self, module: &ItemMod) {
        for attribute in &module.attrs {
            let Some(written) = crate::sources::path_attribute(std::slice::from_ref(attribute))
            else {
                continue;
            };
            let target = normal(&format!("{}/{written}", folder(self.path)));
            if written.split(['/', '\\']).any(|part| part == "..")
                && target.split('/').any(|part| part == "src")
            {
                let name = target.rsplit('/').next().unwrap_or(&target);
                let detail = format!(
                    "`#[path = \"{written}\"]` climbs with `..`; move `{target}` beside \
                     its includer, as `{}/{name}`, or below it",
                    folder(self.path)
                );
                self.fault(attribute.span().start().line, Rule::Climb, detail);
            }
        }
    }

    fn include_fault(&mut self, line: usize) {
        let detail = "an include out of its decided shape".to_owned();
        self.fault(line, Rule::Include, detail);
    }
}

impl<'ast> Visit<'ast> for Checker<'_> {
    fn visit_item_mod(&mut self, module: &'ast ItemMod) {
        self.check_climb(module);
        if let Kind::Neutral { stem } = &self.kind
            && self.is_include_mod(module)
        {
            if !self.include_mod_shape(&stem.clone(), module) {
                self.include_fault(module.span().start().line);
            }
            return;
        }
        self.depth += 1;
        visit::visit_item_mod(self, module);
        self.depth -= 1;
    }

    fn visit_item_use(&mut self, item: &'ast ItemUse) {
        if self.platform_os().is_none() && self.is_include_use(item) {
            if !self.include_use_shape(item) {
                self.include_fault(item.span().start().line);
            }
            return;
        }
        if self.platform_os().is_none()
            && !matches!(item.vis, Visibility::Inherited)
            && first_segment(&item.tree).is_some_and(|first| self.platform_modules.contains(&first))
        {
            let line = item.span().start().line;
            self.fault(
                line,
                Rule::ReExport,
                "a `pub use` from a platform module".to_owned(),
            );
        }
        for attribute in &item.attrs {
            self.visit_attribute(attribute);
        }
        let mut paths = Vec::new();
        use_paths(&item.tree, &mut Vec::new(), &mut paths);
        for (segments, line) in paths {
            self.check_path(&segments, line);
        }
    }

    fn visit_item_extern_crate(&mut self, item: &'ast syn::ItemExternCrate) {
        visit::visit_item_extern_crate(self, item);
        self.check_path(&[item.ident.to_string()], item.ident.span().start().line);
    }

    fn visit_attribute(&mut self, attribute: &'ast Attribute) {
        if let Some(tokens) = condition(attribute) {
            let written = attribute.meta.to_token_stream_string();
            self.check_condition(&tokens, attribute.span().start().line, written);
        }
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        visit::visit_macro(self, mac);
        if mac.path.is_ident("cfg") {
            let line = mac.path.span().start().line;
            self.check_condition(&mac.tokens, line, format!("cfg!({})", mac.tokens));
        }
        let mut paths = Vec::new();
        token_paths(&mac.tokens, &mut paths);
        for (segments, line) in paths {
            self.check_path(&segments, line);
        }
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        let segments: Vec<String> = path
            .segments
            .iter()
            .map(|segment| segment.ident.to_string())
            .collect();
        self.check_path(&segments, path.span().start().line);
        visit::visit_path(self, path);
    }
}

/// Writes a meta as it reads in source.
trait Written {
    fn to_token_stream_string(&self) -> String;
}

impl Written for syn::Meta {
    fn to_token_stream_string(&self) -> String {
        format!("#[{}]", quote::ToTokens::to_token_stream(self))
    }
}

/// Every condition in a test file but the one file-level condition its
/// name asks for.
fn test_file(path: &str, name: &str, file: &syn::File) -> Vec<Fault> {
    if name.contains('/') {
        return Vec::new();
    }
    let stem = name.strip_suffix(".rs").unwrap_or(name);
    let asked = OPERATING_SYSTEMS
        .iter()
        .find(|(os, _)| stem.ends_with(&format!("_{os}")))
        .map(|(_, spelling)| *spelling);
    let mut conditions = Conditions::default();
    let mut allowed = false;
    let mut any_file_level = false;
    for attribute in &file.attrs {
        let Some(tokens) = condition(attribute) else {
            continue;
        };
        if !names(&tokens, &CONDITIONS) {
            continue;
        }
        any_file_level = true;
        if !allowed && asked.is_some_and(|spelling| is_cfg(attribute, spelling)) {
            allowed = true;
        } else {
            conditions.lines.push(attribute.span().start().line);
        }
    }
    for item in &file.items {
        conditions.visit_item(item);
    }
    if asked.is_some() && !any_file_level {
        conditions.lines.push(1);
    }
    conditions
        .lines
        .into_iter()
        .map(|line| Fault {
            path: path.to_owned(),
            line,
            rule: Rule::TestFile,
            detail: format!("`tests/{name}`"),
        })
        .collect()
}

/// The lines of each platform condition below file level.
#[derive(Default)]
struct Conditions {
    lines: Vec<usize>,
}

impl<'ast> Visit<'ast> for Conditions {
    fn visit_attribute(&mut self, attribute: &'ast Attribute) {
        if condition(attribute).is_some_and(|tokens| names(&tokens, &CONDITIONS)) {
            self.lines.push(attribute.span().start().line);
        }
    }

    fn visit_macro(&mut self, mac: &'ast Macro) {
        if mac.path.is_ident("cfg") && names(&mac.tokens, &CONDITIONS) {
            self.lines.push(mac.path.span().start().line);
        }
    }
}
