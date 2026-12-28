//! The loop of a session's script that shows its terminal's size, for the
//! suites that wait until a host shows a session at a size.
//!
//! A terminal that clears only its screen keeps what was on it in its
//! history, and one that grows a row takes its top row back from there. A
//! session that cleared only its screen before each size would so leave
//! every size it showed in the history of the daemon's terminal; when the
//! session grew a row, the host would show an old size again before the
//! program had said the new one, and a wait for a size the session had
//! before would pass on that old line (#2000, #2012). So the loop clears
//! the history with the screen, and a size on the host is one the program
//! has just said.

/// Bash that, until `$HOME/finish` exists, looks at its terminal's size
/// every 50 ms. Each time the rows and columns change it clears its screen
/// and its history, shows `<label> <rows> <cols>` in the top row and runs
/// `changed`, where `$s` is `<rows> <cols>`. Every turn it then runs `each`.
/// Either may be empty; neither ends with `;`.
pub fn sizes_loop(label: &str, changed: &str, each: &str) -> String {
    let show = format!("printf '\\033[H\\033[2J\\033[3J{label} %s' \"$s\"");
    let statements = |list: &[&str]| -> String {
        let said = list.iter().filter(|statement| !statement.is_empty());
        said.map(|statement| format!("{statement}; ")).collect()
    };
    let shown = statements(&[&show, changed, "p=$s"]);
    let turn = statements(&[each, "sleep 0.05"]);
    format!(
        "p=; until [ -e \"$HOME/finish\" ]; do s=$(stty size </dev/tty); \
         if [ \"$s\" != \"$p\" ]; then {shown}fi; {turn}done"
    )
}
