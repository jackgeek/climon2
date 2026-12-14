# Web monitor: loss and recovery, measured on real devices through a live tunnel

Resolves [Try loss and recovery on real devices through live tunnels](https://github.com/jackgeek/climon2/issues/1031).
Measured on 2026-12-14 from a Linux host, with an iPhone and a Mac reaching it
through a dev tunnel. It checks what
[Define loss and recovery from the browser's side](https://github.com/jackgeek/climon2/issues/1015)
decided from
[sources alone](https://github.com/jackgeek/climon2/blob/research/web-monitor-page-lifecycle/docs/research/web-monitor-page-lifecycle.md).
Every statement is an observation of a run unless it says otherwise.

## Method

- Server and page: [`probe.ts`](web-monitor-loss-recovery-devices/probe.ts), a
  Bun 1.3.10 server on `127.0.0.1`, and
  [`page.html`](web-monitor-loss-recovery-devices/page.html), served
  `no-store`. They keep one WebSocket as the decision has it: the server sends
  `ping` every 5 seconds, the page answers `pong` from its message handler,
  and each side gives up after 15 seconds of receiving nothing. The server
  then closes with code 4001. Protocol-level pings are off.
- The page follows items 14, 15, 19 and 20 of the decision: reconnects from
  an immediate attempt through 1 second doubling to 30, an attempt at once on
  becoming visible, on `online` and on Retry, and the check on returning.
- The page is a guided run. It reports every `visibilitychange`, `pageshow`,
  `pagehide`, `freeze`, `resume`, `online`, `offline`, late timer, socket
  event and reconnect with its time, and the server logs every ping's answer
  time. Reports are numbered, kept in `localStorage` until acknowledged and
  sent again on the next connection, so what happened while disconnected is
  not lost.
- Three things are the probe's own, because the decision does not give them:
  a timer more than 3 seconds late counts as a clock jump; a connection
  attempt is abandoned after 20 seconds; an abandoned socket is left open, not
  closed, so that the time the browser takes to report it can be seen.
- Tunnel: `devtunnel` CLI 1.0.2214, anonymous, hosting with `--host-header
  unchanged --origin-header unchanged`. No ngrok run was made.
- [`timeline.py`](web-monitor-loss-recovery-devices/timeline.py) prints one
  browser's events and the server's as one timeline. Times in this note are
  on the server's clock; the iPhone's clock was 13 ms from it and the Mac's
  148 ms. [`drive-chromium.ts`](web-monitor-loss-recovery-devices/drive-chromium.ts)
  was used only to test the page before the runs.
- The tunnel address is left out. The log is not in the repository.

## Runs

| Browser | Reached by | Steps done |
|---|---|---|
| Safari 27.2 on an iPhone, in a tab | dev tunnel | three locks, cut network, leave and come back |
| The same iPhone, Home Screen web app | dev tunnel | two locks; the owner stopped there |
| Chrome 158 on a Mac | dev tunnel | hidden tab, cut network, leave and come back |
| Chromium 155 on Linux, two tabs | `http://localhost` | hidden tab, leave and come back |

## Locking an iPhone

Each row is one time the page was hidden and came back. "Waking" is the first
event the page saw on coming back.

| Where | Hidden for | Connection while hidden | Socket on waking | Old socket reported closed | Connected again |
|---|---|---|---|---|---|
| Safari tab | 11 s (lock) | kept; the server had not given up | open, and alive: `pong` in 76 ms | not closed | no reconnect needed |
| Safari tab | 100 s (lock) | server gave up 15.9 s after the last answer | read as open | 120 ms after waking, code 4001 | 0.40 s after waking |
| Safari tab | 279 s (lock) | server gave up at 15.9 s | read as open | 34 ms, code 4001 | 0.35 s |
| Safari tab | 24 min (lock) | server gave up at 15.8 s | read as open | 35 ms, code 4001 | 0.37 s |
| Safari tab | 48 s (not recorded how) | server gave up at 15.9 s | read as open | 22 ms, code 4001 | 0.15 s |
| Safari tab | 33 min (not recorded how) | server gave up at 15.8 s | read as open | 95 ms, code 4001 | 0.20 s |
| Safari tab | 5.7 s (not recorded how) | the phone dropped it 3.1 s after hiding | read as open | 6 ms, code 1006 | 1.27 s |
| Home Screen web app | 14 s (lock) | the phone dropped it 3.8 s after hiding | read as open | 225 ms, code 1006 | 0.53 s |
| Home Screen web app | 4.4 s (unlocking) | the phone dropped it 3.7 s after hiding | read as open | 26 ms, code 1006 | 1.14 s |
| Home Screen web app | 200 s (lock) | the phone dropped it 3.8 s after hiding | read as open | 115 ms, code 1006 | 0.35 s |

1. **A locked Safari tab stops within about a second.** The page answered a
   ping that arrived 0.1 s after it was hidden and none that arrived 4 or 5
   seconds after. Its one-second timer last ran no more than 0.8 s after
   hiding. Neither `freeze` nor `pagehide` fired; `visibilitychange` was the
   only notice.
2. **The server's 15 seconds noticed every lock longer than that.** It gave up
   15.4 to 15.9 seconds after the last message, every time.
3. **A lock shorter than that keeps its connection in a Safari tab.** After 11
   seconds the socket was alive. The two pings that had arrived meanwhile were
   answered on waking, 7.2 and 2.2 seconds late, and the page's own `ping` was
   answered in 76 ms.
4. **A Home Screen web app loses its connection whatever the length.** The
   phone itself dropped the connection 3.7 to 3.9 seconds after the web app was
   hidden, four times out of four, and the page went on answering pings until
   then. The server saw the drop at once, without waiting its 15 seconds. A
   Safari tab did the same once (the 5.7 s row); what hid it was not recorded.
5. **A dead socket read as open on waking, every time.** In all nine rows
   where the connection had gone, `readyState` was still 1 at the first event,
   up to 33 minutes after the server had closed it.
6. **The phone then reported the close quickly.** 6 to 225 ms after waking. In
   a Safari tab the server's close code and reason arrived intact (4001), so
   a reason the web monitor gives while the phone sleeps is read on waking.
   Where the phone had dropped the connection the code was 1006.
7. **The first event on waking was the late timer, not `visibilitychange`.**
   The timer ran 0 to 115 ms earlier, then `focus` twice, then
   `visibilitychange`, with the old socket's `close` just before or after it.
8. **Reconnecting took 0.15 to 0.53 seconds from waking** where the attempt
   was immediate. In the two rows over a second, the connection just lost had
   been up for less than 15 seconds, so the 1-second delay applied. The probe
   started the delay again on becoming visible only when it already knew the
   connection was lost; in both rows the socket still read as open at that
   moment.
9. **The page's clock showed the whole absence.** The late timer's gap matched
   the time hidden to within a second, up to 33 minutes.
10. **The tab was never thrown away.** The same page, not a reload, came back
    after 24 and after 33 minutes.

## A hidden desktop tab

| Browser | Hidden for | Pings answered while hidden | Slowest answer | Lost |
|---|---|---|---|---|
| Chromium 155, Linux, `http://localhost`, two tabs | 24 min | 276 and 293 | 3 ms | never |
| Chrome 158, Mac, dev tunnel | 24 min | 280 | 264 ms | once |

11. **Every ping was answered while the tab was hidden**, far inside 15
    seconds, though the page's one-second timer ran once a minute from the
    second minute on in both browsers.
12. **The Mac's one loss was a stall on the path, not the page.** For 57
    seconds nothing passed in either direction; the page's timer ran on time
    in the middle of it. The cause was not established: the Mac's network or
    the tunnel. The server gave up after 15 seconds. The page reconnected by
    itself, still hidden, 2.3 seconds after the browser handed it the server's
    close.
13. **The hidden page's own deadlines did not hold.** During the stall the
    page sent its `ping` and set its 3-second limit; the limit had not fired
    53 seconds later when the close arrived. The 15-second check runs on the
    same once-a-minute timer. In a hidden Chrome tab the page notices a loss
    when the browser reports it or at its next timer, up to a minute late.
    The server's 15 seconds were unaffected.

## A cut network

| | iPhone, Safari tab | Mac, Chrome 158 |
|---|---|---|
| How long it was cut | 7 s: the network came back by itself | 2 min 9 s |
| `offline` fired | 6.7 s after the last message, 4.3 s after the socket closed | 3.6 s after the last message |
| Page's 15 seconds ran out | not reached | at 15.8 s |
| Browser reported the dead socket | 2.4 s after the last message | 89 s after the last message |
| Attempts while cut | 3, each failed within 0.5 s | 8, each failed within 17 ms |
| `online` fired | yes | yes |
| Connected again | 0.96 s after `online` | 0.42 s after `online` |

14. **A browser can take a minute and a half to report a dead socket.** Chrome
    on the Mac took 89 seconds with the network off; the page's heartbeat had
    given the socket up at 15.8 seconds. Safari on the iPhone reported it
    within 2.4 seconds.
15. **`online` fired in both and brought the reconnect.** On the Mac the next
    timed attempt was 7 seconds further off.
16. **`offline` can lag.** On the iPhone the socket closed and three attempts
    failed, with the browser still saying the network was up, before
    `offline` fired.
17. A long cut on a phone was not measured: with Airplane Mode on, the
    iPhone's network returned after 7 seconds.

## Leaving the page and coming back

The page went to another page on the same origin, which called
`history.back()` after 1.5 seconds. Each browser did it twice: once with the
socket closed by the page as it left, once with the socket left open.

| Browser | Reached over | Socket closed on leaving | Socket left open |
|---|---|---|---|
| Safari 27.2, iPhone | HTTPS | loaded again | loaded again |
| Chrome 158, Mac | HTTPS | loaded again | loaded again |
| Chromium 155, Linux | `http://localhost` | loaded again | loaded again |

18. **No browser restored the page from the back-forward cache.** Each time
    `pagehide` had `persisted` false and the page loaded afresh with
    navigation type `back_forward`.
19. Safari over plain HTTP, the one case the sources say may restore the
    page, was not measured.

## Against the decision

Nothing measured contradicts items 11 to 23 of
[Define loss and recovery from the browser's side](https://github.com/jackgeek/climon2/issues/1015).

- **Heartbeat (items 11 to 13).** Holds: a hidden page whose timers run once a
  minute answers every ping, and 15 seconds on the web monitor's side notices
  a locked phone. Finding 13 is a limit to state: in a hidden Chrome tab the
  web view's own 15 seconds and 3 seconds can run up to a minute late.
- **Reconnecting (items 14 to 17).** Holds. Finding 8 asks for care in one
  place: the delay must start again when the page becomes visible even while
  the web view still believes it is connected, because on an iPhone the dead
  socket reads as open at that moment and its close arrives some milliseconds
  later. Item 15 already reads that way.
- **Coming back (items 19 and 20).** Holds, and finding 14 is the reason for
  item 20. On an iPhone a timer is the first to find the clock has jumped.
- **Hidden web views (item 22).** Holds. A Home Screen web app is dropped by
  the phone about four seconds after it is hidden, sooner than the heartbeat.
- **Leaving (item 23).** Holds where measured; no restored copy was seen.

The decision does not say how long a connection attempt may go unanswered.
The probe used 20 seconds and no attempt on a device came near it: every
failed attempt failed within half a second.

## Faults and limits of the probe

- Two tabs on one origin share the probe's event numbers, so the reports of
  one of the two Linux tabs were mostly dropped as repeats. The server's own
  record of both tabs' pings is complete, and the table above uses it.
- A cut is timed from the last message received before it, so it began up to
  5 seconds later than the figures assume.
- When the tab's time was up the page changed its title once, which lifts
  Chrome's timer throttling for a few seconds.
- The user agents freeze the operating system's version, so the versions of
  iOS and macOS are not known from the log.

## Not measured

Chrome on Android; Edge, Firefox and Safari on a desktop; Safari over
`http://localhost`; the Home Screen web app's long lock, cut network and
leaving; a cut of more than 7 seconds on a phone; the tunnel address in
Chromium on Linux; ngrok.

## Cleaned up

The probe is stopped, and the tunnel is closed and deleted.
