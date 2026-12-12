# What Web Push requires and what a push service learns

Research for [Establish what Web Push requires and what a push service learns](https://github.com/jackgeek/climon2/issues/926),
a child of [Chart the web monitor specification](https://github.com/jackgeek/climon2/issues/229).
It feeds [Define native notifications for a web view that is not in front](https://github.com/jackgeek/climon2/issues/927).

Researched 2026-12-12. This file reports facts and decides no policy. Nothing
here was measured on a device: every claim is a reading of a specification,
vendor documentation or browser source, cited from the list at the end.
**Inference** marks a conclusion that follows from a cited statement but is not
stated by the source. **Unverified** marks something no primary source
confirmed; those are collected in the last section.

Terms used throughout, from the RFCs: the *application server* is the sender,
here the web monitor; the *user agent* is the browser; the *push service* is
run by the browser's vendor (Apple, Google, Mozilla, Microsoft) and is chosen
by the browser, never by the site [D2].

## Summary

1. **On an iPhone, Web Push works only in a Home Screen web app.** The page
   must be added to the Home Screen, with a manifest whose `display` is
   `standalone` or `fullscreen`, on iOS 16.4 or later; permission must be asked
   from a user gesture [K1][A1]. A Safari tab on an iPhone gets no push.
   Chrome, Edge and Firefox need a secure context, a service worker,
   permission, and (Chrome, Edge, Safari) `userVisibleOnly: true` [D1][E1][K2].
2. **The classic design needs a service worker; it need not keep anything.**
   The worker's only duty is to show a notification for each push. Safari
   revokes permission if it does not [A1][K2]; Chrome and Edge show a generic
   notification instead [C2][E1]. Nothing in the Push API makes the worker
   store data or hold a credential. The browser itself keeps the subscription's
   private key and authentication secret, and the notification's text goes to
   the operating system's notification list.
3. **Declarative Web Push removes the worker.** A push whose payload is a
   fixed JSON shape is shown by the browser with no script, and the
   subscription is made from `window.pushManager` [W1 §3.3][K3]. It is in the
   Push API Working Draft and shipped in Safari (iOS and iPadOS 18.4, macOS
   Safari 18.5) [K3][K4]. Support in Chrome and Firefox is unverified; the same
   payload can be handled by a small worker where it is absent [K3].
4. **The push service cannot read, alter or forge a payload, by design**
   (RFC 8291) [R2 §1]. It does see the endpoint, the web monitor's VAPID public
   key (a stable identifier across every browser subscribed to one web
   monitor), the optional contact address, the time, frequency and size of each
   message, and the `TTL`, `Urgency` and `Topic` headers in clear
   [R1 §8][R2 §7][R3 §4][W1 §4]. It can drop or delay any message. No source
   says a replay of an old message is detected.
5. **Subscriptions end without notice.** A push service may expire one at any
   time [R1 §7.3]; the sender learns by a 404 or 410 on its next send
   [R1 §7.3][A1][M2]. Revoking permission, unregistering the worker, a browser
   deleting site data and (Safari) not showing a notification also end it.
6. **Any HTTPS origin works, and the origin is the identity.** A dev tunnel,
   ngrok or Tailscale serve address qualifies as HTTPS [S1]. A subscription
   belongs to one origin, so a changed public address means subscribing again
   (inference). `http://localhost` is a secure context [S1] and may register a
   worker, but the worker-less path requires the `https` scheme by the letter
   of the spec [W1 §7.1].
7. **The web monitor gains an outbound dependency.** It must make HTTPS
   requests to hosts it does not choose (`fcm.googleapis.com`,
   `updates.push.services.mozilla.com`, `*.push.apple.com`, and Microsoft's
   for Edge), sign a VAPID token with ES256, encrypt with `aes128gcm`, and
   store a VAPID private key and one (endpoint, public key, secret) triple per
   subscribed browser [R1][R2][R3][A1][C1][M1].

## 1. What each browser requires

Common to all, from the specifications:

- The Push API interfaces are exposed only in secure contexts [W1 §6].
- `subscribe()` on a service worker registration needs an active worker and the
  `push` permission; it asks for permission if it has none [W1 §7.1][D1].
- Showing a notification from a worker uses
  `ServiceWorkerRegistration.showNotification()`; the `Notification`
  constructor throws in a worker [N1].
- An `applicationServerKey` (the VAPID public key) restricts the subscription to
  one sender [R3 §4][W1 §7.3]. Chrome and Edge in practice require it [D1][E1].

| Browser | Extra requirements | Delivery when the browser is not running |
| --- | --- | --- |
| Safari on iPhone and iPad | iOS or iPadOS 16.4+. Only a web app added to the Home Screen may ask for push permission; the manifest's `display` must be `standalone` or `fullscreen`; the request must answer "direct user interaction" [K1][A1]. `userVisibleOnly` must be `true` [K2]. | Delivered through the Apple Push Notification service like native push [K1]. |
| Safari on macOS | Safari 16 on macOS 13 or later; user gesture; `userVisibleOnly: true` [A1][K2]. | "Safari doesn't even need to be running" [K2]. |
| Chrome on Android | `userVisibleOnly: true` or `subscribe()` fails [D1]. | The operating system wakes the browser [D3]. |
| Chrome on desktop | Same as Android [D1]. | Not delivered while the browser is "completely closed"; delivered when it runs with no window [D3]. |
| Edge | `userVisibleOnly` "must be present and set to `true`"; VAPID keys needed [E1]. | Unverified. |
| Firefox | `subscribe()` should follow a user gesture; MDN says Firefox enforces this from version 72 [F1]. | Unverified. |

Other iPhone browsers use WebKit and can offer Add to Home Screen; a site added
by any browser opens as a web app if its manifest asks for it [K1]. Whether
they get push in their own tabs is unverified.

Two consequences for this map, both inference from findings already recorded:

- A Safari tab and the Home Screen web app on one iPhone have separate storage
  and are two paired browsers
  ([live tunnels note](https://github.com/jackgeek/climon2/blob/research/web-monitor-live-tunnels/docs/research/web-monitor-live-tunnels.md)).
  Push on an iPhone therefore attaches to the Home Screen web app's pairing,
  never the tab's.
- The same note measured that sign-in to a private dev tunnel failed in Safari
  on an iPhone. A Home Screen web app behind a private dev tunnel is the case
  push on an iPhone needs, and it is the case that did not work.

## 2. What the service worker must do and keep

**Must do.** Handle the `push` event and show a notification before the event's
promises settle. The Push API records whether `showNotification()` succeeded
[W1 §10.3] and leaves the penalty to the browser:

- Safari: "Present push notifications to the user immediately after your
  service worker receives them. If you don't, Safari revokes the push
  notification permission for your site" [A1]. WebKit: "Violations of the
  `userVisibleOnly` promise will result in a push subscription being revoked"
  [K2]. Neither states how many violations are allowed.
- Chrome: if the origin has a visible tab in a window that is not minimised, no
  notification is needed. Otherwise a silent push spends a budget, and with no
  budget Chrome shows its own generic notification [C2]. Chrome's source also
  drops the message and unsubscribes when the origin has lost push permission,
  including revocation for abusive or disruptive behaviour [C3].
- Edge: shows "a generic notification" [E1].
- Firefox: a quota for pushes that show nothing is described only in Mozilla
  bug discussion, not in documentation read here. Unverified.

**Must keep.** Nothing, by specification. The worker receives the decrypted
payload in the event and can pass its text to `showNotification()` with no
storage, no fetch and no credential. What the browser and device keep is
outside the worker's control:

- The browser stores the worker script, the subscription's P-256 private key
  and its 16-octet authentication secret [W1 §3.4][R2 §3]. The page can read
  the public key and the secret through `getKey()` [W1 §8], and must, to send
  them to the web monitor.
- The operating system shows and lists the notification's title and body.
  Whether they appear on a locked screen is a device setting, not something
  the specifications control. Whatever the web monitor puts in a payload is
  therefore displayed outside the web view.

**Can it be confined?** Yes in the sense the threat model's goal means
(inference): a push needs no session content and no credential in the browser.
The payload can be a fixed or near-fixed sentence, the worker can be a few
lines with no storage and no network access, and tapping the notification only
opens the web view, which then proves its non-exportable key as on any other
visit. The subscription's keys are not the web credential and grant nothing at
the web monitor: they only let their holder *receive* (the browser) or *send*
(the web monitor) notifications.

**Declarative Web Push** removes the worker altogether. A payload of the form
`{"web_push": 8030, "notification": {"title": ..., "navigate": ...}}` is parsed
and shown by the browser; `title` and `navigate` are required [W1 §3.3]. The
subscription is made from `window.pushManager` with no worker registration
[W1 §7.1][K3]. A worker is involved only if the payload sets `mutable` and a
worker exists; otherwise the browser shows the notification itself
[W1 §10.3]. WebKit gives the reasons: no script runs, no silent-push penalty
applies, and the subscription survives the browser deleting a site's worker
[K3]. It shipped in iOS and iPadOS 18.4 for Home Screen web apps and in macOS
Safari 18.5 [K3][K4]; the Home Screen requirement still holds on an iPhone
[K4]. The payload is still an RFC 8291 message (inference: the Push API
decrypts before it runs the declarative parser [W1 §10.3]).

## 3. What the push service learns, and what it can do

**Cannot read, alter or forge.** RFC 8030 concedes that TLS "does not protect
content from the push service" and that without more "a push service can
inspect and modify the message content", and requires end-to-end protection
[R1 §8.1]. RFC 8291 supplies it: the payload is encrypted to a key pair the
browser generates per subscription and authenticated with a secret the push
service never sees, protecting "against inspection, modification, and forgery
by a push service" [R2 §1][R2 §3]. A message that fails to decrypt is
acknowledged and discarded with no `push` event [W1 §10.3].

**Learns.**

| What | Source |
| --- | --- |
| The endpoint, and through its own connection to the device, which device it belongs to | [R1 §8.2]; inference for the device |
| The web monitor's VAPID public key, "a stable identifier" for the sender. One key links every browser subscribed to one web monitor | [R3 §4]; inference for the linking |
| The contact address in the token's `sub` claim, if sent. RFC 8292 makes it optional [R3 §2.1]; Apple rejects a `sub` that "isn't a URL or mailto:" [A1] | [R3][A1] |
| The time, frequency and size of every message. "The timing and length of communication cannot be hidden from the push service"; padding is the only mitigation for size | [R2 §7][W1 §4] |
| "Which application server is talking to which user agent and the subscription that is used" | [R2 §7] |
| `TTL`, `Urgency` and `Topic`, which no encryption covers. `Topic` is "neither encrypted nor authenticated" and aids traffic analysis | [R1 §5.4][R1 §8.1][R2 §7] |
| The web monitor's public IP address, from the request it makes | inference |

Whether the push service also learns the web view's origin (the tunnel's
hostname) when the browser subscribes is browser-internal and unverified.
RFC 8030 forbids an endpoint from exposing user or device information to
anyone but the push service, and from being correlatable with another endpoint
by its contents [R1 §8.2]; that constrains what the *web monitor* can learn
from an endpoint, not what the push service knows.

**Can do.**

- *Drop or delay.* A 201 means accepted, "not that the message was delivered"
  [R1 §5]; a service may stop retrying before the TTL [R1 §6.2] and may store
  for less than the TTL asked [R1 §5.2]. Mozilla states it "cannot guarantee
  end-to-end delivery" [M1]. Nothing tells the sender a message was dropped
  unless it asks for receipts, which the vendor documentation read here does
  not mention supporting.
- *Replay.* No source read here says a browser rejects a message it has
  already accepted; neither RFC 8030 nor RFC 8291 mentions replay by the push
  service. Each message is self-contained (its own salt and sender key
  [R2 §3]), so an old ciphertext stays valid for its subscription (inference).
  Treat a notification as a hint that may arrive late, twice or never.
- *Forge headers.* A browser must treat HTTP header fields as coming from the
  push service [R2 §7].
- *Deny service.* Expire a subscription at any time [R1 §7.3], rate-limit with
  429 [R1 §8.4], or terminate a subscription that receives too many messages
  [R1 §8.4].
- *Replay the sender's token.* A VAPID token is a bearer token valid for up to
  24 hours for one push service origin [R3 §2][R3 §5]. The push service
  already holds it; it gives nothing against another push service because of
  the `aud` claim.

**Who else could send a notification.** Sender authentication is not
end-to-end: "There is no guarantee that a push message was sent by an
application server having the same origin as the web application" [W1 §4].
Anyone holding the endpoint, the public key and the authentication secret can
build a message the browser accepts [R2 §2.1]. VAPID closes this at the push
service, not at the browser: for a subscription made with an
`applicationServerKey`, the push service "MUST reject" a request without a
token signed by that key [R3 §4.2]. So (inference):

- The transport provider (a dev tunnel or ngrok), which sees the subscription
  travel from the browser to the web monitor, can encrypt a valid message but
  cannot get it past the push service without the VAPID private key.
- The push service is the one party that can skip its own VAPID check, but it
  lacks the authentication secret.
- The two together could forge a notification. The threat model already trusts
  the transport provider with everything.
- A forged notification can only show text and open a URL. It carries no
  authority at the web monitor.

The subscription must reach the web monitor over "an authenticated,
confidentiality-protected communications medium" [R2 §2.1], which here is the
paired web view's own connection.

## 4. How subscriptions expire or are revoked

- **By the push service, at any time** [R1 §7.3]. The sender sees 404
  [R1 §7.3]. Apple: 410, "the device token has expired" [A1]. Mozilla: 404
  "should not be used again", 410 "no longer valid ... A User has become
  permanently unavailable at this URL" [M2]. Either means delete the
  subscription [D4].
- **By an expiry time.** A subscription may carry `expirationTime`; the
  browser should refresh it before then [W1 §3.4]. A refresh makes a new
  endpoint and new keys and fires `pushsubscriptionchange` in the worker
  [W1 §3.4.2]. With no worker registration (the declarative path) that event
  is not fired [W1 §10.4], so the page must compare its subscription with the
  web monitor's copy when it next opens (inference).
- **By the user or browser revoking permission.** The browser must deactivate
  the subscription and may fire `pushsubscriptionchange` [W1 §4]. Chrome also
  revokes for abusive or disruptive notifications [C3].
- **By unregistering the worker** or the browser clearing it, for a
  subscription tied to a worker [W1 §3.4.3]. WebKit says Safari's tracking
  prevention deletes worker registrations for sites not visited for a while,
  which made the classic subscription useless; a declarative subscription
  survives [K3].
- **By not showing a notification** in Safari [A1][K2].
- **By `unsubscribe()`** from the page or worker [W1 §8].
- **By disuse.** Chrome's guidance says browsers "commonly let subscriptions
  expire", for example "if no push notifications are received for a long time"
  [D1]. Mozilla drops a device's routing record "after 60 days without
  check-in" [M1].
- A deactivated endpoint is never reused [W1 §4].

The web monitor cannot revoke a subscription at the push service: only the
browser can delete it [R1 §7.3]. Revoking a paired browser at the web monitor
therefore means deleting its stored subscription and no longer sending
(inference). The paired browser keeps a live subscription that nobody uses.

## 5. Which origins it works on

- **A dev tunnel, ngrok or Tailscale serve address** is an `https` origin and
  so a secure context [S1]. No specification read here restricts push by
  hostname or certificate issuer. Each of these names has a publicly trusted
  certificate
  ([TLS findings](https://github.com/jackgeek/climon2/blob/research/web-monitor-tls/docs/research/web-monitor-tls.md)).
  Not tested on live tunnels.
- **The origin is the subscription's identity** (inference). A subscription
  belongs to a worker registration's scope, or to the origin's root for the
  worker-less path [W1 §3.4.1][W1 §7.1]; permission is per origin. A tunnel
  whose address changes gives a new origin with no subscription and no
  permission, and on an iPhone a new Home Screen web app.
- **A push never passes through the transport.** It travels web monitor to
  push service to device. A tunnel's first-visit warning page or sign-in page
  affects only loading the page, registering the worker and the navigation
  after a tap (inference).
- **`http://localhost`** (an SSH forward on the same device) is potentially
  trustworthy [S1], so the Push API is exposed and a worker can subscribe. The
  worker-less `subscribe()` rejects a scope "whose scheme is not `https`"
  [W1 §7.1], so declarative push without a worker is excluded on
  `http://localhost` by the draft's text. Whether each browser's push works on
  `http://localhost` in practice, and whether an iPhone Home Screen web app
  can be made from it, is unverified.
- **A private-CA HTTPS name** is `https` and so qualifies by the same rule
  (inference); untested.

## 6. What the web monitor must do outbound

**Hosts.** The endpoint is chosen by the browser and handed over by the page.

| Browser | Endpoint host | Source |
| --- | --- | --- |
| Chrome | `https://fcm.googleapis.com/fcm/send/...`; a `/wp/` path exists behind a flag that is off by default | [C1] |
| Firefox | `https://updates.push.services.mozilla.com/wpush/...` | [M1] |
| Safari | any subdomain of `push.apple.com` | [A1][K1] |
| Edge | Microsoft's own; host unverified | |

The endpoint arrives from a browser, so it is a URL the web monitor is asked to
POST to. Allowing only these hosts keeps a paired browser, or whoever sits in
the transport, from pointing the web monitor at an arbitrary address
(inference). Mozilla's service can bridge to "third party services like GCM
and APNS" behind its own endpoint [M2]; which Firefox builds use that, and
what those services then learn, is unverified.

**TLS and HTTP.** HTTPS is mandatory; every push resource is an `https` URI
[R1 §8]. Apple requires SNI, supports HTTP/1.1 and HTTP/2 with HTTP/1.1 the
default, and recommends ALPN [A1]. Sending needs no HTTP/2: only the browser's
receiving side uses server push [R1 §1.1]. The web monitor verifies the push
service's certificate against public roots like any HTTPS client (inference).

**Request.** One `POST` to the endpoint per message per subscription, with:

- `TTL` in seconds, required; without it the service answers 400 [R1 §5.2].
  Zero means deliver now or never [R1 §5.2]. Apple stores for at most 30 days
  [A1]; Mozilla accepts 0 to 2592000 [M2].
- `Authorization: vapid t=<JWT>, k=<public key>` [R3 §3]. The JWT is signed
  with ES256 and carries `aud` (the endpoint's origin), `exp` (at most 24
  hours ahead) and optionally `sub` [R3 §2]. One token serves all endpoints on
  one push service until it expires; Apple says not to refresh it "more
  frequently than once per hour" [A1]. The VAPID key must not be the key used
  for message encryption [R3 §3.2].
- `Content-Encoding: aes128gcm` and a single encrypted record [R2 §4].
  Building it needs ECDH on P-256, HKDF-SHA-256 and AES-128-GCM, with a fresh
  sender key pair and salt per message [R2 §3].
- Optional `Urgency` (`very-low`, `low`, `normal`, `high`) and `Topic` (up to
  32 URL-safe characters; a later message with the same topic replaces an
  undelivered one) [R1 §5.3][R1 §5.4][A1].

**Size.** A push service must accept a body of 4096 octets, which is at most
3993 octets of plaintext [R1 §7.2][R2 §4]. Apple's limit is 4 KB [A1].

**Responses and retries.**

| Status | Meaning | Action |
| --- | --- | --- |
| 201 | Accepted, not delivered [R1 §5] | None |
| 400 | Malformed headers or encryption [A1][M2] | Fix; do not retry as is |
| 401, 403 | VAPID token or key wrong, or key does not match the subscription [R3 §4.2][A1][M2] | Fix; do not retry as is |
| 404, 410 | Subscription gone [R1 §7.3][A1][M2] | Delete the subscription |
| 413 | Payload too large [R1 §7.2] | Shrink |
| 429 | Rate limited, with `Retry-After` [R1 §8.4]. Apple: too many requests "for the same destination" [A1] | Wait as told |
| 500, 503 | Push service fault [A1] | Retry later |

The push service does the retrying toward the device, for as long as the TTL
allows [R1 §6.2]. The sender retries only its own failed request. Because a
notification about a session goes stale quickly, a short TTL and no sender
retry beyond a transient failure is enough (inference).

**What the web monitor must store.** A VAPID key pair, kept for as long as any
subscription made with its public key is in use: changing it means every
browser subscribes again [R3 §4.2]. Per subscribed browser: the endpoint, the
P-256 public key and the 16-octet secret [R2 §2]. The secret and endpoint
together let their holder attempt notifications to that browser, so they need
the same care as the pairing records (inference).

**A new kind of dependency.** The web monitor as decided serves loopback only
and makes no outbound connection. Web Push makes it an HTTPS client of Apple,
Google, Mozilla and Microsoft, and it stops working when the serving machine
has no route to them (inference).

## Unverified

- Nothing was run on a device or against a live push service. In particular:
  Web Push from a Home Screen web app whose origin is a dev tunnel, ngrok or
  Tailscale serve address; push on `http://localhost` in any browser; a Home
  Screen web app made from `http://localhost`.
- Whether Chrome, Edge and Firefox implement Declarative Web Push. Only
  WebKit's shipping is confirmed.
- How many missed notifications Safari tolerates before it revokes, and
  whether a push that arrives while the web app is in front must still show a
  notification in Safari. Chrome's visible-tab exemption is from source [C2].
- Firefox: whether `userVisibleOnly: false` is accepted, its quota for pushes
  that show nothing, and delivery when Firefox is closed. Mozilla's support
  article did not load; bug discussion is not a primary statement.
- Edge's push service host (Windows Push Notification Services is assumed, not
  confirmed) and delivery when Edge is closed.
- Chrome on Android's dependence on Google Play services, and the exact
  subscription expiry or refresh policy in Chrome; `expirationTime` is passed
  as empty on the subscribe path read in [C3].
- Whether a push service learns the web view's origin at subscription time,
  and what Apple or Google log about a device beyond what the RFCs imply.
- Whether Apple requires the `sub` claim or only rejects a malformed one.
- Whether any browser detects a replayed push message.
- Whether notification text appears on a locked screen by default on each
  platform.
- Whether iPhone browsers other than Safari get push outside a Home Screen web
  app.
- Delivery receipts (RFC 8030 §5.1) at the vendor push services.

## Sources

Specifications:

- [R1] RFC 8030, Generic Event Delivery Using HTTP Push. <https://www.rfc-editor.org/rfc/rfc8030>
- [R2] RFC 8291, Message Encryption for Web Push. <https://www.rfc-editor.org/rfc/rfc8291>
- [R3] RFC 8292, Voluntary Application Server Identification (VAPID) for Web Push. <https://www.rfc-editor.org/rfc/rfc8292>
- [W1] W3C Push API, Working Draft of 21 November 2026. <https://www.w3.org/TR/push-api/>
- [N1] WHATWG Notifications API. <https://notifications.spec.whatwg.org/>
- [S1] W3C Secure Contexts, "Is origin potentially trustworthy?". <https://w3c.github.io/webappsec-secure-contexts/>

Apple and WebKit:

- [A1] Apple, Sending web push notifications in web apps and browsers. <https://developer.apple.com/documentation/usernotifications/sending-web-push-notifications-in-web-apps-and-browsers>
- [K1] WebKit, Web Push for Web Apps on iOS and iPadOS. <https://webkit.org/blog/13878/web-push-for-web-apps-on-ios-and-ipados/>
- [K2] WebKit, Meet Web Push. <https://webkit.org/blog/12945/meet-web-push/>
- [K3] WebKit, Meet Declarative Web Push. <https://webkit.org/blog/16535/meet-declarative-web-push/>
- [K4] WebKit, WebKit Features in Safari 18.4 (read through a search result's summary, not the page itself). <https://webkit.org/?p=16574>

Google and Chromium:

- [C1] Chromium, `components/push_messaging/push_messaging_constants.cc` and `push_messaging_features.cc`, `main` on 2026-12-12. <https://chromium.googlesource.com/chromium/src/+/main/components/push_messaging/>
- [C2] Chromium, `chrome/browser/push_messaging/push_messaging_notification_manager.cc`. <https://chromium.googlesource.com/chromium/src/+/main/chrome/browser/push_messaging/push_messaging_notification_manager.cc>
- [C3] Chromium, `chrome/browser/push_messaging/push_messaging_service_impl.cc`. <https://chromium.googlesource.com/chromium/src/+/main/chrome/browser/push_messaging/push_messaging_service_impl.cc>
- [D1] web.dev, Subscribing a user. <https://web.dev/articles/push-notifications-subscribing-a-user>
- [D2] web.dev, How push works. <https://web.dev/articles/push-notifications-how-push-works>
- [D3] web.dev, Push notifications FAQ. <https://web.dev/articles/push-notifications-faq>
- [D4] web.dev, The Web Push Protocol. <https://web.dev/articles/push-notifications-web-push-protocol>

Mozilla and Microsoft:

- [M1] Mozilla autopush documentation, overview and HTTP API. <https://mozilla-services.github.io/autopush-rs/http.html>
- [M2] Mozilla autopush documentation, error codes. <https://github.com/mozilla-services/autopush-rs/blob/master/docs/src/errors.md>
- [F1] MDN, `PushManager.subscribe()`. <https://developer.mozilla.org/en-US/docs/Web/API/PushManager/subscribe>
- [E1] Microsoft Edge documentation, Re-engage users with push messages. <https://learn.microsoft.com/en-us/microsoft-edge/progressive-web-apps/how-to/push>

The Push API, Apple's page, Mozilla's error codes and the Chromium constants
and service files were read as text directly. The RFCs and every other page
were read through an automated summary that quoted them, so a quotation here
may differ slightly from the source and should be checked before it is relied
on word for word.
