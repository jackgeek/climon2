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
1.104.2 or later: `tailscale version` once, then `tailscale status --json`
5 seconds after each answer, and `tailscale login` when the machine is signed
out. It never runs `tailscale up` or `down`, forwards nothing and leaves
nothing running.

- **Finding the program.** The `program` option, a full path, or else `PATH`,
  then on macOS
  `/Applications/Tailscale.app/Contents/MacOS/Tailscale` and on Windows
  `%ProgramFiles%\Tailscale\tailscale.exe`. It never looks in the working
  directory. A program that is missing, will not run or is too old is
  `retrying` with `provider-missing`, and is looked for again every 60 seconds.
- **State.** `up` when Tailscale runs. `sign-in-needed` when it is signed out,
  waits for an administrator's approval, or this machine's key has expired.
  `retrying` with `provider-error` when Tailscale is turned off, is starting,
  or does not answer within 15 seconds.
- **Addresses.** A relay's address is `host:port`. A host that names a machine
  of this tailnet, by its full name, its short name or one of its addresses,
  becomes that machine's addresses, IPv4 first, with the same port. That works
  with Tailscale's own name service (MagicDNS) turned off. Any other host comes
  back unchanged.
- **When to ask.** Until Tailscale runs every address is `not-ready`. Each time
  it starts to run the plugin sends `ready`.

## Signing in

Signed out, the plugin runs `tailscale login` with no other argument and
shows the address it prints through a
[`show`](../../docs/for-humans/protocol/transport-plugin/show.md) prompt of
its host. The login itself stays with Tailscale: the plugin never sees it,
stores nothing, and writes nothing about it to its standard error.

- **What is shown.** Only a line that is, whole, an address at
  `https://login.tailscale.com/a/` followed by up to 64 letters and digits.
  Nothing else `tailscale login` prints reaches the user. If it prints
  another address, the plugin ends the run and tells the user to sign in with
  `tailscale login` themselves. A tailnet that signs in somewhere else is
  signed in that way.
- **When the prompt goes.** The plugin withdraws it with `prompt-done` when
  Tailscale runs, however the sign-in was completed, and when the machine
  stops needing one for another reason. Tailscale's state decides, not the
  user dismissing the prompt.
- **Backing out.** If the user backs out of the address, the plugin ends
  `tailscale login` at once and begins again at the first status 60 seconds
  later. A run that fails is tried again in the same way.
- **A host with nowhere to prompt.** The plugin ends the run, starts no other,
  and stays in `sign-in-needed` until the user signs in themselves.
- **Waiting for approval.** The state carries the message "Tailscale is
  waiting for an administrator of your tailnet to approve this machine.", and
  a prompt shows the same sentence, since the host shows no message beside
  `Sign-in needed`. No sign-in is run.
- **An expired key.** The state alone. `tailscale login` is run only for a
  machine that is signed out.
- **Refused.** When Tailscale does not let this user sign in, the prompt and
  the state's message say to run `sudo tailscale login`. On Windows, which has
  no `sudo`, they say to sign in with `tailscale login`.
- **Stopping.** The run of `tailscale login` ends with the plugin: at `stop`,
  and when its standard input closes.

Each notice is shown once. One the user has read is not shown again while it
still holds.

## Working on it

[`climon2-plugin-base`](../climon2-plugin-base/README.md) holds everything that
is not about Tailscale. `tests/contract.rs` keeps the list of every option this
plugin has ever shipped (FP-03), and `tests/hub.rs` runs the hub end on a clock
the test moves. `tests/sign_in.rs` plays the sign-in line by line with no
process, and `tests/sign_in_runs.rs` with the provider stand-in (TS-04, FP-07). The tests that start the plugin with climon2's own code are in
`climon2-plugin-host/tests/plugin/first_party.rs`.

**No test runs the real `tailscale`.** The provider stand-in plays the scripts
in `tests/scripts/`, whose machines, names and addresses are invented. Each says
where its shape was measured.
