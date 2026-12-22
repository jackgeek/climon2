//! The test timing rules of `AGENTS.md`, checked on a tree of source
//! files: test code uses no real clock and no real timer, not even through
//! a helper, and give-up code, the one place that may, is held to a limit
//! that only ends a hung test. Shipped code reads the real clock only in
//! its clock wrappers, and no hook in it sets a period.

#[path = "timing_helpers.rs"]
mod helpers;
#[path = "timing_limits.rs"]
mod limits;
#[path = "timing_shipped.rs"]
mod shipped;

use crate::sources::{test_only, tests_path};
use helpers::{Call, Helpers, Receiver, value_type};
use limits::{Class, Consts, GIVE_UP, Limit, Scope, UNKNOWN, tail};
pub use shipped::CLOCKS;
use std::{collections::BTreeMap, path::Path};
use syn::{BinOp, Expr, spanned::Spanned, visit::Visit};

/// One kind of fault; the check reports each kind for each file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Rule {
    /// Test code outside give-up code reads the real clock or sets a real
    /// timer.
    RealTime,
    /// A public function of give-up code takes a time: its caller could
    /// choose a short limit.
    GiveUpParameter,
    /// Give-up code holds real time against a limit, or waits with a
    /// timeout outside a poll, that is not a constant of its file of at
    /// least 60 s.
    GiveUpLimit,
    /// Give-up code sleeps outside the `loop` or `while` that polls.
    GiveUpSleep,
    /// Test code outside give-up code calls a function of test code whose
    /// body uses real time, itself or through another such call.
    RealTimeHelper,
    /// Shipped code reads the environment into a `Duration`, or names an
    /// environment variable `*_MS`, `*_SECS` or `*_TIMEOUT`: a test could
    /// shrink or stretch a real period with it.
    DurationHook,
    /// Shipped code reads the real clock or sleeps outside its clock
    /// wrappers ([`CLOCKS`]).
    ShippedRealClock,
}

impl Rule {
    pub const ALL: [Rule; 7] = [
        Rule::RealTime,
        Rule::GiveUpParameter,
        Rule::GiveUpLimit,
        Rule::GiveUpSleep,
        Rule::RealTimeHelper,
        Rule::DurationHook,
        Rule::ShippedRealClock,
    ];

    /// The rule's name in the check's report.
    pub fn name(self) -> &'static str {
        [
            "real-time",
            "give-up-parameter",
            "give-up-limit",
            "give-up-sleep",
            "real-time-helper",
            "duration-hook",
            "shipped-real-clock",
        ][self as usize]
    }

    /// The sentence of `AGENTS.md` a fault of this kind breaks, and what
    /// mends it.
    pub fn sentence(self) -> &'static str {
        match self {
            Rule::RealTime => {
                "\"Tests use no real timers.\" Move a clock the test owns to make time \
                 pass, and wait for an effect with `wait_for` of a `give_up.rs`."
            }
            Rule::GiveUpParameter => {
                "\"The only real timer is the give-up limit in a `give_up.rs`\": its \
                 public functions take no `Duration` or `Instant`, so that no test \
                 chooses a shorter limit."
            }
            Rule::GiveUpLimit => {
                "\"The only real timer is the give-up limit in a `give_up.rs`\": name \
                 the limit as a constant of that file of at least 60 s, so that a \
                 starved test is never failed."
            }
            Rule::GiveUpSleep => {
                "\"The only real timer is the give-up limit in a `give_up.rs`\": a sleep \
                 there is the pause between polls, inside the `loop` or `while`."
            }
            Rule::RealTimeHelper => {
                "\"A test calls no function that uses real time but give-up code\": make \
                 the helper move a clock the test owns, or wait with `wait_for`."
            }
            Rule::DurationHook => {
                "\"No hook sets a period\": take the time from an injectable clock and \
                 move that clock in the test."
            }
            Rule::ShippedRealClock => {
                "\"Shipped code reads the real clock only through its clock wrappers\": \
                 take the time from one of them, a clock the test can move."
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

/// What a crate is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// It ships: its `src` outside its tests is held to the shipped rules.
    Shipped,
    /// It exists only for tests, so that all of it is test code.
    Support,
    /// A tool of the repository's own, such as `xtask`: only its tests are
    /// checked.
    Tool,
}

/// The exceptions to rule 1: test code that models the timing of a real
/// host or peer, which the harness reproduces and no test waits on. VS
/// Code's integrated terminal waits 250 ms as it closes a tab before it
/// closes the pseudoconsole (docs/for-humans/windows/qualification.md,
/// "Host models"). A link peer stand-in keeps a real relay's or hub
/// monitor's time against a release archive, whose monitor keeps real time
/// and drops a link it hears nothing on for 15 s (owner, Q15). Their pauses
/// and readings are neither faults nor helpers that use real time.
pub const HOST_TIMINGS: [&str; 2] = [
    "crates/climon2-test-term/src/windows/host_timing.rs",
    "crates/climon2-link-peers/src/peer_timing.rs",
];

/// A source file by its path in the repository, `/` between its parts.
pub struct Source<'a> {
    pub path: &'a str,
    pub text: &'a str,
    pub kind: Kind,
}

impl Source<'_> {
    /// Whether every item of the file is test code.
    fn all_tests(&self) -> bool {
        self.kind == Kind::Support || tests_path(Path::new(self.path))
    }

    /// Whether the file's items outside its tests ship.
    fn shipped(&self) -> bool {
        self.kind == Kind::Shipped && !tests_path(Path::new(self.path))
    }

    /// The crate the file is in: the folder under `crates`, or the top one.
    fn crate_name(&self) -> &str {
        let mut parts = self.path.split('/');
        let top = parts.next().unwrap_or_default();
        match top {
            "crates" => parts.next().unwrap_or_default(),
            _ => top,
        }
    }

    /// Whether the file models a real host's own timing ([`HOST_TIMINGS`]).
    pub fn models_host(&self) -> bool {
        HOST_TIMINGS.contains(&self.path)
    }

    /// Whether the file is give-up code: a `give_up.rs` among test code.
    fn gives_up(&self) -> bool {
        let named = Path::new(self.path).file_name();
        named.is_some_and(|name| name == "give_up.rs") && self.all_tests()
    }
}

/// Each fault in `tree`, file by file. Test code is a file under a `tests`
/// folder or in a test-support crate throughout, and any other file only
/// inside a `mod tests` or a `cfg(test)` module; the rest of a shipped
/// crate's `src` is shipped code.
pub fn violations(tree: &[Source]) -> Vec<Violation> {
    let parsed: Vec<(&Source, syn::File)> = tree
        .iter()
        .map(|source| {
            let file = syn::parse_file(source.text)
                .unwrap_or_else(|error| panic!("{} is not Rust: {error}", source.path));
            (source, file)
        })
        .collect();
    let helpers = Helpers::of(&parsed);
    let each = parsed
        .iter()
        .flat_map(|(source, file)| file_violations(source, file, &helpers));
    each.collect()
}

/// Each fault in one file, in order.
fn file_violations(source: &Source, file: &syn::File, helpers: &Helpers) -> Vec<Violation> {
    let mut found = Vec::new();
    if source.models_host() {
        // Its pauses are the host's own, the one exception to rule 1.
    } else if source.gives_up() {
        let mut walker = GiveUp {
            consts: &Consts::of(file),
            file: source.path,
            frame: Frame::default(),
            found: &mut found,
        };
        walker.visit_file(file);
    } else {
        let mut walker = RealTime::new(source, helpers, &mut found);
        for item in test_items(source, &file.items) {
            walker.visit_item(item);
        }
    }
    if source.shipped() {
        shipped::check(source.path, file, &mut found);
    }
    found.sort_by_key(|fault| (fault.line, fault.rule));
    found
}

/// The items of `source` that are test code.
fn test_items<'a>(source: &Source, items: &'a [syn::Item]) -> Vec<&'a syn::Item> {
    if source.all_tests() {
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

/// The calls that read the real clock or set a real timer, whatever they
/// are called on. `Instant::now` and `SystemTime::now` are found as paths.
const TIMERS: &[&str] = &[
    "elapsed",
    "sleep",
    "sleep_ms",
    "sleep_until",
    "park_timeout",
    "park_timeout_ms",
    "recv_timeout",
    "recv_deadline",
    "wait_timeout",
    "wait_timeout_while",
    "wait_timeout_ms",
    "set_read_timeout",
    "set_write_timeout",
    "connect_timeout",
    "WaitForSingleObject",
];

/// The `libc` calls that do.
const LIBC_TIMERS: &[&str] = &["nanosleep", "alarm", "clock_gettime", "poll"];

/// Whether a function call of `name` in `owner` with `args` is a
/// `nix::poll::poll` with a timeout, by path or as a `use` brings it:
/// `poll`, of `poll` or of no path, with the descriptors and a timeout
/// that is not [`NO_TIMER`].
fn nix_poll(owner: Option<&str>, name: &str, args: &[&Expr]) -> bool {
    name == "poll"
        && matches!(owner, None | Some("poll"))
        && args.len() == 2
        && !NO_TIMER.contains(&text(args[1]).as_str())
}

/// The calls whose last argument may say that there is no timer, and the
/// ways it says so.
const OPTIONAL: &[&str] = &[
    "set_read_timeout",
    "set_write_timeout",
    "poll",
    "WaitForSingleObject",
];
const NO_TIMER: &[&str] = &[
    "None",
    "0",
    "-1",
    "INFINITE",
    "PollTimeout::ZERO",
    "PollTimeout::NONE",
];

/// Whether a call of `name` in `owner` with `args` uses real time.
fn timed(owner: Option<&str>, name: &str, args: &[&Expr]) -> bool {
    let timer = TIMERS.contains(&name) || (owner == Some("libc") && LIBC_TIMERS.contains(&name));
    let untimed = OPTIONAL.contains(&name)
        && args
            .last()
            .is_some_and(|last| NO_TIMER.contains(&text(*last).as_str()));
    timer && !untimed
}

/// Whether `path` names a reading of the real clock.
fn reads_clock(path: &syn::Path) -> bool {
    matches!(
        tail(path),
        (Some(owner), name) if name == "now" && (owner == "Instant" || owner == "SystemTime")
    )
}

/// Rule 1: every use of real time in test code, and every call of a
/// helper that uses it.
struct RealTime<'a> {
    file: &'a str,
    helpers: &'a Helpers,
    found: &'a mut Vec<Violation>,
    /// Every call it passed.
    calls: Vec<Call>,
    /// The type of each local and parameter of the function it is in, by
    /// name, where the scan can see it.
    types: BTreeMap<String, String>,
}

impl<'a> RealTime<'a> {
    fn new(source: &'a Source, helpers: &'a Helpers, found: &'a mut Vec<Violation>) -> Self {
        Self {
            file: source.path,
            helpers,
            found,
            calls: Vec::new(),
            types: BTreeMap::new(),
        }
    }

    /// Learns the type of each parameter of `sig` that names one.
    pub fn bind_inputs(&mut self, sig: &syn::Signature) {
        for input in &sig.inputs {
            if let syn::FnArg::Typed(typed) = input {
                self.bind(&typed.pat, value_type(&typed.ty));
            }
        }
    }

    /// Binds the name `pattern` gives to `ty`, or forgets it when the type
    /// is unknown.
    fn bind(&mut self, pattern: &syn::Pat, ty: Option<String>) {
        let syn::Pat::Ident(ident) = pattern else {
            return;
        };
        let name = ident.ident.to_string();
        match ty {
            Some(ty) => self.types.insert(name, ty),
            None => self.types.remove(&name),
        };
    }

    /// Walks a function with its own parameters bound.
    fn function(&mut self, sig: &syn::Signature, walk: impl FnOnce(&mut Self)) {
        let outer = std::mem::take(&mut self.types);
        self.bind_inputs(sig);
        walk(self);
        self.types = outer;
    }

    /// The type of the value `expr` makes, when the source says: a call of
    /// `Type::function(..)` or of a free function of test code that
    /// returns the type, or a struct literal, unwrapped by `?`,
    /// `.unwrap()` or `.expect(..)` or not.
    fn made(&self, expr: &Expr) -> Option<String> {
        match expr {
            Expr::Call(call) => {
                let Expr::Path(function) = &*call.func else {
                    return None;
                };
                match tail(&function.path) {
                    (Some(owner), _) if owner.starts_with(char::is_uppercase) => Some(owner),
                    (_, name) => self.helpers.returned(&name),
                }
            }
            Expr::Struct(literal) => {
                let last = literal.path.segments.last()?;
                Some(last.ident.to_string())
            }
            Expr::Try(tried) => self.made(&tried.expr),
            Expr::MethodCall(call) if call.method == "unwrap" || call.method == "expect" => {
                self.made(&call.receiver)
            }
            _ => None,
        }
    }

    /// What `receiver`, a method is called on, is.
    fn receiver(&self, receiver: &Expr) -> Receiver {
        let Expr::Path(path) = receiver else {
            return Receiver::Unknown;
        };
        match path.path.get_ident() {
            Some(name) if name == "self" => Receiver::Itself,
            Some(name) => match self.types.get(&name.to_string()) {
                Some(ty) => Receiver::Typed(ty.clone()),
                None => Receiver::Unknown,
            },
            None => Receiver::Unknown,
        }
    }

    fn called(&mut self, call: &Call, args: &[&Expr], line: usize) {
        let (owner, name) = call.parts();
        // A helper of test code named `poll` counts as a helper instead.
        let polled = matches!(call, Call::Path(..))
            && nix_poll(owner, name, args)
            && self.helpers.find(self.file, call).is_none();
        if timed(owner, name, args) || polled {
            self.report(Rule::RealTime, line, format!("`{name}` uses real time"));
        }
        self.helper(call, line);
        self.calls.push(call.clone());
    }

    /// A call of a helper that uses real time.
    fn helper(&mut self, call: &Call, line: usize) {
        if let Some(helper) = self.helpers.find(self.file, call) {
            let detail = format!("`{}` uses real time ({})", helper.name, helper.at);
            self.report(Rule::RealTimeHelper, line, detail);
        }
    }

    fn report(&mut self, rule: Rule, line: usize, detail: String) {
        self.found.push(Violation {
            path: self.file.to_owned(),
            line,
            rule,
            detail,
        });
    }
}

/// Whether `path` names a reading of the clock seam's real clock,
/// `climon2_platform::clock::monotonic` or `wall`. Shipped code reads the
/// time there; test code that does reads the real clock as surely as
/// `Instant::now`. `clock::epoch` is a fixed instant and reads no time.
fn reads_seam_clock(path: &syn::Path) -> bool {
    matches!(
        tail(path),
        (Some(owner), name) if owner == "clock" && (name == "monotonic" || name == "wall")
    )
}

impl<'ast> Visit<'ast> for RealTime<'_> {
    fn visit_path(&mut self, path: &'ast syn::Path) {
        if reads_clock(path) || reads_seam_clock(path) {
            let line = path.span().start().line;
            let detail = format!("`{}` reads the real clock", text(path));
            self.report(Rule::RealTime, line, detail);
        }
        syn::visit::visit_path(self, path);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Expr::Path(function) = &*call.func {
            let (owner, name) = tail(&function.path);
            let args: Vec<&Expr> = call.args.iter().collect();
            let line = function.span().start().line;
            self.called(&Call::Path(owner, name), &args, line);
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let args: Vec<&Expr> = call.args.iter().collect();
        let line = call.method.span().start().line;
        let receiver = self.receiver(&call.receiver);
        let method = call.method.to_string();
        self.called(&Call::Method(method, receiver), &args, line);
        syn::visit::visit_expr_method_call(self, call);
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        if crate::os_clock::subject(self.file, &item.sig.ident.to_string()) {
            // Its subject is the system's clock: its real time is no fault.
            return;
        }
        self.function(&item.sig, |walker| syn::visit::visit_item_fn(walker, item));
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        self.function(&item.sig, |walker| {
            syn::visit::visit_impl_item_fn(walker, item);
        });
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        syn::visit::visit_local(self, local);
        let init = local.init.as_ref().map(|init| &*init.expr);
        match &local.pat {
            syn::Pat::Type(typed) => self.bind(&typed.pat, value_type(&typed.ty)),
            pattern => self.bind(pattern, init.and_then(|init| self.made(init))),
        }
    }

    fn visit_macro(&mut self, call: &'ast syn::Macro) {
        for argument in arguments(call.tokens.clone()) {
            self.visit_expr(&argument);
        }
    }
}

/// The waiting calls give-up code may make, each with the place of its
/// timeout from the end of its arguments.
const WAITS: &[(&str, usize)] = &[
    ("recv_timeout", 0),
    ("recv_deadline", 0),
    ("wait_timeout", 0),
    ("wait_timeout_ms", 0),
    ("wait_timeout_while", 1),
    ("park_timeout", 0),
    ("set_read_timeout", 0),
    ("set_write_timeout", 0),
    ("connect_timeout", 0),
];

const SLEEPS: &[&str] = &["sleep", "sleep_ms", "sleep_until"];

/// What is in scope at one point of give-up code.
#[derive(Default)]
struct Frame {
    /// Each `let` and closure parameter in scope, innermost last.
    env: Vec<(String, Class)>,
    /// How many `loop` and `while` bodies enclose this point.
    loops: usize,
}

/// Rule 2: what give-up code may do with real time.
struct GiveUp<'a> {
    consts: &'a Consts,
    file: &'a str,
    frame: Frame,
    found: &'a mut Vec<Violation>,
}

impl GiveUp<'_> {
    fn classify(&self, expr: &Expr) -> Class {
        let scope = Scope {
            consts: self.consts,
            env: &self.frame.env,
            depth: 0,
        };
        scope.classify(expr)
    }

    /// Walks a function's body with none of its caller's locals in scope.
    fn function(
        &mut self,
        (visibility, signature): (&syn::Visibility, &syn::Signature),
        body: impl FnOnce(&mut Self),
    ) {
        let typed = signature.inputs.iter().filter_map(|input| match input {
            syn::FnArg::Typed(typed) => Some(typed),
            syn::FnArg::Receiver(_) => None,
        });
        for parameter in typed {
            if !matches!(visibility, syn::Visibility::Inherited) {
                self.parameter(&signature.ident, parameter);
            }
        }
        let outer = std::mem::take(&mut self.frame);
        body(self);
        self.frame = outer;
    }

    /// A public function's parameter: a time lets the caller choose the
    /// limit.
    fn parameter(&mut self, function: &syn::Ident, parameter: &syn::PatType) {
        let kind = text(&*parameter.ty);
        let time = ["Duration", "Instant", "SystemTime"];
        if time.iter().any(|time| kind.contains(time)) {
            let line = parameter.span().start().line;
            let detail = format!("public `{function}` takes a `{kind}`");
            self.report(Rule::GiveUpParameter, line, detail);
        }
    }

    /// Holds `limit` to the give-up limit.
    fn check(&mut self, limit: Limit, line: usize, what: &str) {
        let detail = match limit {
            Limit::Span(seconds) if seconds >= GIVE_UP => return,
            Limit::Span(seconds) => {
                let seconds = (seconds * 1000.0).round() / 1000.0;
                format!("{what} is {seconds} s")
            }
            Limit::Number(_) | Limit::Unresolved => {
                format!("{what} is no constant of this file")
            }
        };
        self.report(Rule::GiveUpLimit, line, detail);
    }

    fn report(&mut self, rule: Rule, line: usize, detail: String) {
        self.found.push(Violation {
            path: self.file.to_owned(),
            line,
            rule,
            detail,
        });
    }

    /// Real time on one side of a comparison and a limit on the other, in
    /// either direction: asserted or branched on, it decides when a test
    /// is given up.
    fn compare(&mut self, binary: &syn::ExprBinary) {
        if !orders(&binary.op) {
            return;
        }
        let (limit, bound) = match (self.classify(&binary.left), self.classify(&binary.right)) {
            (Class::Time, Class::Limit(limit)) => (limit, &binary.right),
            (Class::Limit(limit), Class::Time) => (limit, &binary.left),
            _ => return,
        };
        let line = binary.span().start().line;
        self.check(limit, line, &format!("the bound `{}`", text(&**bound)));
    }

    /// A sleep, or a wait with a timeout: outside a poll the one is a
    /// fault and the other is held to the give-up limit.
    fn called(&mut self, name: &str, args: &[&Expr], line: usize) {
        if self.frame.loops > 0 {
            return;
        }
        if SLEEPS.contains(&name) {
            let detail = format!("`{name}` outside a polling `loop` or `while`");
            self.report(Rule::GiveUpSleep, line, detail);
        }
        let waits = WAITS.iter().find(|(wait, _)| *wait == name);
        if let Some(timeout) = waits.and_then(|(_, back)| args.iter().rev().nth(*back)) {
            let limit = self.classify(timeout).limit();
            let what = format!("the timeout `{}` of `{name}`", text(*timeout));
            self.check(limit, line, &what);
        }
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
}

/// Whether `op` puts its sides in order.
fn orders(op: &BinOp) -> bool {
    matches!(
        op,
        BinOp::Lt(_) | BinOp::Le(_) | BinOp::Gt(_) | BinOp::Ge(_)
    )
}

/// What `tokens` are in their file, on one line.
fn text(tokens: &impl Spanned) -> String {
    let written = tokens.span().source_text().unwrap_or_default();
    written.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The name a simple pattern binds.
fn name(pattern: &syn::Pat) -> Option<String> {
    match pattern {
        syn::Pat::Ident(ident) => Some(ident.ident.to_string()),
        syn::Pat::Type(typed) => name(&typed.pat),
        _ => None,
    }
}

/// The arguments of a macro call that read as expressions: `assert!`,
/// `format!` and their like hide code from `syn`.
fn arguments(tokens: proc_macro2::TokenStream) -> Vec<Expr> {
    let mut parts = vec![proc_macro2::TokenStream::new()];
    for token in tokens {
        match &token {
            proc_macro2::TokenTree::Punct(punct) if punct.as_char() == ',' => {
                parts.push(proc_macro2::TokenStream::new());
            }
            _ => parts.last_mut().expect("a part").extend([token]),
        }
    }
    let parsed = parts.into_iter().map(syn::parse2);
    parsed.filter_map(Result::ok).collect()
}

impl<'ast> Visit<'ast> for GiveUp<'_> {
    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        self.function((&item.vis, &item.sig), |walker| {
            syn::visit::visit_item_fn(walker, item);
        });
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        self.function((&item.vis, &item.sig), |walker| {
            syn::visit::visit_impl_item_fn(walker, item);
        });
    }

    fn visit_block(&mut self, block: &'ast syn::Block) {
        self.scoped(|walker| syn::visit::visit_block(walker, block));
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        syn::visit::visit_local(self, local);
        if let (Some(name), Some(init)) = (name(&local.pat), &local.init) {
            let class = self.classify(&init.expr);
            self.frame.env.push((name, class));
        }
    }

    fn visit_expr_closure(&mut self, closure: &'ast syn::ExprClosure) {
        self.scoped(|walker| {
            let hidden = closure.inputs.iter().filter_map(name);
            walker.frame.env.extend(hidden.map(|name| (name, UNKNOWN)));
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

    fn visit_expr_binary(&mut self, binary: &'ast syn::ExprBinary) {
        self.compare(binary);
        syn::visit::visit_expr_binary(self, binary);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let Expr::Path(function) = &*call.func {
            let (_, name) = tail(&function.path);
            let args: Vec<&Expr> = call.args.iter().collect();
            self.called(&name, &args, function.span().start().line);
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let args: Vec<&Expr> = call.args.iter().collect();
        let line = call.method.span().start().line;
        self.called(&call.method.to_string(), &args, line);
        syn::visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, call: &'ast syn::Macro) {
        for argument in arguments(call.tokens.clone()) {
            self.visit_expr(&argument);
        }
    }
}
