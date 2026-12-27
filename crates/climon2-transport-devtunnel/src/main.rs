//! The executable `climon2-transport-devtunnel`.
use climon2_transport_devtunnel::{Devtunnel, PLUGIN};
use std::process::ExitCode;

fn main() -> ExitCode {
    climon2_plugin_base::main::<Devtunnel>(&PLUGIN)
}
