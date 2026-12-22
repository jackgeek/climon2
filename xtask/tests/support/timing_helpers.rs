//! The helpers of test code that use real time: a function of test code,
//! outside give-up code, whose body uses real time itself or calls another
//! such helper. A call of one is real time at the call site, though the
//! clock is read elsewhere.
//!
//! Calls are resolved by path, as a source scan can, and only where the
//! helper can be reached:
//!
//! - A free function answers `name(..)`, and `module::name(..)` where the
//!   module is its file's, an inline module around it, its crate, `self`,
//!   `super` or `crate`. A bare `name(..)` that a `use` brings in is
//!   written with the module the `use` names, so `use support::remote::
//!   finish` makes `finish(..)` the `remote` module's.
//! - An associated function or method answers `Type::name(..)`,
//!   `Self::name(..)`, `self.name(..)`, and `value.name(..)` where `value`
//!   is a parameter or local whose type the source names: `relay:
//!   &mut RelayHome`, `let relay: RelayHome`, `let relay =
//!   RelayHome::start()` or a `RelayHome { .. }` literal, unwrapped or
//!   not. A method called on any other value is not matched: the scan
//!   cannot see its type.
//! - A helper of a test-support crate's `src` is reached from every file
//!   that names its crate, by a path or a `use` (a bare name only through
//!   a `use` of it or of its module's `*`), when it is public, and only
//!   from its own crate when it is not. One in a top-level file of a
//!   `tests` folder is reached from that file and the folder named after
//!   it, one deeper in `tests` (a `tests/support` module, whatever its
//!   crate) from all of that `tests` folder, one in a test module file of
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
    /// `value.name(..)`, and what the value is.
    Method(String, Receiver),
}

/// The value a method is called on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Receiver {
    /// `self`.
    Itself,
    /// A local or parameter whose type the scan saw: the type's last name.
    Typed(String),
    /// Anything else.
    Unknown,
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
    /// Its crate's name in code, when only files that name it reach it:
    /// a function of a test-support crate's `src`.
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
            Call::Method(name, receiver) => {
                let typed = match receiver {
                    Receiver::Itself => self.owner.is_some(),
                    Receiver::Typed(on) => self.owner.as_deref() == Some(on.as_str()),
                    Receiver::Unknown => false,
                };
                typed && self.name == *name
            }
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

/// The modules a path may start with to name its own crate or module.
const RELATIVE: [&str; 3] = ["self", "super", "crate"];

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
    let written = RELATIVE.into_iter().chain(own);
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
    /// What each file's `use` declarations bring in.
    imports: BTreeMap<String, Imports>,
    /// The type each free function of test code returns, by name, where
    /// every function of the name returns the same one.
    returns: BTreeMap<String, Option<String>>,
}

/// What one file's `use` declarations bring in.
#[derive(Default)]
struct Imports {
    /// Each name brought in, as `(module, name)`: the module it is
    /// written in and its own name, which an `as` may change.
    named: BTreeMap<String, (String, String)>,
    /// The modules whose every name is brought in with `*`.
    globs: BTreeSet<String>,
}

impl Imports {
    /// The `use` declarations of `file`, wherever they are.
    fn of(file: &syn::File) -> Self {
        let mut imports = Imports::default();
        imports.visit_file(file);
        imports
    }

    /// Adds what `tree`, under the modules `prefix`, brings in.
    fn add(&mut self, tree: &syn::UseTree, prefix: &mut Vec<String>) {
        let module = prefix.last().cloned();
        match tree {
            syn::UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.add(&path.tree, prefix);
                prefix.pop();
            }
            syn::UseTree::Name(name) => self.brought(module, name.ident.to_string(), &name.ident),
            syn::UseTree::Rename(rename) => {
                self.brought(module, rename.rename.to_string(), &rename.ident);
            }
            syn::UseTree::Glob(_) => self.globs.extend(module),
            syn::UseTree::Group(group) => {
                for tree in &group.items {
                    self.add(tree, prefix);
                }
            }
        }
    }

    fn brought(&mut self, module: Option<String>, alias: String, name: &syn::Ident) {
        if let Some(module) = module {
            self.named.insert(alias, (module, name.to_string()));
        }
    }

    /// `call` as the file's imports resolve it: a bare name brought in by
    /// a `use` is written with the module it was brought from.
    fn resolve(&self, call: &Call) -> Call {
        match call {
            Call::Path(None, name) => match self.named.get(name) {
                Some((module, name)) => Call::Path(Some(module.clone()), name.clone()),
                None => call.clone(),
            },
            _ => call.clone(),
        }
    }
}

impl<'a> Visit<'a> for Imports {
    fn visit_item_use(&mut self, item: &'a syn::ItemUse) {
        self.add(&item.tree, &mut Vec::new());
    }
}

impl Helpers {
    /// The helpers in `parsed`: each function whose body uses real time,
    /// then each that calls one of those, until no more are found.
    pub fn of(parsed: &[(&Source, syn::File)]) -> Self {
        let imports = parsed
            .iter()
            .map(|(source, file)| (source.path.to_owned(), Imports::of(file)));
        let mut helpers = Helpers {
            named: named(parsed),
            imports: imports.collect(),
            returns: returns(parsed),
            ..Helpers::default()
        };
        let mut pending: Vec<Definition> = parsed
            .iter()
            .filter(|(source, _)| !source.gives_up() && !source.models_host())
            .flat_map(|(source, file)| definitions(source, file, &helpers))
            .collect();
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

    /// The type a call of the free function `name` returns, if known.
    pub fn returned(&self, name: &str) -> Option<String> {
        self.returns.get(name).cloned().flatten()
    }

    /// The helper `call`, made in the file at `caller`, can be a call of.
    pub fn find(&self, caller: &str, call: &Call) -> Option<&Helper> {
        let imports = self.imports.get(caller);
        let call = &imports.map_or_else(|| call.clone(), |imports| imports.resolve(call));
        let name = call.parts().1;
        let own = self
            .defined
            .get(caller)
            .is_some_and(|names| names.contains(name));
        self.found.get(name)?.iter().find(|helper| {
            let shadowed = own && helper.file != caller;
            !shadowed && self.reaches(caller, helper, call) && helper.answers(caller, call)
        })
    }

    /// Whether the file at `caller` names the crate `helper` needs named,
    /// and brings in a bare `call` of it with a `use`.
    fn reaches(&self, caller: &str, helper: &Helper, call: &Call) -> bool {
        helper.named_by().is_none_or(|(file, name)| {
            let named = self.named.get(caller);
            let bare = matches!(call, Call::Path(None, _));
            file == caller
                || named.is_some_and(|named| named.contains(name))
                    && (!bare || self.globbed(caller, helper))
        })
    }

    /// Whether the file at `caller` brings in every name of a module of
    /// `helper` with `*`.
    fn globbed(&self, caller: &str, helper: &Helper) -> bool {
        let globs = self.imports.get(caller).map(|imports| &imports.globs);
        let own = helper
            .modules
            .iter()
            .filter(|module| !RELATIVE.contains(&module.as_str()));
        own.into_iter()
            .any(|module| globs.is_some_and(|globs| globs.contains(module)))
    }
}

/// The type each free function of the test code of `parsed` returns, by
/// name: `None` where two functions of the name differ.
fn returns(parsed: &[(&Source, syn::File)]) -> BTreeMap<String, Option<String>> {
    let mut walker = Returns::default();
    for (source, file) in parsed {
        for item in test_items(source, &file.items) {
            walker.visit_item(item);
        }
    }
    walker.0
}

#[derive(Default)]
struct Returns(BTreeMap<String, Option<String>>);

impl<'a> Visit<'a> for Returns {
    fn visit_item_fn(&mut self, item: &'a syn::ItemFn) {
        let returned = match &item.sig.output {
            syn::ReturnType::Type(_, ty) => value_type(ty),
            syn::ReturnType::Default => None,
        };
        let name = item.sig.ident.to_string();
        let known = self.0.entry(name).or_insert_with(|| returned.clone());
        if *known != returned {
            *known = None;
        }
        syn::visit::visit_item_fn(self, item);
    }
}

/// The last name of the type `ty` is, refers to, or holds as the value of
/// an `Option`, `Result` or `Box`.
pub fn value_type(ty: &syn::Type) -> Option<String> {
    match ty {
        syn::Type::Reference(reference) => value_type(&reference.elem),
        syn::Type::Paren(inner) => value_type(&inner.elem),
        syn::Type::Path(path) => {
            let last = path.path.segments.last()?;
            let held = match &last.arguments {
                syn::PathArguments::AngleBracketed(held) => held.args.first(),
                _ => None,
            };
            match (last.ident.to_string(), held) {
                (wrapper, Some(syn::GenericArgument::Type(inner)))
                    if WRAPPERS.contains(&wrapper.as_str()) =>
                {
                    value_type(inner)
                }
                (name, _) => Some(name),
            }
        }
        _ => None,
    }
}

/// The types whose value a scan sees through: what `?`, `.unwrap()` or a
/// deref gives.
const WRAPPERS: [&str; 3] = ["Option", "Result", "Box"];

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
fn definitions(source: &Source, file: &syn::File, typing: &Helpers) -> Vec<Definition> {
    let mut walker = Definitions {
        source,
        typing,
        reach: reach(source),
        modules: modules(source),
        owner: None,
        of_trait: false,
        found: Vec::new(),
    };
    for item in test_items(source, &file.items) {
        walker.visit_item(item);
    }
    walker.found
}

struct Definitions<'a> {
    source: &'a Source<'a>,
    /// What types the functions of the tree return; it knows no helper
    /// yet.
    typing: &'a Helpers,
    reach: String,
    /// The module names of this point, innermost last.
    modules: Vec<String>,
    /// The type of the `impl` this point is in.
    owner: Option<String>,
    /// Whether that `impl` is of a trait, whose methods are all public.
    of_trait: bool,
    found: Vec<Definition>,
}

impl Definitions<'_> {
    /// Defines the function `sig` with `body`, `public` or not.
    fn define(&mut self, sig: &syn::Signature, body: &syn::Block, public: bool) {
        let name = &sig.ident;
        let line = name.span().start().line;
        let source = self.source;
        let shared = source.kind == Kind::Support && !tests_path(Path::new(source.path));
        // A private function of a test-support crate's `src` is reached
        // only from its own crate.
        let reach = match shared && !public {
            true => format!("crates/{}/", source.crate_name()),
            false => self.reach.clone(),
        };
        let helper = Helper {
            reach,
            owner: self.owner.clone(),
            modules: self.modules.clone(),
            named_by: shared.then(|| code_name(source)),
            name: name.to_string(),
            at: format!("{}:{line}", self.source.path),
            file: self.source.path.to_owned(),
        };
        let mut found = Vec::new();
        let mut walker = RealTime::new(self.source, self.typing, &mut found);
        walker.bind_inputs(sig);
        walker.visit_block(body);
        let calls = std::mem::take(&mut walker.calls);
        self.found.push(Definition {
            helper,
            direct: !found.is_empty(),
            calls,
        });
    }
}

/// Whether `vis` lets code outside its module see an item.
fn public(vis: &syn::Visibility) -> bool {
    !matches!(vis, syn::Visibility::Inherited)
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
        self.define(&item.sig, &item.block, public(&item.vis));
        syn::visit::visit_item_fn(self, item);
        self.owner = outer;
    }

    fn visit_item_impl(&mut self, item: &'a syn::ItemImpl) {
        let outer = std::mem::replace(&mut self.owner, owner(item));
        let outer_trait = std::mem::replace(&mut self.of_trait, item.trait_.is_some());
        syn::visit::visit_item_impl(self, item);
        (self.owner, self.of_trait) = (outer, outer_trait);
    }

    fn visit_impl_item_fn(&mut self, item: &'a syn::ImplItemFn) {
        let public = self.of_trait || public(&item.vis);
        self.define(&item.sig, &item.block, public);
        syn::visit::visit_impl_item_fn(self, item);
    }
}
