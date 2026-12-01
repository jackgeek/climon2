//! The capture's hub monitor (#518, #552): a link peer stand-in that pairs
//! with a packaged relay, links, sends what a capture command tells it, and
//! writes down every record of the recorded session, with the client
//! interface event each Event carries, as a content fixture holds them. The
//! capture commands of macOS and Linux (`climon2-e2e`) and of Windows
//! (`climon2-cli`) share it.

pub mod event;
pub mod hub;
