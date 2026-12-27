//! The PERF-01 measurement harness (#121), with LIM-13's relay flood
//! (#519) and the web monitor's measurements (#1430): the workload matrix, the
//! evaluation of its measurements against the declared targets and the
//! embedded qualified requirements, and the Measure-case report. Everything
//! here but the process driving is pure.

pub mod args;
pub mod evaluate;
pub mod fades;
pub mod gaps;
pub mod harness;
pub mod matrix;
pub mod relay;
pub mod report;
pub mod sample;
pub mod web;
pub mod workload;
