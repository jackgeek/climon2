//! The session daemon's virtual terminal: a pure, platform-neutral adapter
//! around upstream Alacritty that keeps every engine type private.

mod bounded;
mod carried;
mod classify;
mod cost;
mod derive;
mod engine;
mod geometry;
mod history;
mod model;
mod modes;
mod onward;
mod presentation;
mod printed;
mod redraw;
mod render;
mod restore;
mod scroll;
mod sync;
mod title;
pub mod token;
pub mod view;
mod vt;

pub use engine::Parser;
pub use geometry::Geometry;
pub use model::{Limits, Mandatory, Model, Rejected};
pub use presentation::{Mode, Presentation};
pub use redraw::{Redraw, ScreenTooLarge};
pub use restore::{Chunk, Restoration};
pub use vt::{Fed, Signal, Vt, VtConfig};
