# Threat model

**Agreed specification, not implemented**, from
[Define the web monitor threat model and security goals](https://github.com/jackgeek/climon2/issues/234),
part of
[Chart the web monitor specification](https://github.com/jackgeek/climon2/issues/229).

This document says who climon2 defends the user against, who it trusts, and
what it promises. It covers the
[web monitor](../../GLOSSARY.md#web-monitor): the planned program, run by
`c2 web`, that shows the user's sessions in their browsers. The browser side
is the [web view](../../GLOSSARY.md#web-monitor). A web view can do everything
a monitor can, including typing into a session, so whoever controls a web view
has a shell as the user.

Two other boundaries have their own records and are not repeated here:

- **Session daemons** listen on sockets in a directory only the user can
  open. On Linux and macOS each daemon also checks that every connection
  comes from the same OS user; on Windows the directory's access control is
  the only barrier
  ([ADR 0003](../adr/0003-platform-and-shell-seams.md)).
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

## Who is trusted

| Party | Trusted with |
|---|---|
| A paired browser and the web monitor | Everything. |
| The transport provider, if the chosen transport has one | Reading and altering all traffic, including the page's own script. The web monitor says so when it starts. No other third party is ever trusted. |
| An installed transport plugin | Running as the user, as code the user chose to install. What it passes on from a provider, such as who a visitor is, is trusted only as much as that provider. |

A provider is trusted because nothing climon2 does in the browser could
prevent it: the script that would do the protecting arrives through the
provider.

## Outside the model

climon2 does not defend against:

- the user's own compromised browser, device or OS account;
- root or an administrator on the serving machine;
- a malicious or compromised transport provider;
- anyone using a browser profile the user paired, including an unlocked stolen
  phone, until the user revokes it;
- a flood of traffic that makes the web monitor unavailable;
- someone who sees a pairing code over the user's shoulder and uses it first.
  The user is told of the pairing ([THR-05](#thr-05)); the race itself is not
  prevented.

## Adversaries

Each of these must be powerless without a credential:

| Adversary | What they can do |
|---|---|
| Anyone on the internet | Reach the web monitor's port. No goal may rely on the transport's own sign-in, which may be absent. |
| Anyone on the network path outside the chosen transport | Read and alter traffic there. |
| Other OS users, on the serving machine and on a device running an SSH forward | Connect to local ports, and take over a port the web monitor has stopped using. |
| Hostile pages in the user's browser | Send requests to the web monitor from another site. This includes neighbouring origins: other people's tunnels under the provider's domain, and other local web applications on `localhost`. |
| A malicious relay | Supply any output, title, session name, note or machine name for its own sessions. |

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
no session content beyond the open page's memory.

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
usable form.

## How the web monitor is reached

Decided on
[Define transport security and reachability for the web monitor](https://github.com/jackgeek/climon2/issues/235)
and recorded in
[ADR 0015](../adr/0015-web-monitor-serves-plain-http-on-loopback.md):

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
[ADR 0016](../adr/0016-web-credential-is-a-non-exportable-signing-key.md):

- The credential is a signing key that the browser generates and cannot
  export. The web monitor stores only its public key and has the browser sign
  a fresh challenge on every connection.
- Pairing uses a **pairing code**: a one-time code started on the serving
  machine or in a paired browser, valid for two minutes, cancelled after five
  wrong guesses, typed or scanned as a QR code.
- Each pairing is confirmed where it was started by comparing a **check
  number**: a short number derived from the new key that both sides show.
  Someone who saw or phished the code cannot complete the pairing.
- A passkey, opted into after pairing, lets a browser pair again without a
  code. The web monitor stores only its public part.
- A pairing ends after 30 days without use. The user can list and revoke
  paired browsers on the serving machine and in any web view, and revoke all
  of them even when the web monitor is not responding.
- Pairing by authenticator-app code (TOTP) is not offered, so THR-15 has no
  exception today.

## Decisions still open

These goals constrain a ticket that is not yet resolved:

- [Define the transport plugin contract](https://github.com/jackgeek/climon2/issues/654)
  limits what a faulty plugin can do.
