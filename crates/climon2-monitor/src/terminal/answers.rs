//! What a session terminal makes of the answers to its requests.
use super::{Acquiring, Declined, Readiness, Request, Terminal};

/// How a refusal of `request` is shown: refused input says how much was not
/// sent, and that the input before it was accepted; a refused paste that
/// it was cut short (owner decision on #111).
fn refusal(request: &Request, Declined { why: error, .. }: Declined) -> String {
    match request {
        Request::Input(_, unsent) => format!(
            "Input not sent ({} bytes; earlier input was accepted): {error}",
            unsent.len()
        ),
        Request::Paste(..) => PASTE_TRUNCATED.to_owned(),
        _ => error,
    }
}

/// Whether `request`, refused as `declined` says, goes again once an
/// answer frees room (owner decision on #1266): Ready, and the latest
/// Resize, Focus and Set viewing. Input never goes again by itself.
fn waits(request: &Request, declined: &Declined) -> bool {
    let again = matches!(
        request,
        Request::Ready(_) | Request::Resize(..) | Request::Focus(..) | Request::Viewing(..)
    );
    declined.full && again
}

const PASTE_TRUNCATED: &str = "Paste truncated";

impl Terminal {
    /// An answer: Ready accepted, or a refusal shown as the error. A
    /// refusal of work under a superseded authority, or of an Acquire the
    /// end of the connection gave up, is expected after a race and not
    /// shown; a Resize refused so is sent again under the current one. One
    /// that waits for room ([`waits`]) is not shown either. Returns the
    /// Ready that waited, once any answer but a want of room frees some.
    pub(super) fn answered(
        &mut self,
        request: Request,
        answer: Result<(), Declined>,
    ) -> Option<Request> {
        self.full = answer.as_ref().is_err_and(|declined| declined.full);
        let current = self.current(&request);
        self.settled(&request);
        match answer {
            Ok(()) => self.accepted(&request),
            Err(declined) if current && !waits(&request, &declined) => {
                self.error = Some(refusal(&request, declined));
            }
            Err(_) => self.unsent(&request),
        }
        self.ready_again()
    }

    /// The Ready that waited for room, once there may be some, for the
    /// restoration still applied.
    fn ready_again(&mut self) -> Option<Request> {
        let open = !self.full && self.finished.is_none();
        let held = self.held.as_mut().filter(|_| open)?;
        let waited = held.readied(Readiness::Waiting, Readiness::Submitted);
        waited.then_some(Request::Ready(held.authority))
    }

    /// An answered Acquire is no longer awaited, and an answered Focus or
    /// Set viewing lets the next of its kind go.
    fn settled(&mut self, request: &Request) {
        match request {
            Request::Acquire => self.acquiring = Acquiring::No,
            Request::Focus(..) => self.focused.unanswered = false,
            Request::Viewing(..) => self.viewed.unanswered = false,
            _ => {}
        }
    }

    /// Whether `request`'s authority is the one held; Acquire has none, and
    /// is current unless the end of the connection gave it up.
    fn current(&self, request: &Request) -> bool {
        match *request {
            Request::Acquire => self.acquiring != Acquiring::Abandoned,
            Request::Ready(authority)
            | Request::Resize(authority, _)
            | Request::Input(authority, _)
            | Request::Paste(authority, _)
            | Request::Focus(authority, _)
            | Request::Viewing(authority, _)
            | Request::Acknowledge(authority) => {
                self.held.is_some_and(|held| held.authority == authority)
            }
            // Its refusal is told to its consumer, never shown here.
            Request::Annotate(_) | Request::PullClipboard => false,
        }
    }

    /// `request` had no effect, superseded or for want of room: the latest
    /// focus or viewing goes again if it differs from what the daemon was
    /// told before.
    fn unsent(&mut self, request: &Request) {
        match request {
            Request::Focus(..) => self.focused.unsent(),
            Request::Viewing(..) => self.viewed.unsent(),
            other => self.unheld(other),
        }
    }

    /// [`Terminal::unsent`] of a request the control held decides: the
    /// latest size goes again under the current authority, the Ready of the
    /// restoration still applied waits for room, and an Acknowledge a newer
    /// restoration of its control period superseded (a resize brings one)
    /// is owed again.
    fn unheld(&mut self, request: &Request) {
        let Some(held) = self.held.as_mut() else {
            return;
        };
        match request {
            Request::Resize(_, size) => {
                held.resized = held.resized.filter(|latest| latest != size);
            }
            Request::Ready(authority) if held.authority == *authority => {
                held.readied(Readiness::Submitted, Readiness::Waiting);
            }
            Request::Acknowledge(authority) => {
                self.unacknowledged = held.authority.same_period(*authority);
            }
            _ => {}
        }
    }

    /// Ready accepted for the restoration still applied.
    fn accepted(&mut self, request: &Request) {
        if let (Request::Ready(authority), Some(held)) = (request, self.held.as_mut())
            && held.authority == *authority
        {
            held.readied(Readiness::Submitted, Readiness::Accepted);
        }
    }
}
