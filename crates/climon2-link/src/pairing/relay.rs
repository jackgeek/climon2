//! The relay's end of a pairing run: it answers the hub monitor's share
//! with its own, then says nothing more until the hub monitor has proved it
//! holds the PIN.

use super::invitation::Seat;
use super::keys::{Confirmed, Sender};
use super::{
    Answer, Arrived, HUB_CONFIRMATION_SIZES, Introduction, PairingRun, SHARE_SIZES, closing,
    concluded, cpace, exchange, read_message, share_message,
};
use crate::opening::Transcript;
use crate::{Input, Output, Randomness, Time};

/// One pairing run at the relay, from a chosen link revision to the close.
pub(crate) struct RelayRun {
    seat: Seat,
    transcript: Transcript,
    arrived: Arrived,
    /// What the hub monitor's confirmation must confirm, once both shares
    /// have crossed.
    confirmed: Option<Confirmed>,
    pub(crate) outcome: PairingRun,
}

impl RelayRun {
    /// A run under `seat` that must end by `deadline`.
    pub(crate) fn new(seat: Seat, transcript: Transcript, deadline: Time) -> Self {
        Self {
            seat,
            transcript,
            arrived: Arrived {
                deadline,
                bytes: Vec::new(),
            },
            confirmed: None,
            outcome: PairingRun::Pending,
        }
    }

    /// The deadline of the whole run.
    pub(crate) fn deadline(&self) -> Time {
        self.arrived.deadline
    }

    pub(crate) fn step(
        &mut self,
        now: Time,
        input: Input<'_>,
        randomness: &mut dyn Randomness,
    ) -> Output {
        if self.outcome != PairingRun::Pending {
            return Output::default();
        }
        let going = self.arrived.take(now, input) && self.seat.live(now);
        let sent = going.then(|| self.advance(now, randomness));
        concluded(&self.outcome, &self.arrived, now, sent.flatten())
            .unwrap_or_else(|| self.fail(now))
    }

    /// Closes without a byte: the run failed, and counts once the relay's
    /// share has been sent.
    fn fail(&mut self, now: Time) -> Output {
        self.seat.failed(now);
        self.outcome = PairingRun::Failed {
            counted: self.seat.counted(),
        };
        closing(Vec::new())
    }

    /// Reads what has arrived and gives the bytes to send, or nothing when
    /// the run has failed.
    fn advance(&mut self, now: Time, randomness: &mut dyn Randomness) -> Option<Vec<u8>> {
        let mut sent = Vec::new();
        if self.read_share(&mut sent, randomness)? {
            let confirmation = self.arrived.message(HUB_CONFIRMATION_SIZES);
            read_message(confirmation, &mut sent, |body| self.confirm(now, &body))?;
        }
        Some(sent)
    }

    /// Reads the hub monitor's share, unless it has been read, adding the
    /// relay's own to `sent`. Whether the run reads on, or nothing when it
    /// has failed.
    fn read_share(&mut self, sent: &mut Vec<u8>, randomness: &mut dyn Randomness) -> Option<bool> {
        if self.confirmed.is_some() {
            return Some(true);
        }
        let share = self.arrived.message(SHARE_SIZES);
        read_message(share, sent, |share| self.answer(&share, randomness))
    }

    /// Answers the hub monitor's share with the relay's own. From here the
    /// run counts as an attempt unless it succeeds.
    fn answer(&mut self, hub_share: &[u8], randomness: &mut dyn Randomness) -> Option<Vec<u8>> {
        let (relay_share, key) = exchange(&self.seat.pin, &self.transcript, |inputs| {
            cpace::respond(inputs, hub_share, randomness)
        })?;
        self.seat.count();
        self.confirmed = Some(Confirmed {
            key,
            transcript: self.transcript.clone(),
            hub_share: hub_share.try_into().ok()?,
            relay_share,
        });
        Some(share_message(&relay_share))
    }

    /// Checks the hub monitor's confirmation and opens its box before
    /// anything is sent. On success the invitation is consumed and the
    /// relay's own confirmation is the answer; a relay that remembers as
    /// many hub monitors as it can answers so, and keeps its invitation.
    fn confirm(&mut self, now: Time, body: &[u8]) -> Option<Vec<u8>> {
        let confirmed = self.confirmed.as_ref()?;
        let hub = Introduction::decode(&confirmed.open(Sender::Hub, body)?)?;
        let answer = self.seat.pair(now, &hub)?;
        let message = confirmed.message(Sender::Relay, &answer.boxed(&self.seat.relay));
        self.outcome = match answer {
            Answer::Paired => PairingRun::Paired(hub),
            Answer::Full => PairingRun::Full,
        };
        Some(message)
    }
}
