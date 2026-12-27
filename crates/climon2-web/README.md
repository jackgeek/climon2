# climon2-web

The `climon2-web` executable: the
[web monitor](../../GLOSSARY.md#web-monitor) of spec
[#1300](https://github.com/jackgeek/climon2/issues/1300). A user starts it
with `c2 web` or `c2 w`; the CLI runs it from its own version folder with
the arguments it was given, as it runs the relay. Nothing else starts it. It
runs in the foreground, with or without a terminal, until a signal stops it.

So far it starts, listens and stops
([#1325](https://github.com/jackgeek/climon2/issues/1325)), keeps a log
of its start, its stop and each day it runs
([#1326](https://github.com/jackgeek/climon2/issues/1326)), and serves the
files of its page, which are compiled into it
([#1329](https://github.com/jackgeek/climon2/issues/1329)). The page shows
[the pairing page](#the-pairing-page) to a browser that is not paired, and
the list of sessions above a terminal to one that is, which draws the
session its user selects. It checks every request before it answers, and every answer
carries the fixed headers
([#1331](https://github.com/jackgeek/climon2/issues/1331)). `c2 web pair`
pairs a browser with it
([#1332](https://github.com/jackgeek/climon2/issues/1332)): the verb runs in
this same executable, so the CLI gains no dependency. A paired browser signs
in on the socket
([#1333](https://github.com/jackgeek/climon2/issues/1333)), and is told what
the monitor lists
([#1337](https://github.com/jackgeek/climon2/issues/1337)). The page pairs a
browser with a code and signs it in
([#1336](https://github.com/jackgeek/climon2/issues/1336)). It is served at
the [public addresses](../../GLOSSARY.md#web-monitor) the `web.addresses`
setting lists, beside `localhost`
([#1351](https://github.com/jackgeek/climon2/issues/1351)). A web view shows
the session its user selects
([#1339](https://github.com/jackgeek/climon2/issues/1339)): see
[Showing a session](#showing-a-session). The page draws it and sends what is
typed into it
([#1340](https://github.com/jackgeek/climon2/issues/1340)): see
[What the page draws](#what-the-page-draws). The rest of the web monitor's
records and its limits arrive with later tickets of the specification.

## What it does

A start checks these in order, and the first that fails ends it:

1. **Arguments.** None or the flags that replace a setting for one run
   ([Addresses, transports and flags](#addresses-transports-and-flags)),
   which run the web monitor, the verb `pair` ([Pairing](#pairing)), the
   verb `status` ([Whether it runs](#whether-it-runs)) or the
   verb `revoke` with one browser or passkey
   ([Revoking a browser](#revoking-a-browser), [Passkeys](#passkeys)) or
   with `--all` ([Revoking everything](#revoking-everything)):
   `climon2_core::web` parses them. Anything else is a usage error
   (status 2), before the climon2 home is touched.
2. **Configuration.** One read of `config.toml`, which checks every table,
   and the check that the monitor's limits hold one session and one web view
   (`climon2-config`). A mistake stops the start with the registry's
   message. The file is not read again. The flags are put over what was
   read, and a transport that names no installed plugin stops the start
   here.
3. **The home's lock.** `web/web.lock` in the climon2 home, in the
   owner-only folder `web`, held for the web monitor's whole life. It notes
   the process ID and the port at once, so a second start in the home fails
   naming the first, before it binds anything, and changes nothing.
4. **The listeners.** TCP on `127.0.0.1` and `::1`, on the port `web.port`
   sets, through the platform's loopback seam, which can name no other
   address. A port in use refuses the start, and no other port is tried. A
   machine that lacks one of the two addresses gets the other alone. The
   chosen transport is started here, once the port is held.
5. **The command socket.** `web.sock` in the private runtime directory
   that the configuration names, through the platform's runtime seam, which
   makes the directory when it is missing and refuses one that is not this
   user's alone. A socket that a killed web monitor left is replaced, which
   the held lock makes safe; anything else at the path refuses the start. A
   stop removes it.
6. **The state file.** `web/state.json`, owner-only, written whole under a
   new name and renamed into place: one line of JSON with `addresses` (the
   public addresses served for this run, those a transport reported among
   them, for `c2 web pair` to offer), `pid`, `port`, `since` (seconds since
   the Unix epoch), `socket` (the command socket's path) and `version`. A clean stop removes it. A web monitor that is killed leaves it behind, so only the
   held lock says that one runs.

It then records the start, prints one line that names each address
([Records](#records)), and serves on one thread. A second thread only writes
the terminal's lines.
Nothing in the loop waits on one connection. A connection is read only when
it has bytes; once its request's first line and headers are whole
(`httparse`), the request is [checked](#the-request-checks) and gets a file
of [the page](#the-page), the redirect to `localhost` or one fixed refusal,
and the web monitor ends its side when the answer is written. An answer is written only as fast as the connection takes it, and
its body is the compiled-in file itself, never a copy. A client that ends
its side once it has asked still gets its whole answer. A request that is not
HTTP gets no answer. At most
64 connections that have not signed in are held at once: the newest takes the
place of the oldest. Each has 10 seconds from the moment it was accepted,
whatever it has done by then, and is then ended (`src/visitors.rs`).
One turn of the loop reads at most 64 KiB from a connection, writes at most
64 KiB to it, and admits at most 64 new ones from a listener, so no
connection keeps the web monitor from the others or from its stop.

Each turn of the loop reads the clock once, at its start
(`src/clock.rs`), and does what is due at that time. So far that is the
"still running" record: one at the normal level for every 24 hours the web
monitor runs, naming the hours (`src/running.rs`); the end of a pairing
code that nobody entered; the end of a connection that has not signed in
within its 10 seconds; and, at each whole minute of the run, the summary of
what visitors were refused ([Records](#records)).

## Pairing

`c2 web pair` pairs one browser, as the
[sign-in page](../../docs/for-humans/protocol/web-view/sign-in.md) of the web
view protocol and the
[command socket's pages](../../docs/for-humans/protocol/web-control/README.md)
say. The parts:

| File | What it holds |
|---|---|
| `src/pairing.rs` | The pairing itself, as a state machine with no I/O: one outstanding code, its two minutes, the five wrong codes, the browser that waits and its five minutes, who may approve, and the five minutes that a paired browser which started it may be away. |
| `src/pairing/starter.rs` | The place that started a pairing: a connection of the command socket, or a paired browser, which is one key at one address. |
| `src/code.rs` | A pairing code: drawn from the operating system's randomness with every character equally likely, and compared in constant time. |
| `src/key.rs` | A browser's public key, accepted only as a point on the curve in the one encoding, and the check number and browser ID worked out from it. |
| `src/browsers.rs` | `web/browsers.json`, the owner-only file of paired browsers: the name, the public key, the address, the time of the pairing, the last use and the session shown last of each. |
| `src/site.rs` | What joins them: the answers to `POST /pair` and `POST /pair/status`, and the start, approval and cancellation that the command socket or a web view asks for. |
| `src/standing.rs` | What a web view is told of its paired browser's pairing: the `pairing` message, and the `notice` for one that ended with nobody paired. |
| `src/control.rs` | The command socket: the peer check, the opening, and `pair`, `approve` and `cancel`. |
| `src/pair.rs` | The command: what it shows, what it asks, and what it sends. Its dialogue is a pure function of what it is told and what is typed. |
| `src/pair/choice.rs` | Which address the pairing is for: the one `--address` names, the only public one, the one the user chooses by number, or `localhost`. |
| `src/pair/invitation.rs` | What is shown once the pairing is started: the code and the address and, for a public address, the QR code with the code beside it, when the terminal shows all of it. |
| `src/pair/approval.rs` | The approval dialog, with no I/O: its text, where its buttons are, which keys and clicks press them, and the name as it is edited. |
| `src/pair/console.rs` | The terminal the dialog is drawn on: the other screen, raw input and click reports while the dialog is open, and their restoration. Before the dialog it reads one thing: the line that answers which address. |

The order of events for one browser:

1. The command finds the socket in the state file, connects, and checks that
   the other end is this user's process. With no state file, or nobody
   listening, it says that no web monitor is running. Without a terminal on
   both its input and its output it says that, and sends nothing.
2. The command settles the address. The state file lists the web monitor's
   public addresses: with none the pairing is at `localhost`, with one at
   that one, and with several the command lists them and reads a number
   from the terminal, a line as the terminal gives lines. A line typed
   before the question is dropped, and an answer that is no number of the
   list is asked again. `--address` settles it without a question; an
   address that the web monitor does not serve is refused with 125 and the
   addresses it does serve. The answer chooses an address and approves
   nothing.
3. `pair` draws a code. The command shows it. Starting another pairing ends
   this one. For a public address the `code` message carries `link`, the
   address with the code after a `#`, and the command draws it as a QR code
   with the typed code beside it
   ([ADR 0024](../../docs/adr/0024-web-monitor-links-a-closed-list-of-crates.md)
   names the crate). It is drawn in half-block characters, black on white
   whatever the terminal's colours
   ([ADR 0025](../../docs/adr/0025-web-monitor-windows-security.md)), with
   a quiet zone of four modules, and only when the terminal shows all of
   it at once with the two rows below it. A smaller terminal gets the
   typed code alone and a line that says what the QR code needs. It is not
   drawn again when the terminal changes its size. `c2 web` itself draws
   none.
4. A browser's `POST /pair` with that code makes it the browser that waits.
   The command shows the check number and the address the browser used, both
   in quotes where they came from the browser.
5. The command draws its approval dialog on the terminal's other screen:
   the address, the check number, the name and two buttons. `approve` is
   sent only when the user presses Approve, by a click or by choosing it
   and pressing Enter; Cancel is the one chosen at the start. `approve`
   saves the browser to the file, and only a saved browser is told
   `paired`. Five minutes after the browser entered the code, an
   unanswered pairing ends by itself with `unanswered`.
6. A command that ends, for any reason, closes its connection, and that
   cancels its pairing: Ctrl+C exits 130 and leaves no code behind. The
   code that the terminal still shows is refused from then on. At the
   question nothing is started yet, and Ctrl+C there starts nothing.

Ctrl+C, a termination signal or a hang-up stops it with 128 plus the
signal's number: 130, 143 or 129. [Stopping](#stopping) says what it does
first. Any other failure is the climon2 error
code, 125, with one line on stderr.

A paired browser pairs another from a web view, with `pairing_start`,
`pairing_approve` and `pairing_cancel` of the
[web view protocol](../../docs/for-humans/protocol/web-view/README.md#pairing-another-browser).
It is the same pairing with another place that started it: the code, the
check number, the limits and the approval are the command's. What differs:

- The place is the paired browser, one key at one address, and no
  connection. The pairing stays under way when the web view that started it
  loses its connection, and any web view of that browser is shown it and may
  approve or cancel it.
- Only the web views of that paired browser are told the code and the check
  number. A web view of another paired browser is told that it has no
  pairing, and its approval and its cancellation change nothing.
- The browser that entered the code is told the name of the paired browser
  whose approval it waits for.
- Each turn of the loop notes whether that paired browser has a connection
  that signed in. Five minutes after the last turn in which it had one, on
  the web monitor's clock, the pairing is cancelled.
- A pairing that ended with nobody paired is said in a `notice` to the web
  views that were shown it. One that paired a browser is announced in
  every web view ([Announcements](#announcements)).

At most 32 browsers are paired
([#1362](https://github.com/jackgeek/climon2/issues/1362)). The limit is
judged when a pairing is started, by `c2 web pair`, by a web view or by a
passkey, and again when a browser is saved, with the file's lock held, so
pairings that run together cannot make 33. A pairing that is refused for it
takes nobody's place. Nothing is removed to make room, and a pairing that
ended by expiry does not count (`src/browsers.rs`, `src/site/limit.rs`).

## Revoking a browser

One paired browser is revoked from the serving machine with
`c2 web revoke <browser>`, or from a web view with
[`browser_revoke`](../../docs/for-humans/protocol/web-view/browser-revoke.md)
([#1355](https://github.com/jackgeek/climon2/issues/1355)). Both do the same
two things in the same order: the browser is taken out of
`web/browsers.json`, and then every web view of it is closed with code 4003.
The parts:

| File | What it holds |
|---|---|
| `src/browsers.rs` | Who a name or a browser ID means, the removal of a browser wherever it was paired, and the lock, `web/browsers.lock`, that every change of the file holds. |
| `src/lock.rs` | How long a lock that another program holds is waited for: 5 seconds on a command's clock, a tenth of a second in a turn of the web monitor, and never without a limit. It is let go of while another program that has the file itself open is waited for. |
| `src/revoke.rs` | The command, which also [removes a passkey](#passkeys): it changes the file, says what it revoked, sends [`reread`](../../docs/for-humans/protocol/web-control/reread.md) to a running web monitor and waits 5 seconds for the answer. |
| `src/control.rs` | `reread` on the command socket, from a command of any build, and its answer once the web views are closed. |
| `src/views/revoking.rs` | A web view's request, and the closing of the web views of a pairing that is gone. |

What it promises:

- The command needs no web monitor. It changes the file itself, and a web
  monitor that starts later refuses the browser.
- A sign-in reads the file each time, so a revoked browser's key is refused
  from the moment the file is changed, whether or not the web monitor has
  been told.
- The web monitor answers the command, and a web view's request, only after
  each web view of the browser has been closed. A closed web view is told
  nothing more, and nothing more is taken from it.
- A pairing that the revoked browser started from a web view is cancelled
  with it. When the command revoked it and it has no web view connected,
  that pairing ends as any does whose browser stays away: nobody can
  approve it, and it is cancelled at five minutes.
- A revoked browser is sent no notification from the moment the file is
  changed: who is paired is looked up for each one. Its subscription is
  deleted from `web/subscriptions.json`, by the command itself and by the
  web monitor's loop
  ([Notifications follow the pairing](#notifications-follow-the-pairing)).
- A browser ID is looked for before a name, so the name of one browser never
  stands in the way of revoking another by its ID. A name that two browsers
  share revokes neither.
- A browser that is paired at more than one address has one browser ID and
  is revoked at all of them.
- A web view stays while its pairing, a key at an address, is in the file.
  While the file cannot be read nobody is paired, and a `reread` closes
  every web view.
- No change of the file is lost to another: the web monitor, when it saves a
  new browser, and the command each hold the lock while they read and write.
- Nobody waits for that lock without a limit, so a program that hangs while
  it holds one keeps nobody waiting with it. `c2 web revoke` and
  `c2 web edit` wait 5 seconds on the command's clock, once for both locks
  of one command. Then they leave the file as it is, name the lock and exit
  125. `c2 web revoke` also names
  [`c2 web revoke --all`](#revoking-everything), which needs no lock.
- A turn of the web monitor tries a held lock 5 times more, 20 milliseconds
  apart, and then goes on without it. What it meant to change then fails as
  it does when the file cannot be written: a browser is not paired, a
  request of a web view is refused, a last use is not saved, which the log
  records, and a pairing that ended is tried again in the next second. A command
  holds a lock only while it reads and replaces one small file.
- A web monitor that does not answer within 5 seconds is left running. The
  command exits 125, says that a web view may still be connected, and names
  [`c2 web revoke --all`](#revoking-everything).

A revocation is announced in the web views that stay, with one record and
one line on the terminal of the web monitor that runs
([Announcements](#announcements)). What it does not do yet: a revocation
that is made while no web monitor runs leaves no record
([#1429](https://github.com/jackgeek/climon2/issues/1429)). The browser's
own key is never removed by the web monitor: a revoked browser still holds
it, and it is refused. [Paired browsers in Settings](#paired-browsers-in-settings)
says how a web view revokes a browser, and how a browser deletes its own
key.

## Revoking everything

`c2 web revoke --all` shuts every browser out with one command, whether or
not a web monitor runs or answers
([#1357](https://github.com/jackgeek/climon2/issues/1357); resolution
[#1142](https://github.com/jackgeek/climon2/issues/1142), items 14 and 15).
It asks nothing first.

| Module | What it holds |
|---|---|
| `src/revoke_all.rs` | The command: it removes the files, asks a running web monitor to read them again, stops one that does not confirm, removes again what was written meanwhile, and says what it did. |
| `src/holder.rs` | Which process is the home's web monitor, for the one command that may stop it, and the wait until a stopped one is gone. |
| `src/state.rs` | Whether the home's web monitor lock is held, and the process its note names. |
| `src/question.rs` | The request and the 5 seconds, which this command counts once from its start. |
| `climon2-platform`, `peer` and `process` | The process at the other end of a socket, as the system reports it, and stopping a process by its process ID and its start time. |

What it promises:

- **The files go first.** `browsers.json`, `passkeys.json`,
  `subscriptions.json` and `notification.key` are removed before any web
  monitor is spoken to and before anything is waited for. A web monitor
  that hangs may hold the locks under which the first two are changed, and
  that keeps neither of them. A command that is ended at any moment after
  that leaves nobody paired. The web preferences file stays.
- **They are removed again at the end, under the locks.** Whoever held one
  as the files first went may have written what it read before. The locks
  are waited for, for 5 seconds at most. One that is still held then is a
  failure, with exit 125: the files are removed all the same, and may be
  written back.
- **A running web monitor is asked with
  [`reread`](../../docs/for-humans/protocol/web-control/reread.md)**, the
  one request that is the same in every version. It closes every web view,
  cancels the pairing under way whoever started it, because the file holds
  nobody, and lets go of the subscriptions and the notification key it
  held, before it answers. A web monitor of another version confirms as
  one of this version does, and is not stopped.
- **A web monitor that does not confirm within 5 seconds is killed.** The
  5 seconds are read from the command's clock and counted once from its
  start. The command names the process, says that a session it controlled
  may have ended with it, and exits 0.
- **Nothing is killed that is not known for certain.** A process is
  stopped only when the home's web monitor lock is held and its note names
  the process, the system reports that same process, running as this user,
  at the other end of the home's command socket, and the connection to it
  is still open. A number in a file alone stops nothing. When that cannot
  be shown the command stops nothing, says so and exits 125. Windows
  reports no process at the other end. There the web monitor's own state file
  names it, by its process ID and when it was created, and the system must
  say the same.
- **What was written meanwhile goes too.** After the web monitor confirmed
  or ended, the files are removed again. When a web monitor that confirmed
  had written something, it is asked again, within the same 5 seconds.
- **Running it again ends in the same state**, after a failure or after it
  was ended half way.

What it does not promise:

- On Windows the system names nobody at the other end of a socket, so the
  process is known by the state file, which only its user can write. When
  the file is damaged or names another process, nothing is stopped.
- On macOS and Linux a process is stopped in two steps, a look at its
  start time and then the signal, as every stop of a process by its ID is
  there. A process that ended and whose ID was given to a new process
  between the two steps is not told apart.
- A command reaches the web monitor through its command socket, as every
  `c2 web` command does. While a web monitor is kept from running and its
  socket takes no more connections, the command waits for a connection
  and stops nothing. The files are gone by then.
- The revocation leaves no record of its own yet
  ([#1429](https://github.com/jackgeek/climon2/issues/1429)).

## Whether it runs

`c2 web status [-j]` says whether the web monitor of the climon2 home runs,
where, and how many web views and paired browsers it has against the limits
of both ([#1413](https://github.com/jackgeek/climon2/issues/1413)). The parts:

| File | What it holds |
|---|---|
| `src/status.rs` | The facts of a running web monitor, the [`status`](../../docs/for-humans/protocol/web-control/status.md) message made of them, and the command that asks for it and writes it as text or as one line of JSON. |
| `src/state.rs` | The state file, which names the command socket, the process ID, when the system created that process, and the start. |
| `src/question.rs` | The question, and the 5 seconds it waits for the answer. |
| `src/views/counted.rs` | How many web views have a seat. |

What it promises:

- It exits 0 when the web monitor runs, 1 when none does and 125 when that
  is not known. It never says that none runs without knowing so.
- Only an answer at the command socket says that one runs, and only one with
  the process ID and the start of the state file. A state file that a killed
  web monitor left behind reads as not running, also when another process
  has that process ID by now.
- It takes no lock, so asking again and again keeps no `c2 web` from
  starting.
- All it shows comes from one answer, and the text and the JSON say the
  same. It reads no setting and changes no file.
- With a file of paired browsers that cannot be read it still exits 0: the
  web monitor runs. Their number is then not known.

What it does not do yet:

- Whether notifications are on and which push hosts were refused come with
  [#1420](https://github.com/jackgeek/climon2/issues/1420).
- Whether a transport is up comes with the transport plugins
  ([#895](https://github.com/jackgeek/climon2/issues/895)).

## The list of paired browsers

`c2 web list` lists the paired browsers and the passkeys of the climon2 home,
`c2 web edit --name <name> <browser>` renames a browser,
`c2 web edit --notifications off <browser>` turns its notifications off
([Notifications follow the pairing](#notifications-follow-the-pairing)), and
a web view is
told the same list in the
[`browsers`](../../docs/for-humans/protocol/web-view/browsers.md) message
and renames a browser with
[`browser_rename`](../../docs/for-humans/protocol/web-view/browser-rename.md)
([#1356](https://github.com/jackgeek/climon2/issues/1356)). The parts:

| File | What it holds |
|---|---|
| `src/listing.rs` | The rows of the list, made of the two files and of who is connected, for the `browsers` message and for the answer to [`list`](../../docs/for-humans/protocol/web-control/list.md). |
| `src/list.rs` | `c2 web list`: it reads the files itself, asks a running web monitor who is connected and how notifications stand, and writes the tables or one line of JSON. |
| `src/edit.rs` | `c2 web edit`: it changes the name in the file itself, deletes the browser's subscription when it is told to, says what it did, and sends `reread` to a running web monitor. |
| `src/question.rs` | One question of a command to the running web monitor, and the 5 seconds it waits for the answer. `c2 web revoke` asks through it too. |
| `src/views/browsers.rs` | A web view's request to rename a browser, which web views count for which browser, and the names the web views take from the file. |
| `src/control.rs` | `list` on the command socket, from a command of the web monitor's own build. |

What it promises:

- Who is paired is read from the files each time, by the command and by
  the web monitor: neither keeps a copy that could go stale.
- `c2 web list` needs no web monitor. With none running, nobody is
  connected. When one may run and does not say who is connected, the
  command lists what the files hold, shows `not known`, and exits 125: it
  never says that nobody is connected without knowing so.
- A pairing that was not used for its days is not listed, whether or not a
  web monitor has removed it from the file yet. One that has a web view is
  in use and is listed whatever the file says. `c2 web list` reads the days
  from `config.toml`, and fails before it lists anything when that file
  cannot be used.
- The table names a browser's row `BROWSER` and a passkey's `PASSKEY`, each
  with the ID that `c2 web revoke` takes.
- The column `NOTIFICATIONS`, and four fields of each browser in `-j`, in the
  `list` answer and in the `browsers` message, say how the browser's
  notifications stand: `on`, `off`, or `not working` where they are on and
  its push host is not sent to. A running web monitor says it; with none
  running the command reads `web/subscriptions.json` and the settings
  itself. When neither says it, the command shows `not known`, lists
  everything else and exits 125: it never says `off` without knowing so.
- A name and an address are text that a browser supplied. The table shows
  them cleaned, cut and in quotes; `-j` and the `browsers` message hold them
  as plain data.
- A rename changes the name alone, at every address the browser was paired
  at. Its key, its dates and its last use stay, and nobody is disconnected.
  The new name is cleaned and cut as any name is, and one with nothing left
  is refused.
- A running web monitor has taken a new name when `c2 web edit` returns
  with 0, and when a web view has the `result` of its `browser_rename`.
  The `browsers` message follows within a turn of the loop.
- A web view counts for its browser from the moment it signed in. The
  first web view of a browser prints one line on the terminal; every web
  view that connects is one record in the log. No toast is made for it.
- The list says who is connected now. Nothing keeps a history of
  connections, and nothing ends a connection but revoking the browser.

What it does not do yet:

- When a passkey was last used is not kept, so a passkey has no last use.
  The browser that one paired has its own, and its record names the passkey.
- The page draws the browsers of the `browsers` message
  ([Paired browsers in Settings](#paired-browsers-in-settings)) and its
  passkeys ([Passkeys in Settings](#passkeys-in-settings)).
- While a web view is connected, or a command asks, the web monitor reads
  both files once in each turn of its loop.
- A file that was changed by hand to hold a list longer than one message
  of 65,536 bytes ends the connections of the web views it is told to.
  climon2 itself writes at most 32 browsers and 32 passkeys, whose list
  always fits.

## A pairing that ends without use

A pairing ends when its browser was not used for the days of the setting
`web.pairing_days`, 30 unless it is set
([#1358](https://github.com/jackgeek/climon2/issues/1358)). A browser is in
use while a web view of it is connected. The parts:

| File | What it holds |
|---|---|
| `src/browsers.rs` | Each pairing's last use in `web/browsers.json`, the rule that says whether a pairing has ended, and the removal of those that have. |
| `src/uses.rs` | Which paired browsers have a web view, when the last use of each is saved, and the ending of the pairings that were not used. |
| `src/site.rs` | Signing in, which leaves out every pairing that has ended. |
| `src/records.rs` | The record and the terminal line of an expiry. |

What it promises:

- Last use is the last moment a web view of the paired browser was
  connected. It is saved when the browser's first web view connects, once
  an hour while it has one, and when its last one leaves. A pairing that
  was never used counts from when it was made.
- What is saved when the last web view leaves is the time of the last turn
  that still found one connected. A web monitor that stood still, as on a
  machine that slept, does not count that while as use.
- Only a time that has passed is saved. After a web monitor ended without
  warning, a last use is too early by an hour at most and never too late.
- A pairing ends at the bound, counted in whole seconds on the date: it is
  taken from the file, and that is one record and one terminal line. The
  pairings are judged once in each second.
- A browser that has a web view connected never ends, whatever the file
  says of its last use, and no pairing has a longest life. So a pairing
  that ends has no web view to close; what its browser signs afterwards is
  closed with 4003, as a revoked browser's is.
- A sign-in judges the bound itself. A pairing that has ended and could not
  be taken from the file signs in no more all the same; the failure is one
  record when it begins.
- An entry of the file that names no last use counts from its pairing.
- A pairing that ends has its subscription deleted from
  `web/subscriptions.json` in the same turn, as a revoked one's is. Three
  days before it ends, its browser is warned once, where it has
  notifications on
  ([Notifications follow the pairing](#notifications-follow-the-pairing)).

An expiry is announced in the web views
([Announcements](#announcements)). What it does not do yet: a passkey has
no such bound.

## Signing in

A paired browser proves its key on every connection, as the
[sign-in page](../../docs/for-humans/protocol/web-view/sign-in.md) of the web
view protocol says. The parts:

| File | What it holds |
|---|---|
| `src/request/opening.rs` | Whether a request for `/socket` is a WebSocket upgrade. |
| `src/socket.rs` | One WebSocket, through `tungstenite`: messages of 65,536 bytes at most in each direction, never waiting on a read or a write. A longer one from a browser is known at its start and never held. |
| `src/signin.rs` | A challenge and the judging of its answer, with no I/O: the bytes that are signed, and the one pass that every answer gets. |
| `src/visitors/signing.rs` | A visitor that opened the socket: its challenge, its 10 seconds, and the close for every answer that signs nobody in. |
| `src/views.rs` | The connections that signed in: see [Web views](#web-views). |

The order of events for one connection:

1. A `GET /socket?build=<build>` passes the checks of every request, and is a
   WebSocket upgrade or gets the 400. The answer is the 101.
2. A page of another build is closed with code 4000 and gets nothing else.
3. The web monitor sends `challenge` with 32 bytes from the operating
   system, drawn for this connection.
4. The first message decides. A `sign_in` whose key is a paired browser's at
   this address, with that key's signature over this challenge, makes the
   connection a web view's. Anything else closes the socket with code 4003.
5. A connection that has not signed in 10 seconds after it was accepted is
   ended, with no close code.

What it promises:

- Every answer that signs nobody in gets the same four bytes, the close
  with code 4003, and the same work is done before they are sent: one pass
  over every paired browser and one signature check, with a stand-in key
  and signature where the answer's cannot be read. The time is not
  measured, so this says what is done and not how long it takes.
- A challenge is good for its connection alone, and a signature for its
  address alone.
- The list of paired browsers is read from the file for each answer. A file
  that cannot be read signs nobody in.
- No nonce, key or signature is written to the log.
- A connection that signed in no longer counts among the 64 visitors, and
  no visitor takes its place.

## Web views

A connection that signed in is a
[web view](../../GLOSSARY.md#web-monitor)'s. It says `hello` and is then told
what the monitor shows, as the
[web view protocol](../../docs/for-humans/protocol/web-view/README.md) says.
The parts:

| File | What it holds |
|---|---|
| `src/library.rs` | The one thread that owns the monitor library ([ADR 0011](../../docs/adr/0011-monitor-library-and-client-embedding.md)), and the one module that names it, with the two files below it. It steps a monitor of its own and turns what it lists into messages. |
| `src/library/leaving.rs` | What is still handed to the sessions once the web monitor stops. See [Stopping](#stopping). |
| `src/library/viewers.rs` | The session each web view shows: when a `show` is made, and which input reaches a session. See [Showing a session](#showing-a-session). |
| `src/library/stepped.rs` | What that asks of the monitor library: each web view is one of the library's holders. |
| `src/board.rs` | The newest state, which that thread puts there and the serving loop reads. |
| `src/showing.rs` | What a web view asks about its session and what it is to draw, which the two threads leave each other there. Neither waits for the other. |
| `src/filter.rs` | The browser filter: what never reaches a browser of a session's bytes. |
| `src/pasted.rs` | What a session is typed for a pasted text. |
| `src/parts.rs` | A text that comes in parts: which part may come next, how much is held, and what is acknowledged. |
| `src/typed.rs` | The layout of a binary message from a web view: keys or a mouse report, for one `show`. |
| `src/library/toasts.rs` | The toast of each web view: what the library's one queue has it show, its number, its words and what is left of its time. See [Toasts](#toasts). |
| `src/showing/toasts.rs`, `src/views/toasts.rs` | What a web view says of its toast, from its connection to the library's thread. |
| `src/library/looking.rs` | Who is looking: what the web views say of themselves, of their toasts and of what they view, for the notifications. |
| `src/telling.rs` | What one web view has been told, and so which message it gets next. |
| `src/setup.rs` | The `setup` message, from the configuration, and whether notifications are offered. |
| `src/hello.rs` | The messages a web view may send so far, and the check of every field. |
| `src/asked.rs` | The rule of every request: a number that rises, exactly one `result`, the closed list of its errors, and the fields a `result` may hold besides, which its request names. |
| `src/heartbeat.rs` | When a `ping` is due and when a connection is silent for too long. |
| `src/preferences.rs` | The web view preferences: read at the start, sent to every web view, and saved one at a time. See [Preferences](#preferences). |
| `src/views.rs` | The connections themselves: their 10 seconds for `hello`, reading, writing and closing. |
| `src/serve/stopping.rs` | The end of the loop, once a signal stops the web monitor: how long it stays for its web views. See [Stopping](#stopping). |
| `src/views/seats.rs` | How many web views there may be, and which one gives way. See [At most 16 web views](#at-most-16-web-views). |
| `src/views/memory.rs` | What becomes of a web view that the monitor's memory has no room for. See [Memory for web views](#memory-for-web-views). |
| `src/showing/room.rs` | Whether a web view has room in the monitor's memory, between the loop and the library's thread. |
| `src/library/reserving.rs` | What the web views reserve in the monitor library's account. |
| `src/views/stopping.rs` | The close with 4002, and the turns of a web view that is waited for. |
| `src/showing/stopping.rs` | How the library's thread learns that the web monitor stops. From then on it finds no web view gone or away. |
| `src/views/window.rs` | The acknowledged window's arithmetic: how much a web view was sent and has not said that it drew. |
| `src/views/showing.rs` | `session_select`, `report`, `ack` and binary messages: each is held to what the web view was sent, and passed to the library's thread. |
| `src/showing/waiting.rs` | What a web view asked, in order, until the library's thread takes it. Keys that wait together become one. |
| `src/views/pasting.rs` | The request to paste, and the parts of its text that follow it. |
| `src/views/pairing.rs` | The requests that pair another browser: what each asks of the pairing, and its answer. |
| `src/views/notifications.rs` | The requests about a browser's own notifications, and their answers. See [Notifications](#notifications). |
| `src/views/passkeys.rs` | The requests about passkeys, which are a family of their own among a web view's requests, and the challenge a connection was given. See [Passkeys](#passkeys). |

What it promises:

- Starting the web monitor takes control of no session. A web view takes
  control when its user selects a session or opens the page, and a page that
  connects again by itself has back only what nobody else had since
  ([A page has its session back](#a-page-has-its-session-back)).
- A web view gets each state message once after its `hello`, and then only
  what changes. Its rows are the monitor's.
- No state is queued for a slow browser. A message is made when the one
  before it is written, from the newest state, so at most one of 65,536 bytes
  waits for it, with a pointer to each row it was told of and the answer to
  its last request. Of the session it shows, at most one restoration and
  1 MiB behind it wait. The library's thread never waits for a browser, and no browser
  waits for another, except while a changed preference is saved.
- A web view that says nothing for 15 seconds is let go, and is pinged every 5
  seconds. Both are on the web monitor's clock.
- No text of a session is written to the log.
- A stop leaves every session, as the TUI monitor's does: see
  [Stopping](#stopping).

### Stopping

A signal stops the web monitor
([#1414](https://github.com/jackgeek/climon2/issues/1414)). A further signal
changes nothing: the first gives the exit status. Its two threads then work
beside each other, so no browser holds up a session and no session holds up
a browser.

- The loop closes every web view with 4002
  ([close codes](../../docs/for-humans/protocol/web-view/README.md#close-codes))
  and saves when each connected browser was last used. It then waits for the
  browsers to answer the close, for 2 seconds on the web monitor's clock
  altogether. A browser that reads slowly may then not have the close, and
  finds its connection lost. The time is no setting. A visitor that has not
  signed in gets no close: its connection ends.
- The library's thread hands over what the web views had given it: keys, a
  paste that came whole, and a save. It waits for the rest of a paste, for
  keys that wait for a change of size and for a save's answer, for as long as
  one operation may take (`monitor.limits.deadlines.operation_ms`) at most.
  It takes no session any more: a choice it had not come to is not made, and
  what the web view sent after that choice is dropped.
- What a session daemon took and its command has not read yet when the web
  monitor leaves is dropped by that daemon
  ([Input](../../docs/for-humans/protocol/daemon-client/request-input.md#implemented-behavior)),
  as when a TUI monitor exits. So the end of a long paste can be missing when
  the web monitor is stopped while the command still reads it.
- The sessions are then left by the monitor library's own shutdown, within
  `monitor.limits.deadlines.shutdown_ms`, and by its rules: control passes to
  another attachment that shows the session, and else the session runs on
  with no controller. Closing the web views yields no session and gives none
  to another web view, also when one is in its 15 seconds of grace.
- Once the browsers are done with, the port is free and the command socket
  and the state file are gone, so a command says that no web monitor runs. The
  home's lock is held until the sessions are left: until then a second web
  monitor is refused.
- If a session cannot be shown to have been left in time, the exit status is
  125 and the session is named. If a client library cannot be shown to have
  stopped, the whole process ends at once with status 125.

### Restarting for an upgrade

When a new version of climon2 is installed, the web monitor restarts into it
in place, on macOS and Linux
([#1415](https://github.com/jackgeek/climon2/issues/1415)) and on Windows
([#1438](https://github.com/jackgeek/climon2/issues/1438)). It looks at the
installation's `current` every 500 milliseconds of its clock, at the end of
a turn, and restarts at once when that names another version. Nothing holds
the restart back but [settings that a start would
refuse](#which-settings-the-restarted-web-monitor-has).

What it promises:

- The new version's web monitor runs in the same terminal, with the flags that
  `c2 web` was given. On macOS and Linux the process stays the same. Windows
  cannot replace a running process, so there the old web monitor starts the
  new one and [waits for it](#the-restart-on-windows). The terminal
  says `restarting into climon2 <version> for an upgrade`, and then what any
  start says.
- The port never closes. The new web monitor is handed the listeners, still
  bound, and serves on their port whatever `web.port` says by then. A
  connection made meanwhile waits and is answered by the new one.
- The home stays locked, so a second `c2 web` is refused at every moment.
- Every web view is closed with 4001
  ([close codes](../../docs/for-humans/protocol/web-view/README.md#close-codes)),
  or with 4004 when its public address is not served after the restart,
  and has the 2 seconds of a [stop](#stopping) to answer.
- What the web views had given is handed over as at a stop.
- Every session that the web monitor controls is then yielded at once, also
  one that is kept for a web view in its 15 seconds of grace. Control passes
  to nobody by that. The sessions are then left as at a stop, so an ordinary
  session runs on.
- The new web monitor is passed the control period that the old one
  remembers for each session, and nothing else of a session. A session is
  retaken without a request when a web view comes back to it or is opened on
  it, if nobody controlled it since. Otherwise the web view shows the take
  control screen.
- The control periods pass in the system's memory
  (`climon2_platform::memo`). They are never in a file, an argument or the
  value of an environment variable.
- The pairings, the passkeys and the preferences are read again from their
  files, so they are as they were.
- A termination signal that comes while the sessions are given up stops the
  web monitor instead, with that signal's status.
- A new version that cannot start says why, and the process ends with its
  status. Nothing falls back to the old version.

What does not pass, and starts as in any web monitor that was just started:

- Who is signed in. Each page signs in again.
- A pairing code that is out and a pairing that waits for approval. The
  `c2 web pair` that waits loses its web monitor, as when one stops.
- Toasts that were shown.
- What `c2 web status` counts, and since when the web monitor runs.
- Which page had which session. The first web view that comes back to a
  session, of any paired browser, has it again.

Limits:

- For a moment the state file and the command socket are gone, and a
  `c2 web` command says that no web monitor runs.
- The control periods of at least 100 sessions pass. Any further session is
  not retaken by itself.
- A web monitor that is stopped or killed passes nothing. After a start by
  hand, a page that comes back shows the take control screen.
- Of several pages that showed or waited for one session, the first that is
  back has it.

#### The restart on Windows

The old web monitor's process waits for the new one, as does each program that
started it: the launcher and the CLI. All of them are in the same console.

- **Who serves is known.** The state file names the process that serves and
  when it was created, and so does the note on the home's lock. `c2 web
  status`, and `c2 web revoke --all` when the web monitor does not answer, act
  on that process and never on one that waits. While neither names a web
  monitor for certain, no process is stopped.
- **All of them end together.** When the web monitor that serves ends, each
  process that waits ends with its status: 130 after Ctrl+C and Ctrl+Break,
  129 after the console closed, and the status of one that was killed.
- **Only the listeners and the lock are handed on**, and only the new web
  monitor gets them
  ([ADR 0025](../../docs/adr/0025-web-monitor-windows-security.md), decision
  6). Of the old one's other files, sockets and pipes it holds the standard
  handles and the console alone. A process that waits holds neither a listener
  nor the lock.
- **A process that waits does nothing.** It sends no notification, and has let
  go of the subscriptions and the notification key.

Limits of the restart there:

- Each upgrade leaves the processes of one more version waiting until the web
  monitor ends. The user cannot remove the files of those versions before.
- When the old process is ended from outside before the new one has taken over,
  the new one does not start, and the web monitor has stopped.
- A client library that cannot be shown to have stopped stays in the old
  process while that one waits. On macOS and Linux it is gone with the old
  program.

#### Which settings the restarted web monitor has

Built in [#1416](https://github.com/jackgeek/climon2/issues/1416).

- The new web monitor reads `config.toml` again, with the flags that `c2 web`
  was given over it. `web.port` is the exception: the open port is kept, and
  a changed one waits for a start by hand.
- Before it restarts, the old web monitor checks what `config.toml` says as
  its own start does (`start::Given::ready`): every table, the limits, the
  transport that is named and the runtime directory. While a start would be
  refused it does not restart. It goes on as it is, with the settings it has,
  and nothing changes for its web views.
- The terminal and the log say why once: `not restarting into climon2
  <version> yet: ` and then the words with which a start is refused, which
  name the file or the setting. They say it again only when something else is
  wrong or another version is installed.
- It reads the file again every 500 milliseconds of its clock, as it looks at
  `current`, and only while another version waits. Once the file is valid it
  restarts at the next look. If the version that runs becomes the current one
  again, nothing waits any more.
- A public address that the new settings no longer give is not served after
  the restart. The web views there are closed with 4004, a request there gets
  the 421, and `state.json`, `c2 web status` and `c2 web pair` no longer name
  it. A browser that was paired there stays paired.
- `keybindings.toml` has no part in it. What is wrong in it never refuses a
  start of a monitor, so it holds no restart back. The restarted web monitor
  reads it anew.

Limits:

- The old web monitor judges by the rules of its own version.
  [ADR 0022](../../docs/adr/0022-config-toml-compatibility.md) keeps the
  rules of two versions alike but for a few cases. If the new version refuses
  a file that the old one accepts, for a rule between limits that it adds,
  the restart is made, the new version says why it does not start, and the
  web monitor has ended. If the old version refuses a file that the new one
  would accept, for a value that only the new one allows, the web monitor
  goes on and says so until the user starts it again by hand.
- A file that is made invalid in the moment between the check and the new web
  monitor's start, 2 seconds and the leaving of the sessions at most, stops
  the new one.
- What a transport reports after the restart is not known before it. The web
  views at the addresses it reported are closed with 4001 while the settings
  still name that transport, and with 4004 when they do not.
- Only the terminal and the log say that a restart waits. `c2 web status` and
  the web views do not.

In `src/`: `upgrade.rs` (when it restarts, and why not yet),
`restart.rs` (the command, what is passed and taken),
`remembered.rs` (the control periods as a memo holds them),
`library/restarting.rs` (giving the sessions up, and recalling),
`start.rs` and `listen.rs` (taking what is handed over),
`serve/stopping.rs` and `views/stopping.rs` (the close).

### Showing a session

A web view draws the session its user selected, from a `show` on: a
[restoration](../../GLOSSARY.md#restoration-and-presentation) and then what
the session writes. The web monitor is the session's controller meanwhile,
through the monitor library, in which each web view is one **holder**: one
view that shows a session
([ADR 0019](../../docs/adr/0019-control-follows-showing.md)).

What it promises:

- A `show` is made only of a session that the web monitor controls, at
  exactly the size the web view reported, and each has a higher number than
  the one before. A web view that reported no size gets none.
- Before a byte of a session reaches a browser, the browser filter removes
  every one-byte control, every operating-system command and every other
  string sequence with its content, and every byte that is not well-formed
  UTF-8 ([ADR 0012](../../docs/adr/0012-browser-as-disposable-renderer.md)). An Escape
  passes only together with the byte that finishes its escape, whatever
  controls come between the two, and never alone. The filter reads a
  restoration and the bytes after it as one stream.
- A session counts as seen by a web view only after that web view
  acknowledged its restoration whole. Until then nothing it sends reaches a
  session.
- Input names the `show` it was made on. After a switch, and after control
  was lost and gained again, input for an older `show` reaches no session.
- Over a change of size within one control period, keys typed on a picture
  that was acknowledged whole are handed to the monitor library, which
  keeps them until the session takes them
  ([#1937](https://github.com/jackgeek/climon2/issues/1937)). A mouse report
  is never kept, and is dropped from the moment the web view reports another
  size.
- A paste is typed into the session as one piece. The monitor library, and
  never the page, brackets it when the program asked for that. Each line end
  becomes a carriage return, a tab stays, and every other control character
  is left out, so no text ends its own paste or presses a key. It is never
  kept: one that the session cannot be given now is refused with
  `unavailable`, and none of it is typed.
- A paste is 1 MiB of text at most and comes in parts. Nothing of it is used
  before the last one. A web view can have the web monitor hold no more than
  that, and a lost connection leaves nothing of it. The monitor library then
  gives it to the session piece by piece, the next once the one before is
  answered.
- Keys that wait together, made on one `show`, go to the session as one
  request. Nothing is held back for that, and nothing changes places.
- The client library has at most 16 requests that the session has not
  answered (`queues.operations`), and refuses input past them. The web monitor
  does not send it again. It tells the web view with `input_discarded`, as it
  does when input comes in the middle of a paste.
- A message that says more than the web view can know closes its socket: an
  acknowledgement of bytes it was not sent, and input for a `show` it was
  not sent.
- A slow browser costs itself frames and nothing else
  ([#1382](https://github.com/jackgeek/climon2/issues/1382)). A web view is
  sent 512 KiB at most that it has not acknowledged, and 1 MiB at most of
  what its session writes waits behind that. Over it everything that waits is
  dropped, and it is shown the session anew once it acknowledges again.
  Meanwhile its session does not count as viewed and takes no mouse report
  and no paste from it. Keys typed on a picture that was acknowledged whole
  do reach the session, so that `Ctrl+C` stops a program that writes faster
  than the browser draws. Its session and the other web
  views go on meanwhile, and it is not closed for being slow.

- Web views share a session
  ([#1368](https://github.com/jackgeek/climon2/issues/1368)): one of them at
  a time shows it and types into it. A web view whose user chooses a session
  that another web view shows has it at once, at its own size and with no
  new control period. The web view that lost it is told the take control
  screen, and from then on it is sent nothing of the session: what still
  waited to be sent to it is withdrawn, it is handed no byte the session
  writes afterwards, and what it types reaches no session. Bytes that were
  already on their way to its browser when the session was taken still
  arrive there; the page draws none of them.
- Take control on that screen takes the session back, from another web view
  or from another client, and acts once however often it is pressed. Of
  several web views and clients that take one session the last has it, and
  no web view takes a session back by itself while another holds it.
- Attention is acknowledged only by its user's act
  ([#1371](https://github.com/jackgeek/climon2/issues/1371)): a choice, Take
  control, and a return from the sessions list or the sidebar. It waits until
  the session is viewed ([When a session is viewed](#when-a-session-is-viewed)),
  and ends if a panel covers the session first. A choice made in a panel is
  not ended by that panel. Nothing on the take control screen acknowledges.
- Control follows showing
  ([#1369](https://github.com/jackgeek/climon2/issues/1369), ADR 0019). A
  session that its web view leaves for another goes back at once to the web
  view that held it most recently and still has it selected. That web view
  is told so and sent a `show` at its own size, as after its own choice.
  With no such web view the web monitor yields the session: it runs on with
  no controller. A web view that only came to the session's take control
  screen, and never held the session, is not given it.
- A web view whose connection is lost keeps its session for 15 seconds on
  the web monitor's clock (`src/views/lingering.rs`, `src/library/grace.rs`).
  Meanwhile the web monitor still controls the session and sends it no
  input, no focus and no size. A paste that the web view had under way is
  ended, and keys that waited for a change of size are forgotten: nothing
  that waited is sent later. After the 15 seconds the session goes back or
  is yielded, as when its web view leaves it. The time is no setting.
- The 15 seconds are for a connection that was lost. A web view that the web
  monitor closed has none: one that broke the protocol, one whose
  pairing was revoked or is gone, and one that gave way to another
  ([At most 16 web views](#at-most-16-web-views)). A pairing that is revoked ends the wait of
  its web views at once. A web view that holds no session has none either.
  At most 16 web views are waited for; past that the oldest wait ends early.
- A session that comes back to a web view is taken from nobody. While
  another client controls it, the web view stays on the take control screen
  until its user takes control or comes back to the page. A choice by hand always takes the session.
- For a session whose daemon does not offer `yield-v1`, the web monitor
  keeps control when its web view leaves it, as every monitor does.
- A page that its user opens or reloads goes to the session that its paired
  browser showed last
  ([#1370](https://github.com/jackgeek/climon2/issues/1370)). That is the
  last session a web view of that browser selected or took control of by its
  user's act (`src/views/remembering.rs`). It is kept in the browser's entry
  of `web/browsers.json` (`src/browsers/shown.rs`) and nowhere in the
  browser, and it goes with the pairing. It is saved before the web view is
  told that it has the session. If it cannot be saved, the choice stands and
  the log has a record, which does not name the session.
- The web monitor gives such a page its session from another web view and from
  no other client (`src/library/opening.rs`, `Choice::Reopen` of the monitor
  library). From any other client the page takes it, as the next item says.
  With no session remembered, or one that has ended or is not listed, it has
  none and is told no error. The page then shows the sessions list: the
  sidebar, or the list over the session where no sidebar shows, which
  closes when a session arrives. The session then has the keyboard, but not
  on a touch device. A page that connected by itself, or from a
  notification, does not go to that session.
- **A user who comes to the page has its session with no question**
  ([#2578](https://github.com/jackgeek/climon2/issues/2578)). There is only
  ever one user. When they open the page, come back to it, or it reloads
  itself while it can be seen, and somebody else has the session, the page
  asks for control as Take control does, once (`Arrival` in
  `page/src/take.ts`). It does not when the session is taken from a page that
  is there, nor when a page that was seen all along connects again.
- A page that connects again by itself has the session back that it had, and
  takes it from nobody
  ([A page has its session back](#a-page-has-its-session-back)).
- With no web view at all the web monitor holds no control, keeps hearing
  its sessions and never ends for being idle.
- A `show` takes `web.limits.show_bytes` at most: the screen first, then
  history from its newest row back, cut at a whole row. The `selection` says
  whether older history was left out. A session whose screen alone is larger
  is not sent at all, and the `selection` says why
  ([#1381](https://github.com/jackgeek/climon2/issues/1381)). The web monitor
  goes on controlling it and shows it as soon as it fits again: it asks the
  monitor library again when the screen was replaced or control was taken
  back, or when the session wrote something, but then not at every turn,
  because the whole screen is read each time.
- What was kept of a session that ended, or that is not connected, is read in
  any number of web views at once
  ([#1372](https://github.com/jackgeek/climon2/issues/1372),
  `src/library/history.rs`). Each is sent a `show` at the size the history
  has, within the same limits, and the `selection` carries the banner. A web
  view that had the session drawn keeps that picture and its user's place.
  None of them controls the session, gives it a size or sends it anything.
  Once it is connected again the history goes from every web view, and only
  the one that held the session as it was lost has it back by itself.

What it does not do yet:

- A page that a notification opened shows no session until its user selects
  one. That comes with
  [#1424](https://github.com/jackgeek/climon2/issues/1424).
- A session that goes on writing more than 1 MiB in the time that a browser
  takes to draw a restoration whole leaves that browser behind each time: it
  sees parts of pictures, and only its keys reach the session until the
  session writes less.
- A session that was too large and wrote something is asked for again after 64
  turns of the monitor's thread, which is a second or two. So it can fit for
  that long before it is shown.
- Nothing is defended against a paired browser's own page: a browser that is
  paired may type into every session it selects.

### Passkeys

A **passkey** is a sign-in key that a device or a password manager keeps
and uses only after it checked its user. A paired browser adds one in a web
view, so that it can pair again later without a code if it loses its own
key ([ADR 0018](../../docs/adr/0018-web-credential-is-a-non-exportable-signing-key.md)).
**So far a passkey can be added and removed, and a browser pairs again
with one ([#1362](https://github.com/jackgeek/climon2/issues/1362), see
[Pairing with a passkey](#pairing-with-a-passkey)), and the page does both
([#1363](https://github.com/jackgeek/climon2/issues/1363), see
[Passkeys in Settings](#passkeys-in-settings)).** An added passkey and a
removed one are announced in every web view
([Announcements](#announcements)).

| File | What it holds |
|---|---|
| `src/passkeys.rs` | The owner-only file `web/passkeys.json`, through the platform's key storage: each passkey's credential ID, public key, name, address and date, and the 16 bytes a device knows this home's user by. The limit of 32, the removal by passkey ID, and the lock, `web/passkeys.lock`, that every change of the file holds. |
| `src/passkeys/attested.rs` | The checks of what a browser returns for a new passkey. |
| `src/passkeys/challenge.rs` | The challenge of a pairing with a passkey, which is recognised when it returns and never stored: good for two minutes, for one key, at one address, in one run. |
| `src/passkeys/asserted.rs` | The checks of what a browser returns for a passkey that was used. |
| `src/site/passkey.rs` | `POST /passkey/challenge` and `POST /passkey`: a browser pairs again with a listed passkey, through the path a pairing by code takes. |
| `src/site/limit.rs` | Where a pairing is started and where an approved browser is saved, each of which judges the limit of 32 paired browsers. |
| `src/views/passkeys.rs` | `passkey_begin`, `passkey_add` and [`passkey_revoke`](../../docs/for-humans/protocol/web-view/passkey-revoke.md), and the one challenge of a connection. |
| `src/revoke.rs` | `c2 web revoke` with a passkey ID: it removes the passkey from the file itself, says which, and sends `reread` as it does for a browser. |

What it promises:

- A passkey is kept only when its device says that it verified its user and
  that its user was present, for a challenge that this connection was given
  no more than 2 minutes ago on the web monitor's clock, on a page of the
  address the connection's browser was paired at, for that address's host
  name. That address is `localhost` with the web monitor's port or a listed
  public address, written exactly as a browser names its page there, and a
  passkey made for any other, another listed address among them, is
  refused. A challenge is good for one `passkey_add`, whatever that comes
  to.
- Only an ES256 key that is a point of P-256 is kept. Another algorithm, an
  attestation, an extension, a second credential and any byte after what the
  protocol names are refused, each with the same `invalid` and no reason.
- The file holds nothing that lets anyone use a passkey. A challenge is
  held in memory for its connection alone and is in no file and no record.
- At most 32 passkeys are kept. A 33rd is refused when it is begun, and
  when it is added if another connection added the 32nd meanwhile. Nothing
  is removed to make room.
- A file that is not whole and valid is damage: nothing is begun or added,
  and it is neither repaired nor read as empty.
- An added passkey is one record, with its name and ID and the browser that
  added it. So is one that a web view removed.
- A passkey is removed by its passkey ID, by any paired browser in a web
  view and by `c2 web revoke` on the serving machine, which needs no web
  monitor. Nothing is asked first. Passkeys that share an ID all go.
- A removed passkey is known to nobody at once. The web monitor keeps no
  copy of the file and reads it whenever it is asked about a passkey, so the
  moment the file is replaced is the moment the passkey is gone, whichever
  process replaced it and whether or not the web monitor was told. Today
  that shows in three places: the next `passkey_begin` does not list it, it
  cannot be removed again, and it pairs no browser, whenever its challenge
  was given
  (`wsign_11_a_passkey_removed_while_a_challenge_is_out_pairs_nothing`,
  `src/site/passkey.rs`).
- Removing a passkey closes no web view and ends no pairing. A web view is
  signed in with its browser's own key, and that pairing ends when the
  browser is revoked.
- No change of the file is lost to another: the web monitor and the command
  each hold `web/passkeys.lock` while they read and write, and so does the
  first `passkey_begin` of a home, which draws the bytes a device knows the
  user by. It is waited for as `web/browsers.lock` is
  (`src/lock.rs`, [Revoking a browser](#revoking-a-browser)): a passkey is
  not begun, added or removed without it. It is a lock of its own, not that of the paired browsers. Nothing
  changes both files in one step, so one lock for both would only make a
  pairing wait for a passkey, and with one lock each no process ever holds
  two.
- Text that is a paired browser's ID always revokes that browser. When it
  is a passkey ID as well, the command revokes the browser and removes the
  passkey, and says a line for each. Each of the two stands for itself: if
  one cannot be removed the other goes all the same, the browser first, and
  the command exits 125 with what failed.
- Text that is a browser's name, one browser's or several's, and a passkey
  ID as well revokes neither: the command fails and lists both. The browser
  can then be revoked by its browser ID, after which the text means the
  passkey alone.
- A file that cannot be read does not stand in the way of the other. With a
  damaged `passkeys.json` the command still revokes a browser, and with a
  damaged `browsers.json` it still removes a passkey. When the text then
  names nothing, the command fails with the damage.
- A web monitor that does not answer within 5 seconds is left running, as
  for a browser. The passkey is out of the file by then, and the command
  exits 125 and says that the web monitor may not have acted on the removal.

What it does not promise: it asks for no attestation, so it does not know
which make of device holds a passkey, and it relies on the device's own
statement that it verified its user. A passkey that a password manager
syncs is accepted. A browser ID and a passkey ID are both 8 digits. When a
browser's ID is a passkey's ID too, `c2 web revoke` removes both and cannot
remove one alone: the passkey can be added again, and a web view's requests
name one kind each
([`browser_revoke`](../../docs/for-humans/protocol/web-view/browser-revoke.md),
`passkey_revoke`). A browser whose name is a passkey's ID keeps the command
from removing that passkey until the browser is revoked.

The JSON is read by `serde_json`, the attestation object by `ciborium`, the
public key by `coset` and the point by `p256`. Only the authenticator data,
whose layout is fixed, is read by the web monitor's own code.

#### Pairing with a passkey

A browser that holds no pairing pairs again with a listed passkey
([#1362](https://github.com/jackgeek/climon2/issues/1362)): no code, no
check number and nobody's approval. It asks for a challenge
([`POST /passkey/challenge`](../../docs/for-humans/protocol/web-view/post-passkey-challenge.md)),
a device uses the passkey for it, and it returns what the device wrote
([`POST /passkey`](../../docs/for-humans/protocol/web-view/post-passkey.md)).
The pairing page offers it as Pair again with a passkey
([Passkeys in Settings](#passkeys-in-settings)).

- **The challenge is recognised, never stored** (`src/passkeys/challenge.rs`).
  It is its expiry and an HMAC of that expiry, the browser's key and the
  address, under 32 random bytes that a web monitor draws when it is first
  asked and keeps in memory alone. Nothing is kept between the two
  requests, so asking costs the web monitor nothing, however often.
- **Its four bounds.** A challenge is good for two minutes on the web
  monitor's clock, to the millisecond; for the key that asked; at the
  address it was asked at; and until the web monitor ends.
- **The passkey** must be listed when the challenge returns, and have been
  added at that address. Its device must say that it verified its user,
  for this address's host name, and its signature must check
  (`src/passkeys/asserted.rs`). The file is read at each request, so a
  passkey that was removed while a challenge was out pairs nothing.
- **Every refusal is the same answer**, whatever was wrong: one status, one
  body, the same headers. A refusal is counted with the failed sign-ins and
  has no record of its own.
- **The pairing is a new paired browser, made as a code makes one**
  (`src/site/passkey.rs`): saved in `web/browsers.json` under the same lock
  with its last use, recorded, and printed on the terminal, each naming the
  passkey and its ID in place of who approved.
- **`full`** is said only for a passkey that checked, so the answer tells
  nobody else how many browsers are paired.
- **A challenge that returns twice changes nothing.** Nothing is stored, so
  no challenge is spent. A browser that is paired at the address already is
  told `paired` and left as it is, and nothing is recorded again.

What it does not promise: the answers are the same, and the time they take
is not held the same. A passkey's use counter is not read, so a copy of a
passkey is not told from the passkey. A passkey admits whoever holds it for
as long as it is listed: revoking a browser that a passkey paired does not
remove the passkey, which must be removed as well.

The signature is read and checked by `p256`, and the HMAC is `hmac`'s.

### Annotations

A web view saves one field of a session's
[annotations](../../GLOSSARY.md#annotations), its name, its colour or its
note, with `annotations_set`
([its page](../../docs/for-humans/protocol/web-view/annotations-set.md)).
The steps for one save:

1. The message is read (`src/annotating.rs`). It names its session and
   exactly one field, whose value is text or null. Anything else closes the
   socket with code 4007.
2. The value is checked on the thread that serves browsers, with the session
   daemon's own check (`climon2_core::wire::SetAnnotations::change`): a name
   of 1 to 64 characters without control characters, a note of 1 to 4,096
   bytes whose only control characters are line feed and tab, or one of the
   sixteen colour names. A value that fails is answered `invalid` at once, in
   the session daemon's words, which name the field and never the value.
   Neither the monitor library nor any session hears of it
   (`src/views/annotating.rs`).
3. A value that passes is asked of the thread that owns the monitor library,
   for any session that is listed: the web view need not have selected it,
   and need not control it. A session that is not listed is `gone`.
4. The library answers each save once: at once when the session's
   annotations cannot be changed now, when its daemon answered or did not
   answer in time, and when the connection was lost. The web monitor keeps
   which web view waits for which answer (`src/library/saving.rs`). A save
   whose session is listed no longer is answered `gone`. Why a value was not
   stored is `unavailable` with the library's reason, cut to what a row's
   title is cut to.
5. The web view gets its `result`. Every web view gets the session's row
   with the stored value, as for any change of a row: that is how one web
   view sees what another saved, and no other message says so.

The web monitor reads nothing more from a web view that has a `result` to
come, so one save of each web view waits at a time, and a save of a web view
that is gone waits no longer.

What a session's daemon or a relay supplies is checked before the web
monitor's own code sees it. The monitor library holds a session's
annotations only as values within the limits (`climon2_core::wire::Name`,
`Note` and `Color`), and a value it cannot hold is not set. The client
library goes further for a session of the serving machine, and the monitor
library for a relay's: a record with such a value ends that connection or
that stream, so the session's row says that it is not connected and none of
the three is set. A row and the
label of a notification are written from those values alone, so a `colour`
is one of the sixteen names or null.

### Preferences

The [web view preferences](../../docs/for-humans/behaviour/web-monitor/preferences.md)
are one set for every web view. The steps for one change:

1. A `preference_set` is checked. Its name must be a field of the registry
   (`climon2_core::web_preferences`), its value one that the field may have,
   and its `id` higher than the last. Anything else closes the socket with
   code 4007, and nothing changes. So a web view can write nothing but these
   fields.
2. The choice holds from then on, whether or not it is saved.
3. If it changes anything, or was not saved before, the file is replaced
   through `climon2_monitor::saved`, as the TUI's preferences file is.
   When it cannot be saved, the web view that asked is shown a
   [toast](#toasts) that says why.
4. The web view gets the `result`, then every web view the new `preferences`,
   made from the newest state as the other state messages are.

The save runs on the thread that serves browsers, as the save of a paired
browser does. It costs one read, one small file written and synced, a
rename, and a listing of the climon2 home for what an interrupted save left.
The web monitor reads nothing more from a web view that has a `result` to
come, so each web view causes one save a turn at most.

A session's own bytes have a window and a queue of their own
([Showing a session](#showing-a-session)). One limit is left: a browser that
takes 15 seconds or longer over a single message of 64 KiB may be let go,
because nothing comes from it in that time.

## Notifications

A **notification** is a message the user's device shows outside the web
view. The web monitor sends one by Web Push
([ADR 0020](../../docs/adr/0020-notifications-use-web-push.md)): it hands
the message to the **push service** of the browser's vendor, which delivers
it to the device. A **subscription** is what a paired browser gives the web
monitor for that: an address at its push service, a public key and a
secret.

A web monitor offers notifications unless the setting
`web.notifications.enabled` is off or one of the home's files of
subscriptions and paired browsers is damaged. Where it offers none, `setup`
tells every web view so, a request to turn them on is refused with the
reason, no key is made, no subscription is kept and nothing is sent. What
is built (`src/push.rs` and `src/push/`):

- **The connection** to a push service (`src/push/https.rs`) is HTTPS and
  nothing else. The push service's certificate is always checked, against
  the certificate authorities of Mozilla's list that are compiled in and
  for the host the subscription names. A redirect is never followed: its
  answer counts as a refusal. No proxy is used, whatever the environment
  names. A host name that leads to an address of this machine or of a
  private network is not contacted. A send has 10 seconds in all, and at
  most 8 KiB of an answer's first line and headers are read; nothing of an
  answer's body is. Each request has a connection of its own.

- **Turning them on** is a browser's own act, over its signed-in
  connection (`src/push/subscribers.rs`, `src/views/notifications.rs`).
  Four requests of a web view act for the paired browser of the connection
  they came on, and none names another: `notifications_key` gives the key
  to subscribe with, `notifications_on` keeps the browser's subscription
  and sends it one test notification (`Notifications are on`) unless it
  says that the page renewed the subscription by itself,
  `notifications_off` removes it, and `notifications_hide_names` chooses
  fixed words. Until the first browser asks, the web monitor contacts
  nothing outside the machine and the home has no notification key.
- **Which events.** A session that comes to need attention, and a
  session's final outcome, each once. An outcome is told only of a session
  that the web monitor saw before it ended. Every subscribed browser that
  is paired at that moment is told, unless somebody is looking
  ([Who is told, and when](#who-is-told-and-when)), and as far as
  [How many, and what is tried again](#how-many-and-what-is-tried-again) lets
  it.
- **What it says.** The title is the session's label as a toast has it
  (`laptop: web • npm run dev`), without control characters and without
  the characters that change the direction of text, cut to 100 characters.
  The body is `Needs attention`, `Succeeded` or `Failed`. For a browser
  that hides session names the title is `climon2` and the body is
  `A session needs attention`, `A session succeeded` or `A session failed`.
- **One payload**, in the declarative format of Web Push, with four
  members: the title, the body, the address a tap opens and a key that
  asks the device to replace the session's older notification. The address
  is the one the browser was paired at, followed by `#notification=` and a
  number. The number stands for the session while the web monitor runs. It
  is drawn at random and means nothing to anybody else.
- **Sealed and of one size.** The payload is encrypted to the browser's
  key ([RFC 8291](https://www.rfc-editor.org/rfc/rfc8291)) and padded
  inside the encrypted part, so the body of every request is 2,048 bytes
  whatever it says.
- **The request** is the same for every session outside its body: the
  subscription's address, `TTL: 3600` (the push service may hold it for an
  hour), `Urgency: high`, and the token that names this web monitor
  ([RFC 8292](https://www.rfc-editor.org/rfc/rfc8292)). It never carries a
  `Topic` header. The token says which push service it is for, that it
  ends 12 hours later, and `https://github.com/jackgeek/climon2` as the
  contact.
- **The record.** Each send is one record (`src/push/outcome.rs`): the
  browser ID, the push host, the kind (`attention`, `outcome`, `more` or
  `test`), the session reference, the result (`accepted`; `gone`, when the
  subscription is there no more; `asked to wait`; `refused`; `unreachable`;
  `too slow`, when no answer came in time; or `not made`, when the request
  could not be made) and `again_ms`, when it is tried again. It
  holds nothing else: not the rest of the subscription's address, no key
  and nothing a session says. A notification that is withheld is recorded
  at the most detailed level alone, with the reason: `not paired`,
  `web view open`, `push host not known`, `told already`,
  `too many in a minute` or, for one that waited, `over` for one browser, and
  `toast dismissed`, `session viewed` or `out of date` for every browser.
  Turning notifications on and off are a record each.
- **The notification key** signs the token. A climon2 home has one, in
  `web/notification.key`, an owner-only file written through the
  platform's key storage. It is made when a browser first asks for it or
  first turns notifications on, so a home where no browser did has none.
- **Subscriptions** are kept in `web/subscriptions.json`, an owner-only
  file: one for each paired browser, with the browser's key, the address
  it was paired at, where its notifications go, the keys they are sealed
  for and whether they hide names. The file is read at the start and
  replaced whole at each change, before the change counts. A subscription
  counts only while its browser is in the file of paired browsers, at the
  address it was paired at: that is looked up again for each
  notification. The subscription of a browser whose pairing ended is
  deleted
  ([Notifications follow the pairing](#notifications-follow-the-pairing)).
  Of a subscription that its push service ended, the file keeps only which browser
  had it and whether it hid names. A file that is
  not whole and valid is an error in the log, and then nothing is offered
  or sent, and the file is left as it is.
- **Which hosts** (`src/push/hosts.rs`). A subscription is taken only at a
  known push host or at a host that `web.notifications.extra_push_hosts`
  lists by its exact name, over `https`. A known push host is any host
  under `push.apple.com`, `notify.windows.com` or
  `push.services.mozilla.com`, and `fcm.googleapis.com` and
  `jmt17.google.com` exactly. A name that only resembles one is refused:
  nothing is kept or sent, the web view learns only that it did not work,
  and the terminal, the log and `c2 web status` name the host and the
  setting and nothing else of the address. A name is compared in one form
  (`named`), which reading an address (`src/push/post.rs`) and the rule
  both go through: lower case, no dot after it, no port, and never an
  address written as numbers. An address in any other form is refused as
  no `https` address of a host name, and names no host. The host is asked
  about again for every send. A subscription whose host is no
  longer listed is kept and sent nothing: the terminal and the log say at
  the start that it is not working, and each notification withheld from it
  is recorded at the most detailed level. At the start the terminal also
  says how many paired browsers have notifications on and where
  notifications go: the four companies and each listed host.
- **How they stand** (`src/push/working.rs`). `c2 web status` says whether
  notifications are offered, in how many paired browsers they are on, each
  browser in which they are `not working` with its host, and the last 8
  push hosts that were refused, each with the browser that named it last
  and with the setting that would allow it. The refused hosts are kept in
  memory alone, so the next web monitor remembers none. A subscription that
  is not working is sent to again once the web monitor is started with its
  host listed. `c2 web list` and a web view's list of paired browsers mark
  it as `not working` too (`src/push/stands.rs`).
- **The setting** `web.notifications.enabled`, when it is off, stops all
  of it: no file of subscriptions is read, no key is made, nothing is
  offered and nothing is sent.

### Who is told, and when

A notification is sent only when nobody is looking
([#1421](https://github.com/jackgeek/climon2/issues/1421); resolution
[#927](https://github.com/jackgeek/climon2/issues/927), items 16 to 20). All
of it is decided in the web monitor before it sends anything
(`src/push/holding.rs`), from what each web view reports of itself
(`src/library/looking.rs`):

- **A paired browser with a web view that can be seen** is sent nothing:
  that web view shows the toast. Nor is a browser whose web view has shown
  the toast of that event in full, if that web view is hidden or lost while
  the event is held.
- **While a web view is in front**, which is seen and has the keyboard
  focus, in whichever browser, the notifications to the other browsers are
  held for `web.notifications.hold_seconds`, 15 unless it is set. The time
  runs from when the web monitor found the event. With 0 nothing is held.
- **With no web view in front** they go at once. That is so for what is held
  too, in the moment the last web view in front is hidden, loses the focus,
  is closed or is found lost.
- **What is held is dropped**, for every browser, when its toast is
  dismissed in any web view; when its session is viewed in a web view
  ([When a session is viewed](#when-a-session-is-viewed)), or, for an
  outcome of which nothing else was kept, when the web view says there how
  the session ended; when a session that needed attention no longer does;
  and when its session leaves the list. A dismissed `More events occurred`
  drops nothing. A session that is out of reach may need attention still, so
  its event is kept.

| A web view that is | Can be seen | Is in front |
|---|---|---|
| connected | as it reports | as it reports |
| away: its connection was lost, or its page closed the socket | no | no |
| closed by the web monitor, or gone | no | no |

A connection that stops without a word is found lost after 15 seconds of
silence, and until then its web view counts as it last reported.

The web monitor does not know whether a terminal is focused. A session that
is viewed in one stops a notification only by no longer needing attention.
An outcome that is viewed only in a terminal is still told.

At most one event is held for each session that the monitor lists; an outcome
takes the place of the attention before it. Both threads take a turn every 20
milliseconds, so what is due is sent with nothing else going on. What is
held when the web monitor stops is not sent. The test notification is never
held.

### Notifications follow the pairing

A subscription lasts as long as its pairing, and no longer
([#1423](https://github.com/jackgeek/climon2/issues/1423); resolution
[#927](https://github.com/jackgeek/climon2/issues/927), items 12, 13 and 22
to 24; threat model, THR-05 and THR-18). The parts:

| File | What it holds |
|---|---|
| `src/push/subscriptions.rs` | `changed`: the one way the file of subscriptions is changed, by the web monitor and by the commands alike. |
| `src/push/commanded.rs` | What a command does to the file with no web monitor's help: `c2 web edit --notifications off` and `c2 web revoke`. |
| `src/push/subscribers/pairing.rs` | What the web monitor's loop does at the end of each turn: it deletes, turns off, tells of a pairing and warns. |
| `src/push/outbox/pairing.rs` | What the thread that sends does of it: who is told at once, and who is sent nothing because its address is not served. |
| `src/serve/following.rs` | The last step of the loop's turn: it hands the pairings that were made and ended to the notifications. |
| `src/push/stands.rs` | How one browser's notifications stand, for the lists. |
| `src/browsers/ending.rs` | When a pairing is close to its end. |
| `src/views/notifications.rs` | [`browser_mute`](../../docs/for-humans/protocol/web-view/browser-mute.md), a web view's request to turn a browser's notifications off. |

What it promises:

- **A pairing that ended has no subscription.** When a browser is revoked,
  forgets itself, or was not used for its days, its subscription is
  deleted from `web/subscriptions.json`: by the web monitor's loop in the
  turn that ends or finds the pairing gone, by `c2 web revoke` itself with
  or without a web monitor, and by a web monitor when it starts, for every
  pairing that ended while none ran. "Revoke all" deletes the file and the
  notification key ([Revoking everything](#revoking-everything)). On Windows
  it waits up to a second, for all the files it removes together, for a
  program that has one open.
- **Nothing is sent meanwhile.** Each send asks who is paired at that
  moment, so a browser whose pairing ended is sent nothing even while its
  subscription could not be deleted yet. A pairing whose days are over is
  not paired for this, whether or not the file still holds it.
- **One way to change the file.** Every change reads the file, changes it
  and writes it back while holding `web/browsers.lock`, the lock of the
  file of paired browsers, so a command and a running web monitor cannot
  undo each other's change. Every change also drops whatever belongs to a
  browser that is not in the file of paired browsers at that moment. The
  loop waits for the lock for a moment only; a command waits 5 seconds and
  then fails.
- **An address that is not served.** A browser that was paired at an
  address the web monitor is not served at now is sent nothing, and nothing
  is kept to send it later. Its pairing and its subscription stay.
- **A pairing is told.** When a browser is paired, every other browser that
  has notifications on is sent `A browser was paired`, at once and whatever
  was sent to it before. It names nobody. The new browser is not sent it.
- **One warning.** Three days before a pairing would end unused, its
  browser is sent `This browser's pairing ends in 3 days. Open climon2 to
  keep it`, once. A web monitor that did not run then sends it when it
  starts, with the whole days that are left: `in 2 days`, `in 1 day` or
  `in less than a day`. A day still counts as whole in its first hour, so one
  that ran all the time says 3 days, also when it looks a moment late. A
  pairing that has ended gets none. That it was warned is written to the file, with the
  last use it was warned for, before the warning is handed over, so no web
  monitor warns twice for one end. A browser that is used afterwards is
  warned again for its later end.
- **Off from anywhere, on only by the browser.** `c2 web edit
  --notifications off <browser>` and `browser_mute` delete a browser's
  subscription, at every address it was paired at. Neither has a way to
  say on, and nothing else on the serving machine or in another browser
  turns notifications on.
- **A notification is no use of a pairing.** Sending one, and a fetch of the
  address it opens, save no last use. Only a web view that signed in does.

What it does not promise:

- A notification that was handed to a push service before the pairing ended
  may still be delivered: the web monitor cannot take it back.
- A warning or the notification of a pairing that the push service did not
  take is tried again as any is
  ([How many, and what is tried again](#how-many-and-what-is-tried-again)),
  and is not sent a second time after that. A browser whose address is not
  served, or whose push host is not sent to, on the day of the warning is
  warned when that is so no longer, if its pairing has not ended.
- Where `web.pairing_days` is 3 or less no warning is sent: such a pairing
  has no time that is three days before its end.
- `in less than a day` means less than 23 hours. What is left is not judged
  anew when a send is tried again within the minute.
- The browser keeps its own subscription at its push service when the web
  monitor deletes its copy. Nothing is sent to it. A page of that browser
  that opens removes it when it learns that its notifications are off.
- A subscription that could not be deleted, because another program held
  the lock, stays in the file until the next change or the next start. It
  is one record in the log, and is sent nothing.
- The thread that sends judges whether a pairing's days are over by the
  system's clock.

### How many, and what is tried again

([#1422](https://github.com/jackgeek/climon2/issues/1422); resolution
[#1134](https://github.com/jackgeek/climon2/issues/1134), items 33 to 36.) All
times are on the web monitor's clock.

- **A burst** (`src/push/lane.rs`). One paired browser is sent at most five
  events in any 60 seconds. The next one brings `More events occurred. Open
  climon2` in its place, at most once in 60 seconds, and what comes after it
  is not sent. A tap on that one opens the sessions list. The count starts
  again when a web view of that browser is in front. An event counts from when
  it was last handed to the push service. One that the push service did not
  take does not count.
- **A repeat.** A browser whose last notification of a session said that it
  needs attention is not told so again until the session was viewed, in any
  web view, or in a terminal while it needed attention. So a session that
  loses its link and comes back is told once. Its outcome is always told, as
  far as the five a minute go.
- **The test notification** is held back by neither. Nor are the
  notification of a pairing and the warning that a pairing ends
  ([Notifications follow the pairing](#notifications-follow-the-pairing)).
  While one of a kind waits to be sent to a browser, another of that kind
  for the same browser is not added: the one that waits says it.
- **At once** (`src/push/queue.rs`). At most four sends are under way, and one
  for each browser. Each has a thread that ends with it, and 10 seconds: then
  its connection is closed. A push service that does not answer holds up its
  own browser alone, unless four of them do so at once.
- **Another try.** A send that does not reach the push service, or that it
  asks to wait with (status 429 or 503), is tried again 5 seconds after it
  failed, and 30 seconds after the second failure. It is not when the event
  was dealt with since: viewed, its toast dismissed, no longer needed, or out
  of the list (`src/push/past.rs`). Nor is it when something newer of the
  session waits. One that was refused, and one that got no answer in its 10
  seconds, is not tried again.
- **What waits** is at most nine for one browser: five events, the one that
  says more occurred, the test notification, the notification of a pairing
  and the warning that a pairing ends. With 32 paired browsers that is 288
  in all.
- **Gone.** When the push service says that a subscription is gone (status 404
  or 410) it is deleted, and nothing more is sent to it. The web views are
  told that it ended, and a page of that browser makes another as soon as it
  is open, without a press, where the browser says that its user allows
  notifications.

What is not promised: a web monitor that stops, or restarts in place for an
upgrade, forgets what waits, what it counted and what it told, so attention
that was told may be told once more after it. Whether a push service that gave
no answer delivers the notification is not known. A push service that says
how long to wait (`Retry-After`) is tried after 5 and 30 seconds all the same.
Nor is it known whether a session was viewed in a terminal once it no longer
needs attention.

A push service learns that this web monitor sent something, to which
device, when and from which IP address, and the public half of the
notification key, which is the same for all of the user's subscribed
browsers. It cannot read a notification or tell one session from another
by what it receives. It can drop, delay, repeat or reorder one.

A **test build** never contacts a real push service. It looks up no host
name: it sends every request, over TLS as a shipped build does, to the push
service stand-in whose loopback address `CLIMON2_WEB_PUSH_STAND_IN` gives,
and takes only the certificate in the file that
`CLIMON2_WEB_PUSH_STAND_IN_CERTIFICATE` names. Told of no stand-in it sends
nothing, and its log says so at the start. It has no limit of time, so that
no test fails for being slow. The code that does this
(`src/push/stand_in.rs`) is compiled only with `test-hooks`, which release
builds never enable; a release build reads neither variable.

## Records

Every record of the log and every line on the terminal comes from one place,
`src/records.rs`. A later ticket adds its own there.

**The log** (`src/log.rs`) is one file for each run, under the `web` role, in
the climon2 home's `logs/general` folder, as the relay's go under `relay`. It
has the 8 MiB cap, the owner-only permission, the seven days and the UTC
times of every climon2 log. So far it holds, at the normal level:

| Record | Fields |
|---|---|
| `web monitor started` | `version`; `listen`, the addresses; `settings`; and the release's own limits: `visitors_most`, `visitor_ms_most`, `visitors_summary_ms`, `request_head_bytes_most`, `request_headers_most`, `request_body_bytes_most`, `pairing_code_ms_most`, `pairing_wrong_codes_most`, `pairing_approval_ms_most`, `commands_most`, `command_message_bytes_most`, `policy_cases_most`, `policy_records_minute_most`, `web_views_most`, `web_view_bytes`, what one web view reserves of the monitor's memory, `hello_ms_most`, `ping_ms` and `silence_ms_most`; and `limits`, one JSON object with the rest of them (`src/limits.rs`): `close_ms_most`, `message_bytes_most`, `notification_hold_seconds_most`, `notification_send_ms_most`, `notification_retries_ms`, `notifications_a_minute_most`, `notifications_at_once_most`, `notifications_waiting_most`, `paired_browsers_most`, `pairing_away_ms_most`, `passkey_challenge_ms_most`, `passkeys_most`, `paste_bytes_most`, `session_grace_ms`, `stop_ms_most`, `unacknowledged_bytes_most` and `unacknowledged_parts_most` |
| `transport reported an address` | `transport`, the plugin's name; `address`, as the web monitor read it; `reads`: `your devices only`, the provider's name as it is shown, or `not known`; `reach`: `gated`, `open` or `not known`. One for each address, after the start record. No shipped build writes it yet: see [Addresses, transports and flags](#addresses-transports-and-flags) |
| `transport reported what is no address` | `transport`. At the warning level, and it repeats nothing the plugin sent |
| `web monitor still running` | `hours` |
| `pairing started` | `address`, and `by`: `this machine`, or the name of the paired browser that started it in a web view, with `id`, its browser ID |
| `wrong pairing code` | `address`, the one the request came to |
| `browser paired` | `browser`, its name; `id`, its browser ID; `address`; and `method`: `a pairing code`, or `the passkey` with its name and its passkey ID |
| `browser revoked` | `browser`, `id` and `address` of the browser that was revoked; `by`: `this machine`, or the name of the paired browser whose web view revoked it, with `by_id`, its browser ID. Only a web monitor that runs writes it |
| `all revoked` | `browsers` and `passkeys`, how many went; `by`: `this machine`. Written when more than one browser or passkey went at once and nobody is left. A browser that was paired at several addresses is one, and has a `browser revoked` record for each |
| `pairing expired` | `browser`, `id` and `address` of the browser whose pairing was not used |
| `passkey added` | `passkey`, its name; `id`, its passkey ID; `by` and `browser`, the name and the browser ID of the paired browser that added it; `address` |
| `passkey removed` | `passkey` and `id`; `by`: `this machine`, or the name of the paired browser that removed it, with `browser`, its browser ID |
| `pairing ended` | `result`: `expired`, `cancelled`, `replaced`, `wrong_codes` or `unanswered` |
| `pairing failed: the browser could not be saved` | `error`. This one is at the error level. |
| `visitors refused` | `total`, and one number for each reason: `address`, `path`, `origin`, `headers`, `body`, `build`, `request`, `not_http`, `not_paired`, `no_pairing`, `displaced` and `deadline` |
| `policy violation reported` | `browser`, the browser ID of the paired browser whose web view reported it; `directive`, the rule of the content security policy that was broken; `blocked`, the origin that what the browser refused would have come from. See [What a page reports of its policy](#what-a-page-reports-of-its-policy) |
| `policy violations counted` | `count`: the reports of the last minute that had no record of their own |
| `web view displaced`, `web view refused: too many are open` | `browser`, the name of its paired browser, and `id`, its browser ID. See [At most 16 web views](#at-most-16-web-views) |
| `web view displaced: no memory for another`, `web view refused: no memory for it` | The same. See [Memory for web views](#memory-for-web-views) |
| `web view connected` | `browser`, the name of its paired browser; `id`, its browser ID; `address`; and `views`, how many web views of that browser are connected now |
| `web view ended` | `browser` and `id`; `reason`, why its connection is over; `code`, the close code when the web monitor closed it; `views`, how many web views of that browser are left; and its counters. See [A web view's last record](#a-web-views-last-record) |
| `protocol violation` | `browser` and `id` of the web view that sent what the web view protocol does not allow, and nothing of what it sent. Its `web view ended` record follows |
| `address withdrawn` | `address`, a public address that its transport withdrew while the web monitor ran |
| `session shown`, `control gained`, `control lost` | `browser` and `id`, and `session`, the session reference. See [What is recorded of a session](#what-is-recorded-of-a-session) |
| `session taken` | The same, and `from` and `from_id`: the name and the browser ID of the paired browser whose web view controlled the session until then |
| `kill requested`, `delete requested` | `browser`, `id` and `session`, and `refused`, the protocol's word for why, when it was not begun. A request that names no listed session has no `session` |
| `clipboard copy pulled` | `browser`, `id` and `session`, and `bytes`, the size of the copy that was handed to the web view |
| `relay paired from a web view` and the like | See [the links dialog](#the-links-dialog) |
| `web monitor restarting for an upgrade` | `into`, the version that was installed |
| `web monitor not restarting yet` | `into`, and `why`: the words with which a start would be refused. At the warning level, once for each reason. See [Which settings the restarted web monitor has](#which-settings-the-restarted-web-monitor-has) |
| `saved key bindings not used as they are` | Nothing of the file. At the warning level. The terminal says what is wrong with it. See [Keys](#keys) |
| `key bindings not saved` | `error`. At the warning level. The web view that made the change says so. See [the key bindings screen](#the-key-bindings-screen) |
| `web monitor stopped` | `status`, and `cause`: `Ctrl+C`, `a termination signal` or `its terminal closed` |

`settings` is one JSON object with the effective value of each setting that
the config registry hands to the web monitor, by its full path
(`src/settings.rs`). A new setting joins it by being handed over. It says
only whether `runtime.directory` is set, because its value is a path of the
user's. A start or a run that fails leaves an error record,
`web monitor failed`, instead of a stop record.

**Visitors are counted, not listed** (`src/refused.rs`). Whatever a
connection that has not signed in is refused adds one to a number, by reason:

| Reason | What was refused |
|---|---|
| `address` | A request that names an address the web monitor does not serve (421). |
| `path` | A method and path that are not on the closed list (404). |
| `origin` | A request for the socket or a `POST` that is not from the page (403). |
| `headers` | A first line and headers over 32 KiB, or more than 64 headers (431). |
| `body` | A body over its cap, or one where none is read (413). |
| `build` | A page of another build: the 409, or close code 4000 on the socket. |
| `request` | A request that is not what its path expects (400). |
| `not_http` | What is no HTTP request, which gets no answer. |
| `not_paired` | An answer to a challenge that signs nobody in (close code 4003). |
| `no_pairing` | A pairing code entered while none is outstanding. |
| `displaced` | A connection that had not been answered and made room for a newer one. |
| `deadline` | A connection that reached its 10 seconds without all of its answer. |

At each whole minute that the web monitor has run, the numbers since the
last summary leave as one `visitors refused` record and one terminal line,
and a minute with nothing refused leaves neither. So the log and the terminal
get at most one summary a minute, whatever visitors do. A wrong pairing code
is not counted: it has its own record, and five of them end the pairing.
What was counted in a run's last, unfinished minute is not told.

One refusal is also a record of its own, `visitor refused` with its
`reason`, at the debug level only: a release build records it when
`CLIMON2_LOG` asks for that level. It holds nothing the visitor sent: no
network address, no header and no description a browser gives of itself. A
failed credential check, `not_paired`, has no record of its own at any level.

**The terminal** (`src/terminal.rs`) gets plain lines, each with the date and
time in local time: that it listens, each address it is served at with who
can read its traffic, the advice to stop the transport with the web monitor
(see [Addresses, transports and flags](#addresses-transports-and-flags)),
that a pairing started and how it ended, that a paired browser's first web
view connected and that its last one left, each change to who can get in,
a relay that a web view paired with or forgot, the summary of
what visitors were refused, as `visitors refused: 3 (2 not found, 1 not
paired)`, and last that it stopped and where the log is, as
`stopped; the log is <path>`, or `stopped; this run has no log` when the log
could not be opened. A log that is full or can no longer be written is named
too. Why the web monitor stopped is in its record. The terminal gets no line
about a session, a protocol violation or an address that was withdrawn. No
record and no line holds a pairing code, a check number or a key. When the log
is full, cannot be written or could not be opened, one more line says so,
once for each run, and the web monitor keeps serving.

**A terminal that takes nothing**, because it is stopped as by Ctrl+S or
because nobody reads the output, costs lines and never service. The loop hands
a line to the thread that writes, and never waits for it:

- At most 16 lines wait besides the one being written. Lines after those are
  lost, and nothing on the terminal says so. When the terminal takes output
  again, the lines that waited appear, in order.
- At its end the web monitor waits for the lines still to be written only
  while the terminal takes output, and for five seconds at most. It has then
  freed its port and its home already. If the terminal takes nothing, what
  waits is lost, the line that says it stopped included.
- The log has the start and the stop whatever the terminal does. The line that
  says the log is lost has no other copy, so a stopped terminal can lose it.
- The one line on stderr of a run that fails is written after all this, and
  does wait for a stopped terminal. Nothing is served by then.

**Text that a browser supplied** goes through `src/supplied.rs` before it
reaches a record or a line. Control characters are removed, and it is cut to
64 bytes. It is shown in quotes, and a character that would not be seen is
written as an escape. A browser's name is the first such text. The name the
terminal's user types for it goes the same way.

### A web view's last record

Each web view has one `web view ended` record, written when the web monitor
lets go of its connection, or when the web monitor stops or restarts
(`src/views/ending.rs`, `src/records/ended.rs`). When it was the last web
view of its paired browser, the terminal says that the browser left.

`reason` is one of these, and `code` is there for the first eight:

| Reason | Why the connection is over |
|---|---|
| `restarting` | The web monitor restarts for an upgrade (4001). |
| `stopped` | The web monitor stopped (4002). |
| `not paired` | Its browser was revoked, or its pairing ended (4003). |
| `address withdrawn` | The address it used is served no more (4004). |
| `displaced` | It made room for a newer web view (4005). |
| `no room` | The monitor had no memory for it (4006). |
| `protocol violation` | It sent what the web view protocol does not allow (4007). |
| `closed` | Any other close code of the web monitor's. |
| `page reconnected` | Its page connected again, and the newer connection has its place. |
| `no hello` | It did not say `hello` within its 10 seconds. |
| `silent` | Nothing came from it for 15 seconds. |
| `left` | The browser ended the connection. |

The counters are numbers, and hold nothing of a session:

| Counter | What it counts |
|---|---|
| `connected_ms` | From when it signed in until its connection was over, on the web monitor's clock. |
| `received_bytes`, `received_messages` | What came from the browser. |
| `sent_bytes`, `sent_messages` | What the web monitor sent it. |
| `restorations` | The restorations it was sent. |
| `window_stalls` | How often the web monitor had more of a session to send and waited for the browser's acknowledgements, counted once until sending went on. |
| `input_discarded` | How often input of its user was discarded. |
| `notifications` | The notifications that the push service took for its paired browser while it was connected. |

### What is recorded of a session

What a web view does with a session is recorded by the session reference,
with the name and the browser ID of its paired browser, and with nothing
else of the session (`src/library/activity.rs`, `src/records/session.rs`).
None of it is printed on the terminal.

- `session shown`: the web view shows the session, or what was kept of it,
  and did not before.
- `control gained` and `control lost`: this web monitor controls the session
  for the web view, or no longer does. A web view that is gone has lost it.
- `session taken`: the session passed from one web view to another in one
  step, by a choice or by Take control, or because the web view that held it
  let go and the one before it has it again. It is one record, which names
  both paired browsers, in place of a loss and a gain.
- `kill requested` and `delete requested`: a user confirmed a Delete of a
  running session, or of one that ended.
- `clipboard copy pulled`: a copy was handed to the web view that asked.

A web view whose connection was lost keeps its session for its 15 seconds,
and a page that is back in time has it as before. Neither is recorded as a
loss and a gain, because the session never changed hands.

### What a page reports of its policy

A browser tells the page when it refuses the page something under the
content security policy, and the page reports it to the web monitor with
[`policy_violation`](../../docs/for-humans/protocol/web-view/policy-violation.md),
on the connection it has signed in on. The policy names no address for
reports, and no path of the web monitor takes one. A report is shown in no
web view and on no terminal. It is a record of the log, or one more in a
number.

A report comes from a browser, so the web monitor trusts nothing of it
(`src/policy.rs`):

- **What is kept.** Each of the two texts is cleaned and cut as any text a
  browser supplied. Of the rule's name a word of lower-case letters and
  hyphens is kept. Of the blocked address a scheme, host and port are kept,
  without the path and whatever follows it, or one such word. Any other
  text is recorded as `other`. So a record holds no path, no query and no
  text that a page chose freely.
- **How many records.** A connection's first report of each distinct pair of
  rule and origin is one record. A connection has a record for 8 pairs at
  most, and all connections together have 16 such records a minute.
- **The count.** Every other report adds one to a number. At each whole
  minute that the web monitor has run, the number leaves as one
  `policy violations counted` record, and a minute without such a report
  leaves none.

The record names the paired browser by its browser ID alone, which the
`web view connected` record of the same connection gives beside its name.

## The request checks

Every request passes these in order (`src/request.rs`). The first that fails
gives it one fixed refusal, a status and one plain-text line that repeats
nothing from the request, and nothing after that check is done. The
[HTTP paths page](../../docs/for-humans/protocol/web-view/http.md) is the
contract.

| Order | Check | Refusal |
|---|---|---|
| 1 | The first line and headers are at most 32 KiB and 64 headers. | 431 |
| 2 | There is exactly one `Host`, and it is `localhost`, alone or with a port, or exactly a public address that `web.addresses` lists: its host name in lower case, with its port only when that is not 443. Each forwarded host header (`X-Forwarded-Host`, `X-Original-Host`, a `host` in `Forwarded`) says the same as `Host`. | 421, naming climon2 and `web.addresses` |
| 3 | The method and path are on the closed list: `GET` or `HEAD` of a file of the page, `GET /socket`, or a `POST` of `/pair`, `/pair/status`, `/passkey/challenge` or `/passkey`. | 404 |
| 4 | On `/socket` and on a `POST`, there is exactly one `Origin`. At `localhost` it is `http://` followed by the value of `Host`, and at a public address `https://` followed by it. | 403 |
| 5 | A `POST` declares at most 16 KiB of body, and any other request none. A repeated or malformed `Content-Length` and any `Transfer-Encoding` are refused too. | 413 |
| 6 | The query of a `POST` is exactly `build=` and this web monitor's build. | 409 |
| 7 | The body of a `POST` is the JSON object its path expects, with exactly its fields. | 400 |

A `GET` or a `HEAD` whose `Host` is `127.0.0.1` or `[::1]` is redirected with
307 to the root of `localhost` on the web monitor's own port, whatever it
asked for. The port is the one the listeners are bound to; nothing of the
redirect comes from the request.

The addresses are one value, made when the web monitor starts from its own
port and the `web.addresses` setting (`Addresses`, in
`src/request/host.rs`). The request checks, the start of a pairing and the
address a socket is held to all read that value, and nothing a request says
changes it. A browser is paired at the address its request came to and signs
in at no other, so one browser that uses `localhost` and a public address is
two paired browsers.

The web monitor still serves plain HTTP on loopback
([ADR 0017](../../docs/adr/0017-web-monitor-serves-plain-http-on-loopback.md)):
HTTPS at a public address is the transport's. A transport that passes `Host`
and `Origin` on unchanged works at its listed address. For one that rewrites
them no check is loosened. Its requests fail the checks above, or reach the
web monitor as requests for `localhost`, where a browser whose page is at
the public address can sign in to nothing.

Every comparison is of the bytes as sent. A `POST` that passed check 6 has
its body read, exactly the bytes it declared, before check 7.

Every answer is made in one place (`src/answers.rs`), so each carries the
same fixed headers: the content security policy, `X-Frame-Options: DENY`,
`Cross-Origin-Opener-Policy` and `Cross-Origin-Resource-Policy` of
`same-origin`, `X-Content-Type-Options: nosniff`,
`Referrer-Policy: no-referrer`, `X-Robots-Tag: noindex, nofollow`, a
`Permissions-Policy` that denies every feature it names but the clipboard,
passkeys, full screen and the screen wake lock, and `Connection: close`. The HTTP paths page gives each value.

## Addresses, transports and flags

**For one run.** `c2 web` takes `-p, --port`, `-a, --address` (once for each
address) and `-t, --transport`. Each takes the place of its setting,
`web.port`, `web.addresses` and `web.transport`, in the one configuration
snapshot of that run (`Replaced`, in `climon2-core`'s `src/web.rs`). A value
the setting would refuse is a usage error. The start record holds the
settings as they are for the run. Nothing in the web monitor writes
`config.toml`.

**What the start says** (`src/described.rs`). After the line that it
listens, the web monitor prints `localhost` at its port, then each public
address, then the advice of resolution #1014, item 31. All of it is handed
to the terminal as one piece, so a terminal that is only slow loses no part
of it.

| Address | What is printed under it |
|---|---|
| `localhost` | `The web monitor cannot tell what forwards to this port: whatever does is served as localhost, and only a paired browser gets in.` |
| One the user listed | `Treat this address as readable and changeable by a third party.` and `The web monitor cannot tell whether this address is open to anyone; only a paired browser gets in.` |
| One a transport reported, tagged `transport <name>` | The sentence of each of its two facts, from resolution #938, item 34. A fact that is missing gets the worst sentence of its kind |

The last line is always `Stop the transport when you stop the web monitor,
and take particular care on a machine other people can log in to.`

**The seam** (`src/transport.rs`). `Plugins` finds an installed transport
plugin by name, and `Plugin` starts it with the loopback port and gives what
it reports. It is the one way a transport's address reaches the web
monitor. The transport is started only once the listeners are bound, so it
never carries to a port another program holds. The web monitor reads each
reported address itself: only an `https` origin is served, for that run
only, held in memory beside the listed ones. A provider's name is cut to
its first 40 characters that are a space or visible ASCII.

**An address that is withdrawn.** Each turn of the loop asks the running
transport (`Carrier`) which of its addresses it withdrew. Such an address is
served no more from that turn on (`src/serve/withdrawing.rs`): a request
that names it gets the 421 of any address that is not served, no pairing is
started for it, and each web view whose browser is paired there is closed
with 4004 (`src/views/withdrawing.rs`). Its session goes back at once. An
address that the settings list stays, whatever a transport says of it.
`localhost` is never withdrawn. The state file, `c2 web status` and the
choices of `c2 web pair` go on naming a withdrawn address until the web
monitor ends: what a later report changes there comes with the transport
plugin specification.

This release has no plugin machinery: the shipped web monitor is built with
`NoPlugins`, which finds none, and no hook, variable or file gives it
another. Only tests drive the seam: this crate's own with a stand-in that is
compiled into tests alone, and end-to-end tests with the transport hook of a
[test build](#tests). So a `web.transport` or a
`--transport` other than `none` stops `c2 web` at start, with the climon2
error code and a message that names the setting. The
[transport plugin specification](https://github.com/jackgeek/climon2/issues/895)
drives the seam later: its own tickets bring the plugins, a report that
arrives after the start, and the states of a plugin.

## The page

The page is the web view's own TypeScript, with xterm.js 6.0.0, its fit
addon 0.11.0 and its unicode11 addon 0.9.0, all unmodified
([ADR 0021](../../docs/adr/0021-web-view-runs-only-its-own-code-and-xterm-js.md)).
Its sources are in `page/`. The built page is nine files:

| Path | File | Stored by a browser |
|---|---|---|
| `/` | The document. It states the build in `data-build`, and the hash of the script and of the stylesheet. | Never (`no-store`) |
| `/manifest.webmanifest` | The web app manifest. | Never (`no-store`) |
| `/assets/main.<hash>.js` | The one script, with xterm.js bundled in. | One year, `immutable` |
| `/assets/main.<hash>.css` | The one stylesheet, with xterm.js's. | One year, `immutable` |
| `/assets/JetBrainsMono-Regular.<hash>.woff2`, `/assets/JetBrainsMono-Bold.<hash>.woff2` | The terminal's font, JetBrains Mono 2.304, unmodified. | One year, `immutable` |
| `/assets/icon-192.<hash>.png`, `/assets/icon-512.<hash>.png` | The icons. | One year, `immutable` |
| `/assets/logo.<hash>.png` | The logo of the load screen: `assets/climon2.png` on black, 640 pixels square in 256 colours. | One year, `immutable` |

`<hash>` is the first 16 hexadecimal digits of the file's SHA-256, so a
changed file has a new name. The **build** is 16 hexadecimal digits of a
SHA-256 over every built file: the same sources give the same build, and a
change to any file gives another. `climon2_web::BUILD` holds it.

The document states a SHA-384 hash of the script and of the stylesheet
beside the path of each (Subresource Integrity), which the build works out
from the bytes it serves. A browser that gets other bytes for either file
refuses the file, so the page runs only the script and the styles that the
web monitor's own document vouches for. A document that does not load both
fails the build.

`GET` and `HEAD` are answered, and only for a path that is one of these
byte for byte: no path is decoded, shortened or completed, and a path
followed by a query is refused. The document, the manifest, the script and
the stylesheet also have a Brotli and a gzip copy, made at build time. A request whose
`Accept-Encoding` names `br` or `gzip`, with a weight other than zero, gets
that copy, Brotli first. Nothing is compressed while serving.

### How it is built

Cargo builds the page when it builds this crate (`build.rs`, `builder/`). No
built file is in the repository.

1. **Bun.** The build runs one Bun: the release that `pins/bun.txt` names,
   with the SHA-256 of its archive and of the program inside for each
   platform. With no such program in the cache, the build downloads the
   archive with `curl`, checks it, unpacks it with `unzip`, checks the
   program, and keeps it in `climon2/bun` under the user's cache folder
   (`CLIMON2_BUN_CACHE` names another). `CLIMON2_BUN` names a program to
   use instead, and nothing is downloaded. The program's hash is checked
   before every use, wherever it came from, and one that differs is never
   run.
2. **A copy.** The page's sources are copied under Cargo's output folder,
   and everything happens there. The source tree is never written, and a
   `node_modules` folder beside the sources is never read.
3. **Packages.** `bun install` takes exactly the versions and hashes of
   `page/bun.lock`, and fails if the lockfile and `package.json` disagree.
   No package's install script runs.
4. **The bundle.** `page/build.ts` bundles the script and the stylesheet
   and minifies them. It fails unless every bundled file is one of the
   page's own sources or a file that `pins/xterm.txt` pins by SHA-256. The
   script and the stylesheet start with the licences of what they include.
   A source map is written beside the build, outside what is served.
5. **The table.** The build script writes each served file, its content
   type and its compressed copies into a table that `src/page.rs`
   includes. A file of a kind with no agreed content type fails the build.

Two builds of the same sources give the same files, byte for byte.

### What the page draws

The terminal shows the session whose row the user chose in the list, by a
click or by the keyboard
([#1340](https://github.com/jackgeek/climon2/issues/1340)). Around it is the
[wide layout](#the-wide-layout).

What it promises:

- It draws what the web monitor sends of the session and nothing else. When
  the web view shows no live session any more, the terminal is blank.
- Each `show` begins a blank picture of the stated size. Nothing the last
  one drew, no mode it set and no sequence it left half written is in it.
- The page acknowledges a `show` once its blank picture is there, and bytes
  once xterm.js has read them all. The browser shows them with its next frame.
  Bytes of a session that it draws no longer are acknowledged too, in their
  turn: the web monitor sends no more to a page that is silent about them.
- Input names the `show` whose picture the user saw when typing it, not the
  latest that came.
- The page sends what the user typed and what the mouse reported, and never
  an answer of the terminal's own. The session's daemon answers a program's
  questions, so the page drops each question unanswered. Whether the
  keyboard focus is on the terminal goes in a `report` alone.
- The page is a second layer behind the browser filter
  ([#1378](https://github.com/jackgeek/climon2/issues/1378)). The web
  monitor sends it text and cell control only. Given anything else all the
  same, the page draws the text around it and does no more: it opens
  nothing, copies nothing, changes no title, shows no image, performs no
  window operation and sends no input. No text a session writes is a link,
  whether the program marks it as one or it reads as an address. The page
  does this with xterm.js as it is released: it drops each string that
  xterm.js has a use for, gives it no addon that copies, shows images or
  finds addresses, and leaves its window operations off.
- Whatever the user types with is sent once: a key, the repeats of a held
  key, a dead key with its letter, an emoji, and the text of an
  [input method](https://www.w3.org/TR/uievents/#input-method-editor) when it
  is chosen. Text still being composed is shown at the cursor and not sent,
  but for a key that [the key row](#the-key-row) waits for.
- When the browser or an on-screen keyboard changes what it typed last, the
  session is typed one `DEL`, the Backspace key's byte, for each character
  that goes, and then the new text. A key that does more than type a
  character, such as Enter or an arrow, ends what can be changed.
- A paste goes to the web monitor as the clipboard's text, in as many parts as
  it needs. The page brackets nothing.
- A paste over 1 MiB is refused before anything of it is sent. So is a second
  paste while parts of the first still have to go, and what is typed
  meanwhile is not sent either: nothing is kept for later.
- The page says each of these in one line over the bottom of the session, for
  3 seconds. It also says there that the web monitor refused a paste, or that
  the session could not take some of the input. This line is no
  [toast](#toasts): it answers what the user just did, in that web view alone
  and at once, and waits for nothing.
- The mouse is reported as the program asked, and not when it did not. A drag
  with Shift selects text, on every platform, and the program is told nothing
  of it.
- Each character has the cells that the unicode11 addon gives it. Of the
  tables xterm.js offers, that one is nearest to the monitor library's model
  of a terminal. `crates/climon2-e2e/browser/widths.ts` names each character
  on which the two differ.
- Letters stay in the order of their cells, right-to-left ones too, as in a
  terminal that leaves their order to the program.

What it does not do yet:

- Bold text keeps the colour its program chose, and a click with `Alt` does
  not move the cursor.
- A session that is shown elsewhere is the take control screen
  ([#1368](https://github.com/jackgeek/climon2/issues/1368)): the web
  monitor's words and a Take control button over a blank terminal. The
  terminal is cleared, with the rows above its screen, when the page is told
  so, and what is typed then is sent nowhere. The button is pressed with the
  mouse or the keyboard, and asks once: it can be pressed again when its
  request has its `result`, or when the web monitor says anew how the
  session stands.
- `Ctrl+V` pastes, as the browser's other keys for a paste and its menu do,
  so the control character it stands for cannot be typed. On a Mac `Cmd+V`
  pastes, and `Ctrl+V` types its control character.
- In a program that deletes something else than one character for each `DEL`,
  a correction goes wrong: one that counts the parts of a joined emoji, for
  example.
- With a program that asked for no mouse reports, a drag with Shift extends
  the last selection. Before the first click it selects nothing.
- A choice the web monitor refuses changes nothing, and the page does not
  say so.
- While the terminal has the keyboard, every key it knows goes to the
  session, `Tab` too, but for the three keys of
  [the wide layout](#the-wide-layout) and the two that
  [scroll by a page](#reading-back-in-the-history).
- A browser may draw a character wider or narrower than its cells: letters
  that join, such as Arabic, and marks that stand beside a letter. What
  follows it on the row is then drawn beside its cell. The session's own
  cells are not affected. This is accepted as a limit
  ([#2108](https://github.com/jackgeek/climon2/issues/2108)).

### When a session is viewed

A session is viewed while its web view holds it, live, has drawn it whole,
can be seen, has the keyboard focus, is not scrolled back, and has nothing
before the session. Only then is its program told that it has the focus, and
only then is attention acknowledged
([#1371](https://github.com/jackgeek/climon2/issues/1371); resolutions
[#239](https://github.com/jackgeek/climon2/issues/239) and
[#1137](https://github.com/jackgeek/climon2/issues/1137)). Control stays
either way.

The rule has three parts, each in one place:

| Part | Decided in |
|---|---|
| What is before the session in the page | `presence` in `page/src/viewing.ts` |
| Hidden, without the focus, scrolled back | `Report::shown` in `src/hello.rs`, from the page's `report` |
| Held, live and drawn whole | `Viewer::presence` in `src/library/viewers.rs`, and the monitor library |

What a ticket that puts something over the session does:

- **A panel** covers the session by being a panel of `layout.ts`. It needs
  nothing more.
- **Something small over the cells** joins `over` in `web-view.ts` beside
  `said.shown` and `toasts.shown`, and calls `says` when it comes and when it
  goes. What the page says of a paste (`said.ts`) and a [toast](#toasts)
  (`toasts.ts`) do so.
- **[Snapshot mode](#snapshot-mode)** covers the session as a panel does, by
  `snapshot` of `Between` in `viewing.ts`.
- **The lost-connection bar** ([A lost connection](#a-lost-connection)) needs
  nothing. While it shows, no report and no request can go, and the web
  monitor counts a web view that is away as covering its session. If a later
  ticket leaves it over the cells of a page that is connected, it joins
  `over`.
- **A page that connects again** acknowledges nothing by that. It gives the
  keyboard its place with `moved`, and a return that the user made while the
  connection was lost is thrown away.
- **A part of the page beside the session that takes the keyboard** needs
  nothing. `away` in `whereabouts.ts` counts all of the web view but the
  session, and the key row, where the keyboard of a touch device rests.
- **A new way back to the session** from browsing the sessions calls
  `returns` in `view.ts`. Closing anything else calls `moved`.

A press on the session while the keyboard is in the sidebar is such a way
back. It is used up by that, and the program hears nothing of it. So is one
while the keyboard is elsewhere in the page around the session, which is no
return from the sessions and acknowledges nothing.

### Keeping the screen awake

While the user may be watching a session, the page has the browser keep the
device's screen on
([#1934](https://github.com/jackgeek/climon2/issues/1934)), with a
[screen wake lock](https://www.w3.org/TR/screen-wake-lock/). It holds one
while all three are so (`watched` in `page/src/viewing.ts`):

- The web view shows a live session.
- The page can be seen. It need not have the keyboard focus.
- The connection is there.

| What the page shows | Screen kept on |
|---|---|
| A live session, also under an open panel, or scrolled back in its history | Yes |
| The take control screen, a session that is too large, or no session | No |
| The history of a session that ended or is not connected | No |
| Anything under the lost-connection bar | No |

What does not change is no reason to keep a screen on, so a phone that lost
its connection goes to sleep as it does over any page.

The page asks for the lock each time all three come to be so. A browser drops
the lock of a hidden page by itself, so a page that is seen again asks again.
A browser may refuse the lock, or take it back while the page is seen, for
example to save the battery. The page then says nothing, and asks again the
next time that all three come to be so.

`page/src/awake.ts` asks and lets go. One request is under way at most, and a
lock that comes when it is wanted no longer is let go at once.

What it does not do: it sets no limit to the time. A phone that is left lying
with a live session on it stays on until the user locks it or leaves the page.

### Reading back in the history

The wheel, or one finger drawn over the session, scrolls back in its
history, and `Shift+PageUp` and `Shift+PageDown` do by a page
([#1377](https://github.com/jackgeek/climon2/issues/1377)). While the user is
scrolled back in a live session a `↓ Live` button lies over the last rows of the session, and
the header's control state reads `History`.

What it promises:

- **The rows stay.** Output that arrives leaves the user on the rows they
  read. A row stays until it is lost to a full history. Then the oldest row
  there is comes in its place, and never the newest output.
- **The way back.** `↓ Live` and typing return to the newest output, and what
  was typed is sent. The button is reached with `Tab` from the header, and the
  session has the keyboard once it is pressed so.
- **The alternate screen has no history.** It uncovers none of the normal
  screen's, and after it the normal screen is where the user left it. If they
  typed meanwhile, it is at its newest output. Over the alternate screen the
  wheel and a finger are cursor keys, one a row for the finger, and only for a
  program that asked for that (alternate scroll, mode 1007), as in the TUI
  monitor.
- **One finger scrolls whatever has the mouse.** On the normal screen it
  scrolls the history, and the program is told nothing of it. Over the
  alternate screen, which has none, a program that asked for the mouse gets
  one turn of the wheel for each three rows of the finger, where the finger
  is. So an editor scrolls by about as much as the finger moves. A tap is a
  click, and goes to the program. Two fingers are the browser's.
- **A cut history says so.** At the oldest row the page says
  `Older history is not shown` if older rows were lost: the web monitor left
  them out, or the page's own 100,000 rows are full. With none of the history
  in the page the newest output is the oldest row too, so the page says it
  there, for as long as there is nothing to scroll back to. After a program
  cleared its history there is no older one, and nothing is said.
- **A session that is too large says so.** In its place the page shows
  `This session's screen is too large to show here` and nothing of the
  session (`page/src/too-large.ts`), and what is typed there goes nowhere. The
  words are the web monitor's.
- **It takes no room.** The session keeps its size through all of this.

The page's own xterm.js holds the place. `page/src/reading.ts` puts it right
in two cases: a program that clears its history under a user who is back in
it, and typing over the alternate screen. The monitor library has no command
that scrolls. One that is added is to call its `by(rows)` and `latest()`.

What it does not do yet:

- A new `show` begins at the newest output. So a user who is scrolled back
  loses the place when the session takes another size, for another text size
  too, and when the page falls so far behind the output that the web monitor
  sends the session anew. The protocol does not say which rows of the new picture are those of the old.
- The rows stop when the finger does, and do not glide on.
- What the page says of older history lies over the end of the last rows. With
  none of the history in the page it stays there until the session has a row
  to scroll back to.

### Where there is no session to draw

The page says so in the terminal monitor's words
([#1374](https://github.com/jackgeek/climon2/issues/1374);
`page/src/vacant.ts`), in both layouts, and the header or the strip has no
control text then:

| State | In the session's place |
|---|---|
| The monitor starts | `Connecting to 3 sessions (1 ready)` |
| No sessions | `No sessions to show.` |
| Sessions, and none selected | `No session selected.` |
| A session that is not connected and has no history | `No terminal content is available.`, and under it its status and what is done to reach it again, such as `Disconnected · Reconnecting...` |

With none selected, a list that may lack sessions has a second line,
`Discovery incomplete: <why>`; with one selected the header has it. The
sessions list says the first two and that line too, because it lies over most
of the session's place on a phone, where the page opens on it. There is
nothing to press in that place: the ways to the sessions are beside it.

What it does not do yet: the terminal monitor also says
`Discovery incomplete: some sessions are still starting` once its start has
ended without them. The web monitor does not send that.

### Too little room for a session

With less room than five columns or three rows, whatever took it, the page says
`Terminal too small`, as the terminal monitor does
([#1379](https://github.com/jackgeek/climon2/issues/1379)). It says so once the
room has kept its size for 150 ms, and shows the session again in the same way.

- The web view keeps control of the session, and the program keeps the size it
  had. The page reports no size, so no session is ever given an invalid one.
- Nothing typed, pasted or done with the mouse is sent, and nothing of it is
  kept. The composer keeps its text, and its Insert waits.
- The session does not count as viewed.
- The page's commands, panels and buttons work as before.
- The words lie over all that stands in the session's place, the take control
  screen too. Its button cannot be seen or clicked then, but still works by the
  keyboard, as the take-control key of the terminal monitor does.

The page alone decides it: `room` and `tooSmall` in `page/src/report.ts`, the
words in `page/src/vacant.ts`, and that no input is sent in
`page/src/showing.ts`.

What it does not do yet: a key that goes nowhere does not make the words flash
([#1957](https://github.com/jackgeek/climon2/issues/1957)).

### Reading a session that ended or is not connected

A banner across the top says what the history is of and whether the web
monitor is reconnecting, such as
`Disconnected · Reconnecting... · read-only history`, and the header's control
state reads `Read-only`
([#1372](https://github.com/jackgeek/climon2/issues/1372)). The words are the
web monitor's. The button to the newest row says `↓ End` here and not
`↓ Live`, because nothing of a kept history is live.

What it promises:

- **The user stays where they read.** A session that ends, or whose connection
  is lost, while its user is scrolled back leaves them on the same rows.
- **All of it can be reached.** The history is drawn at the size it has. Where
  that is more than the page has room for, the user pans. The wheel and a
  finger drawn up or down go through the history first and then through the
  rows that do not fit. A finger drawn sideways, or the browser's own sideways
  scrolling, pans across.
- **The keyboard does it too.** The arrow keys, `Page Up`, `Page Down`, `Home`
  and `End` move the user.
- **Nothing is typed into it.** Every other key is the browser's, so a
  selection is copied with the browser's own copy. A mouse drag selects,
  whatever the program had asked of the mouse.
- **Another [text size](#the-size-of-the-text) keeps its cells.** It has as
  many columns and rows as before. A user at the newest row stays there, and
  one who reads back keeps the row at the top and the column at the left.
- **It takes no room.** The banner and the panning change nothing of the size
  that the page reports.
- **It is the same on a phone.** The banner wraps, the history is above the
  status strip, and a sheet that is opened and closed over it leaves the user
  where they were.

`page/src/retained.ts` decides what the banner says and what a key does, and
`page/src/history-pane.ts` draws it.

What it does not do yet: what the page
says of a session of which nothing was kept
([#1374](https://github.com/jackgeek/climon2/issues/1374)).

### The wide layout

The sessions sidebar is on the left, and the header is above the session
([#1341](https://github.com/jackgeek/climon2/issues/1341)). The page has this
layout while it is at least `web.wide_from_px` wide, 700 pixels unless set. A
narrower page has [the phone layout](#the-phone-layout), and so has a phone
that is held on its side
([#2363](https://github.com/jackgeek/climon2/issues/2363)): a touch device
whose screen has a side shorter than 600 pixels, whatever the setting is.

| Part | What it shows and does |
|---|---|
| Sidebar, expanded | A [row](#session-rows-and-their-search) for each session. Its edge is dragged to another width, or moved by `+` and `-` while the sidebar has the keyboard, and by the left and right arrow keys while the edge itself has it. It is at least 160 pixels wide and leaves the session 320, with its frame. |
| Sidebar, collapsed | A circle for each session, in the session's colour, with the letter of its status. A click switches to it. Its hover title and accessible name are the session's label and status in full. |
| Frame | Round the session on all four sides, 8 pixels wide, in the session's colour ([#2511](https://github.com/jackgeek/climon2/issues/2511)). |
| [Annotations drawer](#the-annotations-drawer) | Under the session, while it is open: the session's name and note, to be edited. |
| Header | The selected session's label, status and control state, the key mode, what is wrong, [the links slot](#remote-sessions-and-links), and the toolbar. A button of the toolbar is disabled until the ticket that builds its command. |
| Large sessions list | A [panel](#panels) at the left edge, 900 pixels wide or 85% of a narrower page, with a [search](#session-rows-and-their-search), each session's name, title, machine and status, and the annotations of the highlighted row. |

[Keys](#keys) says how a key reaches its command. These are the commands of
the layout, with their default keys:

| Key | Command |
|---|---|
| `Ctrl+S` | Open sessions drawer: shows the expanded sidebar with the keyboard in it, or collapses it if it has the keyboard already. It never closes it. |
| `Ctrl+G` | Open sessions list. |
| `Ctrl+O` | Hide all drawers: the sidebar and the header, or both back as they were. Only this hides the sidebar. |
| Prefix `Tab`, prefix `Shift+Tab` | Focus next area and Focus previous area: the keyboard leaves the session, and goes round [the areas](#where-the-keyboard-is) back to it. |
| None | Toggle collapsed sessions drawer: collapses the sidebar or expands it. The keyboard stays where it is. |

What `Ctrl+S` does in each state of the sidebar
([#2211](https://github.com/jackgeek/climon2/issues/2211)):

| The sidebar | After `Ctrl+S` |
|---|---|
| Expanded, with the keyboard elsewhere | Expanded, with the keyboard in it. |
| Expanded, with the keyboard in it | Collapsed, and the session has the keyboard. |
| Collapsed, wherever the keyboard is | Expanded, with the keyboard in it. |
| Closed by an earlier version of the page or in the preferences file | Expanded, with the keyboard in it. |
| Hidden with all drawers, whatever it was | The drawers are back and the sidebar is expanded, with the keyboard in it. |

What it promises:

- **One resize for each movement.** The session's room must keep its size for
  150 ms before the page reports it, and while the user holds the sidebar's
  edge it reports none. So a drag, a panel or a window that changes size
  gives the session one new size, when it has settled.
- **No resize for the large list.** It lies over the session, which keeps its
  size underneath.
- **The frame takes nothing from the session and never changes its size.** The
  columns and rows that the page reports are those that fit inside it. For a
  session without a colour, and with no session, the frame has its room and is
  not seen. What stands in the session's place or is said over it lies inside
  the frame. While the connection is lost the frame is grey, and the session
  keeps its colours. The phone layout has none: the band under its strip has
  the colour.
- **A way back.** A sidebar that is closed leaves a button in the header,
  which expands it. Hidden
  drawers leave a strip 24 pixels wide at the left edge, which covers no
  cell of the session.
- **The header folds once.** The links slot and the toolbar go to a second
  row together, at one width, and the headings beside the header grow with
  it. The style sheet alone does this, and no text of a session has a part
  in it: whatever a label or a status says, the header stays as it is. The
  links slot must keep to that when it is filled.
- **On a touch device no button is there twice.** The toolbar leaves out each
  button that the [key row](#the-key-row) has. One that the user takes out of
  the row is in the toolbar. ☰ is at the left of the header
  ([#2386](https://github.com/jackgeek/climon2/issues/2386)), and Commands and
  Keys, which are tabs of the sheet it opens, are not in the toolbar. The toolbar has a button that brings the on-screen keyboard up, and
  the header folds only below 240 pixels beside it, so a phone on its side
  keeps one line of it.
- **The status items are the user's to choose.** See
  [the status items](#the-status-items).
- **The choices are shared.** What the sidebar is, its width and whether the
  drawers are hidden are [web view preferences](#preferences). A choice shows
  at once, before the web monitor answers.
- **A choice that could not be saved holds.** The web view that made it, and
  no other, says `Could not save preferences:` and why in a
  [toast](#toasts).

The sidebar's Collapse button and Toggle collapsed sessions drawer
(`sessions.collapse`) both call `Layout.collapse()` in `page/src/layout.ts`.

Nothing in the page closes the sidebar any more. The preference `sidebar` may
still be `closed`: the value stays valid, and the page shows no sidebar until
the user opens it.

### Where the keyboard is

The keyboard is in the session, or in the page around it
([#1425](https://github.com/jackgeek/climon2/issues/1425)). In the session
every key goes to the session, `Tab` too. Prefix `Tab` and prefix `Shift+Tab`
leave it.

| Layout | The areas, in the order of prefix `Tab` |
|---|---|
| Wide | The session, the sidebar, the header, the annotations drawer |
| Phone | The session, the status strip, and on a touch device the key row |

What it promises:

- **Either key leads from the session to the expanded sidebar** in the wide
  layout, on the selected session's row. A collapsed or closed sidebar
  expands, hidden drawers come back, and both are saved. From there prefix
  `Tab` goes on round the areas and prefix `Shift+Tab` goes back.
- **The annotations drawer opens as the keyboard leaves**, so that `Tab`
  reaches it. It closes when the keyboard is back in the session, once it has
  saved. One that the user opened stays, and so does one with a text that
  could not be saved. Opening and closing it each resize the session.
- **`Tab` and `Shift+Tab` reach every control and wrap.** They never enter the
  session. The sidebar's rows are one stop, in which the arrow keys move, and
  so is the colour picker. A toast is none.
- **`Escape` goes back to the session.** In an annotations drawer that the
  user opened it closes that first, and the keyboard is where it was before.
- **Nothing typed or pasted around the session reaches it.** The one exception
  is the user's own: in the sidebar the prefix twice, and the key after Send
  next key to session, are sent.
- **What has the keyboard is marked.** The control has a ring, and a line over
  the session says `Keys go to the panel · Esc returns to the session`. What
  the page says of something else, such as a paste, takes the line's place.
- **A click on a button leaves the keyboard where it is**, and so does one on
  an empty part of the sidebar, the header or the strip.

`page/src/areas.ts` has the areas and their order, and `whereabouts.ts` says
where the keyboard is and hears `Tab` and `Escape`. `stops.ts` finds what
`Tab` reaches, for a [panel](#panels) too.

What it does not promise: while the page shows a session's history or the
connection is lost, the session takes no `Tab`, and the browser moves the
keyboard on by itself. `Tab` never leads to the browser's own controls from
the page around the session; the browser has keys of its own for that.

### The annotations drawer

The **annotations drawer** is where the wide layout edits a session's
[annotations](../../GLOSSARY.md#annotations): its name, its colour and its note
([#1404](https://github.com/jackgeek/climon2/issues/1404),
[#1405](https://github.com/jackgeek/climon2/issues/1405)). In the phone layout
it is [a sheet](#the-annotations-sheet). The drawer lies under the
session, beside the sidebar, and makes the session shorter. It is no
[panel](#panels): the session stays live and controlled above it, and can be
typed into while the drawer is open.

| Way in, with its default key | Where the keyboard goes |
|---|---|
| Edit annotations, `Ctrl+E`, or a click on the header's label | The name |
| Prefix `Tab` from the session, which [opens it](#where-the-keyboard-is) | The sidebar |
| Rename session, `Ctrl+R` | The name |
| Colour session, `Ctrl+U` | The [colour picker](#the-colour-picker) |
| Edit session note, prefix `N` | The note |

`Escape`, the Close button and Hide all drawers close it. After `Escape` and
Close the keyboard is where it was before the drawer opened.

What it promises:

- **There is no Save button.** A name or a note is saved when the keyboard leaves it
  for another place of the page, and when the drawer closes. Only a field that
  was changed is sent. Leaving the window or hiding the tab saves nothing, and
  the text stays in its field.
- **Revert gives a field its stored text back.** While the field that has the
  keyboard is changed, Revert stands at the right of its caption. Its default
  key is `Ctrl+R`, which is not Rename session while the drawer has the
  keyboard.
- **It names its session**, in that session's colour, and follows the
  selection. Next session, pressed in a field, leaves the keyboard in the same
  field of the next session. A tap on a toast closes the drawer instead.
- **On a row that is not selected it is there for that row alone.** It selects
  nothing, and closes when the keyboard leaves it.
- **A save that fails holds up no switch.** The session above changes at once.
  The drawer stays on the old one, with the text and a line that names the
  field and says why, until the text is saved or reverted. Then it follows.
- **Every command runs from a field.** Any other key is text for the field,
  the take-control key too. A panel that opens over the drawer has the field
  saved first, and gives it the keyboard back.
- **The session is viewed only while the session has the keyboard.** A click
  in the session brings the keyboard there and is used up by that: the program
  hears nothing of it. Losing control of the session changes nothing in the
  drawer.
- **The limits are the session daemon's**: 64 characters for a name and 4,096
  bytes for a note. A key past the limit is ignored, and so is an input
  method's text that does not fit. A paste is cut to the longest start that
  fits, on whole characters. The page says nothing of any of these.
- **Its height is a preference.** The top edge is dragged, or moved with the
  up and down arrow keys. It is at least 180 pixels high and at most half the
  height of the web view, and the session is resized once. Whether it was open
  is not kept.

A change that another web view or a TUI monitor saved shows at once, also in
the place of a text that the user is still editing.

What it does not do yet:

- The web monitor reads nothing more from a web view that waits for a save. A
  session that is selected right after a field was left is asked for once that
  save is answered.

#### Text that is not saved

A name or a note that could not be saved stays in its field, in the drawer and
in [the sheet](#the-annotations-sheet)
([#1407](https://github.com/jackgeek/climon2/issues/1407)). `Not saved` stands
beside its caption until it is saved or reverted.

| What happens | What becomes of the text |
|---|---|
| A save fails | It stays, and a line under the note says why. |
| The connection is lost | It stays and can still be edited. A save that was not answered counts as not saved. |
| The connection is back | It is not sent by itself. It is saved when its field is left or the editor closes. If the session has that same text by then, it counts as saved. |
| Another client changed the field while the connection was lost | The text stays, and Revert gives the other client's. |
| The page was told nothing for ten minutes | It is all that is left of the editor, and is not shown. Once the page is connected, the editor is open on its session again, with the text. |
| The session's annotations cannot be changed, for example because it has ended | It stays and can only be read. A line says why. |
| The session is removed | The same, with `Session no longer exists`. Without unsaved text a drawer follows the selection and a sheet closes. |

- **Closing warns first.** Where the text cannot be saved, the editor stays and
  says `Not saved. Close again discards it`. Closing it once more discards the
  text. The warning goes when the user edits the text, and when it can be saved
  again: closing then saves. Holding `Escape` down closes once.
- **Only the user who closes the editor discards text.** Going to another
  session, a tap on a toast and leaving a drawer that is there for one row
  leave it open with the text.
- **The page does not say that the stored value changed meanwhile.** Leaving
  the field then writes over the other client's text.
- **It is in the page's memory alone.** Leaving or reloading the page discards
  it without a warning. After an upgrade the page
  [waits with its reload](#a-page-that-holds-text-after-an-upgrade).

#### The annotations sheet

In the phone layout the same editor is a sheet over the session, with the name,
the colour and the note under each other
([#1406](https://github.com/jackgeek/climon2/issues/1406)). It is a
[panel](#panels), so nothing beside it can be used.

| Way in | On which session | What has the keyboard then |
|---|---|---|
| `⋯` beside a row of the sessions list | That of the row, which is not selected by it | On a touch device the Close button, so that no on-screen keyboard comes up. Else the name. |
| Edit annotations, `Ctrl+E` | That of the command | The same |
| Rename session, Colour session, Edit session note | That of the command | The field that the command names |

What it promises beside what [the drawer](#the-annotations-drawer) does:

- **Every way out saves.** A tap outside, Close, `Escape` and a tap on a toast
  each send what was changed. The sheet goes once that is saved. If a save
  fails it stays, with the text and why, and the toast's session is selected
  under it.
- **It never resizes the session.** What an on-screen keyboard takes of the page
  while the sheet is open does not count for the session. The session takes the
  size of its room again when the sheet has closed.
- **It grows with the note**, up to 48 pixels below the top of what the
  on-screen keyboard leaves. A tap there closes it. Then the note scrolls. Where
  there is no room for three lines of the note, everything under the heading
  scrolls, and the field that is edited stays in sight.
- **Next, or Enter, in the name** saves it and goes on to the note. A colour is
  chosen by a tap, on 44 pixels for each.
- **Nothing else acts while it is open.** The palette does not open over it, as
  it does over the drawer. Of the commands only Revert field runs.
- **It stays on its session**, whichever is selected meanwhile.

When the page crosses the width threshold the drawer becomes the sheet, or the
sheet the drawer, with its session, its texts and the keyboard where it was.

What it does not do:

- A phone whose keyboard takes longer than 150 ms to go away may have the
  session resized once after the sheet has closed.
- No real phone and no screen reader has a part in its tests.

`annotations-drawer.ts` draws both, and `view.ts` opens the panel for as long as
the editor is on a session. `note-height.ts` has the note grow, and the styles
of the sheet are in `annotations-sheet.css`.

#### The colour picker

The picker shows none and the sixteen colours in two rows. The first holds
none and the colours from black to white, and the second the bright form of
each under it. The name of the colour that the picker is on stands beside its
caption, such as `bright blue`.

| Key, with the keyboard in the picker | What it does |
|---|---|
| Left, Right | Chooses the previous or the next colour of the row, whose ends meet |
| Up, Down | Each chooses the bright form of a colour, or the colour of a bright form. On none they do nothing. |
| Enter, Tab | Goes on to the note |
| Revert field, `Ctrl+R` | Chooses the colour from when the keyboard came to the picker |

A click or a tap on a colour chooses it too, and brings the keyboard to the
picker. What it promises:

- **A colour is saved the moment it is chosen.** The picker is on it at once.
  The drawer's heading and the session's row show it when it is stored.
- **One save at a time.** While one is not answered no other is sent, and then
  only the latest colour that was chosen. So a held arrow key saves the colour
  that it stops on, and few of those before it.
- **A save that fails puts the picker back on the stored colour**, drops one
  that still waits, and says why under the note, such as
  `Colour not saved: Not connected`.
- **A drawer that closes or goes to another session waits for the latest
  colour**, and for nothing after a failure. The line over the session then
  names the session whose colour was not saved.
- **A colour that was changed elsewhere shows at once**, with no message, in
  place of a choice that still waits. Revert chooses that one from then on.
- **While the connection is lost no colour can be chosen.** A choice that was
  not answered is given up, with `Colour not saved` under the note. That goes
  if the session has the colour after the reconnect, when the picker shows what
  is stored.

In `page/src/`, `annotating.ts` decides which session the drawer is on, what is
saved when and what becomes of a text that is not, `annotation-text.ts` holds the limits, and
`drawer-height.ts` the height. `colouring.ts` holds the colour and when it is
saved, and `swatches.ts` the choices, their names and where the arrow keys go.
`annotations-drawer.ts` draws them, with the styles in `annotations.css`.
`colour-picker.ts` draws the picker in any element that it is given.

### Settings shared with the terminal monitor

The web monitor follows five things of `config.toml` that the terminal monitor
follows too ([#1392](https://github.com/jackgeek/climon2/issues/1392)). It
reads them when it starts:

| Setting | In a web view |
|---|---|
| `client.escape_prefix` | The prefix |
| `client.take_control_key` | The key of Take control on the take control screen |
| `tui.keys.mode` | The key mode until the user chooses one. The choice is a [preference](#preferences) and holds from then on, whatever the setting says. |
| `tui.show_key_hints` | Whether the page may name keys as a reminder, as the palette hint does, and whether it shows [the first-run hint](#the-first-run-hint). |
| `monitor.limits`, with `payload.clipboard_kib` | What the web monitor may hold, and the largest [copy](#a-sessions-clipboard-copy) it fetches |

**No other `tui` setting changes a web view.** The web monitor's read of the
file, `WebConfig` of `climon2-core`, checks all of `tui` and keeps those two.
So no code of this crate can come to depend on another. A test of
`climon2-core` goes through the registry of settings and fails when a value
of one gets through, also of a setting that is added later.

### Keys

A key press in a web view runs a command, or goes on to the session or to the
part of the page that has the keyboard. The page decides which, because a
browser must hear during the press whether it may act on the key itself. The
rules are those of
[every monitor](../../docs/for-humans/behaviour/monitor/keys.md#routing-a-key).

The web monitor tells the page two things
(`src/library/keys.rs`):

- [`bindings`](../../docs/for-humans/protocol/web-view/bindings.md): every
  command of the monitor library with its keys. They are the library's
  defaults with the user's `keybindings.toml` over them, and the prefix and
  the take-control key of `config.toml`. The file is read once, when the web
  monitor starts. A change that a web view makes on
  [the key bindings screen](#the-key-bindings-screen) is told to every web
  view.
- [`availability`](../../docs/for-humans/protocol/web-view/availability.md):
  the commands that cannot run now, and why, for this web view and the session
  that it selected.

What it promises:

- **A damaged file refuses no start.** An entry that is not valid is ignored
  and the others hold. The web monitor says the first problem once on its
  terminal, and the page is told it. The log says only that there is one.
- **A key that is a command's is never typed.** The browser does not act on it
  either. That holds too when the command cannot run now, when a panel is
  open and when the command is not built yet. The key then does nothing. Only
  a text field keeps some keys, as the next promise says.
- **A text field keeps the keys that edit its text.** The browser acts on them
  there, and no command runs, although one has the key. Text fields are the
  page's own, such as the composer, a passkey's name and the palette's search.
  The session's terminal is none. The keys are:

  | On | Keys |
  |---|---|
  | Windows and Linux | `Ctrl` with `A`, `C`, `V`, `X`, `Y`, `Z`, `Left`, `Right`, `Home`, `End` or `Delete`, and `Ctrl+Shift+Z` |
  | A Mac | `Ctrl` with `A`, `B`, `D`, `E`, `F`, `H`, `K`, `T` or `Y`, and Option with `Left`, `Right` or `Delete` |

  A Mac undoes, redoes, selects all, cuts, copies and pastes with the command
  key, which is never a command's here. After a prefix the next key is decided
  as anywhere else. A key that is the prefix itself stays the prefix.
- **A prefix waits without end.** The header says so, `Direct · prefix…`, and
  so does the strip of the phone layout. The prefix is dropped when the
  session, what covers it, or control changes, and when the keyboard goes to
  the sidebar or leaves it.
- **A paste runs no command.** After a prefix the session gets the prefix and
  then the text.
- **Ctrl+Break is the session's.** Ctrl and the Pause key, pressed while the
  keyboard is in the session, give its program Ctrl+Break on Windows, once for
  each press ([#2373](https://github.com/jackgeek/climon2/issues/2373)). It is
  no key that a command can have: it works in both key modes, and a prefix
  that waits goes on waiting. Anywhere else it does nothing: in the sidebar, a
  panel, a text field, Snapshot mode and history, and in a session that this
  web view does not control or that is being drawn anew. In a session on macOS
  or Linux it does nothing either. The page knows the key by the three names
  that browsers have for it, `Cancel`, `Pause` and `Attn`. A Mac's keyboard
  and an on-screen keyboard have no such key, and the key row offers none.
- **A letter is the character that the user typed.** So a key keeps its name
  on every keyboard layout.
- **Text that is being composed is no key.** An input method has its keys to
  itself. On a touch device the character after a prefix, or after a modifier
  of [the key row](#the-key-row), is one all the same.

What it does not do:

- The browser and the system keep some keys, such as `Ctrl+W` in a tab. The
  page never hears of them and cannot run a command by them.
- `Ctrl+V` stays the browser's paste, unless the user binds it. After a
  prefix it pastes too.
- On a Mac, Option with a letter types a character, and is that character
  here. A key bound to `Alt` and a letter does not work there.
- While the keyboard is in the sidebar, in a panel or in a text field, a key
  that no command has is that part's. In the Prefixed mode this includes the
  `Ctrl` key of a command without the prefix.
- No command runs by its key while a panel is open, but the palette,
  [the attention jump](#the-attention-jump), and Revert field in
  [the annotations sheet](#the-annotations-sheet).
- A Mac's text fields also move by a line with `Ctrl+N` and `Ctrl+P`, open one
  with `Ctrl+O`, and move by a paragraph with Option and `Up` or `Down`. Those
  stay a command's where one has them: `Ctrl+P` is the palette's.
- A prefix and then a key that no command has does nothing in the sidebar.
  That it says so comes with
  [#1957](https://github.com/jackgeek/climon2/issues/1957).
- The commands of features that are still to come have their keys and do
  nothing. [The command palette](#the-command-palette) says so of each.
- `Exit the monitor` and `Toggle chrome` never run in a web view.

In `page/src/`, `keys.ts` names a key press and says what a terminal sends for
it. `routing.ts` has the library's rules, `router.ts` brings each press and
each paste to them, and `view.ts` runs the commands (`commands`).

### The key bindings screen

The **key bindings screen** shows every command of the monitor library with
its keys, and changes them
([#1395](https://github.com/jackgeek/climon2/issues/1395)). It opens with its
key, `Ctrl+B` unless the user bound another, with the Keys button of the
toolbar, from the palette as Key bindings, and as the Keys tab of the phone's
sheet. In the wide layout it is a dialog in the middle of the page.

There is one set of keys for each climon2 home. The terminal monitor's screen
of the same name changes the same set, and this one works as that one does.

| What the user does | What happens |
|---|---|
| Types in the search | The commands whose names match stay, under the headings of their groups, the closest first. |
| `Enter`, or Change | The next key is captured for the highlighted command. `Escape` captures nothing. |
| `Delete`, or Remove | The command's last key is removed. |
| Reset | The command has its default keys again. |
| Reset all | Every command has, once the user confirms it. |

For each command the screen shows its keys in both key modes and where they
come from. A `*` marks a key that there is something to know of. The line
under the list says what, for the highlighted command: the browser's function
that the key takes the place of, such as Save page for `Ctrl+S`, or why the
key may not arrive. Below that are the prefix and the keys that a browser tab
never passes on to a page. No page can ask a browser which keys these are, so
the page has them from the browsers' documentation (`page/src/browser-keys.ts`).

What it promises:

- **A change is every web view's at once,** and is in `keybindings.toml`. A
  terminal monitor has it when it next starts. Only the entries that changed
  are written, so what another program wrote in the file stays.
- **Another command's key is not taken silently.** The screen names the
  command that has it, and asks. Cancel has the keyboard. It also says when
  that was the command's only key.
- **A key that cannot be bound is refused with the terminal monitor's
  reason,** and the screen waits for another key. `Tab` and `Shift+Tab` move
  between areas and are never a command's.
- **Reset all says whose keys it changes:** those of every web view at once,
  and of every terminal monitor when it next starts.
- **A damaged entry is shown.** What is wrong with the file stands above the
  list. The command of an entry that cannot be used is marked until it is
  changed or reset. No toast says so.
- **A change that cannot be saved holds** in every web view until the web
  monitor restarts. The screen that made it says that it could not be saved,
  and why. The log has a record.

What it does not do:

- On a device that is used by touch the keys can be read and not changed, also
  with a keyboard attached to it.
- A change that a terminal monitor saves is not told to the web monitor, which
  reads the file when it starts.
- The key of Take control is the setting `client.take_control_key`, and the
  prefix is `client.escape_prefix`. The screen changes neither.
- Doing the same change again does not try to save it again. Another change of
  that command does.
- Between the question whether a key may be taken and its answer, another web
  view may give the key to another command. It is then taken from that one.
- A key that the browser or the system keeps cannot be captured. A user who
  gave the browser other keys sees the functions of the usual ones.
- The web view's own commands, such as Compose, have no keys and are not
  listed.

The web monitor judges and saves each change with the library's `Bindings`
(`src/views/binding.rs`, `src/library/keys.rs`). In `page/src/`,
`rebinding.ts` holds what is captured, asked and said, and `keys-panel.ts`
draws it. The styles are in `keys-panel.css`.

### The command palette

The **command palette** lists every command, finds one by its name and runs it
([#1396](https://github.com/jackgeek/climon2/issues/1396)). It opens with its
key, `Ctrl+P` unless the user bound another, with the Commands button of the
toolbar, with [the palette hint](#the-status-items) and as the Commands tab of
the phone's sheet. In the wide layout it is a dialog in the middle of the
page.

Its key opens it from another panel too, also from a text field. The sessions
list and the key bindings turn to it. Any other panel closes first, as by its
Close button, so the composer keeps its text. A confirmation, of a Delete, of
a change to the keys or of a pairing, stays, and the key does nothing there.

It holds the commands of the monitor library in the order of its table, and
then the web view's own: Compose, Select and copy, Smaller font, Larger font,
Toggle screen reader mode and Settings. Those have no key, and no other
monitor has them. Settings is the way to that panel in a narrow window of a
device without touch, where neither the toolbar nor the key row shows
([#2286](https://github.com/jackgeek/climon2/issues/2286)).

What it promises:

- **It ranks as the terminal monitor does.** With a query it lists the
  commands whose names match, the closest first, with the matched letters
  marked. With none, the commands that were run from the palette come first,
  the latest before the others. The page forgets those when it is loaded
  again, and never sends or saves them.
- **A command acts on its own session, or not at all.** A command about a
  session is for the one that was the target when the palette opened: the
  highlighted row while a list of sessions had the keyboard, and otherwise the
  selected session. If that session goes, the command cannot run. It never
  goes to another one. Send prefix and Send next key are for the selected
  session alone.
- **Every command is listed, and one that cannot run says why.** The reason
  stands where its keys would. Enter or a click on it does nothing, and the
  palette stays open. `Exit the monitor` and `Toggle chrome` never run in a
  web view. `Take control` says `Only on the take control screen` while a live
  session is shown.
- **A relay command says where its key acts.** Its key is the links
  dialog's, so the palette names it as `P in the dialog`, and choosing the
  command [opens that dialog](#the-links-dialog) and does nothing to a
  relay.
- **The palette closes before a command runs.** The keyboard is back where it
  was, and the command finds the page as its key would have.
- **A paste is text.** It is put into the field as one line and runs nothing.

A command that turns something on or off may say after its name how that
stands: `Toggle bell (on)`. `stands` in `commands.ts` says it. The search goes
by the name alone.

In `page/src/`, `ranking.ts` has the library's order, `commands.ts` says what
can run, on what and by which keys, and `palette.ts` holds what is listed and
highlighted. `palette-panel.ts` draws it, with the styles in `palette.css`.

### Snapshot mode

[Snapshot mode](../../GLOSSARY.md#restoration-and-presentation) keeps the page
as it is, so that any text on it can be selected with the mouse while the
session runs on
([#1986](https://github.com/jackgeek/climon2/issues/1986)). Two commands
belong to it. Neither has a key unless the user binds one, and
[the palette](#the-command-palette) has both:

| Command | What it does |
|---|---|
| Toggle snapshot mode | Puts a picture of the page over the page: the sidebar, the header, the session and a toast that shows. Run again, it takes the picture away. |
| Copy selection | In the mode, copies the selected text, or all of the picture's text when none is selected, and the mode stays on. Outside it, copies the text that is selected in the session. With none it cannot run, and says `No text selected`. |

The mode ends when the user types a key for the session, pastes, or runs
another command, which then does what it always does. It ends too when the
page shows another session, when the window changes its size, when the session
ends or its link is lost, and when another web view or client takes the
session.

What it promises:

- **The picture does not change.** Nothing that a session or the web monitor
  sends after the mode was turned on is in it, or in a copy of it.
- **It holds what is seen.** A text that the page cuts, hides, or has for a
  screen reader alone is not in it.
- **No mouse reaches the program.** What lies beneath the picture takes no
  press, no key and no wheel. On a touch device ☰ stays in use, for the
  commands.
- **The page says that the mode is on.** The control text reads `Snapshot`.
  Where that text is not whole, as with the header hidden, a notice says it.
- **The session is not viewed** ([When a session is
  viewed](#when-a-session-is-viewed)), so its attention still comes.
- **A toast waits for the mode to end**, but for an
  [announcement](#announcements), which shows over the picture at once. So
  does [the lost-connection bar](#a-lost-connection), and the mode stays on
  under it.
- **A copy is what is shown, as plain text.** Each row of the session is one
  line. In the mode a row is one line also where a longer line wrapped.
  Outside it, rows that the terminal wrapped are one line. A cell that the
  program concealed is a space, and characters that draw nothing are left out.
- **Outside the mode, a copy holds only what the user selected.** When the
  session has written something else in those cells the selection ends, and
  nothing is copied.
- **The user's own act copies.** The clipboard is written by the command, or
  by the browser's own Copy on the picture, which gives the same text. A
  selection alone writes nothing. The page says `Copied 12 characters`, or
  `The browser did not allow the copy`, and then the text stays selected.
- **The browser's own right-click menu stays.**
- **Nothing of the picture outlives the page's content.** It goes with
  [the emptied page](#emptying-the-page) and when the browser is signed out.

What it does not promise:

- The picture is out of date from the moment it is taken, and says so only by
  `Snapshot`. The page shows nothing of what the session does meanwhile.
- A selection is not ended when a cell is written again with the same text.
- A copy may hold text of a session or a relay, which are
  [untrusted](../../docs/for-humans/threat-model.md#copies-of-selected-text-from-a-web-view).
  Pasting it is the user's own act.
- The blinking cursor and other movement are not in the picture.
- An input method or a dead key that begins a character ends the mode with
  its first key, and that one character may arrive as its plain key.
- A program that was told of a pressed mouse button as the mode was turned on
  is not told that it came up.
- A touch device selects by its own means, which no test has tried.

In `page/src/`, `frozen.ts` says whether the mode is on and what ends it.
`snapshot-mode.ts` puts the picture there and makes the page beneath it inert,
`picture.ts` draws it, with the styles in `picture.css`, and `picture-text.ts`
says which text is seen and how it is copied. `marked.ts` holds the selection
outside the mode, and `gives` in `clipboard.ts` writes a copy.

A later part of the page that shows something joins `PARTS` in
`snapshot-mode.ts`. A later command that is to leave the mode on joins `KEEPS`
in `frozen.ts`.

### The attention jump

One key goes to the newest session that needs attention
([#1397](https://github.com/jackgeek/climon2/issues/1397)): `Ctrl+F`, unless
the user bound another. The palette has it too, as
`Jump to session needing attention`, which is the way to it on a phone.

What it promises:

- **It goes to the newest there is at that moment.** The page asks the web
  monitor ([`attention_jump`](../../docs/for-humans/protocol/web-view/attention-jump.md)),
  whose monitor library chooses as it does for the terminal monitor. The page
  does not judge by what it was told before.
- **It works from anywhere.** Under a panel its key acts as over the session.
  Every panel closes, a confirmation is cancelled, and the session has the
  keyboard. The composer keeps its text, and a changed name or note is saved as
  the annotations drawer closes.
- **With none it changes nothing.** The page says `No sessions need attention`
  for three seconds, over an open panel too. So it closes nothing before the
  web monitor has answered.
- **It is a choice.** The session is taken from whoever shows it, its attention
  is acknowledged once it is viewed, and a page that the user opens later goes
  there.

What it does not do:

- While the dialog of a pairing is open its key does nothing, as in the
  terminal monitor while it pairs a relay.
- In a text field on a Mac, `Ctrl+F` moves the cursor. The key acts there
  after the prefix in the Prefixed mode, and from the palette in either.
- While the connection is lost it asks for nothing, also not later. The bar
  flashes.

In `page/src/`, `jump.ts` has what waits for an answer, and `view.ts` closes
the panels, as it does for a tap on a toast. In `src/`,
`library/jumping.rs` asks the library.

### The page's title

The title is `🔗 climon2 (2)` while two connected sessions need attention, and
`🔗 climon2` while none do, as the terminal monitor's is
([#1397](https://github.com/jackgeek/climon2/issues/1397); `page/src/title.ts`).
The web monitor counts them, those of other machines and the one that is shown
among them. No name, title or other text of a session is ever in it. The
pairing page and an emptied page have no count. While the connection is lost
the title keeps the last count, as the page keeps the last list, until the page
is emptied.

### The phone layout

The session is at the top, and everything the user touches is under it
([#1343](https://github.com/jackgeek/climon2/issues/1343)). Typing goes
straight to the session.

| Part | What it shows and does |
|---|---|
| Status strip | At the bottom, under the key row. The [status items](#the-status-items): unless set, the selected session's label and status, and its control state unless that is `Controlling`. Under them is a band of the session's colour. A tap on the label opens the sessions list, as ☰ does. A swipe to the left selects the next session in the list's order, and one to the right the previous one, round both ends. |
| [Key row](#the-key-row) | Only on a **touch device**: one whose first pointer is a finger and that has no hover, which is what the browser says. It is directly under the session, in the wide layout too. It holds the keys that an on-screen keyboard lacks, and the buttons of what a finger needs most. |
| Sheet | A panel at the bottom of the page, over the session. Its tabs are Sessions, Commands and Keys. Sessions is the searchable list, with the search at the bottom. |

The key row is not at the very bottom of a phone, because a finger that goes
sideways there is taken for a gesture of the system's
([#2360](https://github.com/jackgeek/climon2/issues/2360)).

☰, the button that opens the sheet, is at the left end of the strip, where it
is always in sight ([#2386](https://github.com/jackgeek/climon2/issues/2386)).
The key row goes sideways and would take it along. With a key row the strip has
at its right end a button that brings the on-screen keyboard up.

What it promises:

- **The width alone chooses the layout.** Crossing the threshold keeps the
  session, the open tab, the search and the highlight. The phone layout
  neither uses nor changes what is saved of the wide one, and `Ctrl+O`, which
  hides the drawers there, does nothing here.
- **The sheet closes as every [panel](#panels) does**: by a tap outside, its
  Close button or `Escape`.
- **The on-screen keyboard comes up only when asked for.** On a touch device,
  opening or closing the sheet and choosing a session leave the keyboard
  focus on something that takes no text, also in the sidebar of the wide
  layout, as on a tablet. A tap on the session, on a field or on the strip's
  keyboard button brings the keyboard up. The button gives the focus to
  another field first: an iPhone shows no keyboard for one that gets it
  straight back ([#2582](https://github.com/jackgeek/climon2/issues/2582)).
  On any other device
  the search has the keyboard at once, and the session has it again when the
  sheet closes.
- **A row says what is wrong with its session.** In the sessions list what is
  wrong, such as a Delete that failed, stands in the place of the title on the
  row's second line, so every row keeps its height. Of a session that is not
  selected the page knows only that a Delete failed. The strip shows no error,
  unless `web.strip.items` has `error`. The rows of the wide layout do not say
  it, because its header does.
- **The session has the room that is really there.** The page reads from the
  browser's visual viewport how much the on-screen keyboard covers. The
  session gets one new size when the movement has settled, and none for a
  sheet.
- **The key row stays whole above the on-screen keyboard.** Safari on an
  iPhone on its side leaves less than the key row and the strip need
  ([#2559](https://github.com/jackgeek/climon2/issues/2559)). While that is so
  the strip gives way, and the key row is directly above the keyboard. Where
  not even the row fits, it has all the room there is. The strip comes back as
  soon as there is room for both, and it stays while it has the keyboard focus.
  The session gets no size for any of this. A low window without a keyboard
  keeps the strip.
- **The keyboard does not cover the page once an iPhone has been turned**
  ([#2545](https://github.com/jackgeek/climon2/issues/2545)). In a web app of
  the Home Screen, iOS 27.3 then counts only the bar above the keyboard, until
  the user leaves the app and comes back
  ([WebKit bug 259902](https://bugs.webkit.org/show_bug.cgi?id=259902)). A
  reload does not end that, so a page cannot know whether the phone was turned
  before it. Whenever only the bar is counted, the page takes the height that
  the keyboard had when iOS last counted it, for each side of the phone. Where
  iOS never did since the page was loaded, the page has an estimate that is a
  little high. Two limits: a keyboard that has another height by then, such as
  that of the emoji, leaves a gap or covers a part, and with a keyboard that
  is not on the screen there is a gap until the user presses a key that only
  such a keyboard has, as an arrow key or Tab.

- **A phone's page is not zoomed by accident.** Two fingers, a double tap and
  a field that takes the keyboard zoom nothing, unless the user turned on
  **Zoom on a phone** in the tab This browser of [Settings](#settings), the
  preference `phone_zoom`. A change of it holds at once. No field has a text
  so small that a phone zooms in on it by itself. A phone is a touch
  device with the phone layout, upright or on its side. A tablet and a device with a mouse zoom as
  they always do. A finger that goes to the side past the end of the page
  leads to no other page in the browser's history.

What it does not promise: a swipe from the very edge of the screen is the
browser's or the system's, and may still go back a page. No real phone is
tested.

What the page decides is in `page/src/`: `layout.ts` which parts show and
where the keyboard goes, `swipe.ts` what counts as a swipe, and
`uncovered.ts` what an on-screen keyboard leaves and whether the strip gives way, `turned.ts` what the keyboard of a turned iPhone covers, and `zoom.ts` which device is a phone and who may zoom.
`strip.ts` draws the strip.
The styles are in `phone.css`, and those of the rows in `rows.css`.

What it does not do yet:

- Each row's `⋯` opens [the annotations sheet](#the-annotations-sheet) and
  offers nothing else.
- A second swipe before the web monitor has answered the first starts from the
  same session, and so selects the same one again.

### The key row

The **key row** is one row of keys and buttons under the session of a touch
device ([#1393](https://github.com/jackgeek/climon2/issues/1393)). The
preference [`key_row`](../../docs/for-humans/behaviour/web-monitor/preferences.md#the-key-row)
names them, in their order, and a change shows at once in every open web view.
Where the row is wider than the page it goes sideways under a finger.

| Taps on `Ctrl`, `Alt` or `Shift` | The modifier is | Its key has |
|---|---|---|
| One | **Armed**: down for the next key | A ring, and the name `Ctrl, armed` |
| Two | **Locked**: down for every key after it | A filled ground with a bar, and the name `Ctrl, locked` |
| Three | Released | Neither |

What it promises:

- **A key of the row is a pressed key.** It goes through the same
  [routing](#keys): it can be a command's, follow a prefix, and is read by the
  terminal in the modes that the program set. It goes to the session, or to
  the sidebar while that has the keyboard.
- **A modifier joins the next key wherever that comes from**: the row, an
  on-screen keyboard or a keyboard. An on-screen keyboard that composes whole
  words has its first character taken as the key at once.
- **A held key repeats**, if it is an arrow, `Delete`, `PgUp` or `PgDn`
  ([#2256](https://github.com/jackgeek/climon2/issues/2256)). It is pressed
  when a finger has been on it for 400 ms, and then again every 50 ms, which
  are Android's own numbers for a held key. The [routing](#keys) takes the
  repeats as a keyboard's: a command runs once, and a key for the session is
  typed again. What is armed joins every press of the hold and is released
  after it.
- **A held key stops at once** when the finger lifts, leaves the key or
  begins to scroll the row, when the row goes or changes, when the session,
  what covers it or control changes, and when the connection is lost.
- **A swipe that begins on a key presses nothing.** A tap is therefore sent
  as the finger lifts. A finger that rests on a repeating key for 400 ms
  before it swipes has held it.
- **A long press opens no menu** and selects no text.
- **The row itself has the keyboard after a panel closes**, so no on-screen
  keyboard comes up, and the session counts as viewed. `Tab` goes on to the
  row's first key.
- **A tap moves no keyboard.** The session keeps the keyboard focus if it has
  it, so an on-screen keyboard stays up, and one that is down stays down.
- **The prefix key takes no modifier.** What is armed waits for the key after
  the prefix.
- **An armed modifier is dropped when a waiting prefix is**: when the session,
  what covers it or control changes. A locked one stays, and both go with the
  row, as when the device gets a mouse.
- **Several characters at once are no key**, such as a swiped word. They are
  typed as they are, and what was armed is released.
- **A screen reader hears when a modifier lets go**, in a polite status
  message such as `Ctrl and Alt released`
  ([#2257](https://github.com/jackgeek/climon2/issues/2257)). One message
  names all that one key released, or that were dropped, a locked one that
  went with the row included. It is not shown and moves no keyboard focus. A
  tap that releases a modifier is not told: the key's name says it.
- **`Ctrl` takes a capital as its letter**, because an on-screen keyboard may
  begin with one by itself. `Ctrl+Shift` needs the row's `Shift`.
- **While the connection is lost** a key goes nowhere, and the
  lost-connection bar flashes.

What it does not do:

- The other keys of the row do not repeat. One that is held for long may press
  nothing at all, because a browser may make no click of a long press.
- `Ctrl` or `Alt` with a character that no US keyboard has sends nothing.
- `Ctrl+Alt` and a key sends nothing in a browser on Windows, where the two
  are AltGr.
- An on-screen keyboard that ignores that its text was taken while it was
  composed may send that character again. No real one is tested.

In `page/src/`, `modifiers.ts` has the states, `chords.ts` makes the presses,
`hold.ts` says when a held key is pressed, and `key-row.ts` draws the row.

### The key row's editor

The tab Key row of [Settings](#settings) changes which keys and buttons the
row has, and their order
([#1394](https://github.com/jackgeek/climon2/issues/1394)). It shows the row in
cells of one size and, under them, the keys that are not in the row. Each
change is saved at once as the preference `key_row`, and shows at once in every
open web view.

| To | Tap or press | Drag | Buttons |
|---|---|---|---|
| Move a key | The key, then the one whose place it takes | Along the row | Move left, Move right |
| Take a key out | | Down to those that are not in the row | Take out of the row |
| Add a key | The key, then the one it goes before | Up into the row | Add to the row |
| Have the default row back | | | Reset key row |

What it promises:

- **Settings moves and never leaves**, by no way. The web monitor refuses a row
  without it too, and puts it back when the file lacks it.
- **☰ is no button of the row.** It is in the title bar
  ([#2386](https://github.com/jackgeek/climon2/issues/2386)). A saved row that
  names it is loaded without it.
- **There is no Paste key**, in the row or to add. Text is pasted through the
  [composer](#the-composer).
- **An added key goes before Settings** where that is the last of the row, and
  else to the end. It stays picked, so that the buttons can move it.
- **The keyboard does all of it.** Each of the two groups is one stop for
  `Tab`, in which the arrow keys, `Home` and `End` go from key to key. From a
  picked key of the row, `Tab` leads on to what can be done with it.
- **One line says what was picked and where it is now**, and a screen reader is
  told it: `Esc is 3 of 21 in the row.`
- **A drag begins 8 pixels from where the pointer went down**, so a tap may
  slip. The key stays where it is seen when it is let go. If another web view
  changes the row meanwhile, the key falls back.

What it does not do:

- The editor has Full screen in every browser, because the row is shared. A
  browser that has no full screen for a page shows no such button in its row.
- A finger on a key drags that key, and so does not scroll the tab. Beside the
  keys it does.
- Two web views that change the row at the same moment do not have their
  changes joined: the last one is the row.
- A change that is made while the connection is lost is not saved. The page
  shows it until it connects again, as with every preference.
- A name that this release does not know is gone from the file once the row is
  changed here.
- It has not been tried on a real phone or with a screen reader.

In `page/src/`, `row-editing.ts` decides what each act makes of the row, and
`row-editor.ts` draws the editor, with the faces that `key-row.ts` gives the
keys. The names are written in the page too. A test holds them to
`climon2-core/key-row-names.json`, which is generated from the registry.

### The size of the text

Two buttons, Smaller font and Larger font, change the size of the session's
text by one pixel, from 6 to 40 CSS pixels
([#1349](https://github.com/jackgeek/climon2/issues/1349)). No other text of the page
changes.

- **Each layout has its own size**: 13 pixels in the wide layout and 12 in the
  phone layout, unless changed. The two are
  [web view preferences](#preferences), so every open web view in the same
  layout changes at once, and a reload keeps them.
- **The buttons** are in the toolbar of the wide layout, and in the key row of
  a touch device before Settings. The key row has only those that the
  preference `key_row` names. `Tab` reaches both, and `Enter` or the space bar
  presses them. After a click or a tap the session keeps the keyboard.
- **At 6 and at 40 pixels** the button that would go further is paler and
  does nothing. It can still have the keyboard, so nobody who presses it is
  thrown off it.
- **The session is resized once.** Another size of the text gives the session
  room for another number of cells. The page reports it when it has settled,
  as for [any change of the room](#the-wide-layout), so several presses in a
  row are one change. Only the web view that holds the session resizes it.

`page/src/layout.ts` decides the size. `Reading.keeps` in `page/src/reading.ts`
keeps the user on their rows, because xterm.js holds the place in pixels of the
old size until it next scrolls.

What it does not do yet:

- A narrow window without a touch screen has no key row, and so no button for
  the size. [The palette](#the-command-palette) has the commands for it.

### Full screen

A button, `Full screen`, has the page fill the screen, and leaves full screen
again ([#1934](https://github.com/jackgeek/climon2/issues/1934)). A screen
reader is told whether it is pressed, and its icon shows what a press does.

- **Where it is.** In the toolbar of the wide layout, and in the key row of a
  touch device just before Settings, unless the user
  [moved it or took it out](#the-key-rows-editor)
  ([#1394](https://github.com/jackgeek/climon2/issues/1394)).
- **Only a press enters full screen.** The page never does so by itself.
- **`Escape` goes to the session where the browser allows it.** A browser with
  a keyboard lock, such as Chrome and Edge, is asked for `Escape` while the
  page fills the screen. The session or an open panel then gets it, and
  holding it leaves full screen. The lock ends with full screen. Every other
  browser, and one that refuses the lock, leaves by `Escape`, and nothing on
  the page gets that press
  ([#2211](https://github.com/jackgeek/climon2/issues/2211)).
- **The page says how to leave**, for three seconds as it fills the screen and
  once it is known whether the browser gave the lock: `Hold Escape to leave
  full screen` or `Press Escape to leave full screen`. A touch device may have
  no `Escape`, so there it says `Press the Full screen button again to leave
  full screen`. The line goes as the page leaves full screen.
- **The browser's own way out always works**, and the button follows. Holding
  `Escape` is the browser's, and no page can take it.
- **Everything is in it**: panels, the lost-connection bar and what the page
  says. The whole document fills the screen, not a part of it.
- **The session is resized once** each way, as for
  [any change of the room](#the-wide-layout).
- **A browser with no full screen for a page has no button.** Safari on an
  iPhone is one. The page asks the browser and knows none by its name.
- **A browser that refuses changes nothing**, and the page says nothing of it.

`page/src/full-screen.ts` does all of this.

What it does not do yet:

- A narrow window without a touch screen has no key row, and so no button. The
  browser's own full screen, often `F11`, is there on most such devices.

### The status items

The header and the strip each show a list of **status items**
([#1347](https://github.com/jackgeek/climon2/issues/1347)). `web.header.items`
and `web.strip.items` choose them, and
[the guide](../../docs/for-humans/guide/configuration.md#the-items-of-the-web-view)
gives the defaults and what each setting does. The page has them from `setup`,
so a change takes effect when the web monitor starts again.

A row that is too narrow for its items gives way in this order:

1. The label is cut with `…`, down to 64 pixels, wherever it is in the list.
   It is cut at its end, so the title goes before the name.
2. In the header's default list, what is wrong is cut, down to 64 pixels too.
3. Items are dropped from the end of the list, one at a time, until the rest
   fit. The label takes the room that they leave. The first item stays even
   alone, cut to the row.

An item with a width of its own is never cut to make room for another. A blank
one keeps its room if it has a width, and takes none otherwise.

The buttons are outside the lists, so an empty list leaves the ways to the
sessions and the commands. [The bar for a lost connection](#a-lost-connection)
is outside the lists too, and so is [the cue of a pending prefix](#keys).

`header.ts` decides what each item says, `fit.ts` which have room and how much,
and `items.ts` draws them. The status is a pill in the colours of the
[rows](#session-rows-and-their-search), from `colours.ts`. `palette_hint`
names the first key of [the command palette](#the-command-palette), such as
`Ctrl+P: Commands`, and a click on it opens the palette. It is blank when the
palette has no key, and with `tui.show_key_hints = false`.

What it does not do yet:

- In the header [the links slot](#remote-sessions-and-links) stays beside the
  toolbar, with which it folds, so the list decides only whether it shows and
  not its place or width. On the strip `links` is an item like the others.

### Panels

A **panel** is a part of the page that opens over the session. Every panel
there is now is **modal**: while it is open, nothing else on the page can be
used ([#1344](https://github.com/jackgeek/climon2/issues/1344)). The **scrim**
is the dark layer over the rest of the page meanwhile.

| Layout | Where a panel is |
|---|---|
| Wide | The sessions list is docked to the left edge, and [Settings](#settings) to the right one. Any other panel is a dialog in the middle of the page. |
| Phone | A sheet at the bottom of the page. |

What it promises:

- **Every panel closes the same way.** Its one Close button, at its top right,
  `Escape` and a tap or click outside it each close the panel on top and do
  nothing else. No click, turn of the wheel or key of it reaches the session,
  a row or a button.
- **A key that is held down does one thing.** A keyboard repeats a held key.
  The repeats of the key that opened or closed a panel go nowhere.
- **An input method keeps its keys.** An `Escape` that ends a composition
  does not close the panel.
- **The keyboard stays in the panel.** `Tab` and `Shift+Tab` reach every
  control in it and go round either end.
- **The keyboard goes back to where it was** when the panel closes. If that is
  gone, it goes to the panel underneath, or to the session. On a touch device
  it never goes to something that takes text, because that would bring the
  on-screen keyboard up.
- **A panel stays open when the layout changes.**

A panel can lie over another. The one underneath is then under the scrim and
cannot be used, and closing the one on top leaves it as it was. Three panels
open over another. [The annotations sheet](#the-annotations-sheet) opens over
the sessions list. The confirmation of [Delete](#deleting-a-session) has a
Cancel that abandons it. The Cancel of [the composer](#the-composer) keeps
its text. The dialog of
[a pairing of another browser](#paired-browsers-in-settings) opens over
whatever is open, and closing it, in any of the ways above, cancels the
pairing.

In `page/src/`, `panels.ts` holds which panels are open, `modal.ts` what is
true of every open panel, and `spot.ts` what gets the keyboard back.
`sheet.ts` draws the panels, and its head says how to add one. The styles are
in `panels.css`.

### Deleting a session

`Del` on a highlighted session in the sidebar or in the sessions list asks to
delete it ([#1373](https://github.com/jackgeek/climon2/issues/1373)). In the
search field `Del` edits the search while text is selected or follows the
cursor, and asks to delete otherwise.

Nothing happens before the user confirms it. The confirmation names the
session, its machine and its status. Its button says what will happen:
`Terminate and remove`, or `Remove` for a session that ended or no longer
exists. Cancel comes first and has the keyboard. Left and Right go between the
two.

What it promises:

- **It deletes the session it names,** however the list is reordered while it
  is open.
- **It does what it said, or nothing.** The request carries what the
  confirmation offered. The web monitor compares that with what the session
  offers as it begins the Delete, and refuses it when they differ. The user
  is told `Not deleted: the session has changed`.
- **It is asked for once.** Holding a key down, or pressing it again, asks for
  nothing more. While the connection is lost nothing can be confirmed, and
  nothing is sent again on the next connection.
- **It closes by itself** when its session is gone or somebody else deletes
  it.
- **No other session is taken.** Each web view that had the session selected
  comes to the one that takes its place in the list, with the take control
  screen. The kept history of the deleted session goes, and a page that is
  opened later does not go back to it.

The row stays, as `Terminating` or `Removing`, until the session is known to be
gone. When a session could not be ended, its row stays and the header says
why while that session is selected.

What it does not do yet:

- Without a keyboard, [the palette](#the-command-palette) is the only way to
  it. A row's `⋯` in the phone layout has no Delete.

In `page/src/`, `delete.ts` decides what the confirmation shows and asks for,
and `delete-panel.ts` draws it. `src/library/deleting.rs` compares the offer
and begins the Delete.

### The composer

The **composer** is a [panel](#panels) for text of several lines: a careful
command, or a text to look at before a program gets it ([#1398](https://github.com/jackgeek/climon2/issues/1398)). The Compose button of the
toolbar opens it, and on a touch device that of the key row. Its field has the
keyboard as it opens, the on-screen one of a touch device too.

| Control | What it does |
|---|---|
| The field | Takes text. `Enter` begins a new line, and `Tab` goes to the next control. |
| Insert | Pastes the text into the session, empties the field and closes the composer. With no text it only closes it. |
| Cancel | Closes the composer and keeps what is in the field for the next time, as Close, `Escape` and a tap outside do. |
| Back and Forward | Go through what was inserted into this session before, and past the newest back to the draft. |

What it promises:

- **Insert presses no Enter.** The text goes as one paste, the way every paste
  does, with the same limit of 1 MiB. Line ends after its last character are
  left out. Line ends within the text stay. A program that did not ask for its
  pastes to be marked reads each of those as an `Enter`, as with any paste.
- **A text that was not sent stays in the field**, and the page says why.
- **The draft is the page's.** A text begun over one session can be inserted
  into another.
- **Earlier inserts are each session's own**: its 50 newest, each text once.
  Changing one in the field changes neither the draft nor what is remembered
  of the insert.
- **The text is in the page's memory alone.** It is in no storage of the
  browser and in no log, and only Insert sends it. A reload ends it, and so
  do leaving the page and a browser that is signed out. After an upgrade a page
  with text that was not inserted
  [waits with its reload](#a-page-that-holds-text-after-an-upgrade).
- **A lost connection takes nothing.** The composer opens, closes and is
  written in as before. Insert is disabled until the web view is connected
  and its session is live on the page, and a line under the field says so.
  Nothing is inserted by itself on the next connection. When
  [the page is emptied](#emptying-the-page) after ten minutes the composer
  closes. Its text is there again when the page is connected.

What it does not defend:

- A paste that the web monitor refused, or that was on its way when the
  connection was lost, has left the field. It is the first text that Back
  gives.

In `page/src/`, `composer.ts` holds the draft and the earlier inserts, and
`compose-panel.ts` draws them.

What it does not do yet:

- A narrow window without a touch screen has no button for it.
  [The palette](#the-command-palette) has the command.

### The copy panel

The **copy panel** is a [panel](#panels) with the session's screen and history
as plain text, to read, select and copy
([#1380](https://github.com/jackgeek/climon2/issues/1380)). The Select and copy
button of the toolbar opens it, and on a touch device that of the key row. It
opens at the end, with the keyboard in the text.

| Control | What it does |
|---|---|
| The text | Can be read and selected and not changed. A line that wrapped over several rows is one line. |
| Strip decorations | Shows and copies a blank for each character that programs draw frames with (U+2500 to U+25FF), and none at the end of a line. It is the preference `strip_decorations`, which every web view shares. |
| Rectangle selection | Shows the rows as cells, of which a rectangle can be marked. A mouse drags from corner to corner. A finger taps two opposite corners, and drawn over the cells it scrolls them. The arrow keys, `Home`, `End`, `PageUp` and `PageDown` move a cell, and mark with `Shift`. The panel says how many rows and columns are marked. |
| Refresh | Takes a new snapshot. The old one stays until the new one is there. |
| Copy | Copies the marked rectangle, or what is selected, or all of the text when nothing is, and closes the panel. Each row of a rectangle loses the blanks at its end. |

What it promises:

- **The text is a snapshot** that the monitor library takes, and not what the
  terminal on the page drew. It says so when older history is not in it. It is
  `web.limits.show_bytes` at most, and one at a time goes to each web view.
- **A refusal has its reason**: no memory for it, a screen that is over the
  limit, or a session that this page does not show. What the panel had stays.
- **Only what the page may see.** A page gets a snapshot of the session that it
  shows, live or as its history. When another web view takes the session, no
  more of a snapshot is sent, and the panel is emptied.
- **The text goes to the clipboard when the user copies it**, and at no other
  time. It is in no storage of the browser and in no log.
- **A lost connection takes nothing.** What the panel holds can be copied, and
  Refresh works again once the page is connected. It is gone when the panel
  closes, when [the page is emptied](#emptying-the-page), and when the browser
  is signed out.

What it does not defend:

- Another program on the user's device may read the clipboard.
- What was on a session's screen when the web monitor connected to it has a
  line for each row, also where a line wrapped. The session daemon does not
  say which rows those are.
- A row that carries more than 8,192 bytes, for its many marks, has two or
  more rows in the panel's cells.

**Memory.** A snapshot is counted by the monitor library
(`climon2-monitor`'s `Snapshot`) in `monitor.limits.memory.total_bytes`, from
when it is taken until its last part went. So it is not in what a web view
reserves as it connects, and is refused where there is no room.

`src/library/copying.rs` says who gets a snapshot, `src/showing/copied.rs`
holds it for the web view, `src/snapshot.rs` cuts it into parts and
`src/views/copying.rs` sends them. In `page/src/`, `snapshot.ts` collects the
parts, `copying.ts` holds what the panel has, `plain-text.ts` and `marks.ts`
make the text and the rectangle, and `copy-panel.ts` and `copy-grid.ts` draw
them.

What it does not do yet:

- A narrow window without a touch screen has no button for it.
  [The palette](#the-command-palette) has the command.
- A screen reader is told how many cells are marked, and not what is in them.
  It reads the same text as lines with Rectangle selection off.

### Screen reader mode

A screen reader does not find a session's text in what the terminal draws.
The page gives it two ways to read a session at its user's own pace: the
[copy panel](#the-copy-panel), and with **Screen reader mode** a list of the
rows on the screen
([#1426](https://github.com/jackgeek/climon2/issues/1426)). The command
`Toggle screen reader mode` of [the palette](#the-command-palette) and a
switch in the tab This browser of [Settings](#settings) turn the mode on and
off. It is off at first, and is a [preference](#preferences) that every web
view shares.

What it promises:

- **With the mode on, the rows on the screen are a list**, called
  `Rows on the screen`, with an item for each row and in it the row's text.
  Each item lies over its row as it is drawn, is not seen, and takes no press
  from the session. The rows are those in sight, also where the user has
  scrolled back or reads a session's history.
- **With the mode off there is no list**, and nothing listens for it to the
  terminal.
- **New output is never spoken**, with the mode on or off. The list is no
  region that speaks by itself, and no such region of the page is given a
  session's text. xterm.js's own screen reader mode, which writes new output
  into one, stays off.
- **Of the terminal a screen reader finds the text field and that list alone.**
- **A program that redraws without end costs a fixed amount.** The rows are
  read once a second at most, the screen and no more, and only a row whose
  text differs is changed.
- **There is no list where no session is drawn**: while the session is shown
  elsewhere, is too large, or has nothing to show.
- **The session's text field describes the ways**: how to open the commands,
  what `Select and copy` and `Toggle screen reader mode` do there, and how to
  leave the session, by the keys as they are bound and in the key mode that
  holds.

What it does not promise:

- No screen reader has been tried with it, on a computer or on a phone.
- The rows may be up to a second behind the screen.
- A full-screen program is read as rows of text. What it means by a colour, a
  frame or a place is not told.
- The list holds the rows in sight. Older ones are in the copy panel, or are
  scrolled to.
- Turning the mode on is not announced. The switch says how it stands, and so
  does the field's description, which a screen reader reads as the keyboard
  comes back to the session.

`page/src/reader-rows.ts` says which rows are given, when, and what the field
says. `page/src/screen-reader.ts` draws them, and `switches.ts` the switch.

### What the page is for assistive technology

The page aims at WCAG 2.2 level AA in every panel and state, in both layouts
and on the pages before and after the web view
([#1427](https://github.com/jackgeek/climon2/issues/1427), as
[#1141](https://github.com/jackgeek/climon2/issues/1141) decided). What a
session draws is outside that aim. A phone does not zoom the web view unless
its user has it do so: that is the one named departure.

What it promises:

- **Every control has a name and a role**, and what is written on a control
  is in its name, so that who speaks to the computer can say what they see.
- **No state is told by its colour alone.** The highlighted row of a list has
  a bar at its start. A toast says whether its session `Needs attention`,
  `Failed` or `Succeeded`.
- **A dialog has the keyboard for as long as it is open.** It takes the
  keyboard as it opens, keeps `Tab` inside, and hides the rest of the page
  from the keyboard, the pointer and assistive technology. As it closes the
  keyboard goes back to where it was or to the session, and on a touch device
  to the key row. The bar of a lost connection and a toast lie over a dialog
  and stay in use. In the wide layout the annotations are no dialog.
- **A screen reader is told each of these once**, when it is done with what it
  is saying:

  | What happens | What is said |
  |---|---|
  | Another session is shown | Its name and title, and its machine on a line of its own |
  | Control of it settles on something new | `Controlling` or `Not controlling` |
  | The user scrolls back in its history | `History`, and `Controlling` as they come back |
  | The user chooses the other key mode in this web view | `Direct mode` or `Prefixed mode` |
  | A prefix waits for its key | `Prefix. Waiting for its key` |
  | A modifier of the key row lets go | `Ctrl released` |
  | Something is thrown away while the connection is lost | `Not sent: the connection is lost`, once for as long as the bar flashes |
  | The connection is back | `Reconnected` |

  Toasts, the bar of a lost connection and a text that is copied say
  themselves. Only a toast that needs attention, an
  [announcement](#announcements) and the bar interrupt.
- **Nothing else speaks by itself**: no output of a session, no title that a
  program sets, no row that changes, and no attempt to connect.

What it does not promise:

- No screen reader has been tried with it. The tests read what the browser
  gives one.
- A click on an item of the header opens what it stands for, and the item is
  no button: each has a button, a key or a command that does the same.

`page/src/following.ts` decides what is said of the session and of a prefix,
and `announced.ts` puts each text into the live region.

### Contrast, motion, zoom and the size of controls

These hold in every panel and state, in both layouts
([#1428](https://github.com/jackgeek/climon2/issues/1428), as items 26 to 40
of [#1141](https://github.com/jackgeek/climon2/issues/1141) decided).

What it promises:

- **The page's own text has a contrast of at least 4.5 to 1**, and the frame
  of a control, a state and the ring of the keyboard focus at least 3 to 1.
  That holds for a session's label in each of the sixteen colours, for a
  button that can do nothing now, for what is stale under
  [the bar of a lost connection](#a-lost-connection), and all through the
  bar's flash.
- **Minimum contrast**, a switch in the tab This browser of
  [Settings](#settings), has a session's text at 4.5 to 1 too, whatever its
  program chose and also where the program dims it. It is off at first, and is
  the [preference](#preferences) `minimum_contrast`. A dim text can then look
  as bright as one that is not.
- **With less motion nothing slides, fades or blinks.** Where the browser says
  that its user asked for that, the load screen is gone at once after its
  second, the bar's flash is a still outline, and the cursor does not blink
  though its program asks. Without it, the cursor blinks only when the
  program asks.
- **A window that is zoomed to 200% and one of 320 pixels lose nothing.** Each
  control and text is in the window or in a part that scrolls to it, or ends
  in an ellipsis.
- **Every control is at least 24 by 24 pixels**, and each key of the key row
  40 by 40. A modifier of the key row has a ring while it is armed, and is
  filled and has a bar while it is locked. Its name says which:
  `Ctrl, armed` or `Ctrl, locked`.

What it does not promise:

- The two edges that a mouse drags, of the sidebar and of the annotations, are
  8 pixels wide, and 24 on a touch device. They lie over the frame round the
  session, and a wider one would lie over its cells and over a scroll bar. The arrow keys move them too.
- Without Minimum contrast a session's colours are its program's. Lines and
  blocks that a program draws with characters keep their colours with it.
- A user's own style sheet and a forced-colours mode are not tried.

`page/src/lifting.ts` works out the colour of a dim text, and
`more-contrast.ts` gives it to what xterm.js drew: xterm.js itself has a dim
text reach half of the contrast that is asked for. The rest is in the
stylesheets. `switches.ts` draws the switches of Settings that every paired
browser shares.

### A session's clipboard copy

A program in a session may copy text. The session's daemon holds it, and a
web view fetches it with `clipboard_pull`
([#1411](https://github.com/jackgeek/climon2/issues/1411),
[ADR 0023](../../docs/adr/0023-clipboard-copy-is-held-by-the-session-daemon-and-pulled.md)).
A user sees the [toast](#toasts) of each copy, in every web view, and has
the copy with the command **Copy session clipboard**
([#1412](https://github.com/jackgeek/climon2/issues/1412)), by its key or
from [the palette](#the-command-palette). The command acts on the session of
the highlighted row where a list of sessions has the keyboard, and else on
the selected session.

What it promises:

- **The command alone writes a session's copy to the device's clipboard**,
  and it alone asks for one. A toast, a tap on it and a message of the web
  monitor do neither. The page writes the clipboard in two other places, each
  by the user's own act and of text that they see: [Copy
  selection](#snapshot-mode) and [the copy panel](#the-copy-panel).
- **The write begins in the key press or the tap** that runs the command,
  with the text as a promise, so that the browser takes it for the user's own
  act. The promise is kept when the web monitor says that the whole copy
  came. It is broken when the web monitor says anything else, when the
  connection is lost and when the command is run again before it was
  answered. The device's clipboard is given the whole copy or nothing.
- **The command says how it ended**, in one line over the session:
  `Copied to this device's clipboard`, the web monitor's reason where there
  is no copy, and `The copy did not arrive` when the connection was lost.
  After one second without an answer it says `Fetching the copy…`.
- **A write that the browser refuses** is said as
  `The browser did not allow the copy`, and the page drops the copy. Running
  the command again fetches it again.
- **The page shows a copy nowhere** and keeps it nowhere: its parts are held
  until the web monitor's answer, and the whole copy only in the promise that
  the browser reads.
- **Where it cannot work, it cannot run.** In a browser with no function that
  writes the clipboard the palette says
  `This browser has no clipboard function`, and while the connection is lost
  `Not connected`. Nothing is asked for then.

- **Nothing of a copy before it is asked for.** A row says the number and
  the size of its session's latest copy, and a toast says the session and
  the size. The web monitor has no byte of a copy until a web view asks.
- **To the web view that asked, and to no other.** Any web view may ask for
  the copy of any session that is listed. Asking takes no control and
  acknowledges nothing.
- **Whole and exact, or nothing.** The web monitor fetches all of a copy and
  checks it before it sends the first part. A copy that is not valid text is
  refused with `This copy is not text a browser can take` and is never
  changed. One over `monitor.limits.payload.clipboard_kib` is refused from
  its announced size.
- **One at a time.** A later request, of the same web view or of another,
  takes the place of the earlier one, which is answered `abandoned` and is
  sent no further part.
- **Nothing is kept.** The web monitor lets go of a copy when its last part
  is made, when it is abandoned, and when the connection of its web view is
  lost. Another connection does not carry a fetch on. No copy is in a log,
  in a file, in an error or in what the web monitor prints: where a copy
  would be printed for a developer, its size is.
- **Every ending has its own code**: `no_copy`, `ended`, `unreachable`,
  `not_arrived`, `too_large`, `not_text`, `abandoned` and `gone`, with the
  monitor library's words beside it.

What it does not defend:

- Once the browser has a copy, what the browser, the device's clipboard and
  the other programs of the device do with it is theirs.
- The page cannot see what the device's clipboard holds. It says what the
  browser said of the write.
- A paired browser may fetch the copy of every session that is listed.
- While a copy is sent, it is in the web monitor's memory and in the messages
  on their way to the browser.
- A web view that has been sent parts and takes no more of them keeps the
  web monitor holding that one copy, until another request, the end of its
  connection or the end of the web monitor.

**Memory.** There is one copy at most in the web monitor, of
`monitor.limits.payload.clipboard_kib` at most. The monitor library keeps
room for one fetched copy in `monitor.limits.memory.total_bytes`
(`config::ClipboardLimit::pull_bytes`), so a web view reserves nothing for
it as it connects.

`src/library/pulling.rs` has the monitor library fetch a copy and says how
the fetch ended, `src/showing/pulled.rs` holds the copy for the one web
view, `src/copy.rs` cuts it into parts and `src/views/pulling.rs` sends
them. In `page/src/`, `clipboard.ts` is the command: it asks, collects the
parts and has the browser write, and `commands.ts` says where it cannot run.

### Settings

Settings is one [panel](#panels) with five tabs
([#1346](https://github.com/jackgeek/climon2/issues/1346)). The toolbar's
Settings button opens it, and on a touch device the last button of the key
row. It opens at its first tab.

| Tab | What it holds now | What comes |
|---|---|---|
| This browser | Its name, its browser ID and the address it was paired at, with Rename, Add a passkey and Forget this browser ([Paired browsers in Settings](#paired-browsers-in-settings), [Passkeys in Settings](#passkeys-in-settings)). The switches of [Screen reader mode](#screen-reader-mode), of [Minimum contrast](#contrast-motion-zoom-and-the-size-of-controls) and of the [zoom on a phone](#the-phone-layout), which hold in every browser. | |
| Notifications | The two switches of this browser and what a notification says, or one line where there are none ([Notifications in Settings](#notifications-in-settings)). | |
| Key row | The keys of the row, those that are not in it, and what changes them ([The key row's editor](#the-key-rows-editor)). | |
| Paired browsers | Pair a browser, and a card for each paired browser, which says how its notifications stand and turns them off ([Paired browsers in Settings](#paired-browsers-in-settings)). | |
| Passkeys | A line for each passkey with Remove, and a name with Add a passkey ([Passkeys in Settings](#passkeys-in-settings)). | |

In the wide layout it is 880 pixels wide, or 92% of a narrower page. On a
phone it is a sheet of one height for all five tabs, whose row of tabs goes
sideways. The five tabs are one stop for `Tab`: the left and right arrow keys,
`Home` and `End` go from one to another.

A setting gets its control with the ticket that makes it do something.
`page/src/settings.ts` draws what the tabs say of `setup`.

What it does not do yet:

- A narrow window without a touch screen has no key row, and so no button that
  opens Settings. No command opens it either.
- What the page says of what was just done lies over an open panel, at the
  foot of the session's room. On a phone that is in the upper part of a
  sheet. A [toast](#toasts) moves clear of the panel's controls, and this
  line does not.

### Paired browsers in Settings

The tab Paired browsers lists every
[paired browser](../../GLOSSARY.md#web-monitor) of the climon2 home, as the
[`browsers`](../../docs/for-humans/protocol/web-view/browsers.md) message
tells them ([#1360](https://github.com/jackgeek/climon2/issues/1360)). The
list is live: it changes when a browser connects, leaves, is renamed, paired
or revoked, whoever did it.

What the user sees:

| Part | What it holds |
|---|---|
| A card | The browser's name, `This browser` on the card of the browser in use, and `Connected` or `Not connected`. Two browsers may share a name; each has its card. |
| An open card | Its browser ID, how many web views it has and since when, when it was paired, when it was last used, and the address it was paired at. Then Rename, and Revoke. This browser's card has Forget this browser in place of Revoke. |
| Above the cards | Pair a browser, and one line that says how many browsers are paired and how many are connected. A screen reader is told when that line changes. |
| The tab This browser | This browser's name, browser ID and address, with Rename and Forget this browser. |

What each control does:

- **Rename** opens a field with the name, Save and Cancel. Enter saves and
  Escape abandons. The page sends the name as the web monitor keeps one:
  without control characters, without the spaces around it, and at most 64
  bytes long. A name with nothing left is not sent.
- **Revoke** revokes the browser at once. Nothing is asked first.
- **Forget this browser** deletes this browser's key, unregisters its
  notification worker, asks the web monitor to revoke this browser, and
  shows the [pairing page](#the-pairing-page). Nothing is asked first.
- **Pair a browser** starts a pairing for the address this browser was
  paired at. Its dialog is described below.

**The dialog of a pairing.** While a pairing that this paired browser
started is under way, every web view of this browser shows its dialog, over
whatever else is open, and no other browser's web view shows anything of
it. A web view that connects while the pairing is under way gets the dialog
too.

1. **The code.** The [pairing code](../../GLOSSARY.md#web-monitor) as two
   groups of four, the address to open in the new browser, and the time the
   code has left, which the page counts down on its own clock.
2. **The check number.** Once a browser has entered the code, the dialog
   shows that browser's [check number](../../GLOSSARY.md#web-monitor) as
   text, in two groups of three, the address that browser used, and a field
   with the name it suggested. A screen reader is told the address and the
   check number. The new browser's page shows the same number and `Waiting
   for approval in <name>`, with the name of the browser that started the
   pairing.
3. **Approve and Cancel.** Approve pairs the browser under the name in the
   field. Cancel, the dialog's Close button, Escape and a click outside the
   dialog each cancel the pairing.

What it promises:

- **Only Approve admits a browser.** Cancel has the keyboard when the dialog
  opens and still has it when the check number appears. Enter in the name
  field approves nobody.
- **No button moves.** Both states of the dialog have their room from the
  start, and Approve is there, disabled, while the code shows. A press that
  began before the check number was drawn approves nobody.
- **The code and the check number are shown and not kept.** They are text
  in the dialog while it shows them. The page puts them in no address, in
  no storage and in no message of its own.
- **A name is only ever text.** A browser's name comes from another
  browser. The page cleans it again before it shows it, as it cleans one
  before it sends it, and never reads it as markup.
- **Only "Forget this browser" deletes the key.** A refusal leaves the key
  where the browser kept it, and so does a pairing that fails. A completed
  pairing puts the new key in its place. The pairing page offers Forget
  this browser to a browser whose key the web monitor refused.
- **The list says who is connected now.** It has no history of connections
  or refusals, says nothing of which session a browser shows, and offers
  nothing that ends a connection but Revoke.

While [the connection is lost](#a-lost-connection):

- The list is the last that was told, hatched. Pair a browser, Save and
  Revoke are disabled.
- An open dialog shows what it was last told, hatched, with a line that says
  that nothing can be approved or cancelled from this page now. Approve and
  Cancel are disabled. Closing it closes it on this page and cancels
  nothing: the lost-connection bar flashes. The pairing goes on at the web
  monitor.
- Forget this browser still works: it deletes the key in this browser. The
  web monitor is not told, so the pairing page then says to revoke the
  browser where it is still listed.

Once the page is connected again, the list is the web monitor's and its
controls work. The dialog shows the pairing as it stands then: the code,
the check number of a browser that entered it meanwhile, or nothing if the
pairing ended. A request that was sent on the connection before is not
answered on the new one, and nothing is said of it.

After Forget this browser the page ends its connection and makes no other,
until it is paired again or loaded again.

What it does not defend:

- The check number shows that the browser being approved is the one in
  front of the user only where that browser shows climon2's own page. The
  [threat model](../../docs/for-humans/threat-model.md#how-a-browser-is-paired)
  states this limit. The dialog shows the address that the new browser
  used, for the user to check.
- Anyone who can see the screen of the browser that started the pairing can
  read the code while the dialog shows it.
- A key that the browser could not delete stays in the browser. The pairing
  page says so, and says how to clear the site's data.

What it does not do yet:

- The dialog has no QR code and no choice among several public addresses:
  the pairing is for the address this browser was paired at.
- A card turns its browser's notifications off and never on. The button
  `Turn notifications off` is there only while they are on, and the fact
  `Notifications` says `On`, `Off` or `Not working`. Whether they hide
  session names is not shown for another browser.
- A new name is not announced in the other web views beyond the list: it
  does not change who can get in. A pairing and a revocation are
  ([Announcements](#announcements)).
- No browser registers a notification worker yet
  ([#1424](https://github.com/jackgeek/climon2/issues/1424)), so Forget
  this browser finds none to unregister.

In `page/src/`, `paired.ts` holds what a card says, how a name is cleaned
and what is said of an answer, and `browsers-panel.ts` draws the cards.
`admitting.ts` holds what the dialog shows and which press of Approve
counts, and `pair-dialog.ts` draws it. `forgetting.ts` holds what Forget
this browser does, with `drop` in `store.ts` and `withdrawn` in
`foreign.ts`.

### Passkeys in Settings

A [passkey](../../docs/for-humans/protocol/TERMS.md#passkey) lets a browser
that lost its key pair again with no pairing code
([#1363](https://github.com/jackgeek/climon2/issues/1363)). Safari may
delete a site's key by itself, and the serving machine may be out of reach
then. The tab Passkeys lists every passkey of the climon2 home, as the
[`browsers`](../../docs/for-humans/protocol/web-view/browsers.md) message
tells them, and the list is live as the list of paired browsers is.

What the user sees:

- **A line for each passkey**, in the order they were added: its name, its
  passkey ID and when it was added, in the browser's local time, with
  Remove. A line above says how many there are, or what a passkey is for
  when there is none.
- **Add a passkey**, beside a field for its name. The button is off until a
  name is typed, and Enter in the field presses it. The browser then shows
  its own passkey prompt, and the device verifies its user: a fingerprint,
  a face or the device's PIN. The page says `Waiting for the passkey`
  meanwhile, and then `The passkey <name> was added.`, or why none was. The
  field is emptied once the passkey is added, and keeps the name when none
  was. A name cannot be changed afterwards. Add a passkey in the tab This browser,
  and on this browser's card, leads to this field.
- **Remove** removes the passkey for every browser, with nothing asked
  first. It ends no pairing.
- **Pair again with a passkey**, on the
  [pairing page](#the-pairing-page), under the boxes of the code, in a
  browser that has passkeys. The browser shows its passkey prompt, and with
  a passkey that the web monitor accepts the page signs in at once: no code
  is typed, no check number is shown and nobody approves. The browser comes
  up as a new paired browser, under the name it suggests for itself.

What it promises:

- **The device is always asked to verify its user**, to add a passkey and
  to use one, and the passkey is always asked for the host name of the
  address the page was loaded from. The web monitor checks both in what
  comes back, and refuses a passkey whose device did not verify its user
  ([Passkeys](#passkeys)).
- **The page decides nothing and keeps nothing.** It hands the web
  monitor's challenge to the browser, and what the browser returned to the
  web monitor, unchanged. Neither is held after, in the page or in the
  browser's storage. The private part of a passkey never leaves its device,
  and the page never sees it.
- **One at a time, and only on its own connection.** A challenge to add a
  passkey is its connection's alone. When the connection is lost the page
  tells the browser to stop asking the device, and hands nothing over on
  the next connection.
- **A name is only ever text**, cleaned as a paired browser's is.
- **The same pairing rules as a code.** While a passkey is asked for, no
  code can be entered, and the other way round. Only a pairing that
  completed keeps a key, and puts it in the place of one that was kept.

What a passkey is for, and what the user can expect at another address:

- **A passkey is for one address.** The device makes it for the page's host
  name, and the web monitor accepts it only at the address it was added at.
  A passkey added at `localhost` pairs no browser at a public address, and
  one added at a public address pairs none at `localhost` or at another
  public address. At another address the device offers no passkey of this
  web monitor, or the page says that the passkey was not accepted. Add a
  passkey at each address where you want to pair again.
- **A passkey ends with its address.** When a transport gives the web
  monitor a new public address, the passkeys of the old one pair nobody.
  They stay listed until they are removed.
- **A device makes one passkey for one climon2 home at one host name.** A
  second Add a passkey on a device that holds one says so and adds nothing.
  Two climon2 homes that are served at the same host name, as two at
  `localhost` are, each have their own.

While [the connection is lost](#a-lost-connection) the list is the last that
was told, and Remove, the name and Add a passkey are off.

What it does not defend:

- **Whoever holds a passkey and can unlock its device can pair a browser**,
  for as long as the passkey is listed. A passkey that a password manager
  syncs is on every device it syncs to. The
  [threat model](../../docs/for-humans/threat-model.md#how-a-browser-is-paired)
  states this.
- **The page cannot remove a passkey from its device.** A passkey that was
  removed, or that the web monitor refused when it was added, may still be
  offered by the device. It pairs nobody. The page says when a device may
  have kept one that the web monitor does not know.
- **A browser without passkeys** is told so in the tab, and is offered no
  Pair again with a passkey. It still lists and removes passkeys.
- **Which browsers were tried.** A passkey passes through the browser's own
  passkey support in Chromium alone, with its simulated device. Firefox and
  Safari were not tried with a passkey of their own
  ([Tests](#tests)).

An added passkey and a removed one are announced in every web view
([Announcements](#announcements)).

In `page/src/`, `passkey.ts` holds what the browser is asked for and what
is handed on, `passkeys.ts` the steps of adding and removing one and what
is said of each outcome, and `passkeys-panel.ts` draws the tab. Pairing
with one is in `pairing.ts`, beside pairing with a code.

### Notifications in Settings

The tab Notifications
([#1424](https://github.com/jackgeek/climon2/issues/1424)) holds two
switches for this browser, and each holds for this browser alone:

- **Notifications in this browser**, with a line that says what is
  notified. Turning it on asks the browser for its permission, then the web
  monitor for its key, then the browser for a subscription, and hands the
  subscription to the web monitor, which sends one test notification.
  Turning it off asks the web monitor first, and then ends the browser's
  subscription.
- **Hide session names in notifications**, which can be changed only while
  the first is on. Under it the tab shows what a notification then says.

A switch shows what the web monitor holds, as the list of paired browsers
tells it, and moves only once the web monitor has answered. While a change
is under way, and while the connection is lost, a switch keeps the
keyboard and takes no press.

When the browser's push service ended its subscription, the page makes
another by itself as soon as it has a connection, and hands it to the web
monitor as a renewal, for which no test notification is sent
([#1423](https://github.com/jackgeek/climon2/issues/1423)): the test notification answers a
user who turned notifications on, and nothing else. It does so only while the browser
says that its user allows notifications. Nobody pressed anything, so the page
never asks for the permission then, and says nothing when it fails: the switch
shows that notifications are off. It tries once on each connection.

One message takes the switches' place or follows them:

| When | What the tab says |
|---|---|
| The serving machine offers no notifications | In place of the switches: `Notifications are off on the serving machine.` |
| The browser has no notifications at this address | In place of the switches: `This browser cannot show notifications here. On an iPhone or iPad, add climon2 to the Home Screen and open it from there.` |
| The browser refuses its permission | After the switches: `This browser does not allow notifications from this address. Allow them in the browser's settings, then turn them on here.` |

A browser that refuses is asked nothing more, and the web monitor is asked
nothing. A subscription at a push service that the web monitor does not
send to is ended in the browser again, and the page says where to read
why.

**The worker.** Some browsers show a notification only through a worker, a
script that the browser runs while no page is open. There the page
registers the web monitor's one worker, `/notify/worker.js`, when
notifications are turned on, and only then. A browser that gives a page a
push manager of its own shows a declared notification by itself, and gets
no worker: the page subscribes with that push manager. The
worker's scope is `/notify/`, which holds no page, so it controls none and
answers no request. The page removes it, with the browser's subscription,
when notifications are turned off, when the web monitor says that they are
off for this browser, and with "Forget this browser".

The content security policy forbids the page to turn text into the address
of a script. Registering the worker is its one named exception, the policy
`climon2-worker`, which gives the worker's fixed address whatever it is
given. The policy allows no second one.

The worker shows a message that is exactly what the web monitor sends: its
title and its body as text, and the session's number as the tag that asks
the device to replace that session's older notification. For anything else
it shows the fixed title `climon2` and nothing of the message. It adds no
picture, sound or button, and it keeps nothing.

**A tap** opens the page at the page's own address and at no other, or
hands an open page the notification's number and brings it to the front
where the browser allows. A page that the tap opened takes the number out
of its address at once and says it in its `hello`; a page that was open
says it in `notification_tap`. The web monitor then shows that session, as
when the user chooses it in the sessions list. A number that stands for no
session, and one whose session is no longer listed, change nothing: the
page shows its sessions list and is not told which it was. An open page
stays where it is, unless the notification was the one that says that more
occurred, whose number is 0: then it opens its sessions list. The web monitor
acts on a number only on a connection that has signed in: a browser that
is paired no longer gets the pairing page. A page that has to pair first
says the number to nobody, and a page without a connection throws the tap
away.

What it does not do, and what is not proven:

- No test contacts a real push service, so no test has a push service take
  a subscription or deliver a message, and no device has shown or replaced
  a notification in a test. A message is delivered to the worker by
  Chromium's developer tools alone, and what the worker asks its browser to
  show is recorded in the browser's place, because the browser of the tests
  shows no notification. A tap is played to the worker as an event.
- A browser's own way of showing a declared notification with no worker,
  and its tap, were not run. What is tested is that the page then
  subscribes with the push manager for pages and registers no worker. The
  Firefox of the tests gives a page such a push manager and the Chromium
  and the WebKit of the tests give none, so the tests give or hide one to
  run both paths in all three.
- The page removes the worker when it next runs. A browser whose
  notifications were turned off from elsewhere keeps the worker until the
  page is next open there, and the web monitor sends it nothing meanwhile.
- With two pages of one browser open, turning notifications on in one while
  the other starts can remove the worker that the first just registered.
  The switch then shows on while the browser has no subscription: turning
  it off and on again repairs it.
- With two pages of one browser open when its subscription ends, both make
  another, and the one that the web monitor keeps may be the one that the
  other page ended. The next notification then finds it gone, and it is made
  again.
- No test has a browser of its own make a subscription again at a real push
  service. That a browser subscribes without a press while its user allows
  notifications is what the Push API's specification says.

In `page/src/`, `notifications.ts` holds the steps of turning them on and
off and what the tab says, `registering.ts` what the browser is asked for,
`notifications-panel.ts` draws the tab, `notified.ts` decides what the
worker shows and where a tap goes, and `worker.ts` joins that to the
browser. `own.ts` names the worker's address and scope.

### A lost connection

The page counts its connection lost when the socket closes, or when nothing
has come on it for 15 seconds of the page's clock
([#1385](https://github.com/jackgeek/climon2/issues/1385)). From that moment
the **lost-connection bar** lies over the top of the whole web view, over an
open panel too, and the page tries to connect again by itself
([Connecting again](#connecting-again)).

What the user sees:

| Part | While the connection is lost |
|---|---|
| The bar | `Connection lost. Reconnecting...`, or the reason that the web monitor gave as it closed the socket: `The web monitor is restarting`, `The web monitor was stopped` or `This address is no longer served`. [What each close code does](#what-each-close-code-does) has the words after which the page rests. Then `last update` and the time of day at which the page was last sent anything, `Trying…` during an attempt, and the button **Retry now**. |
| The session | It keeps its size and its place, and is read-only. The wheel, a finger and the scroll bar move through it, and so do the keys that move through [a history](#reading-a-session-that-ended-or-is-not-connected). A selection is copied as the browser copies. |
| The sidebar | Hatched. |
| The header, the strip, the rows of the large list, a toast and what the page said | Hatched, and without their colours: the strip's band is grey. No text of them is dimmed. The time is in the bar and nowhere else. |
| The wide layout | A frame round the page. |
| Take control | Disabled. |
| [Deleting a session](#deleting-a-session) | `Del` opens no confirmation. One that is open stays, and only its Cancel and Close work. |
| [The size of the text](#the-size-of-the-text) | Its buttons work. The size holds on this page and is not sent, then or later. |
| [Full screen](#full-screen) | Its button works. |
| [The device's screen](#keeping-the-screen-awake) | It is no longer kept on. |
| Panels | They open and close as before, [Settings](#settings) too. A preference chosen meanwhile, such as a collapsed sidebar, holds on this page and is not sent, then or later. [Paired browsers in Settings](#paired-browsers-in-settings) says what the list and the dialog of a pairing do meanwhile. |

The bar is no banner. The banner of
[a session that is not connected](#reading-a-session-that-ended-or-is-not-connected)
is grey, lies in the session's room and says how the session stands. The bar
is amber, has a mark and a border, lies at the top of the page and says how
the page's own connection stands. A screen reader is told the bar's words
once, as an alert, and hears once that the page is connected again. No meaning is in a colour alone.

What it promises:

- **Nothing is sent once the connection is lost.** Everything that the page
  sends on a connection passes one place, and that place lets nothing pass
  from the moment of the loss: no key, no paste and no part of one, no
  choice of a session, no preference, no size and no report.
- **Nothing is kept to be sent later.** What the user types, pastes or
  chooses during the loss is thrown away where it is made. The rest of a
  paste whose parts had not all gone is never sent.
- **Nothing is sent twice.** What was on its way when the connection dropped
  reaches its session once or not at all. The page holds no copy of it.
- **The web monitor gives a session nothing of a lost web view later.** What
  it had not handed to the session when it found the connection lost is
  dropped: the rest of a paste, and keys that waited
  ([Showing a session](#showing-a-session)). A web view that connects
  afterwards starts with nothing of the one before.
- **The bar flashes** when a key, a paste or a choice is thrown away. Where
  the user asked the browser for less motion, the bar has an outline for
  that moment and nothing blinks.
- **The session's size stays.** The bar covers the top of the page and moves
  nothing. No other size is reported.
- **The bar takes no click but on its own buttons**, and covers no button of
  the header. In a wide window it is beside them, and in one of less than 1168
  pixels in the wide layout under the header. What else it covers is used as
  before: the bar's own buttons lie over no button that opens or closes a
  panel.

What it does not defend:

- A key that left the browser before the loss can still reach its session,
  once, for as long as the web monitor has not found the connection lost.
  That is 15 seconds of the web monitor's clock at most.

In `page/src/`, `loss.ts` holds the state of the connection and the one
place that everything sent passes. It reads no clock of its own.
`bar.ts` draws the bar, and `lost.css` has its styles and those of what is
stale.

How a later part of the page joins:

- **It sends through the connection's `send`** in `web-view.ts`, as every part
  does now. Then nothing of it is sent after a loss, whatever else it does.
- **A button that asks the web monitor for something** is disabled while
  `Told.lost` is set, where the part draws it. A choice that is not a
  button, such as a row, asks `Page.choose`, which throws it away and
  flashes the bar.
- **What it shows of the web monitor's state** is hatched and loses its
  colours under `#view.stale` in `lost.css`, as a [toast](#toasts) does.
- **A draft stays.** The composer's text and an unsaved annotation are not
  the connection's, and a loss does not empty them
  ([#1398](https://github.com/jackgeek/climon2/issues/1398),
  [#1407](https://github.com/jackgeek/climon2/issues/1407)).
  [Emptying the page](#emptying-the-page) says where they are kept.

What it does not do yet:

- On a touch device the on-screen keyboard does not open in a session that
  is read-only, so nothing typed there is thrown away, and the bar does not
  flash for it.
- A mouse report is thrown away without a flash.
- In the phone layout the bar covers the top three rows or so of a live
  session, and about seven once it says more.

### Toasts

A [toast](../../GLOSSARY.md#status-and-attention) is a brief message at the
top of the page, for three seconds
([#1399](https://github.com/jackgeek/climon2/issues/1399); resolutions
[#1137](https://github.com/jackgeek/climon2/issues/1137),
[#1139](https://github.com/jackgeek/climon2/issues/1139) and
[#1141](https://github.com/jackgeek/climon2/issues/1141)). The monitor
library has the one queue and every rule of it
([Toasts in several views](../climon2-monitor/README.md#toasts-in-several-views)). The web monitor
tells each web view which toast to show now, and holds no second queue.

What it promises:

- **One toast at a time, the same in every web view.** The queue holds three,
  the one that shows among them, and then one
  `More events occurred. Check sessions list`.
- **Three seconds from when a web view first shows it whole.** The web
  monitor counts them, on its own clock.
- **A web view with no room delays nobody.** It says so, and may show what is
  left of the toast once it has room. If no web view has room, the toast goes
  back to the queue and shows for its whole time later.
- **A web view that says nothing keeps a toast from nobody for long.** A
  toast waits three seconds in all for a web view that is to show it and
  says neither that it shows it, nor that it has no spot, nor that it was
  dismissed. Then the toast is over for that web view, which has no room
  until it answers for the toast it was sent last. A report or a request
  is no such answer and gives no time back. Once it answers it is shown
  what is for it again, every announcement it was not sent among it.
- **A dismissal removes the toast in every web view.** It acknowledges
  nothing. A tap also goes to the toast's session, as choosing it in the
  sessions list does: panels close and a confirmation is cancelled. The dialog
  of a pairing stays. If the session is gone, the sessions list opens.
- **Choosing the toast's session clears it** in every web view, wherever it was
  chosen.
- **It covers no control.** On a phone it is at the top of the page, and in
  the wide layout at the top right of the session, inside its frame. Where that would cover a
  button, a field, a confirmation, the lost-connection bar or what a pointer
  is pressed on, it goes to the nearest clear place, and with none it waits.
- **It takes no drag** that began beside it, such as a selection in the
  session.
- **It waits while [Snapshot mode](#snapshot-mode) is on.** The web view says
  that it holds it back. [Its bell](#the-bell) rings meanwhile.
- **It keeps its session from being viewed** while it shows
  ([When a session is viewed](#when-a-session-is-viewed)).
- **A screen reader says each toast once.** `Needs attention` interrupts what
  it is saying, and the others wait. A toast is no `Tab` stop and never takes
  the keyboard: [the attention jump](#the-attention-jump) and the sessions
  list are the keyboard's ways to a session that needs attention.
- **Nothing is shown late.** A web view that connects, or comes back, is told
  of no toast from before. Once the connection is lost no other toast shows,
  and the one that shows goes when its time is over by the page's own clock.
- **The machine is a chip** beside the words, and comes from the relay's name
  as this web monitor remembers it, never from what a session says.

In `page/src/`, `toasts.ts` decides what is shown and what is answered,
`placing.ts` where it goes, and `toast-box.ts` finds what it may not cover
and draws it. The styles are in `toasts.css`.

How a later part joins:

- **A new kind** is a word in `WORDS` of `src/library/toasts.rs`, a colour in
  `toasts.css`, and an entry in `urgent` of `toasts.ts` if it interrupts.
- **A confirmation** that must be clear as a whole joins `WHOLE` in
  `toast-box.ts`. Every button and field is found by itself.
- **A tap on a link's toast** opens the links dialog on that relay, from
  `links` in `web-view.ts` (see [The links dialog](#the-links-dialog)).

What it does not do yet:

- A toast that lost its place in every web view is said again when it comes
  back, for it shows for its whole time anew.
- News that comes while no web view is connected is told in no toast later.
  The session's status in the sessions list says it.

### The bell

The bell is one short sound for a
[toast](../../GLOSSARY.md#status-and-attention) that says that a session needs
attention or has ended
([#1401](https://github.com/jackgeek/climon2/issues/1401)). It is off until
the user turns it on with `Toggle bell` in [the palette](#the-command-palette),
which names its state. The page then says `Bell on` or `Bell off`. The choice
is the preference `bell`, which every web view shares.

What it promises:

- **It sounds only where the user is**: in a web view that can be seen and has
  the browser's focus.
- **Once for each toast**, as the toast is first shown in full. A toast that
  comes back after an [announcement](#announcements) does not ring again. No
  other kind of toast rings.
- **It is never made up later.** A bell that came while the page was hidden,
  without the focus, behind the output or refused by the browser stays
  unheard. The toast itself shows as ever.
- **In [Snapshot mode](#snapshot-mode) it rings as the toast comes to wait**,
  and not again when the toast shows.
- **It changes nothing about notifications**, nor about the toast.

**Before the user has acted in the page**, a browser may refuse every sound. A
click, a tap or a key press counts as an act, and each load of the page starts
anew. A bell that is refused is not heard. The page says so once:
`The browser blocked the bell. Click, tap or press a key here, and the next
one sounds.` It says it again only after a bell was heard, or the bell was
turned off and on. A browser that has no sound for a page is told of with
`This browser cannot sound the bell`.

What it does not promise:

- That a person hears it. The device's volume, its silent switch and what it
  does with sound are its own. No test has tried a real device, an iPhone
  included.
- A bell for each toast of a burst. Several that reach a web view at once may
  make one sound.

The monitor library says in which web views a bell rings
([The bell](../climon2-monitor/README.md#the-bell)), and the web monitor sends
each its [`bell`](../../docs/for-humans/protocol/web-view/bell.md). In
`page/src/`, `bell.ts` decides whether it is heard and what is said instead,
and `sound.ts` makes the tone with the browser's Web Audio. No file is fetched
for it.

### The first-run hint

The first web view of a climon2 home that has room for it says once how to
open the commands and how to leave the session
([#1402](https://github.com/jackgeek/climon2/issues/1402)). It is the web
view's [first-run toast](../../GLOSSARY.md#status-and-attention):

| The device is used by | It says |
|---|---|
| A keyboard | `Press Ctrl+P for commands, and Ctrl+5 then Tab to leave the session`, with the prefix and the keys as they are bound now, spelled for the key mode. A command with no key is left out. |
| A finger | `Tap ☰ (Sessions and commands) for commands and to leave the session` |

What it promises:

- **It has shown once it was drawn in full**, and not before: not while the
  load screen may lie over it, in a page that cannot be seen, or with no clear
  place for it. Then the page saves the preference `first_run_hint_shown`, and
  no browser shows it again.
- **It goes by the page's clock, and shows for eight seconds**, as long as the
  terminal monitor's tips. A tap or its button dismisses it.
- **Every toast of the web monitor goes first.** One that comes while the hint
  shows takes its place, and the hint has its whole time again after it.
- **With `tui.show_key_hints = false` there is none**, on a touch device
  neither, and nothing is saved.

What it does not promise:

- Two pages that are opened at the same moment may both show it.
- It is not kept from showing again if the preference could not be saved and
  the web monitor starts again. A toast says that it could not.

The page makes it (`page/src/first-run.ts`), because only the page knows the
layout and the device, and draws it as it draws any toast. The web monitor
numbers no toast for it and is told of none.

### Announcements

Every change to who can get in is announced
([#1400](https://github.com/jackgeek/climon2/issues/1400); resolutions
[#236](https://github.com/jackgeek/climon2/issues/236), item 9,
[#1132](https://github.com/jackgeek/climon2/issues/1132), items 14, 18 and
20, and [#1137](https://github.com/jackgeek/climon2/issues/1137)). An
announcement is a toast of a kind of its own, with a colour of its own. The
protocol's page of [`toast`](../../docs/for-humans/protocol/web-view/toast.md#announcements)
has the words of each.

| What changed | Who is named |
|---|---|
| A browser was paired, with a pairing code or with a passkey | The browser, its address, and the passkey if one was used |
| A paired browser was revoked, in a web view or on the serving machine | The browser, its address, and the paired browser whose web view did it, or `on this machine` |
| A pairing ended because it was not used | The browser and its address |
| A passkey was added | The passkey, the address it is for, and the paired browser whose web view added it |
| A passkey was removed, in a web view or on the serving machine | The passkey, and who removed it |

What it promises:

- **One change is said once, in the same words everywhere.** The web monitor
  writes one record to its log, prints one line on its terminal and raises
  one announcement, all from one description of the change
  (`src/access.rs`). The terminal's line begins with a small letter and the
  announcement with a capital: nothing else differs.
- **Every web view that is connected is shown it**, the one that made the
  change too. A browser that was revoked is closed, and is shown nothing of
  it.
- **It goes ahead of every other toast**, and of a full queue. It takes the
  place of the toast that shows, and that toast comes back afterwards for
  its whole three seconds. Two announcements show one after the other, in
  the order the changes were made.
- **No web view dismisses it for one that has yet to show it.** When it is
  dismissed or tapped, or its three seconds are over, it is gone from the
  web views that have shown it. A web view that has not, because it is
  hidden or has no clear spot, is shown it afterwards, for three seconds
  of its own.
- **A web view that is hidden is shown it when it is seen again**, as long
  as its connection lasts.
- **A web view that had no spot for a toast is sent it all the same.** So
  [Snapshot mode](#snapshot-mode), which holds other toasts back, does not
  hold it back.
- **No web view keeps it from another by saying nothing.** An announcement
  waits three seconds in all for a web view that does not answer, and no
  later one waits for that web view until it does ([Toasts](#toasts)).
- **A name never passes for the web monitor's own words.** The name of a
  browser and of a passkey is text that a browser supplied. It stands in
  double quotes, where a double quote or a backslash of its own is written
  with a backslash before it and a character that cannot be seen is written
  out. The page sets the announcement as text alone.
- **It is read whole.** Its words wrap in both layouts, and none is cut,
  however long a name is.
- **A tap leads nowhere.** An announcement is about no session.

What it does not promise:

- **Nothing is kept.** A web view that connects later, or whose connection
  was lost meanwhile, is shown nothing of a change from before: a web view
  has no history. With no web view connected the record and the line are
  all there is.
- **What a command on the serving machine removed is found, not told.**
  `c2 web revoke` has the web monitor read its files again, and what is
  gone from them is announced as revoked `on this machine`. When several
  went at once and nobody is left, one line and one record say how many
  went; no web view is left to announce it in. A file that cannot be read
  says nothing of who went.
- **A file that is changed by other means is not watched.** An entry that
  appears in a file though the web monitor did not put it there is not
  announced.
- **What happens while no web monitor runs is not said later.** A browser
  that was revoked then has no record and no line of this web monitor.
- **A new name is not announced.** It does not change who can get in, and
  every web view's list has it at once.
- **At most 64 announcements wait** for the thread that tells the web views.
  One more is still a record and a line, and one warning in the log says
  that it was not announced.
- **A web view that answers too late is not shown that announcement
  again.** It was sent it, and is taken to have passed it up, also when
  it had no spot for it.
- **What waits for a web view that cannot show it has no bound of its
  own.** The announcements that a hidden web view, or one that does not
  answer, was not sent are kept for as long as its connection lasts.
  Only a change to who can get in adds one, and only a paired browser or
  the serving machine makes such a change.
- **A notification is sent** for a pairing, and for no other change, to
  each browser that has notifications on
  ([Notifications follow the pairing](#notifications-follow-the-pairing)).
  Nothing rings ([#1401](https://github.com/jackgeek/climon2/issues/1401)).

How a later part joins: a new way in which who can get in changes becomes a
case of `Change` in `src/access.rs`, noted where it happens through
`Access`. The loop says each noted change once a turn (`announced` in
`src/serve.rs`).

### Emptying the page

What is stale stays for ten minutes and no longer
([#1389](https://github.com/jackgeek/climon2/issues/1389)). They count from
the last thing that the page was sent, on the page's clock, so a page that
slept counts the time it slept. This is the evidence for the threat model's
[THR-10](../../docs/for-humans/threat-model.md#thr-10): a browser that was
revoked while it could not be reached shows nothing of the user's sessions
ten minutes after it lost its connection.

What the user sees:

- **At ten minutes the web view is gone and the bar alone is left.** It says
  what it said before, without `last update`: the time was that of what the
  page showed. The page goes on trying to connect, and the keyboard is on
  **Retry now**.
- **Once it is connected, the web view is there again**, with the session
  that the page showed last, if no other web view or client had it since.
  Otherwise that session has its take control screen, unless its user has just
  come to the page, which then takes control. The page says that it
  connected by itself, so the web monitor takes nothing from anybody. No panel is open,
  but the annotations editor is if it had
  [unsaved text](#text-that-is-not-saved).
- **A page that slept looks at the clock first.** When it is seen again,
  gets the keyboard back, is shown again by the browser, or finds that its
  clock jumped, it empties itself before it asks after its connection or
  tries to connect.
- **A page that its user leaves keeps nothing.** It closes its socket,
  tries no more, and removes everything from its document and its script,
  where a draft would be too. The Back button loads the page anew, which
  counts as its user opening it: the page goes to the session that the
  paired browser showed last, as the web monitor recorded it. If the browser
  brings back a copy that it kept of the page, that copy holds nothing and
  loads itself anew.

Everything on the page that held something of a session, or anything else
that the web monitor told, and what removes it:

| What | Where | Removed by |
|---|---|---|
| The session's picture and its history, and what the terminal read last | The terminal, in `emulator.ts` | The terminal is discarded, with its part of the document, and another is made that holds nothing. It is not reset. |
| The banner of a history, and the notes over the session | `history-pane.ts`, `history.ts` | They are taken out of the document and made anew. |
| The line that says what the page just did | `said.ts` | Cleared. |
| The toast, and one that waits for room | `toasts.ts`, `toast-box.ts` | Dropped when its time is over after the loss, which is long before the ten minutes, and one that waits at the loss. A page that is left drops it at once. |
| The sidebar, the header, the strip, the large list with its search, the take control screen, the session that is too large, the confirmation of a Delete | `view.ts` and its parts | The view's `close`, which draws them with nothing and closes every panel. |
| The paired browsers and a name being typed for one | `browsers-panel.ts` | Its `close`. |
| A pairing code, a check number and the name typed for that browser | `pair-dialog.ts` | Its `close`. |
| The text in the composer's field | `compose-panel.ts` | The view's `close`, which leaves the field empty. What the composer holds stays, as said below. |
| The texts and the colour of the annotations drawer, saved or not | `annotations-drawer.ts`, `annotating.ts`, `colouring.ts` | The view's `close`, which closes the drawer and leaves its fields empty. What is not saved stays, as said below. |
| A snapshot in the copy panel, as lines and as cells | `copy-panel.ts`, `copy-grid.ts` | The view's `close`, which closes the panel. What had come of one on its way goes as the connection is lost. |
| The picture of [Snapshot mode](#snapshot-mode), and what is selected in it | `picture.ts` | The view's `close`, which ends the mode. |
| The text that is selected in the session | `marked.ts` | Discarded with the terminal. |
| The browser ID and the address in Settings | `settings.ts` | The view's `close`. |
| What the lost connection had told and still held: the rows, the selection, a paste that had not all gone | The connection's `Link` in `web-view.ts` | Dropped. One that ends later while nothing is shown is dropped as it ends. |
| The time of the last update | The bar | Written empty. |
| The screen wake lock | `awake.ts` | Released: nothing is watched. |

The document's title is `climon2` and never names a session. The browser's
storage holds the key and nothing else, emptied or not.

What stays, and why:

- **Which page this is**, the random identifier that the page made when it
  loaded, and **the session reference of the session it showed last**. By
  them the page has its session back. Neither says anything of a session,
  and they count only for the paired browser that signs in.
- **What the user wrote in [the composer](#the-composer)**, and what they
  inserted, by session references alone. Resolution
  [#1015](https://github.com/jackgeek/climon2/issues/1015), item 10, keeps
  it through the ten minutes. It is in the script's memory and not in the
  document, and is seen again when the page is connected. Leaving the page, and a browser that is
  signed out, remove them.
- **A name or a note that is [not saved](#text-that-is-not-saved)**, with the
  session reference of its session. It is kept and removed in the same way.
  What was stored in its place is not kept.

What it does not defend:

- A browser decides when a page that wakes first runs its script. Until
  then the screen may show the picture that the browser itself kept of the
  page. A phone keeps such a picture for its app switcher too.
- A page whose script the browser no longer runs at all empties nothing. It
  shows what it showed until the browser runs it again or discards it.
- What the user copied to the clipboard, and what the browser's own tools
  were shown, is not the page's to take back.

In `page/src/`, `Outage` in `loss.ts` says when the ten minutes are over,
once. `empty` in `web-view.ts` does the emptying, and `leaves` in `main.ts`
is what a page does that is left.

How a later part of the page joins:

- **A part that shows or holds anything that the web monitor told** is made
  in `made` in `web-view.ts` and discarded in `discards`, or it is a part of
  the view and discarded by the view's `close`. Then the ten minutes, a
  browser that is signed out and a page that is left all reach it. A part
  that is made once, outside both, is never emptied.
- **A draft** ([#1398](https://github.com/jackgeek/climon2/issues/1398),
  [#1407](https://github.com/jackgeek/climon2/issues/1407)) is kept beside
  the page's identifier in `web-view.ts`, outside `made`, so that `empty`
  leaves it and `close` removes it, as `Composer` and `Annotating` are. Its field is in the view, which is
  discarded: the field is made anew and given the draft back. A draft is the
  user's own text. If it is kept by its session, it is kept by the session
  reference alone.
- **A title** that names a session, such as the document's, is set back at
  the ten minutes by the part that set it.
- **A new way for the page to learn that it is before its user again** calls
  `Outage.looks` before it does anything else.

### Connecting again

A page whose connection is lost connects again by itself, without end
([#1386](https://github.com/jackgeek/climon2/issues/1386)). So does a page
that was not connected yet when its first attempt failed: it shows the bar
and nothing else until it is connected.

When it tries:

| When | What the page does |
|---|---|
| The connection is lost | It tries at once. |
| An attempt failed | It waits, then tries again: 1, 2, 4, 8, 16 and 30 seconds, then every 30 seconds. Each wait is up to 20% shorter or longer, so that many pages do not come back together. |
| It was connected for 15 seconds | The waits start again from the beginning. After a shorter connection they go on where they were. |
| An attempt has no answer | It is given up, and counts as failed, when the web monitor has not accepted it after 10 seconds, or has told the page nothing 10 seconds after it accepted it. |
| The user presses **Retry now** | It tries at once, and the waits start again. |
| The page is seen again, or the browser says that the network is back | The same. An attempt that was under way is given up for the new one. |

There is one attempt at a time, whatever asks for it.

A connection can be dead while the browser still calls it open, after a
sleep above all. So a page that is seen again, that finds its clock jumped,
or whose network is back asks its connection for a sign of life. If nothing
has come for 15 seconds, the connection is given up at once. Otherwise the
page sends one [`ping`](../../docs/for-humans/protocol/web-view/ping.md), and
gives the connection up when no `pong` comes within 3 seconds.

What the user sees:

1. **Waiting and trying.** The view stays as it was, stale and to be read,
   however many attempts fail. The bar keeps the last reason that the web
   monitor gave.
2. **After 30 seconds of failing** with the network up, the bar adds `Still
   trying. If you reach the web monitor through a tunnel, reloading may ask
   you to sign in again.` and the button **Reload**. The page never reloads
   itself to connect again. While the browser says that the network is down
   the bar does not say this, and the 30 seconds start anew when it is up.
3. **Connected again.** The bar goes, and the view shows what the web monitor
   says now. A panel that was open stays open. What was chosen on the page
   during the loss, such as the size of the text, gives way to what the web
   monitor has. The session comes back as the next section says: with a new
   picture, at its newest row and with no text selected. The terminal takes
   input again with that picture.

Tab reaches the bar's buttons from the view and from an open panel. A button
that had the keyboard as the bar goes gives it to the open panel, or to the
view.

What it promises:

- **Nothing of a lost connection comes to a new one.** Each connection has
  parts of its own: the place that everything sent passes, its pastes, its
  requests and its pictures. The new one lets nothing pass until the web
  monitor has told the page its whole state. What the user does before then
  is thrown away, and the bar flashes.
- **An abandoned connection changes nothing.** The page stops listening to
  it as it gives it up, and does not wait for it to close.
- **Each connection signs in anew**, with a new challenge and the key that
  the browser keeps ([Signing in](#signing-in)).
- **A page that is signed out does not try.** One that the web monitor
  refuses shows the pairing page, and one of another build reloads or says
  so, and neither makes another attempt.

What it does not promise:

- A page that cannot be seen is slowed by its browser, some to one timer a
  minute, and a phone may stop it. Its attempts are then late, and so is
  what it notices of a dead connection. It catches up when it is seen again.

In `page/src/`, `schedule.ts` holds the numbers and says how long each wait
is. It is given its clock and its random number. `attempts.ts` makes one
attempt after the other, `signin.ts` makes each one's socket and signs in,
`connection.ts` asks for a sign of life, and `loss.ts` holds the bar's words
from a loss until the page is connected. `web-view.ts` joins a connection to
the view that is already there.

What it does not do yet:

- A page that never was connected says as it connects that its user opened it,
  however long that took.
- The bar hides more of the page than it leaves unusable. In the wide layout
  the tabs of Settings are under it, and in a narrow window the header with
  its buttons. The keyboard reaches them too.
- Firefox closes the connection of a page that is being left or loaded again
  a moment before the page is gone. The page then begins one more attempt,
  which ends with it.
- A web monitor that was started again with other settings has the page make
  its view anew. An open panel closes then.

### What each close code does

The web monitor says why it closed a connection by the
[close code](../../docs/for-humans/protocol/web-view/README.md#close-codes)
alone ([#1387](https://github.com/jackgeek/climon2/issues/1387)):

| Code | What the user sees | What the page does |
|---|---|---|
| 4000 | The page loads again, or says that it is [out of date](#a-page-that-is-out-of-date) or that climon2 [was upgraded](#a-page-that-holds-text-after-an-upgrade) | It reloads itself, once, or waits for its user |
| 4001 | `The web monitor is restarting`, **Retry now** | It tries at once, and its waits start again |
| 4002 | `The web monitor was stopped`, **Retry now** | It tries as after any loss |
| 4003 | The pairing page | It stops, and discards what it holds |
| 4004 | `This address is no longer served`, **Retry now** | It tries as after any loss |
| 4005 | `Closed because too many web views were open`, **Reconnect** | It rests until its user presses the button |
| 4006 | `The web monitor has no room for another web view`, **Reconnect** | The same |
| 4007 | `Connection closed because of an error`, **Reload** | It rests until its user presses the button |
| Any other, or none | `Connection lost. Reconnecting...`, **Retry now** | It tries as after any loss |

- A page that rests makes no attempt, whatever happens: not when it is seen
  again, and not when the network is back. The view stays as it was, stale and
  to be read, until it is emptied after ten minutes.
- **Reconnect is the user's act**, as opening the page is. The page says so in
  its [`hello`](../../docs/for-humans/protocol/web-view/hello.md), so the web
  view that was used longest ago gives way to it, and the page shows the
  session that its paired browser showed last. Only that one attempt is the
  user's. What the page does by itself afterwards displaces nobody.
- **Retry now** is no such act: the page connects by itself, only sooner.
- An attempt that fails and gives no reason leaves the last reason in the bar.
- 4007 is for a message that the protocol does not allow, whichever side
  found it. The page checks each message whole before it uses any of it: its
  length, its type, every field and each value's range (`page/src/checked.ts`).
  The page and its web monitor are of one build, so such a message is a fault
  of climon2, and trying again would only repeat it.
- With the web monitor stopped a page that is loaded anew is the browser's own
  error page: climon2 has no part in it.

What the page does not see: a field that is given twice in one message. The
browser's own reader takes the last one.

In `page/src/`, the table is `REASONS` in `loss.ts`, and `attempts.ts` acts
on it. A new field or value of a message is added to `checked.ts` with it: the
compiler asks for each field that `messages.ts` names.

### At most 16 web views

At most 16 web views are connected at once, of all paired browsers together
([#1383](https://github.com/jackgeek/climon2/issues/1383), `src/views/seats.rs`):

| What connects while 16 are | What happens |
|---|---|
| A page that its user opens, or a notification they tap | It is let in, and one other web view gives way. |
| A page that connects by itself | It is closed with 4005 and nobody gives way. |
| The same, while its own earlier connection still counts | It is let in, in its own place. |
| A connection that its page gave up, whose `hello` arrives late | It ends. The page's newer connection stays. |

**Which one gives way.** One that cannot be seen before one that can, and of
either kind the one used longest ago. Typing, the mouse, every request and
`acted` are uses. Reports are none, and neither is connecting again by itself.

**What becomes of it.** It is closed with 4005. Its session goes at once to the
web view that held it before, or is given up. The terminal has one line, such
as:

```text
c2 web: web view of "Phone" (9ce2277e) closed: more than 16 were open
```

A page that is refused has a record in the log and no line. In both cases the
page says `Closed because too many web views were open`, keeps what it shows
and makes no attempt to connect by itself. **Reconnect** makes one, as the
user's act, so it is let in and another web view gives way.

**The 15 seconds after a loss.** A web view whose connection was lost is not
connected, so it does not count among the 16. The web monitor keeps the
sessions of 16 lost ones at most, beside those that are connected. If other
web views took all 16 places meanwhile, its page is refused when it comes back,
and its session is kept for the rest of its 15 seconds.

**What sends nothing else.** Scrolling back, selecting text and opening a
panel send nothing by themselves. For these the page sends `acted`
([#2181](https://github.com/jackgeek/climon2/issues/2181),
`page/src/acted.ts`). It lists no such acts: it hears a click, a lifted
finger, the wheel and a key, and says `acted` when nothing that counts was sent
in the last 10 seconds. So a new part of the page needs nothing for it, but a
new message that the page sends *by itself* joins `OWN` there, as it joins the
list in `src/views/seats.rs`.

- A web view may count as used up to 10 seconds earlier than it was.
- A user who only looks at a web view, and touches nothing, does not use it.

### Memory for web views

What a web view may hold counts against the monitor's memory,
`monitor.limits.memory.total_bytes`
([#1384](https://github.com/jackgeek/climon2/issues/1384)). At its `hello` each
web view reserves all of it, 8,003,584 bytes by default
([what that is](../../docs/for-humans/behaviour/monitor/operational-limits.md#web-views-in-the-total)).
The monitor library keeps the one account (`Monitor::reserve`).

| When the memory is short | What happens |
|---|---|
| Sessions have history to spare | It is shortened from its oldest rows. |
| The user opened the new web view, and one fewer would make enough room | One gives way, in the order of [At most 16 web views](#at-most-16-web-views), with 4005. |
| Anything else | The new one is closed with 4006 before it is told anything. |

The terminal has one line for each, which names the setting to raise:

```text
c2 web: web view of "Phone" (9ce2277e) closed: no memory for another. Raise monitor.limits.memory.total_bytes.
c2 web: web view of "Phone" (9ce2277e) refused: no memory for it. Raise monitor.limits.memory.total_bytes.
```

The page does not name it. It says `The web monitor has no room for another web
view`, and makes no attempt to connect by itself. **Reconnect** makes one, as
the user's act, so one web view gives way to it if that makes enough room.

- `c2 web` does not start with a total that cannot hold one session and one web
  view at once.
- Sessions that are connected before a web view may leave no room for it:
  nothing is kept free for the first one.
- A web view in the 15 seconds after its loss reserves nothing. Its page needs
  room again, so it can find none.

### A page has its session back

A page that connects again by itself has its session back if nobody took it
([#1388](https://github.com/jackgeek/climon2/issues/1388)):

| What became of the session | What the page shows |
|---|---|
| Its 15 seconds are not over, or the web monitor had not found the connection lost yet | The session, at once. The web monitor controlled it all along, and nobody saw it change hands. |
| It was yielded after the 15 seconds, and nobody had it since | The session |
| Another web view or another client took it, also if that has left it again | The take control screen |
| The page had only the take control screen | The take control screen |
| It ended | Its history |
| It was deleted | No session, and no error |
| The web monitor was started again | The take control screen: a new web monitor has no memory of who had what |

**Who can have it back.** Only the page that had it. A page makes a random
identifier as it loads, keeps it in its memory and gives it in each
[`hello`](../../docs/for-humans/protocol/web-view/hello.md). The web monitor
knows a page by its identifier and its paired browser together
(`src/showing/coming.rs`). Another tab, a page that was loaded again and
another paired browser are other pages. So of two tabs that connect again at
once, the one that had the session has it back, whichever comes first.

**How.** `src/library/resuming.rs` makes the new web view the same holder in
the monitor library as the page's earlier web view, and the earlier
connection ends. For a page that comes later the web monitor remembers which
holder it was, for the latest 64 pages. The monitor library alone decides
whether that holder has the session back (`Choice::Return`): the web monitor
has no rule of its own beside it.

The page is told its state once it is known how the session stands, so its
first `selection` names the session and nothing flashes on the way.

What it promises:

- A page that connects by itself, and that its user saw all along, takes a
  session from nobody. One that is hidden and seen again
  [takes its session, once](#showing-a-session).
- A hidden page stays connected and keeps its session while its browser lets
  it answer. A phone may stop a hidden page; its connection is then lost as
  any other is.
- Coming back acknowledges no attention, and sends nothing that was typed or
  chosen during the loss.
- A panel that was open stays open over the session, the confirmation of a
  Delete too, and the session counts as covered until it closes.

What it does not promise: a page that had only the take control screen loses
its place among those that a session goes back to
([#1369](https://github.com/jackgeek/climon2/issues/1369)) when its
connection is lost.

### Session rows and their search

The sidebar and the large list show the same sessions in the same order, the
monitor's ([#1342](https://github.com/jackgeek/climon2/issues/1342)). A row
says how its session stands as a pill of text, in the
[agreed colours](../../docs/for-humans/behaviour/web-monitor/acceptance-interface.md#status-colours-and-letters).
Two rows can stand out, for two reasons:

- The **selected** row is that of the session the web view shows. It has a
  frame in the session's colour.
- The **highlighted** row is the one that `Enter` chooses. It has a blue
  fill. Highlighting a row chooses nothing. In the sidebar it is the row that
  has the keyboard. In the large list the keyboard stays in the search.

| Key | In the sidebar | In the large list |
|---|---|---|
| Up, Down, `PageUp`, `PageDown` | Move the highlight, which stops at both ends. | The same. |
| `Home`, `End` | Highlight the first and the last row. | Move the cursor in the search. |
| `/` | Opens the large list, whose search has the keyboard. | Is typed into the search. |
| `Enter` | Switches to the highlighted session. | The same, and closes the list. |

What it promises:

- **The search is the TUI's.** Each character of the query must be in the
  text `status machine: name • title`, in order and whatever its case. The
  page is tested against the file of cases that the
  [monitor library](../climon2-monitor/README.md) generates from its own
  search. The search leaves rows out and never reorders them.
- **A paste is one line of text.** Its line breaks and tabs become spaces, and
  it runs nothing.
- **After the user's own Delete the neighbour is highlighted.** It is the row
  that comes to the deleted one's place, else the one before it. The search
  counts: only a row that it finds is a neighbour. In the sidebar that row
  gets the keyboard. It is the TUI's rule
  ([#2211](https://github.com/jackgeek/climon2/issues/2211)).
- **No other row takes the place of one that goes in any other way.** When a
  session is deleted from elsewhere, or the search finds it no more, nothing
  is highlighted and `Enter` does nothing until the user moves or changes the
  search. A row that only moves keeps the highlight and the keyboard.
- **A machine is no text of a session's.** A remote session's machine has a
  place of its own, in the sidebar as plain text and in the large list as a
  chip. A session of the serving machine has none.
- **Nothing is kept.** The search and the highlight are gone when the list
  closes, and with everything else when the browser is revoked.

What the page decides is in `page/src/`: `search.ts` holds the query and what
it finds, `browsing.ts` the highlight, and `rows.ts` the texts of a row. For
the lists to come, `matches` and `Query` in `search.ts` know nothing of
sessions. `list.ts` draws the rows of both lists, and `large-list.ts` joins
the large one to the document.

What it does not do yet:

- The most a search holds is 4,096 bytes, the default of
  `monitor.limits.ui.search_bytes`. The web monitor does not tell the page
  another value that the user has set.
- The web monitor is not told which row is highlighted.
- Deleting and annotating the highlighted session come with their own
  tickets.

### Remote sessions and links

A hub's web monitor lists the sessions of its
[relays](../../GLOSSARY.md#monitor-links) beside its own
([#1408](https://github.com/jackgeek/climon2/issues/1408)). The page shows
which machine a session is on, and whether the link to that machine is up.
Typing goes to the selected session, so this is what tells the user which
machine they type into.

- **A machine's name is the web monitor's own.** It is the name that the hub
  remembers the relay by. No session and no relay can set or change it. A
  session reference begins with its relay's key, and the page tells a relay's
  session from a local one by that and by `machine` being null, never by a
  name. A relay may be called `local`.
- **A machine is a chip.** Everywhere but the sidebar the name is drawn in an
  element of its own, on a ground that no session text has: in the header and
  on the strip before the label, in the large list, in a toast and in the
  Delete confirmation. The page writes session text beside it, in another
  element, and never inside it. In the sidebar the machine is plain text in a
  place of its own. A local session has no chip.
- **The links slot** in the header has one mark for this machine and one for
  each relay, in the order of the links dialog. The mark of the selected
  session's machine is filled. After the marks comes that machine's name: a
  chip for a relay, and the plain word `local` for this machine. The slot is
  as wide whichever is named. It shows only while there is a relay. Its
  accessible name says the same in words.
- **A link that is down** has a red mark that is struck through, and the
  accessible name says which link is down. On the strip one mark shows with
  the count of links that are down, `○ 2`, and only while one is down or
  changes are not followed.
- **Changes not followed.** While the web monitor cannot follow changes to
  the relays, the slot says `changes not followed`.
- **A link toast.** When a link goes down by itself, or its relay asks to be
  paired again, every web view shows one toast with the relay's chip and the
  label that its sessions now show, in that label's colour. A link that comes
  back raises none, nor does one that the user disconnected. No notification
  is sent for it.
- **One monitor to a relay.** The web monitor has one link to each relay,
  whatever the number of its web views.

The sessions of a link that is down show their retained history, read-only,
as [a session that is not connected](#reading-a-session-that-ended-or-is-not-connected)
does.

`src/library/links.rs` tells the web views of the relays
([`relays`](../../docs/for-humans/protocol/web-view/relays.md)) and raises
the link toast. In `page/src/`, `relays.ts` decides what the slot and the
strip say, and `links-slot.ts` draws the slot.

What it does not do yet:

- No toast says that changes are not followed. The slot says it.
- A header with very many relays shows the first marks alone. The name stays.

### The links dialog

Every web view has the links dialog of the terminal monitor
([#1409](https://github.com/jackgeek/climon2/issues/1409)): the relays, and
pairing with one, editing, disconnecting, reconnecting and forgetting it. It
opens from the command Monitor links, from a press on the links slot or on
the strip's mark of the links, from a tap on a link toast, which opens it
on that toast's relay, and from a relay command that is chosen in
[the palette](#the-command-palette).

- **A table when wide, cards on a phone.** The wide layout lists name, state,
  version, address and the day last linked in columns. The phone layout
  lists a card for each relay with its name and state. The highlighted relay
  is expanded in both: its key fingerprint and the day it was paired, why
  its link is down, and its commands as buttons. On a phone the expanded
  card says the other columns too, and Pair is at the bottom edge of the
  sheet.
- **What applies is the web monitor's to say.** A row of
  [`relays`](../../docs/for-humans/protocol/web-view/relays.md) names the commands that apply to its relay now,
  and the page offers those and no others. The keys of the relay commands
  act while the dialog has the keyboard and no form is open.
- **Forms.** Pair asks for the address and the PIN, or for the PIN alone of
  a relay that forgot this monitor. A new relay is then named, beside its
  suggested name and its fingerprint. Edit sends only what changed. Forget
  asks first, with Cancel focused.
- **The PIN.** Its field shows a mark for each digit and has nothing that
  shows the digits. It is no part of a form that a browser submits or
  remembers. The page's logic is handed the PIN as it is submitted and keeps
  nothing of it. The field is emptied when its form closes, when the pairing
  succeeds, when the dialog closes and when the connection is lost, and it
  takes no PIN while the connection is lost. A note beside it says that a
  provider of the connection could see it. The web monitor reads the PIN as
  its digits where the message arrives, uses it for the one pairing, and
  writes it in no record.
- **A pairing is the web monitor's.** Once submitted it ends the same
  whether or not its web view stays. One runs at a time for the whole web
  monitor: a second is refused with `a pairing is already under way`, and
  its form stays as it was filled.
- **A relay is told by its key.** A form stays with the relay it was opened
  for. When that relay is forgotten from elsewhere, the form closes and the
  dialog says `this relay is no longer remembered`; a request that was sent
  already is answered with the same words.
- **A relay command in the palette only opens the dialog**
  ([#1958](https://github.com/jackgeek/climon2/issues/1958)). While the
  dialog is closed the palette lists the five relay commands as ones that
  can run, each with its key there, such as `P in the dialog`. Pair relay
  opens the dialog on the form for a new relay, whichever relay is
  highlighted. Edit, Disconnect, Reconnect and Forget open it with the
  keyboard on that command's button. Up and Down choose the relay, and Enter
  or Space presses the button. Nothing is asked of the web monitor before
  that, and Forget still asks first, with Cancel focused. Where the
  highlighted relay has no such button, where no relay is remembered, and
  once the connection is lost, the keyboard is on Close.
- **The keyboard stays in the dialog.** The button of a command keeps it
  while the list changes around it. When the button goes, because the
  command applies to the highlighted relay no more, Close has it. Left and
  Right go along the buttons under the list, Pair the last of them.
- **A tap outside** closes the list, cancels the confirmation of a Forget,
  and does nothing over a form. Escape closes a form, and then the dialog.
- **Records.** Each pairing, edit, disconnect, reconnect and forget that a
  web view asked for is one record in the general log, done or not, with the
  browser's name and browser ID and the relay's name and fingerprint. A
  relay that was paired with or forgotten is one line on the terminal too.
  Every web view is told the change in `relays`, with no toast. One request
  leaves no record: a second pairing from the web view whose own pairing
  runs. Its connection refuses it and asks the web monitor nothing.

The requests are [`relay_pair`](../../docs/for-humans/protocol/web-view/relay-pair.md),
[`relay_edit`](../../docs/for-humans/protocol/web-view/relay-edit.md),
[`relay_disconnect`](../../docs/for-humans/protocol/web-view/relay-disconnect.md),
[`relay_reconnect`](../../docs/for-humans/protocol/web-view/relay-reconnect.md) and
[`relay_forget`](../../docs/for-humans/protocol/web-view/relay-forget.md). `src/linking.rs` reads them,
`src/views/linking.rs` asks them of the thread that owns the monitor
library, `src/library/linking.rs` makes each change and follows the one
pairing, and `src/records/linked.rs` records them. In `page/src/`,
`linking.ts` decides what the dialog shows and asks for,
`relay-commands.ts` which commands are a relay's and where the keyboard is
when the palette opens the dialog for one, and `links-dialog.ts` draws it.

What it does not do yet:

- While changes to the relays are not followed, the dialog says so and not
  why. The reason is in the web monitor's log.
- A pairing that ends after its web view's connection was lost is told to
  that web view only by the list of relays.
- The links slot and the strip's mark are pressed with a pointer. The
  keyboard opens the dialog by the command's key or from the palette.

### Text that another party supplied

A session, a relay, a machine and another browser give the page text: names,
titles, notes, statuses, addresses, releases, fingerprints, reasons and the
words of a toast. The page shows each as those characters
([#1410](https://github.com/jackgeek/climon2/issues/1410), WTERM-03 and
[THR-07](../../docs/for-humans/threat-model.md#thr-07)):

- **One module writes it.** `page/src/supplied.ts` holds the list of every
  place that shows such text, and the only functions that write one: `plain`
  for the text of an element, `filled` for a field, `labelled` for a tooltip
  and a spoken label, and `sink` for a place whose rows a drawing file writes
  cell by cell, such as the picture of [Snapshot mode](#snapshot-mode). Each
  marks its element with the name of its place.
- **Nothing becomes markup.** The page writes text as text. No statement in
  it makes markup, script, style or an address from text.
- **A place keeps its direction to itself.** A text that stands alone is
  drawn in the direction of its own letters, and no character in it reorders
  what stands beside its element.
- **Inside a sentence the characters go.** Where the page, or the web
  monitor, writes a supplied text into a sentence of its own, such as
  `Some keys may not have reached build.`, it leaves out the characters that
  change the direction of writing. `undirected` does that in the page and
  `board::undirected` in the web monitor, which also takes them out of a
  notification's title.
- **A cut ends with `…`.** A place that has less room than its text cuts it
  and says so.

Three limits are stated:

- The label of a session that has a name and a title is one text,
  `name • title`, in the toast and in the confirmation of a Delete. Its two
  parts are not kept apart from each other.
- The names of commands, their groups and the spellings of keys are the web
  monitor's own words, from the key bindings file of the user who runs it.
  They are no supplied text.
- What a session draws is xterm.js's, under [the rules for a session's
  bytes](#what-it-promises-and-what-it-does-not).

A place that a later change adds must be written through `supplied.ts`:
`page/tests/supplied.test.ts` reads the page's source and fails on a
statement that writes text any other way, unless the file's count of such
statements, all of the page's own words, is the one the test states.

### What the document shows by itself

Two things need no script
([#1348](https://github.com/jackgeek/climon2/issues/1348)), and both are in
`index.html` and `main.css`:

- **The load screen.** Every load shows the logo centred on black. It holds
  for a second from when the browser first draws it, fades over 0.6 seconds
  and is gone, whether or not the script has started. It never takes a
  click, which goes to the page under it: WebKit can leave the fade unended,
  and the load screen would lie there unseen and take every click
  ([#2287](https://github.com/jackgeek/climon2/issues/2287)).
- **The text for a script that did not start.** Under the load screen the
  document says `climon2 could not start in this browser.` and to clear the
  site's data and reload the page. The script removes the text when the
  page starts, or when it shows the card of [a page with no secure
  context](#a-page-with-no-secure-context) in its place. On an ordinary
  load that is while the load screen covers the page. A page that takes
  longer to start than the load screen lasts leaves the text in sight until
  then, and a page that [stops under another program's
  worker](#a-page-under-another-programs-worker) leaves it for good
  ([#2129](https://github.com/jackgeek/climon2/issues/2129)).

The text also stays when the browser refuses the script or the stylesheet,
because its bytes are not those whose hash the document states
([#1367](https://github.com/jackgeek/climon2/issues/1367)). A refused script
never runs. A script whose stylesheet was refused starts nothing
(`page/src/secure.ts`): it removes no text, makes no key, opens no
connection and asks the web monitor for nothing.

The manifest names the page `climon2` and opens it as an app of its own, with
no browser bars (`standalone`), on the page's dark background. Its icon is
one design, at 192 and 512 pixels, and the larger is also the icon that a
system may cut to its own shape.

### The pairing page

A browser that kept no key, and one whose key the web monitor refuses, is
shown the pairing page and nothing else
([#1336](https://github.com/jackgeek/climon2/issues/1336)). It is one card
with a box for each character of the
[pairing code](../../GLOSSARY.md#web-monitor):

1. **The code.** It is typed in any case, with a space or a hyphen between
   its groups or with none, or pasted whole into any box. What a code cannot
   hold fills no box. Enter, or the `Pair` button, enters it.
2. **The key.** The page makes an ECDSA P-256 key pair whose private key
   signs and cannot be exported, by this page's script or any other, and
   sends its public key with the code
   ([ADR 0018](../../docs/adr/0018-web-credential-is-a-non-exportable-signing-key.md)).
   With it goes a suggested name, such as `Safari, iPhone`: the browser and
   what it runs on, as far as the browser says.
3. **The check number.** While it waits the page shows the key's
   [check number](../../GLOSSARY.md#web-monitor) as text, in two groups of
   three, with `Waiting for approval`, and asks every two seconds what
   became of its pairing. For a pairing that a paired browser started it
   says `Waiting for approval in <name>`, with that browser's name as text.
4. **Paired.** Once the pairing is approved where it was started, the page
   keeps the key pair, signs in with it and shows the web view. A pairing
   that was refused, cancelled or left unanswered brings the boxes back with
   a line that says so.

Under the boxes a browser that has passkeys is offered Pair again with a
passkey, which pairs it with no code
([Passkeys in Settings](#passkeys-in-settings)).

A page opened by the link of a QR code, `<address>/#pair=<code>`, takes the
code out of its address before it does anything else
([#1354](https://github.com/jackgeek/climon2/issues/1354);
`page/src/link.ts`): it puts the address without the code in place of its
own, in the same entry of the tab's history, and only then reads its
storage, opens its database or sends a request. The code is entered once,
as if it had been typed, when the pairing page is shown; a browser that is
paired signs in and the code is dropped. What follows `#pair=` and is not
exactly a code's 8 characters is taken out and not entered, and a code that
could not be taken out of the address is not used. No request carries the
code in its address: a browser sends nothing after a `#`. A page that
[does not run](#a-page-with-no-secure-context) comes before this: it leaves
its address as it was opened and enters nothing.

The key pair is one record of one IndexedDB database, `climon2`, and it is
all the page keeps in the browser: no cookie, nothing in local storage, no
cache, and in session storage only the marker of one reload, of [a page
that is out of date](#a-page-that-is-out-of-date) or of [a page under
another program's worker](#a-page-under-another-programs-worker). It is kept only when the browser is
paired, so a pairing that fails leaves a key that was kept before in place.
The page opens the socket and signs in with a kept key before it shows
anything; close code 4003 brings the pairing page. When a kept key is
refused, at sign-in or later, the page discards the list of sessions and the
terminal with all it showed, and the pairing page says `This browser is no
longer paired with this web monitor. It was revoked, or went unused too
long.` ([#1355](https://github.com/jackgeek/climon2/issues/1355)). The key
stays where it was kept until the browser is paired again, or until the
user chooses Forget this browser, which the page offers under that sentence
([Paired browsers in Settings](#paired-browsers-in-settings)).

The check number shows that the browser being approved is the one in front
of the user, provided that browser shows climon2's own page: the
[threat model](../../docs/for-humans/threat-model.md#how-a-browser-is-paired)
states this limit. A key that cannot be exported can still be used by any
script that runs on the page, which is why the page runs only its own files.

What the page decides is in `page/src/`, apart from the browser: `pairing.ts`
(the pairing, from the code to the kept key), `signin.ts` (the challenge and
its answer), `versions.ts` (a page that is out of date), `secure.ts` (a page
with no secure context), `credential.ts` (the
key, the check number and the bytes that are signed), `store.ts` (where the
key is kept), `code.ts` (the boxes) and `name.ts` (the suggested name).
`page/tests/` holds their unit tests, which the quality gate scores and
mutates. `main.ts` and `pairing-page.ts` join them to the document and are
covered by the page tests.

### A page with no secure context

A browser gives a page a secure context at an `https://` address and at
`localhost`, and nowhere else. The page needs one for its key, so opened
anywhere else it does not run
([#1353](https://github.com/jackgeek/climon2/issues/1353)). The script asks
the browser first, before it makes any other part of the page. Told no, or
told nothing, it shows one card and does nothing more: it opens no database,
reads and keeps nothing, makes no key, opens no socket, sends no pairing
request and leaves its address as it was opened, with whatever a link put
there. The card says:

> **climon2 cannot run at this address.**
> The browser lets climon2 keep this browser's key only at a secure address,
> and this one is not.
> Open climon2 at an address that begins with `https://`, or at
> `http://localhost` on the machine that serves it.

The web monitor serves plain HTTP on loopback and the transport supplies
HTTPS ([ADR 0017](../../docs/adr/0017-web-monitor-serves-plain-http-on-loopback.md)),
so this is what a user sees whose transport supplies none. The page's refusal
is for that user. It does not keep what such a transport carries from
whoever can read it. The
[threat model](../../docs/for-humans/threat-model.md#how-the-web-monitor-is-reached)
states what a transport and its provider are trusted with.

### A page under another program's worker

Before it signs in, each time it starts, the page unregisters every worker
but the notification worker and deletes every cache (`page/src/foreign.ts`;
THR-19). The notification worker's scope holds no page, so a worker that
controls the page is another program's, and it goes on controlling the page
until the page is loaded again. A page that finds itself controlled does
nothing else on that load: it takes no pairing code out of its address,
shows no pairing page, asks for nothing and does not sign in.

1. The page asks the browser to remove the workers, waits for its answers
   and then asks which are left. When none of another program is left, the
   page leaves a marker, `released`, in the tab's session storage and
   reloads. The marker holds nothing else.
2. The next page is under no worker. It takes a pairing code out of its
   address, deletes the marker and starts.
3. A page that is under a worker and finds the marker deletes it and stops.
   So does one that finds a worker of another program still registered, or
   whose browser does not say which are left, or whose tab allows no
   session storage. The document goes on saying that climon2 could not
   start in this browser and to clear the site's data. A reload by the user
   tries once more.

What is left decides, not what the browser answered to each request
([#2129](https://github.com/jackgeek/climon2/issues/2129)). A browser may
remove a worker by itself just before the page asks. It then lists none, or
answers that there was nothing to remove, and one reload frees the page all
the same. Nothing rests on that reload: only a page that no worker controls
starts, and the marker allows one reload and no more.

### A page that is out of date

A page of another build than the web monitor's gets close code 4000 in place
of a challenge, and status 409 for a pairing request
([#1390](https://github.com/jackgeek/climon2/issues/1390)). It then reloads
itself, once:

1. It leaves a marker, `reloaded`, in the tab's session storage and reloads.
   The marker holds the reference of the session that the page showed last, if
   it showed one, and nothing else.
2. The next page deletes the marker as it reads it. If the web monitor takes
   that page, all is as at any load, and a later upgrade reloads it again.
3. If that page is of another build too, it stops. It says
   `This page is out of date.` with a Reload button, which has the keyboard,
   and shows and asks nothing else.

The page that is loaded so **comes back as one that lost its connection does**
([#1417](https://github.com/jackgeek/climon2/issues/1417)): it has its session
again if nobody took it meanwhile, and otherwise shows the take control screen.
One whose page before it showed no session shows the sessions list. A reload
that the user makes is their act, as opening the page is.

A page whose browser allows no session storage stops at once: it could not
tell the next page that it had reloaded. A pairing that was under way is not
taken up after the reload: the boxes for a code are shown again. A browser that
is paired after such a reload opens the page as any newly paired one does.

### A page that holds text after an upgrade

A page of another build does not reload itself while it holds text that its
user typed and that a reload would lose
([#1417](https://github.com/jackgeek/climon2/issues/1417)):

| Where the text is | What counts |
|---|---|
| [The composer](#the-composer) | The draft, and an earlier insert that was changed in the field and not inserted again. Line ends alone do not count. |
| [The annotations editor](#the-annotations-drawer) | A name or a note that differs from what is stored, one that the user emptied too, and one whose save was not answered. |

The page then shows a card in place of the web view: `climon2 was upgraded.
Reload to continue.`, each text in a field that can be read, selected and
copied but not changed, and **Reload**.

- **It waits without end**, and makes no attempt to connect. Also a page that
  [was emptied](#emptying-the-page) before it learned of the upgrade shows the
  texts.
- **Nothing of a session is left on the page.** The card says under which field
  a text was, and not of which session.
- **The first text has the keyboard, not Reload.** So what the user is typing
  as the card comes presses nothing. Tab goes to Reload.
- **Reload discards the texts**, as the card says. It opens the page anew: the
  page goes to the session that its paired browser showed last.

What it does not keep: a colour whose save was not answered, what was typed
into any other field, such as a new browser's name, and a paste that was on its
way as the web monitor restarted. The last has left the composer's field.

`page/src/versions.ts` decides between the reload, this card and the page that
is out of date, and `page/src/upgraded.ts` draws the card.

### A page that cannot draw

An error that the page's script did not catch while it shows a web view leaves
a page whose picture may be wrong and stays wrong
([#1374](https://github.com/jackgeek/climon2/issues/1374);
`page/src/failing.ts`). The page then takes everything of the web view out of
the document, ends its connection, and says `This page cannot draw.` with a
Reload button, which has the keyboard. It does not reload or connect by
itself, however long it is left. For the web monitor it is a page whose
connection was lost, so its session is free
[after 15 seconds](#showing-a-session). Nothing else is
affected: no other page and no session is told.

An error of another script, such as a browser extension's, and a notice of
the browser's that holds no error, do not count. Before the page has signed
in, and once it shows the pairing page again, there is no web view and nothing
counts. The page draws with elements alone and asks for no graphics context,
so there is none for a browser to take from it.

## What it promises, and what it does not

- It listens on loopback only, and no setting names another address.
- A name, a note and a colour reach a browser only within the limits of a
  session daemon, and reach a session from a browser only within them. A
  refusal never repeats a value, and no name or note is written to the log.
  It does not decide who may change a session's annotations: every web view
  of a paired browser may, for every session.
- The reason a session's daemon or a relay gives for not storing a value is
  passed on as plain text, cut to 24,000 bytes. It is that party's text, and
  the web monitor does not judge what it says.
- It answers with a file of its page, with the redirect to `localhost` or
  with one fixed refusal, and no refusal or redirect repeats anything the
  request held.
- It serves only a request whose `Host` is `localhost` or exactly a public
  address the user listed. It learns no address from a request, and a
  forwarded host header can only refuse one.
- A key works only at the address its browser was paired at. An address
  change never carries a pairing with it.
- When it starts it says, for each public address, who can read its
  traffic, and where a transport reported it, whether anyone can reach it.
  Of an address the user listed it knows nothing, and says so: it cannot
  tell whether that address is open to anyone. It always starts, and never
  refuses a transport for what it lets through.
- It serves `localhost` on any port a request names, so it cannot tell
  whether another program forwards to its port, and its start says so. It
  never finds out by itself where it can be reached.
- A flag replaces a setting for one run, and an address a transport
  reported is served for one run. Neither is written to `config.toml`.
- It does not check that the transport stops when the web monitor does. It
  advises the user to stop it.
- It cannot tell a transport that rewrites the address headers, and says
  nothing of it, from a program on the same machine. Such a transport is not
  supported. What it carries is held to the rules for `localhost`.
- Every answer carries the fixed headers. None carries a header that lets
  another site read it, a `Server` header, `Strict-Transport-Security`, a
  cookie or `Service-Worker-Allowed`.
- The `Host` and `Origin` checks are one layer of several. A program on the
  same machine can send any header it likes, so no check of a header says
  who is asking: the credential will
  ([#1333](https://github.com/jackgeek/climon2/issues/1333)).
- The content security policy forbids the page's script to turn text into
  markup or script, in browsers that support that rule. A page test
  (`crates/climon2-e2e/browser/tests/policy.spec.ts`, WREQ-11) loads the
  page in Chromium, Firefox and WebKit, at `localhost` and through the
  transport stand-in, pairs, shows a session and uses the page: every
  request goes to the web monitor's own address, the page breaks none of
  its policy, and the browser refuses text turned into markup.
- The page runs only the script and the stylesheet whose hashes its
  document states. This holds for a file changed on its way to the browser.
  It does not hold against whoever can change the document itself: a
  transport that reads the traffic can, and so can a program that answers
  at the web monitor's address
  ([threat model](../../docs/for-humans/threat-model.md)).
- The policy allows styles that a script writes into the page, because
  xterm.js writes some and has no option not to
  ([ADR 0021](../../docs/adr/0021-web-view-runs-only-its-own-code-and-xterm-js.md)).
  A page test (WREQ-12) runs the page without that permission and fails
  once xterm.js draws correctly without it, so that the policy can then be
  tightened.
- A report of a policy violation changes nothing but the log, whatever it
  holds, and the log grows by at most 17 records a minute for all of them.
  The web monitor cannot tell whether a report is true: a browser said it.
- The permissions policy names only features that a browser has on some
  platform. Chromium on Linux has no Web Bluetooth and no Web Share, and
  says in its console that it does not know those two names. They stay
  denied, because Chromium has both on Windows and macOS.
- A connection that has not signed in holds one of 64 places, for 10
  seconds at most. A newer connection is never turned away for want of a
  place: it takes the oldest one's. No request is refused for arriving too
  often. A web view that is connected holds none of these places, and
  nothing a visitor does closes it. This is the web monitor's part of
  [THR-13](../../docs/for-humans/threat-model.md#thr-13).
- The 10 seconds also end a file of the page that a slow connection has not
  taken by then. The browser asks again.
- The page it serves is the one compiled into it. No argument, setting,
  environment variable or file makes it read a page file from disk.
- It serves no source map.
- The document does not yet state a hash of its script and stylesheet
  ([#1367](https://github.com/jackgeek/climon2/issues/1367)).
- The pins say which Bun and which package files a build uses. They do not
  say that those files are free of faults: that rests on their publishers,
  and on the review that each upgrade gets.
- The same Bun release is pinned for each platform, but nothing here
  proves that two platforms build the same bytes. A build is compared only
  with another on the same machine.
- The `web` folder and its files are readable by their owner alone.
- A browser is paired only by the approval of the terminal's user. Entering
  the code admits nobody, and an approval that cannot be saved admits nobody.
- A pairing code works once, for one key, for two minutes, and the fifth
  wrong code cancels it. One is outstanding at a time. It is shown on the
  terminal of the command that asked and written nowhere.
- A code that a browser entered waits five minutes for the user's answer.
  It ends when the user answers, the command ends, a newer pairing starts
  or the five minutes are up, and in the last case nobody is paired. The
  browser that waited is told that its time ran out; no other browser is.
- `c2 web pair` sends an approval only for a press of its Approve button:
  a click that goes down and comes up on the button, or Enter with the
  button chosen. Cancel is chosen at the start. What was typed or clicked
  before the buttons were drawn is dropped. Pasted text chooses and
  presses nothing, where the terminal marks a paste (bracketed paste): its
  characters go into the name. A terminal that does not mark a paste
  gives it as keys. The buttons stay where they
  are whatever the browser called itself.
- Approve can be pressed, by a key or by a click, only while the terminal
  shows the address, the check number and both buttons whole, as the dialog
  was last drawn. A terminal too small for that shows no part of the
  dialog: it says that it is too small, reports no clicks, and only Escape
  and Ctrl+C do anything there. Keys from a terminal that changed its size
  count for nothing until the dialog is drawn for the new size, and it is
  drawn then with Cancel chosen.
- The command gives the terminal back as it was when it ends, a signal and
  a panic included. A process that is killed outright cannot.
- `browsers.json` holds public keys only. A file that cannot be read as the
  list is a failure, never an empty list: nothing is paired and nothing in
  it is changed.
- The command socket trusts every process of this user, and no other. On
  macOS and Linux the peer's user is checked on each connection, by both
  ends. Nothing more tells one program of the user's from another.
- `POST /pair/status` says `paired` only to the key of the latest approval
  since the start. It never says whether some other key is paired.
- The check number is six digits. It shows the user which browser entered
  the code, and it is no secret: anyone with the public key can work it out.
- A limit on how often codes may be tried across pairings comes with
  [#1350](https://github.com/jackgeek/climon2/issues/1350). A paired
  browser can sign in
  ([#1333](https://github.com/jackgeek/climon2/issues/1333)) and is told what
  every session is called, runs and notes
  ([#1337](https://github.com/jackgeek/climon2/issues/1337)). It can select
  any of them, take control of it and type into it
  ([#1339](https://github.com/jackgeek/climon2/issues/1339)).
- Any program on the machine can connect to a loopback port, whichever user
  runs it. Nothing here tells one from another yet.
- Whether a program that listens on every address at once also holds the
  loopback port is the operating system's rule. On Linux it does, and the
  start finds the port in use.
- The 64 places and the 10 seconds bound what visitors hold. They do not
  promise a place to a connection that has not signed in yet: while newer
  connections keep arriving, one that is still loading the page, pairing or
  signing in can lose its place, and its browser then tries again. What was
  displaced is counted in the minute's summary.

## On Windows

`c2 web` runs there as it does on macOS and Linux
([#1433](https://github.com/jackgeek/climon2/issues/1433)), with the protection
that [ADR 0025](../../docs/adr/0025-web-monitor-windows-security.md) records.
The crate holds no platform code
([ADR 0003](../../docs/adr/0003-platform-and-shell-seams.md)): what differs is
in `climon2-platform`.

- **Its addresses are its own.** While it runs, no other program binds
  `127.0.0.1` or `::1` at its port, whatever the program asks for and whoever
  runs it. When another program has one of them, `c2 web` does not start.
- **How it stops.** Ctrl+C and Ctrl+Break in its console stop it with 130. A
  console that closes, a sign-out and a shutdown stop it with 129. Windows has
  no termination signal, so nothing gives 143. Windows ends a process that has
  not stopped some seconds after the console closes. A web monitor ended so
  leaves its state file, as a killed one does.
- **Its output may go anywhere.** Windows says of a console alone whether it
  takes a line, so a file or a pipe counts as taking every one. A console
  takes none while its user selects text in it: the web monitor serves on
  meanwhile, and does not wait for it when it stops. A console paused with
  Ctrl+S does not say so, and can hold up the stop for 5 seconds.

- **Another account gets nothing** (WREV-07-W, WCMD-07-W,
  [#1434](https://github.com/jackgeek/climon2/issues/1434)). Each file the web
  monitor keeps, and each folder that holds one, carries exactly the private
  descriptor: the user as owner, and an access list that names the user alone.
  The command socket has the access list of its folder, the runtime directory.

- **Public addresses are served as elsewhere**
  ([#1437](https://github.com/jackgeek/climon2/issues/1437)): each one that is
  listed or that a transport reports, exactly as it is written, and no other.
  They change nothing of where it listens, which is loopback alone. It starts
  no program for a transport: this release has no transport plugin.

- **Notifications go out as elsewhere**
  ([#1439](https://github.com/jackgeek/climon2/issues/1439)): over HTTPS, to
  known and listed push hosts alone, with no redirect followed, and with the
  push service's certificate checked against the compiled-in authorities,
  never against Windows' certificate store. The notification key and the file
  of subscriptions carry the private descriptor and are replaced whole.

- **It restarts for an upgrade** as [described above](#the-restart-on-windows)
  (WLIFE-03-W, [#1438](https://github.com/jackgeek/climon2/issues/1438)).

- **Everything else holds as elsewhere**
  ([#1440](https://github.com/jackgeek/climon2/issues/1440)). Every scenario of
  the Web layer runs on Windows, or a Windows form of it does; the
  [acceptance documents](../../docs/for-humans/behaviour/web-monitor/acceptance.md#windows)
  say which test file shows each. A log that Windows does not let it write is
  told of once, as a full one is.

No test selects text in a real console, nor signs a user out or shuts the
machine down.

What the web monitor keeps is looked at before each use, on every platform. A
file of paired browsers, passkeys, subscriptions or the notification key, the
state file, a lock, or a folder that others than its user can reach is
refused by its name and left as it is, never repaired. A changed `logs` folder
refuses `c2 web` too, because the CLI that starts it keeps a log there. Two
things are not refused so:

- `web-preferences.toml` and `keybindings.toml`, which the user may write by
  hand and which let nobody in. What the web monitor writes there is private.
- The command socket's connections, one by one. The runtime directory is
  looked at when `c2 web` starts and each time a command connects, not at each
  connection that the web monitor takes. On macOS and Linux it checks who
  connected. Windows reports nobody, so there the directory's descriptor is
  the only barrier, and the part of WCMD-07 that gives the web monitor another
  user's identity has no Windows form.

Whoever Windows lets past every access list, such as an administrator, is not
kept out ([ADR 0025](../../docs/adr/0025-web-monitor-windows-security.md)).

## Dependencies

Its third-party crates are the closed list of
[ADR 0024](../../docs/adr/0024-web-monitor-links-a-closed-list-of-crates.md):
`httparse`, `serde_json` and `tracing`; `p256`, to accept a browser's key only
when it is a point on the curve; `sha2`, for the check number and the browser
ID, and in its build script, which checks the pinned Bun with it; and
`base64`, for keys in JSON; `serde`, to refuse a JSON object that names a
member twice; and `tungstenite`, for the WebSocket once a request has been
upgraded, with its `handshake` feature alone. The signature check is
`p256`'s. A notification is sealed with `p256`'s key agreement, `hkdf` and
`aes-gcm`, the last with its `aes` feature alone, and its token is signed
by `p256`. It is carried to a push service by `ureq`, built with its
`rustls` feature alone, which brings `rustls`, AWS-LC and `webpki-roots`;
the web monitor names none of those three itself. A passkey's attestation object is read by `ciborium` and its
public key by `coset`, and the challenge of a pairing with a passkey is
made and checked with `hmac`. Randomness comes through the platform crate's
seam. It never depends on the virtual terminal
crate, Ratatui or the relay. The architecture guard
(`xtask/tests/architecture.rs`) holds all of it.

The page's own packages are `@xterm/xterm`, `@xterm/addon-fit` and
`@xterm/addon-unicode11`, and `page/package.json` lists nothing else. The
icons in `page/src/index.html` are shapes copied from Fluent UI System Icons.
The licences of the packages, the font and the icons are in
`pins/THIRD-PARTY-NOTICES.txt`.

## Tests

- The page's logic, every script in `page/src` that `page/drawing.txt` does
  not list, is held to the quality gate by unit tests in `page/tests`
  ([development](../../docs/for-humans/development.md#the-quality-gate)):
  the page's end of a connection, the order of the rows, that a session's
  text is drawn as text, what each command does to the layouts, which panel is
  open and what every open one does, what is a swipe, and when a size has
  settled. `main.ts`, `web-view.ts`, `view.ts`, `large-list.ts`, `sheet.ts`,
  `delete-panel.ts`, `palette-panel.ts`, `keys-panel.ts`, `strip.ts`, `sidebar.ts`, `items.ts`,
  `picture.ts` and `snapshot-mode.ts` only join them to the document. `fit.test.ts` holds the order in
  which status items are cut and dropped, for WUI-07. `search.test.ts` holds
  the sessions half of WUI-06 at
  Contract: it runs the monitor library's
  `key-and-search-cases.json`, to which `page/tests` has a link, through the
  page's search. `ranking.test.ts` holds the palette's half with the same
  file.
- Rust unit tests sit beside the code. They bind only ports the system picks,
  through the same loopback seam.
- `tests/web.rs` runs the executable in a test home: its arguments, its
  exit statuses and what it prints. It runs a copy in a version folder: the
  web monitor starts nowhere else, because it finds the client libraries of
  its sessions there.
- `tests/bun.rs` and `tests/page.rs` include the build script's own modules,
  so they test the code that `build.rs` runs. The first holds the pin: a
  program is fetched once, and one whose hash differs is refused wherever it
  came from. The second builds the page with the pinned Bun, for the
  Contract part of WREQ-18: two builds agree and a changed file gives
  another build and name; only xterm.js and its two addons are bundled; a
  packaged file that is not the pinned one fails the build; no install
  script runs; the source map is built and not served; the notices hold the
  licences; and the running executable answers every file and compressed
  copy of a fresh build, byte for byte.
- The scenarios of the
  [acceptance documents](../../docs/for-humans/behaviour/web-monitor/README.md)
  run it through `c2 web` in a package: `crates/climon2-e2e/tests/web_records.rs`
  (WLOG-01, WLOG-02, WLOG-04 and WLOG-05), `crates/climon2-e2e/tests/web.rs`
  (WREQ-01, WLIFE-01, WCMD-08 for `c2 web` and `c2 exec`, the "still running" record of
  WLOG-01, WLOG-06 and WCON-03), `crates/climon2-e2e/tests/web_page.rs` (WREQ-15, except
  the notification worker's script, which does not exist yet, and the Web
  part of WREQ-18) and `crates/climon2-e2e/tests/web_requests.rs` (the
  `localhost` cases of WREQ-02, and WREQ-03, WREQ-08, WREQ-09 and WLIM-05
  for the paths that exist so far), `crates/climon2-e2e/tests/web_addresses.rs`
  (the public address cases of WREQ-02, WREQ-05 and WSIGN-12, the last two
  through the transport stand-in, `climon2-transport-stand-in`),
  `crates/climon2-e2e/tests/web_start.rs` (WREQ-06 and WCMD-09, an address
  that a transport reports with the transport of a test build, which says
  nothing of who reads or reaches it; the sentences for one that does say are
  proven in this crate through the seam of `src/transport.rs`),
  `crates/climon2-e2e/tests/web_pairing.rs` (WSIGN-04 for a pairing that
  `c2 web pair` starts, and the parts of WCMD-03 at `localhost`),
  `crates/climon2-e2e/tests/web_pair_address.rs` (the rest of WCMD-03: the
  choice of address, the QR code, the dialog in a terminal too small for it
  and Ctrl+C),
  `crates/climon2-e2e/tests/web_pair_from_view.rs` (WSIGN-04 for a pairing
  that a web view starts, and WSIGN-08) and
  `crates/climon2-e2e/tests/web_pairing_code.rs` (WSIGN-06 and WSIGN-07),
  which run the command in a terminal, `crates/climon2-e2e/tests/web_signin.rs`
  (WSIGN-01, and the 10 seconds a connection has to sign in), and
  `crates/climon2-e2e/tests/web_views.rs` (WMSG-01, WMSG-06 and WLOSS-01),
  `crates/climon2-e2e/tests/web_show.rs` (WTERM-04 for a choice, a change of
  size and a switch, and WTERM-02),
  `crates/climon2-e2e/tests/web_share.rs` (WSEL-01 and WSEL-09),
  `crates/climon2-e2e/tests/web_viewing.rs` (WSEL-02 and WSEL-07),
  `crates/climon2-e2e/tests/web_jump.rs` (the attention jump, beside WKEY-07),
  `crates/climon2-e2e/tests/web_reopen.rs` (WSEL-03),
  `crates/climon2-e2e/tests/web_grace.rs` (WSEL-04 to WSEL-06),
  `crates/climon2-e2e/tests/web_loss.rs` (WLOSS-03),
  `crates/climon2-e2e/tests/web_resume.rs` (WLOSS-10),
  `crates/climon2-e2e/tests/web_history.rs` (WSEL-08, with a connection that
  the test loses and mends, `crates/climon2-e2e/tests/support/between.rs`),
  `crates/climon2-e2e/tests/web_delete.rs` (WSEL-11),
  `crates/climon2-e2e/tests/web_stop.rs` (WLIFE-02),
  `crates/climon2-e2e/tests/web_restart.rs` (WLIFE-03 to WLIFE-05, and
  WLIFE-03-W, on Windows too),
  `crates/climon2-e2e/tests/web_annotations.rs` (WANN-05, WANN-06 and
  WANN-11, the last with a session daemon stand-in,
  `crates/climon2-e2e/tests/support/session_daemon.rs`),
  `crates/climon2-e2e/tests/web_slow.rs` (WLIM-07),
  `crates/climon2-e2e/tests/web_large.rs` (WLIM-06),
  `crates/climon2-e2e/tests/web_messages.rs` (WMSG-02 and WMSG-04),
  `crates/climon2-e2e/tests/web_close_codes.rs` (WMSG-07 and WLOSS-13),
  `crates/climon2-e2e/tests/web_preferences.rs` (WPREF-01 to WPREF-03),
  `crates/climon2-e2e/tests/web_settings.rs` (WCMD-10),
  `crates/climon2-e2e/tests/web_visitors.rs` (WLIM-04, WLIM-08 and WLOG-03),
  `crates/climon2-e2e/tests/web_status.rs` (WCMD-01 and WCMD-02),
  `crates/climon2-e2e/tests/web_passkey_pairing.rs` (WSIGN-11 and the
  browser half of WLIM-03),
  `crates/climon2-e2e/tests/web_passkeys.rs` (the passkey half of WLIM-03,
  adding a passkey, at `localhost` and at a listed public address, and
  removing one from a web view and with `c2 web revoke`, the web monitor
  running and stopped), whose passkeys the browser stand-in's own device
  makes (`climon2-test-term`, `src/browser_passkey.rs`),
  `crates/climon2-e2e/tests/web_revoke.rs` (WREV-01, and the web monitor
  that does not answer `c2 web revoke`),
  `crates/climon2-e2e/tests/web_revoke_all.rs` (WREV-02, WCMD-05 and
  WCMD-06: `c2 web revoke --all`, on the test's clock where a web monitor
  is kept from answering, and from a command that states another build),
  `crates/climon2-e2e/tests/web_list.rs` (WREV-05 and WREV-06, and the
  listing and renaming of WCMD-04, the web monitor running and stopped),
  `crates/climon2-e2e/tests/web_impostor.rs` (WREQ-04, WREQ-16 and WSIGN-02,
  against the impostor stand-in, `climon2_test_term::impostor`),
  `crates/climon2-e2e/tests/web_expiry.rs` (WREV-03 and WREV-04, on the
  test's clock; a web view stays connected over days because the web
  monitor is stopped while the clock moves and finds the web view's
  message when it goes on),
  `crates/climon2-e2e/tests/web_announced.rs` (WSIGN-09, WTOAST-03 and
  WCON-02, on the test's clock, which a release archive does not have: these do not
  run against one),
  `crates/climon2-e2e/tests/web_owner_only.rs` (WREV-07 and WCMD-07, with
  every program started under no umask; what another user is kept from is
  shown by owners and permissions, since no test can be a second user
  there; on Windows `crates/climon2-e2e/tests/web_windows.rs` and, for the
  files that send notifications,
  `crates/climon2-e2e/tests/web_windows_notifications.rs` have one),
  and `crates/climon2-e2e/tests/web_notifications.rs` (WPUSH-01, WPUSH-02,
  WPUSH-03, WPUSH-09 and WLOG-07), which runs on a test build alone: only one is told of the
  push service stand-in, and a release archive sends to real push services
  alone. So do `crates/climon2-e2e/tests/web_looking.rs` (WPUSH-04) and
  `crates/climon2-e2e/tests/web_sending.rs` (WPUSH-05 and WPUSH-06), on the
  test's clock. All of these run on Windows too (#1439).
- `tests/notifications.rs` runs the executable in a home that holds a
  subscription: its log says what carries notifications, the push service
  stand-in it is told of or, told of none or of an address that is not
  loopback, nothing; with the setting off it says nothing of them.
  The stand-in itself is `climon2_test_term::push_service`. It speaks TLS
  with a certificate it makes for itself when it starts, which no shipped
  web monitor takes. No test contacts a real push service.
  A page test, `crates/climon2-e2e/browser/tests/sessions.spec.ts`, holds in
  three browsers that a session's text is listed as text.
- `crates/climon2-e2e/browser/tests/terminal.spec.ts` holds the Page layer
  of WTERM-01 in Chromium, Firefox and WebKit. A program in a real session
  writes colours and renditions, wide, combined and right-to-left
  characters, scroll regions, the alternate screen and each cursor shape,
  and is given another size. Every cell, colour and cursor that the browser
  then shows is compared with cells written by hand. They are read from the
  document's text, places and computed styles, never from xterm.js. The same
  file holds WTERM-04 in Chromium for a switch and a resize: with the page's
  clock stopped, the next picture has come and is not drawn, and keys are
  typed. Those of a switch reach no session, those of a resize reach it once
  and in order, and nothing of the picture before is left. Reconnecting
  comes with [#1369](https://github.com/jackgeek/climon2/issues/1369).
- `crates/climon2-e2e/browser/tests/layout.spec.ts` holds the Page layer of
  WUI-02 and WUI-03 in Chromium, Firefox and WebKit. On real sessions the
  sidebar is collapsed, expanded and dragged, by the mouse and by
  the keyboard, and one that was closed before is opened, the large list is opened and closed, and the drawers are
  hidden and brought back. With the page's clock stopped, each movement gives
  no size at 149 ms, one at 150 and none later, and the large list gives
  none. The circles are compared with colours and letters written by hand.
  For WUI-03 the window goes from 1200 to 860 pixels and back, a pixel at a
  time: the header folds at one width, the same in both directions. The test
  slot holds one relay.
- `crates/climon2-e2e/browser/tests/frame.spec.ts` holds the frame round the
  session, a part of WUI-02, in Chromium, Firefox and WebKit: its width and its
  colour for each of the sixteen and for none, that no change of colour changes
  a size, that a real session's columns and rows fit inside it, and that it is
  grey while the connection is lost and not there on a phone. What lies over the
  session is compared with the room inside the frame.
- `crates/climon2-e2e/browser/tests/phone.spec.ts` holds the Page layer of
  WUI-01 and WUI-04, in Chromium, and what needs no finger in Firefox and
  WebKit too. The window crosses the threshold a pixel at a time with a search
  typed and a row highlighted. Chromium's DevTools protocol makes the device a
  touch device and puts in the taps and swipes. The on-screen keyboard is the
  test's: it has the visual viewport say what a real one would, so no real
  phone or keyboard has a part in it. Key bindings that are
  view-only on a touch device, the last part of WUI-01, are in
  `key-bindings.spec.ts`.
- `crates/climon2-e2e/browser/tests/keyboard-room.spec.ts` holds a part of
  WUI-04 in Chromium, Firefox and WebKit: the strip that gives way to the key
  row, and the two above the keyboard of an iPhone that was turned. The rooms that the on-screen keyboard leaves are those that Safari and
  the web app of the Home Screen reported in the iOS Simulator with iOS 27.
  That it costs a real session no size is Chromium's alone. The keyboard is the
  test's, as in `phone.spec.ts`.
- `crates/climon2-e2e/browser/tests/items.spec.ts` holds the Page layer of
  WUI-07 in Chromium, Firefox and WebKit, except for a pending prefix, which
  `keys.spec.ts` holds. It feeds the page each kind of list, and makes the window narrower five pixels at a time while it reads
  which items are in sight and which are cut. In Chromium a real web monitor
  reads both settings from `config.toml`.
- `crates/climon2-e2e/browser/tests/keys.spec.ts` holds the Page layer of
  WKEY-01, and the default keys of WKEY-02, in Chromium, Firefox and WebKit.
  It presses every default key of the library's own table in both key modes.
  For each it asks the browser whether its own action was prevented, and the
  page what it sent. In the composer it undoes, redoes, selects all, cuts and
  pastes by their keys. Ctrl+Break is sent once for a press in the session, in
  both key modes and with a prefix that goes on waiting. Nothing is sent from
  the sidebar, a panel, the annotations drawer, Snapshot mode or a session
  controlled elsewhere, then or once the session is controlled again (WMSG-03).
  The bound key, the rest of WKEY-02, is in `key-bindings.spec.ts`. WKEY-01 at the
  Contract layer is `page/tests/routing.test.ts`: every case of
  `climon2-monitor/key-and-search-cases.json`, which the library generates,
  goes through the page's routing.
- `crates/climon2-e2e/browser/tests/key-bindings.spec.ts` holds WKEY-03, WKEY-04
  and the bound key of WKEY-02 at the Page layer, in Chromium, Firefox and
  WebKit. In web views of two paired browsers of a real web monitor a key is
  bound, taken from another command, removed and reset, and both show it. The
  test reads `keybindings.toml`, puts a folder in its place so that it cannot
  be written, and starts the web monitor with a damaged entry. A stand-in says
  that the page is on no Mac. The browser is asked whether its own action was
  prevented; which keys it never passes on is not tested, because Playwright
  gives those to the page. That a touch device changes nothing is Chromium's
  alone. `page/tests/rebinding.test.ts` holds the same in the page's logic.
- `crates/climon2-e2e/browser/tests/keyboard.spec.ts` holds WACC-02 and WACC-03
  at the Page layer in Chromium, Firefox and WebKit. The keyboard leaves the
  session both ways with the sidebar expanded, collapsed, closed and hidden,
  and goes round the areas. `Tab` is pressed until it wraps: the test compares
  the stops with every button that shows, asks the browser whether each is
  ringed, and types, pastes and presses `Escape` at each. Every way that a
  pointer has into a panel is taken by the keyboard, in both layouts. A touch
  device with a keyboard is Chromium's alone. Of the five of the decision's
  table the sidebar's edge and its circles are here, the drawer's edge in
  `annotations.spec.ts`, the rectangle in `copy.spec.ts`, the Settings tabs in
  `settings.spec.ts`, the key row's editor in `key-row-editor.spec.ts`, and
  the toast in `toasts.spec.ts`. `page/tests/areas.test.ts` holds the order in
  the page's logic.
- `crates/climon2-e2e/browser/tests/shared-settings.spec.ts` holds WCMD-10 at
  the Page layer in Chromium, Firefox and WebKit, but for the clipboard limit,
  which is WCLIP-05's. A real web monitor reads each setting from
  `config.toml`. That key hints are off is read off the palette hint, which
  the user's list asks for there.
- `crates/climon2-e2e/browser/tests/palette.spec.ts` holds WKEY-06 and the
  palette's half of WUI-06 at the Page layer, in Chromium, Firefox and WebKit.
  It types the library's cases and compares the entries, their order and the
  marked letters. It runs commands with another row highlighted, with another
  session selected meanwhile and with the target gone, and holds that the
  entries that cannot run do nothing. With real sessions it takes one back and
  deletes it. What a finger does, and the phone's list, are Chromium's alone.
- `crates/climon2-e2e/browser/tests/snapshot-mode.spec.ts` holds WTERM-10 at
  the Page layer. Four of its tests run in Chromium, Firefox and WebKit, and
  the others in Chromium. A page that is fed selects text of the sidebar, the
  header and the session with the mouse while the session writes on, and the
  picture stays as it was. The picture has the look and the place of the page,
  and no text that the page cut or hid. A key and a paste end the mode and
  reach the session once; so do another command, a switch, a resize, the
  session's end and losing it. No mouse reaches a program that takes the
  mouse. A toast waits, while an announcement and the lost-connection bar show
  at once. With a real session the program runs on unseen, needs attention,
  and gets the key that ends the mode. The writes to the clipboard are kept in
  the page. That the bell rings meanwhile is held by `bell.spec.ts`. That nothing of
  the picture is left after the ten minutes is held by `emptied.spec.ts`.
  `page/tests/frozen.test.ts`, `page/tests/picture-text.test.ts` and
  `page/tests/marked.test.ts` hold the rules in the page's logic, and
  `src/library/toasts.rs` that an announcement is sent to a web view with no
  spot for a toast.
- `crates/climon2-e2e/browser/tests/clipboard.spec.ts` holds WCLIP-01 and
  WCLIP-07 at the Page layer in Chromium, Firefox and WebKit, and WCLIP-06 and
  WCLIP-08 in Chromium. With a real session and two web views, each of two
  copies toasts in both, nothing of either crosses before the command, a tap
  on the toast fetches and writes nothing, and the web view that ran the
  command is handed the latest copy exactly. A page that is fed has the write
  begin inside the key press and inside the click, long before the copy
  comes; has each ending say its own words and write nothing; says that it
  fetches after one second on the test's clock; drops a copy that the browser
  refuses; and cannot run the command with no clipboard function or with no
  connection. The page's writes are kept in the page: no test writes or
  reads a real clipboard, so what a device's clipboard holds afterwards is
  not seen. A tap is a click of the mouse here. `page/tests/clipboard.test.ts`
  holds the same rules in the page's logic, with every order of the answer,
  the browser's refusal and a lost connection.
- `crates/climon2-e2e/browser/tests/screen-reader.spec.ts` holds WACC-06 at
  the Page layer in Chromium, Firefox and WebKit. A page that is fed frame
  after frame of a full-screen program gives no row with the mode off. With it
  on the list has every row, changes them once a second at most and does not
  grow, and no region that speaks is ever given any of the session's text.
  Each item lies over its drawn row, in two font sizes, and the list follows
  the user back in the history. In both layouts the field's description
  names the keys as they are bound, and those keys then do what it says. On
  real sessions the switch turns the mode on in two browsers, and a reload
  keeps it. In Chromium the browser's own accessibility tree has the
  session's text in the list and nowhere else. No screen reader is run.
  `page/tests/reader-rows.test.ts` holds the same in the page's logic, with
  the pinned xterm.js.
- `crates/climon2-e2e/browser/tests/key-row.spec.ts` holds the Page layer of
  WKEY-05 in Chromium, Firefox and WebKit, and of WLOSS-03 for a tap on the
  row. It reads what each key sends, alone and with each modifier, from the
  row, from text and from presses, and that commands, both key modes and the
  prefix hold for it. Firefox and WebKit simulate no touch device, so a
  stand-in says that they are one, and the mouse clicks. In Chromium a
  simulated finger types into a real session with the keyboard up and down,
  and its own support for input methods composes. No real on-screen keyboard
  has a part in it. A mouse holds each key that repeats, in the three
  browsers, while the page's clock is moved, and the test reads every press
  and what ends them. In Chromium the simulated finger holds a key, swipes
  the row from it and leaves it. How long a real phone's long press is has no
  part in it. `page/tests/hold.test.ts` holds the times without a browser.
  In the three browsers it reads each message about a released modifier in the
  status line, and that a tap and a locked modifier write none. No screen
  reader has a part in it.
- `crates/climon2-e2e/browser/tests/key-row-editor.spec.ts` holds WUI-12 at the
  Page layer in Chromium, Firefox and WebKit. In web views of two paired
  browsers of a real web monitor, each way of editing changes the row of both.
  The real web monitor also takes a row with every key, and skips an unknown
  name in its file. The keyboard does the same alone, and the test reads what
  is said. In Chromium a simulated finger picks, places and drags on a phone.
  `page/tests/row-editing.test.ts` holds the same in the page's logic.
- `crates/climon2-e2e/browser/tests/panels.spec.ts` holds WUI-08 at the Page
  layer, with a confirmation over a panel, and WACC-04 for the panels there
  are, in Chromium, Firefox and WebKit. In both layouts each panel of
  `browser/panels.ts` is closed in each of the three ways over a real program
  that has the mouse, and the program gets only what is typed afterwards. Over
  retained history the panel has the keys, and the history stays where it is.
  A ticket that adds a panel adds it to that list.
- `crates/climon2-e2e/browser/tests/composer.spec.ts` holds WUI-11 and
  WLOSS-04 at the Page layer in Chromium, Firefox and WebKit. Texts of several
  lines are inserted into real sessions, with bracketed paste on and off, and
  the programs get no `Enter` at the end. Two real sessions each have their own
  earlier inserts, and a reload ends them. The connection to a real web monitor
  is cut twice, and the second time another browser takes the session. The test
  feeds a page to see that Insert waits for the session's picture and not only
  for the connection. The finger and the on-screen keyboard are simulated, in
  Chromium alone. `page/tests/composer.test.ts` holds what is remembered in
  the page's logic.
- `crates/climon2-e2e/browser/tests/annotations.spec.ts` holds WANN-01 to
  WANN-04, WANN-06 and WANN-12 at the Page layer in Chromium, Firefox and
  WebKit. With real sessions the drawer opens, closes and is dragged, a click
  that the program does not hear saves a name, and a second web view takes
  control. The other tests feed the page, so that a save fails or is answered
  late when the test says so. The jump of WANN-02 is a tap on a toast there, and
  the attention jump in `attention.spec.ts`. No headless browser
  loses its window's focus, so the test gives the page the events that a
  browser sends then. `page/tests/annotating.test.ts`,
  `page/tests/annotation-text.test.ts` and `page/tests/drawer-height.test.ts`
  hold the same in the page's logic.
- `crates/climon2-e2e/browser/tests/annotations-sheet.spec.ts` holds WANN-08 at
  the Page layer. A real session keeps its size while the sheet and an on-screen
  keyboard come and go. The other tests feed the page. The finger and the
  on-screen keyboard are simulated, in Chromium alone. The use by the keyboard
  alone and a mouse's swipe along the label are tested in Firefox and WebKit
  too. The attention jump is one of the ways out of it. `page/tests/annotating.test.ts`, `layout.test.ts`,
  `panels.test.ts`, `list.test.ts`, `swipe.test.ts` and `settled.test.ts` hold
  the page's logic.
- `crates/climon2-e2e/browser/tests/annotations-drafts.spec.ts` holds WANN-05,
  WANN-09 and WANN-10 at the Page layer in Chromium, Firefox and WebKit, in the
  drawer and in the sheet. Two real web views save one name. A real browser is
  offline for ten minutes with a draft, in Chromium alone, and saves it
  afterwards. The other tests feed the page, so that a save is never answered
  and a session is removed when the test says so. What is left at ten minutes is
  read from the document, and in Chromium from the script's memory too.
  `page/tests/annotating.test.ts` holds the same in the page's logic.
- `crates/climon2-e2e/browser/tests/colour.spec.ts` holds WANN-07 at the Page
  layer in Chromium, Firefox and WebKit, with Revert in the picker. One test
  sees a colour of a real session in a second web view and after a reload. The
  others feed the page, so that an answer is late or a failure when the test
  says so. The finger is simulated, in Chromium alone.
  `page/tests/colouring.test.ts`, `page/tests/swatches.test.ts` and
  `page/tests/annotating.test.ts` hold the same in the page's logic.
- `crates/climon2-e2e/browser/tests/attention.spec.ts` holds WKEY-07 and
  WUI-14 at the Page layer in Chromium, Firefox and WebKit. With real sessions
  newer attention is raised while the composer has a draft, and the jump goes
  there, then to the older one, and then says that there is none, with the
  title counting them. The other tests feed the page, so that the answer comes
  when the test says so: from each panel, from a confirmation in both layouts,
  from the sidebar and from the annotations drawer, nothing closes before the
  web monitor went to a session. That the title counts sessions of other
  machines is fed there: the count is the web monitor's.
  `page/tests/jump.test.ts` and `page/tests/title.test.ts` hold the same in the
  page's logic.
- `crates/climon2-e2e/browser/tests/copy.spec.ts` holds WTERM-08 at the Page
  layer, and what WLOSS-03 says of an open snapshot. A real session of several
  hundred rows is read, copied and refreshed. A rectangle is marked by mouse
  and by keyboard in Chromium, Firefox and WebKit, and by a simulated finger in
  Chromium alone. The test feeds a page for the refusals and for the moment at
  which the page loses its session. The browser's clipboard is a double, which
  takes a text only within a press of the user, so that no test writes to the
  clipboard of the computer it runs on. `page/tests/snapshot.test.ts`,
  `copying.test.ts`, `plain-text.test.ts` and `marks.test.ts` hold the page's
  logic.
- `crates/climon2-e2e/browser/tests/delete.spec.ts` holds WSEL-11 at the Page
  layer in Chromium, Firefox and WebKit. What the confirmation says, and what
  it asks for however long a key is held, is read from a page that the test
  feeds. A real web monitor with two pages of one browser deletes a session
  that one of them shows, and stands still while a confirmation is open. The
  neighbour is highlighted after the user's own Delete, in both lists, and not
  after another's. That
  no on-screen keyboard comes up is Chromium's alone.
- `crates/climon2-e2e/browser/tests/settings.spec.ts` holds WUI-09 at the Page
  layer in Chromium, Firefox and WebKit, but for the tab Notifications, which
  is `notifications.spec.ts`'s. The simulated finger is Chromium's alone.
- `crates/climon2-e2e/browser/tests/notifications.spec.ts` holds the rest of
  WUI-09, and WREQ-13, WPUSH-09 and WPUSH-10 at the Page layer, and the
  page's part of WPUSH-05 and WPUSH-06
  ([Notifications in Settings](#notifications-in-settings) says what is not
  proven). In Chromium, Firefox and WebKit: the switches or the one message,
  with notifications offered and not, with a browser that refuses and with
  one that has none; the policy that refuses text as markup, as script and
  as a script's address, where the browser supports that rule, and whose one
  exception registers the worker, which runs before the browser is asked to
  subscribe and controls no page; a browser with a push manager for pages,
  which gets no worker; a page opened by a made-up notification, in a
  browser that is paired no longer, and in one that pairs first; a browser
  whose subscription ended, which makes another with no press and asks for no
  permission; and a tap on the notification that says that more occurred. In
  Chromium alone: what the worker shows of each delivered message and that
  it adds nothing to what the browser keeps, the worker's removal, the
  page's start under no worker with the worker registered, and a tap with
  a page open and with none. The browser's push service is stood in for by
  a script of the test's, at a host reserved for examples that the web
  monitor refuses, so nothing is sent anywhere.
- `crates/climon2-e2e/browser/tests/preferences.spec.ts` holds WPREF-01 and
  WPREF-03 at the Page layer in the three browsers, with web views of two
  paired browsers and one paired later. It changes what the page can change so
  far: `sidebar`, `sidebar_width`, `drawers_hidden`, `font_size_wide` and
  `screen_reader_mode`. A
  ticket that lets the page change another preference adds it to `CHANGES`
  there.
- `crates/climon2-e2e/browser/tests/first-run.spec.ts` holds WPREF-04. With a
  real web monitor, in the three browsers: the first page draws the hint, the
  file has it saved, and neither a reload nor a second paired browser shows it
  again. With pages that the test feeds, in both layouts: the keys as they are
  bound, which then do what it says, its words whole and over no control, none
  with key hints off, one that waits for room and does not count meanwhile, and
  one that gives way to a toast of the web monitor's. What it says to a finger
  is held in Chromium, which simulates one. `page/tests/first-run.test.ts`
  holds its words and its times.
- `crates/climon2-e2e/browser/tests/font-size.spec.ts` holds WUI-13 at the
  Page layer in Chromium, Firefox and WebKit. On real sessions the size is
  changed by the mouse and by the keyboard, both layouts are reloaded, and
  every other text and part of the page is compared with what it was. With
  the page's clock stopped, each change gives the session one new size, and a
  web view that does not hold the session gives it none. Retained history is
  read at sizes from 6 to 40 pixels, and at each of those 35 sizes every
  letter of a row of 200 is held to the place of its cell, within 1.6 pixels. The simulated finger is Chromium's
  alone.
- `crates/climon2-e2e/browser/tests/awake.spec.ts` holds
  [Keeping the screen awake](#keeping-the-screen-awake) in Chromium, Firefox
  and WebKit, with each browser's own wake lock. No headless browser hides a
  page, so the test says in the browser's place that the page is hidden. The
  browser that refuses a lock, and the one that has none, are stand-ins. That
  a phone's screen really stays on is not tested.
- `crates/climon2-e2e/browser/tests/full-screen.spec.ts` holds
  [Full screen](#full-screen) in the three browsers, which enter and leave it
  with no window. Firefox gives the page the size of its screen, and in the
  other two the test does. `Escape` leaves it in Firefox and WebKit. In
  Chromium the test has the browser leave it from outside, because
  Playwright's Chromium hands the key to the page, with the keyboard lock and
  without it. The test sees Chromium asked for the lock and give it, `Escape`
  reach the session, and the lock end with full screen. That holding `Escape`
  leaves is Chromium's own and is not tested. The browsers that have no full
  screen, refuse it or refuse the lock are stand-ins. In the key row the
  button is where `key_row` has it, and stays out of a row without it as the
  page enters and leaves full screen. The simulated finger is Chromium's
  alone, and no real phone has a part in it.
- `crates/climon2-e2e/browser/tests/rows.spec.ts` holds the Page layer of
  WUI-05, and of WUI-06 for the sessions list, in Chromium, Firefox and
  WebKit. It feeds the page every status, long and missing names, and
  sessions that move and go, and compares colours and heights with those
  written by hand, at three widths of the sidebar. A row is pressed in the
  sidebar and in the large list, the rows are moved before it is let go, and
  the click still chooses it (#2452). The search is typed the
  library's cases, and pasted text of several lines and of too many bytes. On
  real sessions one is searched for and switched to by the keyboard alone.
  The palette's half of WUI-06 is `palette.spec.ts`'s.
- `crates/climon2-e2e/browser/tests/scroll-back.spec.ts` holds WTERM-07, at
  the Page layer in Chromium. A real session writes numbered rows while the
  browser's wheel, scroll bar, keyboard and fingers read back in them, and the
  rows that the browser shows are compared with those numbers. The wheel is
  turned over the button too. A program takes the alternate screen, the mouse
  and alternate scroll, and what it was sent is read from the program. A page
  that is given 100,100 rows directly loses its oldest in sight of the user,
  and one that is told that older history was left out says so. The fingers
  are simulated: Chromium's DevTools protocol puts touches in where a touch
  screen's come in, and the browser makes its own events of them. No test runs
  on a touch screen, or in a phone's browser.
- `crates/climon2-e2e/browser/tests/acted.spec.ts` holds, in the three
  browsers beside a real session, that scrolling back, selecting text and
  opening a panel each send one `acted`, at most one in 10 seconds; that output,
  a new size, typing and connecting again send none; and that nothing is sent
  while the connection is lost.
- `crates/climon2-e2e/browser/tests/too-small.spec.ts` holds WTERM-09 at the
  Page layer, in the three browsers beside a real session. A window of two and
  a half rows and one of under five columns, the drawers, and an on-screen
  keyboard as the browser tells of it each leave too little room. The program
  says that nothing typed or pasted then reached it, the web monitor that it
  still has control, and the page's reports that no invalid size was sent. No
  real on-screen keyboard has a part in it.
- `crates/climon2-e2e/browser/tests/large.spec.ts` holds the Page layer of
  WLIM-06 in Chromium, at the smallest and the largest value of
  `web.limits.show_bytes`. The screen of a real session is made exactly as
  large as the setting, and a byte larger, by one cell whose bytes are
  counted. A byte over, the page shows the words and nothing of the session,
  and what is typed there goes nowhere; then the session writes a byte less,
  and is shown by itself.
- `crates/climon2-e2e/browser/tests/typing.spec.ts` holds the Page layer of
  WTERM-05 in Chromium, Firefox and WebKit. A program in a real session keeps
  every byte it reads, and is typed keys, held keys, dead keys, emoji, an
  input method's text and an on-screen keyboard's corrections; is pasted
  into, with bracketed paste on and off; and asks for each kind of mouse
  report and for none. A drag with Shift selects text and the program reads
  nothing.
  **What is simulated:** no test drives a real input method, on-screen
  keyboard or phone. `browser/input-method.ts` gives the page the browser
  events that one brings, in the order of the W3C's UI Events and Input Events
  specifications. One test, in Chromium alone, uses that browser's own support
  for input methods through its debugging protocol. Most pastes are made
  events too; one in each browser uses the browser's own key and clipboard. A Mac is
  a browser that says it is one.
- `crates/climon2-e2e/browser/tests/pasting.spec.ts` holds the Page layer of
  WTERM-06 in the three browsers, with a real session. A paste of 1 MiB
  arrives whole. Of one a byte longer the page sends nothing, and it names the
  limit for 3 seconds of its own clock. With the session's daemon stopped, the
  page says that input was discarded, and that a paste was refused.
- `crates/climon2-e2e/browser/tests/loss.spec.ts` holds the Page layer of
  WLOSS-02 in Chromium, and of WLOSS-03 in the three browsers. A real web
  monitor is stopped, and is held so that it reads nothing while the page's
  clock passes 15 seconds. Other pages have a socket of the test's, which the
  test ends with each close code. The test reads where the bar lies, what it
  says, that its words are written once, how long it flashes, that the
  session keeps its room and its rows and is scrolled and copied, that the
  bar lies over the sessions list and over Settings, and that nothing is
  sent, a preference included. After it the page connects again by itself. A tap
  on a key of the key row is `key-row.spec.ts`'s. Not held yet, because the
  part is not built: copying an open snapshot
  ([#1409](https://github.com/jackgeek/climon2/issues/1409)). `page/tests/loss.test.ts`,
  `page/tests/bar.test.ts` and `page/tests/connection.test.ts` hold the
  page's side without a browser.
- `crates/climon2-e2e/browser/tests/links.spec.ts` holds the Page layer of
  WLINK-01 and WLINK-02, in Chromium. The test feeds the page a local session
  whose name and title are written like a machine's, a session of each of two
  relays and one of a relay called `local`. What is a chip is read from the
  browser, by its ground: the chips in sight are exactly the machines that
  the web monitor named. A link goes down and comes back in both layouts,
  with a second one down and changes not followed between. A machine name
  that is longer than the page is cut and leaves the label in sight.
  `page/tests/relays.test.ts`, `page/tests/header.test.ts` and
  `page/tests/toasts.test.ts` hold the same in the page's logic.
- `crates/climon2-e2e/browser/tests/accessibility.spec.ts` holds WACC-01 at
  the Page layer, in Chromium: the rules engine axe-core goes over every panel
  and state of the page on five devices, the pages without a web view
  included, and Chromium has a name and a role for each control. The panels
  and states are the walks of `browser/places.ts`. A part of the document or
  a state of the stylesheet that no walk brings into sight fails the test by
  its name. What is let pass is a list of single rules for single parts, each
  with its reason, and one that is found no more fails too. A second test
  compares how states look without their colours, and what is told of each.
  `modal.spec.ts` holds WACC-04 for every dialog, also after what opened it is
  gone, and `announcements.spec.ts` WACC-05, by a recorder of every live
  region of the document. `page/tests/following.test.ts` and
  `page/tests/announced.test.ts` hold WACC-05 in the page's logic.
- `crates/climon2-e2e/browser/tests/seeing.spec.ts` holds WACC-07 to WACC-10
  at the Page layer, in Chromium. It goes over the same panels and states on
  the same devices, in windows zoomed to 200% and of 320 pixels, and works out
  the contrast of each text, frame, bar and ring from the styles that the
  browser computed (`browser/contrast.ts`), and the size and the reach of each
  control from where it is (`browser/room-for.ts`). The strip and its band,
  which the rules engine cannot judge, are measured in all sixteen colours,
  and the bar's flash on its way. Minimum contrast is held on some 300 pairs
  of colours that a program draws dim. A zoom to 200% is a window of half as
  many pixels: no real browser zoom and no real phone has a part in it.
  Three small windows are looked at a second time with text as wide as a wide
  system font has it, in a font of the page's own, so that this does not hang
  on the fonts of the computer that runs the test (`browser/wider-text.ts`).
  `phone.spec.ts` holds more of WACC-09, and `page/tests/lifting.test.ts` and
  `page/tests/colours.test.ts` hold WACC-07 in the page's logic.
- `crates/climon2-e2e/browser/tests/links-dialog.spec.ts` holds the Page
  layer of WLINK-03, WLINK-04 and WLINK-06, in both layouts. The test feeds
  the page three relays and reads what the page sends. It reads from the
  browser that the relays are a table in the wide layout and cards in the phone layout,
  which commands the highlighted relay offers, and what an edit, a Forget
  and a pairing ask for. The PIN's field is masked, is no part of a form,
  has no control beside its two buttons, and its digits are in no storage,
  address or text of the page. A refused pairing keeps its form filled, a
  lost connection empties the PIN and takes no other, and a relay that is
  forgotten from elsewhere closes its form with the agreed words. A tap
  outside closes the list and the confirmation, and nothing over a form. A
  tap on a link toast opens the dialog on that relay. A click on a relay or
  on one of its buttons counts though news about the relays comes while the
  button is down: nothing in the list moves until the press is over, the
  news leaves the keyboard where it is, and a button does nothing to
  another relay than it was pressed for (#2480). It holds WLINK-06
  there too, in both layouts: with the dialog closed the palette lists the
  five relay commands with their keys in the dialog and none as one that
  cannot run; each that is chosen opens the dialog with the keyboard on its
  button, or on Close where the relay has none, where no relay is remembered
  and once the connection is lost; Pair opens the form for a new relay; and
  the page has sent no request about a relay until a button is pressed
  there. The listing, the pairing, the click and WLINK-06 run in Chromium,
  Firefox and WebKit, the rest in Chromium. `page/tests/linking.test.ts`,
  `page/tests/pressed.test.ts`, `page/tests/relay-commands.test.ts`,
  `page/tests/commands.test.ts`, `page/tests/checked.test.ts` and
  `page/tests/toasts.test.ts` hold the same in the page's logic.
- `crates/climon2-e2e/browser/tests/close-codes.spec.ts` holds the Page layer
  of WMSG-07, WMSG-02 and WLOSS-13. With a real web monitor, the test closes
  the page's socket with each code, with one that nobody knows and with none,
  and reads what the bar says and offers, when the page tries again, and that
  a page that rests makes no attempt for two minutes of its clock. Reconnect
  lets a page in beside 16 others, and one of them gives way. A page is told
  each kind of message that the protocol does not allow. A public address is
  withdrawn by the transport of a test build, and the web monitor is stopped
  and started. The codes 4000 and 4003 are `out-of-date.spec.ts`'s and
  `revoked.spec.ts`'s. `page/tests/attempts.test.ts`,
  `page/tests/loss.test.ts` and `page/tests/checked.test.ts` hold the same
  without a browser, `checked.test.ts` for each field of each message.
- `crates/climon2-e2e/browser/tests/toasts.spec.ts` holds the Page layer of
  WTOAST-01 and WTOAST-02 in the three browsers. With a real web monitor, five
  sessions ask for attention with two web views open: one toast is dismissed,
  one tapped and one viewed, and the overflow's shows for its three seconds.
  Pages that a test feeds show a toast in both layouts over the session, over
  the sessions list and Settings, beside a confirmation, where one leaves no
  room, under a pressed pointer and under the lost-connection bar. What lies
  under the toast is read from the browser. No screen reader is run: the test
  reads the lines that one is told. `page/tests/toasts.test.ts` and
  `page/tests/placing.test.ts` hold the same in the page's logic.
- `crates/climon2-e2e/browser/tests/announced.spec.ts` holds the Page layer
  of WSIGN-09 and, with `toasts.spec.ts` and `passkeys.spec.ts`, of
  WTOAST-03, in the three browsers. With a real web monitor and browsers of
  their own keys, a browser is paired while two web views of another are connected:
  the announcement shows with the name its user chose as text and
  nothing else, the browser ID, the address and the method, in the words
  the terminal printed; the one that shows it dismisses it, and the other, whose tab was hidden,
  is shown it once it is seen again; and the new browser is shown nothing
  of it. A browser is
  revoked in Settings: the web view that stays names both browsers, and the
  revoked one holds the pairing page alone. `passkeys.spec.ts` holds that an
  added passkey is announced (WSIGN-10). In `toasts.spec.ts` a page that a
  test feeds shows an announcement in both layouts, in its own colour, in
  place of the toast that showed, clear of every control however long it
  is; a tap dismisses it and goes to no session. **Not held at the Page
  layer:** an expiry and what the serving machine revokes, which the Web
  layer holds, and that an interrupted toast rings no second time, which the
  Web layer holds too.
- `crates/climon2-e2e/browser/tests/bell.spec.ts` holds WTOAST-04 at the Page
  layer, and the bell's part of WTERM-10. All but one of its tests run in
  Chromium, Firefox and WebKit. A page that is fed sounds once for attention
  and for an outcome while it has the focus, and never for a notice, without
  the focus or hidden, then or later. A refusal is explained and the refused
  bell is not made up. The palette names the state, and with the bell on the
  page tells the web monitor of a toast what it tells with it off. In Snapshot
  mode it sounds while the toast waits. The test stands in for the browser's
  sound: the browser's Web Audio draws the tone into memory, and the test
  reads that it is loud enough and short. **Not held:** a real browser's own
  refusal, and that a device is heard. `page/tests/bell.test.ts` holds the
  rules in the page's logic.
- `crates/climon2-e2e/browser/tests/emptied.spec.ts` holds the Page layer of
  WLOSS-05 in Chromium. With a real web monitor and session, a browser that
  is offline keeps everything a second before the ten minutes and nothing at
  them: no session, no list, no paired browser, no time, in the document or
  in the memory of the page's script, where a row that was scrolled away is
  looked for too. Back online, the page says that it connected by itself, as
  the same page, has its session and types in it, and after a jump of its
  clock it is emptied and comes back again. Fed pages hold each other part,
  a millisecond before the bound and at it: a history's banner, a row with a
  relay's name, a search, the confirmation of a Delete, a pairing code, a
  check number, a paired browser and each name being typed. A page whose
  clock jumped is emptied in the turn in which it is seen again, shown
  again or given the keyboard, before a timer runs.
  **What is simulated:** no headless browser hides a page or sleeps. The
  test tells the page that it is seen, and a sleep is a jump of the page's
  clock. The memory is read through Chromium's DevTools protocol, after a
  garbage collection: every string, and every array of numbers that an
  object holds. An array that only a function's scope holds is not found.
  `page/tests/loss.test.ts` and `page/tests/attempts.test.ts` hold the
  bound and the order without a browser.
- `crates/climon2-e2e/browser/tests/leaving.spec.ts` holds the Page layer of
  WLOSS-12 in the three browsers. The browser leaves a page that shows a
  session and comes back with its Back button: the document is another one,
  it signs in as a page that its user opened, under another identifier, goes
  to the session that the browser showed last, and the browser's storage
  holds one record, the key, and no cookie, cache or other entry. This part
  passed before the page emptied itself too: each of Playwright's three
  browsers loads this page anew by itself, since the page is served as never
  to be kept. A second test tells a page that it is left: its socket is
  closing or closed, its document's body is empty, Chromium's memory holds
  nothing of the session, and it makes no attempt in two minutes of its
  clock. Told that it was brought back as a copy, it loads itself anew.
  **What is simulated:** none of Playwright's browsers keeps a copy of this
  page, so the test sends the page the browser's own two events.
- `crates/climon2-web/page/tests/attempts.test.ts` and `schedule.test.ts`
  hold the Contract layer of WLOSS-06, on a clock and a random number of the
  test's: each delay and both ends of its spread, 14.999 and 15 seconds
  connected, and an attempt with no answer. They hold the page's side of
  WLOSS-07 to WLOSS-09 too, and that there is one attempt at a time.
- `crates/climon2-e2e/browser/tests/reconnect.spec.ts` holds the Page layer
  of WLOSS-01, WLOSS-06, WLOSS-07 and WLOSS-09 in Chromium, and of WLOSS-08
  in the three browsers, with a real web monitor that is stopped, or held so
  that it reads and answers nothing. It also holds a page that was never
  connected, and the bar's buttons with the pointer and the keyboard, over a
  panel and at thirteen widths. **What is simulated:** no headless browser
  hides a page or sleeps. The test tells the page that it is seen again, and
  a sleep is a jump of the page's clock. The page's random number is fixed.
- `crates/climon2-e2e/browser/tests/resume.spec.ts` holds the Page layer of
  WLOSS-10 in the three browsers, with real sessions. A page that was
  scrolled back and had text selected has its session back at the newest row
  with nothing selected, in the wide and the phone layout, after one `show`
  and no request, and without the sessions list coming up. What was typed in
  the loss reaches nothing. In Chromium alone: the same after the 15
  seconds, a session that ended meanwhile, and one that comes back under an
  open confirmation of a Delete. A session that another tab took shows the
  take control screen, and a page that is seen again there asks for nothing.
  A hidden page is connected and has its session after five minutes on both
  clocks. **What is simulated:** the test tells a page that it is hidden, so
  that a browser slows or stops a hidden page is not covered.
  `page/tests/messages.test.ts` holds the page's identifier.
- `crates/climon2-e2e/browser/tests/widths.spec.ts` holds the Page layer of
  WREQ-19 in Chromium. The page and the monitor library's model, run by the
  test tool `climon2-page-model`, are given one table of characters. The
  cursor is after each in the same column in both, except for the characters
  that `browser/widths.ts` names. Of each range named there the table has the
  ends and the middle, and the characters beside it.
- `crates/climon2-e2e/browser/tests/replies.spec.ts` holds in the three
  browsers that no question to the terminal is answered with input, given
  questions that the browser filter would never pass.
  `page/tests/emulator.test.ts` holds it for every control sequence of one
  prefix, eleven parameters, one intermediate and any final byte. It also
  has the page's own xterm.js read what the browser filter passes of 1,331
  short runs (`page/tests/filtered.txt`), and holds that it never comes to
  read a string.
- `crates/climon2-e2e/browser/tests/reopen.spec.ts` holds WSEL-03 in the
  three browsers: a reload, a second tab, a second paired browser and a
  session that has ended. It reads all that the browser stores, which names
  no session, and holds that the phone layout opens on the sessions list and
  shows the session with nothing over it. `page/tests/layout.test.ts` holds
  when that list opens and closes.
- `crates/climon2-e2e/browser/tests/supplied.spec.ts` holds WTERM-03 at the
  Page layer in the three browsers. The page is given text that looks like
  markup, script, style and an address, with characters that change the
  direction of writing, in every field that a session, a relay, a machine
  or another browser fills. Each part of the page is then brought to show
  its places: the lists of sessions, the header, a toast, the line over the
  session, what stands in a session's place, the annotations, the
  confirmation of a Delete, the links dialog, Settings, the pairing of
  another browser, the palette, the rows for a screen reader, the copy
  panel and the picture of Snapshot mode. In each, the text stands only in
  a place of the page's list, no element was made from it, nothing ran or
  opened, no text reorders what stands beside it, and a text that is cut
  ends with `…`. A last test holds the parts to show every place of the
  list in `page/src/supplied.ts`, and `page/tests/supplied.test.ts` holds
  the page's source to that list, so a place that is forgotten fails one of
  the two.
- `crates/climon2-e2e/browser/tests/swallowed.spec.ts` holds the rest of
  WTERM-02 at the Page layer in the three browsers. The page is given
  titles, links, an address written as text, clipboard writes, images,
  window operations and other strings, each as an escape and in its
  one-byte form. Every cell the browser then shows is compared with the
  text alone, drawn as plain text. The pointer rests on the text that came
  as a link and on the address, and clicks each. No window and no dialog
  opens, the page's address and title stay, the page asks its browser for
  no window, clipboard or notification, and no input goes out.
  `page/tests/swallowed.test.ts` holds in the page's own xterm.js that no
  string xterm.js has a use for is taken up, against a list read from
  xterm.js itself, so that an upgrade which adds one fails the test. It
  also holds that no title is told, no link is kept, a link would open
  nothing, no window operation changes the size or is answered, questions
  in their one-byte form get no answer, and only the text around 158
  strings is drawn.
- `crates/climon2-e2e/browser/tests/share.spec.ts` holds the Page layer of
  WSEL-01 and WSEL-09 in the three browsers, with two pages of one browser
  on one session of a real web monitor. The page that loses the session
  shows the take control screen over all of its terminal, with the web
  monitor's words and no error in the header. Nothing the session wrote is
  in its document, in the rows its terminal draws or in a field, and nothing
  the session writes afterwards comes to it. That the rows above the
  terminal's screen go too is held in the page's logic alone, which asks the
  terminal to leave nothing of the picture (`page/tests/showing.test.ts`). What is
  typed there is sent nowhere. Take control, pressed three times at once, is
  one request and one new picture, and the keyboard is the session's again.
  Pressed with the keyboard in the other page it takes the session back, and
  neither page takes it again by itself. `page/tests/take.test.ts` holds in
  the page's logic when the screen is shown, what it says, and that a press
  asks once for each thing the web monitor said;
  `page/tests/header.test.ts` that the screen's words are no error in the
  header.
- `crates/climon2-e2e/browser/tests/viewing.spec.ts` holds the Page layer of
  WSEL-02 and WSEL-07 in the three browsers, on a real web monitor whose
  session's program asked to be told of the focus. Each tab of each panel, the
  sidebar, a hidden tab, a page without the focus, scrolling back and what the
  page says of a paste each take the focus from the program, and give it back
  when they end. Attention asked for meanwhile stays, and goes only after a
  return from the sessions list or the sidebar, with one request. A press on
  the session that ends the sidebar's focus does not reach the program. On the
  take control screen no focus, browsing, panel or typing asks for anything.
  A page that a test feeds asks for nothing when its session is deleted.
  A real toast of another session, and one of the session itself, each keep it
  from being viewed too. A deletion by the
  page is WSEL-11's (`browser/tests/delete.spec.ts`).
  `page/tests/viewing.test.ts` and `page/tests/said.test.ts` hold the same in
  the page's logic.
- `crates/climon2-e2e/browser/tests/history.spec.ts` holds the Page layer of
  WSEL-08 in the three browsers. Three pages of different sizes read one
  session of a real web monitor that failed while the user of one of them was
  scrolled back: that page keeps its rows and gets no new picture, each page
  shows the banner and `Read-only`, each has a place of its own, what is typed
  goes nowhere and moves nobody, and the browser's own copy takes a row that
  was dragged over. A page that a test feeds then shows every banner of a
  session that is not connected, scrolls and pans a history larger than its
  room by the keyboard and the wheel, reports no other size, and shows nothing
  of it once the session is back. That one finger does both, and how the
  history lies between the banner and the status strip of a phone and under a
  sheet, is held in Chromium. `page/tests/retained.test.ts`, `page/tests/showing.test.ts` and
  `page/tests/emulator.test.ts` hold the same in the page's logic.
- `crates/climon2-e2e/browser/tests/states.spec.ts` holds WSEL-10 in the
  three browsers. A page that a test feeds goes through every state of the
  table of monitor states in both layouts, with the words, the header or
  strip and the buttons of each, and by the keyboard. A page of a real web
  monitor from which the browser's means to draw rows are taken says that it
  cannot draw, keeps nothing of its session, opens no socket and does not
  reload in eleven minutes of the test's clock, while a second page shows and
  types into another session; its own session is let go of, and Reload brings
  it back. So does a page that cannot draw its lists, put the terminal on the
  page or make its view at all, and one whose connection was lost before it
  failed: the ten minutes empty nothing more of it. What is said in the
  place of a session is gone from an emptied page. In Chromium every button of the page is
  pressed, and what that sends is of the protocol's messages, none of which
  stops the web monitor. `page/tests/vacant.test.ts`,
  `page/tests/failing.test.ts` and `page/tests/header.test.ts` hold the same
  in the page's logic. The bar of a lost connection is `loss.spec.ts`'s.
- `crates/climon2-e2e/browser/tests/revoked.spec.ts` holds the Page layer
  of WREV-01 in Chromium, Firefox and WebKit, as far as the page is built. A
  real browser pairs and lists a session; `c2 web revoke` then revokes it
  while it is connected. The page shows only the pairing page with the
  agreed sentence, nothing of the session is left in its document, it opens
  no socket by itself afterwards, a reload is refused the same way, and a
  new pairing brings the web view back. The composer holds a draft and an
  earlier insert when it is revoked, and neither is left. Revoking from another
  paired browser's web view and from the browser itself is held in
  `browsers.spec.ts` and `forget.spec.ts`, below.
- `crates/climon2-e2e/browser/tests/browsers.spec.ts` holds the Page layer
  of WREV-05 and WREV-06 in Chromium, as far as the page is built: two real
  browsers that share a name, each with its card; the mark on this browser;
  the facts of an open card; a browser that opens a second web view, renames
  itself by the keyboard and leaves; a name that looks like markup, shown
  as text; that nothing in Settings names a session; that a browser which
  connects changes the list, leaves a record and a line and no toast; that
  a refused code shows nowhere; and that Revoke cuts the other browser off
  with nothing asked. The notifications of the row are not drawn yet, and
  the passkeys are held in `passkeys.spec.ts`, below. `page/tests/paired.test.ts` holds the cards, the names and the
  answers in the page's logic.
- `crates/climon2-e2e/browser/tests/pair-browser.spec.ts` holds the Page
  layer of WSIGN-04 for a pairing that a web view starts, in Chromium,
  Firefox and WebKit, and of WSIGN-08 in Chromium. Each browser is a
  browser context with its own key. The code is entered in the four ways of
  the row; both sides show the same check number; the approval is by a
  click and by the keyboard alone, under a changed name and the suggested
  one; Enter alone, Escape, a click outside, Close and another code pair
  nobody; an unanswered pairing ends at five minutes and a code at two, on
  the test's clocks; a press that began before the check number was drawn
  approves nobody, and no button moves, in both layouts. For WSIGN-08 the
  web view that started the pairing loses its connection, the code is
  entered 100 seconds later, the dialog returns with the check number in
  that web view once it has connected again and in another web view of the
  same browser, and another paired browser's web view holds neither the
  code nor the check number; a pairing
  whose browser was away five minutes is cancelled, with the new browser
  still waiting a millisecond before. `page/tests/admitting.test.ts` holds
  the dialog's logic.
- `crates/climon2-e2e/browser/tests/forget.spec.ts` holds the Page layer of
  WSIGN-13 in Chromium, Firefox and WebKit: a browser revoked while it
  showed no page of the web monitor keeps its key through the refusal that
  meets it as it returns, a refused code and a cancelled pairing; Forget this browser deletes it and unregisters the
  notification worker, on the pairing page, in both tabs of Settings and
  during a loss; and a completed pairing keeps a new key. The browser's
  answers about its workers are set by the test, because no browser
  registers the notification worker yet. `page/tests/forgetting.test.ts`,
  `page/tests/store.test.ts` and `page/tests/foreign.test.ts` hold the same
  in the page's logic.
- `crates/climon2-e2e/browser/tests/passkeys.spec.ts` holds the Page layer
  of WSIGN-10 and the passkeys of WREV-05. No scenario touches a real
  device. In Chromium, with the simulated device of its debugging protocol,
  a passkey passes through the browser's own passkey support: a paired
  browser adds one from Settings, the home's file holds its public part
  alone, a second one is not made by the device that holds the first, and
  the browser, whose key was deleted, pairs again with it by two requests,
  with no code and no check number, as a new paired browser beside the
  first. A simulated device that does not verify its user adds none and
  pairs nobody. In Chromium, Firefox and WebKit a stand-in of the test's
  (`passkey-device.ts`) takes the place of the browser's passkey support:
  the page asks it for ES256 alone, a passkey that the device holds itself,
  its user verified, no attestation and the page's own host name; adds, and
  pairs again, by the keyboard alone; a passkey whose device says that it
  did not verify its user is refused by the web monitor, to add and to
  pair; a passkey is listed, removed on the serving machine and in the web
  view, and pairs nobody once it is removed; and nothing is asked while the
  connection is lost. In `deviceless.spec.ts`, without any device, Chromium
  refuses at once, Firefox waits and the page gives the wait up when its
  connection is lost, and Playwright's WebKit has no passkeys and is offered
  none. Firefox leaves its own prompt open then, and lets no window stay in
  full screen until it is closed; so that file has a browser of its own.
  **Not held:**
  Firefox's and WebKit's own passkey support, and Safari. That an added
  passkey is announced is held where the page's own scenario adds one, in
  the three browsers.
  `page/tests/passkey.test.ts`, `page/tests/passkeys.test.ts` and
  `page/tests/pairing.test.ts` hold the same in the page's logic.
- `crates/climon2-e2e/browser/tests/pairing.spec.ts` holds the Page layer
  of WSIGN-03 and, for a pairing that `c2 web pair` starts, of WSIGN-04, in
  Chromium, Firefox and WebKit. A real browser's page enters the code typed
  with a space, with a hyphen and in lower case, and pasted from the
  clipboard; the page and the command's dialog show the same check number;
  only the approval, by a click or by the keyboard and under a changed name
  or the suggested one, pairs the browser, which then signs in. Enter alone
  and another code pair nobody. A pairing left unanswered ends at five
  minutes on the test's clocks, with the browser still waiting a millisecond
  before, and both sides say that the time ran out. The paired browser
  holds one record, a key pair whose private key is an ECDSA P-256 key that
  signs and that the browser refuses to export in every form; nothing else
  is stored; and the web monitor's file holds that public key.
- `crates/climon2-e2e/browser/tests/pair-link.spec.ts` holds the Page layer
  of WSIGN-05, in Chromium. A real browser opens the address with a code of
  `c2 web pair` after `#pair=`. The first thing the page's script does that
  reaches outside it is to replace its address, and its address holds no
  code at any read of storage, opening of its database or request after
  that. The browser shows its check number with nothing typed, and is
  paired once the command approves it. A reload, and a step away and back,
  find the address without the code and enter nothing: one `POST /pair` was
  sent in all. No request's address and no referrer held the code. A link
  whose code is not accepted, and one that holds no code, leave the address
  too, and the boxes take a typed code. `secure-context.spec.ts` holds the
  other side: a page with no secure context that is opened with such a link
  never replaces its address and sends no pairing request.
- `crates/climon2-e2e/browser/tests/load-screen.spec.ts` holds WUI-10 in
  Chromium. With the script held back, the load screen covers the page for a
  second, fades and uncovers the document's text, which goes when the script
  arrives; with the script missing, the text stays. The fade is the
  stylesheet's and not the script's, so the tests hold it still and set its
  time themselves. Chromium's own reader of the manifest finds the agreed
  name, display and icons. That the load screen takes no click while it is
  there is held in the three browsers.
- `crates/climon2-e2e/browser/tests/out-of-date.spec.ts` holds WMSG-04 in
  Chromium. The web monitor and its refusals are real; the document, or one
  request, is made to state another build on its way. A paired browser's page
  one build behind reloads once and signs in. One still behind after that
  stops with Reload, does nothing more in ten minutes of the test's clock,
  and starts afresh when Reload is pressed. The same holds for a code that is
  entered, which is not spent, and a page that falls behind while it waits
  for approval reloads to an empty pairing page. The marker is gone each time.
- `crates/climon2-e2e/browser/tests/upgrade.spec.ts` holds the Page layer of
  WLOSS-11 and WLIFE-03 in Chromium. Each test installs the second-release
  fixture over an installation of its own, and the web monitor restarts into
  it. A page that shows a session is closed with 4001, reloads once, finds the
  session's reference as its marker and nothing else, and types into its
  session again without a request. A page whose session another tab took
  meanwhile shows the take control screen, and that tab types on. Pages with a
  draft of the composer, with a changed note, and with both on a page that was
  emptied before show the texts and do not reload; one waits eleven minutes of
  the test's clock, and what is typed meanwhile presses nothing. **What is
  simulated:** the fixture has the same page as the release before it, so the
  test has the page that is there state another build in its sockets.
  `page/tests/versions.test.ts`, `page/tests/composer.test.ts` and
  `page/tests/annotating.test.ts` hold the same in the page's logic.
- `crates/climon2-e2e/browser/tests/impostor.spec.ts` holds WREQ-04 in
  Chromium, and WREQ-10 and WREQ-16 in all three browsers. The web monitor
  and its page are real; the other party is the impostor stand-in. Its
  hostile sites, at another origin and at the web monitor's host on another
  port, read no answer, open no socket and change nothing through a paired
  browser, which sends them nothing that says who it is. The browser shows
  nothing of the page in a frame of theirs, and a handle on the page's
  window reads nothing, sends it nowhere and tells it nothing. For WREQ-16
  the stand-in answers at the web monitor's address while that one is
  stopped and leaves a worker and a cache behind. With a worker that
  answers nothing itself, the page loads first, removes both and reloads:
  the browser holds neither at the moment the page opens its socket, and
  no worker controls the page then. Under such a worker the page of a
  pairing link reloads before it takes the code out of its address, and
  asks the web monitor for nothing until then. A page whose worker is gone
  already when it asks, with the browser listing none or answering that it
  removed none, reloads once and starts. A page whose worker the browser
  does not remove, and one that is under a worker after its one reload,
  stops: the document's text is in sight, the address is as it was opened
  and nothing was asked of the web monitor. **What is simulated:** in those
  four tests the test sets the browser's answers about its workers and
  leaves no worker, because the browser may remove a real one at any
  moment. With
  a worker that answers every page load itself, the browser asks for its
  script, gets the worker that removes itself, and the page that then loads
  is the web monitor's. With a real worker of either kind the browser holds
  no worker and no cache afterwards, and the next load is under no worker.
- `crates/climon2-e2e/browser/tests/secure-context.spec.ts` holds WREQ-07 in
  Chromium. The web monitor is real and lists a public address, and the
  browser reaches it there over plain HTTP through a stand-in for a transport
  that supplies no HTTPS, so the browser itself says that the context is not
  secure. The page shows the card and nothing else; the browser holds no
  database and nothing in local or session storage; and neither the browser
  nor the stand-in saw a socket or any request but for the page's files.
  `page/tests/secure.test.ts` holds that only a browser that says yes runs
  the page.
- `crates/climon2-e2e/browser/tests/policy.spec.ts` holds the Page layer of
  WREQ-11 in Chromium, Firefox and WebKit, and of WREQ-12 and WREQ-17 in
  Chromium. For WREQ-11 a real browser loads the page, pairs, shows a real
  session and uses the page a part at a time, at `localhost` and at a
  public address through the transport stand-in. Every request and socket
  went to that address of the web monitor, and the browser told the page
  of no violation but the one the test makes last, to show that it would
  have. Notifications are on from the first part, with a push service of the
  test's. The parts are one list, `PARTS`: a ticket that adds a panel adds a
  part, and the test fails when a panel of the page was never open. For WREQ-12 the document comes with a policy without the
  permission for inline styles: the browser refuses the styles xterm.js
  writes, and red text is not drawn red. For WREQ-17 the page breaks its
  policy twice in one way and once in another, with control characters in
  the address: each is reported on the signed-in socket with the origin
  alone, the log holds one record for each case and then a count, and the
  page shows nothing of it. `crates/climon2-e2e/tests/web_policy.rs` holds
  the Web layer, and `page/tests/violations.test.ts` what the page sends.
- `crates/climon2-e2e/browser/tests/integrity.spec.ts` holds WREQ-14 in
  Chromium, Firefox and WebKit. The web monitor is real, and the transport
  stand-in changes one byte of the script, and in another test of the
  stylesheet, on its way. The browser refuses the file, the document's own
  text says that climon2 could not start and what to do, and the page opens
  no socket, stores nothing and asks for nothing but its files.
  **What is simulated:** the browser is told to take the stand-in's
  certificate, which nothing vouches for.
- Every one of those scenarios ends with the
  [blanket checks](../../docs/for-humans/behaviour/web-monitor/acceptance.md#blanket-checks),
  which the harness makes: two after every Web and Page scenario, and after
  every Web scenario a third, that all the web monitor keeps is its user's
  alone. `crates/climon2-e2e/tests/web_checks.rs` and
  `crates/climon2-e2e/browser/tests/blanket.spec.ts` hold that each check
  fails a scenario that leaves a secret, session text, a stored value, a
  request to another address or a file that others may open where it may
  not be. A test that puts a file into the home's `web` folder by hand
  makes it the user's alone, as the web monitor would.

They use the Web harness, `climon2_test_term::web`: it starts the program,
waits for its state file, asks the operating system what it listens on,
sends it requests, moves its clock, reads its log and stops it. Every wait
there is for an effect.

The requests of `web_requests.rs` are sent by the
[browser stand-in](../../GLOSSARY.md#testing), `climon2_test_term::browser`.
So far it is a visitor: it sends one request on a connection, exactly as the
test wrote it, and reads the answer. It checks every answer with its own
code, written by hand from the resolutions and sharing nothing with this
crate: each fixed header once with its exact value, an exact content type, a
length that is the body's, and no header outside the agreed list.
`climon2_test_term::browser_pairing` is the stand-in as a browser that
pairs: it makes a P-256 key of its own, enters a code as the page does, and
works out the check number and the browser ID from its key with its own
code, written from the sign-in page. A test that compares the two sides
compares two separate reckonings.

A test build of the executable carries the `test-hooks` marker, as every
shipped executable's does, so the release checks can tell it from a release.
The feature also compiles in the clock hook, as the session daemon's
`CLIMON2_DAEMON_CLOCK` is compiled in. In a test build the clock reads the
file `CLIMON2_WEB_CLOCK` names, when that variable is set:

- The file holds the milliseconds the clock has moved since the web monitor
  started. The clock stands still between the values the test writes, and
  stands at 0 until the file says otherwise. The date moves as far, from the
  system's date at the start.
- Once a turn that read a new value ends, the web monitor writes that value
  to the file's `.ack` sibling. Whatever was due at that time has then been
  done and recorded.

`WebClock` and `WebMonitor::move_clock` in the harness write the file and
wait for the `.ack`, so a test moves the web monitor's time and waits for
the effect, never for time to pass. A release build reads no such file:
`cargo test -p xtask --test test_hooks` checks that the variable is named
only in code a test build compiles, and that a packaged test that sets it
says what it does against a release archive.

A test build has one transport too, which the file that
`CLIMON2_WEB_TRANSPORT` names sets, when that variable is set
(`src/transport/hooked.rs`). It is installed under every name, so the test
chooses one with `web.transport` as a user does. It reports each address the
file lists, one on a line, when the web monitor starts, and withdraws each
that the file lists no longer. It carries nothing: the test's own proxy
does. A test puts a changed file in its place whole. The same check holds
for this variable.

A command of `c2 web` reads the same clock, so a test moves the 5 seconds a
command waits for the web monitor. A test build's command also states the
build that `CLIMON2_WEB_COMMAND_BUILD` names, when that variable is set, in
place of its own: a test puts a command of another version before a web
monitor with it (WCMD-06). The same check holds for that variable.

`tests/revoke_all.rs` runs `revoke --all` of the executable beside a web
monitor that the test itself started in its own home and holds: that
process is the only one the command is ever let stop in a test.

## Executed scenarios

The scenarios of the acceptance documents that tests run so far, each with
the layer its tests prove and the part they cover. A row starts with the
scenario's ID and its layers before the first colon, and names each test in
backticks: `cargo test -p xtask qualify::web` fails when a row names a
scenario the documents do not list, a layer the scenario does not require,
no layer, or a test no crate defines. A crate's own tests of part of a
scenario say `supplement` there instead of a layer.

| Scenario | Named test |
|---|---|
| WREQ-01 Web: `c2 web` listens on TCP loopback only, IPv4 and IPv6, and speaks plain HTTP, whatever the other `web` settings say | `wreq_01_c2_web_listens_on_tcp_loopback_only_and_speaks_plain_http` (`climon2-e2e/tests/web.rs`) |
| WREQ-01 Web: with the port taken on either loopback address, it refuses to start, says so, and tries no other port | `wreq_01_with_the_port_taken_c2_web_refuses_to_start_and_tries_no_other` (`climon2-e2e/tests/web.rs`) |
| WREQ-01-W Web: no other program binds either address at the port of a running `c2 web`, with any socket option, as the same account and as a second one, and what connects to `localhost` still reaches it, also with another program on the machine's other addresses at that port. That it refuses to start with an address taken is WREQ-01's | `wreq_01_w_no_other_program_takes_an_address_of_c2_web` (`climon2-e2e/tests/web_windows.rs`) |
| WLIFE-02-W Web, the part with no web view: Ctrl+C and Ctrl+Break stop it with 130 and a console that closes with 129; the state file and the port are gone, and the home starts another | `wlife_02_w_ctrl_c_and_ctrl_break_stop_c2_web_with_130`, `wlife_02_w_closing_the_console_stops_c2_web_with_129` (`climon2-e2e/tests/web_windows.rs`) |
| WLIFE-01 Web: a second web monitor in a home, on the same port or another, fails with the climon2 error code naming the first's process and port, and changes nothing; two homes do not affect each other | `wlife_01_a_second_web_monitor_in_a_home_fails_naming_the_first` (`climon2-e2e/tests/web.rs`) |
| WLIFE-02 Web: stopped by SIGINT, SIGTERM, SIGHUP and Ctrl+C while it controls a kept session, an ordinary one and one it took from a terminal, with a web view on each, one that shows none and one that said no `hello`: every web view is closed with 4002, the exit status is 130, 143 or 129, what was typed just before reached each session, the terminal controls its session again and the others run on with no controller, and the next web monitor shows them; the state file, the command socket and the port are gone, `c2 web list` works and `c2 web pair` says that none runs; no session text is in the log | `wlife_02_an_interrupt_leaves_every_session_and_closes_every_web_view_with_4002`, `wlife_02_a_termination_leaves_every_session_and_closes_every_web_view_with_4002`, `wlife_02_a_hang_up_leaves_every_session_and_closes_every_web_view_with_4002`, `wlife_02_ctrl_c_leaves_every_session_and_closes_every_web_view_with_4002` (`climon2-e2e/tests/web_stop.rs`) |
| WLIFE-02-W Web, with web views: WLIFE-02's sessions and web views, stopped by Ctrl+C typed in its console, by a Ctrl+C and a Ctrl+Break event, each with 130, and by closing its console, where the log says 129: every web view is closed with 4002 and every session is left as there. A sign-out and a shutdown reach the web monitor as a closed console does, and no test makes them | `wlife_02_an_interrupt_leaves_every_session_and_closes_every_web_view_with_4002`, `wlife_02_ctrl_c_leaves_every_session_and_closes_every_web_view_with_4002`, `wlife_02_w_ctrl_break_leaves_every_session_and_closes_every_web_view_with_4002`, `wlife_02_w_a_closed_console_leaves_every_session_and_closes_every_web_view_with_4002` (`climon2-e2e/tests/web_stop.rs`) |
| WLIFE-02 Web, on the test's clocks: web views that never answer keep the web monitor for 2 seconds and no longer, while its sessions are left, and further signals change nothing; a session kept for a web view that lost its connection is left as any other; a paste that was taken is handed over whole, and so are the keys of a session that answers late; a session whose daemon does not answer holds up no web view and no other session, no second web monitor starts meanwhile, and at the monitor's own deadline, not a millisecond before, the status is 125 with that session named; web views that read the history of a session that ended and of one that waits for its next retry are closed as any other, and neither session is waited for. That a web monitor which is killed leaves its sessions to the same rules is WSEL-06 | `wlife_02_a_web_view_that_never_answers_holds_up_no_session_and_the_stop_for_2_seconds`, `wlife_02_a_session_kept_for_a_lost_web_view_is_left_as_any_other`, `wlife_02_a_paste_that_was_taken_is_handed_over_whole_after_the_stop`, `wlife_02_a_session_that_does_not_answer_holds_up_no_web_view_and_no_other_session`, `wlife_02_web_views_that_read_history_are_closed_and_no_session_is_waited_for` (`climon2-e2e/tests/web_stop.rs`) |
| WLIFE-02 (supplement, #1414), in the crate: every web view is closed with 4002 once, one closed before keeps its code, and each is let go once it answers; what comes after the close is read and not done; a browser that reads late finds the close behind the rest; the 2 seconds to the millisecond, and the last use that is saved; what was typed, pasted and saved before the stop is handed over in order, and no session is taken; the wait for what is still to be sent, and its bound; no web view is gone or away for the library's thread once the web monitor stops | `wlife_02_every_web_view_is_closed_with_4002_and_let_go_once_it_answers`, `wlife_02_what_a_browser_sends_after_the_close_is_read_and_not_done`, `wlife_02_a_browser_that_reads_late_finds_the_close_behind_what_it_was_sent` (`src/views/stopping.rs`), `wlife_02_a_browser_that_never_answers_holds_the_stop_for_2_seconds`, `wlife_02_a_stop_is_over_once_every_browser_answered`, `only_an_interrupted_wait_is_no_failure` (`src/serve/stopping.rs`), `wlife_02_what_was_typed_before_the_stop_is_still_handed_over`, `wlife_02_no_session_is_taken_once_the_web_monitor_stops`, `wlife_02_a_save_before_the_stop_is_handed_over`, `wlife_02_the_monitor_is_stepped_until_nothing_is_owed_or_the_time_is_over` (`src/library/leaving.rs`), `wlife_02_no_web_view_goes_or_is_away_once_the_web_monitor_stops` (`src/showing/stopping.rs`) |
| WLIFE-03 Web: a new version is installed while web views show a kept session, another kept one and an ordinary one, and one shows none: the same process runs the new version's web monitor with its flags, on the same port, which answers a connection made meanwhile; a second `c2 web` is refused during and after; every web view is closed with 4001; every session is yielded at once; a page that is back by itself and one reloaded by hand have their session without a request, and one whose session a terminal controlled meanwhile shows the take control screen; the pairings are as they were, nothing more is in the `web` folder, the log has one restart record and two starts, and the terminal names the version once | `wlife_03_a_new_version_restarts_the_web_monitor_in_place_under_its_web_views` (`climon2-e2e/tests/web_restart.rs`) |
| WLIFE-03 Web, with nobody connected: the same, a session that a terminal controls stays the terminal's, a browser paired before signs in and controls a session it chooses, and a later look restarts nothing | `wlife_03_a_new_version_restarts_the_web_monitor_in_place_with_nobody_connected` (`climon2-e2e/tests/web_restart.rs`) |
| WLIFE-03 (supplement, #1415), in the crate: a due restart ends the loop after its turn and is recorded once; every web view is closed with 4001 within the 2 seconds of a stop; the library's thread parts every holder and says what its monitor remembers, and a recalled period waits until its session is listed; the web monitor gives up its listeners and its lock with the state file gone; the restart's command has the same flags and passes the periods outside its arguments and environment; a memo that holds anything else is nothing remembered, what does not fit is left out and nothing stale is passed on; a start takes the listeners and the lock that it is handed, serves on their port and writes its files anew, and refuses what does not listen on loopback at one port | `wlife_03_a_restart_that_is_due_ends_the_loop_after_its_turn` (`src/serve.rs`), `wlife_03_an_upgrade_restart_is_one_record_and_one_line_that_name_the_version` (`src/records.rs`), `wlife_03_every_web_view_is_closed_with_4001` (`src/views/stopping.rs`), `wlife_03_a_restart_closes_with_4001_and_stays_2_seconds_at_most` (`src/serve/stopping.rs`), `wlife_03_a_web_monitor_that_restarts_stops_too` (`src/showing/stopping.rs`), `wlife_03_every_holder_parts_and_what_is_remembered_is_said`, `wlife_03_a_period_is_recalled_once_its_session_is_listed` (`src/library/restarting.rs`), `wlife_03_a_library_that_restarts_says_what_its_monitor_remembers` (`src/library.rs`), `wlife_03_a_web_monitor_that_restarts_gives_up_its_sockets_and_its_lock` (`src/run.rs`), `wlife_03_the_restart_runs_web_with_the_same_arguments_and_passes_what_is_remembered`, `wlife_03_a_memo_that_holds_anything_else_is_nothing_remembered`, `wlife_03_what_does_not_fit_is_left_out_and_nothing_stale_is_passed_on`, `wlife_03_a_restart_that_fails_says_why` (`src/restart.rs`), `wlife_03_a_start_takes_the_listeners_and_the_lock_it_is_handed`, `wlife_03_a_start_that_cannot_take_what_it_is_handed_is_refused` (`src/start.rs`), `handed_listeners_are_on_loopback_at_one_port_or_refused` (`src/listen.rs`) |
| WLIFE-03-W Web: WLIFE-03, WLIFE-04 and WLIFE-05 run on Windows as they do elsewhere, and there the process that serves is another one, which the state file and `c2 web status` name. What only Windows has to show, with the release zip too: of the old process's files, sockets and pipes the new one holds the two listeners, the lock, the standard handles and the console alone, and no process that waits holds a listener or the lock; after two restarts Ctrl+C and Ctrl+Break end every process with 130, and a web monitor that is killed takes every one that waits with it and with its status; closing the console after a restart ends every one with 129 | the tests of the rows above and below, and `wlife_03_w_the_new_process_holds_the_listeners_and_the_lock_and_nothing_else`, `wlife_03_w_ctrl_c_and_ctrl_break_end_every_process_with_130_after_two_restarts`, `wlife_03_w_a_web_monitor_that_is_ended_takes_every_process_that_waits_with_it`, `wlife_03_w_closing_the_console_ends_every_process_with_129_after_a_restart` (`climon2-e2e/tests/web_restart.rs`) |
| WLIFE-03-W (supplement, #1438), in the crates: nothing sends notifications once the web monitor restarts; the new program takes the memo from the one that waits, which then holds nothing of it; it inherits nothing but the standard handles and the console | `wlife_03_nothing_sends_notifications_once_the_web_monitor_restarts` (`src/run.rs`), `wlife_03_w_the_program_that_is_started_takes_the_memo_from_the_one_that_waits` (`climon2-platform/tests/memo_windows.rs`), `the_program_that_is_started_inherits_nothing_but_the_standard_handles` (`climon2-platform/tests/handover_windows.rs`) |
| WLIFE-04 Web: `config.toml` is changed under a web monitor that was started with `--transport none`, then a new version is installed: the restarted one has the new settings with the flag over them, which the file's transport would otherwise refuse, and the port it had; a web view at a public address that the file lists no longer is closed with 4004 and the others with 4001, a request there gets the 421, and the state file, `c2 web status` and `c2 web pair` do not offer it; the pairings are as they were; a damaged `keybindings.toml` holds nothing back; a start by hand uses the new port | `wlife_04_a_restart_has_the_new_settings_with_the_flags_over_them_and_the_port_it_had` (`climon2-e2e/tests/web_restart.rs`) |
| WLIFE-05 Web: a new version is installed while `config.toml` has a setting out of its range: the old web monitor prints and records it once over several looks, its web view keeps its session and types in it, and a browser signs in; an unfinished edit is said as well; once the file is valid the web view is closed with 4001 and the web monitor restarts, with the corrected settings and the address of its flag still over them | `wlife_05_an_invalid_file_holds_the_restart_back_until_it_is_valid` (`climon2-e2e/tests/web_restart.rs`) |
| WLIFE-04 and WLIFE-05 (supplement, #1416), in the crate: valid settings hold nothing back and are read only once another version is current; invalid ones hold the restart back without end, are read every 500 milliseconds to the millisecond and said once each; a version that is taken back is forgotten; the settings are judged with the words of a start, with the flags over them, and a transport's addresses stay while it is named; one record and one line; the web views at an address that goes get 4004 | `wlife_05_valid_settings_hold_nothing_back`, `wlife_05_settings_that_a_start_refuses_hold_the_restart_back`, `wlife_05_a_version_that_was_taken_back_is_forgotten` (`src/upgrade.rs`), `wlife_05_the_next_start_is_judged_as_a_start_is`, `wlife_05_an_unsafe_runtime_directory_refuses_the_next_start_too` (`src/start.rs`), `wlife_05_a_restart_that_waits_is_one_record_and_one_line_that_say_why` (`src/records.rs`), `wlife_04_a_restart_closes_the_web_views_at_an_address_that_goes_with_4004` (`src/serve/stopping.rs`), `wlife_03_a_restart_that_is_due_ends_the_loop_after_its_turn` (`src/serve.rs`) |
| WCMD-08 Web, `c2 web`'s part: each end of each `web` setting's range is accepted; one past it, the wrong type and a wrong form stop it with the registry's message; a mistake in any table stops it; left out, `web.port` is 7280 | `wcmd_08_c2_web_takes_each_end_of_each_range_and_nothing_past_it`, `wcmd_08_c2_web_takes_each_end_of_the_port_range`, `wcmd_08_c2_web_checks_every_other_web_setting`, `wcmd_08_a_mistake_in_any_table_stops_c2_web`, `wcmd_08_with_no_config_file_c2_web_uses_port_7280` (`climon2-e2e/tests/web.rs`) |
| WCMD-08 Web, `c2 exec`'s part: a mistake in the `web` table stops `c2 exec` with 125 and the registry's message, and no session starts | `wcmd_08_a_mistake_in_the_web_table_stops_c2_exec_too` (`climon2-e2e/tests/web.rs`) |
| WCMD-10 Web: the prefix, the take-control key, the key mode, the key hints and the clipboard limit of `config.toml` each reach a web view; with other `tui` settings, of each of its tables, it is told exactly what it is told with none; a key mode that the user chose holds over the setting after a restart. What the limit does to a copy is WCLIP-05's, and the Page layer is in the prose above | `wcmd_10_a_web_view_follows_the_shared_settings_and_no_other_of_the_tui`, `wcmd_10_a_chosen_key_mode_outlives_the_setting` (`climon2-e2e/tests/web_settings.rs`) |
| WCMD-10 (supplement, #1392): of every setting there is, the web monitor's read of the file holds exactly those that the registry says it is given, so of `tui` the key mode and the key hints alone; the start record holds each of them | `every_setting_is_given_to_exactly_the_artefacts_it_lists` (`climon2-core/tests/config_registry.rs`), `every_setting_the_registry_hands_to_the_web_monitor_is_recorded` (`src/settings.rs`) |
| WLOG-01 Web, the "still running" record: the run's log gets one when 24 hours have passed on the test's clock, and none before | `wlog_01_a_still_running_record_comes_at_24_hours_and_not_before` (`climon2-e2e/tests/web.rs`) |
| WLOG-01 and WLOG-05 Web, on the test's clock: one web monitor is run through a start, a pairing that is cancelled, one whose code is entered wrong and expires, one that is completed, a passkey added, used and removed, web views connecting and leaving, a revocation, an expiry, "revoke all", an address reported and withdrawn, a protocol violation, 24 hours, an upgrade restart and a stop; each run has one log under the `web` role, each event is one record at the normal level with its fields, a web view's last record has its close reason and its counters, and the terminal has one plain line, in local time, for exactly the listed events | `wlog_01_every_event_is_one_record_with_its_fields_and_the_listed_ones_one_line` (`climon2-e2e/tests/web_records.rs`) |
| WLOG-02, WLOG-04 and WLOG-05 Web, at the most detailed level: two browsers show a session, take it from each other, lose control of one, kill one and delete one that ended, and one pairs with a relay and forgets it; each is one record with the session reference and the browser's name and browser ID; no title, screen text, key, paste or note of a session, no PIN and no browser's name as it was given is in any log; the terminal has the relay's two lines and nothing of a session | `wlog_02_session_activity_names_the_session_and_the_browser_and_holds_no_text` (`climon2-e2e/tests/web_records.rs`) |
| WLOG-01 (supplement, #1429), in the crate: a web view's last record, each reason and each counter, at a stop and a restart too; a protocol violation and a withdrawn address | `src/views/ending.rs`, `src/records/ended.rs`, `wlog_01_each_web_view_of_a_web_monitor_that_ends_is_recorded` (`src/serve/stopping.rs`), `src/records/noted.rs`, `wmsg_01_a_message_out_of_turn_closes_with_4007` (`src/views.rs`), `wloss_13_a_withdrawn_address_is_served_no_more_and_its_web_views_are_told` (`src/serve/withdrawing.rs`) |
| WLOG-02 (supplement, #1429), in the crate: what is recorded of a session and when, also over a lost connection and a page that is back; that a clipboard copy handed over is recorded with its size | `src/library/activity.rs`, `src/showing/acted.rs`, `src/records/session.rs`, `wlog_02_a_turn_records_what_a_web_view_did_with_a_session_once` (`src/serve.rs`), `wclip_01_a_copy_is_announced_in_every_web_view_and_sent_to_the_one_that_asks` (`climon2-e2e/tests/web_clipboard.rs`) |
| WLOG-06 Web: with the log full and its file then taken away, and with a log that the operating system refuses to write, the terminal says so once and the web monitor keeps serving | `wlog_06_a_full_log_is_told_once_and_c2_web_keeps_serving`, `wlog_06_an_unwritable_log_is_told_once_and_c2_web_keeps_serving` (`climon2-e2e/tests/web.rs`) |
| WREQ-02 Web, the `localhost` cases: `localhost` on any port is served; the two numeric addresses are redirected with 307 to the root of `localhost` on the web monitor's own port, whatever path was asked for; anything else, a missing or repeated `Host` included, gets 421 and the one fixed line; asked again afterwards, each address is answered as before | `wreq_02_localhost_is_served_the_numeric_addresses_redirected_and_the_rest_refused` (`climon2-e2e/tests/web_requests.rs`) |
| WREQ-02 Web, the public address cases: each listed public address is served exactly as it is listed; an unlisted name, and a listed name with another port, with port 443 written out or in another case, get 421 and the one fixed line; a page at a public address is that address over HTTPS and nothing else; `localhost` and the numeric addresses are answered as before; asked again afterwards, each address is answered as it was | `wreq_02_each_listed_public_address_is_served_and_no_other_name` (`climon2-e2e/tests/web_addresses.rs`) |
| WREQ-02 (supplement, #1351): the same cases on the request checks themselves, the forwarded host headers at a public address, and the addresses a pairing is started for | `each_listed_public_address_is_served`, `a_public_address_is_served_only_as_it_is_listed`, `the_origin_of_a_public_address_is_that_address_over_https`, `a_forwarded_host_must_name_the_public_address_host_names`, `the_served_addresses_are_localhost_and_those_listed` (`src/request/host.rs`), `the_listed_public_addresses_are_served` (`src/serve.rs`), `a_pairing_is_started_for_a_listed_public_address` (`src/site.rs`) |
| WREQ-05 Web: through the transport stand-in with both header options unchanged, the page is served at the listed address, and a browser is paired there and signs in; with the default rewriting every request gets the 421; no rule is loosened for a transport that rewrites one header alone, or both without saying so: its page's requests are refused, and a browser that came through it is paired at no public address and signs in at none | `wreq_05_unchanged_headers_work_and_rewritten_headers_are_refused` (`climon2-e2e/tests/web_addresses.rs`) |
| WREQ-06 Web: with no public address, and with public addresses and the one transport this release knows, `none`, the web monitor always starts; it prints `localhost`, then under each public address who can read its traffic and that it cannot tell whether the address is open to anyone, then the advice to stop the transport when the web monitor stops; a `web.transport` or `--transport` that names no installed plugin stops it at start with a climon2 error naming the setting. With the transport of a test build, which says nothing of who reads or reaches the address it reports: under that address, tagged with the transport, it prints that a third party can read and change the traffic and that anyone who knows the address can reach it; the sentences for a transport that does say are in the supplement | `wreq_06_with_no_public_address_c2_web_names_localhost_and_gives_the_advice`, `wreq_06_c2_web_says_who_can_read_the_traffic_of_each_public_address`, `wreq_06_a_transport_that_is_not_installed_stops_c2_web_naming_the_setting`, `wcmd_09_an_address_that_a_transport_reports_is_served_for_that_run_only` (`climon2-e2e/tests/web_start.rs`) |
| WREQ-06 (supplement, #1352), the plugin half through the seam, and the lines themselves: an address a transport reported is tagged with it and has the fixed sentence of each value of its two facts, the worst one for a fact that is missing, a port open to anyone included; a report that is no `https` origin is not served and is one line that repeats nothing of it; a provider's name is cut to 40 printable characters; the chosen plugin is started once, with the loopback port, and only once the port is held | `wreq_06_with_no_public_address_it_names_localhost_and_gives_the_advice`, `wreq_06_a_listed_address_is_treated_as_readable_by_a_third_party`, `wreq_06_a_reported_address_has_the_sentence_of_each_fact`, `a_report_that_is_no_address_is_said_to_be_not_served` (`src/described.rs`), `a_transport_that_names_no_installed_plugin_refuses_the_start`, `the_chosen_plugin_is_started_with_the_port_and_its_reports_are_taken`, `a_reported_address_that_is_no_https_origin_is_not_served`, `a_providers_name_is_cut_to_40_printable_characters` (`src/transport.rs`), `a_transport_that_is_not_installed_stops_the_start_naming_the_setting`, `a_refused_start_starts_no_transport` (`src/start.rs`), `wreq_06_a_start_says_who_can_read_each_address_and_records_what_was_reported` (`src/records.rs`), `lines_said_together_take_one_place_and_are_all_printed` (`src/terminal.rs`) |
| WCMD-09 Web: `-p`, `-a` and `-t`, short and long, each replace their setting for that run: the port listened on and the addresses served; `config.toml` is byte for byte as it was, and none is made where there was none; the next run is as the file has it. With the transport of a test build, an address it reports is served beside the listed one for that run, is not written to `config.toml`, and is refused at the next run | `wcmd_09_each_flag_replaces_its_setting_for_that_run_and_nothing_is_written`, `wcmd_09_an_address_that_a_transport_reports_is_served_for_that_run_only` (`climon2-e2e/tests/web_start.rs`) |
| WCMD-09 (supplement, #1352), the plugin half through the seam, and the flags themselves: an address a transport reported is served and described for that run beside the listed ones, is never written to `config.toml`, and is gone at the next run; each flag replaces its own setting and no other; a value its setting would refuse is a usage error; the CLI hands the flags to the web monitor in their long forms | `wcmd_09_a_reported_address_is_served_and_described_for_that_run_only`, `wcmd_09_a_flag_replaces_its_setting_for_that_run_and_writes_no_config` (`src/start.rs`), `the_three_flags_are_read_in_both_forms_and_handed_on_long`, `a_flag_value_its_setting_would_refuse_is_a_usage_error`, `each_flag_replaces_its_own_setting_and_no_other` (`climon2-core/tests/web.rs`), `the_flags_of_web_are_handed_to_the_web_monitor_in_their_long_forms` (`climon2-cli/tests/web.rs`) |
| WREQ-03 Web: on the socket and each `POST`, only an `Origin` that matches `Host` passes, and every other case is 403; a forwarded host header refuses a request and never admits one. A pairing request that passes and states no build of this web monitor gets the 409; a request for the socket that passes and is no WebSocket upgrade gets the 400; the passkey requests are not built yet, so one that passes gets the 404 | `wreq_03_only_a_matching_origin_passes_and_a_forwarded_host_only_refuses` (`climon2-e2e/tests/web_requests.rs`) |
| WREQ-04 Web: a page of another site, at another origin, a neighbouring one or none that a browser names, has the paired browser ask the web monitor; a file of the page is answered with nothing that lets the site read it and nothing for the browser to send again by itself; the socket and every `POST` get the 403, a made-up cookie or password included, and a request that asks first gets the 404; no browser is paired, an outstanding pairing code is neither taken nor counted against, and the paired browser's web view is told nothing | `wreq_04_another_site_reads_no_answer_opens_no_connection_and_changes_nothing` (`climon2-e2e/tests/web_impostor.rs`) |
| WREQ-08 Web, for the paths that exist so far: the page's files and the notification worker's script answer `GET` and `HEAD`; every other path and method, a cross-origin preflight request included, gets the one fixed 404 | `wreq_08_only_the_closed_list_answers_and_everything_else_gets_the_one_404` (`climon2-e2e/tests/web_requests.rs`) |
| WREQ-09 Web: every answer of WREQ-02, 03 and 08, errors and redirects included, carries the exact policy and every fixed header with an exact content type, and none that must never be sent | `wreq_09_every_answer_carries_the_fixed_headers_and_none_that_must_never_be_sent` (`climon2-e2e/tests/web_requests.rs`) |
| WREQ-15 Web: the document, the manifest and the notification worker's script are never stored, every other file is kept for a year under a name that holds the hash of its content, and each text file comes plain or as a compressed copy that decodes to it, as the request accepts. A build compiles in the copies it made: `climon2-web`'s supplement | `wreq_15_the_document_and_the_manifest_are_never_stored_and_named_files_are_kept_a_year`, `wreq_15_each_file_comes_plain_or_as_a_compressed_copy_that_decodes_to_it` (`climon2-e2e/tests/web_page.rs`); supplement: `wreq_18_the_program_answers_with_the_page_that_was_built` (`climon2-web/tests/page.rs`) |
| WREQ-16 Web: a `GET` that a browser marks as fetching a worker's script, at any path but the notification worker's own, at `localhost` and at a listed public address, gets the one worker that removes itself and reloads its pages, never stored, with every fixed header and no wider scope; a request without the mark, with another method, for another address or with a body is answered as ever | `wreq_16_a_request_for_a_foreign_workers_script_gets_a_worker_that_removes_itself` (`climon2-e2e/tests/web_impostor.rs`) |
| WREQ-16 (supplement, #1366): the same on the request checks themselves, the mark as a browser sends it, and the script | `a_request_for_a_foreign_workers_script_gets_the_worker_that_removes_itself`, `the_worker_removes_itself_and_reloads_its_pages`, `the_web_monitors_own_worker_path_is_the_one_exception`, `only_a_marked_get_is_a_request_for_a_workers_script`, `a_request_for_a_workers_script_passes_the_checks_of_a_file` (`src/request/remover.rs`) |
| WREQ-18 Contract: two builds of the same files give the same build identifier and the same bytes, and a changed file gives another; only xterm.js 6.0.0 and its fit and unicode11 addons are bundled beside climon2's own code, with their licences in the notices; the source map is built and is not among the served files; the running executable answers with the files of a fresh build | `wreq_18_the_same_files_give_the_same_build_and_a_changed_file_gives_another`, `wreq_18_only_xterm_js_and_its_two_addons_are_in_the_bundle`, `wreq_18_the_source_map_is_built_and_not_served`, `wreq_18_the_notices_hold_the_licences_of_what_the_page_includes`, `wreq_18_the_program_answers_with_the_page_that_was_built` (`climon2-web/tests/page.rs`) |
| WREQ-17 Web: two paired browsers' web views report violations with control characters, a path and a query in the blocked address; the log holds one cleaned and cut record with the origin alone for each distinct case of each connection, and the repeated ones leave as one count at 60,000 ms on the test's clock and not at 59,999; no path of the web monitor takes a report, the policy names no address for one, and the terminal says nothing | `wreq_17_a_reported_violation_is_one_cleaned_record_for_each_case_then_a_count` (`climon2-e2e/tests/web_policy.rs`) |
| WREQ-17 (supplement, #1367): what is kept of a report, the 8 records of a connection, the 16 records of a minute, the count, and a report before `hello` | `wreq_17_a_rule_and_an_origin_are_kept`, `wreq_17_only_the_origin_of_an_address_is_kept`, `wreq_17_a_text_is_cleaned_and_cut`, `wreq_17_any_other_text_is_not_kept`, `wreq_17_a_case_is_listed_once_for_a_connection_and_then_counted`, `wreq_17_a_connection_has_8_records_at_most`, `wreq_17_a_minute_has_16_records_at_most`, `wreq_17_each_case_is_one_cleaned_record_and_then_a_count`, `wreq_17_each_connection_has_its_own_cases`, `wreq_17_a_report_before_hello_is_not_read`, `wreq_17_the_reports_without_a_record_are_one_number_a_minute`, `wreq_17_a_count_that_is_lost_is_told_of` (`climon2-web`) |
| WREQ-14 (supplement, #1367), the build's half: the document states the SHA-384 hash of the script and of the stylesheet that the build serves, and a document that does not load both fails the build | `wreq_14_the_document_states_the_hash_of_its_script_and_its_stylesheet`, `a_document_without_its_script_or_its_stylesheet_fails_the_build` (`climon2-web/tests/page.rs`) |
| WREQ-18 Web: no source map is served and no file names one; the page is inside the packaged executable, and page files put on disk where a program might look change no answer | `wreq_18_no_source_map_is_served_and_no_file_names_one`, `wreq_18_the_page_is_inside_the_executable_and_no_file_on_disk_changes_it` (`climon2-e2e/tests/web_page.rs`) |
| WLIM-05 Web: request headers of exactly 32 KiB are accepted and one byte over is refused; a pairing body of 16 KiB is read whole and one byte over is refused for its size; a body where none is allowed is refused; thousands of page loads in a row are each answered | `wlim_05_exactly_the_cap_is_accepted_one_over_is_refused_and_none_for_arriving_too_often` (`climon2-e2e/tests/web_requests.rs`) |
| WSIGN-04 Web, for a pairing that `c2 web pair` starts: the code is 8 characters of the alphabet and is accepted with a space, with a hyphen, in lower case and pasted; both sides show the same six-digit check number, each by its own reckoning, and the command shows the address the new browser used; only the approval admits, under the name the user chose; the pairing is in an owner-only file that holds the public key only; the browser ID is the one the stand-in works out from its key | `wsign_04_a_browser_is_paired_once_the_command_approves_it` (`climon2-e2e/tests/web_pairing.rs`) |
| WSIGN-04 Web, what admits nobody: another code, Enter with Cancel chosen as it is at the start, keys typed before the buttons were drawn, and a command that ended | `wsign_04_a_browser_that_is_not_approved_is_not_paired` (`climon2-e2e/tests/web_pairing.rs`) |
| WSIGN-04 Web, a key pressed the moment the approval dialog is drawn counts: the command is held right after it wrote the buttons, and Ctrl+C is there when it goes on | `a_key_pressed_as_the_dialog_appears_counts` (`climon2-web/tests/web.rs`) |
| WSIGN-04 Web, the time limit: on the test's clock a browser still waits 299,999 ms after it entered the code, and at 300,000 ms the pairing has ended with nobody paired, the code refused, and the command and the browser each saying that the time ran out | `wsign_04_an_unanswered_pairing_ends_at_five_minutes` (`climon2-e2e/tests/web_pairing.rs`) |
| WSIGN-04 Web, for a pairing that a web view starts: the code is 8 characters of the alphabet and is accepted in lower case with a hyphen; the new browser is told the name of the paired browser whose approval it waits for; the web view is shown the six-digit check number that the new browser reckons from its own key, the name it gave itself and the address it used; only the approval admits, under a changed name and under the suggested one, and the new browser then signs in; a connection that did not sign in starts nothing | `wsign_04_a_paired_web_view_pairs_another_browser` (`climon2-e2e/tests/web_pair_from_view.rs`) |
| WSIGN-04 Web, the time limit of a pairing that a web view starts: on the test's clock, with the web view there all the time, a browser still waits 299,999 ms after it entered the code, and at 300,000 ms the pairing has ended with nobody paired, the code refused, and the web view and the browser each told that the time ran out | `wsign_04_a_web_views_unanswered_pairing_ends_at_five_minutes` (`climon2-e2e/tests/web_pair_from_view.rs`) |
| WSIGN-08 Web: a pairing outlives the web view that started it and is shown with the same code in another web view of the same paired browser; a web view of a different paired browser is shown none and can neither approve nor cancel it; on the test's clock the code is taken 119,999 ms after it was made; the new browser is told whose approval it waits for; the check number returns in a web view of the browser that started the pairing and in no other's, and the approval there pairs | `wsign_08_a_pairing_survives_its_web_view_and_returns_in_its_browser_alone` (`climon2-e2e/tests/web_pair_from_view.rs`) |
| WSIGN-08 Web, the five minutes away, on the test's clock: with a web view of a different paired browser connected meanwhile, the pairing still waits 299,999 ms after its browser's last web view left and is cancelled at 300,000 ms, with nobody paired and the waiting browser told that it ended; a pairing that `c2 web pair` started still waits with no web view connected for as long | `wsign_08_a_pairing_is_cancelled_when_its_browser_was_away_five_minutes` (`climon2-e2e/tests/web_pair_from_view.rs`) |
| WSIGN-08 (supplement, #1359): a web view cancels its paired browser's pairing and each web view of that browser is told; the code is then refused; a `pairing_start` for an address the web monitor is not served at closes its socket and starts nothing | `wsign_08_a_web_view_cancels_its_browsers_pairing_and_each_of_its_web_views_is_told` (`climon2-e2e/tests/web_pair_from_view.rs`) |
| WSIGN-08 (supplement, #1359), in the crate: who may see, approve and cancel a pairing; the five minutes away, to the millisecond, in the state machine and as a turn of the loop judges it; each state told once; the answers of each request | `a_pairing_is_cancelled_when_its_browser_was_away_five_minutes` (`src/pairing/starter.rs`), `a_pairing_is_cancelled_five_minutes_after_its_browser_was_last_there` (`src/site.rs`), `wsign_08_a_pairing_is_told_once_for_each_state_it_shows` (`src/telling.rs`), `wsign_08_the_pairing_reaches_every_web_view_of_its_browser_and_no_other` (`src/views/pairing.rs`) |
| WSIGN-06 Web, one browser and one refusal: a code with none outstanding, a wrong one, one too short or too long, none at all, a used one from a second browser and from the first once it is paired each get the same answer in every byte; only the first browser to enter the code is paired; no record holds the code | `wsign_06_a_code_admits_one_browser_and_every_refusal_is_the_same_answer` (`climon2-e2e/tests/web_pairing_code.rs`) |
| WSIGN-06 Web, the wrong codes: four leave the code good, the fifth cancels the pairing, the command says so, and the right code is then refused | `wsign_06_the_fifth_wrong_code_cancels_the_pairing` (`climon2-e2e/tests/web_pairing_code.rs`) |
| WSIGN-06 Web, a newer pairing: it replaces the one under way, with its code still out or already entered; the older command says why it ended and the newer one that it took another's place; the older code is refused and the newer one pairs | `wsign_06_a_newer_pairing_replaces_the_one_under_way_and_both_places_are_told` (`climon2-e2e/tests/web_pairing_code.rs`) |
| WSIGN-06 Web, the two minutes: on the test's clock a code is taken 119,999 ms after it was made, another is still outstanding at 119,999 ms, and at 120,000 ms its pairing has ended, the command says that the code expired, and the code is refused | `wsign_06_a_code_dies_at_two_minutes_and_not_a_millisecond_before` (`climon2-e2e/tests/web_pairing_code.rs`) |
| WSIGN-06 Web, the restart: a code still out and a code already entered are each refused by the web monitor that runs next, the browser that waited is told that its pairing ended, nobody is paired, and no file of the home holds the code | `wsign_06_a_code_does_not_survive_a_restart` (`climon2-e2e/tests/web_pairing_code.rs`) |
| WSIGN-07 Web: the pairing request sent again with the same code and key gets the same answer in every byte and spends no guess; a browser that asks every two seconds of the test's clock, stops and comes back is answered each time by a web monitor that then ends the connection, and asking gives the pairing no more time | `wsign_07_the_request_sent_again_gets_the_same_answer_and_nothing_is_held_open` (`climon2-e2e/tests/web_pairing_code.rs`) |
| WSIGN-01 Web: each connection of a paired browser has its own challenge; only a good signature of that challenge, by a key paired at the address the connection came to, signs in; a signature made for the other connection or for another address, a damaged and an empty one, an unknown key and a message that is no `sign_in` each get the same bytes, the close with code 4003; neither key nor signature is in the log; the pairing lasts across a restart of the web monitor. The stand-in's signed bytes, message and frames are its own code | `wsign_01_only_a_good_signature_of_its_own_challenge_signs_in` (`climon2-e2e/tests/web_signin.rs`) |
| WSIGN-02 Web: while the web monitor is stopped, the impostor stand-in answers at its address and receives everything a paired browser sends there: the request for the page, a good answer to a challenge of the stand-in's choosing, the `hello`, and a pairing code the user types; presented to the real web monitor, each message and all of them get the close with code 4003, the pairing request byte for byte and the code under another key are refused as any wrong code is, the file of paired browsers is as it was, and the browser signs in as before | `wsign_02_what_an_impostor_received_signs_in_to_nothing_and_pairs_nothing` (`climon2-e2e/tests/web_impostor.rs`) |
| WSIGN-12 Web: one browser paired at `localhost` and at a public address is two paired browsers with one entry each, and each signs in at its own address; neither key works at the other address, signing for either | `wsign_12_a_browser_at_two_addresses_is_two_paired_browsers` (`climon2-e2e/tests/web_addresses.rs`) |
| WSIGN-12 (supplement, #1351): a socket opened at a public address is held to that address | `an_upgrade_at_a_public_address_is_held_to_that_address` (`src/request/opening.rs`) |
| WSIGN-12 (supplement, #1351), with WSIGN-04 at a public address: a web view at a public address starts a pairing for that address and approves the new browser, which is paired there; the same key paired at `localhost` is another paired browser, which is shown nothing of that pairing and approves nothing in it; a pairing is started for no address that is not served exactly as it is written | `a_paired_browser_that_pairs_another_is_one_key_at_one_address` (`climon2-e2e/tests/web_addresses.rs`) |
| The 10 seconds to sign in (#1333), on the test's clock: an answer 9,999 ms after the connection was accepted signs in, and at 10,000 ms the connection has been ended with no close code; a connection that signed in is not ended | `a_connection_has_10_seconds_to_sign_in_and_not_a_millisecond_less` (`climon2-e2e/tests/web_signin.rs`) |
| WMSG-01 Web, except a `show`, which comes with a session to draw: beside real sessions, nothing but the challenge comes before `hello`; then `setup`, `monitor`, `sessions` and `selection` come once each, with the rows in the monitor's order and the number of sessions that need attention, and then only what changes, to each web view; the terminal in control of a session keeps it; no title or command is in the log | `wmsg_01_a_web_view_is_told_the_state_once_and_then_its_changes` (`climon2-e2e/tests/web_views.rs`) |
| #1337: starting the web monitor, and a web view that connects, take control of no session: the terminal in control of the only one still is | `starting_the_web_monitor_takes_control_from_no_terminal` (`climon2-e2e/tests/web_views.rs`) |
| WMSG-01 Web, the silence and the close, on the test's clock: a signed-in connection with no `hello` is there at 9,999 ms and ended at 10,000; after signing in, another first message and a second `hello` each close with 4007. A `hello` instead of `sign_in` gets 4003, as WSIGN-01 has it | `wmsg_01_a_silence_before_hello_ends_at_10_seconds_and_a_message_out_of_turn_closes` (`climon2-e2e/tests/web_views.rs`) |
| WMSG-06 Web: a browser that offers compression gets a socket with no extension | `wmsg_06_no_compression_is_negotiated` (`climon2-e2e/tests/web_views.rs`) |
| WMSG-02 Contract, the web monitor's side: a message of 65,536 bytes is taken and one byte over is not, in either direction; that, an unknown type, an unknown, a missing and a repeated field, a value out of range, invalid JSON and a request number that does not rise each close with 4007, change nothing and leave the other web view answered as before | `wmsg_02_a_message_over_65_536_bytes_is_too_long_and_nothing_after_it_is_read`, `wmsg_02_no_message_over_65_536_bytes_is_sent` (`src/socket.rs`), `wmsg_02_a_request_number_that_does_not_rise_is_a_violation`, `wmsg_02_a_request_that_asks_what_is_not_allowed_is_a_violation` (`src/asked.rs`), `wmsg_02_bytes_are_sent_as_one_binary_message_of_65_536_bytes_at_most` (`src/socket.rs`), `wmsg_02_a_message_at_the_limit_is_accepted`, `wmsg_02_each_violation_closes_with_4007_takes_no_effect_and_leaves_others_alone`, `wmsg_02_a_browser_that_stays_after_a_message_too_long_is_let_go_at_10_seconds` (`src/views.rs`), `a_browser_that_sends_a_message_too_long_before_signing_in_holds_no_place` (`src/visitors/signing.rs`) |
| WMSG-02 Web, the web monitor's side: the same request at 65,536 bytes is done; each violation closes its socket with 4007, sets nothing, writes no file and leaves a web view of the same browser and one of another untold and open. Every message the stand-in is sent is within the limit | `wmsg_02_a_violation_closes_its_socket_with_4007_and_takes_no_effect` (`climon2-e2e/tests/web_messages.rs`) |
| WMSG-03 Contract: each action of the monitor library has exactly one message, but scrolling and a change of size, keys and mouse reports, which are both the bytes of a binary message that says which, and a notice and the return to a session, which only the web monitor asks for; the test does not build for an action with none, and every message is read. Every request that is read gets exactly one `result`, with an error that is null or of the closed list, and a report gets none. | `wmsg_03_every_action_of_the_monitor_library_has_exactly_one_message` (`src/library.rs`), `wmsg_03_every_message_of_an_action_is_read`, `wmsg_03_every_request_has_exactly_one_result` (`src/views.rs`), `wmsg_03_a_request_about_a_session_has_its_result_once_the_librarys_thread_answered` (`src/views/showing.rs`), `wmsg_03_a_session_is_chosen_by_its_reference_by_one_web_view` (`src/library/stepped.rs`), `wmsg_03_a_refused_choice_changes_nothing` (`src/library/viewers.rs`), `wmsg_03_a_request_has_exactly_one_result`, `wmsg_03_a_request_that_is_answered_later_has_exactly_one_result`, `wmsg_03_a_refusal_names_a_code_of_the_closed_list`, `the_codes_are_those_of_the_protocols_errors_table` (`src/asked.rs`) |
| WTERM-02 Web: a session writes titles, links, clipboard writes, images, private strings, window operations and questions, in their escaped and their one-byte forms, before it is shown and while it is; the stand-in holds every byte it is sent, in the restoration and after it, to its own list of what may pass: well-formed text, no one-byte control in either form, no operating-system command and no other string, and none of the text those carried; the text around them is drawn. That the page's terminal answers nothing is held already (#1340); the rest of its Page layer comes with #1378 | `wterm_02_nothing_but_permitted_text_and_cell_control_reaches_a_browser` (`climon2-e2e/tests/web_show.rs`) |
| WTERM-02 (supplement, #1339), in the crate: the filter over every kind of string, every one-byte control in both forms, malformed and cut-off characters, an escape with controls before the byte that finishes it, and any cut of the stream into parts; a restoration and the bytes after it are one stream | `wterm_02_text_and_cell_control_pass_unchanged`, `wterm_02_no_one_byte_control_passes`, `wterm_02_no_operating_system_command_or_other_string_passes`, `wterm_02_an_escape_in_a_string_begins_something_new`, `wterm_02_a_control_does_not_finish_an_escape`, `wterm_02_bytes_that_are_no_text_do_not_pass`, `wterm_02_what_passes_does_not_depend_on_how_the_bytes_are_cut`, `wterm_02_nothing_that_passes_begins_a_string_or_is_a_one_byte_control`, `wterm_02_the_pages_tests_have_what_the_filter_passes` (`src/filter.rs`), `wterm_02_everything_a_web_view_draws_passed_the_filter` (`src/library/viewers.rs`) |
| WSEL-01 Web, beside a terminal's `c2 attach` and a monitor in a terminal: one `session_select` takes a session that nobody controls, one that the terminal controls and one that the monitor controls, and each of those two then shows that the session is viewed elsewhere; one `session_select` takes a session that another web view shows, at the new web view's size; the web view that lost it is told the take control screen and its words, is sent no byte more of the session, and what it types reaches no session; Take control takes a session back from the monitor and from the terminal; no text of a session is in the log. That no control period starts between web views is held with real session daemons on the monitor library (`a_choice_takes_a_session_from_another_holder_in_the_same_control_period`, `climon2-e2e/tests/holders_library.rs`). Its Page layer is `browser/tests/share.spec.ts`, above | `wsel_01_a_choice_takes_a_session_at_once_from_wherever_it_is_held` (`climon2-e2e/tests/web_share.rs`) |
| WSEL-09 Web: Take control pressed three times before any answer is one takeover and one `show`, and each press has its one result; for a session the web view has not selected it is `unavailable`; once the web view that took a session lets go of it the session goes back to the other (WSEL-04), where Take control is then nothing; of two web views that ask one after the other the last has the session and neither takes it back; while a terminal's client takes it too the last takeover wins from either side; what is typed at a lost session reaches no session. Its Page layer is `browser/tests/share.spec.ts`, above | `wsel_09_take_control_acts_once_and_the_last_takeover_wins` (`climon2-e2e/tests/web_share.rs`) |
| WSEL-03 Web, beside a terminal's `c2 attach`: a page opened by hand with nothing remembered has no session; reloaded after its user chose one it is shown that session and types in it, with no request; a second page of the same browser takes it from the first, which is told the take control screen; another paired browser has its own, none at first; the file has each and a web monitor started since goes there too; one that the terminal controls stays the terminal's until the user takes control; one that ended, also while it is listed with its history, and a browser revoked and paired again, bring no session and no error | `wsel_03_a_page_opened_by_hand_goes_to_the_session_its_browser_showed_last`, `wsel_03_a_page_opened_by_hand_takes_its_session_from_no_other_client`, `wsel_03_with_no_session_to_go_to_a_page_opens_on_the_sessions_list`, `wsel_03_a_session_that_ended_and_is_still_listed_is_not_gone_to` (`climon2-e2e/tests/web_reopen.rs`) |
| WSEL-03 (supplement, #1370), in the crate: what the file holds for each browser and when it goes; that only a successful choice, attention jump or Take control is remembered; which `hello` brings it back; that a page waits for the monitor's first look for sessions, and that a choice made meanwhile comes first; which sessions can be gone to | `wsel_03_each_paired_browser_has_the_session_it_showed_last`, `wsel_03_what_was_shown_last_goes_with_the_pairing` (`src/browsers/shown.rs`), `wsel_03_what_a_user_chose_is_what_their_browser_showed_last`, `wsel_03_the_session_of_a_jump_is_what_its_browser_showed_last`, `wsel_03_a_choice_that_cannot_be_saved_is_recorded_without_its_session`, `wloss_10_a_page_goes_where_it_was_opened_or_comes_back_to_where_it_was` (`src/views/remembering.rs`), `wsel_03_a_page_goes_to_its_session_and_is_shown_it`, `wsel_03_a_page_takes_its_session_from_no_other_client`, `wsel_03_a_page_waits_for_its_session_until_somebody_chooses`, `wsel_03_a_session_that_ended_or_is_not_listed_is_not_gone_to`, `wsel_03_a_page_goes_to_a_listed_session_once_the_monitor_has_looked` (`src/library/opening.rs`) |
| WSEL-04 Web, on the test's clock: the web view that holds a session loses its connection with a paste under way; at 14.999 seconds the web monitor controls the session, another web view that has it selected is on the take control screen and the session got nothing; at 15 seconds the session is that web view's, with a `show` at its size, and with no such web view it is yielded at 15 seconds and not before; a web view that switches away has no wait: the session goes back at once, or is yielded at once, and a web view that left it has no claim to it | `wsel_04_control_is_kept_for_15_seconds_after_the_holder_is_lost_and_no_longer` (`climon2-e2e/tests/web_grace.rs`) |
| WSEL-05 Web, beside a terminal's `c2 attach`: a session that nobody took comes back to its web view by itself; one that the terminal took comes back to the take control screen and the terminal goes on typing; Take control takes it; a session whose daemon withholds `yield-v1` stays controlled when its web view leaves it, where another is yielded, and a choice shows it again. That a return after a yield takes a session only when nobody controlled it since is held with real session daemons on the monitor library (`an_automatic_return_takes_back_only_what_nobody_controlled_since`, `climon2-e2e/tests/holders_library.rs`), and for a page that connects again in WLOSS-10 | `wsel_05_a_return_takes_a_session_from_nobody_and_a_choice_always_takes_it` (`climon2-e2e/tests/web_grace.rs`) |
| WSEL-05, LIM-15 Web and Fault, with a packaged relay and a real session daemon on another machine: the web monitor is stopped until the relay leaves the session's stream as fallen behind, and yields the session; going on, the web view shows and controls the session again with nobody asking; after a second fall, with a monitor on that machine taking the session meanwhile, the web view shows the take control screen and that monitor keeps control until Take control is pressed | `wsel_05_a_session_whose_stream_fell_behind_comes_back_unless_somebody_took_it` (`climon2-e2e/tests/web_behind.rs`) |
| WSEL-06 Web, on the test's clock: with every web view closed the session is yielded when the 15 seconds are over; a day later the web monitor runs, holds nothing, and shows a new web view the session with what it wrote meanwhile; killed outright while it holds a kept and an ordinary session, the kept one runs on with no controller and the ordinary one ends, and the next web monitor takes the kept one by a choice | `wsel_06_a_web_monitor_with_no_web_view_holds_nothing_and_runs_on` (`climon2-e2e/tests/web_grace.rs`) |
| WSEL-04 and WSEL-06 (supplement, #1369), in the crate, on a clock the test moves and against a monitor library the test plays: the line of a lost connection is kept for 14.999 seconds and gone at 15, counted from the turn that found it lost; a silent web view's wait begins when it is given up; a web view that was closed has none; a revoked pairing ends its own wait and no other; a line nothing is kept for is let go; no more than 16 are kept; a web view that is away is reported covered, unfocused and without a size, is sent no screen and has its choice ended; it parts at once when it holds no session or loses it; the web view left says its size anew | `wsel_04_a_lost_connection_keeps_its_line_for_15_seconds_and_no_longer`, `wsel_04_the_grace_of_a_silent_web_view_begins_when_it_is_given_up`, `wsel_04_a_web_view_that_was_closed_has_no_grace`, `wsel_04_a_revoked_pairing_ends_its_grace_at_once`, `a_line_that_nothing_is_kept_for_is_let_go`, `wsel_04_no_more_lines_are_kept_than_there_may_be_web_views` (`src/views/lingering.rs`), `wsel_04_a_web_view_that_is_away_keeps_its_session_and_sends_it_nothing`, `wsel_04_the_web_view_a_session_goes_back_to_is_told_and_shown_it`, `wsel_04_a_session_goes_back_at_once_when_its_holder_switches_away`, `wsel_04_a_web_view_that_holds_no_session_has_no_grace`, `wsel_04_a_web_view_that_loses_its_session_while_away_parts_at_once`, `wsel_04_a_choice_that_waited_is_over_once_its_web_view_is_away`, `wsel_06_with_every_web_view_gone_no_holder_is_left` (`src/library/grace.rs`), `wsel_04_a_web_view_that_is_away_is_sent_nothing_and_named_until_it_is_gone`, `a_web_view_that_was_forgotten_is_named_no_more` (`src/showing/away.rs`) |
| WSEL-08 Web, with three web views of different sizes on one session of a real daemon: the session fails, and all three read all of its history at the size it has under `Failed (exit 2) · read-only history`, the one that showed it without a new `show`; keys, mouse reports, a paste, another size, a second choice and Take control there change nothing and reach no program; the connection is lost and mended, and meanwhile all three read it, after which the web view that had the session has it back by itself and the two others show the take control screen until one asks for it; the daemon is killed, and the history stays under `Session no longer exists`, also for a web view that comes later; the session ends while its web view is away, while it is behind and while it is too large; a history larger than `web.limits.show_bytes` is cut to it, says so, and comes no faster than it is acknowledged. Its Page layer is `browser/tests/history.spec.ts`, above | `wsel_08_three_web_views_read_a_finished_session_at_once`, `wsel_08_a_session_that_comes_back_goes_to_the_web_view_that_had_it_alone`, `wsel_08_the_history_of_a_session_that_is_gone_stays`, `wsel_08_a_session_that_ends_while_its_web_view_is_away_is_read_in_the_other`, `wsel_08_a_large_history_is_held_to_the_limits_in_every_web_view`, `wsel_08_a_finished_session_whose_screen_is_too_large_says_so_everywhere` (`climon2-e2e/tests/web_history.rs`) |
| WSEL-08 (supplement, #1372), in the crate, against a monitor library the test plays: the banner of each state, a retry under way among them; a `show` of history at the size it has, whatever the web view reports; a picture that was followed to the end stays, with what turns its mouse and cursor off after it, once; no input is taken on it; a web view that is behind, has no room left, is too large, is away or has no size; a history chosen again is read on; a reconnect takes it from every web view and gives a reader nothing; a session that is listed no longer | `wsel_08_the_banner_says_the_status_and_what_happens_next`, `wsel_08_each_web_view_is_shown_history_at_the_size_it_has`, `wsel_08_a_picture_that_followed_its_session_to_the_end_stays`, `wsel_08_nothing_typed_on_history_reaches_a_session`, `wsel_08_a_web_view_that_is_behind_is_shown_the_history_once_it_draws_again`, `wsel_08_a_queue_with_no_room_at_the_end_is_made_anew`, `wsel_08_a_history_whose_screen_is_too_large_says_so`, `wsel_08_a_history_that_is_chosen_again_is_read_on`, `wsel_08_a_reconnect_takes_the_history_from_every_web_view`, `wsel_08_a_web_view_that_is_away_is_shown_nothing`, `a_live_session_that_is_chosen_again_begins_anew`, `a_picture_that_the_end_replaced_is_made_anew`, `a_history_goes_with_the_row_of_its_session`, `a_web_view_without_a_size_is_shown_no_history` (`src/library/history.rs`) |
| WSEL-10 (supplement, #1374), in the crate: what is said of a session that is not connected and has no history, with what is done to reach it again; the types of message that a web view may send are a closed list, and none of them stops the web monitor. Its Page layer is `browser/tests/states.spec.ts`, above | `a_sessions_shape_is_what_its_canvas_shows` (`src/library/stepped.rs`), `the_types_that_are_read_are_known` (`src/hello.rs`) |
| WSEL-02 Web, two web views on one session: the one on the take control screen is hidden, loses and gets the focus, opens and closes a panel, has a row highlighted, scrolls and is typed at, and takes nothing; its session is a forgotten relay's, and it goes to the one beside it, which it does not take either; nothing typed reaches a session and the attention stays. A deletion by a web view is WSEL-11 | `wsel_02_nothing_but_a_deliberate_act_takes_a_session` (`climon2-e2e/tests/web_viewing.rs`) |
| WSEL-07 Web, with a program that asked to be told of the focus: covered, glanced at, hidden, without the focus and scrolled back, the session stays controlled, its program hears that the focus went and that it came back, and attention stays until `session_acknowledge`, which waits for the session to be viewed; a choice, one made in a panel too, and Take control acknowledge once the session is drawn; a panel that opens first ends that; the take control screen and a page that is loaded again acknowledge nothing | `wsel_07_a_session_is_viewed_only_uncovered_and_acknowledged_only_by_an_act`, `wsel_07_a_choice_and_take_control_acknowledge_once_the_session_is_viewed` (`climon2-e2e/tests/web_viewing.rs`) |
| WSEL-07 (supplement, #1371), in the crate, against a monitor library the test plays: a choice made in a panel is not covered by it, and a panel after it covers it; `session_acknowledge` is for the selected session alone | `wsel_07_a_choice_made_in_a_panel_is_not_covered_by_it`, `wsel_07_attention_is_acknowledged_for_the_selected_session_alone` |
| WKEY-07 (supplement, #1397), with real sessions: the jump of a web view goes to the session that asked for attention last and not to the one that asked before it, and takes it; made in a panel, which closes, it acknowledges that session once it is viewed; the next jump goes to the other one; with none left, and with none at the start, it is `unavailable` with the words `No sessions need attention`, and the selection stays; a page opened afterwards goes to the session of the last jump | `wkey_07_a_jump_goes_to_the_session_that_asked_last_until_none_is_left` (`climon2-e2e/tests/web_jump.rs`) |
| WKEY-07 (supplement, #1397), in the crate, against a monitor library the test plays and against the library itself: the session that the library went to is the web view's as a chosen one is; a panel that the jump was made in covers it no more; with none nothing changes | `wkey_07_a_jump_has_the_librarys_session_chosen`, `wkey_07_a_panel_that_the_jump_was_made_in_covers_its_session_no_more`, `wkey_07_a_jump_with_no_session_to_go_to_changes_nothing`, `wkey_07_the_library_goes_to_no_session_that_needs_no_attention`, `a_jump_went_where_the_library_chose` (`src/library/jumping.rs`) |
| WSEL-11 Web, with several web views of two browsers on real sessions: a running session is deleted, and one that finished while its confirmation was open, and one whose connection is lost; a request with another offer, a second one and one for a session that is not listed begin nothing; the deleted session's program is gone, and its row, files and history with it; each web view that had it selected comes to its neighbour, or the one before, or none, and shows the take control screen, while the web view that holds the neighbour types on; a page opened later does not go to it; a web view that connects while the Delete is under way asks for nothing | `wsel_11_a_deleted_session_is_gone_everywhere_and_its_neighbour_is_taken_from_nobody`, `wsel_11_a_session_that_ended_meanwhile_is_deleted_only_as_it_is_offered_now`, `wsel_11_a_disconnected_session_is_deleted_once_its_daemon_is_reached` (`crates/climon2-e2e/tests/web_delete.rs`) |
| WSEL-11 (supplement, #1373), in the crate, against a monitor library the test plays: the two offers and no other; the offer compared as the Delete is begun; a request answered once; nothing begun once the web monitor stops; a choice that waited takes no neighbour after its session was deleted | `wsel_11_a_delete_names_one_of_the_two_offers`, `wsel_11_a_delete_is_refused_when_its_offer_is_another_now`, `wsel_11_each_offer_has_its_word`, `wsel_11_a_choice_that_waited_takes_no_neighbour_once_its_session_is_deleted`, `wsel_11_no_delete_is_begun_once_the_web_monitor_stops`, `wsel_11_a_delete_is_asked_once_and_answered_once` |
| WSEL-01 and WSEL-09 (supplement, #1368), in the crate, against a monitor library the test plays: a web view that lost its session is sent nothing more of it, with a full queue too, where its keys reach the session only while it holds it and a superseded restoration brings it no `show`; a lost session is let go of before its bytes are handed on; its input reaches no session; Take control is for the selected session alone; only the web view that shows a session hears that input was lost; a take that changes nothing has its answer and no new `selection`; two web views that take from each other in one turn; a later choice ends one that still waited for the session; a choice that got its session takes nothing back; nothing that waited is said to a web view without a picture; the two sentences of the take control screen; `session_take_control` is read and has one result | `wsel_01_a_web_view_that_lost_its_session_is_sent_nothing_more_of_it`, `wsel_01_a_lost_session_is_let_go_of_before_its_bytes_are_handed_on`, `wsel_09_input_of_a_web_view_that_lost_its_session_reaches_no_session`, `wsel_09_take_control_is_asked_for_the_selected_session_alone`, `wsel_09_a_take_that_changes_nothing_has_its_answer_and_no_new_selection`, `wsel_09_only_the_web_view_that_shows_a_session_hears_that_input_was_lost`, `wsel_09_two_web_views_take_a_session_from_each_other_in_one_turn`, `wsel_09_a_later_choice_ends_one_that_still_waited_for_the_session`, `wsel_09_a_choice_that_got_its_session_takes_nothing_back`, `wsel_01_a_web_view_that_is_behind_loses_its_session_and_is_sent_nothing` (`src/library/shared.rs`), `wsel_01_nothing_that_waited_is_said_to_a_web_view_without_a_picture` (`src/showing.rs`), `wterm_04_only_a_controlled_session_has_a_period_to_draw_in` (`src/library/stepped.rs`), `wmsg_03_a_request_about_a_session_has_its_result_once_the_librarys_thread_answered` (`src/views/showing.rs`) |
| WTERM-04 Web, a choice, a change of size and a switch, with each acknowledgement delayed and keys typed throughout: each is one `show` with a higher number at exactly the reported size, at the smallest and the largest size a session has too, and nothing of the picture before is in the one after; what is typed before a restoration is acknowledged, and for the `show` of another session, reaches no session; keys typed over a change of size reach the session in order and once, and a mouse report made then does not; a session not listed is gone, and input for a `show` that was never sent closes the socket. Falling behind is with WLIM-07 below; reconnecting comes with #1388. Its Page layer is held for a switch and a resize (`browser/tests/terminal.spec.ts`, above) | `wterm_04_each_change_is_one_show_and_only_current_input_reaches_a_session` (`climon2-e2e/tests/web_show.rs`) |
| WTERM-04 (supplement, #1339), in the crate, against a monitor library the test plays: a `show` only at the reported size and only of a controlled session; input dropped until the restoration is whole; keys and mouse reports over a change of size; every case that begins anew; a session too large; each web view a holder of its own; a chosen session that could not be taken at once; what an `ack` and a binary message may say | `wterm_04_a_show_is_at_exactly_the_reported_size`, `wterm_04_a_web_view_without_a_size_is_shown_nothing`, `wterm_04_input_is_dropped_until_the_restoration_is_drawn_whole`, `wterm_04_keys_typed_over_a_change_of_size_are_kept_and_mouse_reports_are_not`, `wterm_04_a_change_of_size_never_shows_more_than_was_reported`, `wterm_04_nothing_is_kept_over_a_change_of_size_of_a_picture_that_was_never_whole`, `wterm_04_input_for_an_older_restoration_reaches_no_session`, `wterm_04_a_session_that_is_not_controlled_takes_nothing`, `wterm_04_a_selection_is_told_as_the_session_stands`, `wterm_04_a_session_too_large_for_a_show_is_said_to_be`, `wterm_04_each_web_view_is_a_holder_of_its_own`, `wterm_04_a_chosen_session_that_was_not_connected_is_taken_once_it_is` (`src/library/viewers.rs`), `wterm_04_only_a_controlled_session_has_a_period_to_draw_in`, `a_sessions_shape_is_what_its_canvas_shows`, `what_the_library_answers_is_handed_on_as_it_is`, `a_web_view_answers_for_its_own_holder_and_nobody_for_any_other`, `what_the_monitor_says_of_a_sessions_bytes_is_heard_once` (`src/library/stepped.rs`), `wterm_04_a_restoration_is_painted_once_all_of_it_is_acknowledged`, `wterm_04_an_ack_of_what_was_not_sent_is_a_violation`, `wterm_04_input_is_passed_on_with_its_restoration_number`, `wterm_04_a_selection_is_told_when_it_changes_and_a_show_after_the_state` (`src/views/showing.rs`) |
| WTERM-05 (supplement, #1375), a paste over a socket into a real session (its Page layer is `browser/tests/typing.spec.ts`, above): it reaches the session as one text with a carriage return for each line end and no other control, in brackets only once the program asked, before what is typed after it; one made before the picture is whole, or for another session, is refused and reaches nothing | `wterm_05_a_paste_is_bracketed_as_the_program_asked` (`climon2-e2e/tests/web_show.rs`) |
| WTERM-05 (supplement, #1375), in the crate: what a paste types; which picture and which session it must name; one answer under its own number, with other requests between; a paste or a part that the protocol does not have closes the socket | `wterm_05_a_line_end_is_a_carriage_return_and_text_is_left_as_it_is`, `wterm_05_no_other_control_is_typed` (`src/pasted.rs`), `wterm_05_a_paste_is_for_the_session_as_it_is_shown_or_is_refused` (`src/library/viewers.rs`), `wterm_05_a_session_that_takes_no_input_takes_no_paste` (`src/library/stepped.rs`), `wterm_05_a_paste_is_passed_on_whole_and_answered_once`, `wmsg_02_a_paste_that_is_not_as_the_protocol_has_it_is_a_violation` (`src/views/pasting.rs`), `wmsg_03_a_request_in_parts_is_answered_under_its_own_number` (`src/asked.rs`) |
| WANN-06 Web, from a browser stand-in beside a real session: a name of 64 characters and a note of 4,096 bytes are stored as they were sent, and one over is refused; a control character is refused, but a line feed and a tab in a note; each of the sixteen colour names is stored and nothing else is one; a refusal names the field and holds nothing of the value, and the session's daemon keeps what it had; null unsets a field; a session that is not listed is gone; the web view selected nothing; no name and no note is in the log. Its Page layer comes with the annotations editor | `wann_06_the_web_monitor_holds_what_a_browser_sends_to_the_daemons_limits` (`climon2-e2e/tests/web_annotations.rs`) |
| WANN-06 (supplement, #1403), in the crate: the message and what is no `annotations_set`; each limit at its bound and one over, in characters of one to four bytes; each control character; the sixteen names; a refused value is asked of nobody and its number still counts; a save is asked of the library's thread as it was sent and has its one `result` when that thread answered | `wann_06_a_name_has_64_characters_at_most`, `wann_06_a_note_has_4096_bytes_at_most`, `wann_06_control_characters_are_refused_and_the_value_is_never_repeated`, `a_colour_is_one_of_the_sixteen_known_names`, `null_unsets_a_field`, `an_annotations_set_is_read_as_the_protocol_says` (`src/annotating.rs`), `wann_06_a_value_within_the_limits_is_saved_and_answered_once`, `wann_06_a_value_outside_the_limits_reaches_no_session`, `wmsg_02_a_save_whose_number_does_not_rise_is_a_violation` (`src/views/annotating.rs`) |
| WANN-05 Web, its half without a page, two web views beside a real session, one showing it and one its take control screen: a save of either reaches both as the session's row and as nothing else; a field the other did not save stays; of two saves of one field the last wins in both web views and in the session's daemon; two saves sent at once have a `result` each; saving selects nothing and takes nothing. What a page does with a draft is its Page layer, in `annotations-drafts.spec.ts` | `wann_05_saves_from_two_web_views_reach_both_and_the_last_wins` (`climon2-e2e/tests/web_annotations.rs`) |
| WANN-05 (supplement, #1403), in the crate, against a monitor library the test plays: each save has one answer for the web view that asked, in the order asked when two ask the same; another monitor's change answers nothing; a web view waits for one answer and a gone one for none; a save of a session that is listed no longer is gone; a reason that goes on is cut; an answer is left for the web view of its holder alone; a save for a session that is not connected or not listed, whatever the web view selected | `a_save_has_one_answer_for_the_web_view_that_asked`, `wann_05_the_same_save_from_two_web_views_has_an_answer_each`, `a_web_view_waits_for_one_answer_and_a_gone_one_for_none`, `a_save_of_a_session_that_is_listed_no_longer_is_gone`, `a_reason_that_goes_on_is_cut`, `an_answer_is_left_for_the_web_view_of_its_holder` (`src/library/saving.rs`), `a_save_is_answered_once_whatever_its_web_view_shows` (`src/library/stepped.rs`) |
| WANN-11 (supplement, #1403), in the crate: a row's colour is one of the sixteen names, each for its own colour, and a colour a browser sends is one of them exactly as written | `wann_11_a_rows_colour_is_one_of_the_sixteen_names` (`src/library.rs`), `a_colour_is_one_of_the_sixteen_known_names` (`src/annotating.rs`) |
| WANN-11 Web, with a session daemon stand-in, evidence for THR-07: a name, a note and a colour outside a limit, each alone and all together, reach the browser as not set; the session is still listed with its command; a colour reaches the browser only as one of the sixteen names; nothing of a value outside a limit is in any message; values at their limits pass as they are | `wann_11_annotations_outside_a_limit_reach_the_browser_as_not_set` (`climon2-e2e/tests/web_annotations.rs`) |
| WMSG-03 (supplement, #2373), in the crate and in the page's logic: Ctrl+Break is passed on between the keys around it, on every picture that takes keys and on no other, and not later; it is a violation where input is one; a held key and a paste under way send none; each browser's name for the key is known | `wterm_04_ctrl_break_is_passed_on_between_the_keys_around_it` (`src/views/showing.rs`), `wterm_04_ctrl_break_goes_where_the_keys_around_it_go` (`src/library/viewers.rs`), `wterm_06_input_that_waits_together_is_one` (`src/showing/waiting.rs`); `page/tests/named.test.ts`, `page/tests/emulator.test.ts`, `page/tests/showing.test.ts` |
| WMSG-03 Web, for Ctrl+Break (#2373): a program on Windows gets it once, between the keys before and after it and as no byte; one made before the picture is whole, or for the session shown before, reaches no program. On macOS and Linux nothing happens and the session goes on. Its Page layer is held too (`browser/tests/keys.spec.ts`, above) | `wmsg_03_ctrl_break_reaches_the_program_of_the_session_shown_once` (`climon2-e2e/tests/web_show.rs`) |
| WMSG-03 Web, for the actions of the library: beside real sessions, each request that asks for one gets exactly one `result` when it is done, and one with the code of the protocol's page when its session is not listed; reports get none. The errors that need a session in a state of its own are in the files of those requests | `wmsg_03_each_action_that_is_asked_for_has_one_result` (`climon2-e2e/tests/web_actions.rs`) |
| WMSG-05 Web, for a paste (a snapshot and a clipboard copy are below), and WTERM-06 Web, its first half: 1 MiB comes in parts, each acknowledged, with session output, a ping and another request between them; the session is typed nothing before the last part, then all of it in one pair of brackets, then what is typed next; a run whose connection is lost is typed nowhere; one byte over the limit closes the socket and is typed nowhere | `wmsg_05_a_paste_of_1_mib_comes_in_parts_and_arrives_whole` (`climon2-e2e/tests/web_pasting.rs`) |
| WTERM-06 Web, its second half (its Page layer is `browser/tests/pasting.spec.ts`, above): input for a session that takes none is taken from the web view all the same; what there was room for reaches the session in order, and the rest is said to be discarded and never comes; nothing is typed into the middle of a paste | `wterm_06_input_that_a_session_cannot_take_is_discarded_and_said`, `wterm_06_nothing_is_typed_into_the_middle_of_a_paste` (`climon2-e2e/tests/web_pasting.rs`) |
| WMSG-05, WTERM-06 (supplement, #1376), in the crate: a run is held to its order, its limit and 8 unacknowledged parts, and is given whole with its last one; keys that wait together are one request; which web view is told of discarded input, and once; a paste that the monitor library cannot send is refused | `wmsg_05_a_run_is_given_whole_with_its_last_part`, `wmsg_05_a_run_holds_no_more_than_its_limit`, `wmsg_05_a_part_out_of_its_order_or_with_nothing_is_not_taken`, `wmsg_05_no_more_than_eight_parts_are_unacknowledged` (`src/parts.rs`), `wmsg_05_a_paste_in_parts_is_asked_whole_after_the_last`, `wmsg_05_a_lost_run_is_never_resumed`, `wterm_06_discarded_input_is_said_once` (`src/views/pasting.rs`), `wterm_06_input_that_waits_together_is_one`, `wterm_06_input_joined_is_one_message_at_most` (`src/showing/waiting.rs`), `wterm_06_the_web_view_of_the_session_hears_that_input_was_lost` (`src/library/viewers.rs`), `wterm_06_a_paste_that_the_library_cannot_send_is_refused` (`src/library/stepped.rs`); the page's side: `page/tests/parts.test.ts`, `page/tests/pasting.test.ts`, `page/tests/said.test.ts` |
| WMSG-05 Web, for a snapshot, and WTERM-08 Web: 9,000 rows come in parts of one message at most, eight before the first is acknowledged, with session output and another request between them, and are the whole session; a second is refused while one goes; Refresh has what was written since; a lost connection ends a run; an acknowledgement of a part that was not sent closes the socket | `wmsg_05_a_snapshot_comes_in_parts_and_is_the_whole_session` (`climon2-e2e/tests/web_snapshot.rs`) |
| WTERM-08 Web, its limit, its refusals and whose session it is (its Page layer is `browser/tests/copy.spec.ts`, above): at the least `web.limits.show_bytes` the oldest rows are left out and the `result` says so; without room it is refused and the session goes on; a web view gets it only of the session it shows, and one whose session is taken gets no more of it | `wterm_08_a_snapshot_is_cut_from_its_oldest_rows_at_the_limit`, `wterm_08_a_snapshot_is_refused_when_there_is_no_room`, `wterm_08_a_snapshot_is_of_the_session_that_the_web_view_shows` (`climon2-e2e/tests/web_snapshot.rs`) |
| WMSG-05, WTERM-08 (supplement, #1380), in the crate: how rows are cut into messages, whatever their text; the run's window, its acknowledgements and its one result; that a snapshot is let go of once it is sent, refused, lost or not the web view's any more | `wmsg_05_a_snapshot_that_fits_is_one_part`, `wmsg_05_no_part_of_a_snapshot_is_over_the_message_limit`, `wmsg_05_a_part_is_filled_to_the_last_byte`, `wmsg_05_a_part_with_the_largest_numbers_fits`, `wmsg_05_a_row_of_many_marks_is_cut_between_whole_characters` (`src/snapshot.rs`), `wterm_08_a_snapshot_is_kept_until_it_is_sent_or_its_session_goes`, `wterm_08_no_snapshot_is_kept_for_a_connection_that_is_lost` (`src/showing/copied.rs`), `wterm_08_a_web_view_gets_a_snapshot_of_what_it_shows_alone`, `wterm_08_a_refusal_of_the_library_is_the_answer`, `wterm_08_a_snapshot_of_the_library_is_given_as_it_is`, `wterm_08_a_snapshot_goes_when_its_session_is_shown_no_more`, `wterm_08_there_is_no_snapshot_where_there_is_no_content` (`src/library/copying.rs`), `wmsg_05_no_more_than_eight_parts_go_before_the_first_is_taken`, `wterm_08_a_snapshot_says_whether_older_history_was_left_out`, `wterm_08_a_second_snapshot_is_refused_while_one_is_under_way`, `wterm_08_a_snapshot_is_over_when_its_session_goes`, `wmsg_05_an_acknowledgement_is_of_a_part_that_was_sent` (`src/views/copying.rs`) |
| WCLIP-01 Web, with two web views of which one holds the session: each of two copies toasts in both with the session and the size, and each row says the copy's number and size; no part and no text of a copy is sent before one asks; only the web view that asked receives the latest copy, exactly; the holder may ask too, each request fetches again, and asking takes nothing | `wclip_01_a_copy_is_announced_in_every_web_view_and_sent_to_the_one_that_asks` (`climon2-e2e/tests/web_clipboard.rs`) |
| WCLIP-02 Web, with a session behind a packaged relay and one of this machine: a web view that connects after a copy is shown no toast, is told its number and size and fetches it; a copy made while the link is down cannot be reached then and toasts when the link is back; a copy over its session's own limit says so with that limit, and the copy before it is still fetched | `wclip_02_a_late_web_view_a_link_gap_and_a_copy_too_large_for_its_session` (`climon2-e2e/tests/web_clipboard.rs`) |
| WMSG-05 Web, for a clipboard copy, and WCLIP-03 Web: 1 MiB of text with characters of every length comes in parts of one message at most, eight before the first is acknowledged, with session output and other requests between them; the session copies again meanwhile, which is announced; the old copy arrives whole and exactly, and the next request gives the new one | `wmsg_05_a_copy_goes_in_parts_and_wclip_03_arrives_whole_though_the_session_copies_again` (`climon2-e2e/tests/web_clipboard.rs`) |
| WCLIP-04 Web: a fetch in another web view abandons the one before it, which says so and is sent no part more; of two requests of one web view for one session the first is abandoned and the second is given the whole copy once; of two for two sessions the later one's copy arrives | `wclip_04_a_later_fetch_abandons_the_earlier_which_says_so` (`climon2-e2e/tests/web_clipboard.rs`) |
| WCLIP-05 Web, with `monitor.limits.payload.clipboard_kib` of the web monitor below that of its sessions: a copy of exactly the limit arrives; one of a byte more is refused with both sizes, in its toast and when it is asked for; a copy that is not valid text is refused in the web monitor's words; no part of either is sent | `wclip_05_a_copy_over_the_limit_or_not_text_is_refused_whole` (`climon2-e2e/tests/web_clipboard.rs`) |
| WCLIP-06 Web: a session with no copy, one whose daemon is lost while its copy is fetched, that session afterwards, one that has ended, and one that is not listed each have their own error, and no part is sent | `wclip_06_each_ending_has_its_own_error_and_sends_no_part` (`climon2-e2e/tests/web_clipboard.rs`) |
| WCLIP-08 Web: the connection is lost while a copy is on its way; the page that connects again is sent nothing of it and no answer to it, and its own request fetches the copy anew | `wclip_08_a_fetch_ends_with_its_connection_and_is_not_resumed` (`climon2-e2e/tests/web_clipboard.rs`) |
| WMSG-05, WCLIP-01, WCLIP-04, WCLIP-05, WCLIP-06, WCLIP-08 (supplement, #1411), in the crate: how a copy is cut into messages, whatever its text, and that it is printed as its size alone; the run's window and its acknowledgements; that a copy waits for the one web view that asked, and is let go of with its last part, with a later fetch of any web view and with a lost connection; each ending of the monitor library with its own code, against a library the test plays and against a real one | `wclip_05_a_copy_is_text_exactly_as_it_is_or_none`, `wclip_05_a_copy_is_printed_as_its_size_alone`, `wmsg_05_a_copy_that_fits_is_one_part`, `wmsg_05_no_part_of_a_copy_is_over_the_message_limit`, `wmsg_05_a_part_of_a_copy_is_filled_to_the_last_byte`, `wmsg_05_a_part_of_a_copy_with_the_largest_numbers_fits`, `wmsg_05_a_copy_is_cut_between_whole_characters`, `wmsg_05_each_part_of_a_copy_goes_on_where_the_last_ended` (`src/copy.rs`), `wmsg_05_a_run_that_goes_has_eight_parts_on_their_way_at_most` (`src/parts.rs`), `wclip_05_a_copy_waits_for_the_web_view_that_asked_until_it_is_sent`, `wclip_06_why_there_is_no_copy_is_given_once`, `wclip_04_what_an_earlier_request_came_to_is_dropped`, `wclip_04_a_later_fetch_abandons_a_copy_that_was_not_sent_whole`, `wclip_08_a_lost_connection_is_left_no_copy` (`src/showing/pulled.rs`), `wclip_01_a_copy_is_fetched_for_the_web_view_that_asks_and_no_other`, `wclip_05_a_copy_that_is_not_text_is_refused_and_not_kept`, `wclip_06_why_there_is_no_copy_is_the_answer`, `wclip_04_a_later_fetch_in_another_web_view_abandons_the_earlier`, `wclip_04_a_later_request_of_the_same_web_view_takes_the_place_of_its_earlier`, `wclip_08_a_copy_for_a_lost_connection_is_dropped`, `wclip_06_each_ending_of_the_library_has_its_own_code`, `wclip_06_the_library_is_asked_for_the_session_that_the_request_names`, `wclip_06_a_fetch_ends_once_with_its_copy_or_with_its_session` (`src/library/pulling.rs`), `wmsg_05_a_copy_goes_in_parts_of_which_eight_are_on_their_way_at_most`, `wclip_05_a_copy_is_dropped_with_its_last_part`, `wclip_06_a_fetch_without_a_copy_is_answered_with_why_and_no_part`, `wclip_04_a_later_request_abandons_the_earlier_of_the_same_web_view`, `wclip_04_a_copy_that_went_whole_is_done_whatever_follows`, `wclip_04_a_copy_that_another_web_view_abandons_ends_at_once`, `wmsg_05_an_acknowledgement_is_of_a_part_of_the_copy_that_was_sent`, `wmsg_05_a_copy_and_a_snapshot_go_side_by_side`, `wclip_08_a_copy_is_dropped_when_its_connection_is_lost` (`src/views/pulling.rs`) |
| WMSG-04 Web: the page of a paired browser that is one build behind gets close code 4000 as the first thing on its socket, and again when it connects just after its reload; its pairing requests get 409, which neither spends the code nor changes the pairing under way; the page of the web monitor's own build is served all the while | `wmsg_04_a_page_one_build_behind_is_told_before_any_challenge` (`climon2-e2e/tests/web_messages.rs`) |
| WMSG-07 Web: a page of another build gets 4000, a browser that did not prove itself 4003, a 17th web view by itself and one that gave way 4005, a message the protocol does not allow 4007, and every web view 4002 as the web monitor stops; none names a reason beside its code. 4004 is in the next row and 4006 in WLIM-02's. 4001 is not sent before the upgrade of a running web monitor ([#1415](https://github.com/jackgeek/climon2/issues/1415)) | `wmsg_07_each_reason_to_close_a_web_view_has_its_own_code` (`climon2-e2e/tests/web_close_codes.rs`) |
| WLOSS-13 Web, with the transport of a test build: the web view at an address that the transport withdraws is closed with 4004, its session is given up with no time passing, and requests there get the 421; an address that the settings list too, and `localhost`, are served as before; stopped, the web monitor closes the others with 4002 and nobody is let in; started again it lets each browser in with its pairing | `wloss_13_a_page_is_told_that_its_address_is_withdrawn_and_is_let_in_again_after_a_restart` (`climon2-e2e/tests/web_close_codes.rs`) |
| WLOSS-13 (supplement, #1387), in the crate: an address the transport withdraws is served no more from that turn on, one the settings list stays, and the web views at it are closed with 4004 once, also one that was signing in | `wloss_13_a_withdrawn_address_is_told_once_by_its_served_name` (`src/transport.rs`), `wloss_13_a_withdrawn_address_is_served_no_more` (`src/request/host.rs`), `wloss_13_the_web_views_at_a_withdrawn_address_are_closed_with_4004` (`src/views/withdrawing.rs`), `wloss_13_a_withdrawn_address_is_served_no_more_and_its_web_views_are_told` (`src/serve/withdrawing.rs`) |
| WLOSS-01 Contract: a ping is due at 5 seconds and not a millisecond before; 14.999 seconds of silence keep a connection and 15 end it, on each side | `wloss_01_a_ping_is_due_every_5_seconds`, `wloss_01_a_connection_is_lost_at_15_seconds_of_silence` (`src/heartbeat.rs`), `wloss_01_a_web_view_is_pinged_every_5_seconds_and_stays_while_it_answers`, `wloss_01_a_web_view_is_given_up_at_15_seconds_of_silence` (`src/views.rs`); the page's side: `page/tests/connection.test.ts` |
| WLOSS-01 Web, on the test's clock: `ping` messages every 5 seconds and none of the WebSocket's own; a web view that answers stays; one silent for 14.999 seconds is there and one silent for 15 is not. Its Page layer comes with the page's sign-in | `wloss_01_a_silent_web_view_is_given_up_at_15_seconds_and_not_before` (`climon2-e2e/tests/web_views.rs`) |
| WLOSS-03 Web, on the test's clock: a web view sends a paste whole and keys behind it, and its connection is lost before the session has taken the paste; what the web monitor had not given the session by then is never given to it, not when the session takes input again while the lost web view still holds it, not at the end of that web view's 15 seconds, and not when a web view of the same browser then shows the session; what the new web view types arrives next, once; no text of it is in the log. Its Page layer is `browser/tests/loss.spec.ts`, above | `wloss_03_what_a_lost_web_view_sent_is_not_given_to_its_session_later` (`climon2-e2e/tests/web_loss.rs`) |
| WLOSS-10 Web, beside a terminal's `c2 attach`, on the test's clock: a page that connects again by itself 14.999 seconds after its loss, or before its loss was found, has its session at once and types in it, while another tab that has the session selected is told nothing; after 15 seconds it has it back if nobody controlled it, and shows the take control screen if a terminal's client or another web view took it, also once that has left it; of two tabs the one that had the session has it back though the other comes first, and another paired browser with the same identifier does not; a web monitor started again gives nothing back; a session that ended shows its history, and a deleted one is gone with no error; a hidden tab keeps its session for a minute, and takes nothing as it is seen again | `wloss_10_a_page_that_is_back_within_15_seconds_has_its_session_unseen`, `wloss_10_after_the_15_seconds_a_session_comes_back_only_if_no_client_took_it`, `wloss_10_a_session_that_another_web_view_took_does_not_come_back`, `wloss_10_of_two_tabs_the_one_that_had_the_session_has_it_back`, `wloss_10_a_web_monitor_that_was_started_again_gives_a_page_nothing_back`, `wloss_10_a_page_finds_its_session_ended_or_gone`, `wloss_10_a_hidden_tab_keeps_its_session_and_takes_none_when_it_is_seen_again` (`climon2-e2e/tests/web_resume.rs`) |
| WLOSS-10 (supplement, #1388), in the crate, against a monitor library the test plays: which library holder a page is once it is back, in time, too late, unknown, or lost again at once; that its session is covered before it has it back; that a page is told its state only once it is known how its session stands; that a choice made meanwhile comes first; how many pages are remembered; which `hello` comes back to its session | `wloss_10_a_page_that_is_back_in_time_is_the_holder_it_was`, `wloss_10_a_page_that_is_back_too_late_is_the_holder_it_was`, `wloss_10_a_page_that_is_not_known_held_nothing`, `wloss_10_a_page_is_what_it_was_on_its_latest_connection`, `wloss_10_a_connection_that_ends_at_once_loses_the_page_nothing`, `wloss_10_another_tab_has_no_part_in_what_a_page_held`, `wloss_10_a_page_gets_no_other_session_than_it_names`, `wloss_10_a_session_is_covered_before_its_page_has_it_back`, `wloss_10_a_page_waits_for_its_session_until_its_user_chooses`, `wloss_10_a_page_comes_back_to_a_listed_session_once_the_monitor_has_looked`, `wloss_10_a_session_that_became_too_large_comes_back_saying_so`, `a_page_that_went_long_ago_is_forgotten` (`src/library/resuming.rs`), `wloss_10_a_page_is_one_of_its_paired_browser_alone`, `wloss_10_the_loop_waits_until_it_is_known_how_a_session_stands` (`src/showing/coming.rs`), `wloss_10_only_a_page_that_connects_by_itself_comes_back_to_its_session` (`src/hello.rs`), `wloss_10_a_page_is_told_its_state_once_its_session_is_known` (`src/views/remembering.rs`), `wloss_10_a_web_view_whose_page_is_back_elsewhere_is_over` (`src/views/lingering.rs`) |
| WPREF-01 Web: each change reaches a web view of another browser at once; every browser gets the same set when it connects again, and so does one paired later; the set is there after a restart, in a file only the user can read. Its Page layer comes with Settings (#1346) | `wpref_01_one_shared_set_is_applied_at_once_and_kept` (`climon2-e2e/tests/web_preferences.rs`) |
| WPREF-01 (supplement, #1345): the fields, their values and defaults, and the names of a key row, held to the list of all there ever were | `every_field_ever_added_is_kept_with_its_type_and_values`, `every_default_and_replacement_is_one_there_is` (`climon2-core/tests/preferences_registry.rs`), `a_key_row_skips_what_it_does_not_know_and_keeps_its_fixed_button` (`climon2-core/src/web_preferences.rs`) |
| WPREF-01 (supplement, #1345): every preference is changed, is in the message at once and is there after a restart; a new file holds every value but one a setting decides; a web view can choose nothing but a preference's own values | `wpref_01_each_preference_is_changed_and_kept`, `wpref_01_a_new_file_holds_every_value_but_a_settings`, `a_web_view_can_choose_nothing_but_a_preferences_own_values` (`src/preferences.rs`), `wpref_01_changed_preferences_are_told_once` (`src/telling.rs`), `wpref_01_a_changed_preference_is_told_to_every_web_view`, `requests_sent_at_once_are_answered_one_a_turn`, `a_request_the_protocol_does_not_allow_closes_and_changes_nothing` (`src/views.rs`) |
| WPREF-02 Web: a missing file, one that is not TOML and one without a version give defaults; a wrong field alone takes its default; the first problem is one line and one record without the file's contents; the file is as it was until a choice changes, and then every other byte is kept | `wpref_02_a_file_with_mistakes_is_used_as_far_as_it_goes` (`climon2-e2e/tests/web_preferences.rs`) |
| WPREF-02 (supplement, #1345): the same cases, each kind of mistake in each field, and a key row that is mended without a problem | `wpref_02_a_file_that_counts_as_missing_gives_defaults`, `wpref_02_a_wrong_field_alone_takes_its_default`, `wpref_02_a_write_changes_one_field_and_nothing_else`, `a_key_row_of_the_file_is_mended` (`src/preferences.rs`), `wpref_02_a_wrong_preferences_file_is_one_record_and_one_line` (`src/records.rs`) |
| WPREF-03 Web: a choice that cannot be saved is answered `not_saved` with why, holds in every web view for the run, leaves one record, and is saved when it is made again and can be. Its Page layer, where the web view that chose it says so in a toast, is `browser/tests/preferences.spec.ts`, above | `wpref_03_a_choice_that_cannot_be_saved_holds_for_the_run` (`climon2-e2e/tests/web_preferences.rs`) |
| WPREF-03 (supplement, #1345, #1399): the choice that is held and tried again, its answer, its one record, and the toast in the web view that chose it alone | `wpref_03_a_choice_that_cannot_be_saved_holds_and_is_tried_again` (`src/preferences.rs`), `wpref_03_a_choice_that_cannot_be_saved_is_answered_not_saved` (`src/views.rs`), `wpref_03_a_choice_not_saved_is_one_record` (`src/records.rs`), `wpref_03_a_choice_that_was_not_saved_is_said_in_a_toast` (`src/views/toasts.rs`) |
| WKEY-04 Web, the damaged entry: with one in `keybindings.toml` the web monitor starts, says the first problem once on its terminal, records once that there is one, and tells its web views; the command of the entry keeps its default, the other entries hold, and a default key that the user gave to another command is no longer the first one's. What the key bindings screen shows is `browser/tests/key-bindings.spec.ts`, above | `wkey_04_a_damaged_entry_is_said_and_refuses_no_start` (`climon2-e2e/tests/web_keys.rs`) |
| WKEY-03 Web: a key bound, taken from another command, removed and reset by one web view is told to a web view of another browser at once and is in `keybindings.toml`, where every other entry stays; a key that another command has is refused with that command's ID, and `Tab`, `Shift+Tab` and a key outside the vocabulary with the terminal monitor's reasons, and nothing changes. Its Page layer is in the prose above | `wkey_03_a_changed_key_is_every_web_views_and_the_files` (`climon2-e2e/tests/web_keys.rs`) |
| WKEY-04 Web, the file that cannot be written: the key is answered `not_saved` with why, holds in every web view for the run, leaves one record, and is gone after a restart | `wkey_04_a_key_that_cannot_be_saved_holds_for_the_run` (`climon2-e2e/tests/web_keys.rs`) |
| WKEY-03 and WKEY-04 (supplement, #1395), in the crate: the three requests as the protocol has them, each told to every web view after its `result`; a command that is none closes the web view; an ignored entry is marked until it is replaced, and what is wrong with the file is said for as long as it is so; a key not saved is one record | `the_binding_requests_are_read_as_the_protocol_says` (`src/hello.rs`), `wkey_03_a_change_is_every_web_views_and_the_files`, `wkey_03_a_refused_key_changes_nothing`, `a_command_that_is_none_is_a_protocol_violation` (`src/views/binding.rs`), `wkey_03_what_the_library_refuses_is_refused`, `wkey_04_an_ignored_entry_is_marked_until_it_is_replaced`, `wkey_04_a_file_that_is_none_is_said_until_a_change_writes_one`, `wkey_04_a_key_that_cannot_be_saved_holds` (`src/library/keys.rs`), `wkey_04_a_key_not_saved_is_one_record` (`src/records.rs`) |
| #1391, for the Page layer of the palette and the keys: what a web view is told of what can run. With no session selected no command about one can run; with two web views on one session, the one that lost it can take control and the one that holds it cannot; Exit the monitor and Toggle chrome never can. Each command comes with its name and the session that it acts on (#1396) | `each_web_view_is_told_what_can_run_there`, `a_web_view_is_told_the_commands_by_their_names` (`climon2-e2e/tests/web_keys.rs`) |
| WKEY-02, WKEY-04 and WKEY-06 (supplement, #1391), in the crate: every command of the library in its order, with its name, the session it acts on, where its keys act, each key, where that comes from and what may be wrong with it, but nothing that a browser does better than a terminal; the prefix and the take-control key of the settings; a damaged entry, a file that is none and an entry of 100,000 characters are each said in at most 300; a problem is one line on the terminal and one record that quotes nothing; each command that cannot run with why; both messages come before the preferences, and again only when they are others | `wkey_02_the_default_keys_are_the_librarys_table`, `wkey_02_the_users_keys_are_told_with_where_they_come_from`, `wkey_04_a_damaged_file_is_said_and_never_refused`, `wkey_06_what_cannot_run_is_told_with_why` (`src/library/keys.rs`), `wkey_04_a_damaged_key_bindings_file_is_one_record_and_one_line` (`src/records.rs`), `wkey_02_the_keys_and_what_can_run_are_told_before_the_preferences` (`src/telling.rs`) |
| WREV-01 Web: a browser revoked by `c2 web revoke`, by another paired browser and by itself has its every web view closed at once with 4003, one that had not said `hello` included, and its good signature is refused from then on; no other browser's web view is touched; revoked with the web monitor stopped, it is refused when the web monitor runs again. Its Page layer is in the prose above | `wrev_01_a_revoked_browser_is_closed_at_once_and_signs_in_no_more` (`climon2-e2e/tests/web_revoke.rs`) |
| WREV-01 (supplement, #1355): the request closes that browser's web views before its `result`, a closed web view is told and gives nothing more, a browser that revokes itself gets no `result`, and reading the file again closes the web views of a pairing that is gone, before the command is answered | `wrev_01_another_browser_revokes_and_every_web_view_closes_with_4003`, `wrev_01_a_closed_web_view_is_told_nothing_and_takes_nothing`, `wrev_01_a_browser_that_revokes_itself_is_closed_as_any_other`, `wrev_01_reading_the_file_again_closes_the_web_views_of_pairings_that_are_gone` (`src/views/revoking.rs`), `wrev_01_a_reread_closes_the_web_views_of_a_gone_pairing_and_then_answers` (`src/serve.rs`) |
| WREV-01 (supplement, #1357): a lock that another program goes on holding is waited for with a limit; `c2 web revoke` and `c2 web edit` wait 5 seconds on their clock, once for both locks, change nothing under a lock they do not have, name it and fail; a lock let go in time is had; a turn of the web monitor tries 5 times more and then fails the change, with the file as it was | `a_lock_that_is_never_let_go_fails_the_command_and_changes_nothing`, `the_locks_of_one_command_are_waited_for_5_seconds_in_all`, `a_lock_that_is_let_go_in_time_is_had` (`src/revoke.rs`), `a_lock_that_is_never_let_go_fails_the_command_and_renames_nobody` (`src/edit.rs`), `a_lock_that_is_never_let_go_fails_each_change_and_changes_nothing` (`src/browsers.rs`, `src/passkeys.rs`), the tests of `src/lock.rs` |
| WREV-03 Web: an unused pairing is there at 30 days less a second and ends at 30 days, with one record and one terminal line, and its good signature is refused from then on; a browser with a web view connected throughout stays paired at 30 and at 400 days; with `web.pairing_days = 1` the bound is a day, and it counts from the last use. That an expiry is announced in the web views is WTOAST-03's, below | `wrev_03_an_unused_pairing_ends_at_30_days_and_a_connected_browsers_never`, `wrev_03_the_days_are_those_of_the_setting_and_count_from_the_last_use` (`climon2-e2e/tests/web_expiry.rs`) |
| WREV-03 (supplement, #1358): the rule to the second, the ending of the unused and never of the connected, a date that leaps, the judging once a second, a pairing that cannot be removed, the sign-in that refuses an ended pairing the file still holds, and the record and line | `wrev_03_a_pairing_ends_when_it_was_not_used_for_its_days`, `the_pairings_that_end_go_from_the_file_and_no_other` (`src/browsers.rs`), `wrev_03_an_unused_pairing_ends_at_the_bound_and_a_connected_one_never`, `wrev_03_the_days_count_from_the_last_use`, `wrev_03_a_date_that_leaps_ends_no_pairing_in_use`, `the_pairings_are_judged_once_a_second`, `an_ended_pairing_that_cannot_be_removed_is_recorded_once_and_tried_again` (`src/uses.rs`), `wrev_03_an_ended_pairing_signs_in_no_more_though_the_file_holds_it` (`src/site.rs`), `wrev_03_an_expiry_is_one_record_and_one_line` (`src/records.rs`), `wrev_03_a_turn_ends_the_pairing_that_was_not_used_for_its_days` (`src/serve.rs`) |
| WREV-04 Web: last used is saved when the browser connects, at the hour and not a second before, and when its last web view leaves, not when one of two does; it is in the file after a restart, and the browser signs in again. A notification that is sent, and a fetch of the address it opens, are no use: the pairing ends at its days all the same | `wrev_04_last_used_is_saved_on_connecting_each_hour_and_on_leaving_and_is_kept` (`climon2-e2e/tests/web_expiry.rs`), `wpush_08_a_browser_is_warned_once_three_days_before_its_pairing_ends` (`climon2-e2e/tests/web_following.rs`) |
| WREV-04 (supplement, #1358): when a last use is saved and which time, the hour on the measuring clock, a save that fails, and the file's entry | `wrev_04_a_last_use_is_saved_on_connecting_and_once_an_hour`, `wrev_04_a_last_use_is_saved_when_the_last_web_view_has_left`, `the_hour_is_measured_and_the_date_is_saved`, `a_last_use_that_cannot_be_saved_is_recorded_and_tried_again` (`src/uses.rs`), `a_last_use_is_saved_for_the_pairings_named_and_no_other`, `a_last_use_is_not_saved_to_a_damaged_file_or_without_the_lock`, `an_entry_with_no_last_use_counts_from_its_pairing` (`src/browsers.rs`), `wrev_04_a_turn_saves_the_last_use_of_a_browser_that_connects_and_that_leaves` (`src/serve.rs`) |
| WCMD-01 Web: each verb that exists, `pair`, `status`, `list`, `edit` and `revoke`, by its name and by its shortcut, does what the command table says with a web monitor running and exits 0; bad usage exits 2; a climon2 error exits 125 | `wcmd_01_every_verb_and_its_shortcut_exits_0_2_or_125` (`climon2-e2e/tests/web_status.rs`) |
| WCMD-02 Web: `c2 web status`, as text and as JSON, with the web monitor running, stopped, killed with its state file left behind, and with a state file that cannot be read, exits 0, 1, 1 and 125; both forms say how notifications stand, and name a push host that was refused with its browser and the setting that allows it, and nothing else of the address; the next web monitor remembers none. With a listed host removed and listed again: `wpush_03_only_a_known_or_listed_push_host_is_ever_sent_to` | `wcmd_02_status_tells_a_web_monitor_that_runs_from_one_that_does_not` (`climon2-e2e/tests/web_status.rs`), `wpush_03_only_a_known_or_listed_push_host_is_ever_sent_to` (`climon2-e2e/tests/web_notifications.rs`) |
| WCMD-02 (supplement, #1413): the exact text and JSON; who reads and who reaches an address, as a transport reported it; another home's web monitor at the same socket is not this home's; no answer within 5 seconds, another build and a damaged file are 125; what the web monitor answers; which web views count. With #1420: the lines and the JSON of notifications, offered or not; who counts as on and who as not working; the 8 refused hosts that are remembered | `wcmd_02_how_notifications_stand_is_said_with_each_host_that_is_not_known`, `wcmd_02_notifications_that_are_not_offered_are_said_with_the_reason`, `wcmd_02_the_last_refused_push_hosts_are_remembered_and_no_more` (`src/push/working.rs`), `wcmd_02_notifications_are_on_in_the_paired_browsers_whose_host_is_known` (`src/push/subscribers.rs`), `wcmd_02_no_state_file_and_one_left_behind_are_not_running`, `wcmd_02_a_web_monitor_that_runs_says_how_it_stands`, `an_address_says_who_reads_and_who_reaches_it`, `another_homes_web_monitor_is_not_this_homes`, `wcmd_02_what_cannot_be_told_fails_and_says_why` (`src/status.rs`), `a_command_is_told_how_the_web_monitor_stands` (`src/serve.rs`), `a_web_view_counts_from_its_hello_until_it_is_closed` (`src/views/counted.rs`), `status_exits_1_with_no_web_monitor_and_125_when_it_cannot_tell` (`tests/web.rs`) |
| WCMD-04 Web, listing and renaming; revoking is WREV-01's: `c2 web list` and `c2 web edit` work with the web monitor running and stopped; a browser is named by its name or its browser ID; a shared name is refused with the IDs; `edit` needs its option; a running web monitor has acted on a rename when the command returns; stopped, a pairing whose days are over is not listed, and a `config.toml` that cannot be used fails the list | `wcmd_04_list_and_edit_work_with_the_web_monitor_running_and_stopped` (`climon2-e2e/tests/web_list.rs`) |
| WCMD-04 Web, muting (#1423): `c2 web list` says `on` and `off` for each browser, as a table and as JSON; `c2 web edit --notifications off` deletes one browser's subscription with the web monitor running, which has told the web views when the command returns, and stopped; a web view does the same with `browser_mute`; the browser is told of nothing more and stays paired; `on` and any other value are bad usage | `wcmd_04_another_browsers_notifications_are_turned_off_and_never_on` (`climon2-e2e/tests/web_following.rs`) |
| WCMD-04 (supplement, #1423): the option and its one value; the lines the command says; a shared name, nobody's name, the lock and a damaged file turn nothing off; the request, its answers and that nothing in it says on; how a browser's notifications stand in the lists, from a running web monitor and from the home's files, and `not known` | `edit_turns_notifications_off_and_never_on` (`climon2-core/tests/web.rs`), `wcmd_04_it_turns_the_notifications_of_the_named_browser_off`, `wcmd_04_it_renames_and_turns_notifications_off_at_once`, `wcmd_04_what_names_no_one_browser_turns_no_notifications_off`, `wcmd_04_nothing_is_turned_off_without_the_lock_or_in_a_damaged_file`, `wcmd_04_a_running_web_monitor_is_asked_once_notifications_are_off` (`src/edit.rs`), `wcmd_04_a_browser_is_muted_by_its_id_at_every_address`, `wcmd_04_a_browser_that_cannot_be_muted_stays_as_it_is` (`src/push/subscribers/pairing.rs`), `a_browser_mute_is_read_as_the_protocol_says` (`src/hello.rs`), `wcmd_04_the_list_says_how_the_notifications_of_each_browser_stand` (`src/listing.rs`), `wcmd_04_a_stopped_home_lists_how_notifications_stand`, `wcmd_04_a_damaged_file_of_subscriptions_is_not_read_as_off` (`src/list.rs`), the tests of `src/push/stands.rs` and `src/push/commanded.rs` |
| WCMD-04 (supplement, #1356): the table and the JSON of a known home; who is connected as a running web monitor says it; `not known` and 125 when it does not say within 5 seconds or is another build; a damaged file; names shown in quotes; each refusal of a rename; the `list` command on the socket | the tests of `src/list.rs` and `src/edit.rs`, `a_question_is_answered_or_not_within_5_seconds` (`src/question.rs`), `list_is_answered_with_the_list_once`, `a_list_that_is_not_in_order_closes_its_connection` (`src/control.rs`) |
| WREV-02 Web: with two paired browsers, a passkey, a pairing code out and three web views connected, one of which had not said `hello`, `c2 web revoke --all` closes every web view with 4003, the code is good no more, no pairing and no passkey is left, nothing either browser signs is accepted again and the web preferences file is as it was; the web monitor runs on; stopped, the command removes all the same. With notifications on and all 64 visitor connections in use: the command returns as without them, the subscription and the notification key are gone, nothing more is sent and the next key is a new one. With an event after it: it is told to nobody | `wrev_02_revoke_all_closes_every_web_view_ends_the_code_and_removes_everything`, `wrev_02_the_subscriptions_and_the_key_go_and_visitors_cannot_delay_it` (`climon2-e2e/tests/web_revoke_all.rs`), `wpush_07_a_pairing_that_ends_takes_its_subscription_with_it` (`climon2-e2e/tests/web_following.rs`) |
| WREV-02 Web, on Windows (#1439, #2565), on a test build alone, while another program that lets nobody replace or remove a file has it open: a web monitor's change of the subscriptions, a command's change of the paired browsers and the start of a web monitor beside a left state file are each made once that program lets go. `c2 web revoke --all` waits for all four files together and for each alone, and nobody has the lock of the paired browsers meanwhile; with the paired browsers held to the end it fails and says so, and the other three files are gone | `wrev_02_a_file_is_replaced_though_another_program_has_it_open`, `wrev_02_paired_browsers_and_the_state_file_are_replaced_though_they_are_open`, `wrev_02_everything_is_revoked_though_another_program_has_the_files_open` (`climon2-e2e/tests/web_windows_notifications.rs`) |
| WREV-02 (supplement, #1357): the files go and nothing beside them, with no web monitor, twice, and in a home with no folder; the web monitor is asked once the files are gone; a reread that finds nobody paired cancels the pairing under way; the subscriptions and the key a web monitor held are held no more after a reread; each removal stands for itself; a lock that a hung web monitor or anybody else holds keeps no file, and one never let go is a failure after 5 seconds | `wrev_02_with_no_web_monitor_the_files_go_and_nothing_else`, `wrev_02_a_web_monitor_that_confirms_is_asked_once_the_files_are_gone`, `what_cannot_be_removed_is_a_failure_and_the_rest_goes`, `wrev_02_the_files_go_while_a_web_monitor_that_hangs_holds_their_locks`, `a_lock_that_is_never_let_go_fails_the_command_and_keeps_no_file`, `wrev_02_with_nobody_paired_the_pairing_under_way_is_cancelled`, `wrev_02_what_a_command_removed_is_held_no_more`, `wrev_02_after_a_reread_the_key_that_was_held_is_used_no_more`, `wrev_02_the_subscriptions_and_the_key_are_removed`, `revoke_all_removes_the_files_with_no_web_monitor` |
| WCMD-05 Web, without the ordinary session, which ends with a web monitor that controlled it: the web monitor controls no session yet. A web monitor kept from answering has its files removed first, is not stopped at 4,999 ms on the test's clock and is killed at 5,000 ms; the command names the process and says that a session may have ended; the web view's connection ends; the kept session runs on and a terminal attaches to it; a new web monitor starts and refuses the browser. Revoking one browser kills nothing, exits 125 and names `--all` | `wcmd_05_a_web_monitor_that_does_not_confirm_is_killed_at_5_seconds` (`climon2-e2e/tests/web_revoke_all.rs`), `revoking_one_browser_stops_no_web_monitor_that_does_not_answer` (`climon2-e2e/tests/web_revoke.rs`) |
| WCMD-05 Web, after an upgrade restart (#1438): the process that serves is named and killed at 5,000 ms, on Windows every process that waited for it ends with it, the web view's connection ends, and a new web monitor starts and refuses the browser | `wcmd_05_a_web_monitor_that_restarted_is_killed_as_any_other` (`climon2-e2e/tests/web_revoke_all.rs`) |
| WCMD-05 (supplement, #1357): the process stopped is the one the lock's note names and the system finds at the command socket, by its process ID and start time, or, where the system names nobody there as on Windows, the one the state file names by both; one that is not known for certain is not stopped and the command fails; the 5 seconds are counted once; what a web monitor wrote meanwhile goes and it is asked again; one that ended by itself was not killed; the executable's own run beside a web monitor its test started | `wcmd_05_a_web_monitor_that_does_not_confirm_is_stopped_at_5_seconds`, `wcmd_05_the_5_seconds_are_counted_once`, `wcmd_05_a_process_that_is_not_known_for_certain_is_not_stopped`, `thr_14_what_a_web_monitor_wrote_meanwhile_goes_and_it_is_asked_again`, `a_web_monitor_that_ended_by_itself_was_not_killed`, `wcmd_05_a_process_is_known_when_the_note_and_the_system_name_it`, `wcmd_05_a_process_the_system_does_not_name_is_known_by_its_id_and_start`, `wcmd_05_a_process_that_cannot_be_reached_is_not_known`, `wcmd_05_a_stop_returns_once_the_process_is_gone`, `revoke_all_kills_a_web_monitor_that_does_not_confirm_at_5_seconds_and_not_before` |
| WCMD-06 Web: from a `c2` that states another build, revoking one browser and revoking everything both work, the web views close and the web monitor is not killed; `list` and `pair` are refused, naming the version that runs | `wcmd_06_a_c2_of_another_version_revokes_and_stops_nothing` (`climon2-e2e/tests/web_revoke_all.rs`) |
| WCMD-06 (supplement, #1357): the bytes of the opening, of `reread` and of their answers, held on the command's side and on the web monitor's; a command of another build that asks at once is still told the version | `wcmd_06_the_bytes_of_the_opening_and_of_reread_never_change`, `wcmd_06_a_command_of_another_build_that_asks_at_once_is_told_the_version`, `revoke_all_from_another_build_is_confirmed_and_stops_nothing` |
| WREV-05 Web: a web view and `c2 web list` give the same list, each browser with its name, browser ID, pairing date, last use, address, and how many web views it has and since when, with the passkeys beside them; the list in a web view follows a browser that connects, leaves, renames itself and shares a name | `wrev_05_a_web_view_and_the_command_list_the_same_browsers_live` (`climon2-e2e/tests/web_list.rs`) |
| WREV-05 (supplement, #1356): the rows and nothing else in them; a full home's list is one message; the list is made while there is somebody to tell; the message is told whenever it is another; a rename from a web view at every address, and each refusal; the names the web views take when the file is read again | `wrev_05_a_row_holds_what_the_list_shows_and_nothing_else`, `the_list_of_a_full_home_is_one_message`, `a_web_monitor_makes_the_list_while_there_is_somebody_to_tell`, `a_pairing_that_ended_is_not_listed_unless_it_may_be_connected` (`src/listing.rs`), `a_pairing_that_ended_is_not_listed` (`src/list.rs`), `wrev_05_a_pairing_that_ends_is_out_of_the_list_in_that_turn` (`src/serve.rs`), `wrev_05_the_list_of_browsers_is_told_whenever_it_is_another` (`src/telling.rs`), `wrev_05_a_web_view_renames_a_browser_wherever_it_was_paired`, `wrev_05_a_rename_that_cannot_be_done_renames_nobody` (`src/views/browsers.rs`), `wrev_05_the_list_is_what_the_files_hold_and_who_is_connected` (`src/serve.rs`) |
| WREV-06 Web: a second paired browser that connects while a web view is open changes the list, prints one line on the terminal and leaves a record; the web view is told by the list alone and gets no toast; a message that would disconnect a browser or ask for a history is no request and closes the socket. Its Page layer comes with the Settings panel (#1360) | `wrev_06_a_browser_that_connects_is_a_line_a_record_and_no_toast` (`climon2-e2e/tests/web_list.rs`) |
| WREV-06 (supplement, #1356): the record and the line, a browser's first web view alone, with a name cleaned and in quotes | `a_web_view_that_connects_is_a_record_and_a_browsers_first_is_a_line` (`src/records.rs`), `a_web_view_that_signs_in_is_recorded_and_printed` (`src/serve.rs`), `a_web_view_counts_for_its_pairing_since_it_signed_in` (`src/views/browsers.rs`) |
| WCMD-03 Web, the parts at `localhost`: the code in two groups, the address to open and no QR code; with no web monitor, and with no terminal, it exits 125 with its reason and starts nothing | `wcmd_03_pair_needs_a_running_web_monitor_and_a_terminal` (`climon2-e2e/tests/web_pairing.rs`) |
| WLIM-03 Web, the passkey half: a paired browser adds 32 passkeys in a web view, each made by the stand-in's device for the challenge it was given; a 33rd `passkey_begin` is refused with `full` and no reason, a passkey without a challenge is refused, and the file holds the same 32 afterwards | `wlim_03_a_33rd_passkey_is_refused_when_it_is_begun` (`climon2-e2e/tests/web_passkeys.rs`) |
| WLIM-03 (supplement, #1361): the limit in the store and in the requests, where a passkey that was begun before the 32nd was added is refused with `full` when it is added | `wlim_03_a_33rd_passkey_is_refused_and_nothing_is_removed`, `wlim_03_a_33rd_passkey_is_refused_with_full_and_the_32_are_kept` |
| WLIM-03 Web, the browser half (#1362): 32 browsers are paired, by a code and by a passkey; with one place left a pairing by code waits for its approval while a passkey takes the place, and its approval then pairs nobody and says that 32 are paired; a 33rd `c2 web pair` shows no code and says to revoke one first, a web view's `pairing_start` is refused with `full`, a passkey that checked is answered `full` and one that did not is refused as ever; the file holds the same 32 throughout, and a pairing starts again once one is revoked | `wlim_03_a_33rd_browser_is_refused_when_its_pairing_is_started` (`climon2-e2e/tests/web_passkey_pairing.rs`) |
| WLIM-03 (supplement, #1362): the limit of browsers in the file, where a pairing that ended by expiry does not count and a browser that is paired already keeps its place; judged when a pairing is started and again when a browser is saved, from the command, a web view and a passkey | `wlim_03_a_33rd_browser_is_not_paired_and_nothing_is_removed` (`src/browsers.rs`), `wlim_03_a_33rd_pairing_is_refused_when_it_is_started`, `wlim_03_a_browser_approved_when_32_are_paired_is_not_paired` (`src/site/limit.rs`), `wlim_03_an_approval_with_32_paired_ends_the_pairing_as_full` (`src/pairing.rs`), `wlim_03_a_33rd_pairing_is_ended_as_full_when_a_command_starts_it` (`src/control.rs`), `wlim_03_a_33rd_pairing_is_refused_with_full_when_a_web_view_starts_it`, `wlim_03_an_approval_is_refused_with_full_when_32_were_paired_meanwhile` (`src/views/pairing.rs`), `wlim_03_a_33rd_browser_is_refused_as_full_only_when_its_passkey_checked` (`src/site/passkey.rs`) |
| WSIGN-11 Web (#1362), the packaged program and browser stand-ins: a browser with a new key asks for a challenge, for which the home's files stay as they were; a device that did not verify its user pairs nobody; the listed passkey pairs it with no code and no approval, as a new paired browser beside the first, in the file with its last use, in one record and one terminal line that name the passkey, and it signs in; sent again, nothing changes | `wsign_11_a_listed_passkey_pairs_a_new_browser_with_no_code` (`climon2-e2e/tests/web_passkey_pairing.rs`) |
| WSIGN-11 Web, the two minutes, on the moved clock: a challenge that returns at 120,000 ms pairs its browser, and one that returns at 120,001 ms is refused as anything else is | `wsign_11_a_challenge_is_good_for_two_minutes_and_not_a_millisecond_more` (`climon2-e2e/tests/web_passkey_pairing.rs`) |
| WSIGN-11 Web, the other bounds: a challenge returned for another browser's key, at another listed address, with a passkey of another address, without user verification, with a passkey that was never listed or was removed while it was out, or after a restart pairs nobody, and every refusal is the same answer in every byte | `wsign_11_every_refusal_is_the_same_answer_and_pairs_nobody` (`climon2-e2e/tests/web_passkey_pairing.rs`) |
| WSIGN-11 (supplement, #1362), in the crate: the challenge's bytes against a known answer, each of its four bounds, and each check of what a browser returns for a passkey that was used; every refusal as one answer over all its reasons; the passkey removed while a challenge is out; the challenge returned twice | `wsign_11_a_challenge_is_good_for_2_minutes_to_the_millisecond`, `wsign_11_a_challenge_is_for_the_key_that_asked_at_the_address_asked`, `wsign_11_a_challenge_is_recognised_by_the_run_that_gave_it_alone` (`src/passkeys/challenge.rs`), `wsign_11_a_passkey_counts_only_when_its_device_verified_the_user` (`src/passkeys/asserted.rs`), `wsign_11_a_listed_passkey_pairs_the_browser_that_asked`, `wsign_11_a_challenge_pairs_at_2_minutes_and_not_a_millisecond_later`, `wsign_11_a_challenge_admits_only_the_key_that_asked`, `wsign_11_a_challenge_is_good_at_the_address_it_was_asked_at`, `wsign_11_a_challenge_is_good_until_a_restart`, `wsign_11_every_refusal_is_the_same_answer`, `wsign_11_a_passkey_removed_while_a_challenge_is_out_pairs_nothing`, `wsign_11_a_challenge_returned_twice_changes_nothing` (`src/site/passkey.rs`) |
| WSIGN-09 Web, on the test's clock: with two web views watching and the toast queue full, a browser is paired; each web view is told the pairing's announcement ahead of the queue, with the browser's name and browser ID, the address and the method; a web view that dismisses it takes it from no other, which is shown it when it is seen again, however long it was hidden, and then for three seconds to the millisecond; the interrupted toast is back for all of its own; one terminal line and one record say the same; a web view that connects later is shown nothing of it | `wsign_09_a_pairing_is_announced_in_every_web_view_ahead_of_a_full_queue` (`climon2-e2e/tests/web_announced.rs`) |
| WSIGN-09 (supplement, #1400), a pairing started in a web view: the web view that approved it is told its announcement | `wsign_04_a_paired_web_view_pairs_another_browser` (`climon2-e2e/tests/web_pair_from_view.rs`) |
| WSIGN-09 (supplement, #1400), in the crate: the words of a pairing, with a code and with a passkey; a name stays inside its quotes; an announcement is for every web view that there is and is kept for none | `wsign_09_a_pairing_names_the_browser_the_address_and_the_method`, `wsign_09_a_name_cannot_pass_for_the_words_around_it` (`src/access.rs`), `wsign_09_an_announcement_is_for_every_web_view_there_is_and_is_not_kept` (`src/library/toasts.rs`) |
| WSIGN-10 (supplement, #1361), the packaged program and browser stand-ins: a web view is given a challenge; the passkey of a device that did not verify its user is refused and nothing is kept; the passkey of a device that did is added, and the home holds its public part alone in an owner-only file; a challenge adds one passkey and no second; every browser that begins one afterwards is told its credential ID; a passkey made at another address is refused; a connection that did not sign in begins nothing and a request that names a browser closes its socket; one record names the passkey and who added it, and the web view is told its announcement | `wsign_10_a_web_view_adds_a_passkey_only_when_its_device_verified_the_user` (`climon2-e2e/tests/web_passkeys.rs`) |
| WSIGN-10 (supplement, #1361), in the crate: each check of what a browser returns, and each refusal: the flags, the challenge, the address and the relying party, the client data, the attestation object, the credential ID and its sizes, the ES256 key and every other key; the challenge of a connection, its 2 minutes to the millisecond and its one use; the file; the record | `wsign_10_a_passkey_whose_device_verified_its_user_is_kept`, `wsign_10_a_passkey_whose_device_did_not_verify_its_user_is_refused`, `the_key_is_an_es256_key_and_no_other`, `the_attestation_object_attests_nothing_and_has_nothing_after_it`, `wsign_10_a_passkey_whose_device_verified_its_user_is_added`, `wsign_10_a_passkey_whose_device_did_not_verify_its_user_is_not_added`, `a_challenge_is_good_for_2_minutes`, `a_challenge_is_good_for_one_passkey_add`, `the_file_holds_the_public_part_of_each_passkey`, `wsign_10_an_added_passkey_is_one_change_and_no_record_holds_anything_of_it` |
| WCMD-03 Web, with one public address: the command uses it and asks nothing; it draws a QR code of 37 columns and 19 rows for a link of 38 bytes, black on white, with its three finder patterns, and the typed code beside its middle row; in a terminal a row too short it shows the typed code alone and says what the QR code needs; Ctrl+C, with the code out and with a browser waiting, exits 130 with the terminal as it was, the pairing cancelled and the code refused; `c2 web` itself draws no QR code and no record holds the code | `wcmd_03_pair_draws_a_qr_code_for_the_one_public_address` (`climon2-e2e/tests/web_pair_address.rs`) |
| WCMD-03 Web, with several public addresses: the command lists them and asks for a number; a line typed before the question and an answer that is no number of the list choose nothing; the number of an address starts the pairing for it; in a terminal too small for the dialog no key approves, and enlarged it shows the dialog; Ctrl+C at the question exits 130 and input that ends there 125, and neither starts a pairing | `wcmd_03_pair_asks_which_of_several_public_addresses` (`climon2-e2e/tests/web_pair_address.rs`) |
| WCMD-03 Web, `--address`: by its long or its short form it names the address and nothing is asked; an address the web monitor does not serve exits 125 with the addresses it does serve, and one that is no public address is a usage error; neither starts a pairing | `wcmd_03_address_skips_the_question` (`climon2-e2e/tests/web_pair_address.rs`) |
| WCMD-03 Web, the end by expiry: at two minutes on the test's clock the command says that the code expired and exits 125 | `wsign_06_a_code_dies_at_two_minutes_and_not_a_millisecond_before` (`climon2-e2e/tests/web_pairing_code.rs`) |
| WCMD-03 Web on Windows, Ctrl+Break (#1435): it ends `c2 web pair` with 130 as Ctrl+C does, while it waits for a browser and at its dialog; the code is refused afterwards and nobody is paired | `ctrl_break_ends_c2_web_pair_with_130_and_its_code_with_it` (`climon2-e2e/tests/web_windows.rs`) |
| WCMD-03 (supplement, #1354): which address is chosen, and each refusal; the question and what answers it; the QR code of a known link, row for row, which a reader that is no part of climon2 read back; the sizes at which it is drawn and is not; the text of the QR code in the `code` message; the addresses in the state file; and the same in a real terminal at the executable | the tests of `src/pair/choice.rs` and `src/pair/invitation.rs`, `a_pairing_for_a_public_address_is_told_the_text_of_its_qr_code` (`src/control.rs`), `the_state_file_is_owner_only_and_goes_with_the_web_monitor` (`src/state.rs`), `tests/pair_address.rs` |
| WLIM-07 Web: a web view stops acknowledging while its session writes 4 MiB twice: 512 KiB at most, and more than a message less than that, is unacknowledged; it is told its session's new title meanwhile, and stays while it answers pings for 20 seconds of the test's clock; another web view types into another session and sees what that shows; at the next acknowledgement one `show` comes, of the session as it is then, with a restoration larger than the window; keys typed while behind, on the picture before and on the new one before it is drawn, reach the session in order and once, and those for the picture before reach none once the new one is drawn (WTERM-04 for falling behind). The bell of a toast that it is shown while it is behind is dropped, and not made up | `wlim_07_a_web_view_that_stops_acknowledging_loses_frames_and_nothing_else` (`climon2-e2e/tests/web_slow.rs`) |
| WLIM-07 (supplement, #1382): the arithmetic of the window and of the queue at each limit and a byte past it; a violation; what an older `show` still counts; one new `show` for one falling behind, none meanwhile, and at once when nothing is unacknowledged; no wait that returns at once while a web view waits for an `ack`; only the newest state for a connection that takes nothing | `wlim_07_the_window_has_room_for_512_kib_that_are_not_acknowledged`, `wlim_07_what_an_older_show_was_sent_counts_until_the_new_one_is_acknowledged`, `wlim_07_a_restoration_is_whole_at_its_last_byte_and_once`, `wlim_07_an_ack_of_what_was_not_sent_or_that_falls_is_refused` (`src/views/window.rs`), `wlim_07_bytes_that_wait_are_held_in_whole_messages`, `wlim_07_a_message_is_said_when_the_window_has_room_for_all_of_it`, `wlim_07_over_1_mib_everything_that_waits_is_dropped_until_one_new_show` (`src/showing.rs`), `wlim_07_a_restoration_larger_than_the_window_is_sent_as_it_is_acknowledged`, `wlim_07_one_new_show_is_asked_for_when_acknowledgements_resume`, `wlim_07_a_new_show_waits_for_no_ack_and_its_bytes_do` (`src/views/showing.rs`), `wlim_07_a_web_view_that_is_behind_still_takes_keys_and_has_one_new_show`, `wlim_07_keys_while_behind_are_for_the_session_that_was_seen` (`src/library/viewers.rs`), `a_browser_that_takes_nothing_holds_one_message_and_slows_no_other` (`src/views.rs`) |
| WLIM-06 Web: at the setting's smallest and largest value, a session whose restoration is exactly the limit is sent whole; a byte over it loses its oldest row of history, whole, and the web view is told that older history is not shown; a screen that alone is exactly the limit is sent with none of its history; a byte over it nothing is sent, the web view is told the words, and what is typed and pasted there reaches no session; a byte less again it is shown with nothing asked for. At the smallest value a monitor in a terminal shows it meanwhile. No text of the session is in the log | `wlim_06_a_session_over_the_smallest_limit_is_cut_or_said_to_be_too_large`, `wlim_06_a_session_over_the_largest_limit_is_cut_or_said_to_be_too_large` (`climon2-e2e/tests/web_large.rs`) |
| WLIM-06 (supplement, #1381): what the `selection` says of a session that is too large; when it is asked for again: at once for a new size or a replaced screen, after 64 turns when it wrote something, never when it wrote nothing, and at once in a new control period | `wlim_06_a_session_that_was_too_large_is_shown_when_it_fits_again`, `wlim_06_a_session_that_was_too_large_is_asked_for_in_a_new_control_period`, `wterm_04_a_session_too_large_for_a_show_is_said_to_be` (`src/library/viewers.rs`) |
| WLIM-01 Web, on the test's clock, beside a real session: with 16 web views of two paired browsers open, each one more that the user opens displaces one, those that are not visible first and of either kind the one used longest ago, where one that was only scrolled (`acted`) counts as used then; it is closed with 4005 and the others are still answered; the session of one that held it is at once at the web view that held it before, or given up; a page that connects by itself is closed with 4005 and displaces nobody, and one whose own connection still stands is let in; the terminal has one line for each displaced web view and none for the refused one | `wlim_01_a_17th_web_view_displaces_the_one_used_longest_ago` (`climon2-e2e/tests/web_sixteen.rs`) |
| WLIM-01 (supplement, #1383), in the crate: the order, also for a tapped notification; that a displaced web view has no grace; that a refused one asks nothing; which connections count; the place of a page that is back; what is a use; how many pages are remembered; the record and the line | `wlim_01_one_opened_by_hand_displaces_the_hidden_first_then_the_longest_unused`, `wlim_01_one_that_connects_by_itself_displaces_nobody_and_is_refused`, `wlim_01_only_a_connected_web_view_counts`, `wlim_01_a_page_that_is_back_takes_its_own_place`, `wlim_01_coming_back_by_itself_is_no_use`, `wlim_01_what_a_user_does_is_a_use_and_what_a_page_reports_is_none`, `when_the_latest_64_pages_were_used_is_remembered` (`src/views/seats.rs`), `wlim_01_a_displaced_web_view_is_one_record_and_one_line` (`src/records.rs`) |
| WLIM-02 Web, beside real sessions: a second web view has the history of a session that ended shortened from its oldest rows, and nobody gives way; the third, which the user opened, has the web view that is not seen closed with 4005; one that connects by itself is closed with 4006 and told nothing, and nobody gives way; what a web view held is free once it is gone; where sessions leave too little and no web view is there, one that the user opened is closed with 4006 and is let in once they ended; the terminal names the setting to raise in each case; a total one byte short of one session and one web view, at the default and the largest `web.limits.show_bytes`, stops `c2 web` with 125 and names the total, and the exact total starts it and shows a session | `wlim_02_history_yields_first_then_a_web_view_then_the_new_one_is_refused`, `wlim_02_with_nobody_to_give_way_one_opened_by_hand_is_refused`, `wlim_02_limits_that_cannot_hold_a_session_and_a_web_view_stop_the_start` (`climon2-e2e/tests/web_memory.rs`) |
| WLIM-02 Contract: what each connected web view reserves, byte for byte; that one without room asks nothing, is told nothing and is read no further; who gives way, that one does at most and never one without room; the room of a page that is back; that history yields as much as is needed, and that what is refused changes nothing; that a session's client cannot have what is reserved; the least total | `wlim_02_each_connected_web_view_reserves_all_it_may_hold`, `wlim_02_one_with_no_room_is_told_what_it_lacks` (`src/library/reserving.rs`), `wlim_02_a_web_view_without_room_asks_nothing`, `wlim_02_room_is_held_while_the_connection_lasts` (`src/showing/room.rs`), `wlim_02_one_opened_by_hand_displaces_in_the_order_of_the_seats`, `wlim_02_one_web_view_gives_way_for_another_and_no_more`, `wlim_02_one_with_no_room_is_closed_with_4006_and_nobody_gives_way`, `wlim_02_one_that_waits_for_room_does_not_give_way`, `wlim_02_a_web_view_is_served_once_it_has_room`, `wlim_02_a_page_that_is_back_takes_its_own_room` (`src/views/memory.rs`), `wlim_02_what_is_free_is_reserved_to_the_byte`, `wlim_02_history_yields_what_is_needed_and_no_more`, `wlim_02_past_what_history_gives_a_reservation_is_refused` (`climon2-monitor/src/monitor/reserving.rs`), `what_the_consumer_reserved_is_taken_from_admission` (`climon2-monitor/src/supervisor.rs`), `wlim_02_a_web_monitors_total_holds_one_session_and_one_web_view` (`climon2-config/src/lib.rs`) |
| WLIM-02 (supplement, #1384): that the monitor library refuses to the byte; the record and the line; that a web view lost before it had room is not kept; that a total the file leaves out rises | `wlim_02_the_monitors_memory_is_what_web_views_reserve` (`src/library/stepped.rs`), `wlim_02_what_memory_turned_away_is_one_record_and_one_line_each` (`src/records.rs`), `one_lost_before_it_had_room_is_not_kept` (`src/views/memory.rs`), `an_unset_total_rises_to_hold_a_web_view` (`climon2-config/src/lib.rs`) |
| WLIM-04 Web, on the test's clock: with all 64 connections that have not signed in held by visitors that never finish, the page loads and the oldest connection, and no other, is ended for it; each unfinished connection is still held 9,999 ms after it was accepted and ended at 10,000 ms; with every place taken again a new browser is paired, both paired browsers connect, and the web view connected before is answered throughout | `wlim_04_visitors_that_never_finish_refuse_no_paired_browser` (`climon2-e2e/tests/web_visitors.rs`) |
| WLIM-04 (supplement, #1364): every stage of a visitor ends at 10 seconds and not a millisecond before; the 65th displaces the oldest alone; a turn counts the displaced and those that reached their time | `every_visitor_has_10_seconds_whatever_it_has_done` (`src/visitors/signing.rs`), `at_most_64_visitors_are_held_and_the_newest_displaces_the_oldest` (`src/visitors.rs`), `a_turn_counts_its_visitors_and_the_minute_tells_them_once` (`src/serve.rs`) |
| WLIM-04 and WLOG-03 (supplement, #1351), on the test's clock, through a transport stand-in that connects to the web monitor before anything has come over TLS: a visitor that never begins TLS, one that stops within its handshake, its headers or its body, and one that opened the socket and does not sign in each hold one of the 64 places for 10 seconds at most and not a millisecond less, while a web view at the public address stays; each refusal at the public address is counted once, by its reason; no record names what a visitor sent, and every address in a record is one the web monitor is served at | `visitors_through_a_transport_are_bound_and_counted_as_at_localhost` (`climon2-e2e/tests/web_visitors.rs`) |
| WLIM-08 Web: the start record holds every effective setting and every limit the release fixes; `c2 web status` counts web views and paired browsers against theirs; each cap that a visitor can reach is counted in the minute's summary by its reason | `wlim_08_the_limits_are_recorded_shown_and_counted_when_reached` (`climon2-e2e/tests/web_visitors.rs`) |
| WLIM-08 (supplement, #1413): the limits that are recorded together, each with its value | `wlim_08_the_limits_the_release_fixes_are_named_with_their_values` (`src/limits.rs`) |
| WLOG-03 Web, on the test's clock: 284 refusals of twelve kinds in one minute leave no record before the minute is over and then one summary record and one terminal line, by reason; a refusal in the next minute is told at its end, and a minute with none is not told; at the normal level no single refusal is recorded; at the most detailed level each has one record with its reason alone, and a failed credential check has none; no record and no line holds the address or the description that the visitors sent, or a visitor's own port | `wlog_03_visitors_are_counted_in_one_summary_a_minute` (`climon2-e2e/tests/web_visitors.rs`) |
| WLOG-03 (supplement, #1364): the summary's record and line and their minute; the single record and its level; what a request, a socket and a pairing request are counted as | `wlog_03_the_visitors_are_one_record_and_one_line_a_minute_by_reason`, `wlog_03_a_single_refusal_is_recorded_only_at_the_most_detailed_level` (`src/records.rs`), `a_summary_is_due_every_minute_and_not_before`, `a_leap_past_several_minutes_is_due_once` (`src/refused.rs`), `each_refusal_is_counted_as_the_check_that_failed` (`src/request.rs`), `a_refused_request_is_counted_by_its_reason` (`src/visitors.rs`), `every_other_answer_closes_the_socket_with_not_paired` (`src/visitors/signing.rs`), `a_code_with_none_outstanding_and_a_wrong_body_are_counted` (`src/site.rs`) |
| WCON-02 Web, on the test's clock: `c2 web revoke` revokes a browser and removes a passkey, a web view does the same and a browser revokes itself in its own, an unused pairing expires, and `c2 web revoke --all` removes the last two; the terminal has exactly one line for each, in that order, with the browser or passkey and the place | `wcon_02_each_revocation_and_expiry_is_one_line_that_names_who_and_where` (`climon2-e2e/tests/web_announced.rs`) |
| WCON-02 (supplement, #2336), in the crate: the words of each line, a name that tries to end its quotes, and a browser paired at two addresses that goes alone, which is named at each and is not everybody | `wtoast_03_each_change_a_web_monitor_makes_is_said_with_who_made_it`, `wsign_09_a_name_cannot_pass_for_the_words_around_it`, `wtoast_03_everybody_revoked_at_once_is_one_change` (`src/access.rs`) |
| WCON-03 Web: the last line names the run's own log file after Ctrl+C, a termination signal and a hang-up, after Ctrl+C and Ctrl+Break in a Windows console, after an upgrade restart, and with a log that is full and taken away or that the operating system refuses to write; with no log it says so | `it_serves_on_loopback_until_a_signal_stops_it`, `a_log_that_cannot_be_opened_leaves_it_serving` (`climon2-web/tests/web.rs`), `wlog_06_a_full_log_is_told_once_and_c2_web_keeps_serving`, `wlog_06_an_unwritable_log_is_told_once_and_c2_web_keeps_serving` (`climon2-e2e/tests/web.rs`), `wlife_02_w_ctrl_c_and_ctrl_break_stop_c2_web_with_130` (`climon2-e2e/tests/web_windows.rs`), `wlife_03_a_new_version_restarts_the_web_monitor_in_place_with_nobody_connected` (`climon2-e2e/tests/web_restart.rs`) |
| WCON-03 (supplement, #2336), in the crate: the line and the record for each signal; what is said of a log that was opened and of one that was not | `wcon_03_a_stop_is_one_record_that_says_why_and_one_line_that_names_the_log` (`src/records.rs`), `a_run_logs_to_one_file_under_the_web_role`, `a_log_that_was_not_opened_is_told_of_once` (`src/log.rs`) |
| WLOG-07 Web, for what is sent so far: two browsers turn notifications on, a session needs attention and ends, the push service refuses and then cannot be reached; each send is one record with the browser ID, the push host, the kind, the session reference and the result, and no record holds the rest of a subscription's address or its keys; a notification withheld because its browser is no longer paired is recorded at the most detailed level alone. The pairing kind comes with its ticket. On a test build alone | `wlog_07_each_send_is_one_record_and_a_withheld_one_only_at_the_most_detailed_level` (`climon2-e2e/tests/web_notifications.rs`) |
| WLOG-07 (supplement, #1419): each result and each kind in its record, and the level of a withheld one | `wlog_07_each_send_is_one_record_with_browser_host_kind_session_and_result`, `wlog_07_a_withheld_notification_is_recorded_only_at_the_most_detailed_level` (`src/push/outbox.rs`), `wlog_07_each_kind_has_its_word_in_a_record` (`src/push/text.rs`) |
| WLINK-01, WLINK-02 (supplement, #1408), with the packaged programs: beside a packaged relay with a real session, two web views are told the relay by its key and the name the hub remembers; the relay is killed, and each is told that its link is down, lists its session as `Link lost` and is shown one `link` toast that names the relay apart from its text; the one that showed the session shows its history, read-only, under the banner of a lost link; the relay is back, the link is up, and no second toast is raised. What a page draws of it is the page's (`browser/tests/links.spec.ts`, above) | `wlink_02_a_link_that_goes_down_is_told_to_every_web_view_with_one_toast` (`climon2-e2e/tests/web_links.rs`) |
| WLINK-01, WLINK-02 (supplement, #1408), in the crate: the `relays` message, which always fits a message, and that it is told when it is another; which links are down; the toast of a link that goes down and of a relay that forgot this home, once for all web views and none with no web view; the `toast` message of a link; a damaged pairing store | `wlink_02_web_views_are_told_each_relay_and_whether_its_link_is_down`, `the_relays_always_fit_a_message`, `lnk_08_a_link_going_down_raises_a_toast`, `wlink_02_a_relay_that_forgot_this_home_is_one_toast_in_every_web_view`, `a_link_toast_names_its_relay_within_the_limit_and_needs_a_web_view`, `a_damaged_pairing_store_is_told_as_changes_not_followed` (`src/library/links.rs`), `wlink_01_the_relays_are_told_whenever_they_are_others` (`src/telling.rs`), `wlink_02_a_link_toast_says_its_relay_and_the_state_of_its_link` (`src/library/toasts.rs`) |
| WLINK-03 Web: with a packaged relay, a web view asks for a pairing that cannot be one and is refused before anything is begun; a wrong PIN pairs with nothing; the right one, typed with a hyphen and a space, answers with the relay, its suggested name and its fingerprint, and both web views are told the relay and its session with no toast; the pairing is one record with the browser ID and one line on the terminal, and no PIN that was typed is in a record or on the terminal. With an address that takes the dial and answers nothing, a second pairing is refused at once from both web views while other requests are answered; the web view that submitted goes, and the pairing ends and is recorded all the same; then another is begun | `wlink_03_a_web_view_pairs_with_a_relay_and_no_record_holds_the_pin`, `wlink_03_a_pairing_ends_without_its_web_view_and_a_second_is_refused_meanwhile` (`climon2-e2e/tests/web_links_dialog.rs`) |
| WLINK-04 Web: beside a packaged relay with a real session, a web view renames the relay, gives it another address, and another disconnects and reconnects it; each change is told to both in the relay's row, with the commands that apply then; a name that the library refuses changes nothing; one forgets the relay, and the other's edit, disconnect, reconnect and forget of it are refused as gone with `this relay is no longer remembered`; each request is one record with the browser ID, and the forgetting one line on the terminal | `wlink_04_a_web_view_edits_disconnects_reconnects_and_forgets_a_relay` (`climon2-e2e/tests/web_links_dialog.rs`) |
| WLINK-03, WLINK-04 (supplement, #1409), in the crate: how each of the five requests is read, with a PIN that is read once and never shown; that a change is asked once with its browser and answered once, and a pairing runs while other requests are answered; against a real monitor library, each change, a relay forgotten meanwhile, one pairing at a time that ends by itself, and what a pairing tells; that a web view that is lost is told of no pairing; what a row of relays holds for the dialog and the commands that apply; and what is recorded and printed, once, in the turn that follows | `a_relay_is_named_by_its_key_as_relays_writes_it`, `a_pin_is_read_once_and_never_shown`, `a_pairing_is_with_an_address_or_a_remembered_relay` (`src/linking.rs`), `wlink_04_a_change_is_asked_once_with_its_browser_and_answered_once`, `wlink_03_a_pairing_runs_while_other_requests_are_answered`, `wlink_03_a_pairing_names_an_address_or_a_relay_and_never_both` (`src/views/linking.rs`), `wlink_04_each_change_is_made_answered_and_recorded`, `wlink_04_a_relay_forgotten_meanwhile_is_gone`, `wlink_04_a_relay_that_forgot_this_home_is_not_reconnected`, `wlink_03_a_pairing_without_an_address_or_a_pin_dials_nothing`, `wlink_03_one_pairing_runs_at_a_time_and_ends_by_itself`, `wlink_03_a_pairing_that_paired_tells_its_relay` (`src/library/linking.rs`), `wlink_03_a_pairing_is_answered_to_its_web_view_once`, `wlink_03_a_web_view_that_is_lost_is_told_of_no_pairing`, `what_was_done_to_a_relay_waits_for_the_loop_once` (`src/showing/linked.rs`), `wlink_04_a_row_holds_what_the_links_dialog_shows`, `wlink_04_the_commands_that_apply_are_told_in_the_dialogs_order` (`src/library/links.rs`), `wlink_04_each_change_is_one_record_and_a_pairing_and_a_forgetting_one_line`, `wlink_03_what_was_not_done_is_a_record_with_its_reason_and_no_line` (`src/records/linked.rs`), `wlink_04_a_turn_records_what_a_web_view_did_to_a_relay_once` (`src/serve.rs`) |
| WLINK-05 Web: 16 web views of a web monitor that is linked to one packaged relay each list the relay's session as connected and select it; the relay has logged one link | `wlink_05_a_web_monitor_takes_one_of_a_relays_places_however_many_web_views_it_has` (`climon2-e2e/tests/web_links.rs`) |
| WTOAST-01 Web: three sessions need attention and two more after them, with two web views open; both are shown one toast at a time from one queue of three, and then one `More events occurred. Check sessions list`; a dismissal in one is one in both and acknowledges nothing; a session that is gone to or viewed has its toast cleared. The tap itself is the page's (`browser/tests/toasts.spec.ts`, above); a link toast is WLINK-02's, below, and a tap on one opens the links dialog (`browser/tests/links-dialog.spec.ts`) | `wtoast_01_two_web_views_are_shown_one_queue_and_a_dismissal_in_one_is_one_in_both` (`climon2-e2e/tests/web_toasts.rs`) |
| WTOAST-01 (supplement, #1399): the `toast` message of each kind; a web view has its newest alone and is told it once, and its end once; what a web view did with a toast reaches the library | `wtoast_01_news_names_its_session_and_the_machine_that_is_remembered` (`src/library/toasts.rs`), `wtoast_01_a_web_view_has_its_newest_toast_alone` (`src/showing/toasts.rs`), `wtoast_01_a_toast_is_told_once_and_so_is_its_end` (`src/telling.rs`), `wtoast_01_what_a_web_view_did_with_a_toast_reaches_the_library` (`src/views/toasts.rs`) |
| WTOAST-02 Web, on the test's clock: a toast is there until three seconds after a web view first shows it in full, and not a millisecond longer; a web view with no room delays nobody; a hidden one is told of none, and once it is seen again of the one that still shows, with the time that has left; one that connects while a toast shows is told of none | `wtoast_02_a_toast_shows_for_three_seconds_and_one_web_view_without_room_delays_nobody` (`climon2-e2e/tests/web_toasts.rs`) |
| WTOAST-02 (supplement, #1399): the three seconds on the web monitor's clock; a toast that waits for a web view with room; only the toast that shows is heard of; a hidden web view, and one that is back | `wtoast_02_a_web_view_is_told_the_toast_it_is_to_show_while_it_is_seen`, `wtoast_02_the_library_hears_only_of_the_toast_that_shows`, `wtoast_02_a_page_that_is_back_is_there_again_for_toasts`, `wtoast_02_a_toast_has_three_seconds_from_its_first_full_display`, `wtoast_02_a_toast_waits_for_a_web_view_that_has_room`, `wtoast_02_a_web_view_has_room_once_it_says_that_it_is_seen` (`src/library/toasts.rs`), `wtoast_02_the_librarys_thread_has_the_web_monitors_time` (`src/showing/toasts.rs`) |
| WTOAST-03 Web, on the test's clock: with the queue full, a revocation from a web view, an added passkey, a removed one and the expiry of an unused pairing each interrupt the toast that shows, in every web view that stays; each names what changed and the paired browser that did it; a second announcement waits behind the first; the revoked browser is closed and told nothing of it; each time the interrupted toast is back for its full three seconds and keeps its turn; each is one record and one line; and its bell rings no second time | `wtoast_03_a_revocation_a_passkey_and_an_expiry_interrupt_and_the_toast_returns_in_full` (`climon2-e2e/tests/web_announced.rs`) |
| WTOAST-04 (supplement, a real web monitor with browser stand-ins, #1401): the bell of a toast rings once in each web view that has room for it, also in one that shows it a moment later; in none that is hidden or has no spot, then or later; in one whose Snapshot mode is on once for each toast that waits | `wtoast_04_the_bell_rings_once_in_each_web_view_that_can_show_the_toast` (`climon2-e2e/tests/web_toasts.rs`) |
| WTOAST-04, WLIM-07, WTERM-10 (supplement, #1401): the `bell` message comes after its toast, once, to its web view alone; one that is behind is told none; a web view that holds its toasts back is asked for in every turn until it reports itself or shows one | `wtoast_04_a_web_view_is_told_of_its_bell_with_its_toast`, `tst_07_a_web_view_that_holds_its_toasts_back_has_each_bell_ring`, `tst_07_the_library_rings_once_for_a_toast_that_a_web_view_holds_back` (`src/library/toasts.rs`), `wlim_07_a_bell_is_dropped_for_a_web_view_that_is_behind` (`src/showing/toasts.rs`), `wtoast_01_what_a_web_view_did_with_a_toast_reaches_the_library` (`src/views/toasts.rs`) |
| WTOAST-03 Web, from the serving machine: a browser and a passkey that `c2 web revoke` removes are each announced as revoked on this machine in the web view that stays, with one line and one record; `c2 web revoke --all` is one line and one record that say how many went, and every web view is closed | `wtoast_03_what_the_serving_machine_revokes_is_announced_as_done_there` (`climon2-e2e/tests/web_announced.rs`), `wrev_01_a_revoked_browser_is_closed_at_once_and_signs_in_no_more` (`climon2-e2e/tests/web_revoke.rs`), `wcmd_06_a_c2_of_another_version_revokes_and_stops_nothing` (`climon2-e2e/tests/web_revoke_all.rs`) |
| WTOAST-03 Web, a web view that answers for no toast, on the test's clock: of two web views one says nothing of the announcement it is told; a second and a third announcement each show in the other the moment the one before is over there, with nothing else going on; the silent one is told of no other toast, and a request of its own gives it nothing back; once it says that it shows its toast, that one is over for it and it is shown the two it was never told of | `wtoast_03_a_web_view_that_says_nothing_delays_no_announcement_for_another` (`climon2-e2e/tests/web_announced.rs`) |
| WTOAST-03 (supplement, #1400), in the crate, a web view that answers for no toast. Against the monitor library itself: three announcements with one web view silent; no spot and a report that win no time back, within one announcement and for the next; a late answer, after which the web view is shown what it was not told of, and a late answer of no spot, which brings that toast back no more. Against a library the test plays: the three seconds in all to the millisecond, the time hidden or with no spot that does not count, another toast and a report that give no time back, the one time the library hears of it, the answer that gives room again, and the three seconds anew once a toast is over, shown or dismissed | `wtoast_03_a_web_view_that_says_nothing_keeps_an_announcement_from_no_other`, `wtoast_03_no_spot_and_a_report_give_a_web_view_no_time_back`, `wtoast_03_a_web_view_that_answers_late_takes_part_again`, `wtoast_03_a_toast_waits_three_seconds_in_all_for_a_web_view`, `wtoast_03_a_web_view_that_dismissed_a_toast_has_its_time_again` (`src/library/toasts.rs`) |
| WTOAST-03 (supplement, #1400), in the crate: the words of each change and who made it; what went from the files; everybody at once; a file that cannot be read; a change is said once; a renamed browser; one record and one line for each; at most 64 wait for the web views, and one more is a line, a record and a warning; an announcement interrupts and is dismissed for one web view alone; what a web view revokes, removes and adds is noted | `wtoast_03_each_change_a_web_monitor_makes_is_said_with_who_made_it`, `wtoast_03_what_went_from_the_files_was_revoked_on_the_serving_machine`, `wtoast_03_everybody_revoked_at_once_is_one_change`, `a_file_that_cannot_be_read_revokes_nobody`, `what_the_web_monitor_did_itself_is_said_once`, `a_renamed_browser_is_said_by_the_name_it_had_last` (`src/access.rs`), `wtoast_03_each_change_to_who_can_get_in_is_one_record_and_one_line` (`src/records.rs`), `wtoast_03_the_announcements_wait_in_order_up_to_a_bound` (`src/showing/toasts.rs`), `wtoast_03_a_change_that_cannot_wait_for_the_web_views_is_printed_and_recorded`, `wrev_01_a_reread_closes_the_web_views_of_a_gone_pairing_and_then_answers`, `wrev_03_a_turn_ends_the_pairing_that_was_not_used_for_its_days` (`src/serve.rs`), `wtoast_03_an_announcement_interrupts_and_no_web_view_dismisses_it_for_another` (`src/library/toasts.rs`), `wtoast_03_a_removed_passkey_is_one_change_to_who_can_get_in`, `wsign_10_an_added_passkey_is_one_change_and_no_record_holds_anything_of_it` (`src/views/passkeys.rs`), `wrev_01_another_browser_revokes_and_every_web_view_closes_with_4003` (`src/views/revoking.rs`) |
| WPUSH-01 Web: with two browsers paired and signed in and a session needing attention, the stand-in receives nothing and the home has no notification key and no subscription; the first request for the key makes it, owner-only; turning notifications on sends that browser one test notification, signed with that key, and events follow to it alone; nothing a connection sends before it signed in and nothing another browser's web view sends turns them on; with the setting off `setup` offers nothing, every request is refused and an event sends nothing. On a test build alone | `wpush_01_nothing_leaves_the_machine_until_a_browser_turns_notifications_on_itself` (`climon2-e2e/tests/web_notifications.rs`) |
| WPUSH-01 (supplement, #1419): the key made on first use; one subscription for each browser, written before it counts; what is no subscription; a browser's own subscription alone; where nothing is offered; the test notification; only a browser that is paired now | `wpush_01_the_key_is_made_when_a_browser_first_asks_for_it`, `wpush_01_turning_on_keeps_one_subscription_for_the_browser_and_tests_it`, `wpush_01_what_is_no_subscription_is_not_kept_and_makes_no_key`, `wpush_01_turning_off_removes_the_browsers_own_subscription_alone` (`src/push/subscribers.rs`), `wpush_01_nothing_is_sent_and_no_key_is_made_until_a_browser_turns_them_on`, `wpush_01_nothing_is_offered_made_or_sent_with_damaged_files`, `wpush_01_with_the_setting_off_nothing_is_read_offered_or_sent` (`src/push.rs`), `wpush_01_the_browser_that_turned_them_on_gets_one_test_notification`, `thr_18_only_a_browser_that_is_paired_now_is_sent_a_notification` (`src/push/outbox.rs`), `wpush_01_the_test_notification_says_that_notifications_are_on` (`src/push/text.rs`), `wpush_01_setup_says_whether_notifications_are_offered` (`src/setup.rs`), `wpush_01_a_browser_turns_its_own_notifications_on_and_gets_one_test`, `wpush_01_where_they_are_not_offered_setup_says_so_and_every_request_is_refused`, `wpush_01_what_is_no_subscription_is_refused_and_nothing_is_kept` (`src/views/notifications.rs`) |
| WPUSH-02 Web: a named, an unnamed and a remote session need attention and end in success or failure, with a long title and a character that changes the direction of text, for a browser that shows names and one that hides them; the stand-in opens each notification with its subscription's keys alone, all are 2,048 bytes, the text is the label and status, cleaned and cut, or the fixed words, nothing outside the sealed part differs between sessions, and each asks for one hour. On a test build alone | `wpush_02_each_notification_is_sealed_for_its_browser_and_all_are_one_size` (`climon2-e2e/tests/web_notifications.rs`) |
| WPUSH-02 (supplement, #1418): the encryption against the worked examples of RFC 8291 and RFC 8188 and the token against RFC 8292's, which is evidence for THR-17; the padding, the text, the request and which changes of a session are news | `thr_17_rfc_8291s_example_is_reproduced_byte_for_byte`, `thr_17_rfc_8188s_example_is_reproduced_byte_for_byte`, `thr_17_a_body_is_padded_with_zeros_to_exactly_the_size_asked_for` (`src/push/sealed.rs`), `thr_17_a_token_is_made_as_rfc_8292s_example_is` (`src/push/token.rs`), `wpush_02_a_payload_says_the_label_and_the_status_in_the_declarative_format`, `wpush_02_hidden_names_give_fixed_words`, `wpush_02_control_and_direction_characters_are_removed`, `wpush_02_a_long_label_is_cut_at_100_characters` (`src/push/text.rs`), `wpush_02_a_request_asks_for_an_hour_and_carries_no_topic` (`src/push/post.rs`), `wpush_02_a_request_arrives_over_tls_whole_with_its_headers_and_no_other`, `thr_17_a_certificate_is_always_checked_against_the_authorities_and_the_host` (`src/push/https.rs`), `wpush_02_coming_to_need_attention_is_news_once`, `wpush_02_a_final_outcome_is_news_once_of_a_session_seen_before_it_ended` (`src/push/news.rs`), `wpush_02_every_notification_is_one_size_and_only_its_browser_reads_it`, `wpush_02_a_browser_that_hides_names_gets_fixed_words_of_the_same_size` (`src/push.rs`), `wpush_02_notifications_are_told_how_a_session_stands_and_its_toast_label` (`src/library.rs`) |
| WPUSH-02 (supplement, #1351), with WSIGN-12: one key paired at a public address and at `localhost` is told of an event twice, and each notification opens the address its own browser was paired at | `a_notification_opens_the_address_its_browser_was_paired_at` (`climon2-e2e/tests/web_notifications.rs`) |
| WPUSH-03 Contract: over a web view's connection, `notifications_on` is done only at a known push host or a listed one over HTTPS; a name that only resembles one, plain HTTP, a loopback and a private address, and a known or listed host with a port, a dot after its name or a capital get the same refusal with no reason, and nothing is kept, made or sent | `wpush_03_only_a_known_or_listed_push_host_is_taken_and_the_web_view_learns_no_reason` (`src/views/notifications.rs`) |
| WPUSH-03 Web: a paired browser's subscriptions at a name that only resembles a known push host, over plain HTTP, at a loopback and a private address, at a known and a listed host with a port, a dot after its name or a capital, and at a host nobody listed are refused with nothing stored or sent, the web view learns only that it did not work, and the terminal and `c2 web status` name the host and the setting; at each known push host and at a listed one the test notification is sent; with the listed host removed, its subscription is kept, marked `not working` in `c2 web status` and sent nothing, and with the host listed again it is sent to as before; an answer that redirects is not followed: one request, recorded as refused. On a test build alone | `wpush_03_only_a_known_or_listed_push_host_is_ever_sent_to` (`climon2-e2e/tests/web_notifications.rs`) |
| WPUSH-03 (supplement, #1420, #1418): the rule itself, the one form a name is compared in, each known host and each name that resembles one; an address as it is read; the refusal, its record and its line; the check at every send; what the start says; what the connection refuses | `wpush_03_a_push_host_is_compared_in_one_form`, `wpush_03_each_known_push_host_is_allowed_and_named_by_its_company`, `wpush_03_a_name_that_only_resembles_a_known_push_host_is_refused`, `wpush_03_a_listed_host_is_allowed_by_its_exact_name_alone`, `wpush_03_the_companies_and_each_listed_host_are_named` (`src/push/hosts.rs`), `an_endpoint_is_an_https_address_with_a_plain_host_name` (`src/push/post.rs`), `wpush_03_a_subscription_is_taken_only_at_a_known_or_listed_host` (`src/push/subscribers.rs`), `wpush_03_a_subscription_whose_host_is_no_longer_known_is_kept_and_sent_nothing` (`src/push/outbox.rs`), `wpush_03_the_start_says_where_notifications_go_and_which_do_not_work` (`src/push.rs`), `wpush_03_a_turn_prints_what_there_is_to_say_of_notifications_once` (`src/serve.rs`); a redirect and an address that is not public, at the connection: `wpush_03_a_redirect_is_not_followed`, `wpush_03_a_name_that_leads_to_a_loopback_address_is_not_contacted`, `wpush_03_only_a_public_address_is_one_a_push_service_can_be_at` (`src/push/https.rs`) |
| WPUSH-04 Web, on the test's clock: with no web view in front every browser is told at once; a browser whose own web view can be seen is told nothing, and the others at once while it is not focused; while it is focused they are told after `web.notifications.hold_seconds`, 15 by itself, 40 and 0, and not a millisecond sooner; an event whose toast is dismissed, whose session is viewed in the web view, or which is viewed in a terminal is told to nobody; once the connection of the one in front is lost, what is held is told at once. On a test build alone | `wpush_04_a_notification_is_sent_only_when_nobody_is_looking`, `wpush_04_a_notification_is_held_for_as_long_as_the_setting_says` (`climon2-e2e/tests/web_looking.rs`) |
| WPUSH-04 (supplement, #1421): the rule itself; who looks, from the reports; what a web view did with a toast; the record | `wpush_04_with_nobody_in_front_all_is_told_at_once_but_where_it_is_seen`, `wpush_04_an_event_is_held_while_a_web_view_is_in_front_and_no_longer_than_the_hold`, `wpush_04_an_event_that_was_dealt_with_is_told_to_nobody`, `wpush_04_an_outcome_is_viewed_also_where_nothing_was_kept_of_its_session`, `wpush_04_a_browser_that_showed_the_toast_is_not_told_again`, `wpush_04_what_is_out_of_date_is_told_to_nobody`, `wpush_04_what_is_told_to_nobody_is_recorded_at_the_most_detailed_level` (`src/push/holding.rs`), `wpush_04_who_looks_is_what_each_web_view_reports_while_it_is_connected`, `wpush_04_a_session_is_viewed_where_its_user_sees_it_with_nothing_before_it`, `wpush_04_how_a_session_with_nothing_kept_stands_is_viewed_in_its_place`, `wpush_04_what_a_web_view_did_with_a_sessions_toast_is_known_for_one_turn`, `wpush_04_only_a_toast_of_attention_or_an_outcome_is_news` (`src/library/looking.rs`), `wpush_04_an_event_is_sent_when_nobody_looks_or_its_time_is_up` (`src/push.rs`), `wpush_04_a_browser_whose_web_view_says_it_is_sent_nothing` (`src/push/outbox.rs`) |
| WPUSH-05 Web, on the test's clock: of the events of a minute a browser is sent five, then one that says more occurred and whose number stands for no session, then none until the first is a minute old, to the millisecond; the test notification, the notification of a pairing and a browser that is paired meanwhile are held back by none of it; a web view in front starts the count again; a session of another machine whose link is lost and comes back is not told of again until it was viewed; its outcome is. On a test build alone | `wpush_05_five_notifications_a_minute_then_one_that_says_more_occurred`, `wpush_05_attention_is_not_repeated_until_the_session_was_viewed` (`climon2-e2e/tests/web_sending.rs`) |
| WPUSH-05 (supplement, #1422): the count, the repeat and the bound of what waits; what the one that says more occurred says; who is told of what is over | `wpush_05_five_events_a_minute_then_one_that_says_more_then_none`, `wpush_05_what_waits_is_bounded`, `wpush_05_the_test_notification_is_never_held_back`, `wpush_05_a_web_view_in_front_starts_the_count_again`, `wpush_05_attention_is_not_repeated_until_the_session_was_viewed` (`src/push/lane.rs`), `wpush_05_each_browser_has_a_count_of_its_own` (`src/push/queue.rs`), `wpush_05_the_one_that_says_more_occurred_stands_for_no_session` (`src/push/outbox.rs`), `wpush_05_no_number_that_is_drawn_is_the_one_that_says_more_occurred` (`src/push/composer.rs`), `wpush_05_the_one_that_says_more_occurred_names_no_session` (`src/push/text.rs`), `wpush_05_attention_that_was_seen_is_no_news` (`src/push/news.rs`) |
| WPUSH-05 (supplement, #1423): a pairing and the warning of an end are held back by no count, and one of each waits at most | `wpush_05_a_pairing_and_the_expiry_warning_are_never_held_back` (`src/push/lane.rs`), `wpush_05_a_pairing_is_told_whatever_was_sent_before` (`src/push/outbox/pairing.rs`) |
| WPUSH-07 Web, on the test's clock: of four browsers with notifications on, one is revoked by the command, one from a web view and one forgets itself, and each subscription is deleted from the file, which stays owner-only; the next event is told to the one that is left; "revoke all" deletes the file and the key, and the next event is told to nobody. Stopped: a revoked browser's subscription is deleted by the command, and the pairings that end unused while nothing runs have theirs deleted by the web monitor that starts, which tells them nothing. A browser that was paired at an address that is not served is sent nothing, keeps its pairing and its subscription, and is told nothing of it when the address is served again. On a test build alone | `wpush_07_a_pairing_that_ends_takes_its_subscription_with_it`, `wpush_07_a_pairing_that_ends_while_nothing_runs_leaves_no_subscription`, `wpush_07_a_browser_whose_address_is_not_served_is_sent_nothing_now_or_later` (`climon2-e2e/tests/web_following.rs`) |
| WPUSH-07 (supplement, #1423): every change of the file keeps only what is of a paired browser, under the lock, and writes nothing that is no change; what the loop deletes and what it cannot; the addresses told to the thread that sends; who is sent nothing; what a command deletes by itself; what a start deletes, and that it leaves a home with nothing to delete as it was; each pairing made and ended is followed once | `wpush_07_every_change_keeps_only_what_is_of_a_paired_browser`, `wpush_07_a_start_deletes_what_is_of_no_paired_browser_and_no_more`, `a_change_that_changes_nothing_writes_nothing`, `nothing_is_changed_without_the_lock_or_what_the_files_hold` (`src/push/subscriptions.rs`), `wpush_07_the_subscription_of_a_pairing_that_ended_is_deleted`, `wpush_07_a_subscription_that_cannot_be_deleted_is_recorded`, `wpush_07_the_served_addresses_are_told_when_they_change` (`src/push/subscribers/pairing.rs`), `wpush_07_a_browser_whose_address_is_not_served_is_sent_nothing_now_or_later`, `wpush_07_a_browser_whose_pairing_expired_is_sent_nothing` (`src/push/outbox/pairing.rs`), `wpush_07_each_pairing_made_and_ended_is_given_once_to_be_followed` (`src/access.rs`), `wpush_07_a_turn_has_the_notifications_follow_the_pairings` (`src/serve/following.rs`), the tests of `src/push/commanded.rs` |
| WPUSH-08 Web, on the test's clock: a browser is warned 27 days after its last use and not a second before, once; it ends at 30 days all the same and is told nothing more; a browser that was used meanwhile is warned for its own end, and again for the end after its next use. A web monitor that starts late warns each browser once, with the days that are left of its own pairing (#2285). A pairing is told to every browser that has notifications on, in fixed words, and not to one that has them off or to the new one. On a test build alone | `wpush_08_a_browser_is_warned_once_three_days_before_its_pairing_ends`, `wpush_08_a_web_monitor_that_starts_late_says_the_days_that_are_left`, `wpush_08_a_completed_pairing_is_told_to_the_other_browsers` (`climon2-e2e/tests/web_following.rs`) |
| WPUSH-08 (supplement, #1423, #2285): the three days to the second, what is left in whole days, and a life too short for a warning; the words; who is told of a pairing; the mark that is written first, kept across a restart and for one end only; who is not warned | `wpush_08_a_pairing_is_close_to_its_end_three_days_before_it`, `wpush_08_what_is_left_is_said_in_whole_days`, `wpush_08_a_pairing_of_three_days_or_less_is_never_close_to_its_end` (`src/browsers/ending.rs`), `wpush_08_a_pairing_and_the_end_of_one_are_said_in_fixed_words` (`src/push/text.rs`), `what_a_browser_was_warned_for_is_kept_with_its_subscription` (`src/push/subscriptions.rs`), `wpush_08_a_pairing_is_told_to_every_other_subscribed_browser`, `wpush_08_a_browser_is_warned_once_three_days_before_its_pairing_ends`, `wpush_08_a_warning_is_for_one_end_of_a_pairing`, `wpush_08_a_late_warning_says_what_is_left_of_each_pairing`, `wpush_08_a_browser_that_would_be_sent_nothing_is_not_warned`, `wpush_08_a_warning_that_cannot_be_marked_is_not_sent` (`src/push/subscribers/pairing.rs`), `wpush_08_the_named_browsers_alone_are_told_of_a_pairing_and_of_an_end` (`src/push/outbox/pairing.rs`) |
| WPUSH-06 Web, on the test's clock: a send that cannot reach the push service, or that it asks to wait with, is tried again after 5 and 30 seconds, not a millisecond sooner, and no more; not once its session was viewed; one with no answer is given up after 10 seconds, and one that is refused is over; a subscription that is gone is deleted from the file, its browser is told, and is notified again once it subscribes again; with ten sends waiting at most four are under way, and one that hangs holds up no other browser. On a test build alone | `wpush_06_a_send_is_tried_again_only_when_the_push_service_is_out_of_reach_or_asks_to_wait`, `wpush_06_at_most_four_sends_run_at_once_and_one_that_hangs_holds_up_no_other_browser` (`climon2-e2e/tests/web_sending.rs`) |
| WPUSH-06 Web, the renewal (#1423), on the test's clock: a browser whose subscription the push service ended hands on another as a renewal; it is kept, the next event is sent to it, and no test notification is; a user who turns notifications on where the subscription ended gets the test notification. On a test build alone | `wpush_06_a_renewal_gets_no_test_notification_and_a_press_does` (`climon2-e2e/tests/web_following.rs`) |
| WPUSH-06 (supplement, #1423): the request says whether it is a renewal, and is refused without that; a renewal is kept and tested by nobody; the page says so only where nobody pressed | `the_requests_of_notifications_are_read_as_the_protocol_says` (`src/hello.rs`), `wpush_06_a_renewal_is_kept_and_is_sent_no_test_notification` (`src/push/subscribers.rs`), `wpush_06_a_renewal_keeps_the_subscription_and_a_press_is_tested` (`src/views/notifications.rs`), `wpush_06: a user who turns them on where the subscription ended is renewing nothing` (`page/tests/notifications.test.ts`), `WPUSH-06: a browser whose subscription is gone subscribes again when it next opens, with no press` (`climon2-e2e/browser/tests/notifications.spec.ts`) |
| WPUSH-06 (supplement, #1422): each answer and what follows it; what ends a retry; the time of a send; the subscription that is gone; the page makes another | `wpush_06_what_a_push_service_answers_says_what_follows` (`src/push/outcome.rs`), `wpush_06_two_retries_after_5_and_30_seconds_in_two_cases_alone`, `wpush_06_what_is_over_or_replaced_is_not_tried_again`, `wpush_06_a_send_has_10_seconds` (`src/push/lane.rs`), `wpush_06_four_sends_at_once_and_one_for_each_browser`, `wpush_06_the_sends_that_had_their_time_are_named_once` (`src/push/queue.rs`), `wpush_06_attention_is_over_when_it_is_no_longer_needed`, `wpush_06_an_outcome_is_over_when_it_was_seen_or_its_session_is_gone`, `wpush_06_what_was_viewed_or_dismissed_in_a_web_view_is_over` (`src/push/past.rs`), `wpush_06_a_send_that_hangs_is_given_up_after_its_time`, `wpush_06_what_is_tried_again_is_judged_again`, `wpush_06_a_subscription_that_is_gone_is_used_no_more` (`src/push/outbox.rs`), `wpush_06_a_request_that_is_given_up_ends` (`src/push/https.rs`), `wpush_06_a_subscription_that_is_gone_is_deleted_and_its_browser_told` (`src/push/subscribers.rs`), `wpush_06_a_turn_deletes_a_subscription_that_is_gone` (`src/serve.rs`) |
| WPUSH-09 Web: a paired browser turns notifications on at the push service stand-in, and every web view is told so; a session needs attention, and the number of the notification that the stand-in received takes a page that the tap opened, and a page that was open, to that session, whatever the browser showed last; a made-up number, a number in a `hello` whose `opened` is `user`, and the number of a session that was deleted go nowhere. Against a release archive it does not run | `wpush_09_a_tap_goes_to_its_notifications_session_and_a_made_up_one_nowhere` (`climon2-e2e/tests/web_notifications.rs`) |
| WPUSH-09 (supplement, #1424): a number stands for the one session it was drawn for; a tap chooses as a choice in the sessions list does, has no answer and goes nowhere for a session that is gone or not listed; what an open page says of a tap, and what is no such message | `wpush_09_a_number_stands_for_the_one_session_it_was_drawn_for` (`src/push/tags.rs`), `wpush_09_a_tapped_number_is_the_session_it_was_drawn_for_and_no_other` (`src/push/subscribers.rs`), `wpush_09_a_tap_chooses_its_session_as_a_choice_does_and_has_no_answer`, `wpush_09_a_tap_for_a_session_that_is_gone_goes_nowhere`, `wpush_09_a_tap_goes_to_a_listed_session_and_to_none_that_is_not_listed` (`src/library/opening.rs`), `wpush_09_a_tapped_page_goes_to_its_notifications_session_and_a_made_up_one_nowhere`, `wpush_09_an_open_page_goes_to_the_session_of_a_notification_its_user_tapped` (`src/views/remembering.rs`) |
| WPUSH-10 (supplement, #1424): the worker is built into a small file of its own that holds nothing of the page's script, and is served at its one path, never stored | `wpush_10_the_notification_worker_is_a_small_file_of_its_own_that_keeps_nothing` (`tests/page.rs`) |
| WPUSH-11 Web: with notifications on in two browsers and a push host listed, a web monitor that starts prints one line that says that two browsers have them on, names Apple, Google, Microsoft and Mozilla, and names the listed host. On a test build alone | `wcmd_04_another_browsers_notifications_are_turned_off_and_never_on` (`climon2-e2e/tests/web_following.rs`) |
| WPUSH-11 (supplement, #1420): the line with and without a listed host, and with a subscription that is not working | `wpush_03_the_start_says_where_notifications_go_and_which_do_not_work` (`src/push.rs`) |
| WUI-09 (supplement, #1424): a web view is told for each paired browser whether its notifications are on and whether they hide names | `wui_09_a_web_view_is_told_how_its_browsers_notifications_stand` (`src/serve.rs`) |
| WREV-07 Contract: a web monitor that started, paired a browser, added a passkey, made its notification key, took a subscription, saved a preference and opened its log keeps each in a file that is its user's alone, in folders that are its user's alone, beside its locks and its state file, with its command socket alone in such a folder; the home and that folder are listed, and nothing else is there. The stand-in that holds the whole file of paired browsers and no browser's key is admitted with none of the answers it makes from it, and the browser's own answer is | `wrev_07_everything_a_web_monitor_keeps_is_its_users_alone` (`src/push.rs`), `wrev_07_what_the_file_of_paired_browsers_holds_signs_nobody_in` (`src/signin.rs`) |
| WREV-07 Web: with no umask at all, the packaged web monitor keeps its pairings, passkeys, notification key, subscriptions, locks, state file and log in files with mode 600 that its user owns, in folders with mode 700, the folder of its command socket among them, and the preferences file it wrote is the same; the list is found by listing and holds nothing else; the user opens each; what `c2 web edit` writes while no web monitor runs is the same. The file of paired browsers holds a public key, a name, an address and two dates for each browser; the stand-in that is given all of it gets the one refusal for each answer it makes from it, and the browsers sign in before and after. Against a release archive no subscription is made | `wrev_07_only_the_user_can_open_what_the_web_monitor_keeps`, `wrev_07_what_the_file_of_paired_browsers_holds_signs_no_browser_in` (`climon2-e2e/tests/web_owner_only.rs`) |
| WREV-07 (supplement, #1365): the harness's check, made as it ends the web monitor of every Web scenario: what is kept is found by listing; any permission of the group or of others, another owner and a link are each said with the name; a scenario whose web monitor keeps such a file, folder or socket fails. The stand-in that holds a file presents each value as a signature and as a key, and would sign in with a file that held a private key | `what_is_kept_is_found_by_listing`, `any_permission_of_another_is_said_with_the_name`, `another_users_file_and_a_link_are_said` (`climon2-test-term`, `src/web/kept.rs`), `what_others_than_the_user_may_open_fails_the_scenario` (`climon2-e2e/tests/web_checks.rs`), `a_file_holder_presents_each_value_as_a_signature_and_as_a_private_key` (`climon2-test-term`, `src/sign_in.rs`) |
| WREV-07-W Contract: a file of paired browsers, a state file and a web monitor's lock whose access was changed, in each way a test can change it, is refused by its name and left as it was, and nothing is read or made in a `web` folder that was changed; `c2 web` does not start with one. Passkeys, subscriptions and the notification key are refused so by the platform's key storage. This crate's tests run on macOS and Linux (ADR 0026). On Windows `climon2-platform` shows that its one function for such a file refuses it when its access list, its owner or its folder was changed, and that a second account is denied what carries the private descriptor | `wrev_07_a_file_whose_access_was_changed_is_refused_and_left_as_it_was`, `wrev_07_a_folder_whose_access_was_changed_is_refused_and_left_as_it_was` (`src/browsers.rs`), `wrev_07_a_state_file_or_a_lock_whose_access_was_changed_is_refused`, `wrev_07_nothing_is_read_in_a_folder_whose_access_was_changed` (`src/state.rs`), `an_unsafe_web_folder_refuses_the_start` (`src/start.rs`), `a_private_file_whose_access_was_changed_is_refused_by_name_and_never_repaired`, `a_private_file_in_a_folder_others_could_use_is_refused_and_the_folder_kept` (`climon2-platform`, `tests/seam_private.rs`), `a_second_account_is_denied_the_runtime_directory_logs_and_metadata` (`climon2-platform`, `tests/cross_account_windows.rs`) |
| WREV-07-W Web: the packaged web monitor's pairings, passkeys, notification key, locks, state file, log and preferences, and the folders that hold them, each carry exactly the private descriptor; the list is found by listing and holds nothing else. The user opens each, and a second account none, though it opens a file beside them that everyone may read. A changed file or folder is refused by its name and left as it was: by `c2 web`, and by the commands with a web monitor running and without. A changed `logs` folder refuses `c2 web` too. The stand-in that is given all of the file of paired browsers is refused with each answer it makes from it. The browser is one the test wrote into the file, and no subscription is made | `wrev_07_w_a_second_account_opens_nothing_the_web_monitor_keeps`, `wrev_07_w_a_changed_file_or_folder_is_refused_and_left_as_it_was`, `wrev_07_w_a_changed_logs_folder_refuses_the_start`, `wrev_07_w_what_the_file_of_paired_browsers_holds_signs_no_browser_in` (`climon2-e2e/tests/web_windows.rs`) |
| WREV-07-W Web, what sends notifications (#1439), on a test build alone: the file of subscriptions, also once it was replaced, and the notification key carry exactly the private descriptor; the user opens each and a second account neither, though it opens a file beside them that everyone may read. With the access of the first changed, a web monitor that starts offers no notifications and `c2 web status` names the file; with that of the key changed, no browser is given it and nothing is sent; each is left as it was | `wrev_07_w_a_second_account_opens_neither_the_subscriptions_nor_the_key`, `wrev_07_w_changed_subscriptions_are_refused_and_left_as_they_were`, `wrev_07_w_a_changed_notification_key_is_refused_and_left_as_it_was` (`climon2-e2e/tests/web_windows_notifications.rs`) |
| WCMD-07 Contract: a web monitor that takes its peers for another user's closes a command's connection unread, and a command that takes its peer for another user's says so and sends nothing; neither starts a pairing. An unknown message closes its connection with no answer and no other: a pairing under way, a connection that said nothing and one that only opened go on and are served. A message of the web-control protocol from a web view that signed in closes its socket, the same lines sent to a listener get no answer, and the command socket holds no connection throughout | `wcmd_07_the_command_socket_is_for_this_users_processes_alone` (`tests/web.rs`), `wcmd_07_an_unknown_message_closes_its_own_connection_alone` (`src/control.rs`), `wcmd_07_nothing_a_browser_sends_reaches_the_command_socket` (`src/serve.rs`) |
| WCMD-07 Web: the command socket is a socket its user owns with no permission for others, in a folder with mode 700, and the web monitor's internet listeners are its loopback ones alone. Each of eight unknown messages, sent by a program of the user, closes its connection with no answer; a pairing under way then pairs its browser, a silent connection is still held, a web view is told nothing and `c2 web list` is served. A request at the socket's path or with a command's lines gets the refusal of any unknown path; a web view that sends a command's message is closed as a protocol violation; no pairing starts and the file of paired browsers is as it was | `wcmd_07_an_unknown_message_on_the_command_socket_closes_that_connection_alone`, `wcmd_07_no_request_of_a_browser_reaches_the_command_socket` (`climon2-e2e/tests/web_owner_only.rs`) |
| WCMD-07-W Contract, in this crate on macOS and Linux: a runtime directory whose access was changed refuses `c2 web` by its name and is left as it was, and no command connects to a socket in one: `c2 web status`, `c2 web list` and `c2 web pair` name the folder and fail, and `c2 web revoke --all` stops no process for it. On Windows a second account cannot connect to a socket in the runtime directory | `wlife_05_an_unsafe_runtime_directory_refuses_the_next_start_too` (`src/start.rs`), `wcmd_07_a_socket_in_a_folder_others_can_reach_is_not_connected_to` (`src/question.rs`), `wcmd_07_a_socket_folder_others_can_reach_fails_the_command_by_name` (`src/status.rs`), `no_web_monitor_and_no_terminal_are_each_refused_with_their_reason` (`src/pair.rs`), `wcmd_07_nobody_is_known_by_a_socket_in_a_folder_others_can_reach` (`src/holder.rs`), `a_second_account_is_denied_the_runtime_directory_logs_and_metadata` (`climon2-platform`, `tests/cross_account_windows.rs`) |
| WCMD-07-W Web: the runtime directory carries exactly the private descriptor and the command socket its access list; a second account cannot connect, and no request of a browser is answered with the socket. Each of four unknown messages, sent by a program of the user, closes its connection with no answer; a silent connection is still held, a web view is told nothing and `c2 web status` is served. A changed directory refuses `c2 web`, `c2 web status` and `c2 web list` by its name and is left as it was, and nobody connects to a socket in it | `wcmd_07_w_only_the_user_reaches_the_command_socket`, `wcmd_07_w_a_changed_runtime_directory_is_refused_and_left_as_it_was` (`climon2-e2e/tests/web_windows.rs`) |
