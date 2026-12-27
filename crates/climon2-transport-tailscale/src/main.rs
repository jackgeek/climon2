//! The executable `climon2-transport-tailscale`.
use climon2_transport_tailscale::{PLUGIN, Tailscale};
use std::process::ExitCode;

fn main() -> ExitCode {
    climon2_plugin_base::main::<Tailscale>(&PLUGIN)
}
