//! `c2 plugin check transport <name>` (#2435): KIT-01 to KIT-03 of the
//! transport plugin acceptance criteria. The plugin under check is the
//! plugin stand-in, run as a real program, exact or with one defect.
//!
//! No plugin starts on Windows yet (#2441), nor passes a file check there
//! (#2440), so the tests that start one wait for that.
mod command;
mod deadlines;
mod defects;
mod support;
