//! What a run did not measure (#1220): the probes it left out because the
//! monitor had admitted no session for them, and the step each switch that
//! never completed stopped at. Neither is a finding of its own, so the
//! report names both beside the outcome: nobody then reads a case that met
//! its targets as having measured what it left out.

use crate::evaluate::Probe;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// How many sessions the summary names for each step.
const NAMED: usize = 3;

/// A switch that never completed.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Stopped {
    pub session: String,
    /// What did not happen.
    pub step: String,
}

/// What one run did not measure.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Gaps {
    /// Probes left out, as the monitor had admitted no session for them.
    pub left_out: BTreeSet<Probe>,
    pub stopped: Vec<Stopped>,
}

impl Gaps {
    /// The probes left out, for the run's outcome: `; not measured:
    /// arrival`, or nothing.
    pub fn suffix(&self) -> String {
        if self.left_out.is_empty() {
            return String::new();
        }
        format!("; **not measured:** {}", self.names().join(", "))
    }

    fn names(&self) -> Vec<String> {
        self.left_out.iter().map(Probe::to_string).collect()
    }

    /// One line for each step switches stopped at, with how many did and
    /// the first [`NAMED`] of their sessions.
    pub fn stops(&self) -> Vec<String> {
        let mut steps: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
        for stopped in &self.stopped {
            let sessions = steps.entry(&stopped.step).or_default();
            sessions.push(&stopped.session);
        }
        let line = |(step, sessions): (&str, Vec<&str>)| {
            let named = sessions[..sessions.len().min(NAMED)].join(", ");
            let more = if sessions.len() > NAMED { ", ..." } else { "" };
            format!("{} switch(es): {step} ({named}{more})", sessions.len())
        };
        steps.into_iter().map(line).collect()
    }

    /// Every probe left out and every switch that stopped.
    pub fn to_json(&self) -> Value {
        let stopped = self.stopped.iter();
        let stopped: Vec<Value> = stopped
            .map(|stopped| json!({ "session": stopped.session, "step": stopped.step }))
            .collect();
        json!({ "not_measured": self.names(), "switches_stopped": stopped })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stopped(session: &str, step: &str) -> Stopped {
        Stopped {
            session: session.to_owned(),
            step: step.to_owned(),
        }
    }

    /// Each step has one line, however many switches stopped at it; the
    /// JSON keeps them all.
    #[test]
    fn switches_that_stopped_are_summed_by_step() {
        let gaps = Gaps {
            left_out: BTreeSet::new(),
            stopped: vec![
                stopped("s002", "no row"),
                stopped("s003", "no row"),
                stopped("s004", "not shown"),
                stopped("s005", "no row"),
                stopped("s006", "no row"),
            ],
        };
        assert_eq!(
            gaps.stops(),
            [
                "4 switch(es): no row (s002, s003, s005, ...)",
                "1 switch(es): not shown (s004)"
            ]
        );
        assert_eq!(gaps.suffix(), "");
        let json = gaps.to_json();
        assert_eq!(json["switches_stopped"].as_array().unwrap().len(), 5);
        assert_eq!(
            json["switches_stopped"][2],
            json!({ "session": "s004", "step": "not shown" })
        );
        assert!(Gaps::default().stops().is_empty());
    }
}
