# What browsers do to a hidden or sleeping page's timers and WebSocket

Research for [Establish what browsers do to a hidden or sleeping page's timers and WebSocket](https://github.com/jackgeek/climon2/issues/1025),
a child of [Chart the web monitor specification](https://github.com/jackgeek/climon2/issues/229).
It feeds [Define loss and recovery from the browser's side](https://github.com/jackgeek/climon2/issues/1015)
and decides no policy itself.

Researched 2026-12-13 against the WHATWG and W3C specifications, RFC 6455, Chrome, Microsoft and Apple documentation, and the Chromium, Gecko and WebKit source trees. **Nothing was run in a browser and nothing was measured**; every statement is a reading of a source. Each statement is tagged with where it comes from:

- *spec*: a specification or RFC.
- *vendor documentation*: a page published by the browser's vendor.
- *source*: the browser's source code, or a commit message in its repository.
- *inference*: my reading of how cited rules or code combine; no source states it outright.
- *unverified*: not confirmed from a primary source. These are gathered in [Unverified](#unverified).

MDN's browser-compat-data (BCD) is a secondary source and is named where used.

Terms: the *web monitor* is the program `c2 web` runs; the *web view* is its browser side. A *hidden* page is one whose `document.visibilityState` is `hidden`. *Frozen*, *discarded* and *back-forward cache* (bfcache) are used as the Page Lifecycle draft and the HTML Standard use them. An *application-level* heartbeat is an ordinary WebSocket message; a *protocol-level* ping is the Ping control frame of RFC 6455.

Source trees were read at one commit each, on 2026-12-13:

- Chromium `main` at `249d9171` (version 161.0.8217.0; stable Chrome was 160 that day, per chromiumdash).
- Firefox `main` at `4a6d5e67` (version 164.0a1).
- WebKit `main` at `735aa558` (version 627.1.12).

`main` is ahead of what users run, and Chromium can change any default from its servers without a release, so a constant read from source is the shipped default at best.

Sources cited more than once:

- [HTML-timers], [HTML-vis], [HTML-unload], [HTML-online], [HTML-reactivate]: sections of the WHATWG HTML Standard.
- [WS]: WHATWG WebSockets Standard.
- [RFC 6455]: The WebSocket Protocol.
- [PL]: Page Lifecycle, WICG draft (not a standard; Chromium only).
- [Cr-88]: Chrome, "Heavy throttling of chained JS timers beginning in Chrome 88".
- [Cr-57]: Chrome, "Background tabs in Chrome 57".
- [Cr-lifecycle]: Chrome, "Page Lifecycle API".
- [Cr-energy]: Chrome, "Freezing on Energy Saver".
- [Cr-memsaver]: Chrome, "Memory and Energy Saver mode".
- [Cr-ccns]: Chrome, "Enabling bfcache for Cache-Control: no-store".
- [webdev-bfcache]: web.dev (Google), "Back/forward cache".
- [Cr-status-ws]: chromestatus, "Disconnect WebSockets on BFCache entry".
- [Cr-page], [Cr-frame], [Cr-schedfeat], [Cr-blinkfeat], [Cr-domws], [Cr-wschan], [Cr-localframe], [Cr-netws], [Cr-netstream], [Cr-netsvc], [Cr-tcp], [Cr-freeze], [Cr-discard], [Cr-tracked], [Cr-throttler]: Chromium source files.
- [Fx-timeout], [Fx-prefs], [Fx-alljs], [Fx-ws], [Fx-wschan], [Fx-doc], [Fx-isolation], [Fx-docshell], [Fx-unloader]: Gecko source files. [Fx-bug]: Mozilla bug 2003986.
- [WK-page], [WK-timer], [WK-prefs], [WK-pool], [WK-ws], [WK-wschan], [WK-bfcache], [WK-settings], [WK-throttler], [WK-webprocess], [WK-appstate]: WebKit source files.
- [Apple-life], [Apple-bg]: Apple, UIKit app life cycle documentation.
- [Edge-sleep]: Microsoft, "Sleeping tabs FAQ".

## Summary

1. **An open WebSocket no longer protects a Chrome or Edge page's timers.** A hidden page's timers run at most once a second. Timers chained five deep or more (every `setInterval`) run at most **once a minute** once the page has been hidden for 1 minute if it had finished loading, or 5 minutes if not, and has been silent for 30 seconds. Chrome 57 exempted pages with a WebSocket from its CPU-budget throttling; that exemption was switched off by default in March 2021 and the switch was deleted in April 2023. Only audio and WebRTC exempt a page now.
2. **Firefox** clamps a hidden page's timers to once a second. Its heavier budget throttling does not apply to a page with an open WebSocket. **WebKit** aligns a hidden page's timers to once a second and has a further mode, off by default in WebKit and set by the embedding application, that stretches the interval as the page stays hidden. Whether Safari turns it on was not established.
3. **Message handlers are not timers.** In Chromium a WebSocket `message` event runs on a task queue that is not throttled, so a hidden page can answer a message at once. That holds until the page is frozen.
4. **A frozen Chromium page now loses its WebSocket.** Since Chrome 149 (mid-2026) Blink fails an open WebSocket when the page's frames enter the frozen state. The change was announced for the back-forward cache, but the code keys on the frozen state, which freezing a hidden tab also sets (*inference*, not measured). The page gets `error` and `close` (code 1006) when it is resumed. Chrome on Android freezes a hidden, silent page after 1 minute; desktop Chrome freezes only CPU-heavy hidden tabs under Energy Saver; Edge freezes "sleeping" tabs.
5. **An iPhone suspends the whole browser**, page script and network code together, "briefly" after the user leaves it or locks the phone. No source gives a figure. WebKit allows a web process up to 20 seconds to prepare. Nothing tells the page it is about to stop except `visibilitychange`.
6. **The browser answers protocol-level pings itself, without the page.** In Chromium and Firefox the code is in the network stack, outside the page's process. A pong therefore proves the browser and the path are alive and says nothing about the page's script. Page script can neither send a ping nor see one.
7. **No specification bounds how long a browser may take to notice a dead connection.** Chromium sets no idle timeout on a WebSocket. Calling `close()` on a dead connection can take 60 seconds in Chromium, and 20 in Firefox, to produce a `close` event.
8. **A page cannot tell a refused handshake from a network failure.** The specification forbids it: every failure is `error` then `close` with code 1006 and no reason, and a redirect is a failure. Only a close frame sent after a completed handshake carries a code and reason to the page.
9. **`visibilitychange` is the event to rely on for "the page is back".** `pageshow` with `persisted` reports a return from the back-forward cache. `resume` exists only in Chromium. `online` is, in the specification's words, "inherently unreliable". After a wake, a socket can still read as open; only traffic shows whether it is.
10. **A `no-store` page with a WebSocket stays out of the back-forward cache in Chrome and Firefox, and in Safari when it is served over HTTPS.** Each engine has a different reason, and WebKit's `no-store` rule does not cover a page served over plain HTTP. A discarded tab is reloaded from the network when shown; only Chromium tells the page it happened (`document.wasDiscarded`).

## 1. Timers in a hidden page

### What the specifications say

- A timer may always be late. The timer algorithm ends with "Optionally, wait a further implementation-defined length of time", there "to allow user agents to pad timeouts as needed to optimize the power usage of the device" ([HTML-timers]). Every throttle below rests on that sentence. (*spec*)
- A timer counts only time during which the document "has been fully active", so a document in the back-forward cache does not run timers ([HTML-timers]). (*spec*)
- No specification says how a hidden page's timers are slowed, after how long, or what exempts a page. (*spec*, by absence)

### Chrome and Edge on desktop, Chrome on Android

Three throttles stack ([Cr-88]; constants confirmed in [Cr-page], [Cr-schedfeat]):

- **Once a second.** A hidden page's timers are checked once a second. Since Chrome 11 ([Cr-57]). (*vendor documentation*, *source*)
- **CPU budget.** After 10 seconds hidden, timer tasks may use 1% of a core, with a 3-second ceiling on saved budget. Since Chrome 57 ([Cr-57]; `kDefaultBackgroundBudgetAsCPUFraction = .01`, `kThrottlingDelayAfterBackgrounding = 10 s` in [Cr-page]). (*vendor documentation*, *source*)
- **Once a minute ("intensive").** Since Chrome 88 (January 2021), a timer whose chain count is 5 or more is checked once a minute when the page has been hidden past a grace period, has been silent for 30 seconds and is not using WebRTC ([Cr-88]). A timer is chained when it is set from a timer callback; each `setInterval` tick counts. (*vendor documentation*)
  - The grace period was 5 minutes. Since April 2023 it is shorter for a page that had finished loading when it was hidden (commit `4297a0f4`, 2023-04-18). The value on `main` is 60 seconds: `kIntensiveWakeUpThrottling_GracePeriodSeconds_Default = 5 * 60`, `…GracePeriodSecondsLoaded_Default = 60` ([Cr-schedfeat]). (*source*)
  - A timer chained fewer than 5 deep stays at once a second ([Cr-88]; only the high-nesting timer queue is marked intensively throttleable in [Cr-frame]). A timer set from a `message` handler starts a new chain. (*vendor documentation*, *source*; the last sentence is *inference* from the HTML nesting-level rule)
  - Changing the title or favicon lifts intensive throttling for 3 seconds ([Cr-page]). An enterprise policy can force the feature on or off ([Cr-schedfeat]). (*source*)

**Does a WebSocket exempt the page? No, not since 2021.**

- Chrome 57 exempted "applications with real-time connections (WebSockets and WebRTC), to avoid closing these connections by timeout" from the CPU budget; the once-a-second rule still applied ([Cr-57]). (*vendor documentation*, dated 2017)
- The Chrome 88 post lists only audio and WebRTC as exemptions from intensive throttling, and its test flags include `AllowAggressiveThrottlingWithWebSocket` ([Cr-88]). (*vendor documentation*)
- That feature was enabled by default on all platforms on 2021-03-08 (commit `b3ca8d2b`, "at 50% of Stable" on desktop at the time) and the flag was removed on 2023-04-14 as "enabled by default for >1 year" (commit `615c1810`). (*source*)
- On `main`, opening a WebSocket registers only a back-forward-cache policy with the scheduler, not `DisableAggressiveThrottling` ([Cr-wschan] lines 297–316). Both the CPU budget and intensive throttling are skipped only when a frame has that opt-out ([Cr-page], [Cr-frame]). (*source*)

Chrome on Android uses the same scheduler code; the constants above are not per-platform. What differs on Android is freezing (section 2). Edge is built on Chromium; that it keeps these defaults is *unverified*.

### Firefox

- A background window's timers are clamped to 1000 ms (`dom.min_background_timeout_value`, [Fx-prefs]; applied in [Fx-timeout]). (*source*)
- Budget throttling starts 30 seconds after the window goes to the background (`dom.timeout.throttling_delay` = 30000). A background window earns 1 ms of timer run time per 100 ms, holds at most 50 ms, and a timer is delayed by at most 15 seconds (`dom.timeout.background_budget_regeneration_rate` = 100, `…background_throttling_max_budget` = 50, `…budget_throttling_max_delay` = 15000; [Fx-prefs]). (*source*)
- **A window with an open WebSocket is exempt from budget throttling**, as is one with an active WebRTC connection or an active IndexedDB database (`TimeoutManager::BudgetThrottlingEnabled`, [Fx-timeout]). The 1000 ms clamp still applies. (*source*)
- Firefox for Android was not examined separately. (*unverified*)

### Safari on macOS and on iPhone

- WebKit aligns a hidden page's timers to 1 second (`DOMTimer::hiddenPageAlignmentInterval()` = `1_s`, [WK-timer]) when the page is "visually idle" and `HiddenPageDOMTimerThrottlingEnabled` is on, which is the default on Apple platforms ([WK-page] `updateTimerThrottlingState`, [WK-prefs]). (*source*)
- A second mode stretches the alignment interval to match how long the page has been hidden, up to a limit of 20 seconds multiplied by the number of pages that have the mode on ([WK-page] `updateDOMTimerAlignmentInterval`; [WK-pool] `updateHiddenPageThrottlingAutoIncreaseLimit`). It is off by default in WebKit and is for the embedding application to set (`HiddenPageDOMTimerThrottlingAutoIncreases`, `status: embedder`, default `false`, [WK-prefs]). It is not applied while the page is audible, loading or capturing media. (*source*) Whether Safari sets it is *unverified*; Safari's own code is not public.
- Nothing in that code looks at WebSockets, so an open WebSocket exempts nothing. (*source*, by absence)
- On an iPhone the timers matter for only a short time, because the whole process is suspended (section 2).

### Side by side

| | Hidden timers | Heavier throttle | Exempt because of an open WebSocket |
|---|---|---|---|
| Chrome, Edge (desktop); Chrome (Android) | once a second | 1% CPU after 10 s; chained timers once a minute after 1 min hidden (5 min if still loading) and 30 s silent | no (since March 2021) |
| Firefox | once a second | budget after 30 s, delay up to 15 s | from the budget, yes; from the 1 s clamp, no |
| Safari (macOS, iPhone), Home Screen web app | once a second | embedder-set growing interval, limit 20 s × pages; Safari's setting unverified | no |

## 2. Message handlers, freezing, suspension and discarding

### Message handlers in a hidden page

- A received message makes the browser "queue a task" on the WebSocket task source ([WS], "Feedback from the protocol"). It is not a timer, and the timer padding rule does not apply to it. (*spec*)
- In Chromium, WebSocket tasks go to a queue that can be frozen and deferred but is **not throttleable**; the comment reads "Throttling following tasks may break existing web pages, so tentatively these are unthrottled" ([Cr-frame] lines 528–557). The wake-up and CPU budgets are applied only to throttleable queues ([Cr-frame] `UpdateThrottlingForTaskQueue`). So a hidden, unfrozen page runs its `message` handler without waiting for a timer slot. (*source*)
- In Gecko and WebKit the throttles found are in the timer code only ([Fx-timeout], [WK-page]). The delivery path of a WebSocket message in a hidden page was not traced end to end in either. (*source* for the timer code; otherwise *unverified*)
- A reply that the handler schedules with `setTimeout` is a timer again and gets the hidden-page delay. (*inference*)

### Freezing

- The Page Lifecycle draft defines *frozen*: "any tasks associated with the document will not run". The browser "may" freeze a hidden page after a grace period. The draft's own example is "In mobile Chrome, tabs that have been in background for (at least) 5 minutes, may be frozen" ([PL] §5.4.1). The draft does not mention WebSockets. (*spec*, draft)
- Chrome's documentation: freezing suspends "event handlers (for example, input, network, and sensor)", timers and promise resolvers ([Cr-energy]); a page should, on `freeze`, "stop any network polling or close any open Web Socket connections" ([Cr-lifecycle]). (*vendor documentation*)
- `freeze` and `resume` are fired only by Chromium browsers (BCD: Chrome 68; not Firefox, not Safari).

**Chrome on Android.** The scheduler freezes an ordinary page that is hidden and not playing audio after `kDefaultDelayForBackgroundTabFreezing`, which is `base::Minutes(1)` on `main` ([Cr-page] lines 56–57, `UpdateFrozenState`). The feature (`kStopInBackground`) is on by default only on Android, and off on desktop ([Cr-blinkfeat]). The only conditions are "not visible" and "not audible"; an open WebSocket does not prevent it. (*source*) The draft's "5 minutes" is older; when it became 1 minute was not traced.

**Chrome on desktop.** There is no timed freeze. The freezing policy freezes a set of connected pages when every page has a freezing vote, or under Energy Saver when the group is CPU-intensive (class comment in [`freezing_policy.h`](https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/components/performance_manager/freezing/freezing_policy.h)). From Chrome 133 (February 2025) Energy Saver freezes a tab group that has been hidden and silent for more than five minutes and is CPU-intensive, unless it uses audio or video conferencing, controls an external device, or holds "a Web Lock or an IndexedDB connection that blocks operations outside the group" ([Cr-energy]). The source's list of reasons not to freeze adds, among others, `kNotificationPermission`, `kWebRTC` and `kLoading`; **it has no WebSocket entry** ([Cr-freeze]). (*vendor documentation*, *source*)

**Edge.** "Sleeping tabs builds upon the core of Chromium's 'freezing' technology." Background tabs sleep "after 2 hours of inactivity", adjustable in settings. The listed activities that prevent sleep include holding a Web Lock or an IndexedDB transaction, playing audio and being an intranet site; an open WebSocket is not listed ([Edge-sleep], dated September 2020). (*vendor documentation*) The current default interval is *unverified*.

**Firefox, Safari on macOS.** No timed freeze of a hidden tab was found in either source tree. This is weak evidence: it is an absence in the files read. (*unverified*)

### What happens to the WebSocket of a frozen Chromium page

- **Since Chrome 149.** `DOMWebSocket::ContextLifecycleStateChanged` now does this when the frame's state becomes `kFrozen`: pause the socket's event queue, then, if the socket is connecting or open, `channel_->Fail("Page entered Back-Forward Cache.", …)` ([Cr-domws] lines 601–622). The behaviour is behind the `DisconnectWebSocketOnBFCache` feature, which was enabled by default on 2026-06-29 (commit `3c294332`). chromestatus lists it for Chrome 149 on desktop, Android and iOS, with an enterprise policy `BackForwardCacheForWebSocketsAllowed` to switch it off until Chrome 157 ([Cr-status-ws]). It was switched off again for Android WebView on 2026-10-04 "as part of an incident response" (commit `909c8e96`). (*source*, *vendor documentation*)
- The published description speaks only of the back-forward cache. But `kFrozen` is the single frozen state: a frame gets it whenever `Page::Frozen()` is true, and the scheduler's freeze of a hidden tab sets that too ([Cr-localframe] `OnPageLifecycleStateUpdated`; [Cr-page] `SetPageFrozenImpl`). So on my reading **any freeze fails the socket**: the 1-minute Android freeze, an Energy Saver freeze, and a bfcache entry alike. (*inference* from source; not measured, and the most important thing here to measure)
- The failure is not told to the page until it runs again. The `error` and `close` events (code 1006, per [WS]) sit in the paused queue and are dispatched after the page is resumed ([Cr-domws] `EventQueue`; [Cr-status-ws]: "When a page is restored from BFCache, the browser fires the error and close events"). The server sees the connection drop at the freeze. (*source*; the server-side half is *inference*)
- **Before Chrome 149**, and where the policy or WebView override applies, a frozen page's socket stayed open with its events queued in the page ([Cr-domws]). The network service stops reading from the socket while the page has unconsumed data frames (`while (!event_interface_->HasPendingDataFrames())` in [Cr-netws] `ReadFrames`; [Cr-netsvc]). So the server would see its sends stall once buffers fill, and a ping queued behind unread data would go unanswered. (*source*; the consequence is *inference*)

### An iPhone: Safari and a Home Screen web app

- "When the user exits a foreground app, that app moves to the background state briefly before UIKit suspends it" ([Apple-bg]); a dismissed scene goes "to the background state and eventually to the suspended state" ([Apple-life]). Apple gives no duration. (*vendor documentation*)
- WebKit ties a page's visibility to the application's scene entering the background or foreground ([WK-appstate]). When a web process has no remaining activity, WebKit tells it to prepare to suspend, allows `processSuspensionTimeout { 20_s }`, then lets the system suspend it ([WK-throttler]). Preparing to suspend frees memory and freezes layers; it does nothing to WebSockets ([WK-webprocess] `prepareToSuspend`). The network process, which owns the socket ([WK-wschan]), is told to prepare to suspend in the same way. (*source*)
- So on an iPhone the page's script, and the code that would answer a ping, both stop shortly after the user leaves Safari or locks the phone. "Within seconds" is consistent with these sources but no source states a figure. (*inference*; the figure is *unverified*)
- What the system does to a suspended process's open TCP connection, and whether the page gets a `close` event on return, were not found in a primary source. (*unverified*)
- A Home Screen web app runs on WebKit as its own application. Nothing read distinguishes its suspension from Safari's. (*unverified*)
- WebKit has no `freeze`, `resume` or `wasDiscarded` (BCD).

### Discarding

- A discarded page is destroyed; when the user returns, the tab is loaded again and `document.wasDiscarded` is true ([PL] §5.4.3). No event fires at the discard: "there is no event that fires when a tab is discarded" ([Cr-memsaver]). (*spec* draft, *vendor documentation*)
- Chrome has discarded tabs under memory pressure for years and, since Chrome 108 with Memory Saver, discards "tabs that have been unused in the background for some time" ([Cr-memsaver]). (*vendor documentation*)
- Chrome's reasons not to discard include audible, capturing, connected to USB or Bluetooth, pinned, DevTools open, notification permission granted, title or favicon updated in the background, and form interaction. **An open WebSocket is not a reason** ([Cr-discard]). (*source*)
- `wasDiscarded` is documented for desktop Chrome, with Android "being tracked" ([Cr-lifecycle]). (*vendor documentation*)
- Firefox unloads tabs only on low memory (`browser.tabs.unloadOnLowMemory`: on for Windows and macOS builds, off for Linux), never one used in the last 10 minutes, and never one playing media, using WebRTC or in picture-in-picture; a WebSocket is not a criterion ([Fx-unloader]; pref values from `browser/app/profile/firefox.js`). (*source*)
- Safari's handling of memory pressure was not researched. On an iPhone a background page can be thrown away and loaded afresh when shown; the page is given no signal that this happened. (*unverified*)
- When a page is destroyed its WebSocket is closed with code 1001 if the closing handshake can still be started ([WS], "make disappear"). (*spec*)

## 3. Protocol-level pings

- "Upon receipt of a Ping frame, an endpoint MUST send a Pong frame in response, unless it already received a Close frame. It SHOULD respond with Pong frame as soon as is practical" ([RFC 6455] §5.5.2). An unsolicited Pong "serves as a unidirectional heartbeat" (§5.5.3). (*spec*)
- Pings and pongs "are not currently exposed in the API". A browser "may send ping and unsolicited pong frames as desired", and "must not use pings or unsolicited pongs to aid the server" ([WS] §5). **Page script can neither send a ping nor see one arrive.** (*spec*)
- **Chromium** answers in the network stack: on a Ping, `WebSocketChannel` sends a Pong at once while connected ([Cr-netws] lines 829–837). That code runs in the network service, not in the page's process. It sends no pings of its own. (*source*)
- **Firefox** answers in `WebSocketChannel` on the socket thread (`GeneratePong`, [Fx-wschan]). It sends a ping of its own only when the network link changes, and then fails the connection if nothing is received within 10 seconds (`OnNetworkChanged`; `network.websocket.timeout.ping.response` = 10; periodic pings are off, `network.websocket.timeout.ping.request` = 0; [Fx-alljs]). (*source*)
- **WebKit** on Apple platforms hands the connection to the system's `NSURLSessionWebSocketTask` in the network process ([WK-wschan]); WebKit's own code in that file handles no ping. That the system answers pings is required by the RFC but its code is not public. (*source* for the hand-off; the answer is *unverified*)
- So in Chromium and Firefox a pong comes back while the page's script is throttled, and would come back while it was frozen with the socket still open. A pong does not show that the page's script is running. (*inference*)
- Two limits on that. In Chromium a ping behind data frames the page has not consumed is not read (section 2). On an iPhone the process that would answer is suspended with the page. (*inference*)

## 4. Dead connections and failed handshakes

### How long a dead connection can go unreported

- Neither [WS] nor [RFC 6455] sets a limit. A connection whose peer has vanished without closing produces no event until the browser's network stack notices. (*spec*, by absence)
- Chromium has no idle or read timeout on an open WebSocket ([Cr-netws]). It turns on TCP keepalive with a 45-second idle time on desktop, and not on Android or iOS, where "TCP keep alive wakes up the radio" ([Cr-tcp]). Keepalive probes the next TCP hop only: a tunnel's edge, or the loopback interface. The same comment says a silently dropped connection is found only by retransmission, "tens of seconds or even minutes of delay, depending on OS", and only once something is sent. (*source*)
- After the page calls `close()`, Chromium waits up to 60 seconds for the server's Close frame, then 2 seconds for the connection to end (`kClosingHandshakeTimeoutSeconds`, `kUnderlyingConnectionCloseTimeoutSeconds`, [Cr-netws]). Firefox waits 20 seconds (`network.websocket.timeout.close`, [Fx-alljs]). So a `close` event can lag a `close()` call on a dead connection by a minute. (*source*)
- An opening handshake that gets no answer times out after 240 seconds in Chromium (`kHandshakeTimeoutIntervalInSeconds`, [Cr-netstream]) and 20 seconds in Firefox (`network.websocket.timeout.open`, [Fx-alljs]). (*source*) WebKit's figures were not found. (*unverified*)
- Browsers also delay reconnects themselves. Firefox delays a new connection to a host and port that recently failed, starting at 200–400 ms and growing by half each time to at most 60 seconds ([Fx-wschan] `FailDelay`). Chromium delays a new connection from a process by a random time that doubles with each pending connection and with the ratio of failed to successful ones, reaching at most 1–5 seconds; with none pending and none failed the delay is negligible ([Cr-throttler] `CalculateDelay`). [RFC 6455] §7.2.3 says a client "SHOULD" delay a first reconnect by a random time, suggesting 0 to 5 seconds, then back off. (*source*, *spec*)

### What a failed handshake tells the page

- **Nothing.** The browser fires `error` and then `close` with `wasClean` false, code 1006 and an empty reason. "User agents must not convey any failure information to scripts in a way that would allow a script to distinguish" an unresolvable host, an unroutable host, a refused connection, a failed TLS handshake, a server that "did not complete the opening handshake (e.g. because it was not a WebSocket server)", a rejected option, or an abrupt close after the handshake. "In all of these cases, the WebSocket connection close code would be 1006." The stated reason: telling them apart "would allow a script to probe the user's local network" ([WS], "Feedback from the protocol"). (*spec*)
- **No status code.** A 401 or 403 answer to the upgrade request is one of those cases. Chromium's network code knows the response code ([Cr-netstream] `OnResponseStarted`), but Blink only writes a failure message to the console, and its comment says the reason "is only for logging and should not be provided for scripts"; the page gets `error` and a close with 1006 and an empty reason ([Cr-wschan] `TearDownFailedConnection`). (*spec*, *source*)
- **No redirect.** The handshake request is made with redirect mode "error" ([WS], "establish a WebSocket connection"). [RFC 6455] §4.1 lets a server answer 3xx but says clients "are not required to follow them", and browsers do not. A redirect is a 1006 failure like the rest. (*spec*)
- **What does reach the page** is a Close frame received on an established connection: the `close` event carries "the WebSocket connection close code" and reason ([WS]). Codes 4000–4999 are "reserved for private use … by prior agreements between WebSocket applications" ([RFC 6455] §7.4.2). (*spec*)

## 5. Events that tell a page it is back

- **`visibilitychange`.** The browser determines a page's visibility; the specification's examples are a minimized window, a background tab and a task switcher covering the page ([HTML-vis]). The older W3C text also listed "the operating system's lock screen covers the user agent" ([PV2]); the HTML Standard no longer lists cases. (*spec*) Chrome's documentation calls the change to hidden "often the last state change that's reliably observable by developers (this is especially true on mobile…)" ([Cr-lifecycle]). On an iPhone, WebKit drives visibility from the application's scene entering the background and foreground ([WK-appstate]). (*vendor documentation*, *source*) Supported everywhere; Safari before 14.1 did not fire it when navigating away (BCD).
- **`pageshow`.** Fired with `persisted` true when a document is restored from the back-forward cache, after its visibility is set to visible ([HTML-reactivate]). It also fires after every ordinary load, with `persisted` false. It says nothing about a tab that was merely hidden. (*spec*)
- **`resume`.** Fired when a frozen page is unfrozen, including on return from the back-forward cache, before `pageshow` ([PL] §5.4.2; [webdev-bfcache]). Chromium only (BCD). (*spec* draft, *vendor documentation*)
- **`online`.** Fired when `navigator.onLine` turns true. "This attribute is inherently unreliable. A computer can be connected to a network without having Internet access" ([HTML-online]). It reports a change of network interface state, not that the web monitor can be reached, and nothing requires it after a sleep during which the network did not change. (*spec*)
- **`close` on the socket.** Reliable once the browser knows the connection is gone, and section 4 shows that can be late. On a frozen Chromium page it is delivered at resume (section 2).
- **After a phone was locked.** No primary source describes, for any browser, the order or certainty of events when a phone wakes, or whether a timer that came due during the sleep fires at once. From the pieces above: the page gets `visibilitychange` when it is shown again; in Chrome on Android, if it was frozen, `resume` and then the queued `error` and `close`; on an iPhone, possibly no `close` until the dead connection is noticed. (*inference*; *unverified*)

## 6. The back-forward cache and discarded tabs

### What the specification says

- On unload, for "each WebSocket object … whose relevant global object is window, make disappear webSocket. If this affected any WebSocket objects, then make document unsalvageable given document and 'websocket'" ([HTML-unload], unloading document cleanup steps). As written today, a document with a WebSocket cannot be kept. (*spec*)
- A change to remove that step and instead close the connection on entry is an open pull request, [whatwg/html #12349](https://github.com/whatwg/html/pull/12349), opened 2026-04-09 and not merged on 2026-12-13. (*spec* process)
- The HTML Standard does not mention `Cache-Control: no-store` in connection with the back-forward cache. Chrome's documentation agrees: "While it is not required by the HTML spec, browsers typically take Cache-Control: no-store as a signal to avoid placing the page in bfcache" ([Cr-ccns]). (*spec* by absence, *vendor documentation*)
- A document kept in the back-forward cache is the whole document, kept alive in its session history entry: its DOM and its script heap, with tasks and timers paused ([HTML-unload], [HTML-timers]; [webdev-bfcache]: "browsers pause any pending timers or unresolved promises for pages in bfcache"). For the web view that would be everything on screen and in the terminal's scrollback. (*spec*, *vendor documentation*)

### Chrome and Edge

- **`no-store` alone no longer keeps a page out.** Chrome has let `no-store` pages into the back-forward cache since a rollout that began in Chrome 116 and was to reach all users in March and April 2025. Such a page is evicted when cookies or other authorization change, is kept for 3 minutes rather than the usual 10, and can be barred by the `AllowBackForwardCacheForCacheControlNoStorePageEnabled` policy ([Cr-ccns]). (*vendor documentation*)
- **`no-store` with a WebSocket does.** "Use of the following APIs for pages using Cache-Control: no-store will continue to make those pages ineligible for bfcache: WebSocket, WebTransport, WebRTC", and these block "even if they are not being used at the time of leaving the page" ([Cr-ccns]). In source this is the sticky feature `kWebSocketSticky`, "websocket-used-with-ccns", registered on every `connect` and never cleared ([Cr-wschan], [Cr-tracked]). (*vendor documentation*, *source*)
- **A WebSocket alone no longer does.** Until Chrome 149 an open WebSocket kept any page out. Since Chrome 149 the page goes in and the socket is closed on entry ([Cr-status-ws]; [webdev-bfcache]: "Chrome (as of 149) and Safari do no block on open WebSockets but other browsers do" (sic)). (*vendor documentation*)
- So a web view page served `no-store` that has opened its WebSocket is not kept by Chrome. A `no-store` page that has not opened one, such as a sign-in page, can be kept for up to 3 minutes. (*inference* from the two rules)
- Edge is assumed to follow Chromium here. (*unverified*)

### Safari

- A main frame is not cached when it is HTTPS and its response has `Cache-Control: no-store`: the test is `document->url().protocolIs("https"_s) && documentLoader->response().cacheControlContainsNoStore()` ([WK-bfcache] line 157). **The rule is for HTTPS only**; a `no-store` page loaded over plain HTTP is not excluded by it. (*source*)
- A WebSocket does not keep a page out. On suspension for the back-forward cache WebKit fails the connection: `channel->fail("WebSocket is closed due to suspension.")` ([WK-ws] `suspend`). (*source*) The error and close events are queued as tasks, so the page should get them when it is restored. (*inference*)
- A cached page expires after 30 minutes by default (`BackForwardCacheExpirationInterval`, [WK-settings]). Whether Safari changes that is *unverified*.
- The same code serves Safari on macOS, on an iPhone and a Home Screen web app. (*inference*)

### Firefox

- A `no-store` response marks the session history entry so that layout state is not saved, and a page whose entry is so marked is not tried for the back-forward cache ([Fx-docshell] `ShouldDiscardLayoutState`; [Fx-isolation]: the cache is tried only if `GetSaveLayoutStateFlag()`). (*source*)
- An open WebSocket also keeps the page out, because it is a pending request in the document's load group (`BFCacheStatus::REQUEST`, [Fx-doc] `CanSavePresentation`). A Mozilla patch description says so: "The document loadgroup check blocks BFCache for as long as a WebSocket's request is in the loadgroup" ([Fx-bug], November 2026; the bug, "Make websockets work with bfcache", is open). (*source*)
- If a window with a WebSocket is frozen anyway, the socket is closed with code 1001 ([Fx-ws] `FrozenCallback`). (*source*)

### Side by side

| | `no-store` page | Page with an open WebSocket | `no-store` page that has used a WebSocket |
|---|---|---|---|
| HTML Standard | no rule | not kept (change proposed) | not kept |
| Chrome, Edge | kept up to 3 min, evicted on cookie change | kept since Chrome 149, socket closed; not kept before | **not kept** |
| Firefox | not kept | not kept | **not kept** |
| Safari | not kept if HTTPS; no rule for HTTP | kept, socket closed | **not kept if HTTPS**; kept if HTTP |

### A discarded tab shown again

- The tab is loaded again from the network as a new document. Script state, the socket and anything not saved by the page are gone ([PL] §5.4.3; [Cr-memsaver]: "the page will be reloaded automatically"). (*spec* draft, *vendor documentation*)
- In desktop Chrome and Edge `document.wasDiscarded` is true on that load. Firefox and Safari give no signal (BCD). The page cannot tell a discard from a reload any other way. (*vendor documentation*, BCD)
- A `no-store` page has no cached copy to reload from, so the reload is a full request to the web monitor, with whatever credential the browser still holds. (*inference*)

## 7. What follows for the questions under decision

These are consequences of the findings, not decisions. All are *inference* and none was measured.

**Which side sends the heartbeat.**

- A heartbeat the page sends on a timer cannot meet a 15-second deadline at the server from a hidden desktop Chrome or Edge tab. After a minute hidden, a `setInterval` fires about once a minute. The WebSocket does not exempt it.
- A heartbeat the server sends, which the page answers from its `message` handler, does not depend on a timer. On the Chromium source reading the answer is not throttled in a hidden tab. For such a design a 15-second server-side deadline looks safe for a hidden desktop tab, with these exceptions, in each of which the page cannot answer at all: the tab is frozen (Energy Saver on a CPU-heavy tab, an Edge sleeping tab), discarded, or the computer is asleep. In those cases the server dropping the view is the correct outcome, and since Chrome 149 a freeze drops the connection anyway.
- The answer must be sent from the handler itself, not from a timer the handler sets.
- A protocol-level ping from the server keeps traffic on the connection and tests the path and the browser, with no page script involved. It cannot show that the page is running. Whether a tunnel counts ping frames as activity is for the tunnel research, not this note.
- The page's own check that the server is still there has to be a timer, and in a hidden Chrome tab a chained timer may run a minute late. A one-shot timer re-armed from each received heartbeat starts a new chain and stays at the once-a-second rate. A check made on `visibilitychange` to visible needs no timer.

**Detecting a woken phone.**

- An iPhone stops the page and its network code together, so the server sees silence, not a close, and the tunnel cuts the connection at its own limit. A phone running Chrome on Android freezes the page after a minute, which since Chrome 149 closes the socket.
- On return the dependable signal is `visibilitychange` to visible. The socket may then read as open when it is not. Only an exchange with the server, bounded by a short wait, settles it. `close` may arrive at once (Chrome, queued from the freeze), late, or after a `close()` call by up to a minute.
- Comparing the wall clock against the last time a heartbeat was seen, on `visibilitychange` and in the heartbeat handler, detects a sleep that no event reported.

**Telling a refused handshake from a network failure.**

- The page cannot, by design. A server that wants the page to know it was refused has two routes the specifications leave open: complete the handshake and then send a Close frame with a private code (4000–4999) and reason, which the `close` event delivers; or answer an ordinary HTTP request from the page, whose status code `fetch` does expose.
- Through a tunnel, either answer can be replaced by the tunnel's own page or error. That is outside this note.

**The back-forward cache.**

- Today a web view served `no-store` over HTTPS that has opened its WebSocket is kept by none of the three engines. The reasons differ per engine and two of them are changing: Chrome now keeps `no-store` pages that used no WebSocket, and Firefox is working on keeping pages with a WebSocket.
- Two gaps: Safari's `no-store` rule does not apply to a page served over plain HTTP, such as `http://localhost`; and a `no-store` page that has not yet opened a WebSocket can be kept by Chrome for up to 3 minutes.
- A page can see that it was kept and restored: `pageshow` with `persisted` true. `pagehide` with `persisted` true says the browser intends to keep it.

## Unverified

Not confirmed from a primary source, or resting on a reading of code that was not run:

1. **Nothing was measured.** No browser was run, hidden, frozen, locked or put through a tunnel. Every figure is a constant read from a source tree's `main` branch or a vendor page, and Chromium can change defaults remotely.
2. **That any freeze, not only bfcache entry, closes a Chromium page's WebSocket since Chrome 149.** This is my reading of `dom_websocket.cc` and `local_frame.cc`. The public description of the change mentions only the back-forward cache. It decides what Chrome on Android does a minute after the page is hidden, and should be measured first.
3. **The Chrome milestone numbers.** chromestatus says 149; the announcement on blink-dev said 148; the source change is dated 2026-06-29. The blink-dev thread was read through an automated summary.
4. **When Chrome on Android's freeze delay became 1 minute.** The Page Lifecycle draft says 5 minutes; `main` says 1.
5. **Whether Android itself freezes Chrome's or Firefox's processes** when the application is in the background, apart from anything the browser does. Not researched.
6. **Safari's settings.** Whether Safari enables WebKit's growing timer interval, changes the 30-minute back-forward cache expiry, or freezes or throttles hidden tabs by means outside WebKit (such as App Nap on macOS). Safari's own code is not public.
7. **The iPhone.** How long after leaving Safari or locking the phone the page stops; what happens to the open TCP connection of a suspended process; whether and when the page gets `close` on return; whether a timer due during the sleep fires at once on wake; whether a Home Screen web app differs from Safari in any of this.
8. **Pings in WebKit.** That `NSURLSessionWebSocketTask` answers a server's ping is required by RFC 6455 but was not confirmed from Apple documentation or source.
9. **Message handlers in hidden Firefox and Safari pages.** No throttle on WebSocket events was found, but the delivery path was not traced as it was for Chromium.
10. **WebKit's handshake and close timeouts**, and how long any browser's operating system takes to give up on a connection whose peer has vanished.
11. **Edge.** That Edge keeps Chromium's timer, freezing, WebSocket and back-forward cache behaviour; the present default for sleeping tabs. The Microsoft FAQ is from 2020.
12. **Firefox for Android**, and Chrome on an iPhone (which uses WebKit), were not examined separately.
13. **Firefox's `no-store` rule over plain HTTP** was not checked; WebKit's was, and is HTTPS-only.
14. **The order of events on wake** in every browser, and whether `online` fires after a sleep.
15. **Safari and Firefox tab unloading**: what a reloaded tab can learn, and Safari's rules for discarding at all.
16. **Support tables** for `freeze`, `resume`, `wasDiscarded` and `visibilitychange` are from MDN browser-compat-data, a secondary source.

How the sources were read: the specifications, RFC 6455, the Chrome, web.dev, Microsoft and Apple pages, the chromestatus entry (as JSON), the Mozilla bug (through Bugzilla's REST interface), and every source file named were fetched and read as text, and quotations were copied from that text. Source files were read from the projects' GitHub mirrors at the commits given above. Commit dates and messages came from GitHub's commit search. The blink-dev announcement was read through an automated summary.

[HTML-timers]: https://html.spec.whatwg.org/multipage/timers-and-user-prompts.html#timers
[HTML-vis]: https://html.spec.whatwg.org/multipage/interaction.html#page-visibility
[HTML-unload]: https://html.spec.whatwg.org/multipage/document-lifecycle.html#unloading-documents
[HTML-online]: https://html.spec.whatwg.org/multipage/system-state.html#navigator.online
[HTML-reactivate]: https://html.spec.whatwg.org/multipage/browsing-the-web.html#reactivate-a-document
[WS]: https://websockets.spec.whatwg.org/
[RFC 6455]: https://www.rfc-editor.org/rfc/rfc6455
[PL]: https://wicg.github.io/page-lifecycle/
[PV2]: https://www.w3.org/TR/page-visibility-2/
[Cr-88]: https://developer.chrome.com/blog/timer-throttling-in-chrome-88
[Cr-57]: https://developer.chrome.com/blog/background_tabs
[Cr-lifecycle]: https://developer.chrome.com/docs/web-platform/page-lifecycle-api
[Cr-energy]: https://developer.chrome.com/blog/freezing-on-energy-saver
[Cr-memsaver]: https://developer.chrome.com/blog/memory-and-energy-saver-mode
[Cr-ccns]: https://developer.chrome.com/docs/web-platform/bfcache-ccns
[webdev-bfcache]: https://web.dev/articles/bfcache
[Cr-status-ws]: https://chromestatus.com/feature/5068439115923456
[Cr-page]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/third_party/blink/renderer/platform/scheduler/main_thread/page_scheduler_impl.cc
[Cr-frame]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/third_party/blink/renderer/platform/scheduler/main_thread/frame_scheduler_impl.cc
[Cr-schedfeat]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/third_party/blink/renderer/platform/scheduler/common/features.h
[Cr-blinkfeat]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/third_party/blink/common/features.cc
[Cr-domws]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/third_party/blink/renderer/modules/websockets/dom_websocket.cc
[Cr-wschan]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/third_party/blink/renderer/modules/websockets/websocket_channel_impl.cc
[Cr-localframe]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/third_party/blink/renderer/core/frame/local_frame.cc
[Cr-netws]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/net/websockets/websocket_channel.cc
[Cr-netstream]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/net/websockets/websocket_stream.cc
[Cr-netsvc]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/services/network/websocket.cc
[Cr-tcp]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/net/socket/tcp_socket_posix.cc
[Cr-freeze]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/components/performance_manager/public/freezing/cannot_freeze_reason.h
[Cr-discard]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/chrome/browser/performance_manager/policies/cannot_discard_reason.h
[Cr-tracked]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/third_party/blink/common/scheduler/web_scheduler_tracked_feature.cc
[Cr-throttler]: https://github.com/chromium/chromium/blob/249d91711e6dc827a5d75f9bc103e618a1ee8c21/services/network/websocket_throttler.cc
[Fx-timeout]: https://github.com/mozilla-firefox/firefox/blob/4a6d5e67e2d8dc7efb009e2213ef8391d84ff784/dom/base/TimeoutManager.cpp
[Fx-prefs]: https://github.com/mozilla-firefox/firefox/blob/4a6d5e67e2d8dc7efb009e2213ef8391d84ff784/modules/libpref/init/StaticPrefList.yaml
[Fx-alljs]: https://github.com/mozilla-firefox/firefox/blob/4a6d5e67e2d8dc7efb009e2213ef8391d84ff784/modules/libpref/init/all.js
[Fx-ws]: https://github.com/mozilla-firefox/firefox/blob/4a6d5e67e2d8dc7efb009e2213ef8391d84ff784/dom/websocket/WebSocket.cpp
[Fx-wschan]: https://github.com/mozilla-firefox/firefox/blob/4a6d5e67e2d8dc7efb009e2213ef8391d84ff784/netwerk/protocol/websocket/WebSocketChannel.cpp
[Fx-doc]: https://github.com/mozilla-firefox/firefox/blob/4a6d5e67e2d8dc7efb009e2213ef8391d84ff784/dom/base/Document.cpp
[Fx-isolation]: https://github.com/mozilla-firefox/firefox/blob/4a6d5e67e2d8dc7efb009e2213ef8391d84ff784/dom/ipc/ProcessIsolation.cpp
[Fx-docshell]: https://github.com/mozilla-firefox/firefox/blob/4a6d5e67e2d8dc7efb009e2213ef8391d84ff784/docshell/base/nsDocShell.cpp
[Fx-unloader]: https://github.com/mozilla-firefox/firefox/blob/4a6d5e67e2d8dc7efb009e2213ef8391d84ff784/browser/components/tabbrowser/TabUnloader.sys.mjs
[Fx-bug]: https://bugzilla.mozilla.org/show_bug.cgi?id=2003986
[WK-page]: https://github.com/WebKit/WebKit/blob/735aa5586341f7d2f62827553110bb0b0c6ac3fe/Source/WebCore/page/Page.cpp
[WK-timer]: https://github.com/WebKit/WebKit/blob/735aa5586341f7d2f62827553110bb0b0c6ac3fe/Source/WebCore/page/DOMTimer.h
[WK-prefs]: https://github.com/WebKit/WebKit/blob/735aa5586341f7d2f62827553110bb0b0c6ac3fe/Source/WTF/Scripts/Preferences/UnifiedWebPreferences.yaml
[WK-pool]: https://github.com/WebKit/WebKit/blob/735aa5586341f7d2f62827553110bb0b0c6ac3fe/Source/WebKit/UIProcess/WebProcessPool.cpp
[WK-ws]: https://github.com/WebKit/WebKit/blob/735aa5586341f7d2f62827553110bb0b0c6ac3fe/Source/WebCore/Modules/websockets/WebSocket.cpp
[WK-wschan]: https://github.com/WebKit/WebKit/blob/735aa5586341f7d2f62827553110bb0b0c6ac3fe/Source/WebKit/NetworkProcess/cocoa/WebSocketTaskCocoa.mm
[WK-bfcache]: https://github.com/WebKit/WebKit/blob/735aa5586341f7d2f62827553110bb0b0c6ac3fe/Source/WebCore/history/BackForwardCache.cpp
[WK-settings]: https://github.com/WebKit/WebKit/blob/735aa5586341f7d2f62827553110bb0b0c6ac3fe/Source/WebCore/page/Settings.yaml
[WK-throttler]: https://github.com/WebKit/WebKit/blob/735aa5586341f7d2f62827553110bb0b0c6ac3fe/Source/WebKit/UIProcess/ProcessThrottler.cpp
[WK-webprocess]: https://github.com/WebKit/WebKit/blob/735aa5586341f7d2f62827553110bb0b0c6ac3fe/Source/WebKit/WebProcess/WebProcess.cpp
[WK-appstate]: https://github.com/WebKit/WebKit/blob/735aa5586341f7d2f62827553110bb0b0c6ac3fe/Source/WebKit/UIProcess/ApplicationStateTracker.mm
[Apple-life]: https://developer.apple.com/documentation/uikit/managing-your-app-s-life-cycle
[Apple-bg]: https://developer.apple.com/documentation/uikit/preparing-your-ui-to-run-in-the-background
[Edge-sleep]: https://techcommunity.microsoft.com/blog/microsoftedgeinsider/sleeping-tabs-faq/1705434
