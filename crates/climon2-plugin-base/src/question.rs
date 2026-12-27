//! A short run of the provider's program that is asked for its whole
//! answer, such as its version or its status.
use crate::{Event, Host, Run, RunEnd, Stopping, Stream};
use std::{process::Command, time::Duration};

/// How long a program has to answer.
const PATIENCE: Duration = Duration::from_secs(15);

/// The most text kept of one answer. A program that prints more has not
/// given one.
const LONGEST_ANSWER: usize = 16 * 1024 * 1024;

/// A run that has not answered yet.
pub struct Question {
    run: Run,
    until: Duration,
    answer: Answer,
}

/// What a program printed, each line ended by a line feed, and how it
/// ended.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Answer {
    pub output: String,
    pub errors: String,
    /// `None` when it had not ended after 15 seconds.
    pub end: Option<RunEnd>,
}

impl Question {
    /// Runs `command`, whose program is a full path.
    pub fn ask(now: Duration, command: Command, host: &mut Host) -> Self {
        Self {
            run: host.run(command, Stopping::Terminate),
            until: now + PATIENCE,
            answer: Answer::default(),
        }
    }

    /// The answer, if `event` completes it or the time for it is over at
    /// `now`. After that the question is spent.
    pub fn turn(&mut self, now: Duration, event: &Event, host: &mut Host) -> Option<Answer> {
        match event {
            Event::Printed { run, stream, line } if *run == self.run => {
                self.answer.add(*stream, line);
            }
            Event::Ended { run, end } if *run == self.run => {
                self.answer.end = Some(*end);
                return Some(std::mem::take(&mut self.answer));
            }
            _ => {}
        }
        if now < self.until {
            return None;
        }
        host.end(self.run);
        Some(std::mem::take(&mut self.answer))
    }

    /// When its time is over.
    pub fn wakes(&self) -> Duration {
        self.until
    }
}

impl Answer {
    /// Whether the program ended and called it a success.
    pub fn succeeded(&self) -> bool {
        self.end == Some(RunEnd::Exited(Some(0)))
    }

    fn add(&mut self, stream: Stream, line: &str) {
        let text = match stream {
            Stream::Output => &mut self.output,
            Stream::Errors => &mut self.errors,
        };
        if text.len() + line.len() < LONGEST_ANSWER {
            text.push_str(line);
            text.push('\n');
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Ask;

    const NOW: Duration = Duration::from_millis(86_400_123);
    const MILLISECOND: Duration = Duration::from_millis(1);

    fn asked() -> (Question, Host) {
        let mut host = Host::default();
        // An earlier run, whose lines are not this one's.
        host.run(Command::new("/other"), Stopping::Interrupt);
        host.asked();
        let question = Question::ask(NOW, Command::new("/provider"), &mut host);
        let Some(Ask::Start(run, _, Stopping::Terminate)) = host.asked() else {
            panic!("no run was asked for");
        };
        assert_eq!(run, Run(2));
        (question, host)
    }

    fn printed(run: u64, stream: Stream, line: &str) -> Event {
        Event::Printed {
            run: Run(run),
            stream,
            line: line.to_owned(),
        }
    }

    fn ended(run: u64, code: i32) -> Event {
        Event::Ended {
            run: Run(run),
            end: RunEnd::Exited(Some(code)),
        }
    }

    #[test]
    fn the_answer_is_everything_the_run_printed_and_its_end() {
        let (mut question, mut host) = asked();
        for event in [
            printed(2, Stream::Output, "one"),
            printed(1, Stream::Output, "another's"),
            printed(2, Stream::Errors, "bad"),
            printed(2, Stream::Output, "two"),
            ended(1, 7),
        ] {
            assert_eq!(question.turn(NOW, &event, &mut host), None);
        }
        let answer = question.turn(NOW, &ended(2, 0), &mut host).unwrap();
        assert!(answer.succeeded());
        assert_eq!(answer.output, "one\ntwo\n");
        assert_eq!(answer.errors, "bad\n");
        assert!(host.asked().is_none());
        let failed = question.turn(NOW, &ended(2, 1), &mut host).unwrap();
        assert!(!failed.succeeded());
    }

    #[test]
    fn a_run_that_has_not_ended_after_15_seconds_is_ended_with_no_answer() {
        let (mut question, mut host) = asked();
        question.turn(NOW, &printed(2, Stream::Errors, "wait"), &mut host);
        let due = NOW + Duration::from_secs(15);
        assert_eq!(question.wakes(), due);
        let early = question.turn(due - MILLISECOND, &Event::Due, &mut host);
        assert_eq!(early, None);
        assert!(host.asked().is_none());
        let answer = question.turn(due, &Event::Due, &mut host).unwrap();
        assert_eq!((answer.end, answer.succeeded()), (None, false));
        assert_eq!(answer.errors, "wait\n");
        assert!(matches!(host.asked(), Some(Ask::End(Run(2)))));
    }

    #[test]
    fn a_longer_answer_than_any_real_one_is_not_kept() {
        let mut answer = Answer::default();
        let line = "x".repeat(LONGEST_ANSWER - 1);
        answer.add(Stream::Output, &line);
        assert_eq!(answer.output.len(), LONGEST_ANSWER);
        answer.add(Stream::Output, "");
        assert_eq!(answer.output.len(), LONGEST_ANSWER);
    }
}
