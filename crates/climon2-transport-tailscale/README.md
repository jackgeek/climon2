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
| Beside the web monitor ([#2420](https://github.com/jackgeek/climon2/issues/2420)) | Has Tailscale serve the web monitor over HTTPS to the tailnet, or with one written option to the internet, and reports the address. No climon2 program starts it there yet ([#2411](https://github.com/jackgeek/climon2/issues/2411)). |

It drives the user's own `tailscale` program, version
1.104.2 or later: `tailscale version` once, then `tailscale status --json`
5 seconds after each answer, `tailscale login` when the machine is signed
out, [beside a relay](#beside-a-relay) `tailscale serve`, and
[beside the web monitor](#beside-the-web-monitor) `tailscale serve` or
`tailscale funnel`. It never runs
`tailscale up` or `down` and leaves nothing running.

- **Finding the program.** The `program` option, a full path, or else `PATH`,
  then on macOS
  `/Applications/Tailscale.app/Contents/MacOS/Tailscale` and on Windows
  `%ProgramFiles%\Tailscale\tailscale.exe`. It never looks in the working
  directory, and on Windows it runs only an `.exe`, also when the option
  names another file. A program that is missing, will not run or is too old is
  `retrying` with `provider-missing`, and is looked for again every 60 seconds.
- **State.** `up` when Tailscale runs, and beside a relay or the web monitor
  once that can be reached. `sign-in-needed` when it is signed out,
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

## Beside the web monitor

The web monitor stays on loopback. The plugin runs one of these in the
foreground, never with `--bg`:

```sh
tailscale serve --https=443 http://127.0.0.1:<port>    # by default
tailscale funnel --https=443 http://127.0.0.1:<port>   # only with funnel = true
```

Tailscale takes it down when the command ends, so it is gone with the plugin.

| Option | What it does |
|---|---|
| none | Machines of the tailnet reach the web monitor, as the tailnet's own access rules allow. |
| `https_port = 8443` | The same on another port, for a machine that serves something else on 443. |
| `funnel = true` | Anyone on the internet can reach the web monitor's address. Only `true` does this: any other value is refused as `bad-options`, and without the option nothing opens it. |

- **The address** is `https://`, the machine's tailnet name from the status,
  and the port unless it is 443. Nothing the command prints is read as an
  address. A machine that gets another name is served anew under it.
- **The two facts** beside the address
  ([`state`](../../docs/for-humans/protocol/transport-plugin/state.md#the-two-facts-of-a-web-address))
  are those of the command that runs. `reads` is always `devices`, because the
  encryption ends on this machine with either. `reach` is `gated` for
  `tailscale serve` and `open` for `tailscale funnel`.
- **HTTPS certificates.** A tailnet has none until an administrator enables
  them. While the status names none, the plugin serves nothing. It shows a
  prompt with
  [Tailscale's page on enabling them](https://tailscale.com/docs/how-to/set-up-https-certificates),
  and goes on looking every 5 seconds. When a name appears it withdraws the
  prompt and serves, with no restart. Once the prompt is dismissed, and on a
  host with nowhere to show it, the state is `retrying` with the same words.
  The plugin never enables them itself. A status that does not come leaves the
  prompt as it is.
- **Funnel not allowed.** `funnel = true` in a tailnet whose policy does not
  allow this machine Funnel is `retrying`, with a message that says so. The
  plugin then serves nothing: it does not fall back to the tailnet.
- **A command that fails** or is refused, when it is up, and when Tailscale
  stops: as [beside a relay](#beside-a-relay). A port that is taken is one such
  failure, and `https_port` the way out.

Limits:

- With Funnel, the web monitor's own pairing is all that keeps strangers out.
- Certificates are public records, so the machine's name in the tailnet can be
  found by anyone once it has one
  ([Tailscale's page](https://tailscale.com/docs/how-to/set-up-https-certificates)
  says so).
- The plugin sets up its own address and does not look at what else the user
  has Tailscale serve or open on this machine.
- Funnel takes only the ports Tailscale allows it. Another `https_port` is
  refused by Tailscale and shown in its words.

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
  shows no other prompt of any kind,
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
(TS-02, TS-05), and `tests/web.rs` and `tests/web_runs.rs` for the web role
(TS-01, TS-05, TS-06, FP-06). `src/serve.rs` keeps one foreground command
running whatever its arguments, and `src/tailnet.rs` holds the status and the
sign-in; `src/relay.rs` and `src/web.rs` are built on both. The tests that start the plugin with climon2's own code are in
`climon2-plugin-host/tests/plugin/first_party.rs`.

**No test runs the real `tailscale`.** The provider stand-in plays the scripts
in `tests/scripts/`, whose machines, names and addresses are invented. Each says
where its shape was measured.
