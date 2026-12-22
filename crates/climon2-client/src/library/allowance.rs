//! How an instance's event allowance is shared (#93, #99, #1227, #1267).
//! Queued and delivered records and the outcomes that accepted requests still
//! await use one allowance, `event_records` and `event_bytes`, and two parts
//! of it are kept for what must not wait behind output:
//!
//! - the progress reserve, for protected progress;
//! - room for the outcomes of `operations` requests, which no record may
//!   take, so that output the caller has not drained yet never makes
//!   `submit` refuse a request.
//!
//! The outcomes' room is kept only as far as the largest record still fits
//! beside it: under limits too small for both, waiting output leaves room
//! for fewer requests, but can always go on.
//!
//! No limits may leave a record that can never fit (#1267), since the
//! library reads nothing while one waits. So one outcome and one record of
//! metadata always fit side by side: where the limits hold too little for
//! both, first the progress reserve gives way, then the largest metadata
//! record. A request is accepted only while such a record still fits beside
//! every outcome, and a larger record is cut to the room there is.

use super::records::{CHARGE, Event};
use climon2_core::native;

/// An amount of the event allowance: records, and the bytes they are
/// charged.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Load {
    pub(super) records: u64,
    pub(super) bytes: u64,
}

impl Load {
    /// One record that owns `payload` bytes.
    pub(super) fn record(payload: u64) -> Self {
        Self {
            records: 1,
            bytes: CHARGE + payload,
        }
    }

    fn each(self, other: Self, combine: fn(u64, u64) -> u64) -> Self {
        Self {
            records: combine(self.records, other.records),
            bytes: combine(self.bytes, other.bytes),
        }
    }

    pub(super) fn plus(self, other: Self) -> Self {
        self.each(other, u64::saturating_add)
    }

    /// What is left of it without `other`, at least nothing.
    pub(super) fn less(self, other: Self) -> Self {
        self.each(other, u64::saturating_sub)
    }

    fn times(self, count: u64) -> Self {
        let count = Self {
            records: count,
            bytes: count,
        };
        self.each(count, u64::saturating_mul)
    }

    fn least(self, other: Self) -> Self {
        self.each(other, u64::min)
    }

    fn most(self, other: Self) -> Self {
        self.each(other, u64::max)
    }

    fn within(self, limit: Self) -> bool {
        self.records <= limit.records && self.bytes <= limit.bytes
    }
}

/// What the records queued and delivered hold of the event allowance.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct Held {
    pub(super) total: Load,
    /// The part of the total that is protected progress.
    pub(super) progress: Load,
}

impl Held {
    pub(super) fn with(self, event: &Event) -> Self {
        Self {
            total: self.total.plus(event.load()),
            progress: self.progress.plus(event.progress()),
        }
    }
}

/// An instance's event allowance, from its limits.
pub(super) struct Allowance {
    all: Load,
    /// The progress reserve, inside `all`.
    progress: Load,
    /// What one request reserves for its outcome, which is also the largest
    /// record of metadata: a record's charge and the largest frame the
    /// daemon may send it in, whose size its payload never exceeds.
    outcome: Load,
    /// The room kept for outcomes, inside `all` and outside the progress
    /// reserve.
    outcomes: Load,
}

impl Allowance {
    /// The allowance of `limits`, whose progress reserve create keeps
    /// smaller than its event allowance, so it holds at least two records.
    pub(super) fn new(limits: &native::Limits) -> Self {
        let all = Load {
            records: limits.event_records.into(),
            bytes: limits.event_bytes,
        };
        let progress = Load {
            records: limits.progress_records.into(),
            bytes: limits.progress_bytes,
        };
        let half = (all.bytes / 2).saturating_sub(CHARGE);
        let outcome = Load::record(half.min(limits.metadata_record_bytes.into()));
        let beside = all.less(progress).less(largest(limits));
        Self {
            all,
            progress: progress.least(all.less(outcome.times(2))),
            outcome,
            outcomes: outcome.times(limits.operations.into()).least(beside),
        }
    }

    /// The most bytes a daemon's frame may have, but a Display's or a
    /// Clipboard's: `metadata_record_bytes`, or less where the allowance
    /// could not hold one beside an outcome.
    pub(super) fn metadata(&self) -> u64 {
        self.outcome.bytes - CHARGE
    }

    /// The most bytes a record may own to fit, once nothing is held, beside
    /// the outcomes of the requests `outstanding`.
    pub(super) fn largest(&self, outstanding: u32) -> u64 {
        let outcomes = self.reserved(outstanding).most(self.outcomes);
        let room = self.all.less(self.progress).less(outcomes);
        room.bytes.saturating_sub(CHARGE)
    }

    /// Whether the outcome of one more request fits beside what is `held`
    /// and the outcomes of the requests `outstanding`, and leaves room for a
    /// record of metadata once nothing is held: the outcomes come only after
    /// the records the daemon sent before them (#1267).
    pub(super) fn admits_request(&self, held: Held, outstanding: u32) -> bool {
        let reserved = self.reserved(outstanding).plus(self.outcome);
        let next = reserved.plus(self.outcome);
        self.fits(held, reserved) && self.fits(Held::default(), next)
    }

    /// Whether `event` fits beside what is `held` and the outcomes of the
    /// requests `outstanding`: in what the progress reserve has left, or
    /// outside it and the room kept for outcomes.
    pub(super) fn admits_event(&self, held: Held, outstanding: u32, event: &Event) -> bool {
        let held = held.with(event);
        let reserved = self.reserved(outstanding);
        let protected = event.progress() != Load::default();
        if protected && held.progress.within(self.progress) {
            return self.fits(held, reserved);
        }
        self.fits(held, reserved.most(self.outcomes))
    }

    fn reserved(&self, outstanding: u32) -> Load {
        self.outcome.times(outstanding.into())
    }

    /// Whether the allowance holds what is `held` and `reserved` for
    /// outcomes, beside whatever of the progress reserve is unused.
    fn fits(&self, held: Held, reserved: Load) -> bool {
        let progress = held.progress.most(self.progress);
        let other = held.total.less(held.progress);
        other.plus(reserved).plus(progress).within(self.all)
    }
}

/// The largest record the limits ask for: a Display, or a pulled copy's
/// bytes, of `chunk_bytes`, or one of at most `metadata_record_bytes`.
fn largest(limits: &native::Limits) -> Load {
    let chunk = limits.chunk_bytes.max(limits.metadata_record_bytes);
    Load::record(chunk.into())
}

#[cfg(test)]
mod tests {
    use super::{
        super::{
            failure::{CANCELLED, Fault},
            records::{Content, Copied, Metadata, Presentation, Report, Response, Screen, Title},
        },
        *,
    };
    use climon2_core::{
        config,
        wire::{AuthorityIds, Counter},
    };
    use serde_json::{Value, json};

    /// A request's outcome at the default `metadata_record_bytes`.
    const OUTCOME: u64 = CHARGE + 16_384;

    /// Ordinary work that owns `payload` bytes, as a Display does.
    fn output(payload: usize) -> Event {
        Event::Metadata(Metadata::Title(Title::Value("x".repeat(payload).into())))
    }

    /// Protected progress, which owns `payload` bytes.
    fn progress(payload: usize) -> Event {
        let message = "x".repeat(payload);
        Event::Diagnostic(Fault::composed("timeout", message))
    }

    fn outcome() -> Event {
        Event::Response(Response::rejected(1, CANCELLED))
    }

    fn defaults() -> native::Limits {
        config::Limits::default().library()
    }

    /// What is held once as many `event`s as the allowance admits beside
    /// `outstanding` requests joined `held`.
    fn filled(allowance: &Allowance, mut held: Held, outstanding: u32, event: &Event) -> Held {
        while allowance.admits_event(held, outstanding, event) {
            held = held.with(event);
        }
        held
    }

    /// How many requests are admitted in a row beside what is `held`.
    fn requests(allowance: &Allowance, held: Held) -> u32 {
        let mut outstanding = 0;
        while allowance.admits_request(held, outstanding) {
            outstanding += 1;
        }
        outstanding
    }

    /// LIM-02 (#1227): at the default limits output fills 976 records, or
    /// 716,032 bytes to the byte, and no more, whether or not requests are
    /// outstanding; every request `operations` allows is still admitted
    /// beside it, and none past that.
    #[test]
    fn output_leaves_room_for_the_outcome_of_every_operation() {
        let allowance = Allowance::new(&defaults());
        for outstanding in [0, 16] {
            let held = filled(&allowance, Held::default(), outstanding, &output(1));
            assert_eq!(held.total.records, 976);
            assert_eq!(held.progress, Load::default());
            assert_eq!(requests(&allowance, held), 16);

            let long = output(65_520);
            let held = filled(&allowance, Held::default(), outstanding, &long);
            assert_eq!(held.total.records, 10);
            let rest = (716_032 - held.total.bytes - CHARGE) as usize;
            assert!(!allowance.admits_event(held, outstanding, &output(rest + 1)));
            assert!(allowance.admits_event(held, outstanding, &output(rest)));
            let held = held.with(&output(rest));
            assert_eq!(held.total.bytes, 716_032);
            assert_eq!(requests(&allowance, held), 16);
        }
    }

    /// LIM-02 (#99, #1227): beside output that fills its room and every
    /// request outstanding, protected progress still fits its own reserve,
    /// 32 records or 65,536 bytes, and takes nothing from the requests;
    /// past the reserve it may use room output left, never the outcomes'.
    #[test]
    fn protected_progress_fills_its_reserve_before_any_other_room() {
        let allowance = Allowance::new(&defaults());
        let full = filled(&allowance, Held::default(), 0, &output(1));
        let beside = filled(&allowance, full, 16, &progress(0));
        assert_eq!(beside.progress.records, 32);
        assert_eq!(requests(&allowance, beside), 16);
        assert_eq!(filled(&allowance, beside, 0, &progress(0)), beside);

        let alone = filled(&allowance, Held::default(), 0, &progress(0));
        assert_eq!(alone.progress, alone.total);
        assert_eq!(alone.total.records, 1024 - 16);
        assert_eq!(requests(&allowance, alone), 16);

        let long = filled(&allowance, Held::default(), 0, &output(65_520));
        let rest = 716_032 - long.total.bytes - CHARGE;
        let full = long.with(&output(rest as usize));
        let quarter = progress(65_536 / 4 - CHARGE as usize);
        let beside = filled(&allowance, full, 16, &quarter);
        assert_eq!(beside.progress.records, 4);
        assert_eq!(beside.progress.bytes, 65_536);
        assert_eq!(requests(&allowance, beside), 16);
    }

    /// The session's annotations: the initial record, or a change as a
    /// stream makes one (#607).
    fn annotations(initial: bool) -> Event {
        let value = climon2_core::wire::Annotations::default();
        let content = if initial {
            Content::Annotations { initial, value }
        } else {
            Content::changed(value)
        };
        Event::Metadata(Metadata::Report(Report::Content(content)))
    }

    /// LIM-02 (#99, #607): the initial annotations complete the barrier, so
    /// they are protected progress and still fit beside output that fills
    /// its room; a later change is ordinary work and waits for room.
    #[test]
    fn the_initial_annotations_are_progress_and_a_change_is_ordinary() {
        let allowance = Allowance::new(&defaults());
        let full = filled(&allowance, Held::default(), 0, &output(1));
        assert!(allowance.admits_event(full, 0, &annotations(true)));
        assert!(!allowance.admits_event(full, 0, &annotations(false)));
    }

    /// LIM-02 (#1227): an outcome that waits to be drained holds no more
    /// than its request reserved, and nothing of the progress reserve:
    /// beside a full queue each takes one record of the outcomes' room, and
    /// with output gone, requests use the room it left, but for one record's
    /// (#1267).
    #[test]
    fn an_outcome_waits_in_the_room_its_request_reserved() {
        let allowance = Allowance::new(&defaults());
        let full = filled(&allowance, Held::default(), 0, &output(1));
        let held = (0..3).fold(full, |held, _| held.with(&outcome()));
        assert_eq!(held.progress, Load::default());
        assert_eq!(requests(&allowance, held), 13);
        assert!(!allowance.admits_event(held, 0, &output(1)));
        assert!(allowance.admits_event(held, 13, &progress(0)));
        let most = (1_048_576 - 65_536) / OUTCOME - 1;
        assert_eq!(u64::from(requests(&allowance, Held::default())), most);
    }

    /// LIM-02 (#1227): under limits too small for the largest record and
    /// every outcome, the largest record still fits an empty queue, to the
    /// byte, whichever of `chunk_bytes` and `metadata_record_bytes` sets
    /// its size, and what it leaves is kept for outcomes. No copy sets it:
    /// a pulled copy's bytes are cut to `chunk_bytes` (ADR 0023).
    #[test]
    fn small_limits_keep_room_for_the_largest_record_first() {
        let small = |chunk_bytes, metadata_record_bytes, drain_payload_bytes| native::Limits {
            chunk_bytes,
            metadata_record_bytes,
            drain_payload_bytes,
            ..defaults()
        };
        for (limits, payload) in [
            (small(3000, 100, 3000), 3000),
            (small(100, 3000, 3000), 3000),
            (small(3000, 3000, 100), 3000),
            (small(100, 100, 1 << 20), 100),
        ] {
            let outcome = CHARGE + u64::from(limits.metadata_record_bytes);
            let largest = CHARGE + payload as u64;
            let allowance = Allowance::new(&native::Limits {
                event_bytes: 10 + largest + 2 * outcome,
                progress_bytes: 10,
                ..limits
            });
            let empty = Held::default();
            assert!(allowance.admits_event(empty, 0, &output(payload)));
            assert!(!allowance.admits_event(empty, 0, &output(payload + 1)));
            let held = empty.with(&output(payload));
            assert_eq!(requests(&allowance, held), 2, "{payload}");
        }
        let allowance = Allowance::new(&native::Limits {
            event_records: 4,
            progress_records: 1,
            ..defaults()
        });
        let held = filled(&allowance, Held::default(), 0, &output(1));
        assert_eq!(held.total.records, 1);
        assert_eq!(requests(&allowance, held), 2);
        // Nothing held, the record still keeps its room (#1267).
        assert_eq!(requests(&allowance, Held::default()), 2);
        assert!(allowance.admits_event(Held::default(), 2, &output(1)));
        assert!(!allowance.admits_event(Held::default(), 3, &output(1)));
    }

    /// The client library's limits from a `monitor.limits` section, and from
    /// the same `relay.limits`, which must agree but for `client_bytes`.
    fn configured(section: &Value) -> native::Limits {
        let monitor: config::Limits = serde_json::from_value(section.clone()).unwrap();
        let relay: config::RelayLimits = serde_json::from_value(section.clone()).unwrap();
        let relayed = Allowance::new(&relay.library());
        let allowance = Allowance::new(&monitor.library());
        for outstanding in 0..20 {
            assert_eq!(
                relayed.largest(outstanding),
                allowance.largest(outstanding),
                "{section}"
            );
        }
        monitor.library()
    }

    /// LIM-02 (#1267): whatever limits `config.toml` accepts, beside every
    /// number of requests that may be outstanding, and once nothing is held,
    /// the largest record of each kind the library then queues fits: a
    /// Display or a copy cut to `largest`, and ordinary or protected
    /// metadata of `metadata` bytes. The first request is always accepted.
    #[test]
    fn the_largest_record_fits_under_every_limit_the_file_accepts() {
        for (queues, chunk, metadata) in [
            (json!({}), 65_536, 16_384),
            // The chunk, then the metadata record, fills all that the
            // progress reserve leaves.
            (
                json!({ "event_bytes": 131_072, "progress_bytes": 65_536 }),
                65_536,
                16_384,
            ),
            (
                json!({ "event_bytes": 32_768, "progress_bytes": 16_384 }),
                16_384,
                16_384,
            ),
            // The least a link allows in `event_bytes`.
            (
                json!({ "event_bytes": 16_384, "progress_bytes": 16_383 }),
                1,
                1,
            ),
            (
                json!({ "event_bytes": 16_384, "progress_bytes": 8192 }),
                8192,
                8192,
            ),
            // The least records.
            (
                json!({ "event_records": 2, "progress_records": 1 }),
                65_536,
                16_384,
            ),
        ] {
            let limits = configured(&json!({
                "queues": queues,
                "transfer": { "chunk_bytes": chunk },
                "payload": { "metadata_record_bytes": metadata },
            }));
            let allowance = Allowance::new(&limits);
            let empty = Held::default();
            let most = requests(&allowance, empty).min(limits.operations);
            assert!(most > 0, "{queues}");
            for outstanding in 0..=most {
                let fits = |event| allowance.admits_event(empty, outstanding, &event);
                let largest = allowance.largest(outstanding) as usize;
                let whole = allowance.metadata() as usize;
                assert!(largest >= whole, "{queues} {outstanding}");
                assert!(whole > 0, "{queues}");
                assert!(fits(output(largest)), "{queues} {outstanding}");
                assert!(!fits(output(largest + 1)), "{queues} {outstanding}");
                assert!(fits(output(whole)), "{queues} {outstanding}");
                assert!(fits(progress(whole)), "{queues} {outstanding}");
            }
        }
    }

    /// #1267, ADR 0023: a Display larger than the room is split in order
    /// under its authority, a pulled copy's bytes are split in order the
    /// same way, and whatever fits, to the byte, stays whole. A notice owns
    /// no bytes to split.
    #[test]
    fn a_record_is_cut_to_the_room_there_is() {
        let one = Counter::new(1).unwrap();
        let ids = AuthorityIds {
            period: one,
            restoration_id: one,
        };
        let display = |bytes: &[u8]| {
            Event::Presentation(Presentation::Screen(Screen::Display(ids, bytes.into())))
        };
        assert_eq!(display(b"abcde").fitted(5), [display(b"abcde")]);
        let parts = [display(b"ab"), display(b"cd"), display(b"e")];
        assert_eq!(display(b"abcde").fitted(2), parts);

        let report = |copied: Copied| {
            Event::Metadata(Metadata::Report(Report::Content(Content::Clipboard(
                copied,
            ))))
        };
        let copy = |bytes: &[u8]| report(Copied::Chunk(bytes.into()));
        assert_eq!(copy(b"abc").fitted(3), [copy(b"abc")]);
        assert_eq!(copy(b"abc").fitted(2), [copy(b"ab"), copy(b"c")]);
        assert_eq!(report(Copied::End).fitted(1), [report(Copied::End)]);
    }

    /// LIM-02 (#1267): the sizes the allowance gives records, by hand. At
    /// the default limits nothing is cut: a record may own far more than any
    /// setting allows. A chunk as large as all the progress reserve leaves
    /// is cut by the 304 bytes a record costs, and by each outcome
    /// outstanding. Only when two metadata records do not fit side by side
    /// is the largest of them less than its setting.
    #[test]
    fn only_limits_too_small_for_a_record_cut_it() {
        let sized = |event_bytes, progress_bytes, metadata_record_bytes| {
            Allowance::new(&native::Limits {
                event_bytes,
                progress_bytes,
                metadata_record_bytes,
                ..defaults()
            })
        };
        let normal = Allowance::new(&defaults());
        assert_eq!(normal.metadata(), 16_384);
        assert_eq!(normal.largest(0), 716_032 - CHARGE);
        assert_eq!(normal.largest(16), 716_032 - CHARGE);

        let chunk = sized(131_072, 65_536, 16_384);
        assert_eq!(chunk.metadata(), 16_384);
        assert_eq!(chunk.largest(0), 65_232);
        assert_eq!(chunk.largest(1), 65_232 - OUTCOME);
        assert_eq!(chunk.largest(2), 65_232 - 2 * OUTCOME);
        assert_eq!(requests(&chunk, Held::default()), 2);

        let two = 2 * OUTCOME;
        assert_eq!(sized(two, 16_384, 16_384).metadata(), 16_384);
        assert_eq!(sized(two - 2, 16_384, 16_384).metadata(), 16_383);
        // The progress reserve gives way only below two such records.
        let reserve = |event_bytes| sized(event_bytes, 20_000, 16_384).progress.bytes;
        assert_eq!(reserve(two + 20_001), 20_000);
        assert_eq!(reserve(two + 20_000), 20_000);
        assert_eq!(reserve(two + 19_999), 19_999);
        assert_eq!(reserve(two), 0);
    }
}
