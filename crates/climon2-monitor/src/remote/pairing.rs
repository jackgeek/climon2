//! A pairing the links dialog asks for (#512; #474, items 6 and 7), run
//! off the monitor's thread, since a dial and a pairing run may each take
//! seconds. One runs at a time. Its outcome is the relay paired with and
//! its record, or why it did not pair, as the user reads it.
use super::Remote;
use climon2_core::{layout::HomeLayout, pairing::Relay};
use climon2_link::Pin;
use std::{sync::mpsc, thread};

/// What a pairing came to.
pub(crate) type Outcome = Result<(crate::Paired, Relay), String>;

/// Why a pairing was not started.
const UNDER_WAY: &str = "a pairing is already under way";

impl Remote {
    /// Starts pairing with the relay at `address` by `pin`, unless a
    /// pairing is under way: then its refusal.
    pub(crate) fn pair(&mut self, address: String, pin: Pin) -> Result<(), String> {
        if self.pairing.is_some() {
            return Err(UNDER_WAY.to_owned());
        }
        let (sent, outcome) = mpsc::channel();
        let home = self.home.clone();
        let largest_record = self.shared.dialling.largest_record;
        let dispatch = self.shared.dispatch.clone();
        let started = thread::Builder::new()
            .name("pairing".into())
            .spawn(move || {
                tracing::dispatcher::with_default(&dispatch, || {
                    let _ = sent.send(run(&home, &address, pin, largest_record));
                });
            });
        started.map_err(|error| error.to_string())?;
        self.pairing = Some(outcome);
        Ok(())
    }

    /// The outcome of the pairing under way, once it has one.
    pub(crate) fn paired(&mut self) -> Option<Outcome> {
        let outcome = match self.pairing.as_ref()?.try_recv() {
            Ok(outcome) => outcome,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("the pairing ended".to_owned()),
        };
        self.pairing = None;
        Some(outcome)
    }
}

/// Pairs with the relay at `address` by `pin`, as `c2 monitor pair` does.
#[cfg(unix)]
fn run(home: &HomeLayout, address: &str, pin: Pin, largest_record: u32) -> Outcome {
    let paired = crate::links::pair_at(home, address, pin, largest_record);
    recorded(address, &paired);
    let paired = paired.map_err(|unpaired| unpaired.to_string())?;
    held(home, paired)
}

/// Records what a pairing with the relay at `address` came to (R14): the
/// relay's name and fingerprint, or why it did not pair; never the PIN.
#[cfg(unix)]
fn recorded(address: &str, paired: &Result<crate::Paired, crate::links::Unpaired>) {
    match paired {
        Ok(paired) => tracing::info!(
            relay = paired.name,
            fingerprint = paired.fingerprint,
            named = address,
            "relay paired"
        ),
        Err(unpaired) => tracing::info!(named = address, %unpaired, "relay not paired"),
    }
}

/// The relay `paired` with, and its record as it now stands.
#[cfg(unix)]
fn held(home: &HomeLayout, paired: crate::Paired) -> Outcome {
    let record = crate::links::remembered(home, &paired.relay);
    let record = record.map_err(|error| error.to_string())?;
    let record = record.ok_or_else(|| super::roster::FORGOTTEN.to_owned())?;
    Ok((paired, record))
}

/// Monitor links are for macOS and Linux only (spec #488, Out of scope).
#[cfg(not(unix))]
fn run(_: &HomeLayout, _: &str, _: Pin, _: u32) -> Outcome {
    Err(super::roster::UNSUPPORTED.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, atomic::AtomicBool};

    /// A pairing whose thread ended without an outcome ends as "the
    /// pairing ended", and another may start; one still running has no
    /// outcome yet.
    #[test]
    fn a_pairing_that_ends_without_an_outcome_is_over() {
        let mut remote = super::super::tests::holding(Vec::new(), Arc::new(AtomicBool::new(false)));
        let (running, outcome) = mpsc::channel();
        remote.pairing = Some(outcome);
        assert!(remote.paired().is_none());
        assert!(remote.pairing.is_some());

        drop(running);
        let ended = remote.paired().expect("the pairing is over");
        assert_eq!(ended.unwrap_err(), "the pairing ended");
        assert!(remote.pairing.is_none());
        assert!(remote.paired().is_none());
    }
}
