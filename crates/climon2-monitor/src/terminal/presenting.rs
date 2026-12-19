//! A restoration on demand, then the live presentation from that point
//! (#1317, ADR 0012): a consumer asks for a restoration of a session's
//! model and keeps its own copy of the model by feeding it the canonical
//! presentation bytes the model takes after it. Nothing is lost or repeated
//! at the join, and nothing of the bytes is kept once delivered.
use super::Terminal;

/// Bytes that redraw a session's model in a fresh terminal of exactly
/// `cols` by `rows`: its screen, both cursors and every mode, then as much
/// of its history as the budget leaves room for, newest row first.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Restoration {
    pub cols: u16,
    pub rows: u16,
    pub bytes: Vec<u8>,
    /// Older history than the bytes hold exists, or existed: the budget
    /// left it out, or the model had already given it up.
    pub older_omitted: bool,
}

/// Why no restoration was made.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Unrestored {
    /// The session's canvas shows no terminal content.
    Nothing,
    /// The screen alone, with its cursors and modes, needs `needed` bytes,
    /// more than the `budget` asked for.
    TooLarge { needed: usize, budget: usize },
}

/// What a consumer's copy of the model is to hear.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Live {
    /// Bytes the model took, to be fed to the copy in order.
    Bytes(Vec<u8>),
    /// The model changed other than by taking bytes: the copy can no
    /// longer follow it, and needs a new restoration.
    Superseded,
}

/// Whether a consumer keeps a copy of the model, and what it is to hear
/// next.
#[derive(Debug, Default)]
pub(super) struct Presenting {
    /// A restoration was made, and nothing has superseded it since.
    copied: bool,
    live: Option<Live>,
}

impl Presenting {
    /// The current model was given `bytes`, and took them whole if `taken`.
    /// Bytes refused part-way may have changed it, so they supersede the
    /// copy.
    pub(super) fn fed(&mut self, bytes: &[u8], taken: bool) {
        if !taken {
            self.superseded();
        } else if self.copied {
            self.live = Some(Live::Bytes(bytes.to_vec()));
        }
    }

    /// The current model changed other than by taking bytes.
    pub(super) fn superseded(&mut self) {
        if std::mem::take(&mut self.copied) {
            self.live = Some(Live::Superseded);
        }
    }
}

impl Terminal {
    /// A restoration of the model within `budget` bytes, after which the
    /// bytes the model takes are offered ([`Terminal::take_live`]) until a
    /// change of another kind supersedes it.
    pub(crate) fn restoration(&mut self, budget: usize) -> Result<Restoration, Unrestored> {
        let model = self.model.as_mut().ok_or(Unrestored::Nothing)?;
        let redraw = model
            .restoration(budget)
            .map_err(|too| Unrestored::TooLarge {
                needed: too.needed,
                budget: too.budget,
            })?;
        let geometry = model.geometry();
        self.presenting.copied = true;
        Ok(Restoration {
            cols: geometry.cols(),
            rows: geometry.rows(),
            bytes: redraw.bytes,
            older_omitted: redraw.older_omitted,
        })
    }

    /// What a consumer's copy of the model is to hear since the last call:
    /// each report brings at most one thing.
    pub(crate) fn take_live(&mut self) -> Option<Live> {
        self.presenting.live.take()
    }
}
