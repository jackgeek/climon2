//! What a web monitor prints on its terminal, as a test expects it.
use super::loopback_addresses;

/// What a web monitor printed: each line without its local date and time,
/// which every line starts with, as `2026-12-22 14:03:05 `.
///
/// # Panics
///
/// When a line does not start with a date and time.
pub fn lines(printed: &[u8]) -> Vec<String> {
    let text = String::from_utf8(printed.to_vec()).expect("UTF-8 on stdout");
    let undated = |line: &str| {
        let (stamp, rest) = line.split_at_checked(20).unwrap_or((line, ""));
        let shape: String = stamp
            .chars()
            .map(|c| if c.is_ascii_digit() { '0' } else { c })
            .collect();
        assert_eq!(shape, "0000-00-00 00:00:00 ", "{text}");
        rest.to_owned()
    };
    text.lines().map(undated).collect()
}

/// The line a web monitor on `port` prints once it listens, without its
/// date and time (see [`lines`]).
pub fn start_line(port: u16) -> String {
    let addresses: Vec<_> = loopback_addresses(port)
        .iter()
        .map(ToString::to_string)
        .collect();
    format!(
        "c2 web: listening on {}. Press Ctrl+C to stop.",
        addresses.join(" and ")
    )
}

/// The advice every start ends with (resolution #1014, item 31), as a line
/// without its date and time.
pub const ADVICE_LINE: &str = "c2 web: Stop the transport when you stop the web monitor, and \
    take particular care on a machine other people can log in to.";

/// The lines a web monitor on `port` prints of `localhost` when it starts,
/// without their dates and times: the address, and what the web monitor
/// cannot tell of it.
pub fn localhost_lines(port: u16) -> [String; 2] {
    [
        format!("c2 web:   http://localhost:{port}"),
        "c2 web:       The web monitor cannot tell what forwards to this port: whatever does \
         is served as localhost, and only a paired browser gets in."
            .to_owned(),
    ]
}

/// What a web monitor prints of notifications when it starts in a home
/// where no browser has them on and the setting lists no host, without
/// its date and time (see [`lines`]).
pub const NOTIFICATIONS_LINE: &str = "c2 web: notifications: browsers that have them on: 0. They \
    go only to the push services of Apple, Google, Microsoft and Mozilla.";

/// Everything a web monitor on `port` with no public address prints once
/// it listens, without the dates and times: [`start_line`], the lines of
/// `localhost`, the advice and [`NOTIFICATIONS_LINE`].
pub fn start_lines(port: u16) -> Vec<String> {
    let [address, forwarded] = localhost_lines(port);
    vec![
        start_line(port),
        address,
        forwarded,
        ADVICE_LINE.to_owned(),
        NOTIFICATIONS_LINE.to_owned(),
    ]
}

/// What a web monitor that has a log prints last, before the log's path and
/// without its date and time (see [`lines`]).
pub const LAST: &str = "c2 web: stopped; the log is ";
