# Web monitor: a pulled clipboard copy, tried in real browsers and terminals

Resolves [Try a pulled clipboard copy on real devices and in real terminals](https://github.com/jackgeek/climon2/issues/1272).
Run on 2026-12-18 on one Linux machine. It checks what
[Change a session's clipboard copy from sent by value to pulled on demand, and raise its limit to 1 MiB](https://github.com/jackgeek/climon2/issues/1263)
decided from
[sources alone](https://github.com/jackgeek/climon2/blob/research/web-monitor-clipboard-pull/docs/research/web-monitor-clipboard-pull.md).
Every statement is an observation of a run unless it says otherwise.

**Nothing contradicts the decision.**

## Method

- Everything ran on private X displays (Xvfb 21.1.25, no window manager), so
  the clipboard read back was a real X clipboard and not the owner's. It was
  read with `xclip` 0.13 and compared byte for byte with what was sent. Before
  each trial the clipboard was set to the word `sentinel`, so "unchanged"
  below means the write did nothing at all.
- A copy is numbered lines of ASCII, so a cut would show.
  [`mk.py`](web-monitor-clipboard-devices/mk.py) makes a copy and its
  `ESC ] 52 ; c ; <base64> BEL` write.
- Terminals: [`trial.sh`](web-monitor-clipboard-devices/trial.sh) starts the
  terminal, gives its window the keyboard focus
  ([`focus.py`](web-monitor-clipboard-devices/focus.py)), and has a command
  inside it print the write once. xterm ran with `allowWindowOps: true` and
  tmux with `set-clipboard on`, as the terminals guide says they need.
  Results: [`terminals.txt`](web-monitor-clipboard-devices/terminals.txt).
- Browsers: Playwright 1.66 driving its own Chromium 161.0.8219.4, Firefox
  162.0.1 and WebKit 27.2, each with a window, on `http://localhost`.
  [`page.html`](web-monitor-clipboard-devices/page.html) starts a write from
  a click or a key press; the text comes from a request the server
  ([`drive.js`](web-monitor-clipboard-devices/drive.js)) answers after the
  delay, or never. Results:
  [`results/`](web-monitor-clipboard-devices/results/).
- **One mistake, corrected.** Playwright's `evaluate` counts as a user
  gesture in all three browsers. The first run asked the page for its result
  four times a second, which kept the gesture alive: a late `writeText` then
  worked after 30 seconds everywhere. Those files are kept as
  `*-polled.jsonl` and are not used below. The runs used
  (`*-items.jsonl`, `*-late.jsonl`) do not touch the page between the gesture
  and the end of the wait.

Not tried, as the ticket says: an iPhone, Chrome on Android, iTerm2. Also not
tried: Safari itself (Playwright's WebKit is a Linux build of the same
engine), a real touch, a browser's own Wayland clipboard, and xterm built
without graphics.

## Terminals

What reached the clipboard from one OSC 52 write:

| Copy (bytes) | Write (bytes) | Alacritty 0.17.0 | xterm 411 | tmux 3.8, default | tmux 3.8, `input-buffer-size 2097152` |
| --- | --- | --- | --- | --- | --- |
| 65,536 | 87,392 | whole copy | whole copy | whole copy | whole copy |
| 449,536 (439 KiB) | 599,392 | whole copy | whole copy | whole copy | whole copy |
| 786,432 (768 KiB) | 1,048,584 | whole copy | unchanged | unchanged | whole copy |
| 1,048,576 | 1,398,112 | whole copy | unchanged | unchanged | whole copy |

The tmux columns are tmux inside Alacritty. tmux inside xterm gave the same,
except that with the raised setting tmux kept the two larger copies in its
own paste buffer and xterm then ignored the write tmux passed on.

- **Alacritty is the control.** It took every size. It writes only while its
  window has the keyboard focus; without focus the same writes did nothing.
- **xterm ignores a write over 600,000 bytes and leaves the clipboard as it
  was.** A copy of 449,994 bytes (a write of exactly 600,000 bytes) arrived
  whole. A copy of 449,995 bytes (a write of 600,004 bytes) did nothing.
  Nothing appeared on the screen either way.
- **tmux at its default drops a write over 1,048,576 bytes.** A copy of
  786,426 bytes (a write of exactly 1,048,576 bytes) arrived whole, in tmux's
  paste buffer and in the outer terminal's clipboard. A copy of 786,427 bytes
  (1,048,580 bytes) left no paste buffer and the clipboard unchanged.
- **Raising `input-buffer-size` to 2097152 lets tmux take a 1 MiB copy.** The
  outer terminal's own limit still applies to what tmux passes on.
- No terminal cut a copy short. Every result was the whole copy or nothing.

**The warning point.** The decision warns when the write is over 600,000
bytes. That is exactly where xterm stops: the largest write it took is
600,000 bytes. It is the right point. tmux and the limit read from iTerm2's
source are both above it, so they are covered.

These agree with the findings, which read xterm 414 and tmux 3.8a; the
versions run here are 411 and 3.8.

## Browsers

"Started in the gesture" is
`navigator.clipboard.write([new ClipboardItem({"text/plain": promise})])`
called in the click or key handler. "On arrival" is `writeText(text)` called
when the text has come. Each cell is four trials (click and key press, 1 KiB
and 1,048,576 bytes), which always agreed.

| Form | Text after | Chromium 161 | Firefox 162 | WebKit 27.2 |
| --- | --- | --- | --- | --- |
| Started in the gesture, promise of a `Blob` | 1, 6, 30 s | whole text | whole text | whole text |
| Started in the gesture, promise of a string | 1, 6, 30 s | whole text | whole text | whole text |
| `writeText` on arrival | 1, 4 s | whole text | whole text | whole text |
| `writeText` on arrival | 6, 30 s | asks for permission; unchanged | `NotAllowedError`; unchanged | `NotAllowedError`; unchanged |

- **A write started in the gesture works at every delay and both sizes, in
  all three.** The promise resolved about 10 to 50 ms after the text came,
  and the clipboard then held all 1,048,576 bytes.
- **A late `writeText` fails as the findings read it.** After 6 seconds the
  page no longer has the gesture (`navigator.userActivation.isActive` was
  false in Firefox and WebKit).
  - Firefox: `NotAllowedError`, "Clipboard write was blocked due to lack of
    user activation."
  - WebKit: `NotAllowedError`, "The request is not allowed by the user agent
    or the platform in the current context, possibly because the user denied
    permission."
  - Chromium: [a permission prompt](web-monitor-clipboard-devices/chromium-prompt.png)
    that says the page "wants to see text and images copied to the
    clipboard". The promise stays pending while the prompt is open; it was
    still pending a minute later. What follows Allow or Block was not tried.
- **A write whose text never arrives never ends.** In all three the promise
  was still pending after 5 minutes and the clipboard was unchanged.
- **A second write, from a new gesture, works while the first is pending.**
  Its text reached the clipboard in all three. Firefox and WebKit then
  rejected the first write with `NotAllowedError`; in Chromium the first
  stayed pending.
- **The page can end a pending write by rejecting its promise.** The write
  then rejects at once and the clipboard is unchanged. What the page sees
  differs: Chromium passes on the page's own error, Firefox gives `DataError`
  and WebKit `NotAllowedError`. So a page cannot tell its own failed pull
  from a refusal by the error alone, and in WebKit a pending write displaced
  by a newer one looks the same as either.

## What this means for the decision

- Item 27 (the write starts inside the key press or tap, with the text as a
  promise that resolves on arrival and rejects when the pull fails) is the
  only form that worked past five seconds, and it worked in all three at
  1 MiB. A promise of a string was enough in the versions tried.
- For the specification, not a change: the browser sets no time limit, so
  every pull must end in an arrival or a failure the page reports itself;
  and the page should know from its own state, not from the error, whether
  the pull failed or the browser refused.
- Item 23's 600,000 bytes is measured as xterm's limit.
