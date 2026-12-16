//! How the limits a file leaves unset give way to the limits it sets
//! (#970). The values the file sets are never changed. A limit it leaves
//! unset starts at its default; then the rules between limits are applied
//! in their documented order, and the first broken rule is mended, until
//! none is broken. A rule is mended by moving the one limit on a side that
//! stands alone there and that the file leaves unset: the larger side
//! rises, or else the smaller side falls. A limit that has moved one way
//! never moves back and never leaves its range; when no limit may move, the
//! file is refused, and the refusal names each moved limit with the setting
//! it was moved to fit.
use super::{Range, out_of_range};
use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned, de::Error as _};
use std::collections::{BTreeMap, BTreeSet};

/// The limits of one section, which the file's settings and their rules
/// describe.
pub(super) trait Limited: Serialize + DeserializeOwned {
    /// Where the limits are in the file, such as `monitor.limits`.
    const SECTION: &'static str;

    /// Every setting, named by its full path, with its range, in the order
    /// of the groups.
    fn ranges(&self) -> Vec<(Named, Range)>;

    /// The rules between the settings, in their documented order.
    fn rules(&self) -> Vec<Rule>;
}

/// One limit, or what else a rule compares (a sum, a difference, a fixed
/// size), its value, and what in it may move.
#[derive(Clone)]
pub(super) struct Named {
    pub(super) name: String,
    pub(super) value: u64,
    /// The one limit that may move to mend a rule this side breaks, and
    /// what lies between that limit and this side's value.
    alone: Option<(String, u64)>,
    /// The settings that make up this side's value.
    causes: Vec<String>,
}

impl Named {
    /// The setting `name`, which holds `value`.
    pub(super) fn limit(name: String, value: u64) -> Self {
        Self {
            alone: Some((name.clone(), 0)),
            causes: vec![name.clone()],
            name,
            value,
        }
    }

    /// A sum of settings, `causes`, and sizes the release fixes, which no
    /// rule moves.
    pub(super) fn sum(name: String, value: u64, causes: Vec<String>) -> Self {
        Self {
            name,
            value,
            alone: None,
            causes,
        }
    }

    /// `minuend` less `subtrahend`, of which only `minuend` may rise.
    pub(super) fn less(minuend: &Self, subtrahend: &Self) -> Self {
        Self {
            name: format!("{} - {}", minuend.name, subtrahend.name),
            value: minuend.value.saturating_sub(subtrahend.value),
            alone: minuend
                .alone
                .as_ref()
                .map(|(limit, _)| (limit.clone(), subtrahend.value)),
            causes: [&minuend.causes[..], &subtrahend.causes[..]].concat(),
        }
    }
}

/// How a rule compares its sides.
#[derive(Clone, Copy)]
enum Kind {
    AtMost,
    Below,
    /// The smaller side is a fixed least value the larger must reach.
    AtLeast,
}

/// One rule between limits: `lesser` may not exceed `greater`, or must be
/// less than it.
pub(super) struct Rule {
    lesser: Named,
    greater: Named,
    kind: Kind,
}

pub(super) fn at_most(lesser: &Named, greater: &Named) -> Rule {
    rule(lesser, greater, Kind::AtMost)
}

pub(super) fn below(lesser: &Named, greater: &Named) -> Rule {
    rule(lesser, greater, Kind::Below)
}

/// `limit` must be at least `least`, a size the release fixes for `reason`.
pub(super) fn at_least(limit: &Named, least: u64, reason: &str) -> Rule {
    let least = Named::sum(reason.to_owned(), least, Vec::new());
    rule(&least, limit, Kind::AtLeast)
}

fn rule(lesser: &Named, greater: &Named, kind: Kind) -> Rule {
    Rule {
        lesser: lesser.clone(),
        greater: greater.clone(),
        kind,
    }
}

impl Rule {
    /// How far below the larger side the smaller must stay.
    fn gap(&self) -> u64 {
        u64::from(matches!(self.kind, Kind::Below))
    }

    /// The least value the larger side may hold.
    fn needed(&self) -> u64 {
        self.lesser.value.saturating_add(self.gap())
    }

    fn broken(&self) -> bool {
        self.needed() > self.greater.value
    }

    /// The refusal of this rule, with each side `shown`.
    fn refusal(&self, shown: impl Fn(&Named) -> String) -> String {
        let (lesser, greater) = (shown(&self.lesser), shown(&self.greater));
        match self.kind {
            Kind::AtMost => format!("{lesser} may not exceed {greater}"),
            Kind::Below => format!("{lesser} must be less than {greater}"),
            Kind::AtLeast => format!(
                "{greater} must be at least {}, {}",
                self.lesser.value, self.lesser.name
            ),
        }
    }
}

/// Which settings the file sets, and how each limit it leaves unset moved
/// to fit them.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct Fitting {
    set: BTreeSet<String>,
    moves: BTreeMap<String, Move>,
}

/// The limit that moves to mend a rule, the value it moves to, whether it
/// rises, and its side and the other side.
type Choice<'r> = (&'r String, u64, bool, [&'r Named; 2]);

#[derive(Clone, Debug, Eq, PartialEq)]
struct Move {
    raised: bool,
    /// The setting the file sets that this limit fits.
    root: String,
}

impl Fitting {
    /// `named` with its value, and with the setting it was moved to fit if
    /// it moved.
    fn shown(&self, named: &Named) -> String {
        let Named { name, value, .. } = named;
        match self.moves.get(name) {
            Some(Move { raised, root }) => {
                let verb = if *raised { "raised" } else { "lowered" };
                format!("{name} ({value}, {verb} to fit {root})")
            }
            None => format!("{name} ({value})"),
        }
    }

    /// The limit standing alone on `side` that may move up, or down: one
    /// the file leaves unset that has not moved the other way.
    fn movable<'a>(&self, side: &'a Named, raised: bool) -> Option<&'a (String, u64)> {
        side.alone.as_ref().filter(|(path, _)| {
            !self.set.contains(path) && self.moves.get(path).is_none_or(|m| m.raised == raised)
        })
    }

    /// The setting the file sets that `side`'s value comes from: the first
    /// of its settings that the file sets or that moved to fit one.
    fn cause(&self, side: &Named) -> Option<String> {
        side.causes
            .iter()
            .find_map(|path| match self.moves.get(path) {
                Some(moved) => Some(moved.root.clone()),
                None => self.set.contains(path).then(|| path.clone()),
            })
    }

    /// Mends `rule` by moving one limit, refused as `ranges` and the moves
    /// so far require: the limit's path and the value it moves to.
    fn mend(&mut self, rule: &Rule, ranges: &[(Named, Range)]) -> Result<(String, u64), String> {
        let refusal = rule.refusal(|side| self.shown(side));
        let (path, value, raised, [own, other]) =
            self.choice(rule).ok_or_else(|| refusal.clone())?;
        let root = self.cause(other).or_else(|| self.cause(own));
        let root = root.ok_or(refusal)?;
        self.moves.insert(path.clone(), Move { raised, root });
        self.within(path, value, ranges)
            .map(|()| (path.clone(), value))
    }

    /// The limit that mends `rule`, the value it moves to, whether it
    /// rises, and its side and the other side, whose settings it then fits
    /// (or else the rest of its own side's): the larger side rises if it
    /// may, or else the smaller side falls.
    fn choice<'r>(&self, rule: &'r Rule) -> Option<Choice<'r>> {
        let Rule {
            lesser, greater, ..
        } = rule;
        let rise = self.movable(greater, true).map(|(path, offset)| {
            let value = rule.needed().saturating_add(*offset);
            (path, value, true, [greater, lesser])
        });
        rise.or_else(|| {
            self.movable(lesser, false).map(|(path, _)| {
                let value = greater.value.saturating_sub(rule.gap());
                (path, value, false, [lesser, greater])
            })
        })
    }

    /// Refuses the moved limit at `path` if `value` is outside its range
    /// in `ranges`.
    fn within(&self, path: &str, value: u64, ranges: &[(Named, Range)]) -> Result<(), String> {
        let shown = self.shown(&Named::limit(path.to_owned(), value));
        ranges
            .iter()
            .filter(|(named, _)| named.name == path)
            .find_map(|(_, range)| range.refusal(&shown, value))
            .map_or(Ok(()), Err)
    }
}

/// Limits as the file sets them: every setting it leaves out at its
/// default, and the paths of the settings it sets.
pub(super) struct Read<G> {
    groups: G,
    set: BTreeSet<String>,
}

impl<'de, G: Limited> Deserialize<'de> for Read<G> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let table = toml::Value::deserialize(deserializer)?;
        let groups: G = serde_path_to_error::deserialize(table.clone()).map_err(|error| {
            let path = error.path().to_string();
            D::Error::custom(format!(
                "{}.{path}: {}",
                G::SECTION,
                error.inner().message()
            ))
        })?;
        let set = groups
            .ranges()
            .into_iter()
            .map(|(named, _)| named.name)
            .filter(|name| at(&table, relative::<G>(name)).is_some())
            .collect();
        Ok(Self { groups, set })
    }
}

/// `path` under its section.
fn relative<G: Limited>(path: &str) -> &str {
    &path[G::SECTION.len() + 1..]
}

/// The value at the dotted `path` in `table`, if there is one.
fn at<'a>(table: &'a toml::Value, path: &str) -> Option<&'a toml::Value> {
    path.split('.').try_fold(table, |node, key| node.get(key))
}

/// The limits `read` gives, once each setting it sets is within its range
/// and every limit it leaves unset has given way to them.
pub(super) fn fitted<G: Limited>(read: Read<G>) -> Result<(G, Fitting), String> {
    let Read { groups, set } = read;
    match out_of_range(groups.ranges()) {
        Some(refusal) => Err(refusal),
        None => refit(
            groups,
            Fitting {
                set,
                moves: BTreeMap::new(),
            },
            |_| Vec::new(),
        ),
    }
}

/// `groups` mended until neither `first` nor their own rules are broken.
pub(super) fn refit<G: Limited>(
    mut groups: G,
    mut fitting: Fitting,
    first: impl Fn(&G) -> Vec<Rule>,
) -> Result<(G, Fitting), String> {
    loop {
        let mut rules = first(&groups).into_iter().chain(groups.rules());
        let Some(rule) = rules.find(Rule::broken) else {
            return Ok((groups, fitting));
        };
        let (path, value) = fitting.mend(&rule, &groups.ranges())?;
        groups = moved(&groups, relative::<G>(&path), value);
    }
}

/// `groups` with the setting at `path` holding `value`, which is within
/// its range.
fn moved<G: Limited>(groups: &G, path: &str, value: u64) -> G {
    let mut table = toml::Value::try_from(groups).expect("limits are a table");
    let (group, field) = path.split_once('.').expect("a setting is in a group");
    let value = i64::try_from(value).expect("a moved limit is within its range");
    table[group][field] = toml::Value::Integer(value);
    table.try_into().expect("a moved limit is within its range")
}

/// A limit the file leaves unset that moved to fit a setting the file sets
/// (#970), as `c2 config` shows it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Fitted {
    /// The limit's full path.
    pub path: String,
    /// The value in use.
    pub value: u64,
    /// The full path of the setting it fits.
    pub fits: String,
}

/// Every limit of `groups` that moved, in the order of the groups.
pub(super) fn moves<G: Limited>(groups: &G, fitting: &Fitting) -> Vec<Fitted> {
    groups
        .ranges()
        .into_iter()
        .filter_map(|(named, _)| {
            fitting.moves.get(&named.name).map(|moved| Fitted {
                path: named.name,
                value: named.value,
                fits: moved.root.clone(),
            })
        })
        .collect()
}
