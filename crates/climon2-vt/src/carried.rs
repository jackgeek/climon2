//! State that paints nothing itself but decides what later output paints:
//! the scroll region, the tab stops, the character sets and the character
//! `CSI n b` repeats, which a restoration carries (#1892). The engine or its
//! parser keeps most of it private, so it is mirrored here from the tokens
//! they execute.

use crate::{
    classify::{Clear, Policy, Scrolling},
    printed,
    scroll::Region,
    token::Kind,
};
use alacritty_terminal::vte::ansi::CharsetIndex;

/// `SI` puts the first character set in use, and `SO` the second.
const SHIFT_IN: u8 = 0x0f;
pub(crate) const SHIFT_OUT: u8 = 0x0e;

/// What the engine and its parser keep private. The tab stops are read from
/// the engine instead ([`crate::engine::Core::tab_stops`]).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Carried {
    /// The scroll region, which also decides where line feeds can push rows
    /// into history.
    pub(crate) region: Region,
    /// The second character set is in use, not the first.
    pub(crate) shifted: bool,
    /// The character printed last, which `CSI n b` repeats.
    pub(crate) preceding: Option<char>,
}

impl Carried {
    /// A new engine of `rows` rows.
    pub(crate) fn new(rows: usize) -> Self {
        Self {
            region: Region::full(rows),
            shifted: false,
            preceding: None,
        }
    }

    /// Follow a token the engine executed as `bytes`, on a screen of `rows`
    /// rows.
    pub(crate) fn follow(&mut self, kind: Kind, bytes: &[u8], policy: &Policy, rows: usize) {
        self.shifted = shift(bytes).unwrap_or(self.shifted);
        if kind == Kind::Text {
            self.preceding = printed::last(bytes).or(self.preceding);
        }
        if let Scrolling::Region { top, bottom } = policy.scrolling {
            self.region = self.region.set(top, bottom, rows);
        }
        if policy.clear == Clear::Reset {
            *self = Self {
                preceding: self.preceding,
                ..Self::new(rows)
            };
        }
    }

    /// A resize gives the engine the whole screen to scroll again.
    pub(crate) fn resized(&mut self, rows: usize) {
        self.region = Region::full(rows);
    }

    /// The character set in use. The engine knows no sequence that puts the
    /// third or fourth in use.
    pub(crate) fn set(self) -> CharsetIndex {
        if self.shifted {
            CharsetIndex::G1
        } else {
            CharsetIndex::G0
        }
    }
}

/// Whether the last shift executed in `bytes`, if any, chose the second set.
fn shift(bytes: &[u8]) -> Option<bool> {
    let shift = bytes
        .iter()
        .rfind(|&&byte| matches!(byte, SHIFT_IN | SHIFT_OUT));
    shift.map(|&byte| byte == SHIFT_OUT)
}
