//! Records a provider script from a real provider program. A contributor
//! runs it on purpose; no test and no gate runs it on a real provider.

fn main() -> std::process::ExitCode {
    climon2_provider_stand_in::record::main()
}
