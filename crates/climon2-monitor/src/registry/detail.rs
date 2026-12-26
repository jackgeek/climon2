//! What a row lists beyond its [`View`](super::View), for a consumer that
//! sends rows to a device that lays them out and sorts them itself, as the
//! web monitor does (#1337).
use super::{Group, Registry, literal};
use crate::machine::SessionAt;
use std::time::SystemTime;

/// One row's title and command apart, and what the monitor orders it by.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Detail {
    /// The latest nonempty title its daemon reported. Literal, as the
    /// row's label is: control characters escaped, never interpreted.
    pub title: Option<String>,
    /// Its command and arguments. Literal, as its title is.
    pub command: String,
    /// Whether it is a connected session that needs attention, as the
    /// attention jump counts one.
    pub needs_attention: bool,
    /// Its place among the ordering groups, the first at 0. The monitor's
    /// order is by this, then by `changed` with the newest first, then by
    /// session ID.
    pub order: usize,
    /// When its status changed: what it is ordered by within its group.
    pub changed: SystemTime,
}

impl Group {
    /// Its place in the order of the groups.
    fn place(self) -> usize {
        match self {
            Self::Status(state) => state as usize,
            Self::Failed => 4,
            Self::Completed => 5,
            Self::Disconnected => 6,
        }
    }
}

impl Registry {
    /// What `id`'s row lists beyond its view, if it has a row.
    pub(crate) fn detail(&self, id: &SessionAt) -> Option<Detail> {
        let row = self.rows.get(id)?;
        let down = self.down_since(id.machine);
        let (group, changed, _) = row.standing_while(down);
        Some(Detail {
            title: row.title.as_deref().map(literal),
            command: literal(&row.listing.command()),
            needs_attention: row.needing_since(down).is_some(),
            order: group.place(),
            changed,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use std::time::Duration;

    fn at(seconds: u64) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
    }

    /// Finds the live session `suffix`, whose client opens and then
    /// reports `reports`.
    fn reported(registry: &mut Registry, suffix: u8, reports: Vec<Report>) -> SessionAt {
        let metadata: SessionMetadata = serde_json::from_value(serde_json::json!({
            "format_version": 1,
            "session_id": format!("00000000-0000-4000-8000-0000000000{suffix:02x}"),
            "socket_path": "/tmp/s", "daemon_pid": 1, "daemon_start_time": 0,
            "command": "run\u{1b}", "args": ["a b", "c"], "cwd": "/", "depth": 1,
            "created_at": "2026-11-13T10:00:00.000Z", "climon2_version": "0.1.0"
        }))
        .unwrap();
        let id = SessionAt::local(metadata.session_id.clone());
        registry.discovered(metadata, Found::Live, at(1));
        registry.client(&id, ClientEvent::Opened { status: true }, at(2));
        for report in reports {
            registry.client(&id, ClientEvent::Report(report), at(3));
        }
        id
    }

    fn status(state: State, changed: u64) -> Report {
        Report::Status(Status {
            state,
            changed: at(changed),
            episode: Some(1),
        })
    }

    fn ended(code: u32, changed: u64) -> Report {
        Report::Final(Final {
            outcome: Outcome::Exit(code),
            changed: Some(at(changed)),
        })
    }

    /// Ordering rows by what their details say, then by session ID, is the
    /// order the monitor lists them in; only the connected row that needs
    /// attention says so.
    #[test]
    fn details_order_rows_as_the_monitor_does() {
        let mut registry = Registry::new(None);
        for (suffix, report) in [
            (9, status(State::NeedsAttention, 100)),
            (8, status(State::Acknowledged, 50)),
            (7, status(State::Running, 300)),
            (6, status(State::Running, 400)),
            (5, status(State::Running, 300)),
            (4, status(State::Idle, 900)),
            (3, ended(3, 10)),
            (2, ended(0, 500)),
        ] {
            reported(&mut registry, suffix, vec![report]);
        }
        let lost = reported(&mut registry, 1, vec![status(State::NeedsAttention, 700)]);
        registry.client(&lost, ClientEvent::Ended, at(600));
        let listed: Vec<_> = registry.rows().into_iter().map(|row| row.id).collect();
        let detail = |id: &SessionAt| registry.detail(id).unwrap();
        let mut sorted = listed.clone();
        sorted.sort();
        sorted.sort_by_key(|id| (detail(id).order, Reverse(detail(id).changed)));
        assert_eq!(sorted, listed);
        let orders: Vec<_> = listed.iter().map(|id| detail(id).order).collect();
        assert_eq!(orders, [0, 1, 2, 2, 2, 3, 4, 5, 6]);
        let needing: Vec<_> = listed.iter().map(|id| detail(id).needs_attention).collect();
        assert_eq!(needing.iter().filter(|needs| **needs).count(), 1);
        assert!(needing[0]);
        assert_eq!(detail(&listed[0]).changed, at(100));
    }

    /// A title and the command are given apart, both literal: a session
    /// with no title says so, and one the registry does not list has no
    /// detail.
    #[test]
    fn a_title_and_the_command_are_given_apart_and_literal() {
        let mut registry = Registry::new(None);
        let plain = reported(&mut registry, 1, vec![]);
        let titled = Report::Title(Some("Build\u{7}".to_owned()));
        let titled = reported(&mut registry, 2, vec![titled]);
        let plain = registry.detail(&plain).unwrap();
        assert_eq!(plain.title, None);
        assert_eq!(plain.command, "run\\u{1b} a b c");
        let titled = registry.detail(&titled).unwrap();
        assert_eq!(titled.title.as_deref(), Some("Build\\u{7}"));
        assert_eq!(titled.command, plain.command);
        let unknown = "00000000-0000-4000-8000-0000000000ff".parse::<SessionId>();
        assert_eq!(registry.detail(&SessionAt::local(unknown.unwrap())), None);
    }
}
