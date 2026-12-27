# Sessions on other machines

How to watch and drive the sessions of another computer from your monitor:
run a relay there, pair once, and use its sessions like your own.

The monitor on your own machine shows your own sessions. To see a build
server's sessions in the same list, that server runs a **relay**, a program
that offers its sessions to your monitor. Your monitor, in this role, is the
**hub monitor**. The connection between them is a **link**, and it is
encrypted and authenticated by climon2 itself, so you can run it over any
network path you trust to carry bytes, including an SSH tunnel. A session the
hub monitor reaches through a link is a **remote session**; one on its own
machine is a **local session**. The first time, you **pair** the two ends:
the relay shows a one-time number, the **PIN**, and you type it on the hub
monitor. After that the two remember each other and link without a PIN.

Both machines need climon2. Each machine has its own
[climon2 home](README.md#shared-terms), and a home never moves between
machines (see [One climon2 home, one computer](commands.md#one-climon2-home-one-computer)).

## Run a relay

On the machine whose sessions you want to watch:

```sh
c2 relay
```

`c2 relay`, or `c2 r`, takes over its terminal with a screen of its own. Leave
it running; sessions on that machine keep running whether or not the relay
does. Its status bar says `Listening` and shows the address it listens on and
how many hub monitors it remembers. The keys are single letters:

| Key | Action |
| --- | --- |
| `p` | Pair: show a PIN for a new hub monitor |
| `c` | Cut the link and hold, while a hub monitor is linked |
| `a` | Accept links again, while on hold |
| `f` | Forget a hub monitor |
| `i` | Sign in: show what the relay's [transport plugin](#sign-in-to-the-plugins-service) asks you, while it asks something |
| `s` | Stop the relay |

Stopping a relay closes its links and lets go of the sessions it was showing,
which keep running. That takes a moment. If something on the machine holds it
up, the relay gives up after 30 seconds, ends anyway and says so in its log.
A session it had not let go of by then may end, as when a relay is killed.
The same holds when it restarts for an upgrade.

The first relay in a climon2 home listens on `127.0.0.1:7222`, which only
that machine can reach. To let other machines connect, choose an address they
can reach with `--listen <ip>:<port>` (`-l`). The address must be an IP
address and a port, never a host name; an IPv6 address goes in brackets, such
as `[::]:7222`. Port 0 picks a free port, and the relay's screen shows the one
it got.

Give `--listen` more than once to listen on several addresses at once, such as
IPv4 and IPv6 together:

```sh
c2 relay -l 0.0.0.0:7222 -l [::]:7222
```

The relay listens on every address given, or on none: if it cannot listen on
one of them, such as a port another program holds, it does not start, and it
names that address. Its screen shows every address it listens on.

Once a relay has listened on its addresses, the home remembers them, and the
next `c2 relay` without `--listen` listens on them all again. A start that
failed is not remembered. With port 0 the port the relay got is what is
remembered, so after `--listen 0.0.0.0:0` later relays keep that port, and the
monitors paired with it still reach them.

If the relay finds the remembered addresses but cannot read them, because of
the file's permissions for example, it leaves the file,
`links/relay.listen` in the climon2 home, as it is. Without `--listen` it uses
the default address for that run. With `--listen` it listens on the addresses
you gave and does not remember them. The events pane on its screen and its log
say so, with the reason. The next relay that can read the file uses the
remembered addresses again.

### Reach it through a transport plugin

A [transport plugin](commands.md#transport-plugins) is an optional program
that makes the relay reachable from another network, through a service such as
a tunnel. The relay uses none until you name one. To use one every time, name
it in the [`relay.transport`](configuration.md) setting:

```sh
c2 config set relay.transport mytunnel
```

To use another for one run, or none, give `--transport` (`-t`), which wins over
the setting and changes nothing you saved:

```sh
c2 relay --transport none
```

The relay starts the plugin once it is listening, tells it the port, and stops
it when it stops itself. The plugin never replaces the addresses given with
`--listen`; they work as before. It is not told a PIN or a key, and the link's
encryption is climon2's own, so neither the plugin nor its service can read
what a link carries. The relay reads the setting and the plugin's
[options](commands.md#transport-plugins) when it starts, so restart it after
changing either.

While the plugin is up, the line under the status bar shows the address it
gives the relay, as in `127.0.0.1:7222 · mytunnel relay.example:7222 · 2 hub
monitors remembered`. Until then, or when something goes wrong, that line ends
with the plugin's state:

| State | Meaning |
| --- | --- |
| `starting` | It has started, and its transport is not up yet. |
| `sign-in needed` | Its service wants you to sign in. See [Sign in to the plugin's service](#sign-in-to-the-plugins-service). |
| `retrying` | It hit a problem and tries again by itself. |
| `failed` | It cannot go on until you change something. |
| `restarting` | It ended unexpectedly, and the relay starts it again after a short wait. |
| `not loaded` | It cannot be used, and is not tried again until the relay starts again. |

The events pane says why, as in `warning: transport mytunnel not loaded: not
installed`. Whatever happens to the plugin, the relay runs on, and no link is
closed for it, though a link that came through its service can lose its
connection.

#### Sign in to the plugin's service

A plugin can ask you something, such as to sign in to its service. The relay
never opens the question by itself: the events pane says `transport mytunnel:
it asks for you: press i to sign in`, and the key bar gains `i Sign in`. The
question waits as long as you like. Press `i` when you are ready. If the box
with a PIN is open, close it first.

```text
┌ transport mytunnel ───────────────────────────────────┐
│ From the transport plugin mytunnel, not from climon2: │
│ Paste the token from your account page.               │
│                                                       │
│ Answer  ••••••••▏                                     │
│                                                       │
│ Enter Send  Esc Cancel                                │
└───────────────────────────────────────────────────────┘
```

The first line is climon2's and is always there. The words under it are the
plugin's: climon2 shows them as plain text and does not vouch for them. An
address is for you to open yourself, since climon2 opens nothing. A long
address goes on over several rows; widen the terminal to see it on one.

- **Enter** sends your answer, or dismisses a message that needs none.
- **Esc** tells the plugin that you backed out. What it does next is up to it.
- **The up and down arrows** scroll a question that is longer than the box.

You can type or paste an answer. When the plugin asks for it to be hidden, the
box shows one dot for each character. climon2 passes your answer to the plugin
that asked, and does not keep it or write it to a file or a log. What the
plugin does with it is up to the plugin.

The relay goes on working while the box is open, but its other keys do not
act until you close it. If the plugin stops asking while you answer, the box
says so and what you typed is gone.

#### Through Tailscale

Tailscale joins your machines in a private network, a **tailnet**. With
Tailscale 1.104.2 or later installed on the relay's machine, name climon2's own
plugin:

```sh
c2 config set relay.transport tailscale
```

The relay stays on `127.0.0.1`, where your local network cannot reach it, and
Tailscale forwards the same port of the machine's tailnet name to it. Only
machines your tailnet's access rules let through can reach the port. The hub
monitor pairs with the address the relay shows, such as
`my-pc.tail1234.ts.net:7222`. Its machine must be in the tailnet too, and needs
no plugin while Tailscale's name service, MagicDNS, is on. The forward ends with
the relay.

- **A relay already in the tailnet.** If you gave `--listen` the machine's own
  tailnet address, or every address, nothing is forwarded, and the relay shows
  the same name and port.
- **A relay anywhere else.** Tailscale forwards to `127.0.0.1` only. A relay
  that listens on neither that address nor a tailnet one is shown an address
  that does not reach it.
- **On Linux,** Tailscale lets only root forward a port until you name yourself
  its operator, once: `sudo tailscale set --operator=$USER`. Until then the
  relay's events pane says so.
- **Signed out,** the relay shows `sign-in needed`. Press `i` for the page to sign
  in at, or run `tailscale login` yourself.

### Other things to know

The relay checks the climon2 home as the other commands do, so it takes
`--force` (`-f`) too (see
[`--force` and the home owner](#--force-and-the-home-owner)).

A relay is linked with one climon2 home at a time, and with up to 8 monitors
of that home at once. While more than one is linked its screen says how many,
as in `Linked with laptop · 3 monitors`, and never tells one from another. A
relay remembers up to 64 hub monitors, and offers up to 128 sessions.

On Windows, a relay that listens on any address other than loopback shows
`Windows Defender Firewall may block it` beside its address. climon2 changes no
firewall rule: allow the relay's port in the firewall yourself, or the hub
monitor cannot connect.

## Pair

Press `p` on the relay. It shows a box:

```text
PIN 1234-5678
Address 10.0.0.7:7222 (a hint)
Expires in 4m 58s · 3 attempts left
```

A relay that is up through a [transport
plugin](#reach-it-through-a-transport-plugin) shows an `Address` line for each
address the plugin gives too. A `Transport` line names the plugin when the hub
monitor's machine can use the same one to reach this relay.

The PIN works once, for five minutes, and survives two wrong tries: the third
failed try uses it up. Press `p` again for a new one, or Esc to cancel it. On the
hub monitor, from any terminal, run:

```sh
c2 monitor pair buildbox.lan:7222
```

`pair` can be shortened to `p`, and `--name` (`-n`) chooses the name the monitor
will know the relay by. It asks `PIN: ` (the PIN may also arrive on standard
input), and a PIN is eight digits, hyphens and spaces ignored. On success it
prints one line with the relay's name and its key fingerprint. Compare that
fingerprint with the one the relay's `f` box lists for this hub monitor if you
want to be sure you paired with the machine you meant. The PIN is never part
of a command line, so it stays out of your shell history.

Without `--name`, the relay is called by the host name it suggests; if another
relay already has that name, the monitor adds a number, such as `buildbox-2`.
No relay can be called `local`, in any letter case, because the monitor lists
this machine's own sessions under that name. `--name local` is refused, and a
relay that suggests `local`, or no name at all, is called `relay`.

Pairing the same relay again (for a relay that forgot this monitor, which shows
`Pair again`) needs only the name or address: `c2 monitor pair buildbox`.

A pairing belongs to your climon2 home, not to the monitor or the command that
made it. Every monitor of the home links with it, with no PIN: the ones
running now, and any you start later, even after closing them all. Pairing
again keeps the relay's name and address, and every running monitor links
with the new pairing at once.

Pairing again tells the relay nothing about the pairing it replaces. A relay
that shows `Pair again` has already forgotten your home, so nothing is left
behind. A relay that still remembers your home keeps the older entry beside
the new one, and it takes one of the 64 places in the relay's `f` box. To
avoid that, forget the relay before you pair again, while a monitor of your
home is linked with it: use Del in the [links dialog](#the-links-dialog) or
[`c2 monitor forget`](#the-c2-monitor-commands). A forget made while linked
tells the relay to forget your home too. Otherwise the relay's user can remove
the older entry afterwards: press `f` on the relay and forget it there.

### Pair through a transport plugin

When the relay is on another network, a [transport
plugin](commands.md#transport-plugins) on the hub monitor's machine can find
the way to it. Name the plugin as you pair, and give the address the relay
shows for it, which only the plugin may understand:

```sh
c2 monitor pair my-pc.tail1234.ts.net:7222 --transport tailscale
```

`-t` is short for `--transport`. The command asks for the PIN first. Then it
starts the plugin, asks it where the relay can be reached, pairs there, and
stops the plugin. Your address and the plugin's name are remembered, so every
monitor of your home reaches this relay through the plugin from then on.
Pairing again by the relay's name uses the same plugin; `--transport none`
goes back to dialling the address itself.

If the plugin's service needs you to sign in, its question appears in the same
terminal:

```text
From the transport plugin mytunnel, not from climon2:
  Sign in to use the tunnel.
  Open  https://tunnel.example/activate
  Code  ABCD-1234
Enter Done  Esc Cancel
```

The first line is climon2's; the indented text is the plugin's. Enter sends
your answer or closes a message, Esc cancels the question, and Ctrl+C stops the
command without pairing. An answer the plugin wants hidden shows as dots. What
you type before a question appears is not taken as its answer. Without a
terminal, for example in a script, no question can be asked: pair in a terminal
once to sign in. A running monitor shows a plugin's questions
[in its links dialog](#answering-a-transport-plugin).

A plugin that cannot be used is only a warning:

```text
climon2: warning: transport mytunnel not loaded: not installed
```

The command then dials the address itself. If only the plugin can use that
address, the command says so and exits 125. climon2 waits 30 seconds for a
plugin that is not ready, not counting the time a question is open.

A PIN is tried on one machine only. If pairing starts at one of the plugin's
addresses and fails there, the command stops, and you run it again.

## What the monitor shows

Once the hub monitor is running, `c2 monitor` dials every relay it remembers.
It does this itself, so you only start the relay. While it remembers at least
one relay, the [sessions list](monitor.md#the-sessions-list) gains a **machine
column** between title and status: blank for this machine, otherwise the
relay's name as a **chip**, drawn reversed with a space each side
(` buildbox `). Only the monitor draws a chip, and only for the machine a
session comes from: a session's title or name is never drawn that way, whatever
it says. A toast about a remote session starts with the same chip. The small
sessions drawer shows the machine as plain text beside the title. Search matches the machine's name, so
typing `build` finds the sessions of `buildbox`. Press Enter on a remote
row to control that session, and Del to end it, as for a local one. The
[sessions drawer](monitor.md#the-sessions-drawer) has the keys.

The top row shows where the session you are viewing comes from: one mark for
this machine and one for each relay, with that session's machine filled (`●`),
then its name, as in `○○●○ laptop`. A session of this machine shows `local`. A
relay whose link is down has its mark in the colour of `Link lost`, red by
default. Click the marks or the name to open the
[links dialog](#the-links-dialog). A toast tells you when a link goes down,
when a relay needs pairing again, and when the monitor cannot read its
pairings. None appears when a link comes back or a pairing succeeds.

A toast also tells you when a relay's
[transport plugin](#a-relays-transport) needs you: `transport tailscale:
sign-in needed` when it asks something, `transport tailscale: failed` or `not
loaded` when it cannot be used, and the machine's chip with `No transport`
when a relay cannot be reached without it. Open the links dialog to see why,
or to [answer](#answering-a-transport-plugin). For one plugin or relay the
same kind of toast comes at most once in five minutes.

A remote session has everything a local one has: its status, its attention
toasts, its title and its history. Every monitor you open in a climon2 home
links with the home's relays itself, with no new PIN, and shows the same
remote sessions. Each can control, type into, resize and end a remote
session. When two take control of the same session, the one that took it
last has it. Closing or losing one monitor leaves the others as they were.

### A copy from a remote session

A program in a remote session can copy text as a local one does. The hub
monitor offers it the same way, and its toast starts with the machine's chip,
for example ` yak ` then `Alpha: copied 5 B`. The copy stays with its session on the other
machine: only its size crosses the link, until you press `Ctrl+Y`. The hub
monitor then fetches it over the link and sends it to your terminal's
clipboard. See [Copies](monitor.md#copies). A copy made while the link is
down is not lost: its toast shows when the link is back. If the link drops
while a copy is being fetched, nothing is written and the monitor says
`The copy did not arrive`.

## The links dialog

Press `Ctrl+L` in the monitor to open the links dialog, a box titled `links`
in the middle of the screen. It lists every relay the
monitor remembers, with its name, its state, the release it runs, the address
the monitor dials, and the day it last linked: the home's last link from any monitor, not this one's.
It is checked to within a minute and never moves backwards. Up, Down, the
wheel and a click on a row move the highlight. A strip under the table shows
the highlighted relay's key fingerprint and when it was paired and, while its
link is down, why. A relay reached through a transport plugin has a
[line for that](#a-relays-transport) too.

A row of buttons shows what applies to the highlighted relay. Press the key, or
click the button; Tab moves to the buttons, Left and Right move between them,
and Space or Enter presses one:

| Key | Button | Action |
| --- | --- | --- |
| `P` | Pair | Pair with a new relay, asking its address, [transport](#choosing-a-transport) and PIN, or pair again |
| `E` | Edit | Change its name (this renames it), address and [transport](#choosing-a-transport) |
| `D` | Disconnect | Close its link and stop dialling it |
| `R` | Reconnect | Dial a relay that is disconnected or waiting to dial again: every monitor of the home dials it now |
| `S` | Answer | Open what its transport plugin asks, [when it asks something](#answering-a-transport-plugin) |
| Del | Forget | Forget it, after asking |
| Esc | Close | Close the dialog |

These are commands too: Pair relay, Edit relay, Disconnect relay, Reconnect
relay, Answer transport prompt and Forget relay. Choosing one in the command palette (`Ctrl+P`) opens
the dialog with its button focused, or Pair's form, and changes nothing until
you press the button. The key bindings screen (`Ctrl+B`) lists them under
`Links dialog`, and you can change their keys there.

A click outside the dialog closes it, or cancels the question about forgetting
a relay. An open form stays open. While pairing runs, every key but exit is
ignored, unless a transport plugin [asks you something](#choosing-a-transport).

Disconnect and reconnect act at once. Forgetting asks you to confirm, with
Cancel selected. It closes the relay's link, removes its sessions from the
list, and means the next link needs a new PIN. Every monitor of the home has
the whole dialog. A change you make in one reaches the others within a second,
and each applies it to its own link. A reconnect, from the dialog or the
command, makes every monitor whose link to the relay is down dial it at once;
a monitor that is linked carries on. A new address is dialled at once by every
monitor whose link is down, which gives up a dial to the old address that is
under way; a monitor that is linked keeps its link. If another monitor forgot a relay while
you were editing it, your change is refused with `this relay is no longer
remembered`.

### Choosing a transport

The Pair and Edit forms have a `Transport` field, which names the
[transport plugin](commands.md#transport-plugins) that finds the way to the
relay:

```text
Pair with a relay
Address    [ my-pc.tail1234.ts.net:7222                                  ]
Transport  ‹ tailscale ›
PIN        [ ••••••••                                                    ]

[ Cancel ] [ Pair ]
```

Move to the field with Tab, then press Left or Right to step through `none`
and your installed plugins, or type a letter to go to the next name that
starts with it. You can also click `‹` or `›`.

A plugin that cannot be used is dimmed, with the reason beside it, such as
`devtunnel (not installed)`. You can step past it but not choose it. A relay
that already names such a plugin keeps it until you choose another.

If the plugin gives no address when you pair, climon2 dials the one you typed,
provided it is a host and a port. When that fails too, the form says what was
wrong with the plugin.

If the plugin asks you something while you pair, usually to sign in, the form
says `S answers its question`. Press `S` or click that line to
[answer it](#answering-a-transport-plugin); the pairing then goes on. Esc in
the form gives the pairing up and keeps what you typed.

### A relay's transport

A relay can be reached through a
[transport plugin](commands.md#transport-plugins). The strip under the table
then has a line with the plugin's name, how it is doing and, while the relay
is linked, what the link goes through:

```text
Transport tailscale · Up · linked through 100.101.102.103:7222
Transport tailscale · Retrying: the program it drives is missing or too old
Transport mytunnel · Not loaded: its metadata file is missing · dialling the stored address
```

| State | Meaning |
| --- | --- |
| `Starting` | The plugin runs, and its transport is not up yet |
| `Sign-in needed` | It waits for you to sign in to its provider |
| `Up` | Its transport works |
| `Retrying` | It is not up, and keeps trying |
| `Failed` | It is not up, and has given up |
| `Not loaded` | climon2 did not start it, or stopped it at once |
| `Restarting` | It ended unexpectedly or misbehaved, and climon2 starts it again |

After a colon comes the reason, in climon2's own words. Words in quotes after
`the plugin says` are the plugin's own. A plugin that nothing needs at the
moment, for example because you disconnected its only relay, shows its name
alone.

`linked through` names the address the plugin gave, or `the stored address`
when the plugin gave none and the monitor used the one it remembers. It goes
when the link ends, and is never saved with the pairing. Each monitor runs its
own plugins, so two monitors can show different states.

Some addresses mean something only to the plugin, such as the name of a
tunnel. While that plugin is not loaded, the relay shows `No transport`, and
the strip says what is missing:

```text
needs transport mytunnel: not installed; checking again every minute
```

Install the plugin, or fix what the strip names. The monitor looks again every
minute, or at once when you press `R`, and the link comes back without pairing
again or restarting the monitor. A relay whose address is an ordinary host and
port is dialled there meanwhile, and for it only `R` looks at the plugin
again.

### Answering a transport plugin

A plugin sometimes needs you, usually to sign in to its provider. Nothing
opens by itself and your typing stays in your session. A toast says
`transport tailscale: sign-in needed`, and so does the relay's transport line:

```text
Transport tailscale · Sign-in needed · S answers its question
```

Open the links dialog, highlight the relay and press `S`:

```text
From the transport plugin tailscale, not from climon2:
Sign in to Tailscale at this address to connect this machine to your tailnet.
Open  https://login.tailscale.com/a/1a2b3c4d5e6f

Enter Done  C Copy address  Esc Cancel
```

The first line is climon2's, and the rest is the plugin's. Open the address in
a browser yourself, or press `C` to copy it. When you have signed in, the
box closes by itself and the monitor dials the relay at once. If a plugin does
not say that it is ready, the monitor dials at its next try; press `R` to dial
sooner.

A question takes your answer on one line, shown as dots if the plugin wants it
hidden. Enter sends it, and Esc cancels. If the plugin takes a question back
while you type, the box says so and your text is dropped. If the terminal is
too small to show the first line and some of the plugin's words, it asks you
to enlarge the terminal.

Only answer a question you expect: climon2 names the plugin that asks but
cannot check what it says.

### When the monitor cannot read its pairings

Every monitor looks at the home's pairings four times a second, and again at
once after a change of its own. If a look fails, the monitor keeps what it last
read: no link ends because of it, and a pairing file that vanishes is acted on
only when the next look confirms it. A file that is damaged, with contents
climon2 cannot read, shows a notice at once in the links dialog and the top
row. A file that cannot be opened or read, for example because another
program holds it, shows the notice after five seconds. The notice names the
file and the error, and goes at the first good look. On Windows climon2
retries a refused open, read or replace for one second before it gives up.
While the file cannot be read, every `c2 monitor` command that needs it exits
125 and names the file, and the relay refuses to start. The notice is not a
link state: it never appears in `c2 monitor list`.

A link's own record-keeping never costs it the link: if the monitor or the
relay cannot save the time of a link, it logs that and carries on. A change
you ask for fails with the error instead.

## The `c2 monitor` commands

The same actions are commands, for when no monitor is running. Each verb has a
one-letter shortcut.

| Command | Shortcut | What it does |
| --- | --- | --- |
| `c2 monitor pair <host:port> [--name <name>] [--transport <name>\|none]` | `c2 m p [-n <name>] [-t <name>\|none]` | Pair with a relay |
| `c2 monitor pair <relay>` | `c2 m p` | Pair again with a remembered relay |
| `c2 monitor list [--json]` | `c2 m l [-j]` | List remembered relays |
| `c2 monitor edit <relay> [--name <name>] [--address <host:port>]` | `c2 m e [-n <name>] [-a <host:port>]` | Rename or move a relay |
| `c2 monitor disconnect <relay>` | `c2 m d` | Stop linking with a relay |
| `c2 monitor reconnect <relay>` | `c2 m r` | Link with it again, and have every monitor waiting to dial it dial now |
| `c2 monitor forget <relay>` | `c2 m f` | Forget a relay, asking nothing |

A `<relay>` is a name or an address the monitor remembers. Edit needs at
least one of `--name` (`-n`) and
`--address` (`-a`). Apart from `pair`, none of them dials: each changes what the
home remembers, and every running monitor notices within a second. Each prints
nothing and exits 0 on success, and exits 125 with a reason otherwise.

### What `list` shows

`c2 monitor list` prints a table with the columns NAME, MONITOR, STATE,
VERSION, ADDRESS, TRANSPORT, LAST LINKED and FINGERPRINT. Every monitor of the home links
on its own, so `list` gives one row for each running monitor and each relay,
and never merges them: when two monitors disagree, you see both. MONITOR is
the monitor's process ID, which you can take to `ps` or Task Manager. STATE
is what that monitor's links dialog shows, VERSION the release the relay
named while linked. TRANSPORT is the name of the
[transport plugin](commands.md#transport-plugins) the relay is reached
through, or `-`. Every row repeats the relay's name, address, transport,
last-linked day and fingerprint. Relays come oldest pairing first, and a relay's rows go
by process ID.

Some rows have `-` under MONITOR:

- A relay you disconnected, or that forgot this home, has one row, with
  STATE `Disconnected` or `Pair again`, as the links dialog shows it. A
  relay that is both shows `Disconnected`.
- With no monitor running, each relay has one row, with `-` for its state
  and release.
- A running monitor whose status file is damaged or unreadable shows `-`
  for its state too, and the CLI log says which file. If the folder of
  status files can't be read at all, the CLI log names the folder and each
  relay has one such row.

A running monitor that has not written its status file for more than 15
seconds, because it hangs or is suspended, shows `Not responding`. A monitor
of another climon2 build shows `-` for its state, however long ago it wrote
its file. `list` only reads: it
changes and deletes nothing, so it is always safe to run.

With `--json` (`-j`) it prints one line of JSON: a list of relays, each with its
name, address, `transport` (or `null`), last-linked and pairing times in seconds since the Unix epoch,
fingerprint, the `state` and `why` the home remembers (or `null`), and a
`monitors` list. Each entry of `monitors` has:

- `pid`, and `instance`, the monitor's instance ID, which the relay's log
  names;
- `state`, `version` and `why`;
- `transport_state` and `transport_why`, the
  [state and reason](#a-relays-transport) of that monitor's own process of the
  plugin;
- `linked_through`, while linked through a plugin: a `<host>:<port>`, or
  `the stored address`.

Anything not known is `null`. `list` starts no plugin, so with no monitor
running it gives a transport's name and no state. A monitor writes a change
of a plugin's state within about a second.

## `--force` and the home owner

A climon2 home belongs to one computer, and the monitor and relay refuse a home
that another computer owns. [One climon2 home, one computer](commands.md#one-climon2-home-one-computer)
explains why. To watch another machine's sessions, give each machine its own
home and link them, as this page describes. To run a command in a home you do
not own anyway, put `--force` before the verb: `c2 monitor --force pair
buildbox:7222`, or `c2 relay --force`. It runs without claiming the home and
warns you who owns it.

## When a link is lost

While a relay's link is down, each of its rows says why in place of its status,
and the strip under the [sessions list](monitor.md#the-sessions-list) names the relay, the reason and what happens next:

| Label | Why | What the monitor does |
| --- | --- | --- |
| `Link lost` | The connection dropped, the relay stopped or restarted for an upgrade, or a dial failed. | Redials, waiting longer each time |
| `On hold` | The relay's user cut the link, or a monitor of another climon2 home has the relay. | Tries again every minute |
| `Relay full` | The relay is already linked with 8 monitors of this climon2 home. The reason says to see `c2 monitor list`, which lists them. | Tries again every minute |
| `Upgrade` | The two ends share no link revision. | Tries every minute, until one machine upgrades |
| `Disconnected` | You disconnected it, it forgot this monitor, or you forgot it. Or it needs a transport plugin that is not loaded. | Does not dial it, but looks for a missing plugin every minute |
| `Dialling` | A dial is under way, or the monitor has not yet tried: it has just started, or you reconnected the relay. | Dials now, and says how it went |

A session keeps running on its own machine when its link is lost. While the
link is down you can read its history, which is read-only, and the monitor
connects to the session again when the link returns. Anything you typed while
the link was down is not sent. A copy the session made meanwhile is still
there, and is announced when the link returns. A relay
whose transport plugin is not loaded may show `No transport` in the links
dialog; [A relay's transport](#a-relays-transport) says what to do. A relay
that no longer remembers your monitor shows `Pair again`: pair with it again.
The first monitor the relay answers with "not paired" marks the relay in the
home's store. Within a second every monitor of the home shows `Pair again`,
and none dials the relay, nor does a monitor you start later. A monitor whose
link is still up keeps that link until the relay closes it, and meanwhile the
relay's sessions stay listed and usable over it. One new pairing clears the
mark for all of them.

## Limits

- A relay is linked with one climon2 home at a time, and with at most 8 of
  its monitors. Every monitor of the home links by itself.
- A relay remembers up to 64 hub monitors and offers up to 128 sessions.
- A remote session counts against the monitor's own limits like a local one.
  The hub monitor fetches no copy larger than its own
  `monitor.limits.payload.clipboard_kib`, whatever the session holds (see
  [Copies](monitor.md#copies)).
- Each machine governs its own resources: neither end tells the other its
  limits. The relay's are in `relay.limits` (see
  [configuration](configuration.md#the-relay)), one budget that every
  linked monitor of the home shares. A session the relay has no room for
  shows `Awaiting resources` in the monitor that asked, and its reason says
  to see `c2 monitor list`, which lists the monitors sharing the budget.

## Security

Links are built to be safe on a network you do not trust, within limits. Read
these before you rely on them.

- **What is defended.** Someone on the network path can read nothing, change
  nothing and replay nothing, and every connection uses fresh keys. A
  recording of the network cannot be decrypted later, even with a quantum
  computer. Anyone on the path counts, including an SSH or Tailscale service
  and its operator. A stranger who finds the relay's port learns nothing from
  it and cannot cut an existing link, but can use up an invitation.
- **Traffic analysis is not defended.** Someone watching the network can still
  see that a link exists, when it carries data, how much, and when you type.
- **An administrator is outside the threat model.** A person with administrator
  or root access to either machine can read your sessions, keys and
  memory. climon2 does not try to stop them.
- **A quantum computer is defended against in one way only.** The promise
  above covers a recording that is decrypted later. Someone who has a quantum
  computer at the time could still impersonate either end, or tell from a
  recording which machines link. Pairing is not covered: from a recording of
  a pairing, someone who later has a quantum computer learns the names and
  public keys it exchanged.
- **The cryptographic code is unaudited.** The code that authenticates and
  encrypts a link is climon2's own, built on libraries pinned to exact
  versions. Neither that code nor the library that defends against a quantum
  computer has had a formal audit, and the way the two are combined has no
  published security analysis. This is an accepted risk, recorded with the
  tests that guard it in the
  [crate's README](../../../crates/climon2-link/README.md#cryptography).
- **`links/` holds secrets.** The `links/` folder of the climon2 home holds each
  end's private key and its remembered pairings, in plain owner-only files.
  Anyone who can read them can impersonate that end until the other end
  forgets it. There is no keychain or passphrase. Keep it out of backups and
  shares you do not control, and never post its contents.
- **Copying a home clones its keys.** A copy of a climon2 home, or of its
  `links/` folder, is another copy of the same identity: both copies can link
  as the same relay or hub monitor, and neither end can tell them apart. Do not
  copy a home to a second machine to give it links. Pair that machine instead.
  If a home was copied or its disk was lost, forget it on the other end,
  with `f` on the relay or `c2 monitor forget` on the hub monitor, and pair
  again.
- **A stolen PIN is a full compromise within its window.** It works once and
  expires in five minutes, and the relay shows who paired, so you can cut the
  link and forget them.
- **A compromised relay may lie about its own sessions only.** The hub
  monitor treats everything a relay sends as hostile input and bounds it.
  A compromised hub monitor can run commands as the relay's user until the
  relay forgets it.

The [specifications](../behaviour/monitor-link/README.md#promises-to-the-reader)
state the same promises. These points are items 12 and 19 to 22 of the
[threat model](https://github.com/jackgeek/climon2/issues/192).

## On Windows

The relay and the hub monitor work on Windows as described above. Windows
Terminal and the VS Code integrated terminal on Windows 11 (build 26100 or
newer) are qualified for both, as for the rest of climon2
([Windows host and shell qualification](../windows/qualification.md#monitor-link-scenarios)).

**The firewall.** A relay that listens on loopback, its default, needs no
rule. On any other address Windows Defender Firewall may block it, and the
relay says so beside its address. climon2 changes no rule. An administrator
adds one rule for the relay's port, which covers every version, here 7222
on a private network:

```powershell
New-NetFirewallRule -DisplayName "climon2 relay" -Direction Inbound -Action Allow -Protocol TCP -LocalPort 7222 -Profile Private
```

A network Windows treats as public needs `-Profile Public` too. If Windows
asked about `climon2-relay.exe` before the rule was added, the Block rules
that prompt left override it; remove them:

```powershell
Get-NetFirewallApplicationFilter | Where-Object { $_.Program -like '*\climon2-relay.exe' } | Get-NetFirewallRule | Where-Object Action -eq Block | Remove-NetFirewallRule
```

**Roaming profiles.** `links\` is in climon2's home, inside your profile. A
roaming profile copies it to the profile server at each sign-out, keys and
all, as a copy of the home would; see [Security](#security).

**Statuses.** Windows has no signals, so the relay never ends with 143. It
ends with 0 when stopped from its menu, 130 on Ctrl+C or Ctrl+Break, and
129 when its console closes, or at sign-out or shutdown, after sending each
link's Close. A usage error is 2 and any other start failure 125, as
elsewhere.

**Upgrades.** Windows cannot replace a running program, so a relay restarting
for an upgrade starts the new version's relay in the same console, hands it
its port and its home, and waits for it; the port never closes. Each upgrade
leaves one more waiting relay in the console, which ends with the new one.

