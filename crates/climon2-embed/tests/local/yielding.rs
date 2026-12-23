//! Yield and Retake through the client-instance interface (ADR 0019,
//! #1309), over the fake client library.
use crate::fake::{Script, start};
use climon2_core::native;
use climon2_embed::{
    instance::{Declined, Instance as _},
    owner::Role,
    request::Request,
};

/// The calls a Yield as request 9 and a Retake of period 4 as request 10
/// make, in the instance's generation: `CM1_YIELD` and `CM1_RETAKE`.
const SENT: [&str; 2] = [
    "submit tag 14 id 9 reserved 0: generation 7",
    "submit tag 15 id 10 reserved 0: generation 7 period 4",
];

/// Submits both to an instance over a library that behaves as `script`
/// says: what the consumer is told of each, once the library was asked for
/// each and the instance ended in order.
fn submitted(index: u8, script: Script) -> [Result<(), Declined>; 2] {
    let running = start(index, Role::Monitor, script);
    let (local, refused) = running.published();
    assert_eq!(refused, None);
    let told = [
        local.submit(9, &Request::Yield),
        local.submit(10, &Request::Retake(4)),
    ];
    assert_eq!(running.fake().calls()[2..], SENT);
    local.shutdown();
    assert_eq!(running.stopped(), (Ok(()), Ok(())));
    assert_eq!(local.release(&running.id), Ok(()));
    running.owner.release();
    assert_eq!(running.done(), Ok(()));
    told
}

/// ADR 0019 (Contract, over the fake library): a consumer yields its
/// session in the instance's generation, and retakes it by the period it
/// names.
#[test]
fn a_consumer_yields_and_retakes_by_period() {
    assert_eq!(submitted(40, Script::default()), [Ok(()), Ok(())]);
}

/// ADR 0019 (Contract, over a fake library without the family): a release
/// that knows neither request declines each with its own words, which is
/// not a want of room, and the instance goes on to end in order.
#[test]
fn a_library_without_the_family_declines_yield_and_retake() {
    let script = Script {
        without_yield: true,
        ..Script::default()
    };
    let declined = Declined::of(
        native::UNSUPPORTED_OPERATION,
        "unsupported_operation: unknown request".into(),
    );
    assert!(!declined.full);
    assert_eq!(
        submitted(41, script),
        [Err(declined.clone()), Err(declined)]
    );
}
