# Web monitor acceptance criteria

**Status: agreed specification for
[Define the automated acceptance criteria for the web monitor, with adversarial evidence](https://github.com/jackgeek/climon2/issues/1145),
not executed acceptance evidence.** No release contains a web monitor and
nothing here is implemented. The rules on this page were agreed on
2026-12-17. The developer confirms the scenario rows in the pull request that
adds them.

This document says what automated evidence shows that the
[web monitor](../../../../GLOSSARY.md#web-monitor) meets the decisions
recorded on
[Chart the web monitor specification](https://github.com/jackgeek/climon2/issues/229).
The scenarios are in four documents beside it, listed in the
[folder's README](README.md#contents).

Rows say what is defended and what must be seen. They never say how an attack
is carried out, because this repository is public.

## Evidence policy

The [monitor's evidence policy](../monitor/acceptance.md#evidence-policy)
applies: stable scenario IDs, cumulative layers, tests that fail when the
promised behaviour is absent, independently written expectations, and test
hooks that never ship. The Contract, Measure and Docs layers keep their
meaning. Contract here covers the monitor library, the web monitor's own code
and the page's logic, each without a process or a browser. The web monitor
adds two layers.

| Layer | Required meaning |
|---|---|
| Web | The packaged web monitor, started by `c2 web`, with real session daemons behind it, driven over HTTP and [WebSocket](../../protocol/TERMS.md#websocket) by a test program. No browser is involved. |
| Page | A real browser showing the page that the packaged web monitor serves, with real session daemons behind it. |

**Who gets in, what is limited and what is recorded is always proven at
Web**, so it never rests on the page behaving well. What the user sees is
proven at Page. Expected terminal cells are written by hand and compared with
what the page draws, never with xterm.js's own buffer.

### Browsers

[Playwright](https://playwright.dev/) starts and drives the browsers, at one
pinned version with the browsers that version names.

| Layer column | Browsers |
|---|---|
| `Page` | Chromium, headless |
| `Page, all` | Chromium, Firefox and WebKit, headless |

Playwright's Firefox and WebKit are its own builds. WebKit is the engine of
Safari, not Safari itself; [Limits](#limits) says what that leaves out. Edge
shares Chromium's engine and has no run of its own. Simulated passkeys and a
frozen page exist only in Chromium, so the rows that need them run there
only.

Page tests are written in TypeScript and run on Node, at a pinned version.
Everything else is Rust. Nothing needs Node to build or run climon2. The page
itself is built by Bun
([ADR 0021](../../../adr/0021-web-view-runs-only-its-own-code-and-xterm-js.md)).
[Page tests](../../development.md#page-tests) says how to run them.
Page tests start the packaged programs through their public commands, and use
the same stand-ins as the Web layer.

### Time

Every duration is proven exactly, as a pair of checks: just short of the
bound nothing has happened, and at the bound it has.

- **The page's clock** is moved from outside by Playwright, so the page under
  test is the one that ships. It has no test build and no hook.
- **The web monitor's clock** is moved by a hook built only into test builds,
  as the session daemon's is.
- A scenario that needs both moves both.

A test never fails for being slow. It waits for the effect itself and asserts
no real elapsed time.

### Test tools

Four tools stand for everyone who is not climon2 or the user. None is
shipped. Each is written once, in Rust, with its own code for anything it
checks, so that a mistake in climon2 cannot hide itself.

- The [browser stand-in](../../../../GLOSSARY.md#testing) speaks the web
  monitor's protocol, exactly or with one deliberate defect. It is every
  visitor and every faulty or hostile client at the Web layer.
- The [transport stand-in](../../../../GLOSSARY.md#testing) is a local HTTPS
  front that gives the web monitor a public address. It can drop, stall or
  alter traffic and rewrite headers.
- The [push service stand-in](../../../../GLOSSARY.md#testing) receives
  notifications, decrypts them and answers as a push service may.
- The [impostor stand-in](../../../../GLOSSARY.md#testing) answers at an
  address of the web monitor while the web monitor is stopped, and serves the
  pages of hostile sites.

**No gate contacts a real transport provider or push service.** What another
OS user can do is shown by the permissions of each file and socket, and at
Contract by giving the web monitor the identity of another user.

### Blanket checks

After every Web and Page scenario the harness makes two checks, whatever the
scenario was about:

- **Secrets and session text.** It searches every log, every file in the
  climon2 home that is not meant to hold it, the web monitor's terminal
  output and the browser's storage for each secret and each piece of session
  text the run used.
- **One origin.** No request left the page for any address but the web
  monitor's, and the web monitor contacted nothing but the push service
  stand-in.

After every Web scenario the harness makes a third:

- **The user's alone.** Every file, folder and socket that the web monitor
  keeps is owned by its user, and nobody else has any permission on it.

No scenario calls the checks. The harness makes them as it ends a scenario's
web monitor, its climon2 home and its browser, so a scenario cannot leave
them out. A scenario that has already failed is not checked.

- **What a run used** is recorded by the harness as it learns it: a pairing
  code when it reads or enters one, a browser stand-in's private key when it
  makes one, and a session's text when it starts the session. A scenario
  records what it makes up itself.
- **Where session text may be.** Under `sessions/` in the climon2 home,
  where each session daemon keeps its own session, and nowhere else. A
  private key may be in a key file of `links/`. A pairing code may be in no
  file: `c2 web pair` shows it in its own terminal, which is not searched.
- **The page's requests** are every request and every socket that Playwright
  reports for the scenario's browser. A scenario that sends its browser to a
  hostile site of the impostor stand-in names that site, and requests to it
  are the site's own.
- **The web monitor's contacts** are the internet sockets that the operating
  system lists for its process when the harness signals it or ends it. Each
  must be bound to a loopback address, and connected to none but a loopback
  address. Every stand-in listens on a loopback address. This shows what the
  process holds at those moments: a connection that it opened and closed
  before then is not seen.

- **What the web monitor keeps** is found by listing, each time the harness
  signals the web monitor or ends it: everything in the `web` folder of the
  climon2 home, everything in the folder that holds the command socket, and
  each log of a web monitor with the folders it is in. A file that the web
  monitor comes to keep later is therefore checked without a scenario naming
  it. `web-preferences.toml` is not in the list, because the user may write
  it by hand: WREV-07 shows how the web monitor writes it. On macOS and Linux
  no test can be a second user, so the check reads each owner and each
  permission, and rests on the operating system holding to them. On Windows
  it reads owners and access lists in their place, and the
  [Windows forms](#windows) of WREV-07 and WCMD-07 also try each as a second
  account.

Each check has tests of its own at each layer it is made at, which leave a
secret, a stored value, a request or a file that others may open where the
check must find it, and pass only when the scenario's ending fails.

### What runs where

| Where | What runs |
|---|---|
| Every pull request that needs the checks, x86-64 GNU/Linux | Contract, Web, and Page in all three browsers |
| A push to `main`, in the macOS full test job; never a pull request | Contract and Web |
| A push to `main`, in the Windows full test job; never a pull request | Web, with each [Windows form](#windows) in its scenario's place |
| The Windows Page job | A small set of the Page layer, in Chromium, which [Windows](#windows) names |
| Release qualification | Everything, on Linux and on both macOS architectures at Web, with the `Page, all` rows against the release's own files. On Windows, what the two Windows jobs run |

A release carries no clock hook, so a `Page, all` row that needs the web
monitor's clock moved proves against a release only what real time can.

### The quality gate

The [quality gate](../../development.md#the-quality-gate) covers the web
monitor's two languages alike.

- **Rust.** `climon2-web` is held to the same CRAP score and mutation rules as
  every shipped crate. A surviving mutant must be caught at Contract or Web,
  because Page tests are too slow to run for each mutant.
- **The page's logic**, in TypeScript, is held to the same rules: routing
  keys, reconnecting, parts, searching, drafts and everything else that
  decides something. No function scores above 5, and no mutant of a changed
  function survives the page's unit tests.
- **The page's drawing code** is exempt from both. It is a list of files
  named in the repository,
  [`drawing.txt`](../../../../crates/climon2-web/page/drawing.txt). A file on
  it decides nothing, and Page scenarios cover it.

StrykerJS makes the TypeScript mutants, in the mode that runs a plain command
for each one. The gate mutates all the page's logic every time, not only the
functions a change touches. It also checks the types of all the TypeScript, the
page's, its build's and the page tests', with TypeScript's own compiler.

## Security goals

Each goal of the [threat model](../../threat-model.md#security-goals) has
these scenarios. A test reads this table and fails when a goal is missing, or
has no scenario at the Web layer and is not marked as shown in a browser only.
It also fails when a row names no scenario, or one that no scenario document
lists, and when a goal marked as shown in a browser only has no scenario at the
Page layer. The test is in
[`xtask/src/qualify/web.rs`](../../../../xtask/src/qualify/web.rs), with the
check that each crate README's list of executed scenarios names real
scenarios, at layers they require, and real tests.

| Goal | Scenarios | Browser only |
|---|---|---|
| THR-01 Revocation | WREV-01, WREV-02, WSIGN-13, WCMD-04 | |
| THR-02 Expiry | WREV-03, WREV-04 | |
| THR-03 Displayed secrets | WSIGN-05, WSIGN-06, WSIGN-11, WCON-01 | |
| THR-04 No leaked secrets | WLOG-04, WSIGN-05, WLINK-03, and the blanket check | |
| THR-05 Announced pairings | WSIGN-09, WTOAST-03, WPUSH-05 | |
| THR-06 Impostors gain nothing | WSIGN-01, WSIGN-02 | |
| THR-07 Untrusted content | WTERM-02, WTERM-03, WANN-11, WREQ-13, WLINK-01 | |
| THR-08 No framing | WREQ-09, WREQ-10 | |
| THR-09 Single origin | WREQ-09, WREQ-11, WREQ-17, and the blanket check | |
| THR-10 Nothing kept in the browser | WLOSS-05, WLOSS-12, WPREF-01, and the blanket check | Yes |
| THR-11 Pairings stay put | WSIGN-03, WSIGN-10 | Yes |
| THR-12 Visibility | WREV-05, WCMD-04 | |
| THR-13 No lockout by strangers | WLIM-04, WLIM-05, WLOG-03 | |
| THR-14 Shut everything out | WREV-02, WCMD-05, WCMD-06 | |
| THR-15 Leaked files let nobody in | WREV-07 | |
| THR-16 Notifications carry no authority | WPUSH-09 | |
| THR-17 Notifications are private in transit | WPUSH-02 | |
| THR-18 Notifications follow the pairing | WPUSH-01, WPUSH-03, WPUSH-07 | |
| THR-19 Impostors leave nothing lasting | WREQ-14, WREQ-16 | |

## Sources

Each scenario names the decisions it covers by a key and an item number, so
`P4-8` means items 4 to 8 of the pairing resolution. A key with no number
cites a resolution whose decisions are not numbered. Where a later resolution
changed an earlier one, the scenario states the later rule.

| Key | Resolution |
|---|---|
| R | [Define transport security and reachability for the web monitor](https://github.com/jackgeek/climon2/issues/235) |
| P | [Define browser pairing, the web credential and its revocation](https://github.com/jackgeek/climon2/issues/236) |
| LB | [Define the monitor library boundary](https://github.com/jackgeek/climon2/issues/237), not numbered |
| PS | [Define the web monitor's process shape and lifetime](https://github.com/jackgeek/climon2/issues/238) |
| H | [Define how several web views share one web monitor](https://github.com/jackgeek/climon2/issues/239) |
| B | [Define the browser protocol and where the terminal model lives](https://github.com/jackgeek/climon2/issues/240), not numbered |
| MB | [Shape the web view's mobile controls and HTML interface](https://github.com/jackgeek/climon2/issues/241), not numbered |
| Y | [Define how a monitor yields control of a session it no longer views](https://github.com/jackgeek/climon2/issues/915) |
| WD | [Shape the web view's layout in a desktop browser](https://github.com/jackgeek/climon2/issues/916), not numbered |
| N | [Define native notifications for a web view that is not in front](https://github.com/jackgeek/climon2/issues/927) |
| A | [Define how the web view's assets are served and hardened](https://github.com/jackgeek/climon2/issues/1014) |
| L | [Define loss and recovery from the browser's side](https://github.com/jackgeek/climon2/issues/1015) |
| K | [Decide what notifications promise where a device keeps the older one, and which push hosts are known](https://github.com/jackgeek/climon2/issues/1130) |
| D | [Define what the web monitor records and how the user sees and cuts off who is connected](https://github.com/jackgeek/climon2/issues/1132) |
| M | [Define the web monitor's limits and how web views count against the monitor's](https://github.com/jackgeek/climon2/issues/1134) |
| RL | [Define how remote sessions, link states and link management appear in the web view](https://github.com/jackgeek/climon2/issues/1135), not numbered |
| F | [Define where the web view keeps preferences and key bindings](https://github.com/jackgeek/climon2/issues/1136) |
| BH | [Define the web view's behaviour against each of the redesigned TUI's specifications](https://github.com/jackgeek/climon2/issues/1137), not numbered |
| AN | [Define the rules of the annotations drawer in the web view](https://github.com/jackgeek/climon2/issues/1138) |
| LK | [Shape the lost-connection bar, the notification switches, the pairing pages and the rest of the web view's look](https://github.com/jackgeek/climon2/issues/1139) |
| AC | [Define what the web view promises about accessibility](https://github.com/jackgeek/climon2/issues/1141) |
| C | [Define c2 web's commands, flags and config.toml settings](https://github.com/jackgeek/climon2/issues/1142) |
| W | [Define the browser protocol document: message names, close codes and paths](https://github.com/jackgeek/climon2/issues/1143) |
| CL | [Change a session's clipboard copy from sent by value to pulled on demand, and raise its limit to 1 MiB](https://github.com/jackgeek/climon2/issues/1263) |
| TL | [Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455): its section "Web view parity", not numbered, and the owner's decisions where it and the web monitor disagreed, numbered 1 to 10 in a [first](https://github.com/jackgeek/climon2/issues/1455#issuecomment-7858282054) and a [second](https://github.com/jackgeek/climon2/issues/1455#issuecomment-7858476503) comment |
| WC | [Web monitor console: c2 web runs a terminal interface that shows what it serves and pairs a browser](https://github.com/jackgeek/climon2/issues/2306), not numbered |
| EV | This ticket's own decisions, listed in its resolution |
| WN | [The amendment that brought Windows into the specification](https://github.com/jackgeek/climon2/issues/1300#issuecomment-7846537525), not numbered |

## Windows

The specification first left Windows out. The owner brought it in on
2026-12-18: `c2 web` and each of its verbs must work on the Windows that
climon2 supports. The Windows release holds the web monitor, and `c2 web`
serves its page there
([#1433](https://github.com/jackgeek/climon2/issues/1433)). The Windows work comes
after Linux and macOS, and the web monitor is released only once it passes on
Windows too.

Every Web scenario also runs on Windows, in the Windows full test job. The
Contract tests of the web monitor's own code do not: that code is the same on
every system, and the Windows code beneath it has tests of its own there
([ADR 0026](../../../adr/0026-platform-files-are-tested-on-their-own-operating-system.md)).
Five scenarios have a [Windows form](README.md#shared-terms), each in the same
table as its scenario. A scenario later found unable to hold on Windows gets
a form with its reason, agreed with the developer, and is never skipped
silently.

| Windows form | Why Windows needs it |
|---|---|
| WREQ-01-W | Windows has its own rules for two programs that ask for one address, so the form also asks for the web monitor's addresses from another program. |
| WREV-07-W | Windows has no file modes. The form checks the private descriptor, and tries each file as a second account. |
| WCMD-07-W | Windows has no file modes, and does not say which user is at the other end of a socket. The form checks the private descriptor of the socket's folder. |
| WLIFE-02-W | Windows has no termination signal. Ctrl+C, Ctrl+Break and a closed console take its place, with statuses of their own. |
| WLIFE-03-W | Windows cannot replace the program of a running process. The web monitor starts the new version and hands on its listeners. |

This is where each Web scenario runs on Windows
([#1440](https://github.com/jackgeek/climon2/issues/1440)): the test files of
`crates/climon2-e2e/tests/` and the scenarios that each shows there. A test
(`cargo test -p xtask qualify`) fails when a Web scenario has no place here
and no Windows form that has one, when a Windows form has no reason above, or
when the Windows test job does not run a file listed here.

| Test file | Scenarios |
|---|---|
| `web.rs` | WREQ-01, WLOG-01, WLOG-06, WCMD-08, WLIFE-01 |
| `web_actions.rs` | WMSG-03 |
| `web_addresses.rs` | WREQ-02, WREQ-05, WSIGN-04, WSIGN-12 |
| `web_annotations.rs` | WANN-05, WANN-06, WANN-11 |
| `web_announced.rs` | WSIGN-09, WTOAST-03 |
| `web_behind.rs` | WSEL-05 |
| `web_clipboard.rs` | WMSG-05, WCLIP-01, WCLIP-02, WCLIP-03, WCLIP-04, WCLIP-05, WCLIP-06, WCLIP-08 |
| `web_close_codes.rs` | WMSG-07, WLOSS-13 |
| `web_delete.rs` | WSEL-08, WSEL-11 |
| `web_expiry.rs` | WREV-03, WREV-04 |
| `web_following.rs` | WREV-04, WCMD-04, WPUSH-06, WPUSH-07, WPUSH-08, WPUSH-11 |
| `web_grace.rs` | WSEL-04, WSEL-05, WSEL-06 |
| `web_history.rs` | WLIM-06, WLIM-07, WSEL-04, WSEL-08 |
| `web_impostor.rs` | WREQ-04, WREQ-16, WSIGN-02 |
| `web_jump.rs` | WSEL-07 |
| `web_keys.rs` | WSEL-09, WKEY-03, WKEY-04 |
| `web_large.rs` | WLIM-06 |
| `web_links.rs` | WLINK-05 |
| `web_links_dialog.rs` | WLINK-03, WLINK-04 |
| `web_list.rs` | WREV-05, WREV-06, WCMD-04 |
| `web_looking.rs` | WPUSH-04 |
| `web_loss.rs` | WLOSS-03 |
| `web_memory.rs` | WLIM-02 |
| `web_messages.rs` | WMSG-02, WMSG-04 |
| `web_notifications.rs` | WSIGN-12, WLOG-07, WCMD-02, WPUSH-01, WPUSH-02, WPUSH-03, WPUSH-09 |
| `web_page.rs` | WREQ-15, WREQ-18 |
| `web_pair_address.rs` | WCMD-03 |
| `web_pair_from_view.rs` | WSIGN-04, WSIGN-08, WCON-01 |
| `web_pairing.rs` | WSIGN-04, WCMD-03 |
| `web_pairing_code.rs` | WSIGN-06, WSIGN-07, WCON-01 |
| `web_passkey_pairing.rs` | WSIGN-11, WLIM-03 |
| `web_passkeys.rs` | WLIM-03 |
| `web_pasting.rs` | WMSG-05, WTERM-06 |
| `web_policy.rs` | WREQ-17 |
| `web_preferences.rs` | WPREF-01, WPREF-02, WPREF-03 |
| `web_records.rs` | WLOG-01, WLOG-02, WLOG-04, WLOG-05 |
| `web_reopen.rs` | WSEL-03, WSEL-08 |
| `web_requests.rs` | WREQ-02, WREQ-03, WREQ-08, WREQ-09, WLIM-05 |
| `web_restart.rs` | WLIFE-03, WLIFE-03-W, WLIFE-04, WLIFE-05 |
| `web_resume.rs` | WSEL-05, WSEL-06, WSEL-08, WSEL-11, WLOSS-10 |
| `web_revoke.rs` | WREV-01, WCMD-05 |
| `web_revoke_all.rs` | WREV-02, WCMD-05, WCMD-06, WLIFE-03 |
| `web_sending.rs` | WPUSH-05, WPUSH-06 |
| `web_settings.rs` | WCMD-10 |
| `web_share.rs` | WSEL-01, WSEL-09 |
| `web_show.rs` | WTERM-02, WTERM-04 |
| `web_signin.rs` | WSIGN-01 |
| `web_sixteen.rs` | WLIM-01 |
| `web_slow.rs` | WLIM-07, WTERM-04 |
| `web_snapshot.rs` | WMSG-05, WTERM-08 |
| `web_start.rs` | WREQ-06, WCMD-09 |
| `web_status.rs` | WCMD-01, WCMD-02 |
| `web_stop.rs` | WSEL-08, WLIFE-02, WLIFE-02-W |
| `web_toasts.rs` | WTOAST-01, WTOAST-02 |
| `web_viewing.rs` | WSEL-02, WSEL-07 |
| `web_views.rs` | WMSG-01, WMSG-06, WLOSS-01 |
| `web_visitors.rs` | WLIM-04, WLIM-08, WLOG-03 |
| `web_windows.rs` | WREQ-01-W, WREV-07-W, WCMD-07-W, WLIFE-02-W |
| `web_windows_notifications.rs` | WREV-02, WREV-07-W |

Pairing, signing in and the commands of `c2 web`
([#1435](https://github.com/jackgeek/climon2/issues/1435)), real sessions
in web views ([#1436](https://github.com/jackgeek/climon2/issues/1436)), and
the upgrade restart
([#1438](https://github.com/jackgeek/climon2/issues/1438)), run there against
the release zip. The scenarios that move a clock or change the version a `c2`
states need a build with test hooks, which the zip is not, so the same job
runs those on such a build.

Public addresses, `WREQ-02`, `WREQ-05`, `WREQ-06`, `WSIGN-12`, `WCMD-09`,
`WLOSS-13` and `WMSG-07`, run there at Web with the same tests as on macOS
and Linux ([#1437](https://github.com/jackgeek/climon2/issues/1437)), against
the release zip. No transport plugin can be installed yet, so an address that
a transport reports or withdraws is shown on a test build, on every platform.

The notification scenarios `WPUSH-01` to `WPUSH-09` and `WPUSH-11` run there
at Web with the same tests as on macOS and Linux
([#1439](https://github.com/jackgeek/climon2/issues/1439)). They run on a
test build, as they do elsewhere: a release sends to real push services only.

Where a row says that only the user can read or open a file, on Windows that
means the [private descriptor](README.md#shared-terms).
[ADR 0025](../../../adr/0025-web-monitor-windows-security.md) records what
protects the web monitor on Windows and the limits a user must accept there.

The Page layer runs in full on Linux only. On Windows a small set, the
**Windows set**, runs in Chromium: pair and sign in, show a session and type,
lose the connection and come back to the same session, and be revoked and
see only the pairing page. The page built on Windows must be byte for byte
the page built on Linux, and a test fails when it is not. So the full run on
Linux stands for the page a Windows web monitor serves.

The Windows Page job and that test
[are built](../../windows/quality.md#the-web-monitors-page)
([#1432](https://github.com/jackgeek/climon2/issues/1432)), and so is the
Windows set ([#1441](https://github.com/jackgeek/climon2/issues/1441)). It is
the page tests with `@windows` in their title, which Linux runs too, against
the programs of the release zip and with real sessions:

| Scenario | What of it runs on Windows |
|---|---|
| WSIGN-04 | The pairing that `c2 web pair` starts: the code typed with a space, with a hyphen, in lower case and pasted, and the approval by a click and by the keyboard. Not the pairing that a web view starts, nor one left unanswered. |
| WTERM-01 | All of it. |
| WTERM-05 | All of it, but for the test that shows a Mac's own way to select text. |
| WLOSS-10 | The session comes back by itself, at the bottom and with no selection, in both layouts, and under the open question of a Delete. One that another tab took shows the take control screen. Not a page that was gone for longer than the web monitor waits, nor a hidden tab, for which the test moves the web monitor's clock, nor a session that ended meanwhile, whose test needs a shell. |
| WREV-01 | A browser revoked by `c2 web revoke`, while it shows a real session with a draft in the composer, holds nothing of either, shows only the pairing page and can pair again. |

The zip's programs have no test hooks, so nothing that needs the web monitor's
clock moved is in the set.

`WMEAS-01` to `WMEAS-03` are recorded as not run on Windows.

## The check by hand

One sitting, by the owner, before the first release that has a web monitor.
It uses an iPhone, the Home Screen web app and a real dev tunnel. The date,
the versions and what was seen are kept as release evidence.

| ID | Check | Required result |
|---|---|---|
| WMAN-01 | Pair the Home Screen web app and type in a session. | The session shows and answers. |
| WMAN-02 | Lock the phone for a minute, then unlock it. | The web view returns by itself to the same session. |
| WMAN-03 | With the phone locked, let a session need attention, then tap the notification. | The web view opens on that session. |
| WMAN-04 | Copy a session's clipboard copy and paste it in another app. | The text is the one the session copied. |

Windows adds two checks by hand, `WINM-21` and `WINM-22` of the
[Windows checklist](../../windows/qualification.md#manual-checklist), run once
for each release candidate: `c2 web` on Windows reached from a phone through
a dev tunnel, and an upgrade with that phone connected. Like the four above,
they gate the first release that has a web monitor, not the work before it.

## Limits

What no scenario shows. The user guide states each one that a user could
meet.

- **Safari itself.** WebKit in Playwright does not show what Safari alone
  does: deleting a site's stored keys after a time without a visit, Home
  Screen web apps, and its notifications. The check by hand covers one
  iPhone.
- **Not tried on a device:** Chrome on Android; notifications in Firefox; a
  lost connection in Firefox, Edge, Safari on a Mac, and Safari over plain
  HTTP.
- **Screen readers.** No screen reader has been tried with the web view, and
  none is named as supported. The accessibility scenarios show names, roles
  and announcements, not speech.
- **A hidden tab in Chrome** may run the page's own 3-second and 15-second
  limits up to a minute late. The web monitor's are not affected.
- **Real transports and push services** may change. No gate would notice.
- **Passkeys in WebKit and Firefox.** Only Chromium has a simulated passkey
  device that a test can use, so only there does a passkey pass through the
  browser's own passkey support. Playwright's Firefox waits for a real
  device, and its WebKit on Linux has no passkeys at all. In those two a
  stand-in of the test's takes the place of the browser's passkey support:
  it shows what the page asks for and hands on, and what the web monitor
  does with it. What Firefox and Safari themselves do with a passkey is
  untested.
- **Announcements.** A scenario shows an announcement only in a web view
  that was connected when who can get in changed. Nothing is kept for one
  that connects later: the serving machine's terminal and its log have it.
  What changes while no web monitor runs is announced nowhere. That an
  added passkey is announced (WSIGN-10) passes through the browser's own
  passkey support in Chromium alone, as every passkey does. A web view that answers for no toast
  is shown at the Web layer with a browser stand-in: no page of climon2
  stays silent, so no Page scenario has one.
- **The bell.** WTOAST-04 gives the page a stand-in for the browser's sound.
  The browser's Web Audio draws the tone into memory, and the stand-in refuses
  it until the user has acted. A real browser's own refusal, and that a device
  is heard, are untested.
- **Windows.** No scenario delivers a sign-out or a shutdown to the web
  monitor: a test cannot. It handles both as a closed console, which
  `WLIFE-02-W` does deliver. Only the Windows set of the Page layer runs
  on Windows, and no measurement is run there. Of the Windows facts the
  decisions rest on, a sign-out, a shutdown and a phone reading the QR code
  are [not measured yet](../../../research/windows-web-probes.md).

## Decisions with no scenario

| Decision | Why |
|---|---|
| P11, K4, K9, L36 | Things rejected or left out. |
| F7, F10, F14-16, LK47 | Replaced by later decisions that have scenarios. |
| Y3-5, Y11 | The session daemon's, the client library's and the link's side of yielding, shown by the monitor's and the links' own scenarios. |
| CL2-3, CL9, CL11, CL15, CL18, CL20-21, CL23, CL30-32 | The session daemon's, the link's and the TUI's side of clipboard copies, shown with [their own work](https://github.com/jackgeek/climon2/issues/1273), and choices of names. |
| N1-2, N7, K3, K5-6, K8, K17-18, AN45, LK28 | Terms, reasons, stated limits and changes made elsewhere. |
| A32 | What a transport plugin does, shown by the [transport plugin scenarios](../transport-plugin/README.md). |
| N25, K1 | What an iPhone alone does. Only the check by hand applies. |
| M32 | The limit that a flood of traffic is outside the threat model. |
| TL9 | The web view keeps its own rules for selecting text and for the wheel. WTERM-05, WTERM-07 and WTERM-08 show them. |
| AN23, AN26 | The TUI's own change, and a rule replaced by WACC-03. |
| AC46-57, AC60 | Statements in the user guide of what is not supported. Trying a screen reader is no longer a step of acceptance. |

## Missing capabilities

Each of these must be built before the scenarios that need it can run:

- the four stand-ins, and a way for the packaged web monitor to trust the
  transport and push service stand-ins in test builds only;
- the file of key and search cases generated from the monitor library;
- a comparison of drawn cells in a browser with expected ones;
- the axe-core rules engine, pinned, for tests only.
