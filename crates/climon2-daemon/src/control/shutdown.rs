use super::{ConnectionId, Effect};
use climon2_core::wire::{CommandResult, OperationalCode};

/// Attachments still present while the session terminates.
#[derive(Debug, Default)]
pub(super) struct Members {
    /// The controller at shutdown; its presentation still needs a release.
    presenting: Option<ConnectionId>,
    /// Non-controlling attachments, already released at revocation.
    released: Vec<ConnectionId>,
}

impl Members {
    pub fn new(presenting: ConnectionId, released: Vec<ConnectionId>) -> Self {
        Self {
            presenting: Some(presenting),
            released,
        }
    }

    fn count(&self) -> usize {
        usize::from(self.presenting.is_some()) + self.released.len()
    }

    fn lost(&mut self, conn: ConnectionId) {
        self.presenting = self.presenting.filter(|presenting| *presenting != conn);
        self.released.retain(|released| *released != conn);
    }

    fn contains(&self, conn: ConnectionId) -> bool {
        self.presenting == Some(conn) || self.released.contains(&conn)
    }

    /// An accepted departure: the presentation a member still has is released
    /// before the departure is confirmed.
    fn leave(&mut self, conn: ConnectionId) -> Vec<Effect> {
        let presenting = self.presenting == Some(conn);
        self.lost(conn);
        if presenting {
            return vec![Effect::Release { conn }];
        }
        Vec::new()
    }

    /// The session ended: the presentation the controller still has is
    /// released, then every attachment's control ends with the session.
    fn end(self) -> impl Iterator<Item = Effect> {
        let presenting = self
            .presenting
            .into_iter()
            .flat_map(|conn| [Effect::Release { conn }, Effect::EndAttachment { conn }]);
        let released = self
            .released
            .into_iter()
            .map(|conn| Effect::EndAttachment { conn });
        presenting.chain(released)
    }
}

/// How the daemon learned that the command ended.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum CommandEnd {
    /// The command ended with this result, and nothing of its terminal
    /// session remains.
    Confirmed(CommandResult),
    /// The daemon could not confirm the end: its hang-up, or the kill of
    /// what remained of the command's terminal session, failed. The result
    /// it knew already, from reaping the command earlier, if any.
    Unconfirmed(Option<CommandResult>),
}

impl CommandEnd {
    /// The command's result, whether or not its end was confirmed.
    pub fn known(&self) -> Option<&CommandResult> {
        match self {
            Self::Confirmed(result) => Some(result),
            Self::Unconfirmed(result) => result.as_ref(),
        }
    }
}

/// How the daemon's cleanup of the session went: removing its session
/// metadata and socket.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CleanupResult {
    Complete,
    Failed,
}

/// How a session ended, as a Kill's answer reports it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SessionEnd {
    pub command: CommandEnd,
    pub cleanup: CleanupResult,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Ending {
    /// The PTY is hung up; the command has not exited yet.
    AwaitingCommand,
    /// The command ended; the daemon is cleaning up.
    CleaningUp(CommandEnd),
    Finished(SessionEnd),
}

/// A session that refuses attachments and input until it finishes.
#[derive(Debug)]
pub(super) struct Shutdown {
    members: Members,
    killers: Vec<ConnectionId>,
    ending: Ending,
}

impl Shutdown {
    pub fn begin(members: Members, killers: Vec<ConnectionId>) -> Self {
        Self {
            members,
            killers,
            ending: Ending::AwaitingCommand,
        }
    }

    pub fn exited(members: Members, command: CommandEnd) -> Self {
        Self {
            members,
            killers: Vec::new(),
            ending: Ending::CleaningUp(command),
        }
    }

    pub fn count(&self) -> usize {
        self.members.count()
    }

    pub fn lost(&mut self, conn: ConnectionId) {
        self.members.lost(conn);
        self.killers.retain(|killer| *killer != conn);
    }

    /// Why a request needing control is refused: a remaining attachment
    /// can still leave, but takes on no new work.
    pub fn refusal(&self, conn: ConnectionId) -> OperationalCode {
        if self.members.contains(conn) {
            OperationalCode::SessionTerminating
        } else {
            OperationalCode::NotAttached
        }
    }

    pub fn leave(&mut self, conn: ConnectionId) -> Vec<Effect> {
        self.members.leave(conn)
    }

    /// Repeated kills join the shutdown already under way.
    pub fn kill(&mut self, conn: ConnectionId) -> Vec<Effect> {
        if let Ending::Finished(end) = &self.ending {
            let end = end.clone();
            return vec![Effect::ConfirmKill { conn, end }];
        }
        self.killers.push(conn);
        Vec::new()
    }

    /// The command ended, as the daemon learned it.
    pub fn command_exited(&mut self, command: CommandEnd) -> Vec<Effect> {
        if self.ending != Ending::AwaitingCommand {
            return Vec::new();
        }
        self.ending = Ending::CleaningUp(command);
        vec![Effect::Cleanup]
    }

    pub fn cleanup_finished(&mut self) -> Vec<Effect> {
        self.finish(CleanupResult::Complete)
    }

    /// A failure while cleaning up leaves the cleanup incomplete; any other
    /// changes nothing, since the session already terminates.
    pub fn authoritative_failure(&mut self) -> Vec<Effect> {
        self.finish(CleanupResult::Failed)
    }

    /// Releases before every result; a kill is confirmed only after cleanup.
    fn finish(&mut self, cleanup: CleanupResult) -> Vec<Effect> {
        let Ending::CleaningUp(command) = &self.ending else {
            return Vec::new();
        };
        let end = SessionEnd {
            command: command.clone(),
            cleanup,
        };
        self.ending = Ending::Finished(end.clone());
        let killers = std::mem::take(&mut self.killers).into_iter();
        std::mem::take(&mut self.members)
            .end()
            .chain(killers.map(|conn| Effect::ConfirmKill {
                conn,
                end: end.clone(),
            }))
            .chain([Effect::Finish])
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::control::{tests::support::*, *};

    #[test]
    fn a_kill_ends_admission_and_begins_shutdown() {
        let mut control = session(&[A, B]);
        assert_eq!(
            control.kill(K),
            [DiscardPendingInput { conn: B }, ClosePaste, BeginShutdown]
        );
        assert!(!control.admits_input(B));
        assert_eq!(control.snapshot(), state(Terminating, 2, true));
    }

    #[test]
    fn a_kill_without_attachments_begins_shutdown() {
        assert_eq!(ordinary(host()).kill(K), [BeginShutdown]);
        let mut control = session(&[A]);
        control.detach(A);
        assert_eq!(control.kill(K), [BeginShutdown]);
        assert_eq!(control.snapshot(), state(Terminating, 0, false));
    }

    #[test]
    fn shutdown_refuses_attachments_and_ignores_control_requests() {
        let mut control = session(&[A, B]);
        control.focus(B, true);
        control.kill(K);
        assert_eq!(
            control.attach(C, host()),
            Err(OperationalCode::SessionTerminating)
        );
        assert_eq!(control.detach(B), NONE);
        assert_eq!(control.detach(A), NONE);
        assert_eq!(control.acquire(A).1, NONE);
        assert_eq!(control.ready(B, Restoration(2)), NONE);
        assert_eq!(control.restore_deadline(B, authority(2, 2)), NONE);
        assert_eq!(control.initial_deadline(), NONE);
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(control.kill(K2), NONE);
        assert!(!control.focus(B, false));
        assert_eq!(control.desired_focus(), None);
        assert_eq!(control.snapshot(), state(Terminating, 2, true));
    }
    /// Every kill gets the command's signal itself, and every attachment's
    /// control ends with the session.
    #[test]
    fn shutdown_releases_the_presenting_attachment_and_confirms_every_kill() {
        let mut control = session(&[A, B]);
        control.kill(K);
        control.kill(K2);
        assert_eq!(control.command_exited(signal(9)), [Cleanup]);
        assert_eq!(control.snapshot(), state(Terminating, 2, true));
        assert_eq!(
            control.cleanup_finished(),
            [
                Release { conn: B },
                EndAttachment { conn: B },
                EndAttachment { conn: A },
                confirmed(K, ended(signal(9))),
                confirmed(K2, ended(signal(9))),
                Finish
            ]
        );
        assert_eq!(control.snapshot(), state(Terminating, 0, false));
    }

    #[test]
    fn departures_during_shutdown_get_no_result_and_no_hand_back() {
        let mut control = session(&[A, B, C]);
        control.kill(K);
        control.kill(K2);
        assert_eq!(control.lost(B), NONE);
        assert_eq!(control.lost(K), NONE);
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(control.snapshot(), state(Terminating, 2, true));
        control.command_exited(exit(0));
        assert_eq!(
            control.cleanup_finished(),
            [
                Release { conn: C },
                EndAttachment { conn: C },
                EndAttachment { conn: A },
                confirmed(K2, ended(exit(0))),
                Finish
            ]
        );
    }

    #[test]
    fn losing_the_presenting_attachment_during_shutdown_hands_nothing_back() {
        let mut control = session(&[A, B]);
        control.kill(K);
        assert_eq!(control.lost(B), NONE);
        assert_eq!(control.apply_pending(), NONE);
        assert_eq!(control.snapshot(), state(Terminating, 1, true));
        control.command_exited(exit(0));
        assert_eq!(
            control.cleanup_finished(),
            [
                EndAttachment { conn: A },
                confirmed(K, ended(exit(0))),
                Finish
            ]
        );
    }

    #[test]
    fn a_command_exit_releases_and_ends_every_attachment() {
        let mut control = session(&[A, B]);
        assert_eq!(
            control.command_exited(exit(3)),
            [DiscardPendingInput { conn: B }, ClosePaste, Cleanup]
        );
        assert_eq!(
            control.attach(C, host()),
            Err(OperationalCode::SessionTerminating)
        );
        assert_eq!(control.snapshot(), state(Terminating, 2, true));
        assert_eq!(control.command_exited(exit(4)), NONE);
        assert_eq!(
            control.cleanup_finished(),
            [
                Release { conn: B },
                EndAttachment { conn: B },
                EndAttachment { conn: A },
                Finish
            ]
        );
        assert_eq!(control.cleanup_finished(), NONE);
    }

    #[test]
    fn a_command_exit_before_any_attach_finishes_after_cleanup() {
        let mut control = ordinary(host());
        assert_eq!(control.cleanup_finished(), NONE);
        assert_eq!(control.command_exited(exit(0)), [Cleanup]);
        assert_eq!(control.initial_deadline(), NONE);
        assert_eq!(control.cleanup_finished(), [Finish]);
    }

    #[test]
    fn cleanup_waits_for_the_command_to_exit() {
        let mut control = session(&[A]);
        control.kill(K);
        assert_eq!(control.cleanup_finished(), NONE);
        assert_eq!(control.command_exited(signal(15)), [Cleanup]);
    }

    #[test]
    fn a_kill_during_cleanup_is_confirmed_after_it() {
        let mut control = session(&[A]);
        control.command_exited(exit(5));
        assert_eq!(control.kill(K), NONE);
        assert_eq!(
            control.cleanup_finished(),
            [
                Release { conn: A },
                EndAttachment { conn: A },
                confirmed(K, ended(exit(5))),
                Finish
            ]
        );
    }

    #[test]
    fn a_kill_after_the_session_finished_is_confirmed_immediately() {
        let mut control = session(&[A]);
        control.command_exited(exit(5));
        control.cleanup_finished();
        assert_eq!(control.kill(K), [confirmed(K, ended(exit(5)))]);
        assert_eq!(
            control.attach(C, host()),
            Err(OperationalCode::SessionTerminating)
        );
    }

    #[test]
    fn an_authoritative_failure_ends_every_attachment_and_confirms_kills() {
        let mut control = session(&[A, B]);
        assert_eq!(
            control.authoritative_failure(),
            [DiscardPendingInput { conn: B }, ClosePaste, BeginShutdown]
        );
        assert_eq!(
            control.attach(C, host()),
            Err(OperationalCode::SessionTerminating)
        );
        assert_eq!(control.kill(K), NONE);
        assert_eq!(control.command_exited(signal(1)), [Cleanup]);
        let failed = ended(signal(1));
        assert_eq!(
            control.cleanup_finished(),
            [
                Release { conn: B },
                EndAttachment { conn: B },
                EndAttachment { conn: A },
                confirmed(K, failed.clone()),
                Finish
            ]
        );
        assert_eq!(control.kill(K2), [confirmed(K2, failed)]);
        assert_eq!(control.authoritative_failure(), NONE);
    }

    /// A failure while the session awaits its command changes nothing: it
    /// already terminates, and its kill is confirmed once it cleaned up.
    #[test]
    fn an_authoritative_failure_awaiting_the_command_changes_nothing() {
        let mut control = session(&[A]);
        control.kill(K);
        assert_eq!(control.authoritative_failure(), NONE);
        control.command_exited(exit(0));
        assert_eq!(
            control.cleanup_finished(),
            [
                Release { conn: A },
                EndAttachment { conn: A },
                confirmed(K, ended(exit(0))),
                Finish
            ]
        );
    }

    /// A failure while cleaning up leaves the cleanup incomplete, which no
    /// kill confirms.
    #[test]
    fn a_failed_cleanup_never_confirms_a_kill() {
        let mut control = session(&[A]);
        control.kill(K);
        control.command_exited(exit(0));
        let uncleaned = SessionEnd {
            cleanup: CleanupResult::Failed,
            ..ended(exit(0))
        };
        assert_eq!(
            control.authoritative_failure(),
            [
                Release { conn: A },
                EndAttachment { conn: A },
                confirmed(K, uncleaned),
                Finish
            ]
        );
        assert_eq!(control.cleanup_finished(), NONE);
        assert_eq!(control.snapshot(), state(Terminating, 0, false));
    }

    /// A command end the daemon could not confirm: a kill learns what was
    /// known.
    #[test]
    fn an_unconfirmed_command_end_reaches_the_kill() {
        let mut control = session(&[A]);
        control.kill(K);
        let unconfirmed = CommandEnd::Unconfirmed(None);
        assert_eq!(control.command_exited(unconfirmed.clone()), [Cleanup]);
        assert_eq!(
            control.cleanup_finished(),
            [
                Release { conn: A },
                EndAttachment { conn: A },
                confirmed(K, ended(unconfirmed)),
                Finish
            ]
        );
    }

    /// The result a command end makes known, whether or not the daemon
    /// confirmed it.
    #[test]
    fn a_command_end_knows_its_result_whether_or_not_confirmed() {
        assert_eq!(exit(3).known(), Some(&CommandResult::Exit { code: 3 }));
        let known = Some(CommandResult::Exit { code: 7 });
        let unconfirmed = CommandEnd::Unconfirmed(known.clone());
        assert_eq!(unconfirmed.known(), known.as_ref());
        assert_eq!(CommandEnd::Unconfirmed(None).known(), None);
    }

    #[test]
    fn an_authoritative_failure_before_any_attach_begins_shutdown() {
        let mut control = ordinary(host());
        assert_eq!(control.authoritative_failure(), [BeginShutdown]);
        assert_eq!(control.snapshot(), state(Terminating, 0, false));
    }

    #[test]
    fn the_initial_deadline_terminates_a_session_nobody_attached_to() {
        let mut control = ordinary(host());
        assert_eq!(control.initial_deadline(), [BeginShutdown]);
        assert_eq!(control.snapshot(), state(Terminating, 0, false));
        assert_eq!(control.initial_deadline(), NONE);
    }

    #[test]
    fn a_kill_joining_an_initial_deadline_shutdown_is_confirmed() {
        let mut control = ordinary(host());
        control.initial_deadline();
        assert_eq!(control.kill(K), NONE);
        control.command_exited(signal(1));
        assert_eq!(
            control.cleanup_finished(),
            [confirmed(K, ended(signal(1))), Finish]
        );
    }

    #[test]
    fn a_kill_joining_a_final_loss_shutdown_is_confirmed() {
        let mut control = session(&[A]);
        control.lost(A);
        assert_eq!(control.kill(K), NONE);
        control.command_exited(signal(1));
        assert_eq!(
            control.cleanup_finished(),
            [confirmed(K, ended(signal(1))), Finish]
        );
    }

    #[test]
    fn the_initial_deadline_is_void_once_attached() {
        let mut control = session(&[A]);
        assert_eq!(control.initial_deadline(), NONE);
        assert_eq!(control.snapshot(), state(Attached, 1, true));
    }
}
