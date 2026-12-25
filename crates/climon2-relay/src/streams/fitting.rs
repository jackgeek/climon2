//! What a stream's client may deliver in one record (#2203). An Event goes
//! to the hub monitor whole or not at all: the hub monitor accepts records
//! only up to the ceiling its Hello stated, and the relay sends one only
//! when the stream's credit covers it, which is never more than its first
//! credit. So each client is made to split what can be split, a Display's
//! bytes and a pulled copy's, into records that fit both.
use climon2_core::native::Limits;
use climon2_link::{
    RelayStream,
    client::{Clipboard, Data, Event},
};

/// `limits` for the client of a stream whose Events may be at most `most`
/// bytes long as records: the lesser of the hub monitor's ceiling and the
/// stream's first credit. Neither is ever under 16,384 bytes.
pub(super) fn fitted(limits: Limits, most: u32) -> Limits {
    let bytes = most.saturating_sub(framing()).max(1);
    Limits {
        chunk_bytes: limits.chunk_bytes.min(bytes),
        ..limits
    }
}

/// The most an Event adds to the bytes it carries: a Clipboard's framing,
/// which is longer than a Display's.
fn framing() -> u32 {
    let empty = Event {
        generation: 0,
        data: Data::Clipboard(Clipboard {
            kind: 0,
            number: 0,
            size: 0,
            bytes: Vec::new(),
        }),
    };
    RelayStream::Event(empty).length() as u32
}

#[cfg(test)]
mod tests {
    use super::*;
    use climon2_core::config::RelayLimits;
    use climon2_link::client::{Barrier, Display};

    fn defaults() -> Limits {
        RelayLimits::default().library()
    }

    fn length(data: Data) -> usize {
        let event = Event {
            generation: u64::MAX,
            data,
        };
        RelayStream::Event(event).length()
    }

    /// At the least ceiling and credit a link allows, the largest Clipboard
    /// a client delivers is as long as fits, and the largest Display fits.
    #[test]
    fn the_largest_records_a_client_splits_to_fit_the_least_a_link_allows() {
        let bytes = vec![b'x'; fitted(defaults(), 16_384).chunk_bytes as usize];
        let copied = Data::Clipboard(Clipboard {
            kind: u32::MAX,
            number: u64::MAX,
            size: u64::MAX,
            bytes: bytes.clone(),
        });
        assert_eq!(length(copied), 16_384);
        let authority = Barrier {
            period: u64::MAX,
            restoration_id: u64::MAX,
        };
        assert!(length(Data::Display(Display { authority, bytes })) <= 16_384);
    }

    /// The default limits of both ends meet with nothing cut, and a
    /// relay's own lesser chunk stands.
    #[test]
    fn a_chunk_that_fits_is_left_alone() {
        assert_eq!(fitted(defaults(), 1_048_576).chunk_bytes, 65_536);
        let small = Limits {
            chunk_bytes: 1024,
            ..defaults()
        };
        assert_eq!(fitted(small, 16_384).chunk_bytes, 1024);
    }
}
