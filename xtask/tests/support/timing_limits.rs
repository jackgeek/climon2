//! What a time limit in test code comes to, read from the source alone: a
//! `Duration` built from literals, arithmetic on such, a named constant, a
//! local bound to one, a deadline made from one, or the parameter that
//! carries it in.

use std::collections::BTreeMap;
use syn::{BinOp, Expr, visit::Visit};

/// The shortest give-up limit: one that only ends a hung test.
pub const GIVE_UP: f64 = 60.0;

/// What an expression that bounds a wait comes to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Limit {
    /// A bare number, as in `2 * WAIT`.
    Number(f64),
    /// A length of time in seconds, or a deadline that far ahead.
    Span(f64),
    /// The enclosing function's parameter at this place, the receiver not
    /// counted: its callers choose the limit.
    Param(usize),
    Unresolved,
}

/// An expression is real time, or something real time is held against.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Class {
    /// A reading of the real clock taken where it is used, or a length of
    /// time measured on it.
    Time,
    /// A local that kept an earlier reading of the real clock. It no
    /// longer moves, so only a limit this can read bounds it: held against
    /// anything else it is one instant put before another.
    Mark,
    Limit(Limit),
}

const UNKNOWN: Class = Class::Limit(Limit::Unresolved);

impl Class {
    /// The limit this is when it is handed over as one.
    pub fn limit(self) -> Limit {
        match self {
            Class::Limit(limit) => limit,
            Class::Time | Class::Mark => Limit::Unresolved,
        }
    }
}

/// Every constant one crate defines, by name, each with its file.
#[derive(Default)]
pub struct Consts(BTreeMap<String, Vec<Const>>);

/// One definition: its file, whether other files can see it, its value.
struct Const {
    path: String,
    shared: bool,
    value: Expr,
}

impl Consts {
    /// Adds each `const` and `static` in `file`, the source at `path`.
    pub fn add(&mut self, path: &str, file: &syn::File) {
        struct Defined<'a>(&'a mut Consts, &'a str);
        impl<'ast> Visit<'ast> for Defined<'_> {
            fn visit_item_const(&mut self, item: &'ast syn::ItemConst) {
                self.0.define(&item.ident, self.1, &item.vis, &item.expr);
            }
            fn visit_item_static(&mut self, item: &'ast syn::ItemStatic) {
                self.0.define(&item.ident, self.1, &item.vis, &item.expr);
            }
            fn visit_impl_item_const(&mut self, item: &'ast syn::ImplItemConst) {
                self.0.define(&item.ident, self.1, &item.vis, &item.expr);
            }
        }
        Defined(self, path).visit_file(file);
    }

    fn define(&mut self, name: &syn::Ident, path: &str, vis: &syn::Visibility, value: &Expr) {
        self.0.entry(name.to_string()).or_default().push(Const {
            path: path.to_owned(),
            shared: !matches!(vis, syn::Visibility::Inherited),
            value: value.clone(),
        });
    }

    /// What the constant `name` comes to when `file` uses it: its
    /// definitions in that file or, when it has none there, each one in
    /// the crate that another file can see. Several must all resolve, and
    /// the shortest stands.
    fn value(&self, name: &str, file: &str, depth: usize) -> Limit {
        let Some(defined) = self.0.get(name).filter(|_| depth < 8) else {
            return Limit::Unresolved;
        };
        let local = defined.iter().any(|one| one.path == file);
        defined
            .iter()
            .filter(|one| if local { one.path == file } else { one.shared })
            .map(|one| {
                self.scope(&one.path, depth + 1)
                    .classify(&one.value)
                    .limit()
            })
            .reduce(shorter)
            .unwrap_or(Limit::Unresolved)
    }

    fn scope<'a>(&'a self, file: &'a str, depth: usize) -> Scope<'a> {
        Scope {
            consts: self,
            file,
            env: &[],
            depth,
        }
    }
}

/// The shorter of two definitions of one constant, when both are numbers
/// or both are spans.
fn shorter(one: Limit, other: Limit) -> Limit {
    match (one, other) {
        (Limit::Number(a), Limit::Number(b)) => Limit::Number(a.min(b)),
        (Limit::Span(a), Limit::Span(b)) => Limit::Span(a.min(b)),
        _ => Limit::Unresolved,
    }
}

/// Where an expression is read: its file, and the locals and parameters in
/// scope there, innermost last.
pub struct Scope<'a> {
    pub consts: &'a Consts,
    pub file: &'a str,
    pub env: &'a [(String, Class)],
    /// How many constants deep this is, so one defined by itself ends.
    pub depth: usize,
}

/// The four operations a limit is built with.
#[derive(Clone, Copy, PartialEq)]
enum Op {
    Add,
    Sub,
    Mul,
    Div,
}

impl Scope<'_> {
    pub fn classify(&self, expr: &Expr) -> Class {
        match bare(expr) {
            Expr::Binary(binary) => self.binary(binary),
            Expr::Call(call) => self.call(call),
            Expr::MethodCall(call) => self.method(call),
            bare => self.atom(bare),
        }
    }

    fn binary(&self, binary: &syn::ExprBinary) -> Class {
        let op = sum(&binary.op).or_else(|| scale(&binary.op));
        op.map_or(UNKNOWN, |op| self.combine(op, &binary.left, &binary.right))
    }

    /// A name or a literal, or else something this cannot read.
    fn atom(&self, expr: &Expr) -> Class {
        match expr {
            Expr::Path(path) => self.named(&path.path),
            Expr::Lit(literal) => Class::Limit(number(&literal.lit)),
            _ => UNKNOWN,
        }
    }

    fn named(&self, path: &syn::Path) -> Class {
        if let Some(bound) = local(self.env, path) {
            return bound;
        }
        let (owner, name) = tail(path);
        let limit = fixed(owner.as_deref(), &name)
            .unwrap_or_else(|| self.consts.value(&name, self.file, self.depth));
        Class::Limit(limit)
    }

    fn call(&self, call: &syn::ExprCall) -> Class {
        let Expr::Path(function) = bare(&call.func) else {
            return UNKNOWN;
        };
        let (owner, name) = tail(&function.path);
        let first = call.args.first();
        match (owner.as_deref(), name.as_str(), first) {
            (Some("Instant" | "SystemTime"), "now", _) => Class::Time,
            (None, "Some", Some(inner)) => self.classify(inner),
            (Some("Duration"), unit, Some(count)) => Class::Limit(self.duration(unit, count)),
            _ => UNKNOWN,
        }
    }

    /// `Duration::<unit>(count)` in seconds.
    fn duration(&self, unit: &str, count: &Expr) -> Limit {
        let seconds = UNITS.iter().find(|(name, _)| *name == unit);
        match (seconds, self.classify(count).limit()) {
            (Some((_, seconds)), Limit::Number(count)) => Limit::Span(count * seconds),
            _ => Limit::Unresolved,
        }
    }

    fn method(&self, call: &syn::ExprMethodCall) -> Class {
        let name = call.method.to_string();
        if name == "elapsed" {
            return Class::Time;
        }
        if UNWRAPS.contains(&name.as_str()) {
            return self.classify(&call.receiver);
        }
        let op = COMBINES.iter().find(|(method, _)| *method == name);
        match (op, call.args.first()) {
            (Some((_, op)), Some(other)) => self.combine(*op, &call.receiver, other),
            _ => self.derived(&call.receiver),
        }
    }

    /// What a method this does not know makes of `receiver`: real time
    /// stays real time (`elapsed().as_millis()`), and a limit is lost.
    fn derived(&self, receiver: &Expr) -> Class {
        match self.classify(receiver) {
            Class::Time | Class::Mark => Class::Time,
            Class::Limit(_) => UNKNOWN,
        }
    }

    /// `expr` with a kept reading as the real time it is.
    fn moving(&self, expr: &Expr) -> Class {
        match self.classify(expr) {
            Class::Mark => Class::Time,
            other => other,
        }
    }

    /// What a `let` of `value` binds: a bare reading of the clock is kept
    /// as a mark.
    pub fn bound(&self, value: &Expr) -> Class {
        match (self.classify(value), bare(value)) {
            (Class::Time, Expr::Call(_)) => Class::Mark,
            (class, _) => class,
        }
    }

    /// `left <op> right`: a deadline is the clock plus a limit, and what
    /// remains of a limit is still that limit.
    fn combine(&self, op: Op, left: &Expr, right: &Expr) -> Class {
        match (op, self.moving(left), self.moving(right)) {
            (Op::Add, Class::Time, Class::Limit(limit))
            | (Op::Add | Op::Sub, Class::Limit(limit), Class::Time) => Class::Limit(limit),
            (_, Class::Limit(left), Class::Limit(right)) => {
                Class::Limit(arithmetic(op, left, right))
            }
            _ => Class::Time,
        }
    }
}

/// The `Duration` constructors, each with its unit in seconds.
const UNITS: &[(&str, f64)] = &[
    ("from_secs", 1.0),
    ("from_secs_f64", 1.0),
    ("from_secs_f32", 1.0),
    ("from_millis", 1e-3),
    ("from_micros", 1e-6),
    ("from_nanos", 1e-9),
    ("from_mins", 60.0),
    ("from_hours", 3600.0),
];

/// The methods that hand on what their receiver holds.
const UNWRAPS: &[&str] = &["unwrap", "expect", "unwrap_or_default"];

/// The methods that are arithmetic on their receiver and first argument.
const COMBINES: &[(&str, Op)] = &[
    ("checked_add", Op::Add),
    ("saturating_add", Op::Add),
    ("checked_sub", Op::Sub),
    ("saturating_sub", Op::Sub),
    ("duration_since", Op::Sub),
    ("saturating_duration_since", Op::Sub),
    ("checked_duration_since", Op::Sub),
];

/// What a name means wherever it is written.
fn fixed(owner: Option<&str>, name: &str) -> Option<Limit> {
    match (owner, name) {
        (None, "None") | (Some("Duration"), "MAX") => Some(Limit::Span(f64::INFINITY)),
        (Some("Duration"), "ZERO") => Some(Limit::Span(0.0)),
        _ => None,
    }
}

/// `expr` without the parentheses, reference or cast around it.
fn bare(expr: &Expr) -> &Expr {
    match expr {
        Expr::Paren(inner) => bare(&inner.expr),
        Expr::Reference(inner) => bare(&inner.expr),
        Expr::Cast(inner) => bare(&inner.expr),
        other => other,
    }
}

fn sum(op: &BinOp) -> Option<Op> {
    match op {
        BinOp::Add(_) => Some(Op::Add),
        BinOp::Sub(_) => Some(Op::Sub),
        _ => None,
    }
}

fn scale(op: &BinOp) -> Option<Op> {
    match op {
        BinOp::Mul(_) => Some(Op::Mul),
        BinOp::Div(_) => Some(Op::Div),
        _ => None,
    }
}

fn number(literal: &syn::Lit) -> Limit {
    let parsed = match literal {
        syn::Lit::Int(int) => int.base10_parse::<f64>().ok(),
        syn::Lit::Float(float) => float.base10_parse::<f64>().ok(),
        _ => None,
    };
    parsed.map_or(Limit::Unresolved, Limit::Number)
}

/// A limit's value, and whether it is a span.
type Value = (f64, bool);

fn value(limit: Limit) -> Option<Value> {
    match limit {
        Limit::Number(number) => Some((number, false)),
        Limit::Span(seconds) => Some((seconds, true)),
        _ => None,
    }
}

fn limit((value, span): Value) -> Limit {
    if span {
        Limit::Span(value)
    } else {
        Limit::Number(value)
    }
}

/// Arithmetic on two limits. A parameter stays the parameter whatever is
/// done to it: its callers still choose the limit.
fn arithmetic(op: Op, left: Limit, right: Limit) -> Limit {
    let (Some(a), Some(b)) = (value(left), value(right)) else {
        return carried(left, right);
    };
    let result = match op {
        Op::Add | Op::Sub => added(op, a, b),
        Op::Mul | Op::Div => scaled(op, a, b),
    };
    result.map_or(Limit::Unresolved, limit)
}

/// The sum or difference of two spans, or of two numbers.
fn added(op: Op, a: Value, b: Value) -> Option<Value> {
    let sign = if op == Op::Sub { -1.0 } else { 1.0 };
    (a.1 == b.1).then_some((a.0 + sign * b.0, a.1))
}

/// A span or a number times a number, or divided by one.
fn scaled(op: Op, a: Value, b: Value) -> Option<Value> {
    if op == Op::Mul {
        Some((a.0 * b.0, a.1 || b.1)).filter(|_| !(a.1 && b.1))
    } else {
        Some((a.0 / b.0, a.1)).filter(|_| !b.1)
    }
}

fn carried(left: Limit, right: Limit) -> Limit {
    match (left, right) {
        (Limit::Param(index), _) | (_, Limit::Param(index)) => Limit::Param(index),
        _ => Limit::Unresolved,
    }
}

/// The last segment of `path`, and the one before it.
pub fn tail(path: &syn::Path) -> (Option<String>, String) {
    let mut names = path
        .segments
        .iter()
        .rev()
        .map(|part| part.ident.to_string());
    let name = names.next().unwrap_or_default();
    (names.next(), name)
}

/// What the innermost local or parameter named by `path` is bound to.
fn local(env: &[(String, Class)], path: &syn::Path) -> Option<Class> {
    let name = path.get_ident()?;
    env.iter()
        .rev()
        .find(|(bound, _)| name == bound)
        .map(|(_, class)| *class)
}
