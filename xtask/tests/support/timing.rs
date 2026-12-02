//! The test timing rules of `AGENTS.md`, checked on one crate's sources:
//! a sleep that paces a test, a real-time bound or a timeout shorter than
//! a give-up limit, and a short limit handed to a helper that waits.

#[path = "timing_limits.rs"]
mod limits;

use crate::sources::{test_only, tests_path};
use limits::{Class, Consts, GIVE_UP, Limit, Scope, tail};
use std::{collections::BTreeSet, path::Path};
use syn::{BinOp, Expr, spanned::Spanned, visit::Visit};

/// One kind of fault; the baseline counts each kind for each file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    /// A sleep outside the body of a `loop` or `while`.
    Sleep,
    /// Real time compared with a bound under a give-up limit.
    Bound,
    /// A waiting call's timeout under a give-up limit.
    Timeout,
    /// A limit under a give-up limit handed to a helper that waits.
    Helper,
    /// A bound or timeout this check cannot work out.
    Unresolved,
}

impl Rule {
    pub const ALL: [Rule; 5] = [
        Rule::Sleep,
        Rule::Bound,
        Rule::Timeout,
        Rule::Helper,
        Rule::Unresolved,
    ];

    /// The rule's name in the baseline.
    pub fn name(self) -> &'static str {
        ["sleep", "bound", "timeout", "helper", "unresolved"][self as usize]
    }

    /// The sentence of `AGENTS.md` a fault of this kind breaks, and what
    /// mends it.
    pub fn sentence(self) -> &'static str {
        match self {
            Rule::Sleep => {
                "\"Pace a test by events, not by sleeps.\" Wait for the effect; a sleep \
                 belongs only in the `loop` or `while` that polls for it."
            }
            Rule::Bound => {
                "\"Assert an upper time bound only on a clock the test moves (a hook \
                 clock), never on real elapsed time.\" A give-up limit on real time is \
                 at least 60 s."
            }
            Rule::Timeout | Rule::Helper => {
                "\"Wait for the effect itself (a signal, a channel, a polled \
                 condition) with a give-up limit of minutes.\" The limit is at least \
                 60 s."
            }
            Rule::Unresolved => {
                "\"Wait for the effect itself (a signal, a channel, a polled \
                 condition) with a give-up limit of minutes.\" Name the limit as a \
                 constant of at least 60 s, so that this check can read it."
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Violation {
    pub path: String,
    pub line: usize,
    pub rule: Rule,
    pub detail: String,
}

/// A source file by its path in the repository, `/` between its parts.
pub struct Source {
    pub path: String,
    pub text: String,
}

/// The calls that take a timeout, each with the place of that argument
/// from the end of its arguments.
const WAITS: &[(&str, usize)] = &[
    ("recv_timeout", 0),
    ("wait_timeout", 0),
    ("wait_timeout_while", 1),
    ("park_timeout", 0),
    ("set_read_timeout", 0),
    ("set_write_timeout", 0),
    ("connect_timeout", 0),
];

/// Each fault in the test code of one crate, whose every source file is in
/// `sources`: a file under a `tests` folder is test code throughout, and
/// any other only inside a `mod tests` or a `cfg(test)` module.
pub fn violations(sources: &[Source]) -> Vec<Violation> {
    let files: Vec<(&str, syn::File)> = sources
        .iter()
        .map(|source| (source.path.as_str(), parsed(source)))
        .collect();
    let mut consts = Consts::default();
    for (path, file) in &files {
        consts.add(path, file);
    }
    let mut found = Findings::default();
    for (path, file) in &files {
        let mut walker = Walker {
            consts: &consts,
            file: path,
            frame: Frame::default(),
            found: &mut found,
        };
        for item in test_items(path, &file.items) {
            walker.visit_item(item);
        }
    }
    found.settle()
}

fn parsed(source: &Source) -> syn::File {
    syn::parse_file(&source.text)
        .unwrap_or_else(|error| panic!("{} is not Rust: {error}", source.path))
}

/// The items of the file at `path` that are test code.
fn test_items<'a>(path: &str, items: &'a [syn::Item]) -> Vec<&'a syn::Item> {
    if tests_path(Path::new(path)) {
        return items.iter().collect();
    }
    let mut found = Vec::new();
    test_modules(items, &mut found);
    found
}

fn test_modules<'a>(items: &'a [syn::Item], found: &mut Vec<&'a syn::Item>) {
    for item in items {
        let syn::Item::Mod(module) = item else {
            continue;
        };
        if module.ident == "tests" || test_only(&module.attrs) {
            found.push(item);
        } else if let Some((_, inner)) = &module.content {
            test_modules(inner, found);
        }
    }
}

/// A function by its file, its name, whether it is a method, and how many
/// arguments it takes, the receiver not counted.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Function {
    file: String,
    name: String,
    method: bool,
    arity: usize,
}

/// A call in test code: every argument as a limit, and the function the
/// call is in.
struct Call {
    path: String,
    line: usize,
    name: String,
    method: bool,
    args: Vec<Limit>,
    within: Option<Function>,
}

#[derive(Default)]
struct Findings {
    violations: Vec<Violation>,
    calls: Vec<Call>,
    /// The helpers that wait: a function, and the argument that is its
    /// limit.
    helpers: BTreeSet<(Function, usize)>,
    /// Each file with each function it defines: a name, and whether it is
    /// a method.
    defined: BTreeSet<(String, String, bool)>,
}

impl Findings {
    /// The faults, after each call to a helper that waits is held to the
    /// give-up limit too.
    fn settle(mut self) -> Vec<Violation> {
        while self.spread() {}
        for call in &self.calls {
            for (index, limit) in call.args.iter().enumerate() {
                let what = format!("the limit handed to `{}`", call.name);
                if let Some((rule, detail)) = fault(Rule::Helper, *limit, &what)
                    && self.waits(call, index)
                {
                    self.violations.push(Violation {
                        path: call.path.clone(),
                        line: call.line,
                        rule,
                        detail,
                    });
                }
            }
        }
        self.violations.sort_by(|a, b| {
            (&a.path, a.line, a.rule, &a.detail).cmp(&(&b.path, b.line, b.rule, &b.detail))
        });
        self.violations
    }

    /// Whether `call` hands its argument at `index` to a helper as the
    /// limit: a helper of that name in the call's own file when the file
    /// defines the name, and otherwise one anywhere in the crate. A method
    /// call is a call to a method, and no other.
    fn waits(&self, call: &Call, index: usize) -> bool {
        let named = (call.path.clone(), call.name.clone(), call.method);
        let local = self.defined.contains(&named);
        self.helpers.iter().any(|(helper, limit)| {
            let called = (&helper.name, helper.method, helper.arity, *limit)
                == (&call.name, call.method, call.args.len(), index);
            called && (!local || helper.file == call.path)
        })
    }

    /// Makes a helper of each function that hands its own parameter to a
    /// helper, and says whether it found a new one.
    fn spread(&mut self) -> bool {
        let mut found = Vec::new();
        for call in &self.calls {
            let Some(within) = &call.within else {
                continue;
            };
            for (index, limit) in call.args.iter().enumerate() {
                if let Limit::Param(passed) = limit
                    && self.waits(call, index)
                {
                    found.push((within.clone(), *passed));
                }
            }
        }
        let before = self.helpers.len();
        self.helpers.extend(found);
        self.helpers.len() > before
    }
}

/// The fault in using `limit` as `what`, if it is one: the rule broken and
/// the words for it. A parameter is no fault here: its callers answer.
fn fault(rule: Rule, limit: Limit, what: &str) -> Option<(Rule, String)> {
    match limit {
        Limit::Span(seconds) if seconds >= GIVE_UP => None,
        Limit::Param(_) => None,
        Limit::Span(seconds) => {
            let seconds = (seconds * 1000.0).round() / 1000.0;
            Some((rule, format!("{what} is {seconds} s")))
        }
        Limit::Number(_) | Limit::Unresolved => {
            Some((Rule::Unresolved, format!("{what} cannot be worked out")))
        }
    }
}

/// What is in scope inside one function.
#[derive(Default)]
struct Frame {
    function: Option<Function>,
    /// Each parameter and `let` in scope, innermost last.
    env: Vec<(String, Class)>,
    /// How many `loop` and `while` bodies enclose this point.
    loops: usize,
    /// Whether this point is the condition an `assert!` holds true, where
    /// a lower bound on real time is no fault.
    asserting: bool,
}

struct Walker<'a> {
    consts: &'a Consts,
    file: &'a str,
    frame: Frame,
    found: &'a mut Findings,
}

impl Walker<'_> {
    fn scope(&self) -> Scope<'_> {
        Scope {
            consts: self.consts,
            file: self.file,
            env: &self.frame.env,
            depth: 0,
        }
    }

    fn classify(&self, expr: &Expr) -> Class {
        self.scope().classify(expr)
    }

    /// Walks a function's body with only its own parameters in scope.
    fn function(&mut self, signature: &syn::Signature, body: impl FnOnce(&mut Self)) {
        let typed: Vec<&syn::PatType> = signature
            .inputs
            .iter()
            .filter_map(|input| match input {
                syn::FnArg::Typed(typed) => Some(typed),
                syn::FnArg::Receiver(_) => None,
            })
            .collect();
        let env = typed
            .iter()
            .enumerate()
            .filter_map(|(index, typed)| {
                Some((name(&typed.pat)?, Class::Limit(Limit::Param(index))))
            })
            .collect();
        let function = Function {
            file: self.file.to_owned(),
            name: signature.ident.to_string(),
            method: signature.receiver().is_some(),
            arity: typed.len(),
        };
        let defined = (
            function.file.clone(),
            function.name.clone(),
            function.method,
        );
        self.found.defined.insert(defined);
        let inner = Frame {
            function: Some(function),
            env,
            ..Frame::default()
        };
        let outer = std::mem::replace(&mut self.frame, inner);
        body(self);
        self.frame = outer;
    }

    /// Holds `limit` to the give-up limit, or makes the enclosing function
    /// a helper when the limit is its parameter.
    fn check(&mut self, rule: Rule, limit: Limit, line: usize, what: &str) {
        if let (Limit::Param(index), Some(function)) = (limit, &self.frame.function) {
            self.found.helpers.insert((function.clone(), index));
        }
        if let Some((rule, detail)) = fault(rule, limit, what) {
            self.report(rule, line, detail);
        }
    }

    fn report(&mut self, rule: Rule, line: usize, detail: String) {
        self.found.violations.push(Violation {
            path: self.file.to_owned(),
            line,
            rule,
            detail,
        });
    }

    /// The sides of a comparison that holds real time against a limit: the
    /// limit, the side that states it, and whether real time is the left.
    fn sides<'e>(&self, binary: &'e syn::ExprBinary) -> Option<(Limit, &'e Expr, bool)> {
        let (left, right) = (self.classify(&binary.left), self.classify(&binary.right));
        let on_right = bounded(left, right).map(|limit| (limit, &*binary.right, true));
        on_right.or_else(|| bounded(right, left).map(|limit| (limit, &*binary.left, false)))
    }

    /// Rule 2: real time on one side of a comparison and a limit on the
    /// other. Outside an `assert!` either direction branches on the limit.
    fn compare(&mut self, binary: &syn::ExprBinary) {
        let Some(left_below) = upper(&binary.op) else {
            return;
        };
        let Some((limit, bound, time_left)) = self.sides(binary) else {
            return;
        };
        if time_left == left_below || !self.frame.asserting {
            let line = binary.span().start().line;
            self.check(
                Rule::Bound,
                limit,
                line,
                &format!("the bound `{}`", text(bound)),
            );
        }
    }

    /// Rules 1, 3 and 4 for a call of `name` with `args`.
    fn called(&mut self, (name, method): (&str, bool), args: Vec<&Expr>, line: usize) {
        let waits = WAITS.iter().find(|(wait, _)| *wait == name);
        let timeout = waits.and_then(|(_, back)| args.iter().rev().nth(*back));
        if let Some(timeout) = timeout
            && self.frame.loops == 0
        {
            let limit = self.classify(timeout).limit();
            let what = format!("the timeout `{}` of `{name}`", text(timeout));
            self.check(Rule::Timeout, limit, line, &what);
        }
        self.found.calls.push(Call {
            path: self.file.to_owned(),
            line,
            name: name.to_owned(),
            method,
            args: args.iter().map(|arg| self.classify(arg).limit()).collect(),
            within: self.frame.function.clone(),
        });
    }

    fn scoped(&mut self, walk: impl FnOnce(&mut Self)) {
        let mark = self.frame.env.len();
        walk(self);
        self.frame.env.truncate(mark);
    }

    fn looped(&mut self, body: impl FnOnce(&mut Self)) {
        self.frame.loops += 1;
        body(self);
        self.frame.loops -= 1;
    }

    fn asserted(&mut self, asserting: bool, walk: impl FnOnce(&mut Self)) {
        let outer = std::mem::replace(&mut self.frame.asserting, asserting);
        walk(self);
        self.frame.asserting = outer;
    }
}

/// The limit `other` is to `time`, when `time` is real time and `other`
/// bounds it. A kept reading is bounded only by a limit this can read.
fn bounded(time: Class, other: Class) -> Option<Limit> {
    match (time, other) {
        (Class::Time, Class::Limit(limit)) => Some(limit),
        (Class::Mark, Class::Limit(limit @ (Limit::Span(_) | Limit::Param(_)))) => Some(limit),
        _ => None,
    }
}

/// `expr` as its file writes it, on one line.
fn text(expr: &Expr) -> String {
    let written = expr.span().source_text().unwrap_or_default();
    written.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Whether the left of `op` is its smaller side, when `op` orders its sides.
fn upper(op: &BinOp) -> Option<bool> {
    match op {
        BinOp::Lt(_) | BinOp::Le(_) => Some(true),
        BinOp::Gt(_) | BinOp::Ge(_) => Some(false),
        _ => None,
    }
}

/// Whether what an `assert!` holds true of `expr` it holds of its parts.
fn asserts_parts(expr: &Expr) -> bool {
    match expr {
        Expr::Paren(_) => true,
        Expr::Binary(binary) => {
            matches!(binary.op, BinOp::And(_) | BinOp::Or(_)) || upper(&binary.op).is_some()
        }
        _ => false,
    }
}

/// The name a simple pattern binds.
fn name(pattern: &syn::Pat) -> Option<String> {
    match pattern {
        syn::Pat::Ident(ident) => Some(ident.ident.to_string()),
        syn::Pat::Type(typed) => name(&typed.pat),
        _ => None,
    }
}

/// The arguments of a macro call that read as expressions, each with its
/// place: `assert!`, `format!` and their like hide code from `syn`.
fn arguments(tokens: proc_macro2::TokenStream) -> Vec<(usize, Expr)> {
    let mut parts = vec![proc_macro2::TokenStream::new()];
    for token in tokens {
        match &token {
            proc_macro2::TokenTree::Punct(punct) if punct.as_char() == ',' => {
                parts.push(proc_macro2::TokenStream::new());
            }
            _ => parts.last_mut().expect("a part").extend([token]),
        }
    }
    parts
        .into_iter()
        .enumerate()
        .filter_map(|(index, part)| Some((index, syn::parse2(part).ok()?)))
        .collect()
}

impl<'ast> Visit<'ast> for Walker<'_> {
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        self.function(&item.sig, |walker| syn::visit::visit_item_fn(walker, item));
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        self.function(&item.sig, |walker| {
            syn::visit::visit_impl_item_fn(walker, item);
        });
    }

    fn visit_trait_item_fn(&mut self, item: &'ast syn::TraitItemFn) {
        self.function(&item.sig, |walker| {
            syn::visit::visit_trait_item_fn(walker, item);
        });
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        self.scoped(|walker| syn::visit::visit_block(walker, block));
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        syn::visit::visit_local(self, local);
        if let (Some(name), Some(init)) = (name(&local.pat), &local.init) {
            let class = self.scope().bound(&init.expr);
            self.frame.env.push((name, class));
        }
    }

    fn visit_expr_closure(&mut self, closure: &'ast syn::ExprClosure) {
        self.scoped(|walker| {
            let hidden = closure.inputs.iter().filter_map(name);
            let unknown = Class::Limit(Limit::Unresolved);
            walker.frame.env.extend(hidden.map(|name| (name, unknown)));
            syn::visit::visit_expr_closure(walker, closure);
        });
    }

    fn visit_expr_loop(&mut self, looping: &'ast syn::ExprLoop) {
        self.looped(|walker| syn::visit::visit_expr_loop(walker, looping));
    }

    fn visit_expr_while(&mut self, looping: &'ast syn::ExprWhile) {
        self.visit_expr(&looping.cond);
        self.looped(|walker| walker.visit_block(&looping.body));
    }

    fn visit_expr(&mut self, expr: &'ast Expr) {
        let asserting = self.frame.asserting && asserts_parts(expr);
        self.asserted(asserting, |walker| syn::visit::visit_expr(walker, expr));
    }

    fn visit_expr_binary(&mut self, binary: &'ast syn::ExprBinary) {
        self.compare(binary);
        syn::visit::visit_expr_binary(self, binary);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Expr::Path(function) = &*call.func {
            let (_, name) = tail(&function.path);
            let line = function.span().start().line;
            if name == "sleep" && self.frame.loops == 0 {
                let detail = "a sleep outside a polling `loop` or `while`".to_owned();
                self.report(Rule::Sleep, line, detail);
            }
            self.called((&name, false), call.args.iter().collect(), line);
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let line = call.method.span().start().line;
        let name = call.method.to_string();
        self.called((&name, true), call.args.iter().collect(), line);
        syn::visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, call: &'ast syn::Macro) {
        let asserts = call
            .path
            .segments
            .last()
            .is_some_and(|last| last.ident == "assert" || last.ident == "debug_assert");
        for (index, argument) in arguments(call.tokens.clone()) {
            self.asserted(asserts && index == 0, |walker| walker.visit_expr(&argument));
        }
    }
}
