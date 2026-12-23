# Web monitor acceptance: commands, settings and notifications

The scenarios that show how `c2 web` is started, asked about, upgraded and
stopped, how its settings are read, how
[notifications](../../../../GLOSSARY.md#web-monitor) are sent, and what is
measured. The [acceptance criteria](acceptance.md) define the columns, the
layers, the decision keys and the test tools.

## Commands and settings

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WCMD-01 | Run each verb and its shortcut, with good and bad usage. | Each does what the command table says. Exit codes are 0, 2 for bad usage and 125 for a climon2 error. | C1, C7 | Web |
| WCMD-02 | Run `c2 web status`, with and without `-j`, with the web monitor running, not running, killed outright with its state file left behind, and with a state file that cannot be read. | It exits 0, 1, 1 and 125. The text and the JSON give the same facts, with the process, port, addresses, transport, notifications and the two counts. A refused push host is named with the setting that allows it. | PS5, C7, C11-13, K13, M40 | Web |
| WCMD-03 | Run `c2 web pair` with none, one and several public addresses, with `--address`, with no web monitor, with no terminal, in a terminal too small for its dialog, and end it with Ctrl+C and by expiry. | It chooses or asks as decided, draws a QR code only for a public address, and shows the check number and the address the browser used beside an Approve and a Cancel button, with the browser's suggested name, which can be changed. A click presses a button; so does Enter on the chosen one, which Tab and the arrow keys move and which is Cancel at the start. Escape cancels. A terminal too small to show the address, the check number and both buttons whole says so in the dialog's place, and no key or click approves there; enlarged, it shows the dialog with Cancel chosen. The terminal is as it was once the command ends. The failures exit 125 with their reasons, and Ctrl+C exits 130 and leaves no code behind. `c2 web` itself draws no QR code. | C8-10 | Web |
| WCMD-04 | List, rename, mute and revoke with the web monitor running and stopped. Use a shared name, a browser ID and a passkey's ID. Try to turn notifications on. | All work in both cases, and a running web monitor acts on the change before the command returns. A shared name is refused with the IDs. `edit` needs an option and can only turn notifications off. Nothing asks for confirmation. | C2-5, N23 | Web |
| WCMD-05 | Stop the web monitor from answering, without ending it. Run `c2 web revoke --all` while it controls an ordinary session and a kept one. Then revoke one browser in the same state. | The files are gone first. At 5 seconds on the test's clock the process is killed and the command says so, and that a session it controlled may have ended. No browser is left connected. The kept session runs on. Revoking one browser kills nothing, exits 125 and suggests `--all`. | C14-16, P16 | Web |
| WCMD-06 | Run `c2 web revoke --all` and one revocation from a newer `c2` against an older web monitor. Run its other commands. | Both revocations work and the web monitor is not killed. The other commands are refused, naming the version that runs. | W12 | Web |
| WCMD-07 | Open the command socket as another OS user, from a browser, and as the user with an unknown message. | The other user and the browser cannot reach it. The unknown message closes that connection only. | W12 | Contract, Web |
| WCMD-07-W | Open the command socket as a second account, from a browser, and as the user with an unknown message. Read the owner and the access list of the socket and of the runtime directory. Change the directory's access list, then start `c2 web`. | The runtime directory carries exactly the private descriptor and the socket has its access list, so the second account and the browser cannot reach it. The web monitor checks no peer, because Windows reports none. A changed directory is refused and left as it was. The unknown message closes that connection only. | W12, WN | Contract, Web |
| WCMD-08 | Set each `web` setting to each end of its range, one past it, the wrong type and a wrong form. Put a mistake in another table. Start `c2 web` and `c2 exec`. | Each end is accepted, and each mistake stops both commands with the config registry's message. A mistake in any table stops `c2 web`. Left out, each setting has its default. | C17, C22, C24 | Contract, Web |
| WCMD-09 | Override the port, the addresses and the transport by flag. Have a plugin stand-in report an address. | The flag replaces its setting for that run. Nothing is written to `config.toml`. The reported address is served for that run only. | C6, C18 | Web |
| WCMD-10 | Set the shared settings: the prefix, the take-control key, the key mode, key hints and the clipboard limit. Set other `tui` settings. | The web view follows the shared ones. The other `tui` settings change nothing in it. | C23-24, CL19 | Web, Page |

## Lifetime and upgrades

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WLIFE-01 | Start two web monitors in one home, with the same port and with different ports, and two in two homes. | The second in a home fails with the climon2 error code, naming the first's process and port, and changes nothing. The two homes do not affect each other. | PS2-3 | Web |
| WLIFE-02 | Stop it with Ctrl+C and with each signal the decision names while it controls sessions, with web views connected. | It leaves its sessions by the monitor's rules and closes every web view with 4002. | PS4, PS7, L24 | Web |
| WLIFE-02-W | Stop it with a Ctrl+C event, with a Ctrl+Break event and by closing its console, while it controls sessions, with web views connected. | It leaves its sessions by the monitor's rules and closes every web view with 4002 before Windows ends it. Its status is 130 after Ctrl+C or Ctrl+Break and 129 after the closed console. No stop gives 143. | PS4, PS7, L24, WN | Web |
| WLIFE-03 | Install a new version while a web view shows a session, and while nobody is connected. | The process restarts in place, with the same lock and the port never closed. Web views close with 4001, return and reload. Sessions were yielded at once, and one is retaken when shown if nobody controlled it since. No remembered control is written to disk. | PS9, PS13, Y9, L24 | Web, Page |
| WLIFE-03-W | Install a new version while a web view shows a session, and while nobody is connected. Connect while it restarts, and start a second `c2 web` in the home. Then run `c2 web status` and `c2 web revoke --all`. | The web monitor starts the new version in the same console and waits for it, handing on its listeners and its home lock. The port never closes: the connection made meanwhile is accepted, and the second `c2 web` fails. Web views close with 4001, return and reload. Sessions were yielded at once, and one is retaken when shown if nobody controlled it since. No remembered control is written to disk. The state file names the new process, both commands act on that one, and the waiting process ends with it. | PS9, PS13, Y9, L24, WN | Web |
| WLIFE-04 | Before an upgrade change `web.port` and other settings, with flags in use. | The restarted web monitor has the new settings with the same flags over them, and the port it had. A start by hand uses the new port. | C26 | Web |
| WLIFE-05 | Upgrade with an invalid `config.toml`, then correct the file. | The old web monitor prints the error and keeps serving its web views. Once the file is valid it restarts. | C27 | Web |

## Notifications

A **subscription** is what a paired browser gives the web monitor so that it
can be sent notifications. The push service stand-in receives and decrypts
them with its own code. In a browser the test delivers the decrypted message
to the page's worker itself, because no scenario contacts a real push service.

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WPUSH-01 | Pair browsers and raise events with notifications never turned on. Turn them on in one. Turn the serving machine's setting off. | Before the first is turned on the web monitor contacts nothing outside the machine and has no key for sending. Then one test notification goes out. Only the browser itself can turn them on, over its signed-in connection. With the setting off nothing is sent or offered. | N4, N14, N21, N29, N33, C19 | Web |
| WPUSH-02 | Receive an attention, a success and a failure from a named, an unnamed and a remote session, with long names, control and direction-changing characters, and names hidden. | The stand-in can decrypt each with the subscription's keys. All are the same size. The text is the agreed label and status, cleaned and cut, or the fixed words. Nothing outside the encrypted part tells sessions apart, and the push service is asked to hold it for at most an hour. | N3, N8-11, N31, K2, C20 | Web |
| WPUSH-03 | Give subscriptions at each known push host, a name that only resembles one, a host over plain HTTP, a loopback and a private address, and a host listed in the setting. Have the stand-in answer with a redirect. Remove the listed host later. | Only known and listed hosts are accepted, by the exact rule, over HTTPS. Any other is refused when turned on, with nothing stored or sent. The web view learns only that it did not work, and the serving machine names the host. A redirect is not followed. A host no longer known is kept, marked `not working` and sent nothing. | N30, K7, K10-16, C17 | Contract, Web |
| WPUSH-04 | Raise events with the browser's own web view visible, with another focused, and with none in front. Vary `web.notifications.hold_seconds`. Dismiss the toast or view the session within the hold. Lose the connection of the one in front. | Never to a browser with a visible web view. Held for the set time on the test's clock while any is focused, and dropped if dismissed or viewed meanwhile. Sent at once when none is in front. | N16-20 | Web |
| WPUSH-05 | Raise six events in a minute, and more. Repeat attention in one session without viewing it. Pair a browser meanwhile. | Five go out, then one that says more occurred and opens the sessions list, then none in that minute. Attention is not repeated until viewed. Outcomes are always sent. A pairing, the expiry warning and the test are never held back. | M33-35 | Web |
| WPUSH-06 | Have the stand-in be unreachable, ask to wait, be slow, and say that the subscription is gone. Keep ten sends waiting. | Two retries, after 5 and 30 seconds, only in the first two cases, and none once the event was viewed. Each send has 10 seconds and at most four run at once. A subscription that is gone is deleted and made again when that browser next opens. | N32, M36 | Web |
| WPUSH-07 | Revoke a subscribed browser, let one expire, forget one, and revoke all, with the web monitor running and stopped. Stop serving the address one was paired at. | Nothing more is sent to any of them, and their subscriptions are deleted. "Revoke all" also deletes the sending key. A browser whose address is not served is sent nothing, and nothing is kept for later. | N22, N24, N29 | Web |
| WPUSH-08 | Let a pairing approach its end. | One warning three days before, and no second. | N13 | Web |
| WPUSH-09 | Tap a notification with the page closed, open on another session, with the session gone, and with the pairing revoked. Make up a notification. | The tap opens or focuses the web view and goes to that session, by a number that means nothing to anybody else. A session that is gone gives the sessions list. The revoked browser gets the pairing page. The made-up one opens the web view and gains nothing. | N6, N26-27 | Web, Page |
| WPUSH-10 | Turn notifications on and off in a browser that needs a worker, and deliver two messages for one session. | The worker is registered only while they are on, controls no page, shows exactly what it was given, asks to replace the session's older one, and keeps nothing. | N5, N28, N34, A23-25, K1-2 | Page |
| WPUSH-11 | Start with notifications on in two browsers and an extra host listed. | The start text says how many browsers have them on, which companies will be contacted, and each listed host. | N33, K16 | Web |

## Measurements

Memory has a limit and can fail. Speed has none yet: the numbers are recorded
for each release so that a target can be chosen from them.

| ID | Setup and action | Required observable result | Decisions | Layers |
|---|---|---|---|---|
| WMEAS-01 | Connect 16 web views, each on a busy session with full history, at the default limits. | The process stays inside `memory.total_bytes` and the overhead the monitor's own measurements allow, and three web views leave room for the monitor's measured number of sessions. | M3-4, M7, EV8 | Measure |
| WMEAS-02 | Type in one web view, alone and with another session writing without end in a second. | The time from key press to the changed cell is recorded for both, with the browser, machine and number of samples. | EV8 | Measure |
| WMEAS-03 | Load the page and show a session with full history. | The size sent and the time until the session is painted are recorded. | EV8 | Measure |
