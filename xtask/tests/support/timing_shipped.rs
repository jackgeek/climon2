//! The timing rules of shipped code: the `src` of a shipped crate outside
//! its tests. A test can only move time that shipped code reads from an
//! injectable clock, so shipped code reads the real clock and sleeps only
//! in its clock wrappers, and reads no period from a hook.

use super::{Rule, SLEEPS, Violation, arguments, limits::tail, reads_clock, text};
use crate::sources::test_only;
use syn::{spanned::Spanned, visit::Visit};

/// The clock wrappers shipped code is meant to read, by file and name: a
/// function, or the type whose `impl` blocks wrap the clock. Each is the
/// real side of a clock a test replaces with one it moves, or the hook
/// clock a test build moves.
pub const CLOCKS: [(&str, &str); 22] = [
    // `climon2_platform::clock::monotonic`, `wall` and `epoch`, the clock
    // seam (ADR 0003) the link code's callers read, and the fixed instant
    // tests count their own clocks from.
    ("crates/climon2-platform/src/clock.rs", "monotonic"),
    ("crates/climon2-platform/src/clock.rs", "wall"),
    ("crates/climon2-platform/src/clock.rs", "epoch"),
    ("crates/climon2-platform/src/clock.rs", "rest"), // the pace of a loop's looks (#1800)
    // The daemon's `Clock`: `RealClock`, made by `daemon_clock`, which a
    // test build swaps for the `HookedClock` a test sets.
    ("crates/climon2-daemon/src/status/clock.rs", "RealClock"),
    ("crates/climon2-daemon/src/status/clock.rs", "daemon_clock"),
    ("crates/climon2-daemon/src/status/clock.rs", "HookedClock"),
    // The daemon's timers' clock: `now`, `pause` and `look_again` on the
    // system's clock, or in a test build `Moved`, the one a test build's
    // hook file moves.
    ("crates/climon2-daemon/src/timers.rs", "now"),
    ("crates/climon2-daemon/src/timers.rs", "pause"),
    ("crates/climon2-daemon/src/timers.rs", "look_again"),
    ("crates/climon2-daemon/src/timers.rs", "Moved"),
    // The monitor's `Clock`: `System`, which a test replaces with its own,
    // and `Moved`, the one a test build's hook file moves.
    ("crates/climon2-monitor/src/monitor.rs", "System"),
    ("crates/climon2-monitor/src/hooks.rs", "Moved"),
    // The client library's deadline clock: `now`, the system's, or in a
    // test build `Moved`, the one a test build's hook file moves (#1599).
    ("crates/climon2-client/src/library/clock.rs", "now"),
    ("crates/climon2-client/src/library/clock.rs", "Moved"),
    // The launcher's Windows hand-off: `System`, which its unit tests
    // replace with a clock they move. The launcher depends on no crate.
    ("crates/climon2-launcher/src/handoff/windows.rs", "System"),
    // The installer's Windows folder swap: `Real`, the disk and clock its
    // unit tests replace with renames they refuse and a clock they move.
    // The installer may not depend on the platform crate (ADR 0004).
    ("crates/climon2-install/src/swap.rs", "Real"),
    // The platform crate's Windows hand-off: `System`, likewise, for the
    // wait a closing console gets.
    ("crates/climon2-platform/src/handoff.windows.rs", "System"),
    // The Windows wait's `System`, which reads the clock seam and sleeps
    // a wait with nothing to watch, and which its unit tests replace (#1647).
    ("crates/climon2-platform/src/waiting.windows.rs", "System"),
    // The relay's `LinkClock`: the time its links run on, which unit tests
    // move or stand still, and where its loops rest between looks (#1701).
    ("crates/climon2-relay/src/wire.rs", "LinkClock"),
    // The CLI's `rest`, the pace of its loops' looks, never a deadline:
    // `kill`'s deadline reads the clock seam (#1655).
    ("crates/climon2-cli/src/pace.rs", "rest"),
    // The first-party plugins' `System`, which their loop runs on and a test
    // replaces with a clock of its own. A plugin may not depend on the
    // platform crate (FP-09, #2416).
    ("crates/climon2-plugin-base/src/clock.rs", "System"),
];

/// The ends of an environment variable's name that say it holds a period.
const PERIODS: [&str; 5] = ["_MS", "_MILLIS", "_SECS", "_SECONDS", "_TIMEOUT"];

/// Adds each fault of the shipped code of `file`, at `path`, to `found`.
pub fn check(path: &str, file: &syn::File, found: &mut Vec<Violation>) {
    let mut walker = Shipped { path, found };
    walker.visit_file(file);
}

struct Shipped<'a> {
    path: &'a str,
    found: &'a mut Vec<Violation>,
}

impl Shipped<'_> {
    fn report(&mut self, rule: Rule, line: usize, detail: String) {
        self.found.push(Violation {
            path: self.path.to_owned(),
            line,
            rule,
            detail,
        });
    }

    /// Whether `name` in this file is a clock wrapper.
    fn wraps_clock(&self, name: &str) -> bool {
        CLOCKS.contains(&(self.path, name))
    }

    /// A function that reads the environment and gives a `Duration`.
    fn function(&mut self, signature: &syn::Signature, body: &syn::Block) {
        let mut environment = Environment::default();
        environment.visit_block(body);
        let returns = text(&signature.output).contains("Duration");
        if environment.read && returns {
            let name = &signature.ident;
            let detail = format!("`{name}` reads the environment into a `Duration`");
            self.report(Rule::DurationHook, name.span().start().line, detail);
        }
    }
}

/// Whether `value` names an environment variable that holds a period.
fn names_period(value: &str) -> bool {
    let named = value
        .chars()
        .all(|part| part.is_ascii_uppercase() || part.is_ascii_digit() || part == '_');
    named && PERIODS.iter().any(|period| value.ends_with(period))
}

/// The name of the type an `impl` is for.
fn implemented(item: &syn::ItemImpl) -> String {
    match &*item.self_ty {
        syn::Type::Path(path) => tail(&path.path).1,
        _ => String::new(),
    }
}

impl<'ast> Visit<'ast> for Shipped<'_> {
    fn visit_item_mod(&mut self, item: &'ast syn::ItemMod) {
        if item.ident != "tests" && !test_only(&item.attrs) {
            syn::visit::visit_item_mod(self, item);
        }
    }

    fn visit_item_fn(&mut self, item: &'ast syn::ItemFn) {
        let skipped = test_only(&item.attrs) || self.wraps_clock(&item.sig.ident.to_string());
        if !skipped {
            self.function(&item.sig, &item.block);
            syn::visit::visit_item_fn(self, item);
        }
    }

    fn visit_item_impl(&mut self, item: &'ast syn::ItemImpl) {
        if !test_only(&item.attrs) && !self.wraps_clock(&implemented(item)) {
            syn::visit::visit_item_impl(self, item);
        }
    }

    fn visit_impl_item_fn(&mut self, item: &'ast syn::ImplItemFn) {
        if !test_only(&item.attrs) {
            self.function(&item.sig, &item.block);
            syn::visit::visit_impl_item_fn(self, item);
        }
    }

    fn visit_local(&mut self, local: &'ast syn::Local) {
        if !test_only(&local.attrs) {
            syn::visit::visit_local(self, local);
        }
    }

    fn visit_path(&mut self, path: &'ast syn::Path) {
        if reads_clock(path) {
            let detail = format!("`{}` reads the real clock", text(path));
            self.report(Rule::ShippedRealClock, path.span().start().line, detail);
        }
        syn::visit::visit_path(self, path);
    }

    fn visit_expr_call(&mut self, call: &'ast syn::ExprCall) {
        if let syn::Expr::Path(function) = &*call.func {
            let name = tail(&function.path).1;
            if SLEEPS.contains(&name.as_str()) {
                let detail = format!("`{name}` waits in real time");
                self.report(Rule::ShippedRealClock, function.span().start().line, detail);
            }
        }
        syn::visit::visit_expr_call(self, call);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        let name = call.method.to_string();
        if SLEEPS.contains(&name.as_str()) {
            let detail = format!("`{name}` waits in real time");
            self.report(
                Rule::ShippedRealClock,
                call.method.span().start().line,
                detail,
            );
        }
        syn::visit::visit_expr_method_call(self, call);
    }

    fn visit_lit_str(&mut self, literal: &'ast syn::LitStr) {
        let value = literal.value();
        if names_period(&value) {
            let detail = format!("`{value}` names a variable that sets a period");
            self.report(Rule::DurationHook, literal.span().start().line, detail);
        }
    }

    fn visit_macro(&mut self, call: &'ast syn::Macro) {
        for argument in arguments(call.tokens.clone()) {
            self.visit_expr(&argument);
        }
    }
}

/// Whether one function's body reads the environment.
#[derive(Default)]
struct Environment {
    read: bool,
}

impl<'ast> Visit<'ast> for Environment {
    fn visit_expr_path(&mut self, path: &'ast syn::ExprPath) {
        let (owner, name) = tail(&path.path);
        self.read |= owner.as_deref() == Some("env") && name.starts_with("var");
        syn::visit::visit_expr_path(self, path);
    }

    fn visit_expr_method_call(&mut self, call: &'ast syn::ExprMethodCall) {
        self.read |= call.method == "get_envs";
        syn::visit::visit_expr_method_call(self, call);
    }

    fn visit_macro(&mut self, call: &'ast syn::Macro) {
        for argument in arguments(call.tokens.clone()) {
            self.visit_expr(&argument);
        }
    }
}
