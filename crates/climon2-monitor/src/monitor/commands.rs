//! The registry's commands against the monitor's state (#851): which
//! session a command acts on, whether it can run now, and the action a
//! library command is.
use super::{HolderId, Monitor};
use crate::{
    action::{Action, Choice, Drive},
    command::{self, Command, Context, LibraryCommand, Situation, Unavailable},
    machine::SessionAt,
};

impl Monitor {
    /// The session a session command acts on (KEY-05): the highlighted row
    /// while the sessions drawer has focus, otherwise the selected session.
    pub fn acted_on(&self, context: &Context) -> Option<SessionAt> {
        command::target(context, self.selected()).cloned()
    }

    /// Whether `command` can run now, and if not, why: under a modal
    /// element only exit, the jump and the element's own commands act, an
    /// element's commands only inside it, a session command only with a
    /// target, and take control only on the take control screen.
    pub fn available(&self, command: Command, context: &Context) -> Result<(), Unavailable> {
        self.situated(HolderId::SOLE, command, context, self.selected())
    }

    /// [`Monitor::available`] for a consumer that keeps its own session
    /// in place of the monitor's selected one, as a web view does, or as a
    /// command palette keeps the session that was the target when it
    /// opened: `session`, unless the monitor no longer lists it, in which
    /// case a session command has none and does not run.
    pub fn available_on(
        &self,
        command: Command,
        context: &Context,
        session: Option<&SessionAt>,
    ) -> Result<(), Unavailable> {
        let listed = session.filter(|id| self.listed(id));
        self.situated(HolderId::SOLE, command, context, listed)
    }

    /// Every command, in the palette's order, with whether it can run for
    /// `session` in `context` and, if not, why: the list a palette shows,
    /// the same everywhere.
    pub fn availability(
        &self,
        context: &Context,
        session: Option<&SessionAt>,
    ) -> Vec<(Command, Result<(), Unavailable>)> {
        let each = |command| (command, self.available_on(command, context, session));
        Command::all().map(each).collect()
    }

    /// [`Monitor::availability`] for `holder` and the session it selected:
    /// what a consumer with several views tells each of them. Take control
    /// is there for the view that shows the take control screen, also when
    /// another view of the same consumer holds the session.
    pub fn availability_for(
        &self,
        holder: HolderId,
        context: &Context,
    ) -> Vec<(Command, Result<(), Unavailable>)> {
        let selected = self.selected_for(holder);
        let each = |command| (command, self.situated(holder, command, context, selected));
        Command::all().map(each).collect()
    }

    /// [`Monitor::availability_for`] a view that has selected nothing: what
    /// a consumer tells one that the monitor does not know yet.
    pub fn availability_unselected(context: &Context) -> Vec<(Command, Result<(), Unavailable>)> {
        let situation = Situation {
            selected: None,
            take_control_screen: &|_| false,
        };
        let each = |command| (command, command::availability(command, context, &situation));
        Command::all().map(each).collect()
    }

    /// Whether `command` can run for `holder` with `selected` the selected
    /// session.
    fn situated(
        &self,
        holder: HolderId,
        command: Command,
        context: &Context,
        selected: Option<&SessionAt>,
    ) -> Result<(), Unavailable> {
        let shows = |id: &SessionAt| self.takes_control_for(holder, id);
        let situation = Situation {
            selected,
            take_control_screen: &shows,
        };
        command::availability(command, context, &situation)
    }

    /// The action `command` is now, while it is available: none when it
    /// would change nothing, as the next session with the only one selected.
    pub fn command(&self, command: LibraryCommand, context: &Context) -> Option<Action> {
        self.command_for(HolderId::SOLE, command, context)
    }

    /// [`Monitor::command`] for `holder`, whose selected session it is
    /// about.
    pub fn command_for(
        &self,
        holder: HolderId,
        command: LibraryCommand,
        context: &Context,
    ) -> Option<Action> {
        let selected = self.selected_for(holder);
        self.situated(holder, Command::Library(command), context, selected)
            .ok()?;
        match command {
            LibraryCommand::NextSession => self.neighbour(holder, 1),
            LibraryCommand::PreviousSession => self.neighbour(holder, -1),
            other => fixed(other),
        }
    }

    /// Selecting the row `step` rows from the selected one in the rows'
    /// order, going round at either end, or the first or last row with none
    /// selected; nothing when the only row is selected.
    fn neighbour(&self, holder: HolderId, step: isize) -> Option<Action> {
        let rows = self.rows();
        let at = self
            .selected_for(holder)
            .and_then(|id| rows.iter().position(|row| &row.id == id));
        let row = rows.get(stepped(at, step, rows.len())?)?;
        Some(Action::Choose(Choice::Select(row.id.clone())))
    }
}

/// The action a library command is whatever the rows: the jump, the copy
/// and taking control.
fn fixed(command: LibraryCommand) -> Option<Action> {
    match command {
        LibraryCommand::Jump => Some(Action::Choose(Choice::Jump)),
        LibraryCommand::Copy => Some(Action::Choose(Choice::Copy)),
        LibraryCommand::TakeControl => Some(Action::Drive(Drive::TakeControl)),
        LibraryCommand::NextSession | LibraryCommand::PreviousSession => None,
    }
}

/// The index `step` rows from `at` among `rows` rows, going round at either
/// end, or the first or last with none; none when that is `at` itself.
fn stepped(at: Option<usize>, step: isize, rows: usize) -> Option<usize> {
    let last = rows.saturating_sub(1);
    // With none selected, as if from the row that leads round to the end
    // wanted.
    let from = at.unwrap_or(if step.is_positive() { last } else { 0 });
    (from + rows)
        .checked_add_signed(step)
        .and_then(|to| to.checked_rem(rows))
        .filter(|to| at != Some(*to))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The jump, the copy and taking control are one action each; the
    /// neighbours depend on the rows.
    #[test]
    fn a_library_command_is_its_action() {
        assert_eq!(
            fixed(LibraryCommand::Jump),
            Some(Action::Choose(Choice::Jump))
        );
        assert_eq!(
            fixed(LibraryCommand::Copy),
            Some(Action::Choose(Choice::Copy))
        );
        assert_eq!(
            fixed(LibraryCommand::TakeControl),
            Some(Action::Drive(Drive::TakeControl))
        );
        assert_eq!(fixed(LibraryCommand::NextSession), None);
        assert_eq!(fixed(LibraryCommand::PreviousSession), None);
    }

    /// Next and previous step one row and go round at either end, but from
    /// the only row nowhere; with none selected next takes the first row and
    /// previous the last.
    #[test]
    fn next_and_previous_step_and_go_round() {
        assert_eq!(stepped(Some(1), 1, 3), Some(2));
        assert_eq!(stepped(Some(1), -1, 3), Some(0));
        assert_eq!(stepped(Some(2), 1, 3), Some(0));
        assert_eq!(stepped(Some(0), -1, 3), Some(2));
        assert_eq!(stepped(Some(0), 1, 1), None);
        assert_eq!(stepped(Some(0), -1, 1), None);
        assert_eq!(stepped(None, 1, 0), None);
        assert_eq!(stepped(None, 1, 3), Some(0));
        assert_eq!(stepped(None, -1, 3), Some(2));
        assert_eq!(stepped(None, -1, 0), None);
    }
}
