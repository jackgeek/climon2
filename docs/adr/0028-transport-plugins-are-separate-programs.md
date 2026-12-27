# Transport plugins are separate programs

The [web monitor](../../GLOSSARY.md#web-monitor) and a [relay](../../GLOSSARY.md#monitor-links) each need a network path that climon2 does not provide, and users want to get one from Tailscale, a dev tunnel, ngrok, SSH or a service of their own. We decided that a [transport plugin](../../GLOSSARY.md#protocol-and-plugin-concepts) is a separate program that climon2 starts and talks to over its standard input and output, that only the user chooses it, and that it sets up a path but never carries session traffic through itself or decides who gets in. Decided on the map [#895](https://github.com/jackgeek/climon2/issues/895) (2026-12-11 to 2026-12-14) and specified in [#2370](https://github.com/jackgeek/climon2/issues/2370). The [contract reference](../for-humans/protocol/transport-plugin/README.md) says how much of it is implemented.

In this ADR the **host** is the climon2 program that starts a plugin: a monitor, the web monitor or the relay.

## Why a separate program

- **Any language.** An author only reads and writes lines of text. Nothing ties them to Rust, a C interface or a toolchain.
- **Provider tools need supervising.** Three of climon2's own four plugins must run another program and keep it up, which a program can do and a confined module cannot.
- **Isolation of faults and secrets.** The monitor is a library inside its client's process ([ADR 0011](0011-monitor-library-and-client-embedding.md)), which holds link keys and session traffic. A separate program is sent only what the contract sends, cannot take the monitor down by crashing, and can be killed at a deadline.

## What was decided

- **One contract for all.** climon2's own plugins, `tailscale`, `devtunnel`, `ngrok` and `ssh`, are separate programs too. They use the public contract, with no compiled-in shortcut and no private message, so they stay honest examples of it.
- **Control only.** For a monitor link the plugin supplies addresses and the monitor dials them itself. For the web monitor it makes the loopback port reachable, and the browser's traffic goes through the provider's own tool.
- **Only the user selects a plugin.** The user names it in a setting, a flag or a relay's saved record. An address, a pairing, a peer's message or another plugin never can. Every plugin is off until named, climon2's own included, and climon2 never substitutes another. Each name has one possible file, in one of two fixed places, never on `PATH`.
- **A metadata file.** Each plugin has a small TOML file beside its executable that states its roles, ends and options, so climon2 can list it, and leave out one that does not fit, without starting it.
- **JSON-RPC over JSON lines.** Messages are a strict subset of JSON-RPC 2.0, one JSON object per line: every language can read it, and requests can go both ways. The contract has its own version, apart from climon2's releases, and its growth rules are fixed at version 1. The [contract reference](../for-humans/protocol/transport-plugin/README.md) holds them.
- **Sign-in goes through the host.** A plugin asks the host to show a message or ask a question. The host labels the prompt with the plugin's name, shows it only on the serving machine, never stores or logs the answer, and gives it only to that plugin.
- **The host starts, owns and stops it.** One long-lived process serves one role, and for a link one end. Each monitor owns its own plugin processes and shares none with other monitors, which stay unaware of each other. The relay owns one for all its hub homes. An established link is never cut because of what a plugin says or because it crashed.
- **Stdin closing means stop.** When its standard input closes, a plugin takes down everything it started and exits. That one rule covers a host that exits and one that is killed. On Linux a guard process the host starts beside the plugin also ends the plugin, and everything in its process group, when its host dies, and on Windows a job does.

## Trust

- **The host keeps every decision about who gets in**, whatever a plugin says. For the web monitor that is the credential, the per-browser sessions, the `Host` and `Origin` checks, the attempt limits, revocation, the loopback bind and the port. For a link it is the pinned key, the handshake, the dial bounds and the backoff. An identity a provider reports never eases or replaces pairing: the contract has no message for one.
- **A plugin is given only what its work needs.** It never receives link keys, PINs, invitations, pairing codes, the list of paired browsers or session traffic from climon2.
- **Its output is trusted in intent, not in form.** The host checks it, limits its size and strips control characters before using or showing it.
- **The credential rule.** A provider's credentials are kept in the provider's own store, or where it has none in the operating system's credential store. They are never in `config.toml`, the climon2 home or any plain file.
- **Private by default.** A plugin starts in the most private mode its provider offers, and opens wider only through an option the user wrote.
- **Safe for anyone to run.** A plugin has no raised privileges, never prints or returns a stored secret, and has no control interface of its own. It cannot prove who started it, and does not need to, because it has no authority of its own.

The last three bind climon2's own plugins and are rules for other authors, which climon2 cannot enforce.

## Windows

- **The file check.** Before every start, the executable, the metadata file and their folder must be owned by the user, Administrators, SYSTEM or TrustedInstaller, and give nobody else more than read and execute. A missing access list fails. Nothing is repaired.
- **Why it is looser than [ADR 0013](0013-windows-link-security.md)'s.** `links/` holds secrets, so that ADR demands one exact descriptor. A plugin file holds no secret: it only must not be replaceable by another account, so the check asks who may write. A file the user copies into place inherits its folder's access list and could never match the exact descriptor. The default install and profile folders pass as they are.
- **Links are refused.** Each of the three is refused when it is a link of any kind. On Unix a symbolic link is resolved and its target checked.
- **A job for each start.** The plugin runs in its own kill-on-close job, with breakaway not allowed. The host ends that job whenever the plugin's process has exited, so nothing left over runs beside a restarted plugin. The plugin inherits only its three pipes.
- **A hidden console.** The plugin has a console of its own with no window. It never shares the monitor's, so it can neither read the user's keys from it nor draw over it.
- **Script plugins.** Windows does not read a script's `#!` line, so the metadata file may name interpreters. The host finds one on `PATH` and starts it with the script's path and the one fixed argument, `serve`. The script, its metadata file and their folder are checked; the interpreter is not, as a provider's program is not.
- **Microsoft Store shortcuts are skipped** when looking for an interpreter. Programs started through one can end up outside the job, which would break the promise that everything a plugin started ends with it. A shortcut may also be only a placeholder for a program that is not installed.

## Considered options

- **A trait compiled into climon2:** rejected. Only climon2's own contributors could add a transport, and its faults would be the monitor's.
- **A dynamic library:** rejected. It ties authors to Rust or a frozen C interface, and runs inside the process that holds link keys and session traffic, where a crash ends the monitor.
- **A WebAssembly module:** rejected. It ties authors to its toolchain, and could supervise a provider's program only through a second frozen interface to the host.
- **One process per request:** rejected. A transport has to be kept up, and its changes, such as an expired sign-in, have to be reported between requests.
- **Plugins shared between monitors:** rejected. Monitors would have to coordinate. The cost accepted is a path per monitor.

## Consequences

- **There is no sandbox.** A plugin runs as the user, with the user's full authority. The contract limits what climon2 gives a plugin and accepts from it, not what the plugin can do. Installing someone else's plugin is running their program as yourself, and the user guide must say so.
- **A plugin can only help.** One that is missing, broken or refused is a warning and costs only its own contribution: addresses typed by hand keep working.
- **Several instances of a plugin may run for one home**, so an author cannot assume a fixed local port or take a home-wide lock.
- **macOS has no signal for a parent's death.** A third-party plugin there that ignores its standard input closing can outlive a host that was killed. climon2's own plugins obey it. Linux has such a signal, but it ends one process and not what that process started, so the host uses a guard process there instead (#2396). The guard needs Linux 5.9; on an older kernel Linux has the limit macOS has.
- **A Windows script plugin has a limit.** climon2 controls only the file it starts, so an interpreter or launcher that hands the script to a packaged program can leave the script's children running.
- **Third parties will build on the contract.** Once a release ships it, changing the form or breaking version 1 breaks their plugins. Until then it may still change.
