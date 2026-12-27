# The web monitor

`c2 web`, or `c2 w`, runs the
[web monitor](../../../GLOSSARY.md#web-monitor): the program that will show
your sessions in your own browsers. It is still being built. Today it starts,
listens, serves its page, [pairs a browser](#pairing-a-browser), lets a
paired browser sign in and stops. [Its page](#using-its-page) shows your
sessions in part.

This page follows one run: starting the web monitor, reading its addresses,
pairing and revoking a browser, and stopping it. Then come its page, the
commands that ask a running web monitor something, and the files it keeps.
Every command form and option is listed in [Commands](commands.md).

## Starting it

```text
$ c2 web
2026-12-22 14:03:05 c2 web: listening on 127.0.0.1:7280 and [::1]:7280. Press Ctrl+C to stop.
2026-12-22 14:03:05 c2 web:   http://localhost:7280
2026-12-22 14:03:05 c2 web:       The web monitor cannot tell what forwards to this port: whatever does is served as localhost, and only a paired browser gets in.
2026-12-22 14:03:05 c2 web: Stop the transport when you stop the web monitor, and take particular care on a machine other people can log in to.
```

It runs in the foreground, with or without a terminal, until
[something stops it](#stopping-it). Nothing but this command starts a web
monitor: `c2 web pair` talks to the one that is running and never starts one.
`--force` is described under
[One climon2 home, one computer](commands.md#one-climon2-home-one-computer).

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
  [`c2 config`](commands.md#a-file-with-mistakes) shows for it.

## Addresses and transports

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

## Pairing a browser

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

### Approving it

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
  in Settings or as [Removing a passkey](#removing-a-passkey) says. Revoking the browser that a
  passkey paired does not remove the passkey.
- **Removing a passkey here does not delete it from your device.** The
  device may still offer it. The web monitor refuses it.
- Passkeys are tried with Chromium's simulated device alone. Firefox and
  Safari were not tried with a passkey of their own.

The [threat model](../threat-model.md#how-a-browser-is-paired) says what a
passkey promises and what it does not.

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

## Revoking a browser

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

### What the terminal says

The terminal of `c2 web` prints one line for each browser and each passkey
that is revoked, wherever that was done, and every connected web view shows
the same words. The line names the browser or the passkey, and the place:
`on this machine` for `c2 web revoke`, or the paired browser whose web view
did it.

```text
2026-12-22 14:09:12 c2 web: revoked "Tablet" (c04d7e12) at http://localhost:7280, on this machine
2026-12-22 14:10:30 c2 web: revoked "Laptop" (0d3e77c4) at https://web.example.com, in "Phone" (5f2c91ab)
2026-12-22 14:11:02 c2 web: passkey removed: "Phone's key" (1fe5bd18), in "Phone" (5f2c91ab)
```

A browser that was paired at several addresses has a line for each. When
[`c2 web revoke --all`](#revoking-everything) shuts out several browsers and
passkeys at once, one line says how many:

```text
2026-12-22 14:12:47 c2 web: revoked all on this machine. Paired browsers: 2. Passkeys: 1.
```

When only one was left, it is named as for a single revocation. With none
left there is no line.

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

## Stopping it

Press Ctrl+C in the terminal of `c2 web`. It exits with 130. Its last line
names the log of this run, which says more, such as what stopped it:

```text
^C2026-12-22 14:20:41 c2 web: stopped; the log is /home/me/.climon2/logs/general/web-20261222T140305Z-41873.log
```

[Its log](#its-log) says what the file holds. When the log could not be
opened, the last line is `stopped; this run has no log`.

A termination signal ends it with 143, and closing its terminal with 129.

On Windows Ctrl+Break stops the web monitor as Ctrl+C does, and closing its
console window, signing out and shutting down stop it too. While you select
text in the console window, Windows holds back what `c2 web` prints there;
the web monitor keeps serving.

### Restarting into a new version

When you install a new version, a running web monitor restarts into it by
itself, in the same terminal and with the same flags. It reads
`config.toml` again then, but keeps the port it has: a changed `web.port`
waits until you start `c2 web` yourself. If the file has a mistake at that
moment, the web monitor does not restart. It says what is wrong, keeps
serving with the settings it has, and restarts once the file is correct:

```text
2026-12-25 09:12:44 c2 web: not restarting into climon2 1.5.0 yet: config.toml is invalid: web.pairing_days must be an integer from 1 to 365. The web monitor keeps serving as it is, and restarts once that is corrected.
```

A mistake that only the new version finds stops the web monitor. Its
terminal says why.

## Using its page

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

## Whether it runs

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

## Listing and renaming browsers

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

## What it keeps

The web monitor keeps a folder named `web` in the climon2 home, which only
your user can read. The folder holds a lock file and, while a web monitor runs,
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

On Windows all these files are open to you alone by their owner and access
list, instead of a file mode.

### Its log

Each run has its own file, whose name starts with `web-`, in
the folder `logs/general` of the climon2 home. It says when the web monitor
started, with which settings as they were for that run, and when and why it
stopped. It also records
each pairing that was started, each wrong code, and how each pairing ended,
naming a browser that was paired, and each pairing that ended because
its browser was not used. It never holds a pairing code or a check
number.
[Diagnostics](terminals.md#diagnostics) says how long logs are kept. If the log is full or
cannot be written, the terminal says so once and the web monitor keeps
running. The [last line](#stopping-it) names the file then too, because it
holds what was recorded before.
