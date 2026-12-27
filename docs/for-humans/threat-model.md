# Threat model

**Agreed specification, not implemented** except for
[what a monitor writes to its host](#what-a-monitor-writes-to-its-hosts-title-and-clipboard),
from [Define the web monitor threat model and security goals](https://github.com/jackgeek/climon2/issues/234),
part of
[Chart the web monitor specification](https://github.com/jackgeek/climon2/issues/229),
amended for notifications by
[Define native notifications for a web view that is not in front](https://github.com/jackgeek/climon2/issues/927)
and
[Decide what notifications promise where a device keeps the older one, and which push hosts are known](https://github.com/jackgeek/climon2/issues/1130),
for how the page is served by
[Define how the web view's assets are served and hardened](https://github.com/jackgeek/climon2/issues/1014),
for what the web monitor records by
[Define what the web monitor records and how the user sees and cuts off who is connected](https://github.com/jackgeek/climon2/issues/1132),
for its limits by
[Define the web monitor's limits and how web views count against the monitor's](https://github.com/jackgeek/climon2/issues/1134),
for relays in a web view by
[Define how remote sessions, link states and link management appear in the web view](https://github.com/jackgeek/climon2/issues/1135),
for annotations and typed text by
[Define the rules of the annotations drawer in the web view](https://github.com/jackgeek/climon2/issues/1138),
and for what a monitor writes to its host's title and clipboard by
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455).

This document says who climon2 defends the user against, who it trusts, and
what it promises. It covers the
[web monitor](../../GLOSSARY.md#web-monitor): the planned program, run by
`c2 web`, that shows the user's sessions in their browsers. The browser side
is the [web view](../../GLOSSARY.md#web-monitor). A web view can do everything
a monitor can, including typing into a session, so whoever controls a web view
has a shell as the user.

Three other boundaries have their own records and are not repeated here:

- **Session daemons** listen on sockets in a directory only the user can
  open, whether climon2 chose the directory or the user did with
  `runtime.directory`: climon2 creates it private, and refuses to use one that
  another user owns or can open. It does not check the directories above it, so
  a user who chooses one must put it where no other user can replace it. On
  Linux and macOS each daemon also checks that every connection comes from the
  same OS user; on Windows the directory's access control is the only barrier
  ([ADR 0003](../adr/0003-platform-and-shell-seams.md)). Every connection a
  daemon accepts is therefore the user's own. A daemon sends a session's
  screen to a connection that does not control the session in one case
  only without being asked: once, as the session ends, to the one
  connection that [yielded](../../GLOSSARY.md#attachment-and-control)
  control of it last, and only if nobody has controlled the session since
  ([last screen](protocol/daemon-client/event-restoration-begin.md#last-screen)).
  It grants that connection nothing. A connection that never controlled the
  session receives none, and no connection receives a running session's
  output without controlling it. This is not a defence against another
  program of the same user, which can take control of a session and read
  its screen.
- **Monitor links** between machines treat the network as hostile and encrypt
  end to end ([monitor link protocol](protocol/monitor-link/README.md), threat
  model on [#192](https://github.com/jackgeek/climon2/issues/192)).
- **A transport plugin's files** are run only when no other OS user could
  have replaced them. Before every start of a plugin, and when it lists
  plugins, climon2 checks the plugin's program, its metadata file and the
  directory they are in. On Linux and macOS each must be owned by the user or
  by root, and neither its group nor others may write it. A symbolic link is
  followed to its end, and the file it leads to, that file's directory and
  the directory of each link on the way are checked the same way. climon2
  then reads and starts the files at the paths it checked. A plugin that
  fails is not started, and climon2 says why and repairs nothing. The check
  comes before the start, so it cannot bind what happens to a file
  afterwards. climon2 does not check the directories above those, so a
  user who keeps the climon2 home or a link's target somewhere unusual must
  put it where no other user can replace it. Nor is this a defence against
  another program of the same user, or against root. On Windows
  the program, the metadata file and their directory must each be owned by the
  user, Administrators, SYSTEM or TrustedInstaller, and give nobody else more
  than read and execute; one that is a link of any kind, or has no access list,
  is refused. The same limits hold there, for those accounts in place of root
  ([plugin file check](../../crates/climon2-platform/README.md#the-plugin-file-check)).
  The installer gives the version folder, where climon2's own plugins are,
  permissions that pass this check. On Windows it passes on those of the
  folder climon2 is installed in, which pass in the default place; installed
  in a folder other users may change, climon2 refuses its own plugins.
- **A started transport plugin** is given as little of the program that
  starts it as a program of the same user can be given.
  climon2 runs the plugin's file directly, by its full path, with one fixed
  argument: no shell reads it, and nothing is looked up on `PATH`. The plugin
  gets the user's environment as it is, the climon2 home as its working
  directory, and three pipes; it inherits no other open file or handle of the
  program that started it, so no socket, log or lock of climon2 reaches it that way.
  Nothing a plugin does with its pipes makes climon2 wait: reading and
  writing never block, what a plugin has not yet read is kept only up to
  1,048,576 bytes, and a plugin past that is killed as one that crashed. On
  Linux and macOS a plugin
  runs in a process group of its own, and stopping or killing it ends that
  whole group, so what it started ends with it. On Linux the group also ends
  when the program that started it is gone, however that program went. On
  Windows a plugin runs in a job object of its own that nothing it starts can
  leave, with the same promises, and in a console of its own with no window:
  it shares neither the keyboard nor the screen of the terminal climon2 runs
  in. This
  is not a sandbox: a plugin runs with the user's full authority, it can
  read whatever the user can, and a process it deliberately moves out of its
  group is not ended with it, nor on Windows is one that it has another
  program start. On macOS a plugin that ignores its standard
  input closing can outlive a program that was killed, and on Linux before
  5.9 the same holds
  ([starting a plugin](../../crates/climon2-platform/README.md#starting-a-plugin)).
  `c2 plugin check` starts a plugin in the same way, once more with no
  argument, and gives it none of the user's options. With `--live` it then
  starts it once with those options and the real provider, as a relay or a
  monitor would. The port that plugin makes reachable is one the command holds
  itself, and it closes every connection there. Either shows that the plugin
  keeps some rules of the contract, never that it can be trusted.
- **A program that climon2's own plugins run for their provider** gets, on
  Windows, only its own three streams of the plugin's handles. It runs in a
  job object of its own inside the plugin's, so what it started ends with it
  and never outlives the plugin. Only an `.exe` file is run, by its full
  path: a script of the provider's name is not, on `PATH` or named in the
  `program` option. That program is still the user's own choice and runs with
  the user's full authority
  ([running the provider's program](../../crates/climon2-plugin-base/README.md#running-the-providers-program)).
- **climon2's own `tailscale` plugin** asks the
  user's `tailscale` program for its version and its status, and never turns
  Tailscale on or off or signs out. Beside a hub monitor it opens no port. On a machine that is
  signed out it runs `tailscale login` and passes on the sign-in address.
  The login stays in Tailscale's own store: the plugin never sees it, keeps
  nothing and logs nothing of it. What `tailscale login` prints is checked
  for form: only an address on Tailscale's own sign-in site, alone on its
  line, is shown, and any other is refused and not shown. This does not vouch
  for the `tailscale` program itself, which is the user's. The sign-in ends
  with the plugin and when the user backs out of it. It runs the program by its full path, from the `program`
  option, `PATH` or Tailscale's usual place, never from the working directory,
  and does not check who else could have replaced it: like any command the user
  types, it is only as safe as the folders on `PATH`. The addresses it gives are
  only places to dial. Beside a relay on loopback it has Tailscale forward the
  relay's one port to machines of the user's Tailscale network, as that
  network's access rules allow, for as long as the plugin runs. The relay stays
  on loopback, so the local network cannot reach it, and no option of the
  plugin opens the forward to the internet. A relay the user has listen on its
  Tailscale address or on every address is forwarded nowhere and is as open as
  the user made it. The plugin takes any listener on that address and port for
  the relay, so the address it reports is, like every other, a hint. In the
  web role, in which no program starts it yet
  ([#2411](https://github.com/jackgeek/climon2/issues/2411)), it has Tailscale
  serve the web monitor's one loopback port over HTTPS to machines of the
  user's Tailscale network, for as long as the plugin runs. Only the option
  `funnel = true`, written by the user, opens that address to anyone on the
  internet; nothing else does, and a value that is not `true` or `false` is
  refused. It reports which of the two is in force. With either, the encryption
  ends on the serving machine, and pairing alone decides who gets in. An HTTPS
  certificate makes the machine's name in that network public. The plugin does
  not look at what else the user has Tailscale serve or open. The relay at the other end still has to prove itself to
  the hub monitor as on any other
  [monitor link](../../GLOSSARY.md#monitor-links)
  ([`climon2-transport-tailscale`](../../crates/climon2-transport-tailscale/README.md)).
- **climon2's own `devtunnel` plugin**, beside a hub monitor, asks the
  user's `devtunnel` program, Microsoft's command-line tool for dev tunnels,
  for its version and whether a user is signed in. It creates, changes and
  opens no tunnel yet. While nobody is signed in it runs that program's
  sign-in by device code, in which the user opens a web page and types a
  short code, and passes on the page's address and the code in one prompt.
  The login stays in the `devtunnel` program's own store: the plugin never
  sees it, keeps no file, and puts nothing of it on a command line or in a
  program's environment. The code is in the prompt and nowhere else: no
  state, no log line and no file holds it. What the sign-in prints is checked
  for form: only a line that names one address, which is a device sign-in
  page of the account's own provider, Microsoft or GitHub, and a code in a
  code's form is shown. Any other address is refused, the sign-in is ended
  and the user is told to sign in with `devtunnel` themselves. This does not
  vouch for the `devtunnel` program itself, which is the user's, or for the
  page: a code deserves the care any sign-in does, and the user should type
  one only for a sign-in they began. The sign-in ends with the plugin and
  when the user backs out of it, and a user who backs out is not asked again
  until a login has come and gone. It runs the program by its full path,
  from the `program` option or `PATH`, never from the working directory, and
  does not check who else could have replaced it. Microsoft operates the
  service and holds the account, as the
  [transport provider](#terms) of every dev tunnel
  ([`climon2-transport-devtunnel`](../../crates/climon2-transport-devtunnel/README.md)).
- **A transport plugin at the hub end of a link** decides where the hub
  monitor dials a relay and nothing else. The monitor gives it the relay's
  stored address, the user's name for the relay and a handle drawn at
  random. It gives it no key, PIN or invitation, and nothing a link carries
  passes through the plugin's process. The monitor dials each address the
  plugin answers with itself and then makes the same handshake against the
  key pinned at pairing as for a stored address, so an address that leads
  to another machine links nothing. A reply that arrives before that
  handshake is not proof of who sent it, and never stops the monitor from
  trying the addresses left. A pairing gives the PIN's one try to a single
  relay: once a pairing run has begun with the machine at one address, no
  other address is tried. When the monitor dials is its own to decide too: a
  plugin may say that it is ready, during an attempt or after it, which skips
  the wait before the next one, but never one the relay's own refusal set,
  and at most one more attempt is made for each such wait however often the
  plugin says it. A plugin's addresses are used for one attempt and are never
  kept with the pairing. While a link made through one is up,
  the monitor's status file, which only the user can read, names it for
  `c2 monitor list`. This does not hide from the plugin, or from the
  provider behind it, which relays the user links to and when; and a plugin
  that answers with nothing useful can keep a relay from being reached,
  though never an established link from staying up. Each monitor starts
  plugin processes of its own, keeps one only while a relay of its uses it,
  and ends them all when it exits, so a plugin runs no longer than it is
  needed, within the limits of the platform named above
  ([candidates from a transport plugin](../../crates/climon2-monitor/README.md#candidates-from-a-transport-plugin-2399)).
- **A relay's transport plugin** changes how the relay is reached and not who
  may link with it. The relay starts none until its user names it, in the
  `relay.transport` setting or for one run with `--transport`; no address,
  hub monitor or plugin can name one. The plugin is told the relay's port and
  its own options, and no PIN, key, hub monitor's name or session. What
  arrives through its transport meets the same pairing, handshake and limits
  as any other connection to the relay, end to end encrypted. An address it
  reports is checked for form, bounded and plain before the relay shows it,
  as a hint: the PIN, and later the pinned key, prove who answers there. The
  relay runs on without its plugin, and never closes a link because of it
  ([climon2-relay](../../crates/climon2-relay/README.md#what-it-does)).
- **A transport plugin's prompts** are shown as the plugin's words and never
  as climon2's. A plugin may ask climon2 to show the user a message, or to
  ask them for one line, so that it can sign them in to its provider. climon2
  puts a line of its own, naming the plugin, above every prompt. It keeps the
  plugin's words as one plain paragraph of bounded length, without control
  characters and without characters that draw nothing or turn the direction
  of text, and it holds one prompt for each plugin. What the user types goes
  to the plugin that asked, and to no other plugin, log or file. This does
  not make a plugin's words true: a plugin runs as the user and is trusted in
  intent, so a prompt deserves the care its provider's own sign-in page does.
  `c2 monitor pair` shows prompts so, in its own terminal, which echoes
  nothing by itself while the plugin runs: a hidden answer shows as dots. It
  reads the PIN before it starts the plugin, which is never given it, and what
  was typed before a prompt appeared answers no prompt.
  A relay shows a prompt so on its own screen, and only once its user asks to
  see it: a prompt never opens by itself, and what was typed before it was
  opened, or after it is gone, is no answer to it. A hidden answer is drawn as
  dots and is on no screen. climon2 opens no address a prompt holds. It does
  not defend against someone who can read the relay's terminal or its memory.
  A running monitor shows a prompt of its relays' plugins in the same way, in
  its links dialog, with the same promises and the same limits: only its user's
  command opens one, no key typed into a session reaches it, and what was typed
  into a prompt that is gone goes to no other. A toast says that a plugin asks
  something, in climon2's words and with the plugin's name only, and at most
  once in five minutes for each plugin, however often it asks. The user may have the monitor
  copy a message's address to their clipboard. A program other than climon2's
  own that uses the monitor library is given prompts only if it asks for them;
  otherwise the plugin is told that they cannot be shown ([`show`](protocol/transport-plugin/show.md),
  [`ask`](protocol/transport-plugin/ask.md)).

## Terms

- **Serving machine**: the machine the web monitor runs on.
- **Transport**: the means the user chooses to carry traffic between a browser
  and the web monitor, such as a Microsoft dev tunnel, Tailscale, ngrok or an
  SSH port forward.
- **Transport provider**: the third party that operates a transport and can
  see its unencrypted traffic. Microsoft is the provider of a dev tunnel and
  ngrok of an ngrok tunnel. Tailscale and an SSH forward have none: their
  traffic is readable only on the user's own devices.
- **Credential**: what a browser holds to prove it belongs to the user.
- **Pairing**: the one-time step in which a browser obtains its credential.
- **Paired browser**: a browser profile that holds a credential the web
  monitor accepts.
- **[Transport plugin](../../GLOSSARY.md#protocol-and-plugin-concepts)**: here,
  a separate program the user chose that runs one transport for the web monitor
  or a relay and reports facts about it, such as its public address.
- **Relay**: a program on another machine that offers that machine's sessions
  to this one over a monitor link.
- **Impostor**: a program other than the web monitor that answers at one of
  the web monitor's addresses.
- **Notification**: a message the user's device shows outside the web view,
  for example on a phone's lock screen, when a session needs attention.
- **Push service**: the browser vendor's relay that delivers notifications to
  a device: Apple's, Google's, Mozilla's or Microsoft's. The browser chooses
  it.
- **Subscription**: what a paired browser gives the web monitor so that it can
  send that browser notifications: an address at the push service, a public
  key and a secret.

## Who is trusted

| Party | Trusted with |
|---|---|
| A paired browser and the web monitor | Everything. |
| The transport provider, if the chosen transport has one | Reading and altering all traffic, including the page's own script. The web monitor says so when it starts. No other third party is trusted with any of it. |
| A push service, once a paired browser has notifications turned on | Knowing that the web monitor exists, the serving machine's IP address, and when, how often and to which device a notification goes. Delivering, delaying or dropping notifications. Never what one says, and nothing at the web monitor. |
| An installed transport plugin | Running as the user, as code the user chose to install: climon2 does not sandbox it. It never decides who gets in, and an identity a provider reports is ignored. What it says is checked for form before it is used or shown. What it writes to its standard error goes only to the log, without control characters and up to a fixed size for each plugin process. One that breaks the contract is killed, and one that crashed is restarted only after a delay that grows to a minute ([ADR 0028](../adr/0028-transport-plugins-are-separate-programs.md#trust)). |

A provider is trusted because nothing climon2 does in the browser could
prevent it: the script that would do the protecting arrives through the
provider. A push service is trusted with less because a notification is
encrypted to the receiving browser before it leaves the web monitor.

## Outside the model

climon2 does not defend against:

- the user's own compromised browser, device or OS account;
- root or an administrator on the serving machine;
- a malicious or compromised transport provider;
- anyone using a browser profile the user paired, including an unlocked stolen
  phone, until the user revokes it;
- a flood of traffic that makes the web monitor unavailable;
- a push service that drops, delays, reorders or repeats notifications;
- a transport provider and a push service acting together, who could show a
  notification the web monitor never sent;
- someone who sees a pairing code over the user's shoulder and uses it first.
  The user is told of the pairing ([THR-05](#thr-05)); the race itself is not
  prevented;
- what happens in a paired browser that opened one of the web monitor's
  addresses while an impostor answered there. Treat that browser as no longer
  the user's: clear the site's data in it, then pair it again.
  [THR-19](#thr-19) says what climon2 does do.

## Adversaries

Each of these must be powerless without a credential:

| Adversary | What they can do |
|---|---|
| Anyone on the internet | Reach the web monitor's port. No goal may rely on the transport's own sign-in, which may be absent. |
| Anyone on the network path outside the chosen transport | Read and alter traffic there. |
| Other OS users, on the serving machine and on a device running an SSH forward | Connect to local ports, and take over a port the web monitor has stopped using. |
| Hostile pages in the user's browser | Send requests to the web monitor from another site. This includes neighbouring origins: other people's tunnels under the provider's domain, and other local web applications on `localhost`. |
| A malicious relay | Supply any output, title, session name or note for its own sessions, and any machine name but `local`, which the monitor [keeps for this machine](behaviour/monitor/links-dialog.md#the-names-a-relay-can-have). |

Everything a session or a relay supplies is untrusted input to the web view.

## Security goals

<a id="thr-01"></a>**THR-01 Revocation.** The user can revoke any paired
browser from the serving machine and from any other paired browser.

<a id="thr-02"></a>**THR-02 Expiry.** A credential left unused for a bounded
time stops working.

<a id="thr-03"></a>**THR-03 Displayed secrets.** A pairing code or QR code is
worthless once used or expired.

<a id="thr-04"></a>**THR-04 No leaked secrets.** No long-lived secret appears
in a URL, a log or process arguments.

<a id="thr-05"></a>**THR-05 Announced pairings.** Every new pairing is
announced on the serving machine's terminal and in every connected web view.

<a id="thr-06"></a>**THR-06 Impostors gain nothing.** Whatever a browser
presents to an impostor that holds the web monitor's address cannot be
replayed to the real web monitor.

<a id="thr-07"></a>**THR-07 Untrusted content.** Nothing a session or a relay
supplies is treated as markup, script, style, or a link the web view opens by
itself.

<a id="thr-08"></a>**THR-08 No framing.** No other site can embed the web
view.

<a id="thr-09"></a>**THR-09 Single origin.** The web view loads and contacts
nothing but the web monitor.

<a id="thr-10"></a>**THR-10 Nothing kept in the browser.** The web view stores
no session content beyond the open page's memory. Notifications are the
declared exception: the device keeps a notification's text, which names a
session, until the user dismisses it.

<a id="thr-11"></a>**THR-11 Pairings stay put.** A pairing reaches another
device only by the user's deliberate act, never through browser sync, a
profile backup or copied browser data.

<a id="thr-12"></a>**THR-12 Visibility.** The user can always see every paired
browser, when it was last used and which are connected, from the serving
machine and from any web view.

<a id="thr-13"></a>**THR-13 No lockout by strangers.** Visitors without a
credential can never disconnect, lock out or slow paired browsers. At worst
they delay new pairings.

<a id="thr-14"></a>**THR-14 Shut everything out.** One action on the serving
machine un-pairs every browser, cancels every pairing code and disconnects
every web view, even while the web monitor is under attack.

<a id="thr-15"></a>**THR-15 Leaked files let nobody in.** The web monitor's
stored records of paired browsers hold only what is needed to check a
browser, not what is needed to pose as one. Pairing by authenticator-app code
(TOTP), if adopted, is a declared exception: its secret must be stored in
usable form. The files used to send notifications are a different case: they
let a reader send notifications to the user's browsers
([THR-16](#thr-16) limits what that gains), never pose as one.

<a id="thr-16"></a>**THR-16 Notifications carry no authority.** A notification
proves nothing and grants nothing. Tapping one opens only the web view, which
asks for the credential as always.

<a id="thr-17"></a>**THR-17 Notifications are private in transit.** Only the
web monitor and the receiving browser can read a notification. A push service
cannot read or alter one, and cannot tell sessions apart by its size or
headers.

<a id="thr-18"></a>**THR-18 Notifications follow the pairing.** The web
monitor contacts no push service until the user turns notifications on in a
paired browser. It stops sending to a browser when that browser's pairing is
revoked or expires, and [THR-14](#thr-14)'s one action stops all of it.

<a id="thr-19"></a>**THR-19 Impostors leave nothing lasting.** The web view
runs only files the web monitor vouches for, and the web monitor removes what
an impostor left in a browser when that browser next reaches it.

## How the web monitor is reached

Decided on
[Define transport security and reachability for the web monitor](https://github.com/jackgeek/climon2/issues/235)
and recorded in
[ADR 0017](../adr/0017-web-monitor-serves-plain-http-on-loopback.md):

- The web monitor listens on loopback only and serves plain HTTP. It never
  terminates TLS; the transport supplies HTTPS.
- It accepts a request only when `Host` is `localhost` or a public address
  the user listed, and `Origin` names the same host and port. A **public
  address** is an address other than `localhost` at which a transport makes
  the web monitor reachable.
- A browser never sends the credential automatically, so a hostile page has
  nothing to borrow. The `Host` and `Origin` checks are a second layer.
- Without a credential a visitor reaches only the page and the pairing
  exchange. Everything else is refused before it does any work.
- The web view refuses to run outside a secure context.
- The web monitor always starts, and states for each public address who can
  read its traffic and, where known, whether anyone can reach the port.

## How a browser is paired

Decided on
[Define browser pairing, the web credential and its revocation](https://github.com/jackgeek/climon2/issues/236)
and recorded in
[ADR 0018](../adr/0018-web-credential-is-a-non-exportable-signing-key.md):

- The credential is a signing key that the browser generates and cannot
  export. The web monitor stores only its public key and has the browser sign
  a fresh challenge on every connection.
- Pairing uses a **pairing code**: a one-time code started on the serving
  machine or in a paired browser, valid for two minutes, cancelled after five
  wrong guesses, typed or scanned as a QR code.
- Each pairing is confirmed where it was started by comparing a **check
  number**: a short number derived from the new key that both sides show.
  Someone who only saw the code cannot complete the pairing. The place that
  approves also shows the address the new browser used.
- **Stated limit:** the check number protects a user whose new browser is
  showing climon2's own page. It does not protect one who types a code into a
  look-alike page at another address and then approves. The user should scan
  the QR code, or check the address before typing a code.
- What a browser signs names the address its page was loaded from, so a
  signature made at one address is worth nothing at another.
- A pairing started in a paired browser belongs to that browser, not to one
  page of it. It survives a lost connection, any page of that browser can
  confirm it, and it is cancelled once that browser has been away from the
  web monitor for five minutes.
- A passkey, opted into after pairing, lets a browser pair again without a
  code. The web monitor stores only its public part.
- A pairing ends after 30 days without use. The user can list and revoke
  paired browsers on the serving machine and in any web view, and revoke all
  of them even when the web monitor is not responding.
- Pairing by authenticator-app code (TOTP) is not offered, so THR-15 has no
  exception today.

## How notifications are sent

Decided on
[Define native notifications for a web view that is not in front](https://github.com/jackgeek/climon2/issues/927)
and recorded in
[ADR 0020](../adr/0020-notifications-use-web-push.md):

- Notifications are off until the user turns them on in a paired browser. A
  setting on the serving machine turns them off altogether.
- A notification says the session's name, its title and its status. A session
  or a relay chooses the first two, so either can put its own words on the
  user's lock screen. The web monitor sends them as plain text, with control
  and direction-override characters removed and the length cut. A switch per
  paired browser replaces them with fixed words.
- Each notification is encrypted to the receiving browser and padded to one
  size.
- The address to send to comes from the browser. The web monitor sends only
  over HTTPS and never follows a redirect. It sends only to a host under a
  domain that Apple, Microsoft or Mozilla runs for push alone, to one of the
  hosts Google's push service is known by, or to a host the user lists by
  its exact name.
- A browser whose push service is on any other host cannot turn notifications
  on until the user lists that host. Nothing is sent there. The serving
  machine names the host; a web view is told only whether notifications work.
- A device may keep a session's older notification beside a newer one. The
  web monitor asks for the older one to be replaced, and the device decides:
  an iPhone keeps both.
- A browser is sent notifications only while the address it was paired at is
  served, so a tap never opens an address that has passed to someone else.
- The key that identifies the web monitor to push services, and each
  browser's subscription, are kept in files only the OS user can read. Revoking
  all paired browsers deletes them.
- The browser keeps its subscription and, where it needs one, a small script
  that only shows a notification and handles a tap. The script holds no
  credential, stores nothing and handles no page request.
- When it starts, the web monitor states how many browsers have notifications
  on, which companies it will contact, and each host the user has listed.
- A notification that the web monitor never sent can show any text and open
  any address on a tap. That is why [THR-16](#thr-16) gives a notification no
  authority.

## How the page is served

Decided on
[Define how the web view's assets are served and hardened](https://github.com/jackgeek/climon2/issues/1014)
and recorded in
[ADR 0021](../adr/0021-web-view-runs-only-its-own-code-and-xterm-js.md):

- The web view's files are compiled into the web monitor, which serves them
  from memory and never reads a page file from disk.
- The only code in the page that climon2 did not write is xterm.js, the
  terminal emulator that draws session content. Nothing is loaded from
  anywhere but the web monitor ([THR-09](#thr-09)).
- The page states a hash of the script and of the stylesheet it loads, and
  the browser refuses a copy that does not match, wherever the copy came from
  ([THR-19](#thr-19)).
- Every response carries a content security policy: a list, enforced by the
  browser, of what the page may load, run and contact. It allows script,
  styles, images and fonts from the web monitor only, connections to the web
  monitor only, and no script written into the page itself.
- Styles written into the page are allowed, because xterm.js needs them. That
  is the policy's one relaxation, and a test fails once xterm.js no longer
  needs it.
- Where the browser supports it, the page's own code cannot turn text into
  markup ([THR-07](#thr-07)).
- No other site can frame the page ([THR-08](#thr-08)), read its files or keep
  a handle on its window. The web monitor never grants another site access to
  a response.
- The page itself is never cached. Its script and stylesheet are cached under
  names that change with their content, so an upgraded web monitor never runs
  with an old page.
- Without a credential a visitor gets a closed list: the page and its files,
  the web app manifest, the notification script, the pairing exchange, and
  the opening of a connection, which yields a challenge and nothing else.
  Every other request gets one fixed refusal.
- The notification script is registered only while notifications are on in
  that browser, and it is given no page to control.
- The web monitor and the web view remove what an impostor left in a browser
  ([THR-19](#thr-19)).
- An address should not stay reachable while the web monitor is stopped,
  because an impostor could answer there. The web monitor says so when it
  starts: stop the transport when you stop the web monitor, and take
  particular care on a machine other people can log in to.

## How a lost connection is handled

Decided on
[Define loss and recovery from the browser's side](https://github.com/jackgeek/climon2/issues/1015).
A web view keeps one connection to the web monitor, its
[web view connection](../../GLOSSARY.md#web-monitor). A phone that sleeps, a
tunnel that drops and a web monitor that restarts all break it, and the web
view connects again by itself.

- While the connection is lost the web view says so, and shows what it last
  received as read-only. It sends nothing: what the user types is discarded,
  never sent later.
- After ten minutes without a connection the web view discards the session
  content, the list of sessions and the toasts it holds
  ([THR-10](#thr-10)). A browser that was revoked while it could not be
  reached therefore shows nothing of the user's sessions ten minutes after it
  lost its connection.
- A page that was asleep measures those ten minutes by the clock when it
  wakes, before it shows anything else.
- When the web monitor refuses a browser because its pairing was revoked or
  has expired, the web view discards everything it holds at once, drafts
  included, and shows only the pairing screen ([THR-01](#thr-01),
  [THR-02](#thr-02)).
- A refusal never removes the browser's credential. Only a completed pairing
  replaces it, and only the user's own "Forget this browser" deletes it
  ([THR-19](#thr-19)).
- When the user navigates away, the page discards everything it holds, so a
  copy the browser keeps for its Back button holds no session content. A
  restored copy loads afresh.
- The page reloads itself after an upgrade. Across that one reload it keeps a
  marker in the tab: that it reloaded itself, and the identifier of the
  session it was showing. The marker holds no session content, is deleted
  when read, and is the only thing the web view keeps for a reload.

One limit is stated: a phone keeps its own picture of a page for its app
switcher, and the web view cannot clear it.

## What the web monitor records

Decided on
[Define what the web monitor records and how the user sees and cuts off who is connected](https://github.com/jackgeek/climon2/issues/1132).
The web monitor writes a [general log](../../GLOSSARY.md#sessions) in the
climon2 home, as every climon2 process does: only the user can read it, it
has a size cap, and once the web monitor has ended it is deleted after seven
days without a new record.

- The log records each pairing and each wrong pairing code, each revocation
  and expiry, each passkey added or used, and each web view that connects and
  leaves. A record names the paired browser by its name and its
  [browser ID](../../GLOSSARY.md#web-monitor), a short fixed value that the
  list of paired browsers shows too, because a name can change
  ([THR-12](#thr-12)).
- What happens to a session is recorded by the session's identifier only.
  Session names, titles, annotations and content, what the user types and
  what they copy appear in no record.
- No pairing code, check number, signature or passkey, and no notification's
  address or text, appears in a record at any level of detail
  ([THR-04](#thr-04)).
- Requests from a visitor without a credential are counted, not listed, with
  at most one summary a minute. A visitor therefore cannot fill the log or
  the web monitor's terminal ([THR-13](#thr-13)).
- A revocation, an expiry and an added passkey are announced as a new pairing
  is: on the serving machine's terminal and in every connected web view
  ([THR-05](#thr-05)).
- Revoking is the only way to cut a browser off. A revoked browser is
  disconnected at once ([THR-01](#thr-01)).
- A web view shows the paired browsers and which are connected
  ([THR-12](#thr-12)). Earlier connections, refused requests and past
  revocations are read on the serving machine only.
- When the log is full or cannot be written, the web monitor says so once on
  its terminal and keeps serving.

One limit is stated: a record names the address a request came through, never
where on the network the visitor was. The web monitor only ever sees
connections from its own machine, and it cannot vouch for what a transport or
a visitor says about where a request began. The transport's own records are
the place to look.

## How the web monitor is bounded

Decided on
[Define the web monitor's limits and how web views count against the monitor's](https://github.com/jackgeek/climon2/issues/1134).
One rule holds [THR-13](#thr-13): nothing a visitor without a credential can
use up ever refuses a paired browser.

- The web monitor refuses no request for arriving too often. The page itself
  is served without a credential, so such a limit would refuse the user's own
  page load. Every request answered without a credential has a fixed size cap
  and is answered from memory.
- A connection that has not presented a credential has 10 seconds to finish,
  and none is held open longer. A browser waiting for its pairing to be
  approved asks again every few seconds. A passkey may take its user longer
  than that, so the web monitor holds nothing for one in progress: it
  recognises its own challenge when it comes back, for two minutes and for
  the one key that asked.
- At most 64 connections at once have not yet presented a credential. When all
  are in use, the newest takes the place of the oldest, so a paired browser
  that connects is not turned away.
- At most 32 browsers are paired, and 32 passkeys kept. A pairing beyond that
  is refused when it is started. Nothing is removed to make room, so a new
  pairing never pushes out one the user relies on.
- At most 16 web views are connected. A web view the user opens when 16 are
  connected takes the place of the one used least recently; a page that
  reconnects by itself never takes a place. Every web view is the user's own,
  so this bound guards against forgotten tabs, not against an adversary.
- What a session or a relay writes is untrusted, so what the web monitor holds
  for one web view has a fixed size however much a session writes. A screen
  too large for that size is not shown in the web view.
- A slow browser is never disconnected for being slow, and never slows a
  session or another web view.
- One paired browser receives at most five notifications a minute, then one
  that says more events occurred. A session does not repeat that it needs
  attention until the user has looked at it. The notification of a new
  pairing is never held back ([THR-05](#thr-05)).

The limit already stated stands: a flood of traffic that uses up the serving
machine or the transport is outside the model.

## How relays are managed in a web view

Decided on
[Define how remote sessions, link states and link management appear in the web view](https://github.com/jackgeek/climon2/issues/1135).
A web view does for relays what a monitor on the serving machine does: it
adds a relay, renames it, changes its address, disconnects and reconnects it,
and forgets it. A paired browser is already trusted with everything, so this
gives it nothing it did not have. The glossary calls adding a relay a
[pairing](../../GLOSSARY.md#monitor-links) too; in this document pairing
always means a browser's.

- Adding a relay takes its **PIN**: a one-time number that the relay shows on
  its own screen for five minutes.
- A web view shows a mark for each digit typed, never the digit. It keeps the
  PIN nowhere in the browser ([THR-10](#thr-10)) and clears the field when
  its connection to the web monitor is lost.
- Every change a web view makes to a relay is recorded in the general log
  with the browser ID of the paired browser that made it. Adding and
  forgetting a relay are also printed on the serving machine's terminal. The
  PIN appears in no record ([THR-04](#thr-04)).
- A session reached through a relay, a
  [remote session](../../GLOSSARY.md#monitor-links), carries its relay's name
  as its **machine**. A web view draws the machine in a place that no text
  from a session or a relay can fill, for every remote session whatever its
  relay is called, and draws none for a session on the serving machine. So
  nothing a session calls itself makes it look as if it runs on another
  machine, and nothing a relay is called makes its sessions look as if they
  run on this one ([THR-07](#thr-07)).
- A name, an address, a release, a title or a note that a relay or a session
  supplies is shown as plain text, cut to the space it has. It cannot change
  the order of the text beside it ([THR-07](#thr-07)).

One limit is stated: a PIN typed into a web view travels to the web monitor
over the chosen transport, so a transport provider can see it. A
[monitor link](../../GLOSSARY.md#monitor-links) itself never carries the PIN.
A user who does not want the provider to see it adds the relay from a
terminal that reaches the serving machine without that transport, not from a
web view and not from a session shown in one.

## How annotations and typed text are handled in a web view

Decided on
[Define the rules of the annotations drawer in the web view](https://github.com/jackgeek/climon2/issues/1138).
A session's [annotations](../../GLOSSARY.md#annotations) are its name, its
colour and its note. Its session daemon holds them and any monitor may change
them, so the ones a web view shows may come from a relay or from a daemon of
another release, and are untrusted like everything else a session supplies.

- The web monitor checks every name, note and colour it receives against the
  limits a session daemon applies, before any browser sees it. One that fails
  is shown as not set.
- A colour reaches the page only as one of sixteen known names. Anything
  else is no colour.
- A web view shows a name and a note as plain text wherever they appear. They
  cannot change the order of the text beside them, and an address written in
  a note is not a link ([THR-07](#thr-07)).
- A name and a note are never put in the page's title, in an address or in
  the browser's storage. Text the user has typed but not saved stays in the
  open page's memory only ([THR-10](#thr-10)).
- The web monitor applies the same limits to a name, a note and a colour
  that a web view sends, before the session daemon sees them.
- Every field of a web view that the user types into, whatever it is for,
  asks the browser not to remember, suggest, correct or spell-check what is
  typed.

One limit is stated: that last point is a request. The browser and the
device's keyboard are the user's own, which this model does not defend
against, and either may keep or learn words typed into a page whatever the
page asks. A user who does not want typed words kept turns those features off
in the browser and in the keyboard's settings.

## What a monitor writes to its host's title and clipboard

Decided on
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455).
The title is built ([#1504](https://github.com/jackgeek/climon2/issues/1504));
so is the text selection's copy, by a right-click
([#1505](https://github.com/jackgeek/climon2/issues/1505)) and by the Copy
selection command
([#1507](https://github.com/jackgeek/climon2/issues/1507)), and what ends a
text selection ([#1506](https://github.com/jackgeek/climon2/issues/1506)),
and Snapshot mode
([#1508](https://github.com/jackgeek/climon2/issues/1508)). A monitor's
[host](../../GLOSSARY.md#sessions) is the terminal it runs in. The monitor
writes the host's window title and, at the user's request, the host's
clipboard. The web view follows the same rules for its
page's title and the browser's clipboard.

- The monitor sets the host's title only to its own fixed text:
  `🔗 climon2 (n)`, where n is the number of sessions that need attention, or
  `🔗 climon2` when none do. No text from a session or a relay, such as a
  title, a name or a note, ever reaches the host's title. So neither can
  rename the user's window or put text there. n counts local and remote
  sessions alike, so a session, or a relay through the sessions it offers,
  can change the count and nothing else.
- While the monitor runs, its title changes at most once for each frame it
  paints. The monitor does not hold back or group changes beyond that, so it does not
  promise a steady title while sessions change often. While the host takes
  no output, the monitor keeps only the newest attention state and count for
  it, so what waits for the host does not grow however often sessions change
  ([#1905](https://github.com/jackgeek/climon2/issues/1905)).
- The monitor saves the host's title when it starts and restores it at an
  orderly exit. It never asks the host for its title. A host that keeps no
  saved titles shows `🔗 climon2` after exit, and a crash restores nothing.
- The monitor writes the host's clipboard for a
  [text selection](../../GLOSSARY.md#restoration-and-presentation) only when
  the user asks: a right-click in the session's area while there is a text
  selection, or the Copy selection command. In [Snapshot mode](../../GLOSSARY.md#restoration-and-presentation)
  the same acts with nothing selected copy the whole screen. Nothing writes
  the clipboard on a press or a drag alone.
- A copy is what is shown, as plain text, and at most 64 KiB; a larger one
  writes nothing. A concealed cell becomes a space and characters that draw
  nothing are left out, so a copy holds no text the screen did not show.
  The characters that draw nothing are those Unicode says a display ignores
  by default, such as zero-width characters and direction marks.
- A copy holds only text that was shown selected. A session's program can
  change its screen between the user's selecting and copying, so the monitor
  checks, before each frame and again at the copy, that the selected lines
  still show what they showed; when they do not, the text selection ends and
  nothing is copied. The check compares a keyed digest of each line, with a
  key made afresh each run, and reads a bounded number of lines, so a
  session's output cannot hold the monitor up by it. The monitor does not
  promise to notice a cell rewritten with the same text.
- In Snapshot mode the monitor shows one frame, the one it drew as the mode
  turned on, until the mode ends, and a copy there holds only characters of
  that frame: no style, no control character, and nothing a session or a
  relay sent after it. A session cannot change the frozen screen or what a
  copy of it holds. The frame is the whole screen, so a copy of it can hold
  the monitor's own text beside the session's: labels, names and notes of
  other sessions, local or remote, that the drawers showed. It reaches the
  clipboard only by the user's own copy.
- While Snapshot mode is on, no key, paste, mouse report or wheel notch
  reaches a session. A key or a paste first ends the mode, and only then goes
  on (the paste a host makes of a right-click that copied is dropped, and
  leaves the mode on), so nothing is typed at a screen the user cannot see. The monitor does
  not show what the session prints meanwhile, and says so only by the
  `Snapshot` cue or marker: a user who leaves the mode on sees a screen that may be
  long out of date. The session is not counted as viewed, so its attention
  still raises the bell, the host's title count and, once the mode ends, its
  toast.
- Wherever the screen does not show `Snapshot` whole in the band's control
  slot, Snapshot mode says it is on with a marker of the monitor's own at
  the right end of the host's first row
  ([#2030](https://github.com/jackgeek/climon2/issues/2030)): with chrome
  off, with the drawers hidden, and where a setting or a narrow host leaves
  the slot's word out. The monitor decides this from the frame it draws, and
  draws the marker over every frame of the mode, after everything else, so
  nothing a session or a relay sends can remove it, cover it or change it,
  and no copy holds it. So a frozen screen always says so, in the slot or in
  the marker. Where the band or the status bar shows, the marker's cells are
  on its row, which is never a session's. One limit is stated: with the
  drawers hidden the reverse is not promised. There every
  cell of the host is the session's while the mode is off, the marker's
  place included, so a session can show the same word there in the same
  style, before the mode is turned on or after it ends. The marker showing
  there is therefore not proof that the screen is frozen, any more than a band
  drawn by a session there would be proof of anything. What such a session
  gains is small: a key typed at a screen taken for frozen reaches the
  session, as it would after ending the mode, and a right-click there copies
  nothing. A user who needs a cue that no session's text can reach shows the
  drawers: the band's cells are never a session's.
- Selecting and copying send nothing to the session, and the monitor never
  reads the host's clipboard. Where the host itself pastes on the right-click
  that copied, as VS Code on Windows does, the monitor drops that paste
  ([#2048](https://github.com/jackgeek/climon2/issues/2048)). It can tell
  only a bracketed paste, and only by its arriving before the button's
  release.
- A remote session's machine is drawn as a reversed chip, and the monitor
  never draws text from a session or a relay reversed as a run of its own, so
  no title, name or note can pass for a machine's chip
  ([#1474](https://github.com/jackgeek/climon2/issues/1474)). The monitor
  draws a chip only from the machine it holds for a session or a relay, never
  from a label's text, and the chip stays reversed with colour off. It
  promises no more than that: the chip shows the name this home remembers
  the relay by, which is not proof of which machine it is, and two names may
  look alike or be cut to the same 16 cells; the links dialog shows each
  relay's key fingerprint. A user who sets `tui.theme.machine` to a plain
  style gives the difference up. The promise covers the chrome, not the
  session's own screen, which the session draws as it likes inside its
  frame.
- A session's own clipboard writes still reach the host only through the
  user's copy command, as a
  [clipboard copy](../../GLOSSARY.md#status-and-attention).

Three limits are stated. Anyone who can see the user's window list sees how
many sessions need attention. A host that cannot save titles keeps the
monitor's title after it exits. And what is shown may come from a session or
a relay, which are untrusted: a copy carries that text as it is, and pasting
it anywhere is the user's own act.
