# climon2-transport-tailscale

climon2's own [transport plugin](../../docs/for-humans/behaviour/transport-plugin/README.md)
for Tailscale, installed in the version folder with its metadata file
`climon2-transport-tailscale.toml`. A user's private network of machines on
Tailscale is their **tailnet**.

## What it does

| Where it runs | What it does |
|---|---|
| Beside a hub monitor | Turns a relay's address on the tailnet into addresses to dial. |
| Beside a relay ([#2419](https://github.com/jackgeek/climon2/issues/2419)) and beside the web monitor ([#2420](https://github.com/jackgeek/climon2/issues/2420)) | Not built: it reports `failed`, "this climon2 cannot set up a Tailscale path yet", and starts no program. |

Beside a hub monitor it drives the user's own `tailscale` program, version
1.104.2 or later, and only reads: `tailscale version` once, then `tailscale
status --json` 5 seconds after each answer. It never runs `tailscale up` or
`down`, forwards nothing and leaves nothing running.

- **Finding the program.** The `program` option, a full path, or else `PATH`,
  then on macOS
  `/Applications/Tailscale.app/Contents/MacOS/Tailscale` and on Windows
  `%ProgramFiles%\Tailscale\tailscale.exe`. It never looks in the working
  directory. A program that is missing, will not run or is too old is
  `retrying` with `provider-missing`, and is looked for again every 60 seconds.
- **State.** `up` when Tailscale runs. `sign-in-needed` when it is signed out,
  waits for an administrator's approval, or this machine's key has expired;
  the prompt that shows where to sign in is
  [#2418](https://github.com/jackgeek/climon2/issues/2418). `retrying` with
  `provider-error` when Tailscale is turned off, is starting, or does not
  answer within 15 seconds.
- **Addresses.** A relay's address is `host:port`. A host that names a machine
  of this tailnet, by its full name, its short name or one of its addresses,
  becomes that machine's addresses, IPv4 first, with the same port. That works
  with Tailscale's own name service (MagicDNS) turned off. Any other host comes
  back unchanged.
- **When to ask.** Until Tailscale runs every address is `not-ready`. Each time
  it starts to run the plugin sends `ready`.

## Working on it

[`climon2-plugin-base`](../climon2-plugin-base/README.md) holds everything that
is not about Tailscale. `tests/contract.rs` keeps the list of every option this
plugin has ever shipped (FP-03), and `tests/hub.rs` runs the hub end on a clock
the test moves. The tests that start the plugin with climon2's own code are in
`climon2-plugin-host/tests/plugin/first_party.rs`.

**No test runs the real `tailscale`.** The provider stand-in plays the scripts
in `tests/scripts/`, whose machines, names and addresses are invented. Each says
where its shape was measured.
