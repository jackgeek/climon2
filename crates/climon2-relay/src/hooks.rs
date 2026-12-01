//! Test-only hooks: compiled only with `test-hooks`, which release builds
//! never enable (ADR 0004).

/// How far the relay's long timers are moved on (#515): by the
/// milliseconds held in the file `CLIMON2_RELAY_CLOCK` names, so that a
/// packaged scenario can wait out a minute or a day (monitor-link
/// acceptance, Durations). Without the variable, or with a file that
/// holds no number, they are not moved.
pub(crate) fn moved() -> std::time::Duration {
    let file = std::env::var_os("CLIMON2_RELAY_CLOCK");
    let held = file.and_then(|file| std::fs::read_to_string(file).ok());
    let millis = held.and_then(|held| held.trim().parse().ok());
    std::time::Duration::from_millis(millis.unwrap_or(0))
}

#[cfg(test)]
mod tests {
    /// Without `CLIMON2_RELAY_CLOCK`, which no unit test sets, the relay's
    /// long timers are not moved at all.
    #[test]
    fn without_the_variable_the_timers_are_not_moved() {
        assert_eq!(std::env::var_os("CLIMON2_RELAY_CLOCK"), None);
        assert_eq!(super::moved(), std::time::Duration::ZERO);
    }
}
