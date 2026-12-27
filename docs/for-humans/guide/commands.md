# Commands

Every `c2` command: starting, attaching to, detaching from, ending and listing
sessions, running a relay and linking monitors, showing or releasing the
climon2 home's owner, showing your settings, and listing transport plugins
and their options.

```sh
c2 exec bash --noprofile --norc
c2 exec vim
c2 exec --keep vim
c2 exec --detached make test
c2 exec --name api --color cyan npm run dev
c2 attach 3f2a9c1e
c2 kill 3f2a9c1e
c2 list
c2 list --json
c2 monitor
c2 monitor pair buildbox.lan:7222
c2 monitor list
c2 relay
c2 home
c2 home release
c2 home release --force
c2 config
c2 config --defaults
c2 config tui.theme
c2 config --json
c2 config set scrollback.max_rows 50000
c2 config unset scrollback.max_rows
c2 plugin list
c2 plugin options transport ngrok
c2 plugin check transport mytunnel
c2 plugin check transport mytunnel --live
```

Every command has a one-letter shortcut that works exactly like the full name.
`c2 monitor` and `c2 plugin` also take verbs, most with a shortcut of their
own, and `c2 home` and `c2 config` take verbs without one. Options come before
what the command works on:

| Command | Shortcut | Options and arguments |
| --- | --- | --- |
| `exec` | `e` | `[-f] [-k] [-d] [-n] [-N <name>] [-c <color>] [-m <text>] [--] <command> [args...]` |
| `attach` | `a` | `[-f] <session-id>` |
| `kill` | `k` | `[-f] <session-id>` |
| `list` | `l` | `[-f] [-j]` |
| `monitor` | `m` | `[-f] [<verb>]` |
| `monitor pair` | `p` | `[-n <name>] [-t <name>\|none] <host:port>\|<relay>` |
| `monitor list` | `l` | `[-j]` |
| `monitor edit` | `e` | `[-n <name>] [-a <host:port>] <relay>` |
| `monitor disconnect` | `d` | `<relay>` |
| `monitor reconnect` | `r` | `<relay>` |
| `monitor forget` | `f` | `<relay>` |
| `relay` | `r` | `[-f] [-l <ip>:<port>]... [-t <name>\|none]` |
| `home` | `h` | `[<verb>]` |
| `home release` | none | `[-f]` |
| `config` | `c` | `[-d] [-c] [-j] [<path>]` |
| `config set` | none | `<path> <value>` |
| `config unset` | none | `<path>` |
| `plugin` | `p` | `<verb>` |
| `plugin list` | `l` | `[-j]` |
| `plugin options` | `o` | `transport <name>` |
| `plugin check` | `c` | `[-n] [-l] [-r web\|relay\|hub] [-a <address>] transport <name>` |

`c2 monitor`'s verbs are for linking monitors; see
[Sessions on other machines](links.md).

Every option has a long form, such as `--keep`, and a one-letter short form,
such as `-k`; the two mean the same. Short options can be grouped, so `-kd`
is `-k -d`. An option that takes a value, such as `-l <ip>:<port>`, may end a
group, and its value is the next argument. The same letter can mean different
things to different commands: `-n` is `--nested` for `exec` and `--name` for
`monitor pair`. An option marked "can be repeated", such as `-l`, may be
given more than once, each time with its own value.

| Command | Option | What it does |
| --- | --- | --- |
| `exec` | `-f, --force` | Use the climon2 home even if another host owns it |
| `exec` | `-k, --keep` | Keep the session after its command ends |
| `exec` | `-d, --detached` | Start the session without attaching (implies --keep) |
| `exec` | `-n, --nested` | Start a nested session without a warning |
| `exec` | `-N, --name <name>` | Name the session |
| `exec` | `-c, --color <color>` | Colour the session: black, red, green, yellow, blue, magenta, cyan or white, or bright- and one of them, such as bright-red |
| `exec` | `-m, --note <text>` | Write a note about the session |
| `attach` | `-f, --force` | Use the climon2 home even if another host owns it |
| `kill` | `-f, --force` | Use the climon2 home even if another host owns it |
| `list` | `-f, --force` | Use the climon2 home even if another host owns it |
| `list` | `-j, --json` | Print JSON instead of a table |
| `monitor` | `-f, --force` | Use the climon2 home even if another host owns it |
| `monitor pair` | `-n, --name <name>` | The name to remember the relay by |
| `monitor pair` | `-t, --transport <name>\|none` | Reach the relay through this transport plugin, or none, from now on |
| `monitor list` | `-j, --json` | Print JSON instead of a table |
| `monitor edit` | `-n, --name <name>` | The name to remember the relay by |
| `monitor edit` | `-a, --address <host:port>` | The relay's new address |
| `relay` | `-f, --force` | Use the climon2 home even if another host owns it |
| `relay` | `-l, --listen <ip>:<port>` | An address to listen on, such as 0.0.0.0:7222 or [::]:7222; by default the last ones used, at first 127.0.0.1:7222 (can be repeated) |
| `relay` | `-t, --transport <name>\|none` | Use this transport plugin, or none, for this run, in place of the relay.transport setting |
| `home release` | `-f, --force` | Release it even while it holds sessions, this host's or another's |
| `config` | `-d, --defaults` | Show every setting at its default, without reading config.toml |
| `config` | `-c, --changed` | Show only the settings config.toml sets |
| `config` | `-j, --json` | Print JSON instead of the commented config.toml |
| `plugin list` | `-j, --json` | Print JSON instead of a table |
| `plugin check` | `-n, --no-deadlines` | Wait for a late answer instead of failing it, however long it takes |
| `plugin check` | `-l, --live` | Then start it with your options and its real provider, and show what it does until Ctrl+C |
| `plugin check` | `-r, --role web\|relay\|hub` | With --live, what to run the plugin as; by default the first of these it supports, or hub with --address |
| `plugin check` | `-a, --address <address>` | With --live as the hub end, the relay's address to ask the plugin about |

```sh
c2 e vim
c2 e -d make test
c2 e -d -N api -c cyan make test
c2 a 3f2a9c1e
c2 l -j
c2 r -l 0.0.0.0:7222
c2 r -l 0.0.0.0:7222 -l [::]:7222
c2 m
```

For help, run `c2 --help` or `c2 -h`. For one command's help, run
`c2 -h <command>` or `c2 <command> -h`, such as `c2 -h e` or `c2 relay --help`.
Help counts only on its own: anywhere else among a command's arguments, `-h`
is an unknown option. `c2 --version`, or `c2 -v`, prints the version.

A mistyped command prints what was wrong, that command's usage and how to get
its help, and exits with status 2:

```text
climon2: error: unknown option '-z' for 'relay'
usage: c2 relay [-f] [-l <ip>:<port>]... [-t <name>|none]
Run 'c2 relay --help' for more.
```

Run `c2` with no command inside a session and it first says how deep you
are, for example `Within 2nd climon2 session` (see
[nested sessions](#sessions)).

Your command keeps its arguments, working directory and environment. The one
change is that it always sees `TERM=xterm-256color` and
`COLORTERM=truecolor`. You can run sessions inside sessions (see
[nested sessions](#sessions)). Session data
lives in `~/.climon2` by default. Set `CLIMON2_HOME` to use another folder;
this folder is the **climon2 home**.

## Sessions

`exec` starts your command and attaches you to it.

**Kept sessions.** A session started by plain `exec`, an **ordinary session**,
ends when its last client is lost to a closed terminal, a crash or a dropped
connection. A
[kept session](../../../GLOSSARY.md#sessions) keeps running with no clients at
all instead. That is true from the start, after you detach, and after a client
is lost by accident. It ends only when its command exits or you run `c2 kill`.
`c2 list` shows it as `detached` whenever no client is attached. There are two
ways to start one:

- `c2 exec --keep <command> [args...]` starts a kept session and attaches you
  to it at once, as `exec` does. Close the terminal and the session runs on;
  `c2 attach` brings it back.
- `c2 exec --detached <command> [args...]` starts a kept session without
  attaching to it. `--detached` implies `--keep`, so giving both means the
  same as `--detached` alone.

`--keep` needs a terminal, as `exec` does. If the session starts but `--keep`
cannot attach to it, `exec` exits 125 and prints why, then says the session is
still running and how to attach to it:

```text
climon2: error: <why>; session <id> is still running; attach with: c2 attach <id> (logs: <folder>)
```

`--detached` needs no terminal, so scripts and CI can start work in the
background and come back to it later:

```sh
id=$(c2 exec --detached ./long-build.sh)
c2 attach "$id"
```

Like `exec`, it checks the whole config file first. It returns only once the
session is running. Then it prints the full session ID, in lowercase, plus a
newline, and exits 0.

If the session cannot start, you get the same statuses and messages as `exec`:

- 127: the command was not found.
- 126: the command could not be run.
- 125: climon2 itself failed, for example because of a bad config file.

If the ID cannot be written to stdout, the session still runs and the status
is still 0. `c2 list` will show it. The command's own exit status later
belongs to the session, not to this `c2` call.

The session starts at the size of the terminal on stdin, or 80x24 if there is
none. After that, the client in control sets its size, as in any session.

`--keep`, `--detached`, `--nested`, `--force` and the options that
[name a session](#naming-a-session) go before the command, in any
order. Any other option there, such as `-z`, is a usage error (status 2).
`--` separates climon2's options from your command:
`c2 exec -- --keep` runs a command named `--keep`.

There is no setting that makes every session kept: you choose it for each
session.

**Nested sessions.** A session started from inside another session is a
[nested session](../../../GLOSSARY.md#sessions). Starting one is usually a
mistake, so `exec` warns you first and waits for a key. The wait matters
because the new session clears the screen as it starts. The warning goes to
the terminal itself, even if you redirect stderr:

```text
Starting climon2 session nested for the 1st time
Press Enter to start it, or Ctrl+C to cancel.
```

- Enter starts the session.
- Ctrl+C cancels it. Nothing starts, and `exec` exits 130.
- Other keys are ignored, and so is anything typed or pasted before the
  prompt appeared.
- If the terminal goes away while `exec` waits, it exits 129.
- If `exec` is sent a signal that would end it (on Windows, Ctrl+Break or
  closing the window), it puts your terminal back as it was, then exits:
  with 128 + the signal's number on macOS and Linux, and with `0xC000013A`
  after Ctrl+Break on Windows.

**Scripts wait too.** A script that runs `c2 exec` inside a session stops at
this prompt until someone presses a key. Give it `--nested`.

A session started with `--detached` needs no terminal and clears no screen, so
`c2 exec --detached` prints the warning to stderr and starts without waiting.
`c2 exec --keep` attaches, so it warns and waits as `exec` does.

If you mean to nest, add `--nested` (or `-n`). Then `exec` neither warns nor
waits. `--nested` goes before the command, with the other options in any order:

```sh
c2 exec --nested vim
c2 e -n --detached make test
```

**What counts as inside.** A command runs inside a session when its terminal
is the one climon2 made for that session. So these count as outside it, even
though they were started from it:

- a terminal that another program opened, such as a terminal in an editor you
  started with `code .`;
- a shell in tmux, or in any other program that gives it a terminal of its
  own, even one that shows inside the session;
- a command with no terminal at all.

There `exec` gives no warning, and the session it starts is at depth 1.
`c2 attach` and `c2 monitor` treat the session like any other, so they can
show a session inside itself: from tmux in a session, don't attach to that
session or open it in a monitor.

`c2 relay` is stricter. It refuses to start wherever its environment came
through more than one session, whatever terminal it runs in.

**Detach** by pressing the **escape prefix**, Ctrl+], then `d`. The session
keeps running, with no time limit. The client prints this to stderr and
exits 0:

`climon2: detached from session <id>; reattach with: c2 attach <id>`

Other keys after the prefix:

- Ctrl+] Ctrl+] sends one Ctrl+] to your command.
- Ctrl+] then any other key sends both keys.
- A lone Ctrl+] waits for the next key, for as long as it takes.

Every other key goes to your command, including Ctrl+C and Ctrl+D. Inside a
bracketed paste (text your terminal marks as pasted), no key binding works.

**Attach** with `c2 attach <session>`. It needs a terminal on stdin and
stdout, and takes control at once. `<session>` is a full session ID, or the
start of one that matches just one live session. The start can be a single hex
digit. Case and hyphens do not matter.

- A badly formed `<session>` is a usage error (status 2).
- No match, or more than one, fails with 125. If the start of an ID matches
  more than one session, every match is listed.
- A match that runs but does not answer within two seconds also fails with 125.
  The message says `session <id> did not answer` and why. Try again: the
  computer may be busy.
- You cannot attach to the session you are running inside (see
  [What counts as inside](#sessions)).

Each time you attach or take control, climon2 first pushes what is on your
screen up into your terminal's own scrollback. Then it redraws the session: its
saved history, screen, cursor, modes and title. If a full-screen app is
running, the normal screen behind it comes back too. A
`[climon2: older session scrollback was discarded]` line marks where old
history was dropped to stay under `scrollback.max_rows`.

Keys you type while this redraw is under way are thrown away, because you have
not yet seen the screen they would act on. The detach keys are the exception.
They detach at once, without waiting for the redraw to finish. You can also
press the escape prefix during the redraw and `d` after it. Any other key
pressed after such a prefix goes to your command alone, without the prefix.

**Several clients** can attach to one session. One of them, the
**controller**, sends input and sets the session's size. The others show this
**take control screen** and get no session output:

```text
This session is being viewed elsewhere.
Press T to take control
```

Press the take-control key (`T` by default) on the take control screen to take
control. Other keys typed there are thrown away, and the escape prefix still
detaches. When you are in control, that key goes to your command as usual.

The latest attach or takeover always wins, with no prompt. When the controller
leaves, control goes back to the client that had it most recently and is still
attached.

**What happens when clients leave:**

- If another client is still attached, the session goes on.
- If the last client detaches, the session runs until its command exits or it
  is killed.
- If the last client leaves any other way (terminal closed, client crashed,
  connection lost), an ordinary session ends at once. Its terminal is hung up,
  and any jobs still running are killed five seconds later. There is no grace
  period to reconnect. A kept session keeps running instead.
- A client also counts as lost if any of these happen:
  - its terminal takes no output for five seconds;
  - it does not finish redrawing the session within 30 seconds, plus one
    second for each 4 MiB redrawn.
- A client that falls more than 16 MiB behind is not lost. climon2 skips the
  output it missed and draws the session again. What you type meanwhile
  reaches the program.
- An ordinary session ends if no client attaches within five seconds of its
  start. If its command exits before then, the exit is held for that first
  client until the five seconds are up. Kept sessions have no such limit.
- When the command exits, every attached client exits with its status.
- A [monitor](monitor.md) watching a session keeps it alive by taking over.
  If the controller leaves, in any way, and no other client is attached,
  control passes to the monitor that started watching most recently. That
  monitor becomes an attached client in the background. It does not resize
  the session or type into it. The rules above apply only once no monitor is
  watching. Watching is not the same as attaching. So it does not stop a new
  session from ending under the five-second rule. And a session that is being
  killed passes control to no one. (The monitor watches every live session
  this way.)

**Kill** a session with `c2 kill <session>`. It picks the session the same way
`attach` does, and works whether or not clients are attached. It needs no
terminal and prints nothing.

The session hangs up its terminal, then always waits the full five seconds
before it kills any jobs left. So a kill usually takes about five seconds.
`c2 kill` exits 0 once the command has ended and the session is cleaned up. It
exits 125 if that is not confirmed within 30 seconds. That allows 20 seconds
for the client that `c2 kill` runs to start up, which a virus scanner can slow
the first time it runs, and 10 seconds for the kill itself. Attached clients
exit with the command's status, which usually comes from the signal. On Linux,
as when you close a terminal window, a command that reads the terminal may see
it close before the hang-up signal arrives. It then ends with its own status
instead.

When a client stops showing a session (detach, exit, kill, or another client
taking over), climon2 puts your terminal back in a normal shell state. It:

- ends any synchronized update;
- leaves the alternate screen, but only if it entered it;
- resets margins, the origin, and the insert and new-line modes;
- turns autowrap on;
- turns off mouse, focus, bracketed-paste, application cursor-key and keypad
  modes;
- shows the cursor in its default style and resets text colours and styles.

Terminal settings (termios) are restored exactly.

**Exit statuses:**

| Status | Meaning |
| --- | --- |
| 0 | Detach or kill confirmed, or session created with `--detached` |
| The command's own | The command finished while the client was attached |
| 2 | Usage error |
| 125 | climon2 failed |
| 126, 127 | `exec` could not start the command |
| 128 + signal | A signal ended the client, or `exec` while it waited at a nested session's prompt (`0xC000013A` on Windows after Ctrl+Break there) |
| 129 | The client's terminal went away, or `exec`'s while it waited to start a nested session |
| 130 | Ctrl+C (SIGINT, signal 2) ended the client, or cancelled a nested session before it started |

## Naming a session

A session can have a name, a colour and a note, its
[annotations](../../../GLOSSARY.md#annotations). Set any of them as it starts:

```sh
c2 exec --name "api server" --color cyan npm run dev
id=$(c2 exec --detached --name build --note "Ask Sam before killing it." make)
```

`c2 list` shows the name, and a [monitor](monitor.md) shows all three and can
change them while the session runs. They last as long as the session.

- **`--name`** is up to 64 characters, with no control characters, so it is
  one line.
- **`--color`** is `black`, `red`, `green`, `yellow`, `blue`, `magenta`,
  `cyan` or `white`, or one of them after `bright-`, such as `bright-red`.
- **`--note`** is up to 4,096 bytes of UTF-8. It may hold line breaks and
  tabs, but no other control characters.

An empty name or note, as in `--name ""`, is the same as none. An empty colour
is refused.

climon2 checks all three before it starts anything. A value it cannot accept
is a usage error (status 2): no session starts, and nothing is asked or
created.

```text
$ c2 exec --color teal make
climon2: error: color is not a colour token
usage: c2 exec [-f] [-k] [-d] [-n] [-N <name>] [-c <color>] [-m <text>] [--] <command> [args...]
Run 'c2 exec --help' for more.
```

The session has them from the moment it starts. If they cannot be set, `exec`
says so and exits 125, and your command does not run.

Your command does not see the values in its environment, and climon2 writes
them to no file or log of its own. Like any argument you type, they are in
your shell's history, and other users of the computer may be able to read them
while `c2` runs. Keep secrets out of them.

## Listing

`c2 list` shows live sessions, and those that did not answer it in time,
newest first, in these columns: SESSION, CREATED, VERSION, STATE, CLIENTS,
NAME, COMMAND and ARGS.

- STATE is `starting`, `attached`, `detached` or `terminating`. It is
  `unknown` for a session that answers but does not report it, and
  `unanswered` for one that did not answer. A kept session is never
  `starting`: it is `detached` whenever no client is attached.
- CLIENTS counts attached clients, or shows `-` when unknown.
- NAME is the session's [name](#naming-a-session), or `-` when it has none or
  does not report it.

`c2 list` asks each session for its state and waits up to two seconds for the
answer. A session that is stuck, or a running one on a very busy machine, can
miss that limit. Its STATE is then `unanswered`, its CLIENTS and NAME are `-`,
and nothing happens to it: run `c2 list` again to ask it again. The exit status
is 0 all the same. A session that has ended is not listed.

A monitor can watch a session without attaching to it (a **passive**
connection). That does not count as attaching. It never adds to CLIENTS or
changes STATE until the monitor takes control or inherits it (see
[what happens when clients leave](#sessions) above). From then on it counts as an
attached client.

`c2 list --json` prints an array of objects, one per session. Each has an
`answered` key: `true`, or `false` for a session that did not answer in time.
Each has a `state` key holding
`{"lifecycle": …, "attachments": …, "controlled": …}`, or `null` when the
session did not answer or does not report a valid state. Each also has `name`,
`color` and `note` keys: the session's [annotations](#naming-a-session) as
text, or `null` for each one that is not set or not known.

Each session is attached and killed through the client of its own climon2
version, so that version must still be installed. Older sessions that do not
support an action fail with 125 and are left alone. `list` needs no client.

## One climon2 home, one computer

A climon2 home belongs to one computer. The first `c2` command that uses a
home records its owner in the home's `owner` file: the computer's machine ID
and, on Linux, its PID namespace (its set of process IDs). On Linux, macOS and
Windows the machine ID alone decides who the owner is. The PID namespace
decides only on a Linux computer or container whose `/etc/machine-id` is
missing, or new at every boot (as on live systems). A container usually has
its own PID namespace, unless it is started with `--pid=host`. Containers
like that, without a machine ID of their own, can look like one computer to
climon2.

Sharing a home with another machine, for example through a network home
directory, or with a container that has another machine ID, is refused.
`exec`, `attach`, `list`, `kill`, `monitor` and `relay` then exit with 125
before they do anything else:

```text
climon2: error: this climon2 home is in use by another machine or container (machine 8f2c4d1e9a7b4c3d8e6f5a4b3c2d1e0f, PID namespace 4026531836). A climon2 home serves one machine: to monitor sessions on another, run `c2 relay` there and `c2 monitor pair` here. To move this home here, run `c2 home release`, or `c2 home release --force` if the host that owns it is gone. To use it from here anyway, unclaimed, give the command `--force`.
```

To use such a home anyway, give the command `--force`, for example
`c2 list --force` or `c2 exec --force --detached make`. For `exec` it goes
with its other options in any order; for the others it comes
first, as in `c2 monitor --force pair buildbox`. `exec`, `attach`, `kill`,
`list`, `monitor` and `relay` take it. The command then runs
without claiming the home and prints a warning naming its owner. Sessions the
owner runs may then be judged ended here, so use it with care.

Give each machine and container a climon2 home of its own, with
`CLIMON2_HOME` if their home directories are shared. To watch sessions on
another machine from here, run `c2 relay` on that machine and pair this
monitor with it: `c2 monitor pair <host:port>`. See
[Sessions on other machines](links.md).

`c2 home` shows the home, its owner and whether this computer is the owner. It
works whoever owns the home, and changes nothing:

```text
climon2 home: /home/me/.climon2
owner: machine 8f2c4d1e9a7b4c3d8e6f5a4b3c2d1e0f, PID namespace 4026531836
this host: machine 0b7e5a1c2d3f4e5a6b7c8d9e0f1a2b3c, PID namespace 4026531836 (not the owner)
```

`c2 home release` removes the `owner` file, so the next command claims the
home for the computer it runs on. It also clears an `owner` file that cannot
be read, which commands refuse until it is released or deleted. An empty
folder named `owner` is removed too; any other folder you must delete
yourself.

- On the computer that owns the home, it refuses, with 125, while any of that
  computer's sessions in the home may still be running. `c2 home release
  --force` releases it anyway and warns how many may be running.
- On any other computer, it refuses, with 125, while the home holds any
  sessions at all, because the owning computer may still be running them. If
  that computer is gone, run `c2 home release --force`.

After a forced release, the new owner never deletes the sessions the old
owner started: `list` does not show them, and they are kept until you delete
their files from the `sessions` folder, or the old owner takes the home back
with `c2 home release --force` and ends them.

## Settings

climon2 reads its settings from `config.toml` in the climon2 home; the
[configuration guide](configuration.md) describes each one. `c2 config` shows
every setting as a `config.toml` with comments: each setting's description
and allowed values, then a live line for a value your file sets, under its
default, or a commented line holding the default for one it leaves out:

```toml
# /home/me/.climon2/config.toml sets 2 of climon2 0.1.0's settings.
# Printed by `c2 config`. This is not your file: your own comments and order are not in it.
# A live line is your value; a commented line is the default.

[client]
# The key that starts a command in an attached session. A Ctrl key: Ctrl+A to Ctrl+Z, Ctrl+[, Ctrl+\, Ctrl+], Ctrl+^, Ctrl+_ or Ctrl+Space.
# Default: "Ctrl+]"
escape_prefix = "Ctrl+A"
# The key that takes control of a session shown elsewhere; not the escape prefix. A Ctrl key, or a key that types one printable character.
# take_control_key = "T"

[scrollback]
# Rows of history a session keeps for redrawing; 0 keeps none. 0 to 100000.
# Default: 10000
max_rows = 50000
```

- **One part.** `c2 config scrollback.max_rows` shows one setting, and
  `c2 config tui.theme` every setting under that table. A name that is no
  setting and no table exits with 125 and suggests the nearest one.
- **`--changed`** shows only the settings your file sets.
- **`--defaults`** shows every setting at its default and never reads your
  file, so it works even when the file is broken. Save it as a first
  `config.toml` with `c2 config --defaults > ~/.climon2/config.toml`, then
  remove the `# ` before each setting you change. Never send its output over
  a `config.toml` you already have: the shell empties the file before `c2`
  reads it. A later climon2 may have other defaults, so run it again after
  an upgrade rather than trusting an old copy.
- **A limit that moved.** A limit your file leaves out can move to fit the
  limits it sets. `c2 config` then shows the value in use and the setting it
  fits, as `# In use: 1073741824, to fit
  monitor.limits.memory.history_bytes_per_session.`, above its default.
- **Settings climon2 ignores** come last: the settings your file still sets
  that climon2 no longer uses, with the release that stopped using each and
  what replaced it, then the names climon2 does not know, with the nearest
  real name when one is close. `c2 config monitor.bell` explains a setting no
  longer used.
- **`--json`** prints the same view as one JSON object for programs:
  `version`, `config` (the file's path, or `null` when there is none or
  `--defaults` did not read it), `settings`, `unknown`, `retired`, `errors`
  and `refused_by`. Each setting has its `path`, `value`, `default`,
  `allowed` values, `description`, and `from`: `"config.toml"`,
  `"default"`, or `"fitted"` for a limit that moved, which also has
  `fitted_to`. A setting with a mistake has its `error`.

Without a verb, `c2 config` reads the file and changes nothing. It works
without a climon2 home, creates neither the home nor the file, and needs no
`--force` on a home another computer owns.

### A file with mistakes

`c2 config` also checks your file. It makes the same checks as `exec`,
`attach`, the monitor and the relay (see
[who reads what](configuration.md#who-reads-what)), and when any of them
refuses the file it still shows every setting, then exits with 125:

```toml
[monitor.limits.ui]
# Most frames the monitor draws a second. 1 to 120.
# INVALID: must be an integer from 1 to 120.
# Default: 30
fps = 500

# climon2: error: config.toml is invalid: monitor.limits.ui.fps must be an integer from 1 to 120
# exec and monitor refuse this file.
```

A setting that is wrong on its own is marked `# INVALID:` with the reason.
Some mistakes are between settings, such as limits that do not fit together
or two commands on one key: no single setting is marked, and the error at
the end names them. A file that is not TOML shows nothing but its error and
a reminder that `c2 config --defaults` still works.

### Changing a setting

`c2 config set` sets one setting in your `config.toml`, and `c2 config unset`
removes one, so that its default applies again. Nothing else in climon2 ever
creates or changes the file.

```sh
c2 config set scrollback.max_rows 50000
c2 config set client.escape_prefix Ctrl+A
c2 config set tui.theme.status.running '{ color = "blue", inverted = true }'
c2 config unset scrollback.max_rows
```

```text
scrollback.max_rows = 50000 in /home/me/.climon2/config.toml (was 20000)
Programs already running keep the value they started with.
```

- **The value.** Type a text value as it is, with no quotes. A number, `true`
  or `false` is written as in the file, and a style as one inline table in
  quotes for the shell.
- **What stays.** For a setting your file sets, `set` replaces only the
  value's own text. Your comments,
  the order of your lines, your spacing and your line endings stay as they
  are, and so does a comment on the same line. `unset` removes the setting's
  line with any comment on that line; comment lines above it stay, and so
  does a table header left with nothing under it.
- **A setting your file does not set.** `set` adds one line for it and
  changes nothing else, and says what applied until then:
  `(was the default, 10000)`. Where the line goes depends on the setting's
  table:
  - **The table has a header**, such as `[scrollback]`. When a comment line
    in that table is this setting commented out, as in a saved
    `c2 config --defaults`, the new line goes directly below the last such
    comment, and the comment stays as it is. Otherwise the line goes after
    the table's last setting, or after the header when the table has none.
  - **Only the table above has a header**, and the setting is commented out
    there with a dotted key, as `# margin.rows = 1` is under `[tui.toast]` in
    a saved `c2 config --defaults`. The new line goes directly below that
    comment, with the same dotted key. The same holds for a comment such as
    `# scrollback.max_rows = 10000` above the file's first header.
  - **Otherwise, when the table has no header,** a blank line, the header
    and the setting are added at the end of the file, with the file's own
    line endings. A last line with no line ending is given one first.
  - **You wrote the table with dotted keys or as an inline table.** `set`
    refuses, and prints the line to add by hand.

  `unset` says that the file does not set it, with the default that applies,
  and exits 0.
- **No `config.toml`.** `set` creates a small one: a comment that points at
  `c2 config`, the table's header and the setting. Only you can read the new
  file. When the climon2 home is missing too, `set` creates it as a folder
  only you can open, with nothing else in it. A value that is refused creates
  nothing. `unset` creates nothing either.

  ```toml
  # climon2 settings. Run `c2 config` to see every setting and its default.

  [scrollback]
  max_rows = 50000
  ```
- **What is refused.** A name that is no setting; a value the setting cannot
  hold; and a change after which a file that every command accepts would be
  refused by one, such as a limit set below another limit your file sets.
  `set` refuses a setting climon2 no longer uses and names what replaced it,
  while `unset` removes one. `tui.status_bar.items` is more than one line, so
  both verbs refuse it; so does `unset` for a setting written inside an
  inline table, `set` for a new setting in a table written with dotted keys
  or inline, and both for a style written as a table under its own header.
  Edit the file by hand for these. A refusal exits 125 and leaves the file
  untouched.
- **A file that is already invalid.** `set` still writes a value that is
  valid on its own, so it can repair the file, and then prints what is still
  wrong. A file that is not TOML is refused.
- **A limit that moved.** When the change moves a limit your file leaves out,
  a line names that limit and the value now in use.
- **Setting the value the file already has** writes nothing and says so.

The new file is written beside the old one and swapped in whole, so a failure
part way leaves the old file as it was; a failed write exits 125. The file
keeps its permissions, and a file you are not allowed to write is refused.
When `config.toml` is a symbolic link, the file it points at is changed and
the link stays. Two `c2 config set` commands at the same moment can lose one
of the two changes.

A file that `set` creates is also written whole before it is named
`config.toml`, so a failure part way leaves no file. It never replaces
anything that took the name in the meantime: `set` then exits 125, and so it
does when `config.toml` is a symbolic link to a file that does not exist.

Like `c2 config`, the two verbs need no `--force` on a home another computer
owns, and leave nothing else in the climon2 home. `set` creates a home that
is missing without claiming it for this computer.

## Transport plugins

A **transport plugin** is an optional program that makes sessions reachable
from another device through a service such as Tailscale or an SSH forward.
`c2 plugin list` (`c2 p l`) shows every plugin climon2 finds and whether it
can be used. It starts none of them and changes nothing:

```text
NAME       KIND       FROM     SUPPORTS                   CHECK                         USED BY  OPTIONS  PATH
tailscale  transport  climon2  web, link hub, link relay  ok                            -        -        /home/you/.local/share/climon2/1.2.3/climon2-transport-tailscale
devtunnel  transport  climon2  web, link hub, link relay  ok                            -        -        /home/you/.local/share/climon2/1.2.3/climon2-transport-devtunnel
ngrok      transport  climon2  -                          not installed                 -        -        /home/you/.local/share/climon2/1.2.3/climon2-transport-ngrok
ssh        transport  climon2  -                          not installed                 -        -        /home/you/.local/share/climon2/1.2.3/climon2-transport-ssh
mytunnel   transport  plugins  web, link relay            ok                            relay    yes      /home/you/.climon2/plugins/climon2-transport-mytunnel
other      transport  plugins  -                          its metadata file is missing  -        -        /home/you/.climon2/plugins/climon2-transport-other
```

**Where plugins are.** Each name has one possible place, and climon2 never
looks on `PATH` or in the working directory:

- `tailscale`, `devtunnel`, `ngrok` and `ssh` are reserved for climon2's own
  plugins, which belong in the folder of the climon2 version you run (`FROM`
  is `climon2`). Only `tailscale` and `devtunnel` are installed so far. A
  [relay](links.md#through-tailscale) can use `tailscale`, and a monitor can use
  it to [pair with a relay](links.md#pair-through-a-transport-plugin).
  `devtunnel` can only sign you in so far: it sets up no connection.
- Any other plugin is in the `plugins` folder of the climon2 home (`FROM` is
  `plugins`). climon2 never creates that folder.

**Installing someone else's plugin.** Make the `plugins` folder and put the
plugin's two files in it: the program, `climon2-transport-<name>`
(`climon2-transport-<name>.exe` on Windows), and its **metadata file**,
`climon2-transport-<name>.toml`, which says what the plugin supports. A name is
1 to 32 lowercase letters, digits and hyphens, starts with a letter and is not
`none`.

| Column | What it shows |
| --- | --- |
| `NAME` | The plugin's name, or `-` for a file that is no plugin. |
| `KIND` | Always `transport`. |
| `SUPPORTS` | What the metadata file says: `web`, for reaching the web monitor from a browser, and `link hub` and `link relay`, for the two ends of a [link between machines](links.md). |
| `CHECK` | `ok`, or why the plugin cannot be used. |
| `USED BY` | What names it: `web` for the setting `web.transport` and `relay` for `relay.transport`, both in `config.toml`, and `link <name>` for each relay this machine's monitors remember as reached through it, by the name you gave that relay. |
| `OPTIONS` | `yes` when the climon2 home holds the plugin's options file, `transport-<name>.toml`. |
| `PATH` | The plugin's program, or where it would be. |

`CHECK` says one of these when a plugin cannot be used:

- `not installed`: there is no program at `PATH`.
- `its metadata file is missing`.
- `its metadata file cannot be read`: it is not a readable file, is larger
  than 16,384 bytes, is not valid TOML, or gives `web` or `link` a value of
  the wrong type. Settings in it that climon2 does not know are ignored.
- On Windows, a path and what is wrong there, such as
  `C:\plugins can be changed by NT AUTHORITY\Authenticated Users: only you and
  Administrators may change it`. climon2 uses a plugin only when no other account
  could have replaced its files, and only when they are no links. Your own
  profile passes as it is, so keep the plugin there, or take that account's
  rights away.

Files in the `plugins` folder that climon2 never runs come last: `reserved
name, never run` for one named like climon2's own plugins, and `not a plugin
name` for any other.

`c2 plugin list --json` prints the same rows as a JSON array. `name` is `null`
for a file that is no plugin, and `supports` is `null` when the metadata file
was not read, otherwise an object such as
`{"web": true, "link": ["relay"]}`.

Like `c2 config`, the command needs no `--force` on a home another computer
owns and creates nothing in it. If `config.toml` cannot be read or is not valid
TOML, it prints why and exits 125. If the relays this machine's monitors
remember cannot be read, it prints a warning and lists the plugins without the
`link <name>` uses.

**Setting a plugin's options.** Each plugin has its own options file,
`transport-<name>.toml` in the climon2 home. climon2 never creates or changes
it, and without one every option has its default. To see what you can set, run
`c2 plugin options transport <name>` (`c2 p o t <name>`), which prints a file
you could save:

```text
# Options for the transport plugin mytunnel. To set any, save this file as
# /home/you/.climon2/transport-mytunnel.toml
# and remove the "# " before each option you set.

# The port to forward from
# port = 8443

# The program to run; found on PATH when absent
# program = "/usr/bin/mytunnel"

# Retired: use port instead
# listen = ""
```

Every option is there, commented out, under what its plugin says it does. The
value is the option's default or, where the default is not a fixed value, an
example. Retired options come last: the plugin still accepts them but no
longer uses them. `transport` is the plugin's kind, the only one there is.

A monitor reads the options files once, when it starts. A file you add or edit
takes effect for a monitor that is already running only after you leave it and
start it again; until then it goes on using what it read, also for a plugin it
restarts.

The command always shows the defaults, not what your options file sets. It
reads only the plugin's metadata file, starts no plugin and saves nothing.
Control characters in the plugin's text are removed and a description longer
than 500 characters is cut. When the kind or the plugin is unknown, or `CHECK`
would not be `ok`, it prints why and exits 125.

### Checking a plugin

`c2 plugin check transport <name>` (`c2 p c t <name>`) runs an installed plugin
the way climon2 would and says whether it does what climon2 expects of one. Use
it to find out why a plugin does not load, or while you write one:

```text
Checking the transport plugin mytunnel: /home/you/.climon2/plugins/climon2-transport-mytunnel

ok       files
ok       option tables
ok       options file
ok       run by hand (rule 23)
ok       `hello`, web role (rule 3)
ok       unknown versions (rule 3)
ok       order (rule 2)
ok       messages (rule 1)
ok       unknown fields (rule 5)
ok       unknown request (rule 5)
ok       unknown notification (rule 5)
FAILED   unknown option (rule 15): expected the error bad-options, with a message that names the option; seen: a `start` it accepted
ok       time to answer `hello`
ok       time to answer `start`
ok       `stop` (rule 21)
ok       closed stdin (rule 20)
ok       processes (rule 21)

Not tested: rules 4, 6 to 14, 16 to 19, 22 and 24 to 34 for authors. Only the plugin's author can tell whether it keeps them:
https://github.com/jackgeek/climon2/blob/main/docs/for-humans/protocol/transport-plugin/rules.md
```

Each line is one check: `ok`, `FAILED` with what was expected and what was seen,
or `skipped` with why it was not made. `hello` is climon2's first message to a
plugin, and it is checked once for each thing the plugin supports. The numbers
are those of the
[rules for plugin authors](../protocol/transport-plugin/rules.md), where you
can look up what a line means and
[what a pass does not show](../protocol/transport-plugin/rules.md#what-c2-plugin-check-tests).

**It is safe to run anywhere** as long as you leave out
[`--live`](#trying-a-plugin-with-its-provider). climon2 then never asks the plugin to connect to
its provider, gives it none of your options, asks you nothing, saves nothing,
and ends every process of the plugin. The plugin is still a program that runs
as you, so check only one you would install.

**How long it takes.** A good plugin takes a second or two. A plugin has 10
seconds for each answer and for the run by hand, and 5 seconds to exit. A slow
machine can make a good plugin late. With `--no-deadlines` the command
waits as long as it takes and marks the four checks of a time `skipped`, which
suits automated tests. It then never ends by itself if the plugin never
answers: press Ctrl+C.

The command exits 0 when nothing failed and 1 when a check failed. It prints
why and exits 125 when it cannot check at all: the kind is unknown, the name
is no plugin's name, or there is no climon2 home.

### Trying a plugin with its provider

With `--live`, `c2 plugin check` makes the same checks and then starts the
plugin in earnest: with your
[options](#transport-plugins), and with the provider it drives, such as
Tailscale. Use it to see what a plugin does on your machine before a relay or a
monitor depends on it:

```sh
c2 plugin check transport mytunnel --live
```

```text
Running it as the relay end, with your options and its real provider. Press Ctrl+C to stop it.
It makes port 49731 of this machine reachable. Only this command listens there, and it closes every connection.

  0:00  Started: it accepted your options
  0:01  Sign-in needed
From the transport plugin mytunnel, not from climon2:
  Sign in to Example Tunnels.
  Open  https://example.com/activate
  Code  WDJB-MJHT
Enter Done  Esc Cancel
  0:24  Up
          my-pc.example.net:7222
```

Each line has the time since the start. You see every state the plugin
reports, with its reason if it gives one, and every address. When it asks you
something, answer as you do
[when you pair](links.md#pair-through-a-transport-plugin). The indented text
and what stands in quotes are the plugin's words, shown as plain text. If its
provider is missing, stopped or signed out, the plugin says so here, and most
plugins look again by themselves, so you can put it right and watch.

**Press Ctrl+C to stop.** climon2 asks the plugin to stop, ends whatever is
left of it, and prints one more line for each thing it saw, `ok`, `FAILED` or
`skipped`. A second Ctrl+C ends the plugin at once. If the plugin ends by
itself, the command says why and ends too; it does not start it again.

**What it runs the plugin as.** A plugin can serve the web monitor (`web`), a
relay (`relay`) or the hub monitor that connects to a relay (`hub`).
`--role` chooses one. Without it you get the first of those that the plugin
supports. As `hub` a plugin only finds the way to a relay, so give it a relay's
address to look for, which means `--role hub`:

```sh
c2 plugin check transport mytunnel --live --address my-pc.example.net:7222
```

It prints where a hub monitor would connect, and connects to nothing itself.

**What it changes.** This run is not the safe one above. The plugin may sign you
in, and while it runs, your machine can be reached the way its provider allows.
Nothing of yours is behind the port it opens: climon2 picks a free one and
closes every connection to it. Any sign-in the plugin or its provider keeps
stays after the command ends. climon2 itself saves nothing.

The command exits 0 when nothing failed, also after Ctrl+C, and 1 when a check
of either run failed. A provider that is missing is no fault of the plugin's and
fails nothing. When its output goes to a file or a pipe it cannot ask you
anything, so the plugin's questions are not shown.

## On Windows

On Windows, `c2` runs the same commands as on macOS and Linux, with the same
shortcuts, escape prefix, leave policy and monitor:

```powershell
c2 exec pwsh
$id = c2 exec --detached pwsh -NoProfile -File .\long-build.ps1
c2 attach $id
c2 list
c2 kill $id
c2 monitor
c2 home
c2 home release
c2 home release --force
```

The terminals and shells climon2 is tested with on Windows are listed in
[Terminals](terminals.md#windows).

**How a session runs.** A session's daemon runs the command in a
pseudoconsole, the Windows counterpart of a pseudo-terminal. climon2 ships its
own copy of ConPTY, the Windows component that provides one, as `conpty.dll`
and `OpenConsole.exe` in each version folder; if either is missing, `exec`
exits 125. The session's processes share a job object, a Windows group of
processes that can be ended together. A hang-up or `c2 kill` closes the
pseudoconsole, which tells every program on it to close, waits the full five
seconds, then ends whatever is left in the job. A `c2 exec` inside a session
starts its own session outside that job.

**Finding the command.** climon2 looks the command up itself: in each `PATH`
directory in order, trying each `PATHEXT` extension in order, so `c2 exec npm`
runs `npm.cmd`. The current directory is not searched. A command containing
`\`, `/` or `:` is found from the working directory instead. Batch files run
through the system's `cmd.exe`, and an argument a batch file cannot receive
unchanged (one holding a carriage return, line feed or NUL) is a usage error
(2).

**Exit statuses** are Windows' full 32-bit statuses, passed through `c2`
unchanged, and none is derived from a signal. A command ended by `c2 kill` or a
hang-up normally reports `0xC000013A`, which PowerShell's `$LASTEXITCODE` shows
as `-1073741510`; a program that handles the close itself reports its own
status. Closing the terminal while a client is attached still ends the client
with 129, and climon2's own 2, 125, 126 and 127 keep their meanings. Ctrl+C
reaches the command as on Unix.

**Jobs around your shell.** The session daemon must leave any job object your
shell runs in, or it would end with your terminal. `c2 exec` exits 125 when it
cannot: inside a job that refuses this, and under PowerShell's
`Start-Process -Wait`. Windows PowerShell 5.1 adds `c2` to that job a moment
after starting it, so there `exec` sometimes starts the session instead,
outside every job. Windows Terminal, VS Code terminals and VS Code tasks
put no job around their shells.
