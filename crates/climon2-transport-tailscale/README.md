# climon2-transport-tailscale

climon2's own [transport plugin](../../docs/for-humans/behaviour/transport-plugin/README.md)
for Tailscale, installed in the version folder with its metadata file
`climon2-transport-tailscale.toml`.

It does not drive Tailscale yet. It loads in every role it will serve, checks
its options, and then reports `failed` with `unsupported`: "this climon2 cannot
set up a Tailscale path yet". It starts no program. The hub end is
[#2417](https://github.com/jackgeek/climon2/issues/2417), signing in
[#2418](https://github.com/jackgeek/climon2/issues/2418), the relay end
[#2419](https://github.com/jackgeek/climon2/issues/2419) and the web role
[#2420](https://github.com/jackgeek/climon2/issues/2420).

[`climon2-plugin-base`](../climon2-plugin-base/README.md) holds everything that
is not about Tailscale. `tests/contract.rs` keeps the list of every option this
plugin has ever shipped (FP-03). The tests that start it with climon2's own
code are in `climon2-plugin-host/tests/plugin/first_party.rs`.
