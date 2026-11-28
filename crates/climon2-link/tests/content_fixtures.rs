//! Content fixtures at the Link layer (#518; STR-03, ONE-04): every record a
//! content fixture holds is a record the link code reads and writes byte
//! for byte, and crosses a link in units of at most 16,384 bytes, each one
//! fragment of one record. This file runs in every platform's test job.

mod samples;
mod support;
mod wire;

use climon2_link::{HubRecord, RelayRecord};
use samples::{
    advertise, from_hub, from_relay, open_stream, open_stream_record, session, session_record,
    stream_opened, stream_opened_record,
};

/// A record's plaintext is the stream it crosses on and its bytes, tag
/// included, as the record pages give them; those bytes read back as the
/// record, and nothing else does.
#[test]
fn a_record_is_its_plaintext_on_its_stream() {
    let advertised = advertise(climon2_link::Advertisement::Session(session()));
    assert_eq!(advertised.plaintext(), (0, session_record()));
    let opened = from_relay(4, stream_opened());
    assert_eq!(opened.plaintext(), (4, stream_opened_record()));
    assert_eq!(
        RelayRecord::from_plaintext(0, &session_record()),
        Some(advertised)
    );
    assert_eq!(
        RelayRecord::from_plaintext(4, &stream_opened_record()),
        Some(opened)
    );
    assert_eq!(
        RelayRecord::from_plaintext(0, &stream_opened_record()),
        None
    );
    assert_eq!(RelayRecord::from_plaintext(4, &[0xff]), None);

    let open = from_hub(7, open_stream());
    assert_eq!(open.plaintext(), (7, open_stream_record()));
    assert_eq!(
        HubRecord::from_plaintext(7, &open_stream_record()),
        Some(open)
    );
    assert_eq!(HubRecord::from_plaintext(0, &open_stream_record()), None);
    assert_eq!(HubRecord::from_plaintext(7, &[0x20]), None);
}
