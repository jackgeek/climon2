fn main() -> std::process::ExitCode {
    climon2_core::test_hook_marker!();
    let status = climon2_relay::run(std::env::args_os().skip(1)).unwrap_or_else(|error| {
        eprintln!("climon2: error: {error}");
        error.code
    });
    climon2_relay::leave(status as u8)
}
