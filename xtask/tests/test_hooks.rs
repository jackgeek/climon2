//! The end-to-end tests run twice: on the test build, whose binaries have
//! the `test-hooks` feature, and against a release archive
//! (`CLIMON2_E2E_ARCHIVE`), whose binaries have none and so ignore every
//! hook variable. A test that sets a hook and has no archive path passes
//! on the test build and fails only in CI's Final archive job, as #504's
//! LOSS-07 and #506's PAIR-08 and AUTH-03 did (5ce07dcc, ef4a51d5). This
//! finds every such test.

#[path = "support/sources.rs"]
mod sources;

use sources::{
    module_base, module_files, path_attribute, repository, requires_test, strings, test_only,
};
use std::{
    collections::BTreeSet,
    path::{Path, PathBuf},
};

/// Whether a `cfg` predicate holds in a build with the `test-hooks`
/// feature that would not hold without it.
fn enables_hooks(predicate: &syn::Meta) -> bool {
    match predicate {
        syn::Meta::NameValue(pair) => {
            pair.path.is_ident("feature")
                && matches!(&pair.value, syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(feature),
                    ..
                }) if feature.value() == "test-hooks")
        }
        syn::Meta::List(list) if list.path.is_ident("all") || list.path.is_ident("any") => list
            .parse_args_with(
                syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated,
            )
            .is_ok_and(|parts| parts.iter().any(enables_hooks)),
        _ => false,
    }
}

/// Whether `attrs` compile their item only with `test-hooks`.
fn hooks_only(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|attribute| {
        attribute.path().is_ident("cfg")
            && attribute
                .parse_args::<syn::Meta>()
                .is_ok_and(|predicate| enables_hooks(&predicate))
    })
}

/// Whether `text` is a whole climon2 environment variable name.
fn variable_name(text: &str) -> bool {
    text.strip_prefix("CLIMON2_").is_some_and(|rest| {
        !rest.is_empty()
            && rest
                .bytes()
                .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
    })
}

/// The climon2 variable names one crate's module files hold, as code that
/// only a `test-hooks` build compiles (`hooked`) and as code every build
/// compiles (`shipped`). Unit tests, attributes and comments are not read.
#[derive(Default)]
struct Names {
    hooked: BTreeSet<String>,
    shipped: BTreeSet<String>,
}

impl Names {
    /// Reads the module file at `file`, which `by_path` says a `#[path]`
    /// loaded, and every module file it declares. `hooked` says only a
    /// `test-hooks` build compiles it.
    fn read(&mut self, file: &Path, by_path: bool, hooked: bool) {
        let source = std::fs::read_to_string(file)
            .unwrap_or_else(|error| panic!("read {}: {error}", file.display()));
        let parsed = syn::parse_file(&source).expect("crate source is Rust");
        let folder = file.parent().expect("a source file has a folder");
        let base = module_base(file, by_path);
        self.items(&parsed.items, (folder, &base), hooked);
    }

    fn items(&mut self, items: &[syn::Item], (folder, base): (&Path, &Path), hooked: bool) {
        for item in items {
            let attrs = item_attrs(item);
            if test_only(attrs) {
                continue;
            }
            let hooked = hooked || hooks_only(attrs);
            match item {
                syn::Item::Mod(module) => {
                    let name = module.ident.to_string();
                    let path = path_attribute(&module.attrs);
                    match &module.content {
                        Some((_, inner)) => {
                            let base = base.join(path.as_deref().unwrap_or(&name));
                            self.items(inner, (&base, &base), hooked);
                        }
                        None => {
                            for (file, by_path) in
                                module_files((folder, base), &name, &module.attrs)
                            {
                                self.read(&file, by_path, hooked);
                            }
                        }
                    }
                }
                other => self.tokens(quote::ToTokens::to_token_stream(other), hooked),
            }
        }
    }

    /// Sorts each name in `tokens`, an item other than a module, by whether
    /// a `#[cfg]` inside it limits that part to `test-hooks`.
    fn tokens(&mut self, tokens: proc_macro2::TokenStream, hooked: bool) {
        let tokens: Vec<_> = tokens.into_iter().collect();
        let mut at = 0;
        while at < tokens.len() {
            // An attribute: `#` and a bracketed group, perhaps after `!`.
            if let proc_macro2::TokenTree::Punct(pound) = &tokens[at]
                && pound.as_char() == '#'
            {
                let inner = matches!(&tokens.get(at + 1),
                    Some(proc_macro2::TokenTree::Punct(bang)) if bang.as_char() == '!');
                let group = at + 1 + usize::from(inner);
                if let Some(proc_macro2::TokenTree::Group(attribute)) = tokens.get(group)
                    && attribute.delimiter() == proc_macro2::Delimiter::Bracket
                {
                    let gate = syn::parse2::<syn::Meta>(attribute.stream()).ok();
                    let is = |test: fn(&syn::Meta) -> bool| {
                        gate.as_ref().is_some_and(|meta| match meta {
                            syn::Meta::List(list) if list.path.is_ident("cfg") => list
                                .parse_args::<syn::Meta>()
                                .is_ok_and(|inner| test(&inner)),
                            _ => false,
                        })
                    };
                    let (hooks, test) = (is(enables_hooks), is(requires_test));
                    // What the attribute applies to is the next token tree
                    // and the trees up to its end: a statement or item ends
                    // at a `;` or after a braced group.
                    let mut end = group + 1;
                    while end < tokens.len() {
                        let stop = match &tokens[end] {
                            proc_macro2::TokenTree::Punct(punct) => {
                                punct.as_char() == ';' || punct.as_char() == ','
                            }
                            proc_macro2::TokenTree::Group(braced) => {
                                braced.delimiter() == proc_macro2::Delimiter::Brace
                                    && !matches!(tokens.get(end + 1),
                                        Some(proc_macro2::TokenTree::Ident(word))
                                            if word == "else")
                            }
                            _ => false,
                        };
                        end += 1;
                        if stop {
                            break;
                        }
                    }
                    if !test {
                        let gated: proc_macro2::TokenStream =
                            tokens[group + 1..end].iter().cloned().collect();
                        self.tokens(gated, hooked || hooks);
                    }
                    at = end;
                    continue;
                }
            }
            match &tokens[at] {
                proc_macro2::TokenTree::Group(group) => self.tokens(group.stream(), hooked),
                proc_macro2::TokenTree::Literal(_) => {
                    let mut found = Vec::new();
                    strings(std::iter::once(tokens[at].clone()).collect(), &mut found);
                    let names = found.into_iter().filter(|text| variable_name(text));
                    if hooked {
                        self.hooked.extend(names);
                    } else {
                        self.shipped.extend(names);
                    }
                }
                _ => {}
            }
            at += 1;
        }
    }
}

/// An item's attributes; none for the kinds that never carry a module.
fn item_attrs(item: &syn::Item) -> &[syn::Attribute] {
    match item {
        syn::Item::Const(item) => &item.attrs,
        syn::Item::Enum(item) => &item.attrs,
        syn::Item::ExternCrate(item) => &item.attrs,
        syn::Item::Fn(item) => &item.attrs,
        syn::Item::ForeignMod(item) => &item.attrs,
        syn::Item::Impl(item) => &item.attrs,
        syn::Item::Macro(item) => &item.attrs,
        syn::Item::Mod(item) => &item.attrs,
        syn::Item::Static(item) => &item.attrs,
        syn::Item::Struct(item) => &item.attrs,
        syn::Item::Trait(item) => &item.attrs,
        syn::Item::TraitAlias(item) => &item.attrs,
        syn::Item::Type(item) => &item.attrs,
        syn::Item::Union(item) => &item.attrs,
        syn::Item::Use(item) => &item.attrs,
        _ => &[],
    }
}

/// Each crate root under crates/*/src: a library, a main and every binary.
fn crate_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    for entry in std::fs::read_dir(repository().join("crates")).expect("read crates") {
        let source = entry.expect("crate entry").path().join("src");
        roots.extend(
            ["lib.rs", "main.rs"]
                .iter()
                .map(|name| source.join(name))
                .filter(|root| root.is_file()),
        );
        let Ok(binaries) = std::fs::read_dir(source.join("bin")) else {
            continue;
        };
        for binary in binaries {
            let binary = binary.expect("binary entry").path();
            let main = binary.join("main.rs");
            if binary
                .extension()
                .is_some_and(|extension| extension == "rs")
            {
                roots.push(binary);
            } else if main.is_file() {
                roots.push(main);
            }
        }
    }
    roots.sort();
    roots
}

/// The test hooks: each climon2 variable name that crate code holds only
/// where a `test-hooks` build compiles it. A release archive is built
/// without the feature, so its binaries never read one.
fn hook_variables() -> BTreeSet<String> {
    let mut names = Names::default();
    for root in crate_roots() {
        names.read(&root, false, false);
    }
    &names.hooked - &names.shipped
}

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
/// the file a module alias is, and the file and name an imported item is.
#[derive(Default)]
struct Imports {
    modules: std::collections::BTreeMap<String, PathBuf>,
    items: std::collections::BTreeMap<String, (PathBuf, String)>,
}

impl Imports {
    /// The support file the module path `segments` names, if it names one.
    fn module(&self, segments: &[String]) -> Option<PathBuf> {
        let (first, rest) = segments.split_first()?;
        let root = match first.as_str() {
            "crate" => return self.module(rest),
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
            syn::UseTree::Glob(_) => {}
        }
    }
}

/// The end-to-end tests' functions, constants and statics, and what each
/// file's names mean.
#[derive(Default)]
struct Suite {
    functions: Vec<Function>,
    imports: std::collections::BTreeMap<PathBuf, Imports>,
}

impl Suite {
    /// Adds `source`, the file at `file` relative to the tests folder.
    fn read(&mut self, file: &Path, source: &str) {
        let parsed = syn::parse_file(source).expect("e2e source is Rust");
        let mut imports = Imports::default();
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
        let of = |file: &Path, name: &str| -> Vec<usize> {
            (0..self.functions.len())
                .filter(|index| {
                    let function = &self.functions[*index];
                    function.name == name && function.file == file
                })
                .collect()
        };
        let imports = &self.imports[&caller.file];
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
        let own = of(&caller.file, name);
        if !own.is_empty() {
            return own;
        }
        (0..self.functions.len())
            .filter(|index| {
                let function = &self.functions[*index];
                function.name == name && function.file.starts_with("support")
            })
            .collect()
    }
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
fn unhandled_hooks(suite: &Suite, hooks: &BTreeSet<String>) -> Vec<String> {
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

/// Every function, constant and static of crates/climon2-e2e/tests.
fn end_to_end_suite() -> Suite {
    let tests = repository().join("crates/climon2-e2e/tests");
    let mut files = Vec::new();
    for folder in [tests.clone(), tests.join("support")] {
        for entry in std::fs::read_dir(folder).expect("read e2e tests") {
            files.push(entry.expect("e2e entry").path());
        }
    }
    files.retain(|file| file.extension().is_some_and(|extension| extension == "rs"));
    files.sort();
    let mut suite = Suite::default();
    for file in files {
        let source = std::fs::read_to_string(&file).expect("read e2e source");
        suite.read(file.strip_prefix(&tests).unwrap(), &source);
    }
    suite
}

#[test]
fn end_to_end_tests_that_set_a_test_hook_take_an_archive_path() {
    let broken = unhandled_hooks(&end_to_end_suite(), &hook_variables());
    assert!(broken.is_empty(), "{broken:#?}");
}

#[test]
fn hook_variables_include_the_known_hooks_and_no_shipped_name() {
    let hooks = hook_variables();
    for hook in [
        "CLIMON2_MONITOR_LINK_CLOCK",
        "CLIMON2_DAEMON_CLOCK",
        "CLIMON2_LIBRARY_FAULT",
    ] {
        assert!(hooks.contains(hook), "{hook}: {hooks:#?}");
    }
    for shipped in ["CLIMON2_HOME", "CLIMON2_LOG", "CLIMON2_CLIENT_STARTUP"] {
        assert!(!hooks.contains(shipped), "{shipped}: {hooks:#?}");
    }
}

#[test]
fn hook_variables_are_the_names_only_test_hooks_code_holds() {
    let sample = tempfile::tempdir().unwrap();
    let source = sample.path().join("src");
    std::fs::create_dir_all(source.join("relay")).unwrap();
    std::fs::create_dir_all(source.join("host")).unwrap();
    let files = [
        (
            "lib.rs",
            r#"
            #[cfg(all(unix, feature = "test-hooks"))]
            mod hooks;
            #[cfg_attr(unix, path = "host/unix.rs")]
            #[cfg_attr(windows, path = "host/windows.rs")]
            mod host;
            mod relay;
            #[cfg(test)]
            mod tests {
                const UNIT: &str = "CLIMON2_UNIT_ONLY";
            }
            /// `CLIMON2_IN_A_COMMENT` is not read.
            pub fn home() -> Option<String> {
                std::env::var("CLIMON2_HOME").ok()
            }
            "#,
        ),
        (
            "hooks.rs",
            r#"pub fn clock() { std::env::var_os("CLIMON2_GATED_MODULE"); }"#,
        ),
        (
            "host/unix.rs",
            r#"#[cfg(feature = "test-hooks")] pub fn on() { let _ = "CLIMON2_GATED_UNIX"; }"#,
        ),
        (
            "host/windows.rs",
            r#"#[cfg(feature = "test-hooks")] pub fn on() { let _ = "CLIMON2_GATED_WINDOWS"; }"#,
        ),
        (
            "relay.rs",
            r#"
            #[cfg(feature = "test-hooks")]
            pub fn most() -> usize { most_of(std::env::var("CLIMON2_GATED_FN").ok()) }
            #[cfg(not(feature = "test-hooks"))]
            pub fn most() -> usize { let _ = "CLIMON2_RELEASE_PATH"; 128 }
            pub fn start() {
                #[cfg(feature = "test-hooks")]
                if std::env::var_os("CLIMON2_GATED_STATEMENT").is_some() {
                    panic!("CLIMON2_GATED_MACRO");
                }
                #[cfg(any(test, feature = "test-hooks"))]
                let _ = "CLIMON2_HOME";
                let _ = "CLIMON2_SHIPPED";
            }
            "#,
        ),
    ];
    for (name, text) in files {
        std::fs::write(source.join(name), text).unwrap();
    }
    let mut names = Names::default();
    names.read(&source.join("lib.rs"), false, false);
    let hooks: Vec<String> = (&names.hooked - &names.shipped).into_iter().collect();
    assert_eq!(
        hooks,
        [
            "CLIMON2_GATED_FN",
            "CLIMON2_GATED_MACRO",
            "CLIMON2_GATED_MODULE",
            "CLIMON2_GATED_STATEMENT",
            "CLIMON2_GATED_UNIX",
            "CLIMON2_GATED_WINDOWS",
        ]
    );
}

/// The [`unhandled_hooks`] of sample end-to-end sources, each a file
/// relative to the tests folder, with `CLIMON2_HOOK` the one hook.
fn sample_unhandled(files: &[(&str, &str)]) -> Vec<String> {
    let mut suite = Suite::default();
    for (file, source) in files {
        suite.read(Path::new(file), source);
    }
    unhandled_hooks(&suite, &BTreeSet::from(["CLIMON2_HOOK".to_owned()]))
}

#[test]
fn hook_guard_names_each_test_that_sets_a_hook_with_no_archive_path() {
    let support = r#"
        pub fn archive() -> bool { std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some() }
        pub fn hooked(command: &mut Command) { command.env("CLIMON2_HOOK", "1"); }
        pub fn maybe(command: &mut Command, hook: Option<&str>) {
            if let Some(hook) = hook {
                command.env("CLIMON2_HOOK", hook);
            }
        }
        pub fn passed_on(command: &mut Command, hook: Option<&str>) { maybe(command, hook) }
        pub fn steady(command: &mut Command) {
            if !archive() {
                command.env("CLIMON2_HOOK", "0");
            }
        }
    "#;
    let tests = r#"
        const HOOK: &str = "CLIMON2_HOOK";
        fn local(command: &mut Command) { command.env(HOOK, "2"); }
        #[test]
        fn direct() { command.env("CLIMON2_HOOK", "1"); }
        #[test]
        fn shell_line() { outer(&package, "CLIMON2_HOOK=1 c2 monitor"); }
        #[test]
        fn through_a_helper() { hooked(&mut command); }
        #[test]
        fn through_a_local_helper_and_constant() { local(&mut command); }
        #[test]
        fn inside_a_macro() { assert!(run(hooked(&mut command))); }
        #[test]
        fn given_some() { maybe(&mut command, Some("1")); }
        #[test]
        fn given_some_through_a_wrapper() { passed_on(&mut command, Some("1")); }
        #[test]
        fn given_none() { maybe(&mut command, None); passed_on(&mut command, None); }
        #[test]
        fn handled() {
            if archive() {
                return;
            }
            hooked(&mut command);
        }
        #[test]
        fn handled_by_reading_the_variable() {
            if std::env::var_os("CLIMON2_E2E_ARCHIVE").is_some() {
                return;
            }
            command.env("CLIMON2_HOOK", "1");
        }
        #[test]
        fn through_a_helper_that_handles_it() { steady(&mut command); }
        #[test]
        fn names_another_variable() { command.env("CLIMON2_HOOKS", "1"); }
    "#;
    assert_eq!(
        sample_unhandled(&[("support/mod.rs", support), ("suite.rs", tests)]),
        [
            "suite.rs: direct sets CLIMON2_HOOK",
            "suite.rs: shell_line sets CLIMON2_HOOK",
            "suite.rs: through_a_helper sets CLIMON2_HOOK (via hooked)",
            "suite.rs: through_a_local_helper_and_constant sets CLIMON2_HOOK (via local, HOOK)",
            "suite.rs: inside_a_macro sets CLIMON2_HOOK (via hooked)",
            "suite.rs: given_some sets CLIMON2_HOOK (via maybe)",
            "suite.rs: given_some_through_a_wrapper sets CLIMON2_HOOK (via passed_on, maybe)",
        ]
    );
}

#[test]
fn hook_guard_reads_a_name_in_the_callers_own_file_first() {
    let support = r#"pub fn start(command: &mut Command) { command.env("CLIMON2_HOOK", "1"); }"#;
    let own = r#"
        fn start(command: &mut Command) {}
        #[test]
        fn own_start() { start(&mut command); }
    "#;
    let other = r#"
        #[test]
        fn support_start() { start(&mut command); }
    "#;
    assert_eq!(
        sample_unhandled(&[
            ("support/mod.rs", support),
            ("own.rs", own),
            ("other.rs", other)
        ]),
        ["other.rs: support_start sets CLIMON2_HOOK (via start)"]
    );
}

#[test]
fn hook_guard_follows_imports_and_module_paths() {
    let quiet = r#"pub fn kept(package: &Package) {}"#;
    let hooked = r#"
        use super::scripted_with;
        pub fn kept(package: &Package) { scripted_with(&[("CLIMON2_HOOK", "1")]); }
        pub fn watched(package: &Package) { super::quiet::kept(package) }
    "#;
    let support = r#"
        pub mod hooked;
        pub mod quiet;
        pub fn scripted_with(env: &[(&str, &str)]) {}
        pub fn indirect() { hooked::kept(&package) }
    "#;
    let suite = r#"
        mod support;
        use support::{quiet::kept, hooked::{self, watched}};
        #[test]
        fn imported_quiet() { kept(&package); watched(&package); }
        #[test]
        fn through_a_module_alias() { hooked::kept(&package); }
        #[test]
        fn through_a_full_path() { support::hooked::kept(&package); }
        #[test]
        fn through_the_support_root() { support::indirect(); }
    "#;
    assert_eq!(
        sample_unhandled(&[
            ("support/quiet.rs", quiet),
            ("support/hooked.rs", hooked),
            ("support/mod.rs", support),
            ("suite.rs", suite),
        ]),
        [
            "suite.rs: through_a_module_alias sets CLIMON2_HOOK (via kept)",
            "suite.rs: through_a_full_path sets CLIMON2_HOOK (via kept)",
            "suite.rs: through_the_support_root sets CLIMON2_HOOK (via indirect, kept)",
        ]
    );
}
