# What a static climon2 demo can show without a push sender

For [#2501](https://github.com/jackgeek/climon2/issues/2501) on the
[demo map](https://github.com/jackgeek/climon2/issues/2497). Source review,
2026-12-26, not a device run.

**Use an in-page preview on every device. Leave system notifications out
of the required journey.** A running page can ask some devices to show a
local sample now. That proves neither that a push arrived nor that anything
will wake up to send the next one.

## The permission-free experience

Show a card beside the simulated phone, or above the monitor on a small
screen: **“Notification preview · If this web view were in the background”**.
Show the simulated session's name, title and status. This is page content,
not a system prompt. In production a browser with a visible web view
would not receive this notification ([WPUSH-02, WPUSH-04][push]).
Keep the monitor's own [toast](../../GLOSSARY.md#monitor-interface) distinct.

Offer **Open session** and **Dismiss** by touch and keyboard. Open selects
the named session, or shows the sessions list if it has gone
([WPUSH-09][push]). The separate **Jump to attention** command picks the
newest pending session *now*, even if different ([WKEY-07][ui]). Rendering,
dismissing or merely refocusing must not acknowledge attention. Route the
selection through the normal [deferred acknowledgement][attention] rules:
wait for actual viewing; abandon it if the visitor moves on first
([WSEL-07][sessions]). Keep the pending indication and jump available
without the card. Replay should need no permission, installation, worker,
tab switch or real delay.

## What an optional “Try one local demo notification” could do

This would be a separate action, not a production notification switch.
Explain **before** asking that permission is for the origin
(`https://climon.org`, not just `/demo/`) and the device may show the
sample outside the page. Use only fixed fictional content marked “Demo”.
Even with an existing grant, show nothing automatically.

Use the top-level HTTPS page, check API availability and permission,
and request permission only for `default`, directly in that button's
activation, before awaiting other work. Only `granted` permits display.
For `denied`, dismissal, no prompt, missing APIs, revocation or errors,
keep the preview usable; never loop on a prompt or block the episode.
See [permission scope][permission], [browser restrictions][usage] and
[WebKit's gesture and origin checks][webkit-code].

| Environment | Local display, without a push subscription | What clicking can do |
| --- | --- | --- |
| Supporting desktop tab | `new Notification()` needs neither installation nor a service worker. Handle constructor failure and the asynchronous `error` event. | The object's `click` normally focuses the associated page. Handle selection there; interaction ends with that page. |
| Supporting mobile browser, e.g. Chrome on Android | Do not rely on the constructor: most mobile browsers throw. The page can call `showNotification()` on an **active** service worker registration. This path does not itself require installing a home-screen app in Chromium. | An already displayed persistent notification can outlive the tab. With no navigation URL, handle `notificationclick` in the worker where supported. |
| iPhone or iPad | Assume preview only in an ordinary tab. Apple's documented notification route is a Home Screen web app launched as an app (iOS/iPadOS 16.4+, direct user interaction). | Apple's Web Push documentation is **not** a device test of sender-free local display or click routing. Do not require installation or promise this path. |

Sources: [Notifications Standard][standard], [persistent vs non-persistent][types],
[mobile restrictions][usage], [desktop click][click], [Chromium's registration
checks][chromium], [worker click][worker-click], [WebKit's Home Screen requirements][ios].

If trying the worker route, serve a fixed same-origin JavaScript file in
a dedicated subdirectory such as `/demo/notifications/`, with [scope][scope]
limited to that directory and no page there. Use the returned registration
once active, not a requirement that the worker control the demo. On click,
use `waitUntil` and [include uncontrolled window clients][clients] to find
the matching demo, focus it and pass the simulated target to the page.
Otherwise try [opening the demo][open] from the click. Opening may fail or
reuse a window. A new page has no guarantee of the old in-memory run:
reject stale targets, offer the list or restart, never act on a reused
session number. Do not rely on exact OS appearance, replacement, focus
or a visible banner as the only way back.

## Why this is not ADR 0020

A [hidden page can freeze or be discarded][lifecycle]; an [idle worker
can be terminated][lifetime]. Neither is a reliable timer for the next
attention episode on a locked phone. Persistence of a **displayed**
notification is not delivery of a **future** event.

In [ADR 0020](../adr/0020-notifications-use-web-push.md) a paired browser
opts in. The web monitor decides when to send, encrypts the notification
and sends it with VAPID authentication via the browser vendor's push
service. Tapping opens the web view; the notification grants no access.
[Declarative Web Push][declarative] can remove the need for a worker in
WebKit, **not** the need for a subscription and sender. The static demo
should neither subscribe nor simulate a successful delivery receipt.

## Evidence to require

- In browser tests with [Playwright's page clock][clock] and [repo timing
  rules](../../AGENTS.md), replay at phone and wide sizes with keyboard
  and touch. Assert no permission request, worker registration or push
  subscription on the preview path. Check dismissal, newer and vanished
  targets, deferred viewing, and the same attention state in the TUI.
- Only if offering a local sample: stub absent APIs, permission outcomes,
  display and registration failures, click routing and stale runs. Verify
  that only the explicit action requests permission and that the preview
  always works. A stub proves application behavior, not OS delivery.
- Before advertising local support, check actual prompts, installation,
  display and tap behavior on the named desktop and phone browsers,
  including closed-tab recovery. Record browser, OS and launch mode.
  No such measurements here. Locked-phone delivery of a **new** event is
  the production [WMAN-03](../for-humans/behaviour/web-monitor/acceptance.md)
  device test, not a static-demo acceptance condition.

[push]: ../for-humans/behaviour/web-monitor/acceptance-commands.md
[ui]: ../for-humans/behaviour/web-monitor/acceptance-interface.md
[sessions]: ../for-humans/behaviour/web-monitor/acceptance-sessions.md
[attention]: ../../GLOSSARY.md#status-and-attention
[standard]: https://notifications.spec.whatwg.org/
[permission]: https://developer.mozilla.org/en-US/docs/Web/API/Notification/requestPermission_static
[usage]: https://developer.mozilla.org/en-US/docs/Web/API/Notifications_API/Using_the_Notifications_API
[webkit-code]: https://github.com/WebKit/WebKit/blob/main/Source/WebCore/Modules/notifications/Notification.cpp#L419-L450
[types]: https://developer.mozilla.org/en-US/docs/Web/API/Notifications_API
[click]: https://developer.mozilla.org/en-US/docs/Web/API/Notification/click_event
[chromium]: https://github.com/chromium/chromium/blob/main/third_party/blink/renderer/modules/notifications/service_worker_registration_notifications.cc#L49-L76
[worker-click]: https://developer.mozilla.org/en-US/docs/Web/API/ServiceWorkerGlobalScope/notificationclick_event
[ios]: https://webkit.org/blog/13878/web-push-for-web-apps-on-ios-and-ipados/
[scope]: https://developer.mozilla.org/en-US/docs/Web/API/ServiceWorkerContainer/register
[clients]: https://developer.mozilla.org/en-US/docs/Web/API/Clients/matchAll
[open]: https://developer.mozilla.org/en-US/docs/Web/API/Clients/openWindow
[lifecycle]: https://developer.chrome.com/docs/web-platform/page-lifecycle-api
[lifetime]: https://www.w3.org/TR/service-workers/#service-worker-lifetime
[declarative]: https://webkit.org/blog/16535/meet-declarative-web-push/
[clock]: https://playwright.dev/docs/clock
