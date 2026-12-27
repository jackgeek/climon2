//! One link connection, driven until it ends: what the relay sends goes
//! to the monitor and the session streams, and the store's snapshot may
//! withdraw it (#762, #775, #782).
use super::*;

impl Linking {
    /// One link connection to `relay` over `stream`, driven until it
    /// ends. One the relay answered ends the pass with how it ended and
    /// how long it was linked; one it did not is a candidate that failed,
    /// which leaves its ending when something unproven answered (#2399).
    /// One the store withdrew, with a Close or without, ends the pass with
    /// nothing: the next turn reads the record that withdrew it, and the
    /// "disconnected" and "forgotten" endings are never reported (#775,
    /// item 6).
    pub(super) fn link(&self, relay: &Relay, stream: LinkStream) -> Tried {
        let own = StaticKey::from_private(*relay.private_key.expose());
        let name = display_name(&host_name::get().unwrap_or_default());
        let hello = self.greeting.hello(&name);
        let mut end = HubEnd::dialling(Revisions::published(), own, self.relay, hello);
        let mut linked = None;
        let mut wire = Wire {
            stream,
            clock: &*self.clock,
            base: self.base,
            sent: 0,
            received: 0,
        };
        let working = || Time::since_start(self.clock.now().saturating_duration_since(self.base));
        let doing = Doing::new(&working, "dialling");
        let withdrawal = Cell::new(None);
        self.contradicted.set(false);
        let between = |end: &mut HubEnd| {
            let (next, withdrawn) = self.between(end, relay, &mut linked, &doing);
            withdrawal.set(withdrawal.get().or(withdrawn));
            Ok(next)
        };
        let mut noted = Noted::new(&mut wire, &doing);
        let _ = drive(&mut end, &mut noted, &mut System, between);
        let cause = noted.cause().to_owned();
        if linked.is_some() {
            // `ready` does nothing while linked: not for the wait after
            // the link either (#2400).
            self.said_ready(Ready::take);
        }
        let ending = redial::ended(end.opening(), end.link());
        let Some(withdrawn) = withdrawal.get() else {
            let ended = self.ended(relay, &end, linked, &wire, &cause);
            return redial::tried(redial::answered(end.opening(), end.link()), ended);
        };
        // A withdrawn connection that ended with no Close was left.
        if ending == redial::LOST {
            self.dropped(relay, linked, &wire, withdrawn);
        } else {
            self.ended(relay, &end, linked, &wire, &cause);
        }
        Tried::Break(None)
    }

    /// Between two steps of the link: its establishment and what the
    /// relay advertised go to the monitor, the session streams' records
    /// both ways, and a stopping monitor, a thread told to end, or a
    /// snapshot that withdrew the relay, ends it: what the link does
    /// next, and why the store withdrew it when that ends it now.
    pub(super) fn between(
        &self,
        end: &mut HubEnd,
        relay: &Relay,
        linked: &mut Option<Linked>,
        doing: &Doing<'_>,
    ) -> (Next, Option<Withdrawn>) {
        #[cfg(feature = "test-hooks")]
        crate::hooks::link_kept(end.quiet());
        doing.turn("recording the link");
        lapsed(end, relay, doing);
        self.established(end, relay, linked);
        doing.turn("serving session streams");
        let sent = self.heard(end, relay, linked);
        doing.turn("following the pairing store");
        let withdrawn = self.withdrawn(relay);
        self.contradicts(relay, withdrawn, linked.is_some());
        let Some((leave, withdrawn)) = self.depart(withdrawn, linked.is_some()) else {
            let next = if sent { Next::Step } else { Next::Wait };
            return (next, None);
        };
        (closed_or_dropped(end, leave), withdrawn)
    }

    /// The record says the relay forgot the home, as `withdrawn` says,
    /// while the link to `relay` is `established`: the link is kept, as
    /// only the relay's Close ends it, and the log warns of it once
    /// (#782).
    pub(super) fn contradicts(
        &self,
        relay: &Relay,
        withdrawn: Option<Withdrawn>,
        established: bool,
    ) {
        let marked = established && withdrawn == Some(Withdrawn::NotPaired);
        if marked && !self.contradicted.replace(true) {
            tracing::warn!(
                relay = relay.name,
                "relay link kept, though the record says the relay forgot this home"
            );
        }
    }

    /// The connection's departure, as [`Linking::departure`] gives it,
    /// with the monitor told at once when it begins a wait for a
    /// reconnect or a new pairing: a reconnect stored before the next
    /// turn reads the record would otherwise leave the wait untold, and
    /// the monitor would show the link as it last was while the relay is
    /// dialled again (#817).
    pub(super) fn depart(
        &self,
        withdrawn: Option<Withdrawn>,
        established: bool,
    ) -> Option<(Leave, Option<Withdrawn>)> {
        let departure = self.departure(withdrawn, established);
        if departure.is_some_and(|(_, why)| why.is_some_and(Withdrawn::waits)) {
            self.waiting_for();
        }
        departure
    }

    /// How the connection, `established` or not yet, must be left now,
    /// if it must: the monitor is stopping, the roster told the thread to
    /// end, which it does only for a relay it no longer remembers, or the
    /// store withdrew the relay as `withdrawn` says, which is then given
    /// too.
    pub(super) fn departure(
        &self,
        withdrawn: Option<Withdrawn>,
        established: bool,
    ) -> Option<(Leave, Option<Withdrawn>)> {
        if self.stopping() {
            return Some((Leave::Close(HubClose::Stopped), None));
        }
        let ending = self.ending.load(Ordering::Relaxed);
        let withdrawn = withdrawn.or(ending.then_some(Withdrawn::Forgotten));
        let leave = withdrawn?.leave(established)?;
        Some((leave, withdrawn))
    }

    /// What the relay advertised since the last step goes to the monitor;
    /// what the relay sent on
    /// session streams goes to them, and what they have to send goes
    /// out. Whether anything was given to send.
    pub(super) fn heard(
        &self,
        end: &mut HubEnd,
        relay: &Relay,
        linked: &mut Option<Linked>,
    ) -> bool {
        let Some(Linked {
            connection,
            ref mut counters,
            ..
        }) = *linked
        else {
            return false;
        };
        for record in end.records() {
            self.record(connection, record, counters);
        }
        // A stream whose records broke a rule only the hub monitor checks,
        // the annotations limits (#862), ends as any stream violation.
        for stream in self.relayed.violations() {
            end.violate(stream);
        }
        // The link code has closed each stream the relay broke a rule of,
        // and sends nothing more on it; its Stream ended, or Stream
        // refused, still ends it here. Each is logged (R14).
        counters.violated(&relay.name, &end.violations());
        self.send(end, counters)
    }

    /// The link to the relay the user calls `name` is established,
    /// once: the monitor hears of it, and the log records it with the
    /// release the relay stated, as hostile text (V14, R16).
    pub(super) fn established(&self, end: &HubEnd, relay: &Relay, linked: &mut Option<Linked>) {
        let (None, Link::Established(peer)) = (*linked, end.link()) else {
            return;
        };
        *linked = Some(Linked {
            connection: self.relayed.established(&peer.shared),
            at: self.clock.now(),
            counters: Counters::default(),
        });
        let release = display_name(peer.hello.release());
        let revision = match end.opening() {
            Opening::Opened(opened) => Some(opened.revision),
            _ => None,
        };
        let dials = self.dials.replace(0);
        self.failed.set(false);
        tracing::info!(relay = relay.name, release, revision, dials, "relay linked");
        let at = self.clock.wall().duration_since(UNIX_EPOCH);
        let at = at.unwrap_or_default().as_secs();
        self.linked_at(relay, at);
        self.tell(Heard::Linked {
            relay: self.relay,
            release,
            reached: self.reached.borrow().clone(),
        });
    }

    /// What the relay sent goes to the monitor, or to its stream.
    pub(super) fn record(&self, connection: u64, record: RelayRecord, counters: &mut Counters) {
        match record {
            RelayRecord::Advertisement(advertisement) => {
                self.relayed.advertised(&advertisement);
                self.tell(Heard::Advertised(self.relay, advertisement));
            }
            RelayRecord::Stream { stream, record } => {
                counters.heard(&record);
                self.relayed.heard(connection, stream, record);
            }
        }
    }

    /// Sends what the session streams have to send; whether there was
    /// anything.
    pub(super) fn send(&self, end: &mut HubEnd, counters: &mut Counters) -> bool {
        let outgoing = self.relayed.outgoing();
        for record in &outgoing {
            counters.sent(record);
            if let Err(refused) = end.send(record) {
                tracing::warn!(
                    ?refused,
                    stream = record.stream,
                    "session stream record not sent"
                );
            }
        }
        !outgoing.is_empty()
    }
}

/// Records each silence of the link to `relay` that `end` holds that was
/// too long, with what its thread was `doing`: DEBUG, once for each (#740).
fn lapsed(end: &mut HubEnd, relay: &Relay, doing: &Doing<'_>) {
    for lapse in end.lapses() {
        let lapsed = doing.lapsed(lapse);
        tracing::debug!(
            relay = relay.name,
            gap_ms = lapsed.gap_ms,
            doing = lapsed.doing,
            took_ms = lapsed.took_ms,
            "relay {}",
            lapsed.what
        );
    }
}

/// Leaves the connection `end` holds as `leave` says, with a Close or
/// by dropping it: what it does next. A Close that cannot be sent yet
/// drops the connection.
fn closed_or_dropped(end: &mut HubEnd, leave: Leave) -> Next {
    match leave {
        Leave::Close(reason) if end.close(reason).is_ok() => Next::Step,
        _ => Next::Stop,
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{linking, waiting};
    use super::*;
    use crate::remote::tests::Still;
    use climon2_link::{End, Input, Introduction, Invitations, RelayEnd};

    const START: Time = Time::since_start(Duration::ZERO);

    /// The hub monitor's end of an established link to a relay that
    /// remembers it, both stepped at [`START`].
    fn linked() -> HubEnd {
        let (own, identity) = ([4; 32], [3; 32]);
        let (own, identity) = (
            StaticKey::from_private(own),
            StaticKey::from_private(identity),
        );
        let hello = || climon2_link::Hello::new("9.9.9", "buildbox", 1 << 20).unwrap();
        let introduction = Introduction::new(*identity.public().as_bytes(), "buildbox").unwrap();
        let revisions = Revisions::published;
        let relay = RelayEnd::new(revisions(), Invitations::new(introduction));
        let mut relay = relay.linking(identity.clone(), vec![own.public()], hello());
        let mut hub = HubEnd::dialling(revisions(), own, identity.public(), hello());
        let mut to_hub = Vec::new();
        while !matches!(hub.link(), Link::Established(_)) {
            let said = hub.step(START, Input::Bytes(&to_hub), &mut System);
            assert!(!said.close, "{:?}", hub.link());
            to_hub = relay
                .step(START, Input::Bytes(&said.bytes), &mut System)
                .bytes;
        }
        hub
    }

    /// #740: a link the hub monitor's own thread silenced leaves one DEBUG
    /// record, with how long nothing was sent and what the thread did
    /// meanwhile; its later steps leave none.
    #[test]
    fn a_silence_is_recorded_once_with_what_the_thread_was_doing() {
        let (mut linking, _heard, _directory) = linking();
        let still = Still::new();
        linking.clock = Arc::clone(&still) as super::super::super::LinkClock;
        let relay = waiting(false, false);
        linking.snapshots.publish(vec![relay.clone()]);
        let began = linking.clock.now();
        let working = || Time::since_start(linking.clock.now().duration_since(began));
        let doing = Doing::new(&working, "dialling");
        let (mut hub, mut up) = (linked(), None);
        let log = crate::tests::logged(|| {
            linking.between(&mut hub, &relay, &mut up, &doing);
            doing.turn("sending");
            still.advance(Duration::from_secs(7));
            doing.turn("waiting for bytes");
            for _ in 0..3 {
                hub.step(working(), Input::Tick, &mut System);
                linking.between(&mut hub, &relay, &mut up, &doing);
            }
        });
        let silent: Vec<_> = log
            .lines()
            .filter(|line| line.contains("keepalive"))
            .collect();
        let [silent] = silent[..] else {
            panic!("one record of one silence: {log}");
        };
        let said = "relay link sent nothing for longer than the keepalive interval \
                    relay=\"buildbox\" gap_ms=7000 doing=\"sending\" took_ms=7000";
        assert!(silent.contains("DEBUG"), "{silent}");
        assert!(silent.ends_with(said), "{silent}");
    }
}
