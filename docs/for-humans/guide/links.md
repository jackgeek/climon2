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
| `s` | Stop the relay |

By default the relay listens on `127.0.0.1:7222`, which only that machine can
reach. To let other machines connect, choose an address they can reach, with
`--listen <ip>:<port>` or the `relay.listen` setting (see
[configuration](configuration.md#the-relay)). The flag wins. The address must
be an IP address and a port, never a host name. The relay checks the climon2
home as the other commands do, so it takes `--force` too (see
[`--force` and the home owner](#--force-and-the-home-owner)).

Only one hub monitor is linked to a relay at a time. A relay remembers up to 64
hub monitors, and offers up to 128 sessions.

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

The PIN works once, for five minutes, and survives two wrong tries: the third
failed try uses it up. Press `p` again for a new one, or Esc to cancel it. On the
hub monitor, from any terminal, run:

```sh
c2 monitor pair buildbox.lan:7222
```

`pair` can be shortened to `p`, and `--name` chooses the name the monitor
will know the relay by. It asks `PIN: ` (the PIN may also arrive on standard
input), and a PIN is eight digits, hyphens and spaces ignored. On success it
prints one line with the relay's name and its key fingerprint. Compare that
fingerprint with the one the relay's `f` box lists for this hub monitor if you
want to be sure you paired with the machine you meant. The PIN is never part
of a command line, so it stays out of your shell history.

Without `--name`, the relay is called by the host name it suggests; if another
relay already has that name, the monitor adds a number, such as `buildbox-2`.

Pairing the same relay again (for a relay that forgot this monitor, which shows
`Pair again`) needs only the name or address: `c2 monitor pair buildbox`.

## What the monitor shows

Once the hub monitor is running, `c2 monitor` dials every relay it remembers.
It does this itself, so you only start the relay. While it remembers at least
one relay, the session list gains a **machine column** between status and
title: `local` for this machine, otherwise the relay's name. Search matches
it, so typing `build` finds the sessions of `buildbox`. Press Enter on a remote
row to control that session, and Del to end it, as for a local one. The
[session list](monitor.md#the-session-list) has the keys.

A remote session has everything a local one has: its status, its attention
toasts, its title and its history. Only one hub monitor in each climon2 home
holds the links. If you open a second monitor in the same home, it shows local
sessions only until the first one exits, and says so.

### A copy from a remote session

A program in a remote session can copy text as a local one does. The hub
monitor offers it the same way, and its toast names the machine, for example
`Alpha on yak: copied 5 B`. Press the escape prefix then `c` to send it to your
terminal's clipboard. See [Copies](monitor.md#copies). A copy made while the
link is down is lost.

## The links dialog

Press the escape prefix then `l` in the monitor to open the links dialog, a box
titled `Links`, over a session or the session list. It lists every relay the
monitor remembers, with its name, its state, the release it runs, the address
the monitor dials, and the day it last linked. Up and Down move the
highlight. A strip under the table shows the highlighted relay's key
fingerprint and when it was paired and, while its link is down, why.

A key bar lists what applies to the highlighted relay:

| Key | Action |
| --- | --- |
| `p` | Pair with a new relay, asking its address and PIN, or pair again |
| `d` | Disconnect it: close its link and stop dialling it |
| `r` | Reconnect a disconnected relay, and dial it now |
| `e` | Edit: change its name and address (this renames it) |
| Del | Forget it, after asking |
| Esc | Close the dialog |

Disconnect and reconnect act at once. Forgetting asks you to confirm, with
Cancel selected. It closes the relay's link, removes its sessions from the
list, and means the next link needs a new PIN. When another monitor holds the
home's links, the dialog lists the relays read-only and says so, with every
action off, because only the holding monitor may change them. The escape prefix
then `?` lists every monitor key, the dialog's too.

## The `c2 monitor` commands

The same actions are commands, for when no monitor is running. Each verb has a
one-letter shortcut.

| Command | Shortcut | What it does |
| --- | --- | --- |
| `c2 monitor pair <host:port> [--name <name>]` | `c2 m p` | Pair with a relay |
| `c2 monitor pair <relay>` | `c2 m p` | Pair again with a remembered relay |
| `c2 monitor list [--json]` | `c2 m l` | List remembered relays |
| `c2 monitor edit <relay> [--name <name>] [--address <host:port>]` | `c2 m e` | Rename or move a relay |
| `c2 monitor disconnect <relay>` | `c2 m d` | Stop linking with a relay |
| `c2 monitor reconnect <relay>` | `c2 m r` | Link with it again |
| `c2 monitor forget <relay>` | `c2 m f` | Forget a relay, asking nothing |

A `<relay>` is a name or an address the monitor remembers. `list` prints a
table of name, state, release, address, last-linked day and key fingerprint,
or one line of JSON with `--json`. Edit needs at least one of `--name` and
`--address`. Apart from `pair`, none of them dials: each changes what the
monitor remembers, and a running monitor notices within a moment. Each prints
nothing and exits 0 on success, and exits 125 with a reason otherwise.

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
and the status strip names the relay, the reason and what happens next:

| Label | Why | What the monitor does |
| --- | --- | --- |
| `Link lost` | The connection dropped, the relay stopped or restarted for an upgrade, or a dial failed. | Redials, waiting longer each time |
| `On hold` | The relay's user cut the link, or another hub monitor has the relay. | Tries again every minute |
| `Upgrade` | The two ends share no link revision. | Tries every minute, until one machine upgrades |
| `Disconnected` | You disconnected it, it forgot this monitor, or you forgot it. | Does not dial it |
| `Dialling` | You asked for a dial and it is under way. | Dials now |

A session keeps running on its own machine when its link is lost. While the
link is down you can read its history, which is read-only, and the monitor
connects to the session again when the link returns. Anything you typed while
the link was down is not sent, and neither is a copy the session made. A relay
that no longer remembers your monitor shows `Pair again`: pair with it again.

## Limits

- One hub monitor is linked to a relay at a time, and one monitor per climon2
  home holds the links.
- A relay remembers up to 64 hub monitors and offers up to 128 sessions.
- A remote session counts against the monitor's own limits like a local one,
  and a copy over 64 KiB is not offered.
- Each machine governs its own resources: neither end tells the other its
  limits. The relay's are in `relay.limits` (see
  [configuration](configuration.md#the-relay)).

## Security

Links are built to be safe on a network you do not trust, within limits. Read
these before you rely on them.

- **What is defended.** Someone on the network path can read nothing, change
  nothing and replay nothing, and every connection uses fresh keys. Anyone on
  the path counts, including an SSH or Tailscale service and its operator. A
  stranger who finds the relay's port learns nothing from it and cannot cut an
  existing link, but can use up an invitation.
- **Traffic analysis is not defended.** Someone watching the network can still
  see that a link exists, when it carries data, how much, and when you type.
- **An administrator is outside the threat model.** A person with administrator
  or root access to either machine can read your sessions, keys and
  memory. climon2 does not try to stop them.
- **The cryptographic crates are pinned and unaudited.** climon2 uses
  published constructions, but the library it builds the handshake on, `snow`,
  has had no formal audit and is pinned to one version. This is an accepted
  risk, recorded with the tests that guard it in the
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
state the same promises.

## On Windows

The relay and the hub monitor are built for Windows and work as described above,
with the firewall warning. What is not built there yet is the relay's restart
for an upgrade.

TODO ([#551](https://github.com/jackgeek/climon2/issues/551)): describe the
Windows relay's upgrade restart when it is built.

TODO ([#553](https://github.com/jackgeek/climon2/issues/553)): say which
Windows terminals and releases are qualified for links once Stack W ends.
