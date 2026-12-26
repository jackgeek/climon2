//! Terminal models for the tests of a crate that must not depend on
//! `climon2-vt` itself (ADR 0011: the web monitor is a consumer of the
//! monitor library).
use climon2_vt::{Geometry, Limits, Model};

/// The model of a terminal of 80 columns and 24 rows that was sent nothing.
pub fn blank() -> Model {
    let geometry = Geometry::for_host(80, 24).expect("a size every host has");
    let limits = Limits {
        history_rows: 1,
        history_bytes: usize::MAX,
        bytes: 1 << 20,
    };
    Model::new(geometry, limits).expect("room for one screen")
}
