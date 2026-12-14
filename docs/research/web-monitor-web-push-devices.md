# Web monitor: Web Push, measured on real devices through live tunnels

Resolves [Try Web Push on real devices through live tunnels](https://github.com/jackgeek/climon2/issues/1012).
Measured on 2026-12-14 from a Linux host and an iPhone on the same home
network. It checks what
[Define native notifications for a web view that is not in front](https://github.com/jackgeek/climon2/issues/927)
and
[Define how the web view's assets are served and hardened](https://github.com/jackgeek/climon2/issues/1014)
decided from sources alone. Every statement is an observation of a run unless
it says otherwise. The runs of 2026-12-13 were void and nothing here comes
from them.

## Method

- Sender and page: [`probe.ts`](web-monitor-web-push-devices/probe.ts), a Bun
  1.3.10 server on `127.0.0.1` that encrypts by RFC 8291 and signs by RFC 8292
  (checked against the RFC 8291 test vector), with
  [`page.html`](web-monitor-web-push-devices/page.html), a guided run of nine
  steps whose answers go to the probe's log, and
  [`sw.js`](web-monitor-web-push-devices/sw.js), a small worker registered
  from `/push/`, a folder that holds no page.
- Every notification was sent in the declarative format (`web_push: 8030`)
  with `Urgency: high`, `TTL: 3600`, no `Topic`, padded to one size, and a
  `navigate` address that is the page's own with a number in the fragment.
  Two extra kinds are not declarative: one the worker shows nothing for, and
  one the worker shows itself with a `tag`.
- Tunnels: `devtunnel` CLI 1.0.2214 hosting with `--host-header unchanged
  --origin-header unchanged`, once with anonymous access and once private;
  `ngrok` agent 3.39.14 on the free plan.
- Devices: an iPhone on iOS 27.2.1 (Safari 27.2, Chrome 159), as a Home Screen
  web app; Chromium 155 on Linux, in a window and headless
  ([`drive-ngrok-cookie.ts`](web-monitor-web-push-devices/drive-ngrok-cookie.ts)).
- "The owner saw" marks what was read from a screen and answered on the page
  or told to the session. Everything else is from the probe's log.
- Tunnel addresses and the client IP address are left out. The probe's signing
  key and the subscriptions were deleted afterwards, and the tunnels closed
  and deleted.

## Runs

| Run | Device | Address | Subscription |
| --- | --- | --- | --- |
| 1 | iPhone, Home Screen web app | anonymous dev tunnel | no worker |
| 2 | iPhone, the same web app | anonymous dev tunnel | worker |
| 3 | iPhone, a second web app | ngrok | worker |
| 4 | Chromium window | `http://localhost` | worker |
| 5 | Chromium, headless | ngrok, cookie then removed | worker |
| 6 | iPhone, the web app of run 1 added again | anonymous dev tunnel | worker, notifications shown by the worker |
| 7 | iPhone, a web app added from Chrome | private dev tunnel | no worker, then worker |
| 8 | Chromium window | private dev tunnel | worker |

## Subscribing

- **iPhone.** In a Safari or Chrome tab the page has no `Notification`, so
  permission cannot be asked there; in a Home Screen web app it can. The web
  app subscribed with no worker at all (`window.pushManager`), and also
  through the worker. Each web app added to the Home Screen is its own
  subscription, at `web.push.apple.com`.
- **Chromium.** Subscribed through the worker on `http://localhost` and on
  both tunnels. The address to send to was on the host `jmt17.google.com`,
  path `/fcm/send/…`, in all four Chromium subscriptions. The findings the
  decision used name `fcm.googleapis.com`.
- **A worker whose folder holds no page.** Registering, subscribing and
  delivery all worked on the iPhone and in Chromium with the worker at
  `/push/` and the page never under its control.
  `navigator.serviceWorker.ready` never settles in that arrangement; the page
  has to wait on the registration's own worker.
- Both services answered every send with `201`. Neither gave a subscription an
  expiry time. An HTTPS URL as the sender's contact was accepted by both.

## Delivery

- **iPhone, locked, web app in the background or swiped away:** every
  notification arrived, in all runs, and the owner saw each one.
- **Chromium, tab hidden or closed with the browser still running:** every
  notification arrived, the worker running within a second of the send. With
  every Chromium window closed nothing was tried.
- **A new Chromium profile** delivered its first notifications 19 seconds
  late, all at once, in one run and at once in the next.
- **Lock screen.** The owner could read the title and body on the locked
  iPhone. The phone's Show Previews setting is When Unlocked, under which an
  iPhone shows the text once it recognises its owner, so these runs do not
  show what somebody else sees on that lock screen.

## The declarative format

- **iPhone, no worker:** Safari showed each declarative notification itself.
- **iPhone, with a worker registered:** Safari still showed each declarative
  notification itself and did not run the worker for it. The worker ran only
  for the payloads that are not declarative.
- **Chromium:** does nothing with the format itself. The worker read the same
  payload and showed what it declares.
- A payload that is not declarative, sent to the iPhone subscription that has
  no worker, showed nothing, and the subscription went on working.
- Firefox and Chrome on Android were not tried.

## One notification per session

Two notifications with the same `tag`, the second sent 20 to 40 seconds after
the first and the first left alone:

| Where | Shown by | Result |
| --- | --- | --- |
| iPhone, runs 1, 2 and 3 | Safari, from the declarative `tag` | both listed (the owner saw two each time) |
| iPhone, run 6 | the worker, `showNotification` with `tag` | both listed (the owner saw two; the worker's own list held both) |
| Chromium, runs 4 and 5 | the worker | the newer replaced the older (the owner saw one; the worker's list held one) |

On this iPhone a newer notification did not replace the older one on either
path.

## A tap

- **iPhone, web app still running:** the same window came forward and its
  address changed to the notification's, fragment included, without the page
  loading again.
- **iPhone, web app swiped away:** the web app opened at the notification's
  address, fragment included (runs 2 and 3).
- **iPhone, a notification the worker showed (run 6):** the web app came
  forward, its address did not change, and the worker recorded no tap.
- **Chromium, page open:** the worker brought the existing window forward and
  told it the address; the fragment arrived.
- **Chromium, tab closed:** the worker opened a new tab at the address,
  fragment included.
- **An address on another site:** on the iPhone it opened inside the web
  app's own window; in Chromium, in a new tab.

## Tunnels

- **Warning pages.** The anonymous dev tunnel and ngrok each showed their
  warning page once, in the browser tab. The owner did not see it again inside
  either Home Screen web app, and the worker script loaded through both.
- **ngrok's cookie.** The warning page sets a cookie that lasts seven days.
  With the cookie removed in Chromium: the worker script's address returned
  the warning page instead, an update of the worker was refused and the
  installed worker stayed; the subscription stayed; notifications still
  arrived and were shown; opening the page showed the warning page again, and
  after "Visit Site" the page loaded with its fragment intact.
- **A private dev tunnel.** After signing in in Chrome on the iPhone and
  adding the page to the Home Screen from Chrome, the web app opened signed
  in, subscribed with no worker, received a notification while locked, and a
  tap came back to the page, not to a sign-in page. It then subscribed through
  the worker, so the worker script loaded past the sign-in. In Chromium on
  Linux, signed in, the same held. How long the sign-in lasts was not
  measured.

## Pushes that show nothing

Three payloads the worker shows nothing for, two seconds apart, then a visible
one:

- **iPhone with a worker (runs 2 and 3):** the worker ran for each of the
  three, the owner saw only the visible one, the subscription was still there
  after the web app was closed and opened, and one more notification arrived.
- **Chromium:** the same.
- More than three in a row was not tried.

## What this means for the decisions

Confirmed for [Define native notifications for a web view that is not in front](https://github.com/jackgeek/climon2/issues/927):

- One payload in the declarative format, with no worker in Safari and a small
  worker elsewhere (item 34).
- On an iPhone the button can only work in a Home Screen web app (item 25).
- A tap opens or brings forward the web view, and the number in the fragment
  survives (items 26 and 27), also past ngrok's warning page.
- Notifications work on `http://localhost` in Chromium (item 24).
- The browser shows whatever it receives (item 16).
- The worker script and the manifest load through both tunnels (item 35).

Confirmed for [Define how the web view's assets are served and hardened](https://github.com/jackgeek/climon2/issues/1014):
a worker in its own folder that controls no page is enough.

Contradicted:

- **Item 28, "at most one per session on a device".** True in Chromium. On the
  iPhone both notifications stay, whichever side shows them.
- **Item 30, "the known hosts".** Chromium's address was on a host the
  findings did not name. A list taken from documentation would have refused
  it.

Worth knowing, contradicting nothing:

- With a worker registered, Safari does not run it for a declarative
  notification, so nothing the worker does can change how those are shown or
  tapped on an iPhone.
- A worker's own tap handling was not seen to work on the iPhone.
- Once ngrok's cookie has gone, a tap lands on ngrok's warning page first.

## Not measured

- Chrome on Android: no phone was to hand.
- Firefox, Edge and desktop Safari.
- Delivery with every browser window closed, on a desktop.
- What a locked iPhone shows to somebody who is not its owner.
- More than three pushes in a row that show nothing.
- How long a private dev tunnel's sign-in lasts in a Home Screen web app, and
  what a tap does once it has gone.
- The lapsed ngrok cookie on the iPhone itself.
