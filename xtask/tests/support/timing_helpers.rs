//! The helpers of test code that use real time: a function of test code,
//! outside give-up code, whose body uses real time itself or calls another
//! such helper. A call of one is real time at the call site, though the
//! clock is read elsewhere.
//!
//! Calls are matched by name, as a source scan can, and only where the
//! helper can be reached:
//!
//! - A free function answers `name(..)`, and `module::name(..)` where the
//!   module is its file's, an inline module around it, its crate, `self`,
//!   `super` or `crate`.
//! - An associated function or method answers `Type::name(..)`,
//!   `Self::name(..)` and `self.name(..)`. A method called on any other
//!   value is not matched: the scan cannot see its type.
//! - A helper of a test-support crate's `src` is reached from every file
//!   that names its crate. One in a top-level file of a `tests` folder is
//!   reached from that file and the folder named after it, one deeper in
//!   `tests` from all of that `tests` folder, one in a test module file of
//!   `src` from all of that `src`, and one in any other file of `src` only
//!   from its own file.
//! - A file that defines a function of the name calls its own.

use super::{Kind, RealTime, Source, test_items};
use crate::sources::tests_path;
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
};
use syn::visit::Visit;

/// One call in test code, as written.
#[derive(Clone, Debug)]
pub enum Call {
    /// `name(..)`, `module::name(..)` or `Type::name(..)`, by its last two
    /// parts.
    Path(Option<String>, String),
    /// `value.name(..)`, and whether the value is `self`.
    Method(String, bool),
}

impl Call {
    /// What the call names: its owner, if written, and its name.
    pub fn parts(&self) -> (Option<&str>, &str) {
        match self {
            Call::Path(owner, name) => (owner.as_deref(), name),
            Call::Method(name, _) => (None, name),
        }
    }
}

/// A function of test code that uses real time.
#[derive(Clone, Debug)]
pub struct Helper {
    /// Where code that can call it lives: its own file, or a file whose
    /// path starts with this.
    reach: String,
    /// The type it is implemented for, if it is.
    owner: Option<String>,
    /// The names a module path to it may end with, for a free function.
    modules: Vec<String>,
    /// Its crate's name in code, when only files that name it reach it.
    named_by: Option<String>,
    pub name: String,
    /// Where it is, as `<file>:<line>`.
    pub at: String,
    file: String,
}

impl Helper {
    /// Whether `call`, made in the file at `caller`, can be a call of this
    /// helper.
    fn answers(&self, caller: &str, call: &Call) -> bool {
        let reached = caller == self.file || caller.starts_with(&self.reach);
        reached && self.named(call)
    }

    /// The crate name a caller must write to reach this helper, if any.
    fn named_by(&self) -> Option<(&str, &str)> {
        let name = self.named_by.as_deref()?;
        Some((self.file.as_str(), name))
    }

    fn named(&self, call: &Call) -> bool {
        match call {
            Call::Method(name, on_self) => *on_self && self.owner.is_some() && self.name == *name,
            Call::Path(owner, name) => self.name == *name && self.owned_by(owner.as_deref()),
        }
    }

    /// Whether a path call written with `owner` before the name can be of
    /// this helper.
    fn owned_by(&self, owner: Option<&str>) -> bool {
        match (&self.owner, owner) {
            (None, None) => true,
            (None, Some(module)) => self.modules.iter().any(|known| known == module),
            (Some(mine), Some(owner)) => mine == owner || owner == "Self",
            (Some(_), None) => false,
        }
    }
}

/// Where code that can call a helper of `source` lives, besides its own
/// file; see the module comment.
fn reach(source: &Source) -> String {
    let parts: Vec<&str> = source.path.split('/').collect();
    let Some(at) = parts
        .iter()
        .position(|part| *part == "src" || *part == "tests")
    else {
        return source.path.to_owned();
    };
    let folder = format!("{}/", parts[..=at].join("/"));
    match (parts[at], &parts[at + 1..]) {
        ("src", _) if source.kind == Kind::Support => String::new(),
        ("src", _) if !tests_path(Path::new(source.path)) => source.path.to_owned(),
        ("tests", [file]) => format!("{folder}{}/", file.trim_end_matches(".rs")),
        _ => folder,
    }
}

/// A support crate's name as code writes it.
fn code_name(source: &Source) -> String {
    source.crate_name().replace('-', "_")
}

/// The names a module path to a free function of `source` may end with.
fn modules(source: &Source) -> Vec<String> {
    let mut parts = source.path.rsplit('/');
    let stem = parts.next().unwrap_or_default().trim_end_matches(".rs");
    let folder = parts.next().unwrap_or_default();
    let module = match stem {
        "mod" => folder,
        stem => stem,
    };
    let own = [module, &code_name(source)];
    let written = ["self", "super", "crate"].into_iter().chain(own);
    written.map(str::to_owned).collect()
}

/// Every helper of a tree that uses real time.
#[derive(Default)]
pub struct Helpers {
    /// The helpers found, by name.
    found: BTreeMap<String, Vec<Helper>>,
    /// The names of the functions of each file's test code.
    defined: BTreeMap<String, BTreeSet<String>>,
    /// The support crates each file names, as code writes them.
    named: BTreeMap<String, BTreeSet<String>>,
}

impl Helpers {
    /// The helpers in `parsed`: each function whose body uses real time,
    /// then each that calls one of those, until no more are found.
    pub fn of(parsed: &[(&Source, syn::File)]) -> Self {
        let mut pending: Vec<Definition> = parsed
            .iter()
            .filter(|(source, _)| !source.gives_up())
            .flat_map(|(source, file)| definitions(source, file))
            .collect();
        let mut helpers = Helpers {
            named: named(parsed),
            ..Helpers::default()
        };
        for definition in &pending {
            let names = helpers.defined.entry(definition.helper.file.clone());
            names.or_default().insert(definition.helper.name.clone());
        }
        loop {
            let (found, rest): (Vec<Definition>, Vec<Definition>) = pending
                .into_iter()
                .partition(|definition| definition.uses_real_time(&helpers));
            if found.is_empty() {
                return helpers;
            }
            for definition in found {
                let named = helpers.found.entry(definition.helper.name.clone());
                named.or_default().push(definition.helper);
            }
            pending = rest;
        }
    }

    /// The helper `call`, made in the file at `caller`, can be a call of.
    pub fn find(&self, caller: &str, call: &Call) -> Option<&Helper> {
        let name = call.parts().1;
        let own = self
            .defined
            .get(caller)
            .is_some_and(|names| names.contains(name));
        self.found.get(name)?.iter().find(|helper| {
            let shadowed = own && helper.file != caller;
            !shadowed && self.reaches(caller, helper) && helper.answers(caller, call)
        })
    }

    /// Whether the file at `caller` names the crate `helper` needs named.
    fn reaches(&self, caller: &str, helper: &Helper) -> bool {
        helper.named_by().is_none_or(|(file, name)| {
            let named = self.named.get(caller);
            file == caller || named.is_some_and(|named| named.contains(name))
        })
    }
}

/// The support crates each file of `parsed` names.
fn named(parsed: &[(&Source, syn::File)]) -> BTreeMap<String, BTreeSet<String>> {
    let support: BTreeSet<String> = parsed
        .iter()
        .filter(|(source, _)| source.kind == Kind::Support)
        .map(|(source, _)| code_name(source))
        .collect();
    let each = parsed.iter().map(|(source, _)| {
        let written = support
            .iter()
            .filter(|name| source.text.contains(name.as_str()));
        (source.path.to_owned(), written.cloned().collect())
    });
    each.collect()
}

/// A function of test code: whether its body uses real time itself, and
/// what it calls.
struct Definition {
    helper: Helper,
    direct: bool,
    calls: Vec<Call>,
}

impl Definition {
    /// Whether the body uses real time, or calls one of `helpers`.
    fn uses_real_time(&self, helpers: &Helpers) -> bool {
        let file = &self.helper.file;
        self.direct
            || self
                .calls
                .iter()
                .any(|call| helpers.find(file, call).is_some())
    }
}

/// Every function of the test code of `source`.
fn definitions(source: &Source, file: &syn::File) -> Vec<Definition> {
    let mut walker = Definitions {
        source,
        reach: reach(source),
        modules: modules(source),
        owner: None,
        found: Vec::new(),
    };
    for item in test_items(source, &file.items) {
        walker.visit_item(item);
    }
    walker.found
}

struct Definitions<'a> {
    source: &'a Source<'a>,
    reach: String,
    /// The module names of this point, innermost last.
    modules: Vec<String>,
    /// The type of the `impl` this point is in.
    owner: Option<String>,
    found: Vec<Definition>,
}

impl Definitions<'_> {
    fn define(&mut self, name: &syn::Ident, body: &syn::Block) {
        let line = name.span().start().line;
        let helper = Helper {
            reach: self.reach.clone(),
            owner: self.owner.clone(),
            modules: self.modules.clone(),
            named_by: (self.source.kind == Kind::Support).then(|| code_name(self.source)),
            name: name.to_string(),
            at: format!("{}:{line}", self.source.path),
            file: self.source.path.to_owned(),
        };
        let (mut found, none) = (Vec::new(), Helpers::default());
        let mut walker = RealTime::new(self.source, &none, &mut found);
        walker.visit_block(body);
        let calls = std::mem::take(&mut walker.calls);
        self.found.push(Definition {
            helper,
            direct: !found.is_empty(),
            calls,
        });
    }
}

/// The name of the type an `impl` is for.
fn owner(item: &syn::ItemImpl) -> Option<String> {
    match &*item.self_ty {
        syn::Type::Path(path) => path.path.segments.last().map(|last| last.ident.to_string()),
        _ => None,
    }
}

impl<'a> Visit<'a> for Definitions<'_> {
    fn visit_item_mod(&mut self, item: &'a syn::ItemMod) {
        self.modules.push(item.ident.to_string());
        syn::visit::visit_item_mod(self, item);
        self.modules.pop();
    }

    fn visit_item_fn(&mut self, item: &'a syn::ItemFn) {
        let outer = self.owner.take();
        self.define(&item.sig.ident, &item.block);
        syn::visit::visit_item_fn(self, item);
        self.owner = outer;
    }

    fn visit_item_impl(&mut self, item: &'a syn::ItemImpl) {
        let outer = std::mem::replace(&mut self.owner, owner(item));
        syn::visit::visit_item_impl(self, item);
        self.owner = outer;
    }

    fn visit_impl_item_fn(&mut self, item: &'a syn::ImplItemFn) {
        self.define(&item.sig.ident, &item.block);
        syn::visit::visit_impl_item_fn(self, item);
    }
}
