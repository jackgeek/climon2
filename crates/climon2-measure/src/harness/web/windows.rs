//! The web monitor's measurements are not run on Windows (web monitor
//! acceptance criteria, "Windows"): `Case::left_out` records them as not run
//! before any of this is reached.

use super::{Bench, Fleet, Measured, Probes};
use crate::{matrix::Case, report::Run};
use std::io;

impl Bench {
    pub(super) fn web_case(&self, _case: &Case, _runs: &mut Vec<Run>) -> io::Result<()> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub(super) fn web(
        &self,
        _case: &Case,
        _fleet: &mut Fleet,
        _probes: &mut Probes,
    ) -> io::Result<Measured> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
