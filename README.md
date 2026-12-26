<p align="center">
  <img src="assets/climon2.png" alt="climon2 logo: two linked carabiners" width="240">
</p>

# climon2

Run all your terminal sessions from one terminal, and know the moment one of
them needs you.

You have a build running, tests in another tab, a dev server, and a couple of
AI coding agents working away. You keep flicking between windows to see
whether anything has finished or is waiting for an answer. climon2 does that
watching for you.

Each command runs in a climon2 **session**. The **monitor** is one terminal
that tracks every session:

- **Switch between sessions from one place.** Open the sessions list, type a
  few letters to find a session, and press Enter. You are now typing into it,
  as if it were a normal terminal.
- **Find out when a session needs you.** climon2 watches each session's
  output. When a busy session goes quiet, such as a build that finished or an
  agent waiting for an answer, it needs your attention. A notice pops up in the
  corner, the bell rings, and the session moves to the top of the list.
- **Jump straight to it.** One key takes you to the session that most
  recently started needing attention.
- **Leave sessions running.** Sessions keep going when you switch away, or
  when you close the monitor. Open it again later and pick up where you left
  off.

<p align="center">
  <img src="assets/monitor.png" alt="The monitor: on the left a list of four sessions, one of them marked Needs attention; on the right the session being viewed, a test run; in the corner a notice naming the session that needs attention" width="800">
</p>

## Quick start

climon2 is not released yet, so for now you build it from source. It runs on
macOS 15 or newer, x86_64 Linux with glibc 2.39 or newer, and x86_64
Windows 11 (build 26100 or newer).

You need [rustup](https://rustup.rs), which fetches the right Rust version by
itself, and a C compiler. On macOS, first add
[both Rust targets](docs/for-humans/development.md#what-you-need).

```sh
git clone https://github.com/jackgeek/climon2.git
cd climon2
cargo xtask install
export PATH="$HOME/.local/share/climon2:$PATH"
```

The `export` line lasts until you close the terminal; put it in your shell's
start-up file to keep it. On Windows, add the folder the installer names to
your `PATH` instead.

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

## Monitor keys

A monitor command has a key of its own, or one that follows the **escape
prefix**, Ctrl+]: press Ctrl+] (or Ctrl+5, the same key to a terminal), let go,
then press the key.

| Keys | Action |
| --- | --- |
| Ctrl+P | Open the command palette, which lists every command |
| Ctrl+S | Show the sessions beside the one you are viewing, in the **sessions drawer**; press it again to shrink the drawer to a narrow column |
| Ctrl+G | Open the sessions list, with a search |
| Alt+Down, Alt+Up | Go to the next or previous session |
| Ctrl+F | Jump to the session that most recently started needing attention |
| Ctrl+L | Open the links dialog, for [other machines](#sessions-on-other-machines) |
| Ctrl+Y | Send the session's last copy to your clipboard |
| Ctrl+E | Name the session, colour it or give it a note |
| Ctrl+B | Show and change the keys |
| Ctrl+] then `x` | Exit the monitor; sessions keep running |

In the sessions list, type to search by status, machine, name or title, use the
arrow keys to move, Enter to switch, Esc to cancel, and Del to end a session.
Everything else you type goes to the session you are viewing. To send that
session a key the monitor uses, such as Ctrl+P, press Ctrl+] first.

To copy text, select it with the mouse and right-click. If the program in the
session uses the mouse itself, first run **Toggle snapshot mode** from the
command palette: it freezes the screen, so you can select anything on it. The
[monitor guide](docs/for-humans/guide/monitor.md) has the rest.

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
address. Each remote session shows in the sessions list with its machine's
name in its own column, and you control it as you do a local one. A copy a
remote session makes is announced with the machine's name, and Ctrl+Y sends it
to your clipboard.

Ctrl+L opens the **links dialog**, where you pair, disconnect,
reconnect, rename and forget relays; the `c2 monitor` verbs `pair`, `list`,
`edit`, `disconnect`, `reconnect` and `forget` (`p`, `l`, `e`, `d`, `r`, `f`)
do the same from a shell. A session whose link is lost shows why in place of
its status, and the monitor redials. The links protect your sessions from
anyone on the network but not from traffic analysis, nor from an administrator
of either machine. The code that encrypts them has had no formal audit. The
keys are in the `links/` folder of the **climon2 home**, the folder where
climon2 keeps its data (`~/.climon2` by default), so copying a home clones
them. [Sessions on other machines](docs/for-humans/guide/links.md)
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

## Learn more

- The [user guide](docs/for-humans/guide/README.md) covers installing,
  the monitor, sessions on other machines, every command, configuration and known limitations.
- [Development and releases](docs/for-humans/development.md) is for people
  who want to work on climon2.
- The [documentation index](docs/for-humans/README.md) lists everything else,
  including the protocols and the design.

## License

climon2 is open source software under the [MIT License](LICENSE).
