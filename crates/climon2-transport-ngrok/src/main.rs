//! The executable `climon2-transport-ngrok`.
use climon2_transport_ngrok::{Ngrok, PLUGIN};
use std::process::ExitCode;

fn main() -> ExitCode {
    climon2_plugin_base::main::<Ngrok>(&PLUGIN)
}
