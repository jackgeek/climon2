# Threat model

**Agreed specification. Implemented so far: the web monitor's start on
loopback, its page, the checks on every request and pairing at `localhost`
with `c2 web pair`
([#1332](https://github.com/jackgeek/climon2/issues/1332)), and a paired
browser's sign-in on the socket
([#1333](https://github.com/jackgeek/climon2/issues/1333)), after which it is
told what the monitor lists
([#1337](https://github.com/jackgeek/climon2/issues/1337)), and can pair
another browser
([#1359](https://github.com/jackgeek/climon2/issues/1359)). Of
notifications, what makes one private in transit ([THR-17](#thr-17)) is
implemented: its encryption to the browser, its one size, its signed
request and the HTTPS connection that carries it, with the push service's
certificate checked against the compiled-in list of authorities
([#1418](https://github.com/jackgeek/climon2/issues/1418)). Of
[THR-18](#thr-18), this much is implemented: a browser turns its own
notifications on, over its signed-in connection, and until one does the web
monitor contacts nothing outside the machine and has no key to send with;
and a notification goes only to a browser that is paired at that moment
([#1419](https://github.com/jackgeek/climon2/issues/1419)); and a
subscription is taken, and a notification sent, only at a known push host
or at one the user listed
([#1420](https://github.com/jackgeek/climon2/issues/1420)); and the
subscription of a pairing that was revoked, forgotten or not used for its
days is deleted, by the web monitor and by the commands on the serving
machine, running or stopped, and a browser that was paired at an address
that is not served now is sent nothing
([#1423](https://github.com/jackgeek/climon2/issues/1423)). How many
notifications one browser receives is limited, and what is tried again
([#1422](https://github.com/jackgeek/climon2/issues/1422)). Of
[THR-12](#thr-12), the list
on the serving machine, `c2 web list`, and the list that a web view is told
are implemented
([#1356](https://github.com/jackgeek/climon2/issues/1356)), and the page
draws the browsers of it
([#1360](https://github.com/jackgeek/climon2/issues/1360)) and the passkeys
([#1363](https://github.com/jackgeek/climon2/issues/1363)). Of
[THR-05](#thr-05), the announcement on the serving machine's terminal and
in every connected web view is implemented, for a pairing, a revocation, an
expiry, and a passkey that is added or removed
([#1400](https://github.com/jackgeek/climon2/issues/1400)). No connected
web view keeps an announcement from another, whatever it sends or leaves
unsent: an announcement waits three seconds in all for a web view that
does not answer, and no later one waits for it until it does. It has
stated limits: a web view that connects afterwards is shown nothing of it, a
web view that is sent it and does not answer within those three seconds is
not sent it again, a
change that is made while no web monitor runs is announced nowhere, and an
entry that reaches the web monitor's files by other means than the web
monitor is not announced. A pairing is also told, as a notification, to
every other browser that has notifications on
([#1423](https://github.com/jackgeek/climon2/issues/1423)). It has stated
limits too: a browser that has notifications off is sent none, a push
service may delay or drop it, and it is not sent again.
[How relays are managed in a web view](#how-relays-are-managed-in-a-web-view)
is implemented, with its stated limit
([#1409](https://github.com/jackgeek/climon2/issues/1409)).
Of [THR-10](#thr-10), the page empties itself after ten minutes without a
connection and when its user leaves it
([#1389](https://github.com/jackgeek/climon2/issues/1389)). Of the terminal
interface, [what a monitor writes to its host](#what-a-monitor-writes-to-its-hosts-title-and-clipboard)
is implemented. Nothing else here is.** It comes from
[Define the web monitor threat model and security goals](https://github.com/jackgeek/climon2/issues/234),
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
for who vouches for a push service, and whose code does the web monitor's
cryptography, by
[Record which Rust crates the web monitor may depend on](https://github.com/jackgeek/climon2/issues/1322),
for Windows by
[the amendment that brought Windows into the specification](https://github.com/jackgeek/climon2/issues/1300#issuecomment-7846537525),
and for what a monitor writes to its host's title and clipboard by
[Give the TUI the web view's look](https://github.com/jackgeek/climon2/issues/1455).

This document says who climon2 defends the user against, who it trusts, and
what it promises. It covers the
[web monitor](../../GLOSSARY.md#web-monitor): the planned program, run by
`c2 web`, that shows the user's sessions in their browsers. The browser side
is the [web view](../../GLOSSARY.md#web-monitor). A web view can do everything
a monitor can, including typing into a session, so whoever controls a web view
has a shell as the user.

Two other boundaries have their own records and are not repeated here:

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
- **Transport plugin**: an installable helper that runs one transport for the
  web monitor and reports facts about it, such as its public address.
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
- **Certificate authority**: an organisation that vouches for who runs a
  host. A program that connects to the host over HTTPS accepts it only when
  an authority the program trusts has signed the host's certificate.

## Who is trusted

| Party | Trusted with |
|---|---|
| A paired browser and the web monitor | Everything. |
| The transport provider, if the chosen transport has one | Reading and altering all traffic, including the page's own script. The web monitor says so when it starts. No other third party is trusted with any of it. |
| A push service, once a paired browser has notifications turned on | Knowing that the web monitor exists, the serving machine's IP address, and when, how often and to which device a notification goes. Delivering, delaying or dropping notifications. Never what one says, and nothing at the web monitor. |
| The certificate authorities in Mozilla's list, as compiled into the web monitor | Vouching that a host the web monitor sends a notification to is a push service's. Nothing else. |
| An installed transport plugin | Running as the user, as code the user chose to install. What it passes on from a provider, such as who a visitor is, is trusted only as much as that provider. |

A provider is trusted because nothing climon2 does in the browser could
prevent it: the script that would do the protecting arrives through the
provider. A push service is trusted with less because a notification is
encrypted to the receiving browser before it leaves the web monitor. For the
same reason a certificate authority that vouches wrongly gives away no more
than a push service is trusted with: whoever it vouched for, if they are on
the network path, takes the push service's place and gains nothing further.

## Outside the model

climon2 does not defend against:

- the user's own compromised browser, device or OS account;
- root or an administrator on the serving machine, and on Windows anyone
  else whom Windows lets read every file, such as a Backup Operator;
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
- A code is accepted only at the address its pairing was started for, and
  `localhost` on any port is one address
  ([#2335](https://github.com/jackgeek/climon2/issues/2335)). At any other
  address the right code is a wrong one: it gets the same answer, spends one
  of the five guesses, and is recorded with the address it came to. So the
  code of a pairing at `localhost` is of no use to a browser that cannot
  reach a loopback port of the serving machine, directly or through the
  user's forward.
- **Stated limit:** the address is the one the browser's request names. A
  browser names it truthfully and a page cannot change it; a program that is
  no browser can name another. What decides who is paired is the check number
  and the approval, not the address.
- **Stated limit:** on a device other than the serving machine, `localhost`
  is whatever answers on that device's port. Where other OS users share the
  device, that may be a page of theirs, and neither the address nor the check
  number tells the user so. Pair through an SSH forward only from a device
  whose other users you trust.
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
- A browser that entered the code waits at most five minutes for its
  approval. After that the pairing ends by itself with nobody paired, and
  an approval that comes later pairs nobody. The limit is judged when the
  web monitor acts, so one that stood still meanwhile does not act on a
  time that has passed.
- `c2 web pair` approves only by its Approve button, never by typed text,
  and only while its terminal shows the address, the check number and both
  buttons whole. Cancel is the button chosen at the start and after every
  change of the terminal's size.
- A pairing started in a paired browser belongs to that browser, not to one
  page of it. It survives a lost connection, any page of that browser can
  confirm it, and it is cancelled once that browser has been away from the
  web monitor for five minutes.
- A passkey, opted into after pairing, lets a browser pair again without a
  code. The web monitor stores only its public part.
- A passkey is added only over a paired browser's signed-in connection, for
  a challenge that connection was given in the last two minutes, and only
  when its device says that it verified its user and that it made the
  passkey for the address that browser was paired at. Anything else the
  browser returns is refused: another algorithm than ES256, an attestation,
  an extension, and bytes after what the protocol names.
- A browser that holds no pairing pairs again with a listed passkey, with
  no code and nobody's approval
  ([#1362](https://github.com/jackgeek/climon2/issues/1362)). It is paired
  only when the passkey's device signed a challenge that this run of the
  web monitor gave, for that browser's key, at that address, in the last
  two minutes, and says that it verified its user; and only with a passkey
  that is listed at that moment and was added at that address. The web
  monitor stores no challenge: it recognises its own when one returns.
  Every refusal is the same answer in every byte, whatever was wrong.
- **Stated limit:** because no challenge is stored, none is spent. A
  challenge that returns twice within its two minutes pairs the same key at
  the same address and no other, and a browser that is paired already is
  left as it is.
- **Stated limit:** the answers are the same and the time they take is not
  held the same. The web monitor does not read a passkey's use counter, as
  a passkey that is synced has none, so it does not tell a copy of a
  passkey from the passkey.
- **Stated limit:** a passkey admits whoever holds it and can make its
  device verify them, for as long as it is listed. Revoking a browser that
  a passkey paired does not remove the passkey; remove it as well.
- The page asks a device for a passkey only when its user chose to add one
  or to pair with one, always for the host name of the address the page was
  loaded from, and always with the device asked to verify its user
  ([#1363](https://github.com/jackgeek/climon2/issues/1363)). It hands on
  what the browser returned unchanged and keeps none of it. The web monitor
  judges all of it, as above: the page decides nothing about a passkey.
- A passkey is for one address. A device makes it for a host name, and the
  web monitor accepts it only at the address it was added at, port
  included. A passkey added at `localhost` pairs no browser at a public
  address, one added at a public address pairs none at `localhost` or at
  another public address, and each address needs a passkey of its own. What
  a device signs names the address of the page that asked for it, so a
  signature made for a page at any other address pairs nobody.
- **Stated limit:** a passkey ends with its address. When a public address
  changes, as a transport's may, the passkeys added there pair nobody any
  more, and stay listed until they are removed.
- **Stated limit:** the page cannot remove a passkey from the device that
  holds it. A passkey that was removed, or that the web monitor refused
  when it was added, may still be offered by the device. It pairs nobody.
- **Stated limit:** passkeys are tried with Chromium's simulated device
  alone. In Firefox and WebKit a stand-in for the browser's passkey support
  shows what the page and the web monitor do, and nothing shows what those
  browsers' own passkey support does. Safari, for which passkeys are meant
  first, was not tried.
- At most 32 browsers are paired. The limit is judged when a pairing is
  started and again, with the file of paired browsers held, when a browser
  is saved, so pairings that run together do not exceed it. Nothing is
  removed to make room, and a pairing that ended without use does not
  count.
- A passkey is removed from the serving machine and from any paired
  browser's web view, and nothing is asked first. The web monitor keeps no
  copy of its file of passkeys, so a removed passkey is known to it no
  longer from the moment the file is changed. Removing a passkey ends no
  pairing: a browser that is paired stays paired until it is revoked
  ([THR-01](#thr-01)).
- **Stated limit:** the web monitor asks for no attestation, so it does not
  know which make of device holds a passkey and relies on the device's own
  statement that it verified its user. A passkey that a password manager
  syncs to the user's other devices is accepted: adding one is the user's
  own act ([THR-11](#thr-11)).
- The code that checks a browser's signature, and a passkey's, comes from
  RustCrypto, a project that publishes cryptography written in Rust
  ([ADR 0024](../adr/0024-web-monitor-links-a-closed-list-of-crates.md)).
- **Stated limit:** RustCrypto says of that code that it has never been
  independently audited. The web monitor's tests hold it to published known
  answers, which is not an audit. This is an accepted risk.
- A pairing ends after 30 days without use, or after the number of days
  that the setting `web.pairing_days` gives, from 1 to 365
  ([THR-02](#thr-02)). Use is a connected web view: the days count from the
  last moment that a web view of the browser was connected, and from the
  pairing itself for a browser that never connected. From that bound on the
  web monitor accepts nothing the browser signs, and answers it as it
  answers a browser that was never paired. The pairing is taken from the
  file of paired browsers then, and the web monitor says so with a line on
  its terminal and a record in its log.
- A browser that has a web view connected is in use, so its pairing does
  not end, however long it stays. No pairing has a longest life.
- The web monitor saves a browser's last use when the browser connects,
  once an hour while it stays connected, and when its last web view
  leaves. It only ever saves a time that has passed. A web monitor that
  ends without warning therefore leaves a last use that is too early, by an
  hour at most, and such a pairing can only end sooner for it.
- The same file holds, for each paired browser, the identifier of the
  session it showed last, so that a page the user opens goes there. It holds
  no session's name, title or content, and the browser keeps none of it. It
  signs nobody in ([THR-15](#thr-15)), and only the user can read the file.
  It goes when the pairing is revoked or expires, and a browser that is
  paired anew starts without one.
- Time in which the web monitor does not run, or the serving machine
  sleeps, is time without use. A pairing that was unused for its days when
  the web monitor starts ends then.
- **Stated limit:** the days are counted in whole seconds on the serving
  machine's own date. A date that is set forward ends unused pairings
  early, and a date that is set back keeps them longer by as much.
- **Stated limit:** a passkey has no such bound. It stays until the user
  removes it.
- The user can list and revoke paired browsers on the serving machine and
  in any web view, and revoke all of them even when the web monitor is not
  responding.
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
- A notification is held or not sent while the user is looking at a web view.
  The web monitor believes what a signed-in web view says of itself.
  **Stated limit:** so any paired browser can keep the other browsers from
  being notified. Revoking its pairing ends that.
- Any paired browser, and the serving machine, can turn another browser's
  notifications off. Nothing but the browser itself turns them on.
- A subscription lasts as long as its pairing. It is deleted when the pairing
  is revoked, forgotten or ends unused, and revoking everything deletes the
  key that sends as well. A browser is warned once, three days before its
  pairing would end unused, or when the web monitor next starts after that. **Stated limit:** a notification that was handed
  to a push service before the pairing ended may still be delivered.
- The address to send to comes from the browser. The web monitor sends only
  over HTTPS and never follows a redirect. It sends only to a host under a
  domain that Apple, Microsoft or Mozilla runs for push alone, to one of the
  hosts Google's push service is known by, or to a host the user lists by
  its exact name. A host is compared by its exact name in one form, where a
  subscription is taken and again for every send: lower case, with no dot
  after it and no port, and never an address written as numbers.
- A browser whose push service is on any other host cannot turn notifications
  on until the user lists that host. Nothing is sent there. The serving
  machine names the host, in its output and in `c2 web status`; a web view
  is told only whether notifications work. A host that the user lists is
  sent to as a known push host is: the list is the user's own word, and the
  web monitor does not check that a push service is there. A subscription
  whose host the user lists no more is kept and sent nothing.
- The web monitor accepts a push service's certificate only when it leads to
  a certificate authority in Mozilla's list. That list is compiled into the
  web monitor and is the same on Linux, macOS and Windows
  ([ADR 0024](../adr/0024-web-monitor-links-a-closed-list-of-crates.md)). The
  serving machine's own list of authorities is never used.
- **Stated limits:** the web monitor does not look up whether a certificate
  was revoked, and its list of authorities changes only with a climon2
  upgrade. On a network that replaces certificates with its own, and for a
  listed host that uses a private authority, notifications do not work.
  Nothing else is affected.
- RustCrypto's code encrypts each notification and signs what names the web
  monitor to a push service. A second library, AWS-LC, which Amazon
  maintains, does the HTTPS connection to a push service and nothing else.
- **Stated limit:** RustCrypto says of its code for signatures and for
  agreeing a key that it has never been independently audited, and that it
  has not been assessed for whether the time it takes depends on a secret.
  This is an accepted risk
  ([ADR 0024](../adr/0024-web-monitor-links-a-closed-list-of-crates.md)).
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
  credential, stores nothing and handles no page request. It shows the
  title and the body it was given, as text, and fixed words that name no
  session for anything that is not exactly what the web monitor sends.
- A notification names its session by one number, which the web monitor
  draws at random and keeps in memory only. A tap opens the web view at its
  own address, or brings an open one to the front, and the page hands that
  number to the web monitor, which acts on it only on a connection that
  has signed in ([THR-16](#thr-16)). The page takes the number out of its address at
  once, and keeps it nowhere. The web monitor then shows the session, as
  when the user chooses it in the sessions list. A number it never drew, a
  session that is gone, and a number from before the web monitor last
  started all give the sessions list, and the page is not told which it
  was. A browser that is paired no longer gets the pairing page.
- **Stated limit:** whoever holds a paired browser can use a tap to switch
  to another session. That grants nothing new, because the same browser can
  choose any session from the list.
- A push service that says that a subscription is gone ends it: the web
  monitor deletes it, and the browser makes another when it is next open, if
  its user still allows notifications. **Stated limit:** so a push service can
  end the notifications of its own browsers until then. It can also deliver
  nothing at all, and the web monitor cannot tell.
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
  markup, into script or into the address of a script
  ([THR-07](#thr-07)). There is one named exception, which a browser needs
  before it registers the notification script: it gives that script's fixed
  address whatever it is given, and the policy allows no second one.
- When the browser refuses the page something under the policy, the page
  tells the web monitor on the connection it has signed in on, and nowhere
  else: the policy names no address for reports ([THR-09](#thr-09)). The web
  monitor trusts nothing of such a report. It keeps the name of the rule
  and the origin that was refused, cleaned and cut, in its log, once for
  each distinct case of a connection, and counts the rest. No web view
  shows one. A report cannot fill the log, and nothing of a session, no
  path and no name is recorded with it.
- Every response also tells the browser which of its features the page may
  ask for. The page may read and write the clipboard, use passkeys, fill the
  screen and keep the screen awake, each at its own address only: a page of
  another site that the browser shows inside it gets none of them. Every
  other feature the list names is denied, the camera, the microphone and the
  location among them.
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
  that browser, and it is given no page to control. The page registers it
  when the user turns notifications on, and removes it when they are turned
  off, here or from anywhere else, and when the user has the browser forget
  its pairing. A browser that shows notifications without such a script
  gets none.
- **Stated limit:** the page removes the script when it next runs. A browser
  whose notifications were turned off from elsewhere keeps the script until
  the page is next open there. Until then the script can show only what a
  push service delivers, and the web monitor sends that browser nothing.
- The web monitor and the web view remove what an impostor left in a browser
  ([THR-19](#thr-19)). The web monitor answers a browser that asks for a
  worker's script other than the notification script with one that removes
  itself and reloads its pages. The page, each time it starts and before it
  signs in, removes every worker but the notification worker and empties
  the browser's page cache. A page that finds a worker in control of it
  does nothing else under that worker: no sign-in, no pairing and no
  request. It reloads once, when the browser lists no worker of another
  program after the page asked it to remove them, and the load that follows
  is under no worker. When one is still listed, or the browser does not say,
  or the page is still under a worker after that reload, or the tab allows
  no session storage, the page stops, and the document goes on saying that
  climon2 could not start and to clear the site's data. A page starts only
  under no worker, whatever the browser answered. Both happen only when the
  browser next reaches the web monitor, and neither undoes what was done
  before then: that is why such a browser is paired again
  ([Outside the model](#outside-the-model)).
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
- What was on its way when the connection dropped reaches its session once
  or not at all, and is never sent again. The web monitor gives a session
  nothing more of a web view once it has found that web view's connection
  lost, which it does within 15 seconds.
- A page that connects again by itself is given back only the session that it
  had itself, and only if no other web view or client had it since. It takes
  nothing from anybody. The web monitor tells the page from other tabs by a
  random identifier that the page makes and keeps in its memory alone. The
  identifier signs nobody in, and counts only for the paired browser that the
  connection signed in as.
- After ten minutes without a connection the web view discards the session
  content, the list of sessions and the toasts it holds
  ([THR-10](#thr-10)). A browser that was revoked while it could not be
  reached therefore shows nothing of the user's sessions ten minutes after it
  lost its connection. The ten minutes count from the last thing that the
  page received. What is discarded is removed from the document and from the
  page's memory, not hidden, and the page goes on trying to connect.
- The page keeps two things past those ten minutes, so that it can come back
  to its session: the random identifier that tells it from other tabs, and
  the session reference of the session it showed last. Neither says anything
  of a session, and a browser that is no longer paired gets nothing for
  them.
- It also keeps the user's own text in the memory of its script, so that a
  long loss costs them no work: what they wrote in the composer, the page's
  field for text of several lines, what they inserted from it, by session
  reference, and a session's name or note that they changed and that is not
  saved, by session reference too. A note that was changed holds what the user
  left of the stored one. The page shows none of it until it is connected again,
  with one exception, which the next item states. Whoever
  can read the memory of the user's browser can read it.
- A page that was left behind by an upgrade and holds such text, not inserted
  or saved, does not reload itself. It discards everything else at once and
  shows that text, however long it waits, until its user reloads or leaves the
  page. It would otherwise be lost: that page never connects again. Whoever
  can see the screen can read the text. It is not stored.
- A page that was asleep measures those ten minutes by the clock when it
  wakes, before it shows anything else. The browser decides when a page that
  wakes first runs its script, so the picture that the browser itself kept
  of the page may be on the screen for that moment.
- When the web monitor refuses a browser because its pairing was revoked or
  has expired, the web view discards everything it holds at once, drafts
  included, and shows only the pairing screen ([THR-01](#thr-01),
  [THR-02](#thr-02)).
- A refusal never removes the browser's credential. Only a completed pairing
  replaces it, and only the user's own "Forget this browser" deletes it
  ([THR-19](#thr-19)).
- When the user navigates away, the page closes its connection and discards
  everything it holds, drafts included, so a copy the browser keeps for its
  Back button holds no session content. A restored copy loads afresh, which
  counts as the user opening the page.
- The page otherwise reloads itself after an upgrade. Across that one reload it keeps a
  marker in the tab: that it reloaded itself, and the identifier of the
  session it was showing. The marker holds no session content, is deleted
  when read, and is the only thing the web view keeps for a reload. It proves
  nothing: the next page signs in as any other, and by the marker it can take a
  session from nobody. A page
  that reloads to be rid of an impostor's worker ([THR-19](#thr-19)) keeps
  a like marker across that reload, which says only that it reloaded.

One limit is stated: a phone keeps its own picture of a page for its app
switcher, and the web view cannot clear it.

## How the web monitor restarts for an upgrade

Built by
[The web monitor restarts itself in place when a new version is installed](https://github.com/jackgeek/climon2/issues/1415).
When a new version of climon2 is installed, a running web monitor starts
that version's web monitor in its own place, at once. What follows holds on
macOS, Linux and Windows. On Windows the new web monitor is another process,
which the old one starts and waits for
([#1438](https://github.com/jackgeek/climon2/issues/1438)).

- The port never closes and the home stays locked. The new web monitor is
  handed the two listeners and the lock of the old one, and no other
  program gets them. So no other program and no other OS user can take the
  port during a restart, and no second web monitor can start.
- The new web monitor checks what it is handed. The lock must be the one on
  its own home's lock file, and each listener must listen on a loopback
  address of the machine, all on one port. If not, it does not start, and
  nothing falls back to the old version.
- Every web view is closed and signs in again, as after any lost
  connection. The new web monitor reads its files again, so every pairing
  is as it was, and a browser that was revoked stays revoked.
- Every session that the web monitor controlled is yielded at once.
- One thing of a session passes to the new web monitor: which control
  period the web monitor had, with the session's reference. With it the
  new web monitor asks for control again when a web view shows the
  session, and the session daemon grants that only if nobody controlled
  the session since. Nothing else of a session passes: no content, nothing
  that was typed, no credential and no pairing code.
- The new web monitor reads the settings again
  ([#1416](https://github.com/jackgeek/climon2/issues/1416)). A public
  address that they no longer give is not served from then on, and the web
  views there are closed. The flags of `c2 web` stay over the settings, and
  the port stays the one that is open.
- What passes stays in the operating system's memory between the two
  programs. It is never in a file, a command line or the value of an
  environment variable.
- On Windows a process that waits serves nobody, sends no notification and
  holds neither a listener nor the lock. It ends with the web monitor that
  serves. [THR-14](#thr-14)'s one action stops the one that serves and never
  one that waits, and stops nothing while it is not certain which that is.
- The web monitor believes its own environment as it believes its own
  command line. Whoever can set either already acts as the user
  ([Who is trusted](#who-is-trusted)). A control period that is wrong gains
  nothing, because the session daemon decides.

A user must accept these limits:

- The new web monitor does not know which page had a session. The first
  web view of any paired browser that comes back to the session, or is
  opened on it, has it again without a request, if nobody controlled it
  since. Every paired browser is the user's own
  ([Who is trusted](#who-is-trusted)).
- A pairing code that is out ends with the restart, and so does a pairing
  that waits for its approval. The user starts it again.
- What `c2 web status` counts starts again from nothing.
- While the settings have a mistake the web monitor does not restart. The old
  version keeps serving, with the settings it has, so that an unfinished edit
  locks nobody out. A security fix in the new version is then not in use, and
  only the web monitor's terminal and log say so. The user corrects the
  settings, or stops the web monitor.
- A mistake that only the new version finds ends the web monitor, which says
  why.
- For a moment during the restart the commands of `c2 web` find no web
  monitor, though the home stays locked.
- A web monitor that is stopped or killed remembers nothing. After it, the
  user takes control of a session again.
- The control periods of at least 100 sessions pass. A web monitor that
  controlled more may leave the rest to the user to take again.
- On Windows the old web monitor must still run when the new one takes over.
  When something ends it in that moment, the web monitor has stopped, and the
  user starts it again.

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
- What happens to a session is recorded by the session's identifier only:
  that a web view shows it, that it passed between web views, that control
  was gained or lost, that a Kill or a Delete was asked for, and that a
  clipboard copy was handed over, with its size.
  Session names, titles, annotations and content, what the user types and
  what they copy appear in no record.
- A web view's last record says why its connection is over and holds
  counters: how long it was connected and how much it carried. They are
  numbers.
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
  connected takes the place of one that cannot be seen, or else of one that
  can, and of either kind of the one used least recently; a page that
  reconnects by itself never takes a place. Every web view is the user's own,
  so this bound guards against forgotten tabs, not against an adversary.
- What a session or a relay writes is untrusted, so what the web monitor holds
  for one web view has a fixed size however much a session writes. A screen
  too large for that size is not shown in the web view. All of it is reserved
  in the web monitor's memory limit when the web view connects, and a web view
  that does not fit is refused.
- A slow browser is never disconnected for being slow, and never slows a
  session or another web view.
- A web view whose connection is lost keeps its session for 15 seconds, and
  the session is sent nothing in that time. At most 16 web views are waited
  for at once. A browser whose pairing is revoked is not waited for, and a
  session that comes back to a web view by itself is never taken from
  another client.
- One paired browser receives at most five notifications a minute, then one
  that says more events occurred. A session does not repeat that it needs
  attention until the user has looked at it. The notification of a new
  pairing is never held back ([THR-05](#thr-05)).
- With the [bell](../../crates/climon2-web/README.md#the-bell) on, which it is
  not by default, a toast about a session or its end makes at most one short
  sound, in a web view that has the user's focus. The sound says nothing of
  what the session holds. The browser makes it from numbers of the page's own,
  so nothing is fetched and the page's content security policy allows no new
  source.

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
- A web view shows a mark for each digit typed, never the digit, and has
  nothing that shows the digits. It keeps the PIN nowhere in the browser
  ([THR-10](#thr-10)): the field is no part of a form that a browser
  remembers, and the page's own logic holds the PIN only to send it. The
  field is emptied when its form closes, when the relay is added, and when
  the connection to the web monitor is lost, and takes no PIN while the
  connection is lost.
- The web monitor uses the PIN for the one attempt it was sent for, and
  keeps it nowhere afterwards.
- Adding a relay belongs to the web monitor once a web view asked for it. It
  ends the same when that web view is gone, and its outcome is recorded.
  One relay is added at a time: a second request meanwhile is refused, from
  any web view, and begins nothing.
- A web view names a relay by its key, never by its name. A request about a
  relay that was forgotten meanwhile changes nothing, and its web view is
  told that the relay is no longer remembered.
- Every change a web view makes to a relay is recorded in the general log
  with the browser ID of the paired browser that made it, and so is one that
  was asked for and not made. Adding and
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
  the order of the text beside it ([THR-07](#thr-07)). The same holds for
  what another browser or a passkey is called, and for every other place a
  web view shows such text: the page keeps one list of those places, and a
  test fails when a place is not on it. One limit is stated: a session's
  name and title together, `name • title`, are one text, and are not kept
  apart from each other.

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
  is shown as not set ([THR-07](#thr-07)). The session is still listed, and
  nothing of the value that failed is sent to a browser. The monitor ends
  the connection on which such a value came, so the session may show as not
  connected, with its other annotations not set either. The check is made
  for every message that carries one of the three: a session's row, and the
  label of a notification, which is made from that row.
- A colour reaches the page only as one of sixteen known names. Anything
  else is no colour.
- Whoever may see a session may change its annotations: any web view of a
  paired browser, whichever session it shows and whether or not it controls
  one. Of two saves the last one a session daemon takes wins, and every web
  view is told the stored value.
- A web view shows a name and a note as plain text wherever they appear. They
  cannot change the order of the text beside them, and an address written in
  a note is not a link ([THR-07](#thr-07)).
- A name and a note are never put in the page's title, in an address or in
  the browser's storage. Text the user has typed but not saved stays in the
  open page's memory only ([THR-10](#thr-10)).
- The web monitor applies the same limits to a name, a note and a colour
  that a web view sends, before the session daemon sees them. A value that
  fails reaches no session. The refusal names the field and never repeats
  the value, and the web monitor writes no name and no note to its log.
- When a session daemon or a relay refuses a save, or does not answer, the
  web view is told why in that party's own words. They are untrusted too:
  the web monitor cuts them to a fixed length and the web view shows them as
  plain text ([THR-07](#thr-07)).
- Every field of a web view that the user types into, whatever it is for,
  asks the browser not to remember, suggest, correct or spell-check what is
  typed.

One limit is stated: that last point is a request. The browser and the
device's keyboard are the user's own, which this model does not defend
against, and either may keep or learn words typed into a page whatever the
page asks. A user who does not want typed words kept turns those features off
in the browser and in the keyboard's settings.

## How clipboard copies are handled in a web view

Decided in
[ADR 0023](../adr/0023-clipboard-copy-is-held-by-the-session-daemon-and-pulled.md)
and on
[Define how a web view fetches a session's clipboard copy](https://github.com/jackgeek/climon2/issues/1263).
A [clipboard copy](../../GLOSSARY.md#status-and-attention) is text that a
program in a session copied. It may be a password or a key, and it is
supplied by the session, so it is untrusted like everything else a session
supplies.

- The session's daemon alone holds a copy. Until a web view asks for it, the
  web monitor and every browser know its number and its size and nothing
  more. A toast that announces a copy names the session and the size, never
  the text.
- A copy is fetched only when a web view asks for it, which the page does
  only on the user's own command. It is sent to that web view and to no
  other, whatever else is connected.
- The web monitor has room for one copy at a time, of at most
  `monitor.limits.payload.clipboard_kib`. A larger one is refused from its
  announced size, before any of it is fetched. A later request, in any web
  view, takes the place of an earlier one, which is told so.
- A web view gets the whole copy, exactly as the session copied it, or none
  of it that it may use. A copy that is not valid text is refused and never
  changed to make it valid. The page uses nothing of a copy before the web
  monitor says that all of it came.
- The web monitor drops a copy once its last part is made, and when the
  fetch, the sending or the connection ends in any other way. A fetch that
  a lost connection ended is not carried on by another connection.
- No copy, and no part of one, is written to a log, to a file or to the web
  monitor's terminal, or put in an error. An error says why in fixed words
  and sizes.
- Asking for a copy changes nothing else: it takes control of no session
  and acknowledges no attention.
- The page writes a session's copy to the device's clipboard only by the
  command **Copy session clipboard**, which the user runs with a key or a tap. The
  write begins inside that key press or tap. No toast, no tap on a toast and
  no message of the web monitor begins one.
- The device's clipboard is given the whole copy or nothing. The page holds
  a copy only until the browser has taken or refused it, shows it nowhere,
  and names it in no notice. A copy that the browser refuses is dropped, and
  only the command fetches it again.
- The command cannot run in a browser that has no function to write the
  clipboard, nor while the connection is lost. Nothing is fetched then.

Three limits are stated. Any web view of a paired browser may fetch the copy
of any session that is listed, whichever session it shows and whether or not
it controls one: a paired browser is trusted with every session
([Who is trusted](#who-is-trusted)). While a copy is sent, its bytes are in
the web monitor's memory and in the messages on their way to the browser,
which the [transport](../../GLOSSARY.md#web-monitor) carries. And once a
page has a copy, what the browser, the device's clipboard and the other
programs on the device do with it is outside this model.

## Copies of selected text from a web view

Decided on
[Snapshot mode in the web view, and Copy selection](https://github.com/jackgeek/climon2/issues/1986).
**Copy session clipboard** is not the only act that writes the device's
clipboard. The command **Copy selection** and the page's copy panel write it
too, with text that the user sees and by their own act. Copy selection copies a
[text selection](../../GLOSSARY.md#restoration-and-presentation), or in
[Snapshot mode](../../GLOSSARY.md#restoration-and-presentation) the whole
picture of the page when nothing is selected.

- The page writes the clipboard only when the user runs the command, or uses
  the browser's own Copy. No selection alone, no session and no message of the
  web monitor begins a write.
- A copy is plain text and holds what is shown. A concealed cell becomes a
  space, and characters that draw nothing are left out.
- A copy holds only text that was shown selected. When a session has changed
  the selected cells, the selection ends and nothing is copied. A cell that is
  written again with the same text is not noticed.
- In Snapshot mode the picture is made once, of what the page showed. Nothing
  that a session, a relay or the web monitor sends afterwards changes it or
  what a copy of it holds.
- While the mode is on no mouse reaches a session. A key or a paste first ends
  the mode and only then goes on, so nothing is typed at a session that the
  user cannot see.
- The picture is in the page's memory alone. It goes when the mode ends, when
  the browser is signed out or revoked, and with everything else of the page
  ten minutes after the connection was lost ([THR-10](#thr-10)).

Three limits are stated. A copy can hold text of a session or a relay, which
are untrusted, beside the page's own; pasting it anywhere is the user's own
act. A copy has no limit of its own on its size: it is at most what the page
holds. And what the device does with a copy is outside this model.

## The web monitor on Windows

Decided on
[the amendment that brought Windows into the specification](https://github.com/jackgeek/climon2/issues/1300#issuecomment-7846537525)
and recorded in
[ADR 0025](../adr/0025-web-monitor-windows-security.md). The goals above hold
on Windows unchanged. What differs is how the serving machine keeps other OS
users out:

- Windows has no file modes. The web monitor's files and the folders that
  hold them carry climon2's private descriptor: the user as owner, and an
  access list that names that user alone. The web monitor checks it before
  each use and refuses a file or folder whose descriptor differs. It never
  repairs one. The two files that the user may write by hand, for
  preferences and key bindings, are not refused: they let nobody in.
- The socket that `c2 web`'s commands use is in the runtime directory, which
  carries the same descriptor. On macOS and Linux the web monitor also checks
  that each connection comes from the same OS user. Windows does not report
  who connected, so on Windows the directory's descriptor is the only
  barrier, as it is for a session daemon. It is checked when `c2 web` starts
  and when a command connects, not at each connection the web monitor takes.
- [THR-14](#thr-14)'s one action stops a web monitor that does not answer.
  Windows does not report which process that is either, so there it is known
  by the process ID and the creation time in the web monitor's own state
  file, while the home's lock is held. When these do not agree, nothing is
  stopped and the command says so. No browser can connect again even then,
  but a web view that is connected may stay so until the user stops the web
  monitor.
- The web monitor binds its two loopback addresses so that no other program
  can listen on them at its port while it runs. When it restarts for an
  upgrade the port never closes, so no other OS user can take it then.
- The web monitor changes no firewall rule and registers nothing with
  Windows.

A Windows user must accept these limits:

- An administrator, and anyone else whom Windows lets read every file, such
  as a Backup Operator, can read the files and use the socket whatever the
  descriptor says.
- A roaming profile copies the climon2 home, and the web monitor's files
  with it, to the domain's profile server at each sign-out. Whoever can read
  that copy can read them. [THR-15](#thr-15) and [THR-16](#thr-16) say what
  the files are worth: they let nobody in, and a notification carries no
  authority.
- A user who chooses the runtime directory must put it where no other user
  can replace it, because nothing on Windows stands behind the directory.

The Windows facts these decisions rest on
[have been measured](../research/windows-web-probes.md), on Windows 11 for
ARM64 and on Windows Server 2025. A phone reading the QR code, a sign-out
and a shutdown have not. A measurement that contradicts a decision reopens
it.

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
page's title. Its rules for the browser's clipboard are in
[Copies of selected text from a web view](#copies-of-selected-text-from-a-web-view).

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

## Decisions still open

These goals constrain a ticket that is not yet resolved:

- [Define the transport plugin contract](https://github.com/jackgeek/climon2/issues/654)
  limits what a faulty plugin can do.
