<div align="center">

<img src="assets/climon2.png" alt="climon2: two interlocked carabiners above the name" width="280" />

# climon2

**Run all your terminal sessions from one terminal, and know the moment one of them needs you.**

<!-- readme-gen:start:badges -->
[![Checks](https://img.shields.io/github/actions/workflow/status/jackgeek/climon2/check.yml?branch=main&style=flat&label=checks&logo=githubactions&logoColor=white)](https://github.com/jackgeek/climon2/actions/workflows/check.yml)
[![License](https://img.shields.io/github/license/jackgeek/climon2?style=flat)](LICENSE)
![Rust 1.96](https://img.shields.io/badge/rust-1.96-orange?style=flat&logo=rust&logoColor=white)
![Platforms](https://img.shields.io/badge/platforms-macOS%20%7C%20Linux%20%7C%20Windows%2011-blue?style=flat)
![Last commit](https://img.shields.io/github/last-commit/jackgeek/climon2?style=flat)
<!-- readme-gen:end:badges -->

<!-- readme-gen:start:tech-stack -->
<img src="https://skillicons.dev/icons?i=rust,linux,apple,windows&theme=dark" alt="Rust, on Linux, macOS and Windows" />
<!-- readme-gen:end:tech-stack -->

</div>

You have a build running, tests in another tab, a dev server, and a couple of
AI coding agents working away. You keep flicking between windows to see
whether anything has finished or is waiting for an answer. **climon2 does that
watching for you.**

Each command runs in a climon2 **session**. The **monitor** is one terminal
that tracks every session.

<img src="https://capsule-render.vercel.app/api?type=rect&color=gradient&customColorList=0,1&height=1" width="100%" />

## Highlights

<table>
<tr>
<td width="50%" valign="top">

### 🔀 Switch from one place
Open the session list, type a few letters to find a session, and press Enter.
You are now typing into it, as if it were a normal terminal.

</td>
<td width="50%" valign="top">

### 🔔 Know when a session needs you
climon2 watches each session's output. When a busy session goes quiet, such as
a build that finished or an agent waiting for an answer, a notice pops up, the
bell rings, and the session moves to the top of the list.

</td>
</tr>
<tr>
<td width="50%" valign="top">

### ⚡ Jump straight to it
One key takes you to the session that most recently started needing attention.

</td>
<td width="50%" valign="top">

### 🌙 Leave sessions running
Sessions keep going when you switch away, or when you close the monitor. Open
it again later and pick up where you left off.

</td>
</tr>
<tr>
<td width="50%" valign="top">

### 🌐 Other machines too
Pair once with a one-time PIN, and a build server's sessions show in the same
list, with the machine's name beside each.

</td>
<td width="50%" valign="top">

### 💻 macOS, Linux and Windows
macOS 15 or newer, x86_64 Linux and x86_64 Windows 11.

</td>
</tr>
</table>

## Quick start

Install climon2 (macOS 15+ or x86_64 Linux) and add it to your PATH. On
x86_64 Windows 11, see [Windows](docs/for-humans/guide/install.md#windows)
instead.

```sh
curl -fsSL https://github.com/jackgeek/climon2/releases/latest/download/install.sh | /bin/bash
export PATH="$HOME/.local/share/climon2:$PATH"
```

Start a few sessions in the background. `--detached` starts a session without
showing it:

```sh
c2 exec --detached make test
c2 exec --detached npm run dev
c2 exec --detached bash
```

Open the monitor:

```sh
c2 monitor
```

<img src="https://capsule-render.vercel.app/api?type=rect&color=gradient&customColorList=0,1&height=1" width="100%" />

## Monitor keys

Every monitor key starts with the **escape prefix**, Ctrl+]. Press Ctrl+],
let go, then press the key:

| Keys | Action |
| --- | --- |
| Ctrl+] then `s` | Open the session list |
| Ctrl+] then `j` | Jump to the session that needs attention |
| Ctrl+] then `l` | Open the links dialog |
| Ctrl+] then `c` | Send the session's last copy to your clipboard |
| Ctrl+] then `?` | Show the keys |
| Ctrl+] then `x` | Exit the monitor; sessions keep running |

In the session list, type to search (by status, machine and title), use the arrow keys to move, Enter to
switch, Esc to cancel, and Del to end a session. Everything else you type goes
to the session you are viewing.

## Sessions on other machines

Run a **relay** on another machine, such as a build server, to see its
sessions in your monitor too. You pair the two once, with a one-time PIN, and
then they link on their own.

```sh
c2 relay                              # on the server: press p for a PIN
c2 monitor pair buildbox.lan:7222     # here: type the PIN when asked
```

At first a relay listens only on its own machine (`127.0.0.1:7222`), so you
choose addresses the other machine can reach with `c2 relay --listen
<ip>:<port>`, once per address, such as `c2 r -l 0.0.0.0:7222 -l [::]:7222`
for IPv4 and IPv6. Later relays listen there again until you choose
otherwise. On Windows the relay warns you when a firewall may block an
address. Each remote session shows in the session list with its machine's
name in its own column, and you control it as you do a local one. A copy a
remote session makes is offered through Ctrl+] then `c`, and its toast names
the machine.

Ctrl+] then `l` opens the **links dialog**, where you pair, disconnect,
reconnect, rename and forget relays; the `c2 monitor` verbs `pair`, `list`,
`edit`, `disconnect`, `reconnect` and `forget` (`p`, `l`, `e`, `d`, `r`, `f`)
do the same from a shell. A session whose link is lost shows why in place of
its status, and the monitor redials. The links protect your sessions from
anyone on the network but not from traffic analysis, nor from an administrator
of either machine, and the `links/` folder in the climon2 home holds the keys,
so copying a home clones them. [Sessions on other machines](docs/for-humans/guide/links.md)
has the details.

## Without the monitor

You can also use one session at a time, in any terminal:

| Command | Short | What it does |
| --- | --- | --- |
| `c2 exec <command>` | `c2 e` | Start a session and show it here |
| `c2 exec --keep <command>` | `c2 e -k` | Start a session that keeps running when you close this terminal, and show it here |
| `c2 exec --detached <command>` | `c2 e -d` | Start a session in the background and print its ID |
| `c2 exec --name <name> <command>` | `c2 e -N <name>` | Start a session with a name, which `c2 list` and the monitor show |
| `c2 attach <id>` | `c2 a` | Show a running session here |
| `c2 list` | `c2 l` | List running sessions |
| `c2 kill <id>` | `c2 k` | End a session |
| `c2 monitor` | `c2 m` | Open the monitor |
| `c2 relay [--listen <ip>:<port>]...` | `c2 r -l` | Offer this machine's sessions to a monitor on another machine |
| `c2 home` | `c2 h` | Show the climon2 home and the computer that owns it |
| `c2 home release [--force]` | `c2 h release -f` | Let another computer claim the climon2 home |
| `c2 config [--defaults \| --changed] [<path>]` | `c2 c -d` | Show every setting: your value, its default and what it does |
| `c2 config set <path> <value>` | `c2 c set` | Set one setting in `config.toml`, keeping the rest of the file as you wrote it |
| `c2 config unset <path>` | `c2 c unset` | Remove one setting from `config.toml`, so its default applies |

Every option has a one-letter short form, such as `-k` for `--keep`. Run
`c2 -h` for the full list, or `c2 -h <command>` for one command's.

Press Ctrl+] then `d` to step away from a session (detach); it keeps running.
An ID can be shortened to its first few characters.

<img src="https://capsule-render.vercel.app/api?type=rect&color=gradient&customColorList=0,1&height=1" width="100%" />

## How it fits together

<!-- readme-gen:start:architecture -->
This diagram shows the programs that run when you use climon2, and leaves out
installing and the libraries they share. An arrow runs from the program that
starts or connects to another, to that other.

```mermaid
flowchart LR
    you(["⌨️ Your terminal"])
    c2["🚀 c2"]
    monitor["🖥️ Monitor"]
    daemon["⚙️ Session daemon"]
    command(["📦 Your command"])
    relay["🌐 Relay"]
    remote["⚙️ Session daemon"]

    you --> c2
    c2 -->|"exec"| daemon
    c2 -->|"monitor"| monitor
    daemon --> command
    monitor --> daemon
    monitor -->|"link"| relay
    subgraph other["Another machine"]
        relay --> remote
    end
```

| Program | Purpose |
| --- | --- |
| Your terminal | Where you type `c2`. |
| `c2` | The command you type. It starts sessions and opens the monitor. |
| Session daemon | A background program that owns one session's terminal and keeps its command running. There is one for each session. |
| Your command | What you asked a session to run, such as `make test`. |
| Monitor | Shows one session at a time and switches between all of them. |
| Relay | Offers another machine's sessions to your monitor over a paired link. |
<!-- readme-gen:end:architecture -->

[Executables and dynamic libraries](docs/for-humans/architecture/runtime-artifacts.md)
has the full picture, and
[workspace crates](docs/for-humans/architecture/crate-relationships.md) shows
how the code is divided.

## Project structure

<!-- readme-gen:start:tree -->
```
📦 climon2
├── 📂 crates/             # 22 Rust crates: the programs, their libraries and test tooling
├── 📂 xtask/              # cargo xtask: tests, checks and the quality gates
├── 📂 docs/
│   ├── 📂 for-humans/     # user guide, protocols, behaviour and architecture
│   └── 📂 adr/            # architecture decision records
├── 📂 tools/              # scripts that CI and the quality gates use
├── 📂 .github/workflows/  # checks, quality gates and releases
├── 📄 install.sh          # installer for macOS and Linux
├── 📄 install.ps1         # installer for Windows
└── 📄 GLOSSARY.md         # what every climon2 term means
```
<!-- readme-gen:end:tree -->

## Project health

<!-- readme-gen:start:health -->
| Category | Status | Score | What it rests on |
|:---------|:------:|------:|:-----------------|
| Tests | ████████████████████ | 100% | About 5,400 Rust tests, run in CI on Linux, macOS and Windows |
| CI/CD | ████████████████████ | 100% | 11 workflows: checks on every push, and a release on each version tag |
| Type safety | ████████████████████ | 100% | Rust, with Clippy warnings treated as errors |
| Documentation | ████████████████████ | 100% | User guide, protocol and behaviour specifications, and 24 decision records |
| Coverage | ████████████████████ | 100% | Coverage feeds a CRAP limit on every shipped function, beside a mutation gate |

> **Overall: 100%** by this generator's checklist, which asks only whether each practice is present.
<!-- readme-gen:end:health -->

<img src="https://capsule-render.vercel.app/api?type=rect&color=gradient&customColorList=0,1&height=1" width="100%" />

## Learn more

- The [user guide](docs/for-humans/guide/README.md) covers installing,
  the monitor, sessions on other machines, every command, configuration and known limitations.
- [Development and releases](docs/for-humans/development.md) is for people
  who want to work on climon2.
- The [documentation index](docs/for-humans/README.md) lists everything else,
  including the protocols and the design.

## Contributing

[Development and releases](docs/for-humans/development.md) explains how to
build, test and check a change.

## License

climon2 is open source software under the [MIT License](LICENSE).

<!-- readme-gen:start:footer -->
<div align="center">

<img src="https://capsule-render.vercel.app/api?type=waving&color=gradient&customColorList=0,1&height=100&section=footer" width="100%" />

**Built by [contributors](https://github.com/jackgeek/climon2/graphs/contributors)**

</div>
<!-- readme-gen:end:footer -->
