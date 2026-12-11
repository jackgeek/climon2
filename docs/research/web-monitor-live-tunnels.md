# Web monitor: dev tunnel and ngrok behaviour, measured on live tunnels

Resolves [Verify dev tunnel and ngrok behaviour against live tunnels](https://github.com/jackgeek/climon2/issues/660).
Measured on 2026-12-11 from a Linux host and an iPhone, both on the same home
network. Every statement below is an observation of a live tunnel, not a
reading of documentation, unless it says otherwise. It checks the rules that
[Define transport security and reachability for the web monitor](https://github.com/jackgeek/climon2/issues/235)
set from documentation alone.

## Method

- `devtunnel` CLI 1.0.2214 (service 1.0.2213, cluster `eun1`), signed in with a
  personal Microsoft account. `ngrok` agent 3.39.14 on the free plan with the
  account's free static domain.
- Upstream: [`web-monitor-live-tunnels/probe.ts`](web-monitor-live-tunnels/probe.ts),
  a Bun server on `127.0.0.1` that logs every request's headers, echoes them at
  `/echo`, and accepts a WebSocket at `/ws`. It sends no WebSocket pings and
  never closes a connection itself.
- Clients: `curl` and a Bun WebSocket client with chosen `Origin` and forwarded
  headers; Safari on an iPhone (iOS 18.7, Safari 27.2) driving
  [`page.html`](web-monitor-live-tunnels/page.html), in a tab and as a Home
  Screen web app.
- Three dev tunnels: anonymous with `--host-header unchanged --origin-header
  unchanged`; anonymous in the default mode; private (no anonymous access) with
  unchanged headers.
- Client IP addresses and the ngrok domain are redacted.

## Dev tunnel

### Headers with `--host-header unchanged --origin-header unchanged`

| Header upstream | Value |
| --- | --- |
| `Host` | the public address, `<id>-<port>.eun1.devtunnels.ms`, no port |
| `Origin` | exactly what the client sent: `https://<public address>` for a same-origin page, `https://evil.example` for a hostile one |
| `Referer` | unchanged |

The same holds on the WebSocket upgrade. Safari sent `Origin` on the same-origin
`POST` and on the WebSocket, and not on the same-origin `GET`.

### Headers in the default mode

- `Host` becomes `localhost:<port>`.
- An `Origin` equal to the tunnel's own public origin becomes
  `http://localhost:<port>`.
- **Any other `Origin` passes through unchanged.** `https://evil.example`
  arrived as `https://evil.example`; so did another dev tunnel's origin. The
  rewriting is not a blanket rewrite to localhost.
- A client that itself sends `Origin: http://localhost:<port>` is passed
  through, and is then indistinguishable from the rewritten same-origin case.
- `Referer` is not rewritten.

### Forwarded headers (both modes)

The relay adds `X-Forwarded-Host` (the public address), `X-Forwarded-Proto:
https`, `X-Forwarded-For`, `X-Real-IP`, `X-Request-Id` and
`Proxy-Connection: Keep-Alive`.

| Client sends | Upstream sees |
| --- | --- |
| `X-Forwarded-Host: spoof.example` | the real public address (overwritten) |
| `X-Forwarded-For: 1.2.3.4` | `1.2.3.4`, and `X-Real-IP: 1.2.3.4` (trusted from the client) |
| `Forwarded: host=spoof.example` | header dropped |
| `X-Original-Host: spoof.example` | passed through |
| `Cookie`, `Authorization` of the application | passed through |
| the relay's own cookies, `X-Tunnel-Authorization` | stripped |

So `X-Forwarded-Host` is reliable behind a dev tunnel and the client address
headers are not.

### What the relay adds to responses

A `Set-Cookie` for `.Tunnels.Relay.WebForwarding.Cookies` (`Secure;
SameSite=None; Partitioned`) on the application's own origin, `X-Robots-Tag`,
`Referrer-Policy: same-origin`, rate-limit headers (1500 requests a minute per
port) and `Cache-Control: no-cache,no-store` were seen on proxied responses.

### First visit: the warning page

On an anonymous tunnel, any request whose `Accept` contains `text/html` gets a
Microsoft page instead of the application ("You are about to connect to a
developer tunnel at … This warning will only be shown once per tunnel", with
Continue and Report buttons) with status 200. Continue sets the cookie
`tunnel_phishing_protection=<tunnel id>` for 365 days and reloads. The request
header `X-Tunnel-Skip-AntiPhishing-Page` also skips it. Requests without
`text/html` in `Accept` (a script's `fetch`, a WebSocket upgrade, a `POST`
from `curl`) are never intercepted. The user agent does not matter.

### Private tunnels and sign-in

- Without credentials every request gets `302` to
  `global.rel.tunnels.api.visualstudio.com/auth/aad`, which redirects to
  `login.microsoftonline.com`. A WebSocket upgrade fails. Nothing reaches the
  upstream.
- A request carrying `X-Tunnel-Authorization: tunnel <connect token>` reaches
  the upstream; the header is stripped.
- **Sign-in failed in Safari on the iPhone.** Opening the private tunnel in a
  Safari tab produced the prompt `Do you want to download "aad" on
  "global.rel.tunnels.api.visualstudio.com"?` and no sign-in page; the owner
  could not sign in at all, so no request reached the upstream. The same
  redirect fetched by `curl` with Safari's user agent is an ordinary empty
  `302` to `login.microsoftonline.com`, so the cause was not found. This is
  worse than the earlier report that sign-in fails only in a Home Screen web
  app; the Home Screen case could not be tested separately.
- Consequence: on this iPhone a dev tunnel was usable only with anonymous
  access.

### Detecting anonymous access from the CLI

`devtunnel show <id> -j` returns `accessControl`: an entry of type `Anonymous`
with scope `connect` for an anonymous tunnel, and `[]` for a private one.
`devtunnel access list <id>` prints the same. Each port also reports
`{Inherited: +Anonymous [connect]}`.

### Address stability and expiry

- A tunnel made with `devtunnel create` and a port made with `devtunnel port
  create` kept the same address after `devtunnel host` was stopped and started
  again. While no host is connected the address answers `404`.
- `devtunnel show -v` reported `expiration` as 30 days after the latest use,
  not after creation (created 22:44, expiration read at 23:04 was 30 days from
  23:04). An unused tunnel therefore lapses after 30 days; `-e` sets another
  period.
- `devtunnel limits`: 5 GB of bandwidth per user per month.

### WebSocket lifetime

| Traffic | Result |
| --- | --- |
| none after the first message | closed at 100.0 s and 100.1 s (two runs), no close frame, code 1006 at the client |
| one echoed message every 80 s | still open after 8 minutes |
| one echoed message every 20 s | still open after 19 minutes |

The relay closes a WebSocket that is silent for 100 seconds. No maximum
duration was reached in the time measured.

## ngrok (free plan)

### Headers

- `Host` is the public domain and `Origin` is passed through unchanged, hostile
  ones included, on HTTP and on the WebSocket upgrade. No flag is needed.
- ngrok adds `X-Forwarded-For`, `X-Forwarded-Host`, `X-Forwarded-Proto: https`
  and `Accept-Encoding: gzip`.

| Client sends | Upstream sees |
| --- | --- |
| `X-Forwarded-Host: spoof.example` | **`spoof.example`** (the client's value is kept) |
| `X-Forwarded-For: 1.2.3.4` | the real client address only |
| `X-Forwarded-Proto: http` | `https` |
| `X-Real-IP`, `X-Original-Host` | passed through |
| `Forwarded: host=…` | header dropped |
| `Cookie`, `Authorization` | passed through, including ngrok's own `abuse_interstitial` cookie |

So behind ngrok `X-Forwarded-Host` is whatever the client chose. Under the
rule that forwarded headers can only tighten, a spoofed value only gets the
request refused.

### Static domain

The account has one free static domain (`<three-words>.ngrok-free.dev`),
assigned by ngrok, not chosen. `ngrok http <port> --url <domain>` served on it.
Stability across days was not measured.

### The free-plan warning page

A request whose `User-Agent` looks like a browser gets a page with status 200
and `ngrok-error-code: ERR_NGROK_6024`: "You are about to visit <domain>,
served by <the agent's public IP address>. This website is served for free
through ngrok.com…". The trigger is the user agent, not `Accept`; `curl`'s
default user agent is not intercepted. Visit Site sets the cookie
`abuse_interstitial=<domain>`, which is then forwarded upstream on every
request. The request header `ngrok-skip-browser-warning` skips the page.

**The page shows the agent's public IP address to any visitor**, and every
proxied response carries it in an `ngrok-agent-ips` header. Anyone who learns
the address of a free ngrok tunnel learns the IP address of the machine
running the web monitor.

### WebSocket lifetime

| Traffic | Result |
| --- | --- |
| none after the first message | closed at 300.1 s (one run), no close frame, code 1006 |
| one echoed message every 20 s | still open after 8 minutes |

## Safari on an iPhone, through both tunnels

Identical through the dev tunnel and ngrok.

- **Secure context:** `isSecureContext` is true.
- **Passkey:** created with `rp.id` set to the tunnel's host name, resident
  key and user verification required; `authenticatorAttachment` `platform`,
  transports `internal, hybrid`. Used straight away in the tab. The same
  passkey was then used from the Home Screen web app.
- **Non-exportable key:** an ECDSA P-256 key generated with `extractable:
  false` and stored in IndexedDB signed after a page reload; exporting it was
  refused with `InvalidAccessError`.
- **The Home Screen web app does not share the tab's storage.** It found no
  stored key and generated a new one. A browser paired in a Safari tab is
  therefore a different browser from the Home Screen web app on the same
  phone; passkeys are the only thing they share.
- **Persistent storage:** `navigator.storage.persist()` returned false in the
  tab and true in the Home Screen web app. Survival of the key over days, and
  Safari's seven-day eviction of script-written storage in a tab, were not
  measured.
- **Model name:** none. `navigator.userAgentData` is absent,
  `navigator.platform` is `iPhone`, and the user agent is
  `Mozilla/5.0 (iPhone; CPU iPhone OS 18_7 like Mac OS X) AppleWebKit/605.1.15
  (KHTML, like Gecko) Version/27.2 Mobile/15E148 Safari/604.1`. The most a
  page can say is "iPhone" and "Safari".

## What this means for the decided rules

- Rule 9 (dev tunnels need `--host-header unchanged --origin-header unchanged`)
  holds: with the flags the web monitor sees the true `Host` and `Origin`.
- The default mode is weaker than assumed in one way and stronger in another:
  a hostile `Origin` still arrives as itself, but the same-origin case is
  rewritten to localhost, which the `Host` rule would accept without the
  address being listed. It stays unsupported.
- Rule 7 (forwarded headers can only tighten) is needed: ngrok lets a client
  choose `X-Forwarded-Host`.
- The browser protocol must send something more often than every 100 seconds, or a dev tunnel drops the WebSocket; under 300 seconds
  for ngrok.
- A private dev tunnel could not be used from the iPhone at all, so the phone
  case rests on anonymous access plus the web monitor's own pairing.
- A free ngrok tunnel discloses the host's IP address.
- Pairing must treat a Safari tab and the Home Screen web app as two browsers.

## Not measured

- Maximum WebSocket duration beyond the times above.
- Dev tunnel sign-in in a Home Screen web app, separately from Safari, and why
  Safari offers a download.
- Storage survival over days in Safari.
- Android and desktop browsers' model names.
- Whether the ngrok static domain survives long disuse.
