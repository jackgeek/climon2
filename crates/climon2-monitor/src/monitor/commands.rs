//! The registry's commands against the monitor's state (#851): which
//! session a command acts on, whether it can run now, and the action a
//! library command is.
use super::Monitor;
use crate::{
    action::{Action, Choice, Drive},
    command::{self, Command, Context, LibraryCommand, Situation, Unavailable},
    machine::SessionAt,
    session::placeholder,
};

impl Monitor {
    /// The session a session command acts on (KEY-05): the highlighted row
    /// while the sessions drawer has focus, otherwise the selected session.
    pub fn acted_on(&self, context: &Context) -> Option<SessionAt> {
        command::target(context, self.selected.as_ref()).cloned()
    }

    /// Whether `command` can run now, and if not, why: under a modal
    /// element only exit, the jump and the element's own commands act, an
    /// element's commands only inside it, a session command only with a
    /// target, and take control only on the placeholder.
    pub fn available(&self, command: Command, context: &Context) -> Result<(), Unavailable> {
        let placeholder = |id: &SessionAt| {
            let kind = self.registry.kind(id);
            kind.is_some_and(|kind| placeholder(kind, self.control(id)))
        };
        let situation = Situation {
            selected: self.selected.as_ref(),
            placeholder: &placeholder,
        };
        command::availability(command, context, &situation)
    }

    /// The action `command` is now, while it is available: none when it
    /// would change nothing, as the next session past the last row.
    pub fn command(&self, command: LibraryCommand, context: &Context) -> Option<Action> {
        self.available(Command::Library(command), context).ok()?;
        match command {
            LibraryCommand::Jump => Some(Action::Choose(Choice::Jump)),
            LibraryCommand::Copy => Some(Action::Choose(Choice::Copy)),
            LibraryCommand::TakeControl => Some(Action::Drive(Drive::TakeControl)),
            LibraryCommand::NextSession => self.neighbour(1),
            LibraryCommand::PreviousSession => self.neighbour(-1),
        }
    }

    /// Selecting the row `step` rows from the selected one in the rows'
    /// order, or the first or last row with none selected; nothing past
    /// either end.
    fn neighbour(&self, step: isize) -> Option<Action> {
        let rows = self.rows();
        let at = self
            .selected
            .as_ref()
            .and_then(|id| rows.iter().position(|row| &row.id == id));
        let index = match at {
            Some(at) => at.checked_add_signed(step)?,
            None if step > 0 => 0,
            None => rows.len().checked_sub(1)?,
        };
        let row = rows.get(index)?;
        Some(Action::Choose(Choice::Select(row.id.clone())))
    }
}
