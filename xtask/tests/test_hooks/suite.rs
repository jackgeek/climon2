//! The end-to-end tests as the hook guard reads them: each function,
//! constant and static, what its body names and calls, and what each
//! file's names mean, and from them the tests that set a test hook with
//! no archive path.

use crate::sources::{module_base, module_file, path_attribute, strings};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

/// What one call passes for a parameter.
#[derive(Clone, Copy, PartialEq)]
enum Argument {
    /// `None`: an optional hook it guards is not set.
    Nothing,
    /// The caller's own parameter at this index, passed on.
    Parameter(usize),
    /// Anything else, or a call whose arguments could not be read.
    Other,
}

/// One call a body makes: the path called, and what it passes, or `None`
/// for a call seen only as tokens. A method's path is its name alone.
struct Call {
    name: String,
    /// The path's segments before the name: `["support", "remote"]` for
    /// `support::remote::kept(..)`.
    qualifier: Vec<String>,
    arguments: Option<Vec<Argument>>,
}

/// One function, constant or static of the end-to-end tests: where it is,
/// and what its body names and calls.
struct Function {
    /// Its file, relative to crates/climon2-e2e/tests.
    file: PathBuf,
    name: String,
    test: bool,
    /// Its parameters' names, a method's receiver left out.
    parameters: Vec<String>,
    /// The text of each string literal, and the parameter whose
    /// `if let Some(..) = parameter` guards it, if one does.
    strings: Vec<(String, Option<usize>)>,
    calls: Vec<Call>,
    /// The bare names its body reads as values: the constants and statics
    /// it may use.
    values: BTreeSet<String>,
    /// Whether it asks if the binaries under test are a release archive's:
    /// it calls `archive()` or reads `CLIMON2_E2E_ARCHIVE` itself, as
    /// tests/support/library.rs's `archive` does.
    asks_archive: bool,
}

/// Reads one body into a [`Function`].
struct Body<'a> {
    function: &'a mut Function,
    /// The parameter whose `if let Some(..)` the visit is inside.
    guard: Option<usize>,
}

impl Body<'_> {
    fn argument(&self, expression: &syn::Expr) -> Argument {
        let syn::Expr::Path(path) = expression else {
            return Argument::Other;
        };
        if path.path.is_ident("None") {
            return Argument::Nothing;
        }
        let parameters = &self.function.parameters;
        let named = |name: &String| path.path.is_ident(name);
        match parameters.iter().position(named) {
            Some(index) => Argument::Parameter(index),
            None => Argument::Other,
        }
    }

    fn call(&mut self, path: &[&syn::Ident], arguments: Option<Vec<Argument>>) {
        let (name, qualifier) = path.split_last().expect("a call names something");
        let name = name.to_string();
        self.function.asks_archive |=
            name == "archive" && arguments.as_ref().is_some_and(Vec::is_empty);
        self.function.calls.push(Call {
            name,
            qualifier: qualifier.iter().map(ToString::to_string).collect(),
            arguments,
        });
    }

    /// A macro body seen only as tokens: its strings, and each `name(..)`
    /// as a call whose arguments are unknown.
    fn tokens(&mut self, tokens: proc_macro2::TokenStream) {
        let tokens: Vec<_> = tokens.into_iter().collect();
        for (at, token) in tokens.iter().enumerate() {
            match token {
                proc_macro2::TokenTree::Ident(name) => {
                    if matches!(tokens.get(at + 1), Some(proc_macro2::TokenTree::Group(group))
                        if group.delimiter() == proc_macro2::Delimiter::Parenthesis)
                    {
                        self.call(&[name], None);
                    }
                }
                proc_macro2::TokenTree::Group(group) => self.tokens(group.stream()),
                proc_macro2::TokenTree::Literal(_) => {
                    let mut found = Vec::new();
                    strings(std::iter::once(token.clone()).collect(), &mut found);
                    self.text(found);
                }
                proc_macro2::TokenTree::Punct(_) => {}
            }
        }
    }

    fn text(&mut self, found: Vec<String>) {
        for text in found {
            self.function.asks_archive |= holds_name(&text, "CLIMON2_E2E_ARCHIVE");
            self.function.strings.push((text, self.guard));
        }
    }
}

impl<'ast> syn::visit::Visit<'ast> for Body<'_> {
    fn visit_attribute(&mut self, _: &'ast syn::Attribute) {}

    fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
        self.text(vec![literal.value()]);
    }

    fn visit_expr_if(&mut self, branch: &'ast syn::ExprIf) {
        self.visit_expr(&branch.cond);
        let guard = match &*branch.cond {
            syn::Expr::Let(binding) => match (&*binding.pat, self.argument(&binding.expr)) {
                (syn::Pat::TupleStruct(some), Argument::Parameter(index))
                    if some.path.is_ident("Some") =>
                {
                    Some(index)
                }
                _ => self.guard,
            },
            _ => self.guard,
        };
        let outer = std::mem::replace(&mut self.guard, guard);
        self.visit_block(&branch.then_branch);
        self.guard = outer;
        if let Some((_, otherwise)) = &branch.else_branch {
            self.visit_expr(otherwise);
        }
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        let arguments = call
            .args
            .iter()
            .map(|argument| self.argument(argument))
            .collect();
        match &*call.func {
            syn::Expr::Path(path) => {
                let segments: Vec<_> = path.path.segments.iter().map(|part| &part.ident).collect();
                self.call(&segments, Some(arguments));
            }
            other => self.visit_expr(other),
        }
        for argument in &call.args {
            self.visit_expr(argument);
        }
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let arguments = call
            .args
            .iter()
            .map(|argument| self.argument(argument))
            .collect();
        self.call(&[&call.method], Some(arguments));
        self.visit_expr(&call.receiver);
        for argument in &call.args {
            self.visit_expr(argument);
        }
    }

    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        if let Some(last) = path.path.segments.last() {
            self.function.values.insert(last.ident.to_string());
        }
    }

    fn visit_macro(&mut self, called: &'ast syn::Macro) {
        let parser = syn::punctuated::Punctuated::<syn::Expr, syn::Token![,]>::parse_terminated;
        match called.parse_body_with(parser) {
            Ok(expressions) => {
                for expression in &expressions {
                    self.visit_expr(expression);
                }
            }
            Err(_) => self.tokens(called.tokens.clone()),
        }
    }
}

impl Function {
    fn new(
        file: &Path,
        name: &syn::Ident,
        test: bool,
        inputs: &[&syn::FnArg],
        read: impl FnOnce(&mut Body),
    ) -> Self {
        let parameters = inputs
            .iter()
            .filter_map(|input| match input {
                syn::FnArg::Typed(typed) => Some(match &*typed.pat {
                    syn::Pat::Ident(named) => named.ident.to_string(),
                    _ => String::new(),
                }),
                syn::FnArg::Receiver(_) => None,
            })
            .collect();
        let mut function = Self {
            file: file.to_path_buf(),
            name: name.to_string(),
            test,
            parameters,
            strings: Vec::new(),
            calls: Vec::new(),
            values: BTreeSet::new(),
            asks_archive: false,
        };
        read(&mut Body {
            function: &mut function,
            guard: None,
        });
        function
    }
}

/// Whether `text` holds `name` as a whole word, as a shell line
/// `NAME=value c2 monitor` or a literal `"NAME"` does.
fn holds_name(text: &str, name: &str) -> bool {
    let word = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    text.match_indices(name).any(|(at, _)| {
        let before = text.as_bytes()[..at].last().copied();
        let after = text.as_bytes().get(at + name.len()).copied();
        !before.is_some_and(word) && !after.is_some_and(word)
    })
}

/// Each function, constant and static in `items` of `file`, its methods
/// included.
fn functions(file: &Path, items: &[syn::Item], found: &mut Vec<Function>) {
    use syn::visit::Visit;
    for item in items {
        match item {
            syn::Item::Fn(function) => {
                let test = function
                    .attrs
                    .iter()
                    .any(|attribute| attribute.path().is_ident("test"));
                let inputs: Vec<_> = function.sig.inputs.iter().collect();
                found.push(Function::new(
                    file,
                    &function.sig.ident,
                    test,
                    &inputs,
                    |body| {
                        body.visit_block(&function.block);
                    },
                ));
            }
            syn::Item::Const(constant) => {
                found.push(Function::new(file, &constant.ident, false, &[], |body| {
                    body.visit_expr(&constant.expr);
                }));
            }
            syn::Item::Static(fixed) => {
                found.push(Function::new(file, &fixed.ident, false, &[], |body| {
                    body.visit_expr(&fixed.expr);
                }));
            }
            syn::Item::Impl(block) => {
                for member in &block.items {
                    if let syn::ImplItem::Fn(method) = member {
                        let inputs: Vec<_> = method.sig.inputs.iter().collect();
                        found.push(Function::new(
                            file,
                            &method.sig.ident,
                            false,
                            &inputs,
                            |body| {
                                body.visit_block(&method.block);
                            },
                        ));
                    } else if let syn::ImplItem::Const(constant) = member {
                        found.push(Function::new(file, &constant.ident, false, &[], |body| {
                            body.visit_expr(&constant.expr);
                        }));
                    }
                }
            }
            syn::Item::Mod(module) => {
                if let Some((_, inner)) = &module.content {
                    functions(file, inner, found);
                }
            }
            _ => {}
        }
    }
}

/// What one file's `use` items and `mod` declarations make a name mean:
/// the file a module alias is, the file and name an imported item is, and
/// the files whose every name a glob import brings in.
#[derive(Default)]
struct Imports {
    /// The file that declares this one as a module, for a module folder's
    /// file; support/'s files have none.
    parent: Option<PathBuf>,
    modules: std::collections::BTreeMap<String, PathBuf>,
    items: std::collections::BTreeMap<String, (PathBuf, String)>,
    globs: Vec<PathBuf>,
}

impl Imports {
    /// The support file the module path `segments` names, if it names one.
    fn module(&self, segments: &[String]) -> Option<PathBuf> {
        let (first, rest) = segments.split_first()?;
        let root = match first.as_str() {
            "crate" => return self.module(rest),
            // A module folder's file sits under a crate root, so past its
            // parent a path reads as from the root.
            "super" if self.parent.is_some() => {
                return match rest {
                    [] => self.parent.clone(),
                    rest => self.module(rest),
                };
            }
            "support" | "super" => PathBuf::from("support/mod.rs"),
            alias => self.modules.get(alias)?.clone(),
        };
        Some(match rest.first() {
            Some(child) => PathBuf::from(format!("support/{child}.rs")),
            None => root,
        })
    }

    fn read(&mut self, tree: &syn::UseTree, prefix: &mut Vec<String>) {
        let leaf = |imports: &mut Self, name: &syn::Ident, alias: &syn::Ident| {
            let alias = alias.to_string();
            let mut full = prefix.clone();
            if name != "self" {
                full.push(name.to_string());
            }
            if let Some(module) = imports.module(&full) {
                imports.modules.insert(alias.clone(), module);
            }
            if let Some(file) = imports.module(prefix).filter(|_| name != "self") {
                imports.items.insert(alias, (file, name.to_string()));
            }
        };
        match tree {
            syn::UseTree::Path(path) => {
                prefix.push(path.ident.to_string());
                self.read(&path.tree, prefix);
                prefix.pop();
            }
            syn::UseTree::Name(named) => {
                let alias = match (named.ident == "self", prefix.last()) {
                    (true, Some(module)) => syn::Ident::new(module, named.ident.span()),
                    _ => named.ident.clone(),
                };
                leaf(self, &named.ident, &alias);
            }
            syn::UseTree::Rename(renamed) => leaf(self, &renamed.ident, &renamed.rename),
            syn::UseTree::Group(group) => {
                for tree in &group.items {
                    self.read(tree, prefix);
                }
            }
            syn::UseTree::Glob(_) => self.globs.extend(self.module(prefix)),
        }
    }
}

/// The end-to-end tests' functions, constants and statics, and what each
/// file's names mean.
#[derive(Default)]
pub struct Suite {
    functions: Vec<Function>,
    imports: std::collections::BTreeMap<PathBuf, Imports>,
    /// The file that declares each module folder's file.
    parents: std::collections::BTreeMap<PathBuf, PathBuf>,
}

impl Suite {
    /// Adds `source`, the file at `file` relative to the tests folder. A
    /// module folder's file is read after the file that declares it.
    pub fn read(&mut self, file: &Path, source: &str) {
        let parsed = syn::parse_file(source).expect("e2e source is Rust");
        let mut imports = Imports {
            parent: self.parents.get(file).cloned(),
            ..Imports::default()
        };
        for item in &parsed.items {
            match item {
                syn::Item::Use(used) => imports.read(&used.tree, &mut Vec::new()),
                syn::Item::Mod(module)
                    if module.content.is_none() && file.starts_with("support") =>
                {
                    let child = format!("support/{}.rs", module.ident);
                    imports
                        .modules
                        .insert(module.ident.to_string(), PathBuf::from(child));
                }
                syn::Item::Mod(module) if module.content.is_none() && module.ident != "support" => {
                    self.parents
                        .insert(module_folder_file(file, module), file.to_path_buf());
                }
                _ => {}
            }
        }
        self.imports.insert(file.to_path_buf(), imports);
        functions(file, &parsed.items, &mut self.functions);
    }

    /// The functions a call or a value `name` in `caller` may mean: those a
    /// module path or an import names, when one does; otherwise those of
    /// that name in the caller's own file, or, when it has none, in
    /// support/.
    fn named(&self, caller: &Function, name: &str, qualifier: &[String]) -> Vec<usize> {
        let found = self.named_in(&caller.file, name, qualifier, &mut BTreeSet::new());
        if !found.is_empty() {
            return found;
        }
        (0..self.functions.len())
            .filter(|index| {
                let function = &self.functions[*index];
                function.name == name && function.file.starts_with("support")
            })
            .collect()
    }

    /// The functions `name` means in `file` by its imports, its own items
    /// and then its glob imports' files, none of the files `seen` holds
    /// read twice.
    fn named_in(
        &self,
        file: &Path,
        name: &str,
        qualifier: &[String],
        seen: &mut BTreeSet<PathBuf>,
    ) -> Vec<usize> {
        let of = |file: &Path, name: &str| -> Vec<usize> {
            (0..self.functions.len())
                .filter(|index| {
                    let function = &self.functions[*index];
                    function.name == name && function.file == file
                })
                .collect()
        };
        let Some(imports) = self.imports.get(file).filter(|_| seen.insert(file.into())) else {
            return Vec::new();
        };
        let named = match qualifier {
            [] => imports
                .items
                .get(name)
                .map(|(file, original)| of(file, original)),
            qualifier => imports.module(qualifier).map(|file| of(&file, name)),
        };
        if let Some(named) = named.filter(|named| !named.is_empty()) {
            return named;
        }
        let own = of(file, name);
        if !own.is_empty() || !qualifier.is_empty() {
            return own;
        }
        for glob in &imports.globs {
            let found = self.named_in(glob, name, &[], seen);
            if !found.is_empty() {
                return found;
            }
        }
        Vec::new()
    }
}

/// The file an out-of-line `mod` in `file`, a file of the end-to-end
/// tests, loads: its `#[path]` from the file's folder, or the file the
/// module system finds without one. Each top-level file is a crate root.
fn module_folder_file(file: &Path, module: &syn::ItemMod) -> PathBuf {
    let folder = file.parent().expect("a source file has a folder");
    let root = folder.as_os_str().is_empty();
    let base = if root {
        folder.to_path_buf()
    } else {
        module_base(file, false)
    };
    let name = module.ident.to_string();
    let path = path_attribute(&module.attrs);
    module_file((folder, &base), &name, path.as_deref())
}

/// The hooks one function sets, each with the route that sets it: set
/// whatever its callers pass, or only when a caller passes something
/// other than `None` for the parameter at an index.
#[derive(Clone, Default, PartialEq)]
struct Sets {
    always: std::collections::BTreeMap<String, Vec<String>>,
    given: std::collections::BTreeMap<(usize, String), Vec<String>>,
}

/// The end-to-end tests that set a test hook with no archive path, each
/// as `file: test sets HOOK (via helper, ...)`.
///
/// A function sets a hook when one of its string literals names it, as a
/// variable name or a shell line's `NAME=value`, or when it calls or reads
/// a function, constant or static that sets one. A literal inside `if let
/// Some(..) = parameter` is set only by a caller that passes that
/// parameter something other than `None`. A name means what
/// [`Suite::named`] finds. A function that asks whether it runs against a
/// release archive takes that path itself, so it sets nothing for its
/// callers.
pub fn unhandled_hooks(suite: &Suite, hooks: &BTreeSet<String>) -> Vec<String> {
    let functions = &suite.functions;
    let mut sets = vec![Sets::default(); functions.len()];
    loop {
        let mut next = sets.clone();
        for (index, function) in functions.iter().enumerate() {
            if function.asks_archive {
                continue;
            }
            let found = &mut next[index];
            for (text, guard) in &function.strings {
                for hook in hooks.iter().filter(|hook| holds_name(text, hook)) {
                    match guard {
                        None => found.always.entry(hook.clone()).or_default(),
                        Some(at) => found.given.entry((*at, hook.clone())).or_default(),
                    };
                }
            }
            let mut reach = |hook: &String, route: &Vec<String>, via: &str, at: Option<usize>| {
                let mut route = route.clone();
                route.insert(0, via.to_owned());
                match at {
                    None => found.always.entry(hook.clone()).or_insert(route),
                    Some(at) => found.given.entry((at, hook.clone())).or_insert(route),
                };
            };
            for call in &function.calls {
                for callee in suite.named(function, &call.name, &call.qualifier) {
                    for (hook, route) in &sets[callee].always {
                        reach(hook, route, &call.name, None);
                    }
                    for ((at, hook), route) in &sets[callee].given {
                        let passed = call.arguments.as_ref().map(|passed| passed.get(*at));
                        match passed {
                            Some(Some(Argument::Nothing)) => {}
                            Some(Some(Argument::Parameter(own))) => {
                                reach(hook, route, &call.name, Some(*own));
                            }
                            _ => reach(hook, route, &call.name, None),
                        }
                    }
                }
            }
            for value in &function.values {
                for callee in suite.named(function, value, &[]) {
                    let constant = functions[callee].parameters.is_empty()
                        && functions[callee].calls.is_empty();
                    if constant {
                        for (hook, route) in &sets[callee].always {
                            reach(hook, route, value, None);
                        }
                    }
                }
            }
        }
        if next == sets {
            break;
        }
        sets = next;
    }
    let mut broken = Vec::new();
    for (function, sets) in functions.iter().zip(&sets) {
        if !function.test {
            continue;
        }
        let file = function.file.to_string_lossy().replace('\\', "/");
        for (hook, route) in &sets.always {
            let via = if route.is_empty() {
                String::new()
            } else {
                format!(" (via {})", route.join(", "))
            };
            broken.push(format!("{file}: {} sets {hook}{via}", function.name));
        }
    }
    broken
}

/// Every function, constant and static of the end-to-end tests in the
/// folder `tests`.
pub fn end_to_end_suite(tests: &Path) -> Suite {
    let mut files = Vec::new();
    let mut folders = vec![tests.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(folder).expect("read e2e tests") {
            let path = entry.expect("e2e entry").path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "rs") {
                files.push(path.strip_prefix(tests).unwrap().to_path_buf());
            }
        }
    }
    // A module's file is read after the file that declares it.
    files.sort_by_key(|file| (file.components().count(), file.clone()));
    let mut suite = Suite::default();
    for file in files {
        let source = std::fs::read_to_string(tests.join(&file)).expect("read e2e source");
        suite.read(&file, &source);
    }
    suite
}
