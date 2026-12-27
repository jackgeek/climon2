# climon2-transport-tailscale

climon2's own [transport plugin](../../docs/for-humans/behaviour/transport-plugin/README.md)
for Tailscale, installed in the version folder with its metadata file
`climon2-transport-tailscale.toml`. A user's private network of machines on
Tailscale is their **tailnet**.

## What it does

| Where it runs | What it does |
|---|---|
| Beside a hub monitor | Turns a relay's address on the tailnet into addresses to dial. |
| Beside a relay | Has Tailscale forward the relay's port on the tailnet, and reports where. |
| Beside the web monitor ([#2420](https://github.com/jackgeek/climon2/issues/2420)) | Not built: it reports `failed`, "this climon2 cannot set up a Tailscale path yet", and starts no program. |

It drives the user's own `tailscale` program, version
1.104.2 or later: `tailscale version` once, then `tailscale status --json`
5 seconds after each answer, `tailscale login` when the machine is signed
out, and [beside a relay](#beside-a-relay) `tailscale serve`. It never runs
`tailscale up` or `down` and leaves nothing running.

- **Finding the program.** The `program` option, a full path, or else `PATH`,
  then on macOS
  `/Applications/Tailscale.app/Contents/MacOS/Tailscale` and on Windows
  `%ProgramFiles%\Tailscale\tailscale.exe`. It never looks in the working
  directory. A program that is missing, will not run or is too old is
  `retrying` with `provider-missing`, and is looked for again every 60 seconds.
- **State.** `up` when Tailscale runs, and beside a relay once the relay can be
  reached. `sign-in-needed` when it is signed out,
  waits for an administrator's approval, or this machine's key has expired.
  `retrying` with `provider-error` when Tailscale is turned off, is starting,
  or does not answer within 15 seconds.
- **Addresses,** beside a hub monitor. A relay's address is `host:port`. A host that names a machine
  of this tailnet, by its full name, its short name or one of its addresses,
  becomes that machine's addresses, IPv4 first, with the same port. That works
  with Tailscale's own name service (MagicDNS) turned off. Any other host comes
  back unchanged.
- **When to ask,** beside a hub monitor. Until Tailscale runs every address is `not-ready`. Each time
  it starts to run the plugin sends `ready`.

## Beside a relay

The relay stays on loopback. The plugin runs

```sh
tailscale serve --tcp=<port> tcp://127.0.0.1:<port>
```

in the foreground, with the relay's port as both, and never with `--bg`.
Tailscale takes the forward down when the command ends, so it is gone with the
plugin. The address reported is the machine's tailnet name, from the status, and
the port. The options `funnel` and `https_port` change nothing here, and the
user is never prompted about certificates.

- **A relay that is in the tailnet itself.** The contract gives a plugin the
  relay's port and not the address it listens on. So before the first forward,
  the plugin asks the system whether the port is taken at one of the machine's
  tailnet addresses. If it is, it starts nothing and only reports, and asks
  again at each status. It dials nothing. Any program with that port there
  counts as the relay.
- **When it is up.** Once the command prints `Press Ctrl+C to exit`. No other
  word of its output is read, except to say why it failed.
- **A forward that fails.** The state is `retrying` with `provider-error` and
  the last line the command printed as an error. The next forward is tried
  after 1 second, then after twice as long each time, up to 60. One that lasted
  60 seconds starts that again from 1. A command that has not said that it
  serves after 15 seconds has failed too.
- **Not allowed.** When Tailscale refuses this user, the message names
  `sudo tailscale set --operator=$USER`. On Windows, which has no operator, it
  is Tailscale's own line.
- **When Tailscale stops.** The forward ends when the status says that Tailscale
  does not run or needs a sign-in. A status that does not come leaves it alone,
  so links through it stay.

Limits:

- Tailscale forwards to `127.0.0.1`. A relay that listens only on `[::1]` or on
  an address of the local network is reported `up` at an address that does not
  reach it.
- With MagicDNS off, a hub can dial the name only through this plugin.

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
- **A status that does not come.** One or two in a row change nothing: the
  state is `retrying` until the next answer, the prompt and
  `tailscale login` stay, and the user is not asked again. The third in a row
  ends the sign-in. So does the `tailscale` program being gone, at once. The
  next sign-in begins when Tailscale says that it is signed out.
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
process, and `tests/sign_in_runs.rs` with the provider stand-in (TS-04, FP-07).
`tests/relay.rs` and `tests/relay_runs.rs` do the same for the relay end
(TS-02, TS-05). `src/serve.rs` keeps one foreground `tailscale serve` running
whatever its arguments, and `src/tailnet.rs` holds the status and the sign-in,
so the web role can be built on both. The tests that start the plugin with climon2's own code are in
`climon2-plugin-host/tests/plugin/first_party.rs`.

**No test runs the real `tailscale`.** The provider stand-in plays the scripts
in `tests/scripts/`, whose machines, names and addresses are invented. Each says
where its shape was measured.
