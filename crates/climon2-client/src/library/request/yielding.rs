//! `CM1_YIELD` and `CM1_RETAKE` (`yield-v1`, ADR 0019): a monitor gives up
//! a session it stops showing, and takes it back by the control period it
//! last held. Each goes to the opened generation it names, as Acquire does.

use super::{
    super::failure::Failure, Act, Capacity, Operation, REQUEST, Switch, command, invalid, nonzero,
};
use climon2_core::{native, wire::Counter};

/// `CM1_YIELD` names the opened generation in `args.generation`.
///
/// # Safety
///
/// The tag names `generation`.
pub(super) unsafe fn yield_request(
    request: &native::Request,
    _: Capacity,
) -> Result<(Operation, u64), Failure> {
    // SAFETY: guaranteed by the caller.
    let generation = nonzero(unsafe { request.args.generation })?;
    Ok(command(generation, Act::Switch(Switch::Yield), REQUEST))
}

/// `CM1_RETAKE` names the opened generation and the period last held in
/// `args.retake`, both nonzero.
///
/// # Safety
///
/// The tag names `retake`.
pub(super) unsafe fn retake(
    request: &native::Request,
    _: Capacity,
) -> Result<(Operation, u64), Failure> {
    // SAFETY: guaranteed by the caller.
    let retake = unsafe { request.args.retake };
    let generation = nonzero(retake.generation)?;
    let period = Counter::new(retake.period).ok_or(invalid("period must be nonzero"))?;
    let act = Act::Switch(Switch::Retake(period));
    Ok(command(generation, act, REQUEST))
}

#[cfg(test)]
mod tests {
    use super::super::{Command, Submitted, parse};
    use super::*;

    const CAPACITY: Capacity = Capacity {
        request_bytes: 1 << 20,
        chunk_bytes: 1 << 16,
    };

    fn request(tag: u32, args: native::RequestArgs) -> native::Request {
        native::Request {
            tag,
            reserved: 0,
            request_id: 9,
            args,
        }
    }

    fn parsed(request: &native::Request) -> Result<Submitted, Failure> {
        // SAFETY: the active members name no buffer.
        unsafe { parse(request, CAPACITY) }
    }

    fn submitted(generation: u64, switch: Switch) -> Submitted {
        let act = Act::Switch(switch);
        let generation = Some(generation);
        Submitted {
            id: 9,
            operation: Operation::Command(Command { generation, act }),
            bytes: REQUEST,
        }
    }

    fn retaking(generation: u64, period: u64) -> native::Request {
        let retake = native::Retake { generation, period };
        request(native::RETAKE, native::RequestArgs { retake })
    }

    /// ADR 0019 (library admission): Yield goes to the generation it
    /// names, charged the request alone; generation zero is invalid.
    #[test]
    fn a_yield_names_its_generation() {
        let yielding = |generation| request(native::YIELD, native::RequestArgs { generation });
        assert_eq!(parsed(&yielding(7)), Ok(submitted(7, Switch::Yield)));
        assert_eq!(
            parsed(&yielding(0)),
            Err(invalid("generation must be nonzero"))
        );
    }

    /// ADR 0019 (library admission): Retake goes to the generation it
    /// names with the period it names, charged the request alone; a zero
    /// generation or period is invalid.
    #[test]
    fn a_retake_names_its_generation_and_period() {
        let period = Counter::new(4).unwrap();
        assert_eq!(
            parsed(&retaking(7, 4)),
            Ok(submitted(7, Switch::Retake(period)))
        );
        assert_eq!(
            parsed(&retaking(0, 4)),
            Err(invalid("generation must be nonzero"))
        );
        assert_eq!(
            parsed(&retaking(7, 0)),
            Err(invalid("period must be nonzero"))
        );
    }
}
