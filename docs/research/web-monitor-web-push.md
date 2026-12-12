# What Web Push requires and what a push service learns

Research for [Establish what Web Push requires and what a push service learns](https://github.com/jackgeek/climon2/issues/926),
a child of [Chart the web monitor specification](https://github.com/jackgeek/climon2/issues/229).
It feeds [Define native notifications for a web view that is not in front](https://github.com/jackgeek/climon2/issues/927)
and decides no policy itself.

Researched 2026-12-12 against the RFCs, the W3C and WHATWG specifications, and WebKit, Apple, Chromium, Mozilla and Microsoft documentation and source. **Nothing was run in a browser and no push message was sent**; every statement is a reading of a source. MDN's browser-compat-data (BCD) is a secondary source and is named where used. Statements marked *inference* are my reading of how cited rules combine, not something a source states outright. Anything not confirmed from a primary source is in [Unverified](#unverified).

This is the second revision of this note. Two independent readings were made on the same day; this revision merges them. Claims marked *carried* come from the first revision and were not re-read for the second.

Terms: the *web monitor* is the program `c2 web` runs; the *web view* is its browser side. In the RFCs' words the web monitor is the *application server*, the browser is the *user agent*, and the *push service* is the browser vendor's relay (Apple, Google, Mozilla, Microsoft). The browser picks the push service; the site cannot ([Push API, "Push service"](https://w3c.github.io/push-api/#push-service)).

Sources cited more than once:

- [RFC 8030], Generic Event Delivery Using HTTP Push (the protocol between web monitor and push service).
- [RFC 8291], Message Encryption for Web Push.
- [RFC 8292], VAPID.
- [Push API], W3C editor's draft, read from its source text.
- [Service Workers], W3C editor's draft, read as text.
- [Notifications], WHATWG Notifications API.
- [WK-iOS]: WebKit, "Web Push for Web Apps on iOS and iPadOS".
- [WK-mac]: WebKit, "Meet Web Push".
- [WK-decl]: WebKit, "Meet Declarative Web Push".
- [WK-quota]: WebKit commit "Enforce silent push quota" (March 2022), commit message read as text.
- [WK-ITP]: WebKit, "Full Third-Party Cookie Blocking and More".
- [Apple-send]: Apple, "Sending web push notifications in web apps and browsers".
- [Cr-enforce]: Chromium `push_messaging_notification_manager.cc`, `main`.
- [Cr-service]: Chromium `push_messaging_service_impl.cc`, `main` (*carried*).
- [Cr-const]: Chromium `components/push_messaging/` constants and features, `main` (*carried*).
- [Autopush-errors], [Autopush-http]: Mozilla autopush documentation.
- [Edge-push]: Microsoft, "Re-engage users with push messages".
- [Fx-quota]: Mozilla Bugzilla 1437919, comments 6 and 8 by Firefox push engineers.

[RFC 8030]: https://www.rfc-editor.org/rfc/rfc8030
[RFC 8291]: https://www.rfc-editor.org/rfc/rfc8291
[RFC 8292]: https://www.rfc-editor.org/rfc/rfc8292
[Push API]: https://w3c.github.io/push-api/
[Service Workers]: https://w3c.github.io/ServiceWorker/
[Notifications]: https://notifications.spec.whatwg.org/
[WK-iOS]: https://webkit.org/blog/13878/web-push-for-web-apps-on-ios-and-ipados/
[WK-mac]: https://webkit.org/blog/12945/meet-web-push/
[WK-decl]: https://webkit.org/blog/16535/meet-declarative-web-push/
[WK-quota]: https://github.com/WebKit/WebKit/commit/b6e8acdb048d8dcee4212c837abe050353284db6
[WK-ITP]: https://webkit.org/blog/10218/full-third-party-cookie-blocking-and-more/
[Apple-send]: https://developer.apple.com/documentation/usernotifications/sending-web-push-notifications-in-web-apps-and-browsers
[Cr-enforce]: https://chromium.googlesource.com/chromium/src/+/main/chrome/browser/push_messaging/push_messaging_notification_manager.cc
[Cr-service]: https://chromium.googlesource.com/chromium/src/+/main/chrome/browser/push_messaging/push_messaging_service_impl.cc
[Cr-const]: https://chromium.googlesource.com/chromium/src/+/main/components/push_messaging/
[Autopush-errors]: https://mozilla-services.github.io/autopush-rs/errors.html
[Autopush-http]: https://mozilla-services.github.io/autopush-rs/http.html
[Edge-push]: https://learn.microsoft.com/en-us/microsoft-edge/progressive-web-apps/how-to/push
[Fx-quota]: https://bugzilla.mozilla.org/show_bug.cgi?id=1437919

## Summary

1. **On an iPhone or iPad, Web Push exists only in a Home Screen web app** (iOS/iPadOS 16.4+, manifest `display` of `standalone` or `fullscreen`), and permission can only be asked from a user gesture. Everywhere else an ordinary tab is enough: Chrome on Android and desktop, Edge, Firefox, and Safari 16+ on macOS 13+.
2. **Every engine requires `userVisibleOnly: true` and punishes pushes that show nothing, each differently.** WebKit removes the subscription after three silent pushes; Chrome shows a generic notification once a small budget is spent, and exempts an origin with a visible tab; Firefox has a per-origin quota, not enforced while the page is open, and silently removes the subscription; Edge shows a generic notification.
3. **A service worker with only `push` and `notificationclick` handlers need store nothing**, and with no `fetch` listener it does not intercept requests. But the browser persists, on the web monitor's behalf: the worker script, the subscription with its private ECDH key and auth secret, and each shown notification's title, body and data. Notification text is content kept on the device and shown outside the web view.
4. **Safari 18.4+ Declarative Web Push needs no service worker**: the payload is a JSON description the browser shows itself, and the subscription is made through `window.pushManager`. Chrome does not have it (BCD). A declarative push always shows; the page cannot suppress it.
5. **The push service cannot read, alter or forge a payload, and can do everything else.** It sees the endpoint, timing, frequency, ciphertext size, the `TTL`, `Urgency` and `Topic` headers, the VAPID public key (a stable identifier linking every browser of one web monitor) and the `sub` contact, and (*inference*) the web monitor's IP address. It can drop and delay messages, and nothing in RFC 8291 stops it reordering or replaying one.
6. **Payload encryption does not authenticate the sender to the browser.** Anyone holding the endpoint, `p256dh` key and auth secret can build a message the browser accepts. VAPID is checked only by the push service.
7. **A subscription is bound to an origin, to a service worker registration (or the origin's root for declarative push) and to a VAPID public key.** A new public hostname is a new origin with no subscription, no permission and, on iOS, no Home Screen web app. A changed VAPID key makes old subscriptions fail with 403.
8. **Subscriptions die quietly.** `expirationTime` is usually null, `pushsubscriptionchange` is unevenly implemented (absent on iOS per BCD), and the dependable signal is a 404 or 410 on the next send. In a Safari tab on macOS, seven days of Safari use without interaction deletes the worker registration and with it the classic subscription.
9. **Outbound, the web monitor POSTs over HTTPS to a URL the browser supplied.** RFC 8030 permits HTTP/1.1 for sending. `TTL` is mandatory; the VAPID JWT's `exp` is at most 24 hours ahead and its `aud` is the push service's origin; a body is limited to 4096 bytes (3993 of plaintext).
10. **Tunnels add failure modes that are inferred, not measured.** A push never crosses the tunnel, but the worker script is fetched by the browser with no custom headers, so a free ngrok warning page or a lapsed tunnel sign-in would be served in place of the script and the registration or update would fail.

## 1. What each browser requires

### Common to all

- `PushManager`, `PushSubscription` and the push events are `[SecureContext]` ([Push API], IDL). Service workers "need to be hosted over HTTPS", and a user agent "can allow `localhost` …, `127.0.0.0/8`, and `::1/128` for development purposes" ([Service Workers §6.1](https://w3c.github.io/ServiceWorker/#secure-context)).
- Subscribing through a service worker registration needs an active worker (else `InvalidStateError`) and permission (else `NotAllowedError`); `subscribe()` asks for permission if there is none ([Push API, `subscribe()`](https://w3c.github.io/push-api/#subscribe-method)).
- `Notification.requestPermission()` is exposed on `Window` only, so a service worker cannot ask ([Notifications §3](https://notifications.spec.whatwg.org/#api)). Neither specification requires a user gesture; browsers add that rule themselves.
- `showNotification()` rejects with `TypeError` if permission is not granted or the registration has no active worker ([Notifications §4](https://notifications.spec.whatwg.org/#service-worker-api)).
- An `applicationServerKey` (the VAPID public key) restricts the subscription to one sender ([RFC 8292 §4](https://www.rfc-editor.org/rfc/rfc8292#section-4)). Chrome and Edge require one (BCD, [`api/PushManager.json`](https://github.com/mdn/browser-compat-data/blob/main/api/PushManager.json); [Edge-push]).

### Safari on iPhone and iPad

- Web Push is for **Home Screen web apps** only, from iOS and iPadOS 16.4. The web app must be served "with a manifest file with its display member set to `standalone` or `fullscreen`" [WK-iOS]. BCD adds that the `Notification` interface is undefined in a page that is not a Home Screen web app with a non-default `display` ([BCD `api/Notification.json`](https://github.com/mdn/browser-compat-data/blob/main/api/Notification.json)).
- Permission can be requested only "in response to direct user interaction" such as a tap [WK-iOS]. Apple: call the subscribe method "immediately from the gesture's event handler code" [Apple-send].
- The push service is the Apple Push Notification service; no Apple Developer Program membership is needed [WK-iOS], [Apple-send].
- The manifest `id` identifies the web app, and iOS 16.4 combines it with the user-given name, so one device can hold several installs of one web app [WK-iOS]. Notifications appear on the Lock Screen, in Notification Center and on a paired Apple Watch; permissions are managed per web app in Settings [WK-iOS].
- Other iOS browsers can add a site to the Home Screen from the Share menu; a site without a manifest becomes a bookmark, not a web app [WK-iOS].

Two consequences from findings this project already measured ([live tunnels note](https://github.com/jackgeek/climon2/blob/research/web-monitor-live-tunnels/docs/research/web-monitor-live-tunnels.md)), both *inference*:

- A Safari tab and the Home Screen web app have separate storage and are two paired browsers. Push on an iPhone attaches to the Home Screen web app's pairing, never the tab's.
- Sign-in to a private dev tunnel failed in Safari on the iPhone. A Home Screen web app behind a private dev tunnel is the case push on an iPhone needs, and it is a case that did not work.

### Safari on macOS

- Safari 16 on macOS 13 (Ventura) and later, in an ordinary tab; "Safari doesn't even need to be running for a push message to be delivered" [WK-mac].
- "Requesting a push subscription requires an explicit user gesture", and `userVisibleOnly` must be true [WK-mac].

### Chrome on Android, Chrome and Edge on desktop

- Push works in an ordinary tab; no source read requires an install.
- Chrome rejects a subscription without `userVisibleOnly: true` ("Chrome currently only supports the Push API for subscriptions that will result in user-visible messages") ([web.dev: Subscribing a user](https://web.dev/articles/push-notifications-subscribing-a-user)).
- On Android the operating system wakes the browser for a push. On desktop a push arrives only while the browser is running, even with no window open: "The only time a push won't be received is when the browser is completely closed" ([web.dev: Push notifications FAQ](https://web.dev/articles/push-notifications-faq)).
- Chrome's push service is FCM, spoken to with the standard Web Push protocol ([Chrome: Web Push Interoperability Wins](https://developer.chrome.com/blog/web-push-interop-wins)).
- Edge: `userVisibleOnly` "must be present and set to `true`", and VAPID keys are needed [Edge-push]. On Windows Edge connects to the Windows Push Notification Service (WNS), by default through the Windows OS client ([Edge policy `ForceBuiltInPushMessagingClient`](https://learn.microsoft.com/en-us/deployedge/microsoft-edge-browser-policies/forcebuiltinpushmessagingclient)).

### Firefox

- Desktop from 44, Android from 48. From Firefox 72 (Android 79) `Notification.requestPermission()` and `PushManager.subscribe()` can be called only in response to a user gesture (BCD, [`api/PushManager.json`](https://github.com/mdn/browser-compat-data/blob/main/api/PushManager.json), [`api/Notification.json`](https://github.com/mdn/browser-compat-data/blob/main/api/Notification.json)).
- The push service is Mozilla autopush at `https://updates.push.services.mozilla.com/` ([autopush documentation](https://mozilla-services.github.io/autopush-rs/)).

### Side by side

| | Install needed | Gesture for permission | Push service | Delivered when the browser is not running |
| --- | --- | --- | --- | --- |
| Safari, iOS/iPadOS 16.4+ | Yes: Home Screen web app with manifest [WK-iOS] | Yes [WK-iOS] | Apple | Yes, like native push [WK-iOS] |
| Safari 16+, macOS 13+ | No | Yes [WK-mac] | Apple | Yes [WK-mac] |
| Chrome, Android | No | None found | Google FCM | Yes; the OS wakes it (web.dev FAQ) |
| Chrome, desktop | No | None found | Google FCM | No; it must run, at least with no window (web.dev FAQ) |
| Edge, desktop | No | None found | Microsoft WNS on Windows | Unverified |
| Firefox, desktop | No | Yes, from 72 (BCD) | Mozilla autopush | Unverified |

## 2. The service worker

### What it must do

- A push message is delivered to the active worker of the registration the subscription belongs to; the worker is started if it is not running ([Push API, "Push message"](https://w3c.github.io/push-api/#push-message)).
- The handler passes a promise to `event.waitUntil()` and must show a notification before it settles ([web.dev: Push events](https://web.dev/articles/push-notifications-handling-messages)). The Push API records whether `showNotification()` was successfully invoked during the event and returns that as the event's result ([Push API, "fire a push event"](https://w3c.github.io/push-api/#receiving-a-push-message)); the penalty is left to the browser.
- Tapping a notification fires `notificationclick` in the worker, which may focus an existing window or open one ([Notifications §2.7](https://notifications.spec.whatwg.org/#activating-a-notification); [web.dev: Common notification patterns](https://web.dev/articles/push-notifications-common-notification-patterns)).
- A message that fails to decrypt is acknowledged and no `push` event fires ([Push API, "Receiving a push message"](https://w3c.github.io/push-api/#receiving-a-push-message)).

### Whether it can be confined

- **No fetch handler is needed.** When the worker's set of event types does not contain `fetch`, its "all fetch listeners are empty" flag may be set, and Handle Fetch then returns null, so requests go to the network as if there were no worker ([Service Workers, "Handle Fetch" and "All Fetch Listeners Are Empty"](https://w3c.github.io/ServiceWorker/#handle-fetch)). Nothing is cached unless the script calls the Cache API (*inference*: apart from the worker's own script, the specification has no implicit caching).
- **Scope.** The default and maximum scope is the directory of the worker script; `Service-Worker-Allowed` can widen it within the origin. The path restriction "is not considered a hard security boundary, as only origins are" ([Service Workers §6.5](https://w3c.github.io/ServiceWorker/#path-restriction)). The script must be same-origin and served with a JavaScript MIME type, and its request carries `Service-Worker: script` ([Service Workers §6.6](https://w3c.github.io/ServiceWorker/#script-request)).
- **Lifetime.** The browser may terminate the worker whenever it has no event to handle ([Service Workers §2.1.1](https://w3c.github.io/ServiceWorker/#service-worker-lifetime)), so the worker carries nothing in memory between pushes.
- **Nothing to keep, by specification.** The worker receives the decrypted payload in the event and can pass its text to `showNotification()` with no storage, no fetch and no credential.

What the browser itself persists, whatever the script does:

| Kept by the browser | Source |
| --- | --- |
| The service worker registration and the worker's script | "A user agent must persistently keep a list of registered service worker registrations" ([Service Workers §2.2](https://w3c.github.io/ServiceWorker/#service-worker-registration-concept)) |
| The subscription: endpoint, the P-256 ECDH key pair, the 16-octet auth secret, the `applicationServerKey` | [Push API, "Push subscription"](https://w3c.github.io/push-api/#push-subscription); [RFC 8291 §3.1, §3.2](https://www.rfc-editor.org/rfc/rfc8291#section-3.1) |
| Each persistent notification: title, body, tag, serialised `data`, origin, registration | "list of notifications"; user agents "should persist persistent notifications until they are removed" ([Notifications §2](https://notifications.spec.whatwg.org/#notifications)) |
| The notification permission | [Push API, "Permission"](https://w3c.github.io/push-api/#permission) |

Consequences (*inference*):

- The ECDH private key and auth secret are a second secret in the browser beside the signing key. The browser generates and holds them; the page can read the public key and the auth secret through `getKey()` ([Push API, `getKey()`](https://w3c.github.io/push-api/#dom-pushsubscription-getkey)) and must, to send them to the web monitor. They are not the web credential and grant nothing at the web monitor: they let their holder receive (the browser) or attempt to send (anyone with endpoint, key and secret) notifications.
- Whatever text the web monitor puts in a notification is held by the browser and the operating system's notification list and is displayed outside the web view, on an iPhone on the Lock Screen and a paired Apple Watch [WK-iOS], until dismissed. Whether it shows on a locked screen is a device setting.

### `userVisibleOnly` and silent pushes

The specification: `userVisibleOnly` true means the subscription "will only be used for push messages whose effect is made visible to the user"; a user agent may reject `false` and "SHOULD enforce" the option on incoming messages ([Push API, `PushSubscriptionOptionsInit`](https://w3c.github.io/push-api/#pushsubscriptionoptionsinit-dictionary)). Enforcement by engine:

| Engine | Rule | Penalty | Exemption when the page is in front |
| --- | --- | --- | --- |
| Safari / WebKit | Every push must show a notification. "If a push event doesn't result in a notification or if the associated promise rejects, then we increment the silent push count associated with that origin" [WK-quota]. | "A push subscription can process up to three silent pushes. After three silent pushes, we remove the push subscription. To continue to receive pushes, the user must navigate back to the website and the site must request permission to send pushes again" [WK-quota]. Apple's documentation says Safari "revokes the push notification permission for your site" [Apple-send]; WebKit's post says the subscription is revoked [WK-mac]. | None found in [WK-quota], [WK-mac], [WK-decl] or [Apple-send]. |
| Chrome | A notification is needed unless the origin has a visible tab; any visible notification for the registration counts as shown [Cr-enforce]. | If needed and not shown, a budget is spent; when it is insufficient Chrome writes a generic notification itself ("The site failed to show a notification when one was needed, and they don't have enough budget"). That file never unsubscribes [Cr-enforce]. web.dev gives the text as "This site has been updated in the background" ([web.dev: Push events](https://web.dev/articles/push-notifications-handling-messages)). Chrome drops the message and unsubscribes when the origin has lost push permission, including revocation for abusive or disruptive behaviour ([Cr-service], *carried*). | Yes. A tab of the same origin and profile that is the active tab of a window that is not minimised; the test is page visibility, not focus [Cr-enforce]. web.dev words it as "open and focused" ([Common notification patterns](https://web.dev/articles/push-notifications-common-notification-patterns)). |
| Edge | "Microsoft Edge doesn't support push messages that aren't displayed to the user" [Edge-push]. | "Microsoft Edge displays a generic notification that indicates that a push message was received" [Edge-push]. | Not stated. |
| Firefox | A per-origin quota of pushes that show nothing, with "a low cap", recalculated on each push and decaying with time since the last visit [Fx-quota]. | A site that never shows notifications has its subscription silently removed and cannot resubscribe until some time after the user visits again; the worker cannot see how much quota is left and is not told beforehand [Fx-quota]. | Yes: the quota "is also not enforced if you have the page open" [Fx-quota]. |

Separately, since January 2026 Chrome rate-limits push for sites it classes as disruptive, to no less than 1000 messages a minute, answering 429 above that ([Chrome: Web Push rate limits](https://developer.chrome.com/blog/web-push-rate-limits)).

### Telling whether a page is in front

- The worker can ask: `clients.matchAll({ type: 'window', includeUncontrolled: true })` returns `WindowClient` objects with `focused` and `visibilityState` ([Service Workers §4.2.7, §4.2.8, §4.3.2](https://w3c.github.io/ServiceWorker/#client-interface)). web.dev shows this as the way to skip the notification and `postMessage` the page instead ([Common notification patterns](https://web.dev/articles/push-notifications-common-notification-patterns)).
- Suppressing on that basis is within Chrome's and Firefox's rules. Nothing read exempts a visible page from WebKit's count of three, so on Safari a suppressed push counts toward losing the subscription (*inference* from the table). On Safari the only place a push can be withheld without cost is before it is sent.

### Declarative Web Push

- The decrypted payload is JSON with `"web_push": 8030` and a `notification` object whose `title` and `navigate` (a URL opened on activation) are required; optional members include `body`, `tag`, `app_badge` and `mutable` ([Push API, "Declarative push message"](https://w3c.github.io/push-api/#declarative-push-message); [WK-decl]).
- The browser shows the notification itself, "without requiring an installed service worker"; `window.pushManager` allows subscribing with no service worker [WK-decl]. Such a subscription's scope is the origin's root ([Push API, `subscribe()`](https://w3c.github.io/push-api/#subscribe-method)).
- If `mutable` is true and a service worker exists, a `push` event is fired carrying the proposed notification; if the handler shows no replacement, the browser shows the declared one. Otherwise no event fires ([Push API, "Receiving a push message"](https://w3c.github.io/push-api/#receiving-a-push-message); [WK-decl]). A declarative push therefore always produces a notification: it cannot be a silent push, and neither page nor worker can suppress it (*inference*).
- WebKit's reasons: no script runs, no silent-push penalty applies, and the subscription survives the browser deleting the site's worker [WK-decl].
- A browser that does not know the format hands the same JSON to the service worker as an ordinary push: "If it arrives to an older browser, it's handled imperatively by JavaScript as it always had been" [WK-decl]. So one payload shape can serve both, given a small worker where the format is unknown.
- The payload is still an RFC 8291 message (*inference*: the parser runs on the decrypted bytes inside the same receiving steps).
- Shipped in iOS and iPadOS 18.4; the Home Screen web app requirement still holds on an iPhone (BCD). On the Mac the sources differ: the WebKit post names the macOS 15.5 beta [WK-decl], and Apple's [Safari 18.4 release notes](https://developer.apple.com/documentation/safari-release-notes/safari-18_4-release-notes) list "Added support for Declarative Web Push" in a release that covers macOS 15.4.
- BCD lists `window.pushManager` as Safari 18.4, Firefox 162, and absent from Chrome and Edge ([BCD `api/Window.json`](https://github.com/mdn/browser-compat-data/blob/main/api/Window.json)).
- `window.pushManager.subscribe()` rejects unless the document URL's scheme is `https` ([Push API, `subscribe()`](https://w3c.github.io/push-api/#subscribe-method)), so by the draft's text it is unavailable on `http://localhost`.
- With no worker registration `pushsubscriptionchange` has nowhere to fire, so the page must compare its subscription with the web monitor's copy when it next opens (*carried*, *inference*).

## 3. What the push service learns and can do

### What it sees

| Item | Visible to the push service | Source |
| --- | --- | --- |
| Payload content | No. RFC 8291 protects "against inspection, modification, and forgery by a push service" | [RFC 8291 §1, §2](https://www.rfc-editor.org/rfc/rfc8291#section-1); [RFC 8030 §8.1](https://www.rfc-editor.org/rfc/rfc8030#section-8.1) |
| Which subscription, and through its own connection to the device, which device | Yes: "which application server is talking to which user agent and the subscription that is used" | [RFC 8291 §7](https://www.rfc-editor.org/rfc/rfc8291#section-7); [RFC 8030 §8.2](https://www.rfc-editor.org/rfc/rfc8030#section-8.2) |
| Timing and frequency | Yes: "The timing and length of communication cannot be hidden from the push service" | [RFC 8291 §7](https://www.rfc-editor.org/rfc/rfc8291#section-7); [Push API, security considerations](https://w3c.github.io/push-api/#security-and-privacy-considerations) |
| Size | Yes, of the ciphertext; padding is the only mitigation, up to the size limit | same |
| `TTL`, `Urgency`, `Topic` and every other header | Yes: "no HTTP header fields are protected by the content encoding scheme". `Topic` "might be used to aid traffic analysis" | [RFC 8291 §7](https://www.rfc-editor.org/rfc/rfc8291#section-7); [RFC 8030 §5.4, §8.1](https://www.rfc-editor.org/rfc/rfc8030#section-8.1) |
| The sender's VAPID public key | Yes; it is the `k` parameter and is stored with the subscription | [RFC 8292 §3.2, §4](https://www.rfc-editor.org/rfc/rfc8292#section-3.2) |
| The `sub` contact | Yes, in the JWT. It "SHOULD" be a `mailto:` or `https:` URI; the push service cannot validate it | [RFC 8292 §2.1, §5](https://www.rfc-editor.org/rfc/rfc8292#section-2.1) |
| The web monitor's public IP address | Yes (*inference*: the web monitor opens the TLS connection itself) | none |

- One VAPID key links every browser subscribed to one web monitor (*inference* from the stored key). The key is meant as a stable sender identity: changing it "breaks linkability" ([RFC 8292 §5](https://www.rfc-editor.org/rfc/rfc8292#section-5)).
- Apple rejects a JWT whose subject "isn't a URL or `mailto:`" with `BadJwtToken` [Apple-send]. Whether Apple rejects an absent `sub` is not stated.
- The endpoint is a capability URL: "Capability URLs act as bearer tokens" ([RFC 8030 §8.3](https://www.rfc-editor.org/rfc/rfc8030#section-8.3)). With VAPID the push service additionally restricts the subscription to the holder of the VAPID private key ([RFC 8292 §4](https://www.rfc-editor.org/rfc/rfc8292#section-4)).
- The endpoint "MUST NOT expose information about the user to be derived by actors other than the push service" ([Push API, security considerations](https://w3c.github.io/push-api/#security-and-privacy-considerations)). That limits what the web monitor learns from an endpoint, not what the push service knows.
- Whether the push service also learns the web view's origin (the tunnel hostname) when the browser subscribes is browser-internal and unverified.
- Autopush stores, per message awaiting delivery, the encrypted payload, headers, TTL and timestamp, and encrypts the user and subscription identifiers inside the endpoint URL ([autopush architecture](https://mozilla-services.github.io/autopush-rs/architecture.html)).

### What is encrypted, and how

- The browser generates a P-256 ECDH key pair and a 16-octet auth secret per subscription; the web monitor generates a fresh ECDH key pair and salt per message. HKDF-SHA-256 over the ECDH secret, salted with the auth secret, with both public keys in the info string, yields the content key and nonce for AES-128-GCM in a single record ([RFC 8291 §3.1 to §3.4, §4](https://www.rfc-editor.org/rfc/rfc8291#section-3)).
- The only content coding allowed is `aes128gcm`; the salt, record size and sender public key travel in an 86-octet header inside the body, not in HTTP headers ([RFC 8291 §4](https://www.rfc-editor.org/rfc/rfc8291#section-4)). The older `aesgcm` coding with `Crypto-Key` and `Encryption` headers, still shown in web.dev's protocol article, predates the RFC ([web.dev: The Web Push Protocol](https://web.dev/articles/push-notifications-web-push-protocol)).
- The subscription must reach the application server over "an authenticated, confidentiality-protected communications medium"; disclosing the auth secret "would allow those entities to generate push messages that will be accepted by the user agent" ([RFC 8291 §2.1](https://www.rfc-editor.org/rfc/rfc8291#section-2.1)).
- The VAPID key must not be the key used for message encryption ([RFC 8292 §3.2](https://www.rfc-editor.org/rfc/rfc8292#section-3.2), *carried*).

### What the push service can and cannot do

| Action | Possible | Basis |
| --- | --- | --- |
| Read a payload | No | [RFC 8291 §1](https://www.rfc-editor.org/rfc/rfc8291#section-1) |
| Forge or alter a payload | No, without the auth secret; decryption fails and the browser discards the message with no `push` event | [RFC 8291 §2.1](https://www.rfc-editor.org/rfc/rfc8291#section-2.1); [Push API, "Receiving a push message"](https://w3c.github.io/push-api/#receiving-a-push-message) |
| Drop | Yes. 201 "does not indicate that the message was delivered"; the service "MAY cease to retry delivery … prior to its advertised expiration", may shorten the TTL, and "is also able to deny service" | [RFC 8030 §5, §5.2, §6.2, §8.4](https://www.rfc-editor.org/rfc/rfc8030#section-5) |
| Delay | Yes, up to the TTL; `Urgency` lets it hold less urgent messages | [RFC 8030 §5.2, §5.3](https://www.rfc-editor.org/rfc/rfc8030#section-5.2) |
| Reorder | Yes (*inference*: no ordering is promised and a payload carries no sequence number) | [RFC 8291 §3.4](https://www.rfc-editor.org/rfc/rfc8291#section-3.4) |
| Replace one pending message by another | Yes, by design, for messages with the same `Topic` | [RFC 8030 §5.4](https://www.rfc-editor.org/rfc/rfc8030#section-5.4) |
| Replay an old message | Yes (*inference*: neither RFC mentions replay by the push service; each message is self-contained, so a stored ciphertext stays valid for the life of the subscription's keys). No source says a browser detects it | [RFC 8291](https://www.rfc-editor.org/rfc/rfc8291) |
| Expire the subscription, or rate-limit | Yes, "at any time"; 429 | [RFC 8030 §7.3, §8.4](https://www.rfc-editor.org/rfc/rfc8030#section-7.3) |
| Change the headers the browser sees | Yes; the browser "MUST consider HTTP header fields to have come from the push service" | [RFC 8291 §7](https://www.rfc-editor.org/rfc/rfc8291#section-7) |
| Reuse the sender's VAPID token | Only against itself: a token is a bearer token for at most 24 hours for the one origin in `aud` | [RFC 8292 §2, §5](https://www.rfc-editor.org/rfc/rfc8292#section-5) |

Nothing tells the sender a message was dropped unless it asks for receipts ([RFC 8030 §5.1](https://www.rfc-editor.org/rfc/rfc8030#section-5.1)), which no vendor document read here mentions supporting.

### Who else could send a notification

- Sender authentication is not end to end: "There is no guarantee that a push message was sent by an application server having the same origin as the web application. The application server is able to share the details necessary to use a push subscription with a third party" ([Push API, security considerations](https://w3c.github.io/push-api/#security-and-privacy-considerations)).
- VAPID closes this at the push service, not at the browser: the browser never sees the JWT (*inference*: RFC 8292 defines only a request header to the push service). For a subscription made with an `applicationServerKey` the push service must refuse a request not signed by that key ([RFC 8292 §4.2](https://www.rfc-editor.org/rfc/rfc8292#section-4.2)).

So (*inference* throughout):

- The transport provider, which sees the subscription travel from web view to web monitor, can encrypt a valid message but cannot get it past the push service without the VAPID private key.
- The push service can skip its own VAPID check but lacks the auth secret.
- The two together could forge a notification. The threat model already trusts the transport provider with everything.
- A forged or replayed notification can show text and open a URL. It carries no authority at the web monitor.

### Size limits

- A push service must accept a body of 4096 bytes and may answer 413 above that ([RFC 8030 §7.2](https://www.rfc-editor.org/rfc/rfc8030#section-7.2)). With the 86-octet header, one padding delimiter and the 16-octet tag that is "at most, 3993 octets of plaintext" ([RFC 8291 §4](https://www.rfc-editor.org/rfc/rfc8291#section-4)).
- Apple: 4 KB (`PayloadTooLarge`) [Apple-send]. Autopush: 4096 bytes, and "only 2744 bytes" where delivery is bridged through GCM/FCM [Autopush-http]; its errors page says 4028 [Autopush-errors].

## 4. How subscriptions end

- **Expiry.** A subscription may carry an `expirationTime`; the user agent "SHOULD attempt to refresh the push subscription before the subscription expires" ([Push API, "Push subscription"](https://w3c.github.io/push-api/#push-subscription)). web.dev: it is often `null`, and browsers let subscriptions expire anyway, for example after a long time with no push ([Subscribing a user](https://web.dev/articles/push-notifications-subscribing-a-user)). A push service "MAY expire a subscription at any time" ([RFC 8030 §7.3](https://www.rfc-editor.org/rfc/rfc8030#section-7.3)). Autopush drops a device's routing record after 60 days without check-in ([Autopush-http], *carried*).
- **`pushsubscriptionchange`.** Fired in the worker when a subscription is refreshed (new endpoint, new key pair) or can no longer be used (`newSubscription` null); the user agent "MAY" fire it when permission is revoked ([Push API, "Subscription refreshes" and security considerations](https://w3c.github.io/push-api/#subscription-refreshes)). Support per BCD: Firefox 44 (without `oldSubscription` and `newSubscription`), Safari 16 on macOS, Chrome 138, and **not** Safari on iOS ([BCD `api/ServiceWorkerGlobalScope.json`](https://github.com/mdn/browser-compat-data/blob/main/api/ServiceWorkerGlobalScope.json)). Firefox does not notify the worker before removing a subscription for quota [Fx-quota]. It cannot be the only signal (*inference*).
- **404 and 410.** RFC 8030 specifies 404 for a send to an expired subscription ([§7.3](https://www.rfc-editor.org/rfc/rfc8030#section-7.3)). In practice both mean delete: web.dev lists 404 as expired and 410 as "no longer valid and should be removed" ([The Web Push Protocol](https://web.dev/articles/push-notifications-web-push-protocol)); Apple uses 410 for "The device token has expired" and 404 for a bad path [Apple-send]; autopush uses 404 for an invalid endpoint and 410 for an expired endpoint or invalid subscription [Autopush-errors].
- **Unregistering the worker, or site data cleared.** A subscription made through a service worker registration "MUST be deactivated when its associated service worker registration is unregistered" and is removed when the registration is cleared ([Push API, "Subscription deactivation"](https://w3c.github.io/push-api/#subscription-deactivation)). Clearing site data removes registrations (*inference*; [Service Workers §6.8](https://w3c.github.io/ServiceWorker/#privacy) says persistent storage "should be cleared when users intend to clear them").
- **Permission revoked** by the user or the browser. The user agent must deactivate the affected subscriptions ([Push API, security considerations](https://w3c.github.io/push-api/#security-and-privacy-considerations)). Chrome also revokes for abusive or disruptive notifications ([Cr-service], *carried*).
- **Silent pushes.** WebKit after three; Firefox by quota (section 2).
- **`unsubscribe()`** from page or worker ([Push API, `unsubscribe()`](https://w3c.github.io/push-api/#unsubscribe-method)).
- **Safari's seven-day rule.** ITP deletes "all of a website's script-writable storage after seven days of Safari use without user interaction on the site", and the list includes "Service Worker registrations and cache" [WK-ITP]. WebKit names the consequence for push: tracking prevention removes worker registrations for sites not visited in a while, which makes the classic subscription useless, and a declarative subscription survives it [WK-decl]. This is the Safari tab case on macOS.
- **Home Screen web apps and the seven-day rule.** "Web applications added to the home screen are not part of Safari and thus have their own counter of days of use. Their days of use will match actual use of the web application which resets the timer. We do not expect the first-party in such a web application to have its website data deleted" [WK-ITP]. That is an expectation tied to use of the web app, not a stated exemption.
- **Removing the Home Screen web app.** No source read says what happens to its subscription.
- Once deactivated, an endpoint is never reused, and browser and push service must delete their copies ([Push API, "Subscription deactivation"](https://w3c.github.io/push-api/#subscription-deactivation)).

The web monitor cannot delete a subscription at the push service; only the browser can ([RFC 8030 §7.3](https://www.rfc-editor.org/rfc/rfc8030#section-7.3), *carried*). Revoking a paired browser at the web monitor therefore means deleting its stored subscription and no longer sending; the browser keeps a live subscription that nobody uses (*inference*).

### Binding to the VAPID key

- The subscription records the `applicationServerKey` given at `subscribe()`, which must be a P-256 point ([Push API, `subscribe()`](https://w3c.github.io/push-api/#subscribe-method)). The push service then requires every send to carry a JWT signed by the matching private key ([RFC 8292 §4.1, §4.2](https://www.rfc-editor.org/rfc/rfc8292#section-4)).
- Subscribing again with different options while a subscription exists rejects with `InvalidStateError`; the page must `unsubscribe()` first, since options "cannot change" once set ([Push API, `subscribe()` and `PushSubscriptionOptions`](https://w3c.github.io/push-api/#subscribe-method)).
- A send signed with a different key is refused: 403 in [RFC 8292 §4.2](https://www.rfc-editor.org/rfc/rfc8292#section-4.2); Apple's reason is `VapidPkHashMismatch` [Apple-send]. Autopush: an endpoint created with a VAPID key "can only be used by the application server that provided the key" [Autopush-http].
- So a web monitor that loses or replaces its VAPID private key loses every subscription, and each browser must unsubscribe and subscribe again with the web view open (*inference*). RFC 8292 §4.2 says the same of rotation: a new subscription bound to the new key.

## 5. Tunnels, `localhost` and changing addresses

### Which origins can use Web Push

- Any `https` origin is a secure context ([Secure Contexts, "Is origin potentially trustworthy?"](https://w3c.github.io/webappsec-secure-contexts/)), and nothing in the Push API, Service Workers or the vendor documents restricts push by hostname, public suffix or certificate issuer. Dev tunnel (`*.devtunnels.ms`), ngrok and Tailscale (`*.ts.net`) origins therefore qualify (*inference*; no source names these domains for push, and none was tried). Each has a publicly trusted certificate ([TLS findings](https://github.com/jackgeek/climon2/blob/research/web-monitor-tls/docs/research/web-monitor-tls.md)).
- `http://localhost` is potentially trustworthy, a service worker may be registered there ([Service Workers §6.1](https://w3c.github.io/ServiceWorker/#secure-context)), and `subscribe()` on a worker registration has no scheme check in the draft. The worker-less `window.pushManager.subscribe()` rejects any scheme but `https`. Whether each browser's push accepts a loopback origin in practice is unverified. For a phone it is moot: it cannot reach the web monitor's loopback address.
- The earlier browser note found Safari inconsistent about loopback as a secure context ([browser note, section 1](https://github.com/jackgeek/climon2/blob/research/web-monitor-browser/docs/research/web-monitor-browser.md)).

### When the public address changes

- A subscription's scope is its service worker registration's scope URL, or the origin's root for a window subscription ([Push API, "Push subscription" and `subscribe()`](https://w3c.github.io/push-api/#push-subscription)); registrations and permission are per origin ([Service Workers §6.3](https://w3c.github.io/ServiceWorker/#origin-restriction)).
- A new hostname is therefore a new origin: no service worker, no permission, no subscription, and on an iPhone no Home Screen web app, since that was added for the old address (*inference*). The user repeats the whole setup. The same already holds for the signing key in IndexedDB.
- The change does not deactivate the old origin's subscriptions. The web monitor's stored endpoints keep working until the push service or the browser drops them, so a push sent to one would still raise a notification attributed to the old origin, whose address no longer resolves or now belongs to someone else's tunnel (*inference*). Nothing in the protocol tells the web monitor which origin an endpoint was created under; it would have to record that itself.
- How stable the names are: a free ngrok account has one assigned dev domain that "doesn't change when you restart the agent" ([ngrok: free plan limits](https://ngrok.com/docs/pricing-limits/free-plan-limits/)); a dev tunnel's hostname contains the tunnel ID ([dev tunnels security](https://learn.microsoft.com/en-us/azure/developer/dev-tunnels/security)); a tailnet name is the machine's `ts.net` name ([tunnels note](https://github.com/jackgeek/climon2/blob/research/web-monitor-tunnels/docs/research/web-monitor-tunnels.md)).

### Interstitial pages and tunnel sign-in

**A push never passes through the transport.** It travels web monitor to push service to device, and a `push` handler that only calls `showNotification()` makes no request to the origin. The tunnel can be down and the notification still appears (*inference*). The transport matters for loading the page, registering and updating the worker, and the navigation after a tap.

How the worker script is fetched: a request with mode and credentials mode `same-origin` ([HTML: fetch a classic worker script](https://html.spec.whatwg.org/multipage/webappapis.html#fetch-a-classic-worker-script)), the header `Service-Worker: script`, redirect mode `error`, and a response that must have a JavaScript MIME type or the job fails; the HTTP cache is bypassed once the registration's last check is more than 86400 seconds old ([Service Workers, "Update" and §2.2](https://w3c.github.io/ServiceWorker/#update-algorithm)). The browser re-checks on navigation and after functional events such as `push` when the registration is stale ([Service Workers, "Handle Fetch" and "Fire Functional Event"](https://w3c.github.io/ServiceWorker/#fire-functional-event)). A page cannot add request headers to this fetch. What follows is all *inference*; none of it was tried.

- **ngrok free plan.** The warning page is shown "only for `GET` requests that send a browser `User-Agent` header", including `fetch` from script unless the `ngrok-skip-browser-warning` header is set; clicking Visit sets a cookie that "suppresses the interstitial for that domain for 7 days" ([ngrok: free plan limits](https://ngrok.com/docs/pricing-limits/free-plan-limits/)). The worker script fetch is a browser `GET` that cannot carry the skip header, so it depends on that cookie. Without the cookie a first registration would receive the HTML warning page and fail the MIME type check; once the cookie lapses an update check would fail the same way and leave the existing worker in place.
- **Dev tunnels.** The anti-phishing page is skipped when "the request `Accept` header doesn't contain `text/html`" or the user has already clicked continue ([dev tunnels security](https://learn.microsoft.com/en-us/azure/developer/dev-tunnels/security)). A worker script fetch does not ask for `text/html`, so it should not meet the page.
- **Private dev tunnels.** A request without the tunnel's sign-in is sent to sign in, and a redirect fails the worker script fetch.
- **After a tap** the browser opens the origin, where the warning page, sign-in or a dead tunnel is what the user meets. A notification `icon` URL, if one is set, is fetched by the browser from the origin.
- A failed update check does not stop the existing worker handling a `push`: the soft update runs after the event ([Service Workers, "Fire Functional Event"](https://w3c.github.io/ServiceWorker/#fire-functional-event)).

## 6. What the web monitor must do outbound

The web monitor as decided serves loopback only and makes no outbound connection. Web Push makes it an HTTPS client of Apple, Google, Mozilla and Microsoft, and pushes stop when the serving machine has no route to them (*inference*).

### The request

One `POST` to the subscription's endpoint per message, over HTTPS ([RFC 8030 §5, §8](https://www.rfc-editor.org/rfc/rfc8030#section-5)).

| Header | Rule | Source |
| --- | --- | --- |
| `TTL` | Mandatory; seconds the push service may hold the message. Omitted gives 400. 0 means deliver now or drop. The service may shorten it. | [RFC 8030 §5.2](https://www.rfc-editor.org/rfc/rfc8030#section-5.2) |
| `Urgency` | Optional: `very-low`, `low`, `normal` (default), `high` | [RFC 8030 §5.3](https://www.rfc-editor.org/rfc/rfc8030#section-5.3) |
| `Topic` | Optional; at most 32 characters of the URL-safe base64 alphabet. A new message replaces a pending one with the same topic. Visible to the push service. | [RFC 8030 §5.4](https://www.rfc-editor.org/rfc/rfc8030#section-5.4) |
| `Content-Encoding` | Exactly `aes128gcm` when there is a body | [RFC 8291 §4](https://www.rfc-editor.org/rfc/rfc8291#section-4) |
| `Authorization` | `vapid t=<JWT>, k=<public key>`; `k` is the uncompressed P-256 point, base64url | [RFC 8292 §3](https://www.rfc-editor.org/rfc/rfc8292#section-3) |

Per service: Apple stores a message "for 30 days or fewer" and a limited number per offline device [Apple-send]; autopush accepts a TTL of 0 to 2592000 seconds, and a `Topic` of ASCII alphanumerics on its errors page or alphanumerics plus `_` and `-` on its API page [Autopush-errors], [Autopush-http].

### The VAPID token

- A JWT signed with ES256 (ECDSA P-256, SHA-256), header `{"typ":"JWT","alg":"ES256"}` ([RFC 8292 §2](https://www.rfc-editor.org/rfc/rfc8292#section-2)).
- `aud`: the origin of the push service, taken from the endpoint URL. `exp`: "MUST NOT be more than 24 hours from the time of the request". `sub`: a `mailto:` or `https:` contact, "SHOULD" ([RFC 8292 §2, §2.1](https://www.rfc-editor.org/rfc/rfc8292#section-2)).
- One token per push service origin can be reused until it expires, and reuse is encouraged so the service can cache validation ([RFC 8292 §5](https://www.rfc-editor.org/rfc/rfc8292#section-5)). Apple: "Don't refresh your JWT more frequently than once per hour" [Apple-send]. web.dev's example uses 12 hours to allow for clock differences ([The Web Push Protocol](https://web.dev/articles/push-notifications-web-push-protocol)); the web monitor's clock must be roughly right (*inference*).

### TLS and HTTP version

- TLS is mandatory ([RFC 8030 §8](https://www.rfc-editor.org/rfc/rfc8030#section-8)). Requesting delivery "can be completed using HTTP/1.1"; HTTP/2 server push is used only between browser and push service ([RFC 8030 §1.1, §6](https://www.rfc-editor.org/rfc/rfc8030#section-1.1)).
- Apple: "APNs supports both HTTP/1.1 and HTTP/2.0. The default protocol is HTTP/1.1"; SNI is required, ALPN recommended, and no more than 100 unacknowledged requests per connection [Apple-send].
- No HTTP version statement was found for FCM, autopush or WNS.

### Hosts

| Push service | Host | Source |
| --- | --- | --- |
| Apple (Safari on iOS, iPadOS and macOS) | any subdomain of `push.apple.com` | [Apple-send]; [WK-iOS]; [WK-mac] |
| Google FCM (Chrome) | `https://fcm.googleapis.com/fcm/send/…`; a `/wp/` path exists behind a flag that is off by default. Formerly `android.googleapis.com/gcm/send/…` | [Cr-const] (*carried*); [Chrome: Web Push Interoperability Wins](https://developer.chrome.com/blog/web-push-interop-wins) |
| Mozilla autopush (Firefox) | `https://updates.push.services.mozilla.com/wpush/…` | [autopush documentation](https://mozilla-services.github.io/autopush-rs/); [Autopush-http] |
| Microsoft WNS (Edge on Windows) | Edge uses WNS, whose documented names are `*.notify.windows.com` and `*.wns.windows.com`. The endpoint host Edge hands to pages is not documented. | [Edge policy](https://learn.microsoft.com/en-us/deployedge/microsoft-edge-browser-policies/forcebuiltinpushmessagingclient); [WNS firewall allowlist](https://learn.microsoft.com/en-us/windows/apps/design/shell/tiles-and-notifications/firewall-allowlist-config) |

Autopush can bridge to "third party services like GCM and APNS" behind its own endpoint ([Autopush-http], *carried*); which Firefox builds use that is unverified.

### Responses

| Status | Meaning | Source |
| --- | --- | --- |
| 201 | Accepted for delivery, not delivered. `Location` names the message. | [RFC 8030 §5](https://www.rfc-editor.org/rfc/rfc8030#section-5) |
| 400 | Missing or bad `TTL`, `Urgency`, `Topic`, or encryption framing (`BadTtl`, `BadWebPushRequest`, …). Not retryable as sent. | [RFC 8030 §5.2 to §5.4](https://www.rfc-editor.org/rfc/rfc8030#section-5.2); [Apple-send]; [Autopush-errors] |
| 401 | Missing or invalid `Authorization` (autopush errno 109) | [Autopush-errors]; [RFC 8292 §4.2](https://www.rfc-editor.org/rfc/rfc8292#section-4.2) |
| 403 | VAPID token invalid or signed by the wrong key (`BadJwtToken`, `VapidPkHashMismatch`) | [RFC 8292 §4.2](https://www.rfc-editor.org/rfc/rfc8292#section-4.2); [Apple-send] |
| 404 | Subscription expired or unknown: delete it | [RFC 8030 §7.3](https://www.rfc-editor.org/rfc/rfc8030#section-7.3); [Autopush-errors] |
| 410 | Subscription gone: delete it | [Apple-send]; [Autopush-errors] |
| 413 | Body too large | [RFC 8030 §7.2](https://www.rfc-editor.org/rfc/rfc8030#section-7.2) |
| 429 | Rate limited; the service "SHOULD" send `Retry-After`. Apple: too many requests for one device. Autopush: honour `Retry-After`, else back off (default near 120 seconds). | [RFC 8030 §8.4](https://www.rfc-editor.org/rfc/rfc8030#section-8.4); [Apple-send]; [Autopush-errors] |
| 5xx | Push service fault. Autopush 503 errno 201 asks for exponential back-off; errno 202 allows an immediate retry. | [Autopush-errors]; [Apple-send] |

- The push service does the retrying toward the device, for as long as the TTL allows ([RFC 8030 §6.2](https://www.rfc-editor.org/rfc/rfc8030#section-6.2)). The sender retries only its own failed request.
- Microsoft Q&A threads report WNS ignoring `TTL` and answering 406 to some VAPID requests ([TTL thread](https://learn.microsoft.com/en-us/answers/questions/566758/windows-push-notification-service-ttl-support-appe), [406 thread](https://learn.microsoft.com/en-us/answers/questions/940324/406-not-acceptable-may-be-returned-when-sending-a)). These are user reports with no official answer.

### The endpoint comes from the browser

- The endpoint is whatever URL the web view posts to the web monitor. The specifications constrain it only by the browser choosing its push service ([Push API, "Push service"](https://w3c.github.io/push-api/#push-service)), and RFC 8030 treats it as an opaque capability URL ([§8.3](https://www.rfc-editor.org/rfc/rfc8030#section-8.3)). No specification or vendor document read discusses the sender validating it.
- Facts that bear on a server-side request forgery risk (*inference* throughout): a paired web view, or whoever can speak for it or sits in the transport, can submit any URL; the web monitor would then `POST` an encrypted body to it from the user's machine, which can reach loopback and private addresses. Status and timing could leak back if send results are reported to the web view.
- A VAPID token sent to a wrong host is bound to that host: its `aud` is that host's origin ([RFC 8292 §2](https://www.rfc-editor.org/rfc/rfc8292#section-2)), so it is not valid at a real push service. The `k` parameter discloses only the public key.
- The documented hosts above are few, and Apple and Microsoft publish theirs as wildcard domains for firewall allowlists. A fixed list would refuse browsers with other push services; which browsers those are was not surveyed.
- RFC 8030 does not require a sender to follow redirects from a push resource. Autopush documents a 301 only for its bridge API [Autopush-errors].

### What the web monitor would store

- A VAPID key pair, for as long as any subscription made with its public key is in use ([RFC 8292 §4.2](https://www.rfc-editor.org/rfc/rfc8292#section-4.2)).
- Per subscribed browser: the endpoint, the P-256 public key and the 16-octet auth secret ([RFC 8291 §2](https://www.rfc-editor.org/rfc/rfc8291#section-2)). Endpoint and secret together let their holder attempt notifications to that browser (*inference*).

### State of Rust support

Noted without recommendation.

- The [`web-push`](https://docs.rs/web-push/latest/web_push/) crate is at 0.11.0: `aes128gcm` payload encryption, VAPID signing, and an async client that is `isahc` (libcurl) by default or `hyper` 0.14 with `hyper-tls` behind a feature. It depends on Mozilla's `ece` 2.2 for the encryption and on `jwt-simple` with its pure-Rust feature for ES256 ([Cargo.toml](https://github.com/pimeys/rust-web-push/blob/master/Cargo.toml)).
- Its response mapping: 2xx is success; 400, 401, 404, 410 and 413 map to named errors; any 5xx maps to `ServerError` with `retry_after` always `None`; everything else, including 403 and 429, maps to `Other`. It never reads `Retry-After`, and its request builder does not check the endpoint's scheme or host ([request_builder.rs](https://github.com/pimeys/rust-web-push/blob/master/src/clients/request_builder.rs)).
- Without the crate the primitives needed are: ECDH on P-256 with a per-message key; HKDF-SHA-256; AES-128-GCM; ECDSA P-256 with SHA-256 in JWS form; base64url; a check that the browser's public key is on the curve ([RFC 8291 §3, §7](https://www.rfc-editor.org/rfc/rfc8291#section-3); [RFC 8292 §2](https://www.rfc-editor.org/rfc/rfc8292#section-2)); and an HTTPS client that trusts public roots. RFC 8291 gives a worked example with intermediate values ([RFC 8291 §5 and Appendix A](https://www.rfc-editor.org/rfc/rfc8291#section-5)).
- Which crates already in the workspace supply those primitives was not examined.

## Unverified

Not confirmed from a primary source, or differing between sources or versions:

1. **Nothing was run.** No browser was subscribed, no push sent, no tunnel used. In particular: push from a Home Screen web app whose origin is a dev tunnel, ngrok or Tailscale address; push on `http://localhost` in any browser; a Home Screen web app made from `http://localhost`. Section 5's interstitial and sign-in statements are inference from the fetch rules and the tunnel vendors' documents.
2. **Safari's count of three** is from the 2022 WebKit commit message. Whether current Safari counts the same way, whether the count resets, whether a visible page is exempt, and whether the penalty is loss of the subscription (commit, WebKit post) or of the permission (Apple's documentation) were not confirmed.
3. **Chrome's silent-push budget.** The enforcement code was read on `main`; the budget's size and how it is earned come from a 2017 article ("cost of silent push is 2", [Chrome: Budget API](https://developer.chrome.com/blog/budget-api)) and may have changed. Chrome's subscription expiry and refresh policy is not documented in anything read.
4. **Firefox.** Mozilla's support article on push would not load, so what Mozilla says it stores and whether Firefox must be running are unconfirmed. The quota is described only in a Bugzilla comment by a Firefox engineer, with no figure. Whether Firefox accepts `userVisibleOnly: false`, and whether Firefox for Android delivers through an FCM bridge, are unconfirmed.
5. **Edge.** That Edge on Windows uses WNS is documented; that its endpoints are on `*.notify.windows.com` comes only from user reports. Edge on macOS, Linux and Android, and delivery when Edge is closed, were not established.
6. **Apple's endpoint host.** Apple documents only `*.push.apple.com`; the commonly seen `web.push.apple.com` was not found in a primary source. Whether Apple requires `sub` or only rejects a malformed one is not stated.
7. **FCM.** No primary source was found for FCM's Web Push status codes, maximum TTL or HTTP version, nor for whether Chrome on Android depends on Google Play services. Other Chromium browsers' push services were not surveyed. The Chromium constants ([Cr-const]) and service file ([Cr-service]) are carried from the first revision.
8. **Permission prompts.** No primary source read says Chrome requires a user gesture; Chrome's quieter permission UI was not researched. Firefox's gesture rule is from BCD.
9. **`pushsubscriptionchange` and `window.pushManager` support** are from MDN browser-compat-data, a secondary source: Chrome 138, not on iOS, Firefox 162 for `window.pushManager`, none in Chrome.
10. **Declarative Web Push on the Mac**: macOS 15.4 by Apple's release notes, macOS 15.5 beta by the WebKit post. No required `Content-Type` was found in the draft or the post.
11. **Removing a Home Screen web app**, and what then happens to its subscription and permission; whether a Home Screen web app's data is ever evicted for disuse (WebKit says only that it does not expect it); whether iPhone browsers other than Safari get push outside a Home Screen web app.
12. **What a push service learns at subscribe time**, in particular whether it learns the web view's origin (the tunnel hostname), and what Apple or Google log about a device beyond what the RFCs imply.
13. **Replay and reordering** are inferred from the absence of any counter or timestamp in RFC 8291. No source says a push service does either, or that a browser detects a replay.
14. **Autopush's pages disagree**: payload 4096 or 4028; `Topic` alphabet with or without `_` and `-`. The TTL ceiling of 2592000 seconds is from its errors page.
15. **Delivery receipts** (RFC 8030 §5.1, §6.2) at the vendor push services.
16. **Lock screen.** Whether notification text shows on a locked screen by default on each platform.
17. **Rust.** The `web-push` crate was read at its `master` manifest and one source file, not audited; `ece`'s cryptographic backend and both crates' maintenance state were not examined.

How the sources were read: the Push API draft, the Service Workers draft, the WebKit commit message, Apple's Safari 18.4 release notes, the Edge policy page, the HTML worker-fetch algorithm and browser-compat-data were read as text directly. The RFCs, the WebKit posts, Apple's sending page, the Chromium source file, the web.dev and Chrome articles, the autopush pages, the ngrok and dev tunnel pages and the `web-push` crate files were read through an automated summary that quoted them, so a quotation here may differ slightly from the source and should be checked before it is relied on word for word.
