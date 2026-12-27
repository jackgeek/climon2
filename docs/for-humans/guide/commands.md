# Commands

Every `c2` command: starting, attaching to, detaching from, ending and listing
sessions, running a relay and linking monitors, running the web monitor,
showing or releasing the climon2 home's owner, and showing your settings.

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
c2 web
c2 web --port 7300 --address https://web.example.com
c2 web pair
c2 web pair --address https://web.example.com
c2 web status
c2 web list
c2 web edit --name Pocket Phone
c2 web revoke Phone
c2 home
c2 home release
c2 home release --force
c2 config
c2 config --defaults
c2 config tui.theme
c2 config --json
c2 config set scrollback.max_rows 50000
c2 config unset scrollback.max_rows
```

Every command has a one-letter shortcut that works exactly like the full name.
`c2 monitor` and `c2 web` also take verbs, most with a shortcut of their own,
and `c2 home` and `c2 config` take verbs without one. Options come before what the command works on:

| Command | Shortcut | Options and arguments |
| --- | --- | --- |
| `exec` | `e` | `[-f] [-k] [-d] [-n] [-N <name>] [-c <color>] [-m <text>] [--] <command> [args...]` |
| `attach` | `a` | `[-f] <session-id>` |
| `kill` | `k` | `[-f] <session-id>` |
| `list` | `l` | `[-f] [-j]` |
| `monitor` | `m` | `[-f] [<verb>]` |
| `monitor pair` | `p` | `[-n <name>] <host:port>\|<relay>` |
| `monitor list` | `l` | `[-j]` |
| `monitor edit` | `e` | `[-n <name>] [-a <host:port>] <relay>` |
| `monitor disconnect` | `d` | `<relay>` |
| `monitor reconnect` | `r` | `<relay>` |
| `monitor forget` | `f` | `<relay>` |
| `relay` | `r` | `[-f] [-l <ip>:<port>]...` |
| `web` | `w` | `[-f] [-p <port>] [-a <https origin>]... [-t <name>\|none] [<verb>]` |
| `web pair` | `p` | `[-a <https origin>\|localhost]` |
| `web status` | `s` | `[-j]` |
| `web list` | `l` | `[-j]` |
| `web edit` | `e` | `[-n <name>] [-N off] <browser>` |
| `web revoke` | `r` | `[-a] [<browser-or-passkey>]` |
| `home` | `h` | `[<verb>]` |
| `home release` | none | `[-f]` |
| `config` | `c` | `[-d] [-c] [-j] [<path>]` |
| `config set` | none | `<path> <value>` |
| `config unset` | none | `<path>` |

`c2 monitor`'s verbs are for linking monitors; see
[Sessions on other machines](links.md). `c2 web pair` is described under
[Pairing a browser](#pairing-a-browser), `c2 web status` under
[Whether it runs](#whether-it-runs), `c2 web list` and `c2 web edit`
under [Listing and renaming browsers](#listing-and-renaming-browsers), and
`c2 web revoke` under [Revoking a browser](#revoking-a-browser).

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
| `monitor list` | `-j, --json` | Print JSON instead of a table |
| `monitor edit` | `-n, --name <name>` | The name to remember the relay by |
| `monitor edit` | `-a, --address <host:port>` | The relay's new address |
| `relay` | `-f, --force` | Use the climon2 home even if another host owns it |
| `relay` | `-l, --listen <ip>:<port>` | An address to listen on, such as 0.0.0.0:7222 or [::]:7222; by default the last ones used, at first 127.0.0.1:7222 (can be repeated) |
| `web` | `-f, --force` | Use the climon2 home even if another host owns it |
| `web` | `-p, --port <port>` | Serve on this port for this run, in place of the web.port setting |
| `web` | `-a, --address <https origin>` | Serve at this public address for this run, in place of the web.addresses setting (can be repeated) |
| `web` | `-t, --transport <name>\|none` | Start this transport plugin, or none, for this run, in place of the web.transport setting |
| `web pair` | `-a, --address <https origin>\|localhost` | Pair at this address of the web monitor, without asking which |
| `web status` | `-j, --json` | Print one line of JSON instead of text |
| `web list` | `-j, --json` | Print one line of JSON instead of text |
| `web edit` | `-n, --name <name>` | The paired browser's new name |
| `web edit` | `-N, --notifications off` | Turn the paired browser's notifications off; only the browser itself turns them on |
| `web revoke` | `-a, --all` | Revoke every paired browser and passkey, and disconnect every web view |
| `home release` | `-f, --force` | Release it even while it holds sessions, this host's or another's |
| `config` | `-d, --defaults` | Show every setting at its default, without reading config.toml |
| `config` | `-c, --changed` | Show only the settings config.toml sets |
| `config` | `-j, --json` | Print JSON instead of the commented config.toml |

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
usage: c2 relay [-f] [-l <ip>:<port>]...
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
| 1 | [`c2 web status`](#whether-it-runs): no web monitor runs |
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

## The web monitor

`c2 web`, or `c2 w`, runs the
[web monitor](../../../GLOSSARY.md#web-monitor): the program that will show
your sessions in your own browsers. It is still being built. Today it starts,
listens, serves its page, [pairs a browser](#pairing-a-browser), lets a
paired browser sign in and stops. [Its page](#using-its-page) shows your
sessions in part.

```text
$ c2 web
2026-12-22 14:03:05 c2 web: listening on 127.0.0.1:7280 and [::1]:7280. Press Ctrl+C to stop.
2026-12-22 14:03:05 c2 web:   http://localhost:7280
2026-12-22 14:03:05 c2 web:       The web monitor cannot tell what forwards to this port: whatever does is served as localhost, and only a paired browser gets in.
2026-12-22 14:03:05 c2 web: Stop the transport when you stop the web monitor, and take particular care on a machine other people can log in to.
^C2026-12-22 14:20:41 c2 web: stopped: Ctrl+C
```

It runs in the foreground, with or without a terminal, until you press
Ctrl+C, and then exits with 130. A termination signal ends it with 143, and
closing its terminal with 129. Nothing but this command starts a web monitor:
`c2 web pair` talks to the one that is running and never starts one.
`--force` is described under
[One climon2 home, one computer](#one-climon2-home-one-computer).

- **Where it listens.** On this computer's two **loopback addresses**,
  `127.0.0.1` and `::1`, and on no other address. Only programs on this
  computer can connect to a loopback address, and any of them can, whichever
  user runs it. No setting makes the web monitor listen anywhere else. It
  speaks plain HTTP. On a computer that has no `::1`, it listens on
  `127.0.0.1` alone.
- **The port** is 7280, or the one
  [`web.port`](configuration.md#the-web-monitor-web) sets. If another program
  is using it, the web monitor does not start, and it tries no other port:

  ```text
  climon2: error: cannot listen on 127.0.0.1:7280: another program is using the port, and c2 web uses no other (the web.port setting chooses it)
  ```

- **One for each climon2 home.** A second `c2 web` in the same home exits
  with 125. It names the first and changes nothing:

  ```text
  climon2: error: a web monitor is already running in this climon2 home (process 41873, port 7280)
  ```

  The web monitors of two homes do not affect each other. Give each home a
  port of its own.
- **Your settings.** It reads `config.toml` once, when it starts, and checks
  every table. A mistake anywhere stops it with 125 and the message that
  [`c2 config`](#a-file-with-mistakes) shows for it.
- **When you install a new version**, a running web monitor restarts into it
  by itself, in the same terminal and with the same flags. It reads
  `config.toml` again then, but keeps the port it has: a changed `web.port`
  waits until you start `c2 web` yourself. If the file has a mistake at that
  moment, the web monitor does not restart. It says what is wrong, keeps
  serving with the settings it has, and restarts once the file is correct:

  ```text
  2026-12-25 09:12:44 c2 web: not restarting into climon2 1.5.0 yet: config.toml is invalid: web.pairing_days must be an integer from 1 to 365. The web monitor keeps serving as it is, and restarts once that is corrected.
  ```

  A mistake that only the new version finds stops the web monitor. Its
  terminal says why.
- **What it keeps.** A folder named `web` in the climon2 home, which only
  your user can read. It holds a lock file and, while a web monitor runs,
  `state.json`: the web monitor's process ID and when that process was
  created, its port, the public addresses it serves, when it started, its version and where
  `c2 web pair` reaches it. Once a browser is paired
  it also holds `browsers.json`, the list of paired browsers: each one's
  name, its public key, the address it was paired at, when it was paired,
  when it was last used and which session it showed last. A page that you
  open or reload goes back to that session. The file
  holds no secret, because a browser's private key never leaves the
  browser. `browsers.lock`, an empty file beside it, is held for the moment
  in which the list is changed. Once a passkey is begun the folder holds
  `passkeys.json` too, the public part of each passkey, and
  `passkeys.lock`, which is held in the same way. These files are climon2's own, and their form can change with any
  version. Beside that folder, `web-preferences.toml` holds
  [the choices you made in web views](../behaviour/web-monitor/preferences.md),
  which every browser shares. You may edit it while `c2 web` does not run.
- **Its log.** Each run has its own file, whose name starts with `web-`, in
  the folder `logs/general` of the climon2 home. It says when the web monitor
  started, with which settings as they were for that run, and when and why it
  stopped. It also records
  each pairing that was started, each wrong code, and how each pairing ended,
  naming a browser that was paired, and each pairing that ended because
  its browser was not used. It never holds a pairing code or a check
  number.
  [Diagnostics](terminals.md#diagnostics) says how long logs are kept. If the log is full or
  cannot be written, the terminal says so once and the web monitor keeps
  running.

On Windows Ctrl+Break stops the web monitor as Ctrl+C does, and closing its
console window, signing out and shutting down stop it too. While you select
text in the console window, Windows holds back what `c2 web` prints there;
the web monitor keeps serving. Its files are open to you alone, by their
owner and access list instead of a file mode.

### Using its page

The page is still being built, and shows your sessions in part. In a window at
least `web.wide_from_px` wide, the list of sessions stands beside the session,
in the **sidebar**. A narrower one, and a phone's even when it is held on its side, has the
list in a sheet that opens from the bottom.

- **`Ctrl+S`** moves the keyboard into the sidebar. Pressed there, it shrinks
  the sidebar to one circle for each session and goes back to the session. The
  next press widens it again. Only `Ctrl+O`, which hides everything around
  the session, hides the sidebar.
- **After you delete a session**, the next one in the list is highlighted, or
  the one before it if you deleted the last.
- **Scrolled back**, a button takes you to the newest row: `↓ Live` in a
  running session, and `↓ End` in the history of a finished one or of one that
  is not connected.
- **In full screen** the page says how to leave as it starts. In a browser
  that lets a page have the Escape key, such as Chrome or Edge, Escape goes to
  the session and holding it leaves full screen. In any other, such as Firefox
  or Safari, Escape leaves full screen.
- **Ctrl+Break** (Ctrl and the Pause key) reaches the program of a session on
  Windows, while the keyboard is in that session. Elsewhere it does nothing. A
  Mac's keyboard and an on-screen keyboard have no such key.
- **On a tablet or a phone** choosing a session leaves the on-screen keyboard
  down. Tap the session to bring it up.
- **On a phone** the row of a session in the list says what is wrong with it.
  To have it on the strip under the session too, add `error` to
  [`web.strip.items`](configuration.md#the-items-of-the-web-view).
- **Letters that join**, such as those of Arabic, are wider or narrower than
  their cells in some fonts. Text after them on the same row may then stand
  slightly out of place. Only the drawing is affected, and not what the
  program wrote.

### Whether it runs

`c2 web status`, or `c2 w s`, says whether the web monitor of the climon2
home runs, where, how notifications stand, and how full it is:

```console
$ c2 web status
running: process 41873, since 2026-12-22 14:03
port: 7280
  http://localhost:7280
  https://web.example.com
      treat as readable by a third party · not known who can reach it
transport: none
notifications: on in 1 browser
2 of 16 web views · 1 of 32 paired browsers
```

Under each address but `localhost` it says who can read the traffic there
and who can reach the address, as far as the web monitor knows. It knows
neither for an address that you listed yourself; see
[Addresses and transports](#addresses-and-transports). The last line counts
the web views that are open and the [paired browsers](#pairing-a-browser),
each against the most there can be. The time is the computer's local time.

The line `notifications:` says in how many paired browsers notifications are
on, or `not offered` with the reason, such as the setting
`web.notifications.enabled` being off. The web monitor sends notifications
only to the push services of Apple, Google, Microsoft and Mozilla and to the
hosts that you list by their exact names in
`web.notifications.extra_push_hosts`. When a browser's push service is at
any other host, that browser cannot turn notifications on, and the browser
is told only that it did not work. The status names the host:

```console
notifications: on in 1 browser
  browser 5f2c91ab: not working, its push host push.example.net is not known
  browser 0d3e77c4: not turned on, its push host push.example.org is not known
  To allow a push host, add it to web.notifications.extra_push_hosts and start c2 web again.
```

- `not turned on` names a host that was refused when the browser tried.
  Nothing was stored and nothing was sent there. The web monitor remembers
  the last 8 such hosts until it stops.
- `not working` names a browser that turned notifications on while its host
  was listed. The host is listed no more, so the browser is sent nothing.
  Its subscription is kept, and works again once you list the host and
  start `c2 web` again.

Only list a host that you know to be the push service of a browser you use:
the web monitor will send notifications to it. An address that is not an
`https` address of a host name with no port can never be allowed, and only
the output of `c2 web` says that one was refused.

With no web monitor running it prints `not running`. A script can go by the
exit status alone:

| Status | Meaning |
| --- | --- |
| 0 | The web monitor runs |
| 1 | No web monitor runs, also when one was killed and left its files behind |
| 2 | Usage error |
| 125 | climon2 cannot tell, and says why |

It cannot tell when `state.json` in the folder `web` cannot be read, or when
the web monitor does not answer within 5 seconds or is another version of
climon2:

```text
climon2: error: cannot tell whether a web monitor runs: /home/me/.climon2/web/state.json: the state file is damaged
```

`c2 web status --json` prints the same facts as one line of JSON, and
`{"running":false}` when no web monitor runs. Here it is spread over several
lines:

```json
{
  "addresses": [
    {"address": "http://localhost:7280", "reach": null, "reads": null, "transport": null},
    {"address": "https://web.example.com", "reach": null, "reads": null, "transport": null}
  ],
  "notifications": {
    "not_working": [],
    "offered": true,
    "on": 1,
    "refused": [],
    "setting": "web.notifications.extra_push_hosts",
    "why": null
  },
  "paired_browsers": 1,
  "paired_browsers_most": 32,
  "pid": 41873,
  "port": 7280,
  "running": true,
  "since": 1797980585,
  "transport": "none",
  "web_views": 2,
  "web_views_most": 16
}
```

`since` is in seconds since the Unix epoch. A null says that something is
not known: `paired_browsers` is null when the list of them cannot be read.
`not_working` and `refused` hold a browser ID and a host name for each line
shown above.

The command only asks. It starts, stops and changes nothing, and it reads no
setting, so it answers with a `config.toml` that has a mistake too.

### Addresses and transports

A **transport** is whatever you use to reach the web monitor from another
device, such as a tunnel or an SSH forward. A **public address** is an
address other than `localhost` at which a transport makes the web monitor
reachable. You list public addresses in
[`web.addresses`](configuration.md#the-web-monitor-web).

- **Who can read the traffic.** When it starts, the web monitor names each
  address it is served at. Under each public address it says who can read
  the traffic there. It knows nothing about an address you listed yourself,
  so it tells you to treat it as one a third party can read and change, and
  says that it cannot tell whether the address is open to anyone:

  ```text
  $ c2 web --address https://web.example.com
  2026-12-22 14:03:05 c2 web: listening on 127.0.0.1:7280 and [::1]:7280. Press Ctrl+C to stop.
  2026-12-22 14:03:05 c2 web:   http://localhost:7280
  2026-12-22 14:03:05 c2 web:       The web monitor cannot tell what forwards to this port: whatever does is served as localhost, and only a paired browser gets in.
  2026-12-22 14:03:05 c2 web:   https://web.example.com
  2026-12-22 14:03:05 c2 web:       Treat this address as readable and changeable by a third party.
  2026-12-22 14:03:05 c2 web:       The web monitor cannot tell whether this address is open to anyone; only a paired browser gets in.
  2026-12-22 14:03:05 c2 web: Stop the transport when you stop the web monitor, and take particular care on a machine other people can log in to.
  ```

  The web monitor always starts, whatever a transport lets through. Whom to
  trust with the traffic is your choice.
- **What those lines do not cover.** The web monitor never finds out by
  itself where it can be reached. It cannot tell whether an address you
  listed is open to anyone. It serves `localhost` on any port a request
  names, because an SSH forward may use another local port, so it cannot
  tell whether some other program forwards to its port either. In every
  case only a paired browser gets past the pairing page.
- **Stop the transport too.** While the web monitor is stopped and its
  address is still reachable, another program could answer there. So stop
  the transport when you stop the web monitor, and take particular care on
  a computer that other people can log in to. When the web monitor runs
  again, it and its page remove what such a program left in a browser. That
  is no full repair: if a paired browser opened the address while another
  program answered there, clear this site's data in that browser, and then
  pair it again.
- **For one run.** `--port`, `--address` and `--transport` each take the
  place of a setting, `web.port`, `web.addresses` and `web.transport`, for
  that run only. Give `--address` once for each address; together they
  replace the whole list. A value the setting would refuse is a usage
  error. Nothing is written to `config.toml`, and the next run is as the
  file has it.
- **Transport plugins.** `web.transport` and `--transport` name a transport
  plugin for the web monitor to start, or `none`. This version of climon2
  has no transport plugins, so any name but `none` stops `c2 web` with 125:

  ```text
  climon2: error: no transport plugin named "tailscale" is installed (the web.transport setting, or --transport, names it; "none" starts no transport)
  ```

  Start your transport yourself and list its address.

### Pairing a browser

**Pairing** is the one-time step that lets a browser use the web monitor.
The browser makes a key that never leaves it, and the web monitor remembers
the public half. `c2 web pair`, or `c2 w p`, pairs one browser with the web
monitor that is running for the climon2 home. Run it in a terminal on the
same computer:

```text
$ c2 web pair
Pairing code: 7KQ2 MZ4T

Open http://localhost:7280 in the browser to pair, and enter the code there.
The code is good for 2 minutes and for one browser. Ctrl+C cancels.
Waiting for the browser...
```

That is a pairing at `localhost`, which is where the command pairs when the
web monitor has no [public address](#addresses-and-transports).
With one public address it pairs there, and with several it lists them and
asks which:

```text
$ c2 web pair
The web monitor has 2 public addresses:
  1  https://web.example.com
  2  https://tunnel.example.net
Pair at which one? Type its number, 1 to 2, and press Enter: 
```

Type the number and press Enter. Anything else is asked again, and a line
typed before the question appeared does not count. `--address`, or `-a`,
names the address and skips the question:

```text
$ c2 web pair --address https://tunnel.example.net
```

An address that the running web monitor does not serve ends the command
with 125 and the addresses it does serve. Ctrl+C at the question ends the
command with 130, and nothing was started.

For a public address the command draws a **QR code** above the waiting
line, with the pairing code beside it:

```text
To pair a phone or a tablet, scan the QR code with it.
Or open https://web.example.com in the browser to pair, and enter the code there.
The code is good for 2 minutes and for one browser. Ctrl+C cancels.
```

The QR code holds the address with the pairing code after a `#`. A phone
that scans it opens climon2's page at that address, and the page takes the
code out of the address at once and enters it for you. The code is then in
no history entry of the browser and in no request's address. Everything
after that is the same as for a typed code: you still compare the check
number and press Approve.

The QR code is drawn in black on white whatever the terminal's colours are.
It is drawn only when the terminal can show all of it at once, with the
two lines below it. One for a short address needs 62 columns and 21 rows,
and a longer address needs more. In a smaller terminal the command shows
the typed code alone and a line that says what the QR code would need:

```text
This terminal is too small to show the QR code, which needs 62 columns and 21 rows.
```

Enlarge the terminal and run `c2 web pair` again for a QR code: one that is
shown is not drawn again when the terminal changes its size. `c2 web`
itself never draws a QR code. A pairing at `localhost` has none either,
because a QR code is for another device, which cannot reach `localhost`.

Scanning the QR code is the safer way to enter a code on another device,
because the address comes from the web monitor and not from typing. The
pairing code works at every address the web monitor serves, so a browser
can also type it at `localhost`.

When a browser has entered the code, the command shows this in place of
everything else on the terminal:

```text
A browser entered the pairing code.

  Address it used: "http://localhost:7280"
  Check number:    041 977

Approve only if that browser shows the same check number.

  Name: "Safari, iPhone"
        Type to change the name.

  [  Approve  ]   [> Cancel <]

Tab or an arrow key chooses a button, and Enter presses it. A click presses one too.
Escape or Ctrl+C cancels.
```

After Approve, the terminal shows what it showed before, and one more line:

```text
Paired "Safari, iPhone" (browser ID 5f2c91ab).
```

1. **The code.** Enter the **pairing code** in the browser. Capitals, spaces
   and hyphens do not matter. The code works once, for one browser, for two
   minutes, and five wrong codes cancel it.
2. **The check number.** The browser and the command each show six digits,
   the **check number**, which each works out from the browser's key. Compare
   them. If they differ, or if you did not just enter the code yourself,
   another browser took the code: do not approve.
3. **The approval.** Press **Approve**: click it, or choose it with Tab or
   an arrow key and press Enter. Only this pairs the browser. The marks
   `>` and `<` show the chosen button, and at the start that is **Cancel**,
   so Enter alone pairs nobody. Cancel, Escape and Ctrl+C all end the
   pairing with nobody paired. Nothing you typed or clicked before the
   buttons appeared counts. Pasted text never presses a button: its
   characters go into the name, and nothing else in it counts. This
   holds in a terminal that marks pasted text, as current terminals do.
4. **The name.** The browser is paired under the name it gave itself,
   unless you change it first: Backspace removes a character and typing
   adds one. The name can be changed later.

You have five minutes to answer from the moment the browser entered the
code. After that the pairing ends by itself with nobody paired, and the
command and the browser both say that the time ran out. Run `c2 web pair`
again for a new code.

Only one pairing is under way at a time. Running `c2 web pair` while another
one waits ends the older one with nobody paired, and both say so. The older
command ends with:

```text
climon2: error: a newer pairing took this one's place; no browser was paired
```

At most 32 browsers are paired. With 32 paired already, `c2 web pair` shows
no code and ends with:

```text
climon2: error: 32 browsers are paired already, and no more can be; no browser was paired. Revoke one first: c2 web revoke <browser>
```

Nothing is removed to make room. The command ends the same way when the
last place was taken while its pairing waited for your approval.

The newer one shows this line with its code:

```text
This pairing took the place of one that was under way, whose code no longer works.
```

A code that nobody entered within its two minutes, and a code after five
wrong ones were entered, end the command the same way, each with its
reason. A web monitor that restarts keeps its paired browsers and no code:
a pairing that was under way is gone, and the command says that the web
monitor went away.

Approve can be pressed, by a key or by a click, only while the terminal
shows the address, the check number and both buttons whole. A terminal too
small for that shows this in the dialog's place:

```text
The terminal is too small to approve here.
Enlarge it to see the dialog.
Escape or Ctrl+C cancels.
```

Only Escape and Ctrl+C do anything then. Enlarge the terminal and the
dialog comes back, with Cancel chosen: any change of the terminal's size
chooses Cancel again. A click works where the terminal reports clicks to
programs; the keys always work.

The command ends with 0 once the browser is paired, and prints the
**browser ID**: eight characters that tell this browser from the others in
the web monitor's log. Ctrl+C ends it with 130 at any moment and leaves no
code behind: the web monitor cancels the pairing, so the code that the
terminal still shows works no longer, and the terminal is as it was. On
Windows Ctrl+Break does the same. Every other ending pairs nobody, says why
and exits with 125. That includes the two things the command needs:

```text
climon2: error: no web monitor is running; start one with c2 web
climon2: error: c2 web pair needs a terminal: it shows a pairing code, and a check number to compare
```

What the browser does while this happens is the browser's side of the
[web view protocol](../protocol/web-view/README.md): climon2's page asks for
the code, or takes it from the link of a QR code, and shows the check
number while it waits.

The check number proves that the browser you approve is the one that
entered the code. It cannot prove that the browser is showing climon2's own
page; the [threat model](../threat-model.md#how-a-browser-is-paired) says
what that leaves open.

### Listing and renaming browsers

`c2 web list`, or `c2 w l`, lists every paired browser of the climon2 home,
and then every passkey:

```console
$ c2 web list
BROWSER   ID        STATE                                          LAST USED   PAIRED      NOTIFICATIONS  ADDRESS
"Phone"   5f2c91ab  connected, 2 web views since 2026-12-22 14:03  now         2026-12-17  on             "http://localhost:7280"
"Laptop"  c04d7e12  -                                              2026-12-20  2026-12-18  off            "https://web.example.com"

PASSKEY        ID        ADDED       LAST USED
"Phone's key"  1fe5bd18  2026-12-19  -
```

A row under `BROWSER` is a paired browser and its ID is a browser ID. A row
under `PASSKEY` is a passkey and its ID is a passkey ID. Either ID names its
row to [`c2 web revoke`](#revoking-a-browser). A browser that you paired at
two addresses has a row for each, with the same browser ID.

`STATE` says how many web views the browser has now and since when, or `-`
when it has none. `LAST USED` is `now` for a connected browser and otherwise
the day it was last connected; a browser that never connected since has the
day it was paired. The web monitor does not keep when a passkey was last
used, so a passkey has no last use: the browser that one paired is listed
with its own.

`NOTIFICATIONS` says whether the browser has notifications on. It is `on`,
`off`, or `not working`: the browser turned them on, and the web monitor
sends it nothing, because its push service is at a host that the settings
do not send to now ([Whether it runs](#whether-it-runs) says how to allow
one). With no web monitor running, the command reads this from
`subscriptions.json` and the settings. When that file cannot be read, the
column shows `not known` and the command exits with 125 after it has listed
everything else.

Dates are in the machine's local time. Names and addresses are shown in
quotes, with every character that would not be seen written as an escape,
and cut to 64 bytes.

The command reads the files itself and changes nothing, so it works whether
or not a web monitor runs. Who is connected is known to a running web
monitor alone, and the command asks it. With none running, nobody is
connected. When a web monitor runs and does not answer within 5 seconds, or
is another version of climon2, the command still lists what the files hold,
shows `not known` under `STATE`, and exits with 125:

```text
climon2: error: the web monitor did not answer, so who is connected is not known. Nothing was stopped
```

`c2 web list --json` prints the same facts as one line of JSON: `browsers`
and `passkeys`, each a list. A browser has `id`, `name`, `address`,
`paired`, `last_used`, `views`, `since`, `notifications`,
`notifications_working`, `notifications_ended` and `hide_names`; a passkey has `id`, `name`,
`added` and `last_used`. Times are seconds since the Unix epoch. `views` and
`since` are null when who is connected is not known, the four fields of
notifications are null when how they stand is not known, and a list is null
when its file cannot be read. Names are plain data there, cleaned and not
quoted.

A pairing that was not used for the days of the setting `web.pairing_days`
has ended, and is not listed, even when no web monitor has run since to
remove it from `browsers.json`. The command reads that setting, so with a
`config.toml` that cannot be used it fails before it lists anything.

The list says who is connected now. It keeps no history of connections, and
nothing disconnects a browser but [revoking it](#revoking-a-browser).

While a web monitor runs, it prints a line when a browser's first web view
connects, and its log has a record for every web view that connects:

```text
2026-12-22 14:03:05 c2 web: "Phone" (5f2c91ab) connected at http://localhost:7280
```

`c2 web edit --name <name> <browser>`, or `c2 w e -n <name> <browser>`,
renames one paired browser. Name the browser by its browser ID or by its
present name:

```console
$ c2 web edit --name Pocket Phone
Renamed "Phone" to "Pocket" (browser ID 5f2c91ab).
```

The command changes `browsers.json` itself, so it works whether or not a web
monitor runs, and then tells a running web monitor, which takes the name
before it answers. Only the name changes: the browser stays paired and
connected. A browser that you paired at more than one address is renamed at
all of them, with a line for each. The new name is kept without control
characters and cut to 64 bytes, and the command shows it as it is kept. A
name with nothing left to show is refused. When two browsers have the name
you gave, neither is renamed, and the command lists their browser IDs, as
`c2 web revoke` does. A passkey cannot be renamed.

A web monitor that runs and does not answer within 5 seconds is left
running, and the command exits with 125. The name is changed in the file by
then:

```text
climon2: error: the web monitor did not answer, so it may still show the old name. Nothing was stopped
```

`c2 web edit --notifications off <browser>`, or `c2 w e -N off <browser>`,
turns one paired browser's notifications off:

```console
$ c2 web edit --notifications off Phone
Turned notifications off in "Phone" at "http://localhost:7280" (browser ID 5f2c91ab).
```

The command deletes that browser's subscription from `subscriptions.json`,
so it works whether or not a web monitor runs, and then tells a running web
monitor, which sends that browser nothing more. The browser stays paired
and connected. A browser that you paired at more than one address has a
line for each, and one whose notifications were off already says so. The
only value is `off`: nothing on the serving machine turns a browser's
notifications on. The browser's user does that, in the tab Notifications of
its own Settings. Both options can be given at once. `c2 web edit` with
neither is bad usage.

A web monitor that runs and does not answer within 5 seconds is left
running, and the command exits with 125. The subscription is out of the
file by then:

```text
climon2: error: the web monitor did not answer, so it may still send that browser notifications. Nothing was stopped
```

The command changes either file only while it holds `browsers.lock`. When
another program goes on holding that lock for 5 seconds, the command leaves
what it had not reached as it was, names the lock and exits with 125. Stop
that program, and run the command again.

### Revoking a browser

`c2 web revoke <browser-or-passkey>`, or `c2 w r <browser-or-passkey>`,
ends one browser's pairing, or [removes a passkey](#removing-a-passkey).
Name the browser by its browser ID, or by the name you gave it when you
approved it:

```console
$ c2 web revoke Phone
Revoked "Phone" (browser ID 5f2c91ab).
```

Nothing is asked first. The command takes the browser out of
`browsers.json` itself, so it works whether or not a web monitor runs. It
then tells a running web monitor, which closes every web view of that
browser before it answers: when the command has ended with 0, that browser
is connected no longer. Its page shows the pairing page and says
`This browser is no longer paired with this web monitor. It was revoked, or
went unused too long.` From then on the web monitor refuses that browser's
key, until you pair the browser again. The command also deletes that
browser's notification subscription from `subscriptions.json`, so the
browser is sent no notification from then on, and has none on when you pair
it again.

Text that is a paired browser's ID always means that browser, whatever
another browser is named. A browser that you paired at more than one address
has one browser ID and is revoked at all of them. When two browsers have the
name you gave, neither is revoked, and the command lists their browser IDs
for you to choose from:

```text
climon2: error: no paired browser has the name or the browser ID "Tablet", and no passkey has that passkey ID
climon2: error: the name "Phone" is shared by the paired browsers with the browser IDs 5f2c91ab and c04d7e12; name one by its browser ID
```

A web monitor that runs and does not answer within 5 seconds is left
running. The browser is out of the list by then, so it cannot connect again,
but a web view that it already has may still be open:

```text
climon2: error: the web monitor did not answer, so a web view of that browser may still be connected. Nothing was stopped. To shut every browser out, run c2 web revoke --all
```

The command exits with 125 then, as it does for every other failure. Run it
again once the web monitor answers and it finishes the work. To shut every
browser out whether or not the web monitor answers, see
[Revoking everything](#revoking-everything).

The command changes `browsers.json` only while it holds `browsers.lock`, and
`passkeys.json` only while it holds `passkeys.lock`. When another program,
such as a web monitor that hangs, goes on holding the lock for 5 seconds,
the command leaves that file as it is and exits with 125. The browser is
still paired then:

```text
climon2: error: /home/me/.climon2/web/browsers.lock: another program holds it and did not let go of it within 5 seconds, so the file it guards was not changed. To shut every browser out, run c2 web revoke --all, which needs no lock
```

### Pairing again with a passkey

A browser may lose its key: Safari may delete a site's data when you have not
visited it for a week. A **passkey** pairs such a browser again with no
pairing code, so you do not need the serving machine. It is a key that your
phone, your computer or a password manager holds, and uses only after it
checked that it is you, by a fingerprint, a face or its PIN.

1. In a paired browser, open Settings and its tab Passkeys. Type a name for
   the passkey and choose Add a passkey. The browser shows its own prompt.
   The passkey is then listed there and in `c2 web list`.
2. Later, in a browser that shows the pairing page, choose Pair again with a
   passkey. The browser is paired at once, as a new paired browser. The
   serving machine prints a line that says so.

What to expect:

- **A passkey works at one address.** One that you added at `localhost`
  does not pair a browser at a
  [public address](#addresses-and-transports), nor the other way round, and
  one added at a public address does not work at another. Add a passkey at
  each address where you want to pair again. At any other address the
  browser offers no passkey of this web monitor, or the page says that the
  passkey was not accepted.
- **When a public address changes, its passkeys stop working.** Remove them,
  and add new ones at the new address.
- **Whoever holds a passkey and can unlock its device can pair a browser**,
  for as long as it is listed. Remove a passkey that you no longer trust,
  in Settings or as the next section says. Revoking the browser that a
  passkey paired does not remove the passkey.
- **Removing a passkey here does not delete it from your device.** The
  device may still offer it. The web monitor refuses it.
- Passkeys are tried with Chromium's simulated device alone. Firefox and
  Safari were not tried with a passkey of their own.

The [threat model](../threat-model.md#how-a-browser-is-paired) says what a
passkey promises and what it does not.

### Removing a passkey

The same command as for a browser removes a passkey. Name it by its passkey ID, such as
`1fe5bd18`, which `c2 web list` shows:

```console
$ c2 web revoke 1fe5bd18
Removed the passkey "Phone's key" (passkey ID 1fe5bd18).
```

Nothing is asked first, and the command works whether or not a web monitor
runs. A passkey's name does not name it here. The passkey is gone for the
web monitor from the moment the command has changed `passkeys.json`. No web
view is closed and no browser's pairing ends: a browser that was paired
stays paired until you revoke the browser.

When the text is a passkey ID and also the name of a paired browser, the
command revokes neither and says so:

```text
climon2: error: "1fe5bd18" is the passkey ID of the passkey "Phone's key", and names a paired browser as well (browser ID 5f2c91ab). Nothing was revoked. A browser is also named by its browser ID
```

Revoke the browser by its browser ID first, if that is what you want; the
text then means the passkey.

A browser ID always revokes its browser. A browser ID and a passkey ID have
the same form, and when the text is both, the command revokes the browser
and removes the passkey too, with a line for each:

```console
$ c2 web revoke 5a0f34de
Revoked "Tablet" (browser ID 5a0f34de).
Removed the passkey "Tablet's key" (passkey ID 5a0f34de).
```

Add the passkey again if you still want it. If one of the two cannot be
removed, the other is removed all the same, and the command exits with 125
and says what failed.

A web monitor that does not answer within 5 seconds is left running here
too, and the command exits with 125. The passkey is out of the file all the
same.

The browser keeps its own key after it is revoked. The key is worth nothing
to this web monitor until the browser is paired again, and the
[threat model](../threat-model.md#thr-01) says what revoking promises.

### Revoking everything

`c2 web revoke --all`, or `c2 w r -a`, shuts every browser out with one
command. Use it when you no longer trust a browser and do not know which,
or when the web monitor does not answer:

```console
$ c2 web revoke --all
Every paired browser is revoked. Every passkey and notification subscription is removed, and the notification key with them.
The web monitor closed every web view and ended any pairing code.
```

Nothing is asked first. The command does this, in this order:

1. It removes the files of paired browsers, of passkeys and of notification
   subscriptions, and the key that sends notifications. From that moment no
   browser can connect, to this web monitor or to one you start later. On
   Windows it waits up to a second for another program that has one of these
   files open.
2. It has a web monitor that runs close every web view and end the pairing
   code that is out, and waits for it to say that it has.

Your web preferences stay as they are. To let a browser in again, pair it
again with `c2 web pair`.

With no web monitor running the second line says so, and the command has
done all there is to do:

```text
No web monitor is running.
```

A web monitor that does not confirm within 5 seconds is killed. Unlike every
other `c2 web` command, this one stops it:

```text
The web monitor did not confirm, so its process (48213) was killed. A session that it controlled may have ended with it.
```

A session that you started without keeping it, and that only this web
monitor was showing, ends with the web monitor. A kept session runs on.
Start the web monitor again with `c2 web` when you want it back.

The command kills a process only when it is sure that the process is this
climon2 home's web monitor, running as you. When it cannot be sure, it
kills nothing, says so and exits with 125. A process that only has the
process ID an earlier web monitor had is never killed:

```text
climon2: error: a web monitor of this climon2 home runs and did not confirm, and its process could not be told for certain from every other, so nothing was stopped. No browser can sign in again, but a web view that is connected may stay connected until that web monitor stops. Stop it, then run c2 web revoke --all again
```

The files are gone by then, so no browser can connect again. Only a web
view that was already connected may still be open, until you stop that web
monitor yourself.

The command also exits with 125 when another program goes on holding the
lock of one of the files for 5 seconds. The files are removed then too, but
that program may write one back. The message names the lock. Stop the
program, and run the command again.

The command is safe to run again, at any time and after any failure: what is
gone stays gone, and it finishes what is left. It also works when the web
monitor that runs is another version of climon2 than this `c2`, and does not
kill it for that. The [threat model](../threat-model.md#thr-14) says what
the command promises.

### A pairing that is not used ends

A browser stays paired for as long as you use it. Use is a connected web
view: a browser that has the web monitor's page open and connected is in
use, and its pairing never ends, however long it stays.

A pairing that goes 30 days without use ends by itself. The days count from
the last moment a web view of that browser was connected, or from the
pairing if it never connected. The web monitor prints a line when it
happens:

```console
2026-12-22 14:03:05 c2 web: pairing expired: "Phone" (1fe5bd18) at http://localhost:7280 was not used
```

From then on the browser is treated as one that was revoked: its page
shows only the pairing page, and you pair it again to use it. Other
browsers are not affected.

- Change the number of days with the setting
  [`web.pairing_days`](configuration.md), from 1 to 365.
- Days in which `c2 web` does not run count as days without use. If you
  start `c2 web` after more than that many days, every pairing has ended
  and you pair your browsers again.
- A passkey does not end this way. It stays until you remove it.

The [threat model](../threat-model.md#thr-02) says what this promises.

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
`exec`, `attach`, `list`, `kill`, `monitor`, `relay` and `web` then exit
with 125 before they do anything else:

```text
climon2: error: this climon2 home is in use by another machine or container (machine 8f2c4d1e9a7b4c3d8e6f5a4b3c2d1e0f, PID namespace 4026531836). A climon2 home serves one machine: to monitor sessions on another, run `c2 relay` there and `c2 monitor pair` here. To move this home here, run `c2 home release`, or `c2 home release --force` if the host that owns it is gone. To use it from here anyway, unclaimed, give the command `--force`.
```

To use such a home anyway, give the command `--force`, for example
`c2 list --force` or `c2 exec --force --detached make`. For `exec` it goes
with its other options in any order; for the others it comes
first, as in `c2 monitor --force pair buildbox`. `exec`, `attach`, `kill`,
`list`, `monitor`, `relay` and `web` take it. The command then runs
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
`attach`, the monitor, the relay and the web monitor (see
[who reads what](configuration.md#who-reads-what)), and when any of them
refuses the file it still shows every setting, then exits with 125:

```toml
[monitor.limits.ui]
# Most frames the monitor draws a second. 1 to 120.
# INVALID: must be an integer from 1 to 120.
# Default: 30
fps = 500

# climon2: error: config.toml is invalid: monitor.limits.ui.fps must be an integer from 1 to 120
# exec, monitor and web refuse this file.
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
c2 config set web.header.items '[{ item = "status" }, { item = "label", width = 240 }]'
c2 config unset scrollback.max_rows
```

```text
scrollback.max_rows = 50000 in /home/me/.climon2/config.toml (was 20000)
Programs already running keep the value they started with.
```

- **The value.** Type a text value as it is, with no quotes. A number, `true`
  or `false` is written as in the file, and a style as one inline table in
  quotes for the shell. A list is one inline array in quotes for the shell,
  with each entry of a list of items as an inline table, as in the example
  above; `set` writes it on one line, and `[]` is an empty list. The list is
  checked as when the file is read, so an item named twice is refused.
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
  while `unset` removes one. `unset` refuses a setting written inside an
  inline table, `set` a new setting in a table written with dotted keys or
  inline, and both a style written as a table under its own header and a
  list of items written as `[[...]]` tables.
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
