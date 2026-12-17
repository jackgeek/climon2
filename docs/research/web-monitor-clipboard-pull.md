# What a 1 MiB clipboard copy meets in host terminals and browsers

Research for
[Change a session's clipboard copy from sent by value to pulled on demand, and raise its limit to 1 MiB](https://github.com/jackgeek/climon2/issues/1263),
part of [Chart the web monitor specification](https://github.com/jackgeek/climon2/issues/229).
Read on 2026-12-17. Nothing here was run: every statement is from source
code, a specification or documentation, and is marked:

- **source**: read in the project's source at the revision named.
- **documented**: stated by the project's own documentation or a
  specification.
- **inference**: follows from source that was read, but was not seen
  happening.
- **unverified**: not established. These are collected in
  [What stayed unverified](#what-stayed-unverified).

## The sizes

A copy of 1,048,576 decoded bytes is 1,398,104 base64 characters. The TUI
monitor writes it as `ESC ] 52 ; c ; <base64> BEL`: 1,398,112 bytes in all.
The OSC string between `ESC ]` and `BEL` (`52;c;` and the base64) is
1,398,109 bytes. Today's limit of 65,536 bytes makes a string of 87,389 bytes.

## Summary

1. **Three of the ten terminals do not take a 1 MiB copy with default
   settings.** tmux drops it silently, xterm ignores it, and iTerm2 cuts it
   short and writes the shortened text to the clipboard. All three limits are
   on the escape sequence, at or below 1,048,576 bytes, so base64 puts the
   largest copy they take at about 786,000 bytes (tmux, iTerm2) or 450,000
   bytes (xterm). No terminal tells the program that wrote the sequence.
2. **xterm built without ReGIS or SIXEL graphics already ignores today's
   largest copy.** Its limit is then 20,000 bytes of string, about 15,000
   decoded bytes.
3. **The other seven take it.** kitty (512 MB), Ghostty (8 MiB of string),
   Zellij (100 MiB of string) have limits well above it. WezTerm, Alacritty,
   foot and Windows Terminal have no limit in their source.
4. **Every browser engine now gates a clipboard write on time since the last
   tap or key press, not on being inside its handler.** Chromium, Firefox and
   WebKit main all use a five-second window. A `writeText` called when the
   text arrives works if it arrives within five seconds.
5. **A write started inside the tap is the only form that every engine
   accepts whatever the delay.** `navigator.clipboard.write([new
   ClipboardItem({"text/plain": promise})])`, called in the handler, is
   checked at the call. All three engines then wait for the promise and do
   not check again. WebKit before July 2026 accepted only this form.
6. **Only Chromium can prompt.** Without a recent gesture it asks for the
   clipboard permission. Firefox and WebKit reject with `NotAllowedError`.
7. **No engine limits the size of a text write.** The one platform limit
   found is Android's 1 MB Binder buffer, which Chromium main works around.
8. **The repo never measured this.** The item flagged as unverified in
   [#240](https://github.com/jackgeek/climon2/issues/240) is still unverified.

## A. Host terminals and OSC 52

"String" below is the OSC string: the bytes between `ESC ]` and the
terminator. All of these are **source** unless marked.

| Terminal | Revision read | Limit | Over the limit | A 1 MiB copy |
| --- | --- | --- | --- | --- |
| kitty | v0.51.1 | `clipboard_max_size`, default 512 MB decoded | Later data ignored, error logged, the part received is still written | Accepted |
| WezTerm | main `d8534fdf` (2026-12-15) and release 20240203 | None | Not applicable | Accepted |
| Alacritty | v0.17.0, `vte` 0.15.0 | None | Not applicable | Accepted |
| foot | 1.28.0 | None (half of `SIZE_MAX`) | Error logged, dropped | Accepted |
| Ghostty | v1.4.0 | 8,388,608 bytes of string after `52;` | Dropped silently | Accepted |
| Windows Terminal | main `f4447419` (2026-12-16) | None | Not applicable | Accepted |
| iTerm2 | 3.5.14, 3.6.9, 3.7.9, nightly `a3adabc4` | 1,048,576 bytes of string | Cut off at the limit; the shortened copy is written | **Truncated** to about 786,400 bytes |
| xterm | patch 414 | `maxStringParse`: 600,000 bytes with ReGIS or SIXEL built in, else 20,000 | Ignored silently | **Ignored** |
| tmux (`set-clipboard on`) | 3.8a | `input-buffer-size`, default 1,048,576 bytes of string | Dropped silently | **Dropped** |
| Zellij | v0.46.1 | 104,857,600 bytes of string | Dropped silently | Accepted |

### kitty

- The parser's buffer is 1 MiB and an escape code may be at most a quarter of
  it, but OSC 52 is exempt: a longer one is handed on in pieces
  ([`vt-parser.c`](https://github.com/kovidgoyal/kitty/blob/v0.51.1/kitty/vt-parser.c#L18-L21),
  [`accumulate_st_terminated_esc_code`](https://github.com/kovidgoyal/kitty/blob/v0.51.1/kitty/vt-parser.c#L470-L497)).
- The decoded bytes are counted against `clipboard_max_size`, in MB, default
  512; zero means no limit
  ([`definition.py`](https://github.com/kovidgoyal/kitty/blob/v0.51.1/kitty/options/definition.py#L3259-L3270)).
  **Documented**: "Programs using the clipboard protocol that try to write
  more data than this are sent an `EFBIG` error and their data is discarded."
  That sentence is about OSC 5522.
- For OSC 52, data past the limit is ignored and an error is logged
  ([`write_base64_data`](https://github.com/kovidgoyal/kitty/blob/v0.51.1/kitty/clipboard.py#L347-L357)).
  The write is then committed with what was received before the limit: the
  OSC 52 path never reads `max_size_exceeded`
  ([`parse_osc_52`](https://github.com/kovidgoyal/kitty/blob/v0.51.1/kitty/clipboard.py#L490-L519),
  [`fulfill_legacy_write_request`](https://github.com/kovidgoyal/kitty/blob/v0.51.1/kitty/clipboard.py#L618-L622)).
  So a copy over 512 MB is truncated, not dropped.

### WezTerm

- The OSC buffer is a `Vec<u8>` with no length check when built with `std` or
  `alloc`, which the terminal is
  ([`vtparse/src/lib.rs`](https://github.com/wezterm/wezterm/blob/d8534fdfc9c359c2053c0cc331fadabfaf2570f9/vtparse/src/lib.rs#L317-L324)).
  The 2024-02-03 release has the same `Vec<u8>`.
- The payload must decode to valid UTF-8 or the sequence is not recognised
  ([`parse_selection`](https://github.com/wezterm/wezterm/blob/d8534fdfc9c359c2053c0cc331fadabfaf2570f9/wezterm-escape-parser/src/osc.rs#L172-L181)).

### Alacritty

- `alacritty_terminal` builds `vte` 0.15.0 with the `std` feature
  ([`Cargo.toml`](https://github.com/alacritty/alacritty/blob/v0.17.0/alacritty_terminal/Cargo.toml#L27)).
  With `std`, `osc_raw` is a `Vec<u8>` and `action_osc_put` pushes without a
  check; the 1024-byte `MAX_OSC_RAW` applies only without `std`
  ([`vte/src/lib.rs`](https://github.com/alacritty/vte/blob/v0.15.0/src/lib.rs#L44-L64)).
- The copy is stored only if it is valid base64 and valid UTF-8; otherwise it
  is dropped silently
  ([`clipboard_store`](https://github.com/alacritty/alacritty/blob/v0.17.0/alacritty_terminal/src/term/mod.rs#L1705-L1722)).

### foot

- The OSC buffer doubles as needed. The only bound is half the address space
  ([`osc_ensure_size`](https://codeberg.org/dnkl/foot/src/tag/1.28.0/osc.c#L1707-L1735)).
- A write is refused, with a warning in foot's log, when the window does not
  have keyboard focus
  ([`osc_to_clipboard`](https://codeberg.org/dnkl/foot/src/tag/1.28.0/osc.c#L26-L65)).

### Ghostty

- v1.4.0 (2026-10-27) caps an OSC that needs allocated storage at
  `MAX_ALLOCATING_BUF = 8 * 1024 * 1024`. OSC 52 is such an OSC; the count
  starts after `52;`. One byte more makes the sequence invalid and it is
  discarded
  ([`osc.zig`](https://github.com/ghostty-org/ghostty/blob/v1.4.0/src/terminal/osc.zig#L359-L375)).
  That is about 6.29 MB decoded.
- v1.3.1 and v1.2.3 have no such constant: their allocating writer for OSC 52
  is unbounded.
- **Documented**, in the description of `clipboard-write-limit-bytes` at
  main `96dfdb43`: "This doesn't apply to OSC 52, which is limited by the
  maximum length of an escape sequence hardcoded into Ghostty for now."
- `clipboard-write` defaults to `allow`
  ([`Config.zig`](https://github.com/ghostty-org/ghostty/blob/96dfdb43eef43aa7bc3b83877537bf2ec9d11242/src/config/Config.zig#L2470-L2481)).

### Windows Terminal

- The OSC string is a `std::wstring` that `_ActionOscPut` appends to with no
  check
  ([`stateMachine.cpp`](https://github.com/microsoft/terminal/blob/f444741976fd930311db6ab1f014642da62c5d0d/src/terminal/parser/stateMachine.cpp#L689-L694)).
  `_GetOscSetClipboard` decodes the whole payload
  ([`OutputStateMachineEngine.cpp`](https://github.com/microsoft/terminal/blob/f444741976fd930311db6ab1f014642da62c5d0d/src/terminal/parser/OutputStateMachineEngine.cpp#L1105-L1126)).
- `compatibility.allowOSC52` defaults to true
  ([`MTSMSettings.h`](https://github.com/microsoft/terminal/blob/f444741976fd930311db6ab1f014642da62c5d0d/src/cascadia/TerminalSettingsModel/MTSMSettings.h#L123)).
- **Unverified**: how the sequence crosses ConPTY between the monitor and
  the terminal. The same parser runs on both sides, but the forwarding path
  was not traced.

### iTerm2

- "The most bytes of an OSC or APC string that are kept. A longer OSC is cut
  off at this length": `kXtermParserMaxStringLength = 1048576`
  ([`VT100XtermParser.m`](https://github.com/gnachman/iTerm2/blob/a3adabc47d1b85f174519bf555838421b7cd9072/sources/VT100/VT100XtermParser.m#L28-L30)).
  Releases 3.5.14, 3.6.9 and 3.7.9 have the same number as a local
  `maxLength` with the log line `Truncate very long OSC`.
- At the limit the parser finishes the token as if the terminator had
  arrived
  ([same file](https://github.com/gnachman/iTerm2/blob/a3adabc47d1b85f174519bf555838421b7cd9072/sources/VT100/VT100XtermParser.m#L288-L294)).
  The shortened string is decoded and written to the pasteboard like any
  other
  ([`VT100Terminal.m`](https://github.com/gnachman/iTerm2/blob/a3adabc47d1b85f174519bf555838421b7cd9072/sources/VT100/VT100Terminal.m#L2890-L2896)).
- **Inference**: the rest of the base64, about 350,000 characters for a
  1 MiB copy, is then parsed as ordinary output and shows on the screen.
  The parser has left the string state and nothing consumes those bytes.

### xterm

- **Documented** ([`xterm.man`, `maxStringParse`](https://github.com/ThomasDickey/xterm-snapshots/blob/xterm-414/xterm.man#L4534-L4560)):
  "This resource sets a limit on the size of the buffer used for these
  strings. … Control strings which require larger buffer size are ignored."
- The default is 600,000 when ReGIS or SIXEL graphics are compiled in and
  20,000 otherwise
  ([`main.h`](https://github.com/ThomasDickey/xterm-snapshots/blob/xterm-414/main.h#L281-L287)).
  Past it the buffer is freed and the rest of the string skipped
  ([`charproc.c`](https://github.com/ThomasDickey/xterm-snapshots/blob/xterm-414/charproc.c#L3464-L3470)).
- That allows about 450,000 decoded bytes, or about 15,000 without graphics.

### tmux

- An OSC string is collected into a buffer that doubles from 32 bytes. When
  the next doubling would pass `input-buffer-size` the sequence is flagged
  `INPUT_DISCARD`
  ([`input_input`](https://github.com/tmux/tmux/blob/3.8a/input.c#L1281-L1300)),
  and `input_exit_osc` returns without acting on a flagged one
  ([`input.c`](https://github.com/tmux/tmux/blob/3.8a/input.c#L2699-L2707)).
  Nothing is logged outside debug logging.
- The default is `INPUT_BUF_DEFAULT_SIZE 1048576`
  ([`tmux.h`](https://github.com/tmux/tmux/blob/3.8a/tmux.h#L3457)), which is
  also the option's minimum
  ([`options-table.c`](https://github.com/tmux/tmux/blob/3.8a/options-table.c#L460-L467)).
  **Documented** (`tmux.1`): "Maximum of bytes allowed to read in escape and
  control sequences. Once reached, the sequence will be discarded." The
  option was added in 3.6; 3.5a has the fixed `INPUT_BUF_LIMIT 1048576`.
- The largest string kept is 1,048,575 bytes: 786,426 decoded bytes after
  `52;c;`. **Inference**: because the buffer only doubles, the smallest
  setting that admits a 1 MiB copy is `input-buffer-size 2097152`.
- A sequence must also end within five seconds of its `ESC ]`, or the parser
  resets
  ([`input_start_ground_timer`](https://github.com/tmux/tmux/blob/3.8a/input.c#L824-L832)).
- An accepted copy is decoded, stored as a paste buffer, and sent to the
  outer terminal re-encoded as one `ESC ] 52 ; <clip> ; <base64> BEL` through
  the `Ms` capability
  ([`input_osc_52`](https://github.com/tmux/tmux/blob/3.8a/input.c#L3415-L3443),
  [`tty_set_selection`](https://github.com/tmux/tmux/blob/3.8a/tty.c#L2160-L2180),
  [`tty-features.c`](https://github.com/tmux/tmux/blob/3.8a/tty-features.c#L87)).
  The outer terminal's own limit then applies to the same size again.

### Zellij

- Its own parser stops keeping an OSC at `OSC_BYTE_LIMIT = 100 * 1024 *
  1024` and then dispatches nothing for it
  ([`vt_parser.rs`](https://github.com/zellij-org/zellij/blob/v0.46.1/zellij-server/src/vt_parser.rs#L6),
  [overflow](https://github.com/zellij-org/zellij/blob/v0.46.1/zellij-server/src/vt_parser.rs#L686-L690)).
- The copy must be valid UTF-8
  ([`grid.rs`](https://github.com/zellij-org/zellij/blob/v0.46.1/zellij-server/src/panes/grid.rs#L5726-L5751)).
  It goes to the host terminal as one `ESC ] 52 ; c ; <base64> ESC \`, or to
  `copy_command` when one is set
  ([`clipboard.rs`](https://github.com/zellij-org/zellij/blob/v0.46.1/zellij-server/src/tab/clipboard.rs#L15-L33)).

### Already in the repo

xterm.js, which the VS Code terminal uses, caps an OSC payload at 10 MB
(`docs/research/web-monitor-xterm.md` on branch `research/web-monitor-xterm`).
`docs/for-humans/guide/terminals.md` lists the switches that tmux, iTerm2 and
xterm need before they accept any OSC 52 write.

## B. Browsers

### What the specifications say

- **Documented** ([Clipboard API, editor's draft of 2026-06-24](https://w3c.github.io/clipboard-apis/#h-clipboard-write-permission)):
  `write` and `writeText` run "check clipboard write permission", which
  returns true when the `clipboard-write` permission is granted without a
  gesture, and otherwise looks at whether "the relevant global object of
  this has transient activation". In `write`, each representation's promise
  is reacted to after that check, inside the queued task.
- **Documented**: `Clipboard`, `ClipboardItem` and `navigator.clipboard` are
  `[SecureContext]`. On a page that is not a secure context
  `navigator.clipboard` does not exist.
- **Documented** ([HTML, user activation](https://html.spec.whatwg.org/multipage/interaction.html#transient-activation-duration)):
  "The transient activation duration is expected be at most a few seconds."
  The number is left to the browser. `keydown` (except Esc and reserved
  shortcuts), `mousedown`, `pointerup` for touch and `touchend` grant it.
- The draft says nothing about a size limit.

### Per engine

| | Chromium 162 (main `cdba4e55`) | Firefox 164 (main `9e4cfdc4`) | WebKit main `24deebea` |
| --- | --- | --- | --- |
| Rule for a write | Document focused, and a gesture in the last 5 s; or the clipboard permission | A gesture in the last 5 s | A gesture in the last 5 s |
| Without it | Permission prompt, or a stored answer | `NotAllowedError` | `NotAllowedError` |
| `writeText` after an `await` | Works within 5 s | Works within 5 s | Works within 5 s; rejected before the July 2026 change |
| `write` with a promise, called in the gesture | Checked at the call; waits for the promise | Checked at the call; waits for the promise | Checked at the call; waits for the promise |
| Secure context | Required | Required | Required |
| Text size limit | None found | None found | None found |

**Chromium** (all **source**, main on 2026-12-17):

- `kActivationLifespan = base::Seconds(5)`, with the comment "long enough to
  allow network round trips even in a very slow connection"
  ([`user_activation_state.h`](https://github.com/chromium/chromium/blob/cdba4e557ce7c0d84fbf8e2635dbdba54fc5f540/third_party/blink/public/common/frame/user_activation_state.h#L15-L24)).
- Before anything else, a write from a window is rejected with "Document is
  not focused."
  ([`clipboard_promise.cc`](https://github.com/chromium/chromium/blob/cdba4e557ce7c0d84fbf8e2635dbdba54fc5f540/third_party/blink/renderer/modules/clipboard/clipboard_promise.cc#L796-L816)).
- A text write with transient activation maps to the permission type
  `CLIPBOARD_SANITIZED_WRITE`, "which Chrome grants by default". Without
  activation it maps to `CLIPBOARD_READ_WRITE`, the permission the user is
  asked for
  ([`permission_utils.cc`](https://github.com/chromium/chromium/blob/cdba4e557ce7c0d84fbf8e2635dbdba54fc5f540/third_party/blink/common/permissions/permission_utils.cc#L306-L314),
  [`clipboard_sanitized_write_permission_context.cc`](https://github.com/chromium/chromium/blob/cdba4e557ce7c0d84fbf8e2635dbdba54fc5f540/components/permissions/contexts/clipboard_sanitized_write_permission_context.cc)).
- `write` checks these at the call, then waits for every promise in the
  `ClipboardItem` and writes with no second check
  ([`HandleWriteWithPermission`](https://github.com/chromium/chromium/blob/cdba4e557ce7c0d84fbf8e2635dbdba54fc5f540/third_party/blink/renderer/modules/clipboard/clipboard_promise.cc#L550-L590)).
- **Documented** (MDN compatibility data): a `ClipboardItem` takes a promise
  of a `Blob` from Chrome 98 and a string or a promise of a string from
  Chrome 133.
- Text is sent to the browser process as a `BigString16`. The 1 GB
  `kMaxDataSize` applies only to custom formats
  ([`clipboard.mojom`](https://github.com/chromium/chromium/blob/cdba4e557ce7c0d84fbf8e2635dbdba54fc5f540/third_party/blink/public/mojom/clipboard/clipboard.mojom#L96-L100)).
- `writeText` resolves as soon as the renderer has sent the text. It does
  not report what the operating system then did.

**Firefox** (all **source**, main on 2026-12-17):

- `Clipboard::Write` rejects with "Clipboard write was blocked due to lack
  of user activation." unless the document has valid transient activation.
  `writeText` builds one item and calls `Write`
  ([`Clipboard.cpp`](https://github.com/mozilla-firefox/firefox/blob/9e4cfdc42b795eaff8f6b0fe4226d591c0989181/dom/events/Clipboard.cpp#L897-L921),
  [`IsCutCopyAllowed`](https://github.com/mozilla-firefox/firefox/blob/9e4cfdc42b795eaff8f6b0fe4226d591c0989181/dom/base/nsContentUtils.cpp#L9543-L9551)).
- The window is `dom.user_activation.transient.timeout`, 5000 ms
  ([`StaticPrefList.yaml`](https://github.com/mozilla-firefox/firefox/blob/9e4cfdc42b795eaff8f6b0fe4226d591c0989181/modules/libpref/init/StaticPrefList.yaml#L5976-L5980),
  [`WindowContext.cpp`](https://github.com/mozilla-firefox/firefox/blob/9e4cfdc42b795eaff8f6b0fe4226d591c0989181/docshell/base/WindowContext.cpp#L443-L468)).
- After the check, `Write` waits for the item's promises and then sets the
  clipboard. There is no prompt and no permission for writing.
- **Documented** (MDN compatibility data): `write` and `ClipboardItem` from
  Firefox 127, `writeText` from 63.

**WebKit** (all **source**, main on 2026-12-17, unless marked):

- With the default policy, `write` and `writeText` reject unless the window
  `hasTransientActivation()`
  ([`Clipboard.cpp`](https://github.com/WebKit/WebKit/blob/24deebea51c995be1e5a8b7d63641e2d382366ba/Source/WebCore/Modules/async-clipboard/Clipboard.cpp#L61-L93)).
  The duration is `defaultTransientActivationDuration { 5_s }`
  ([`LocalDOMWindow.cpp`](https://github.com/WebKit/WebKit/blob/24deebea51c995be1e5a8b7d63641e2d382366ba/Source/WebCore/page/LocalDOMWindow.cpp#L207)).
- This rule is new. [Commit 316338@main](https://github.com/WebKit/WebKit/commit/73645abad282e4903019e36d01c753145fd79a14)
  of 2026-07-01 replaced `UserGestureIndicator::processingUserGesture()`
  with it, and says it first landed on `safari-7624-branch`. Before it, the
  call had to run while WebKit was still processing the gesture.
- **Documented** ([WebKit blog, 2020, Safari 13.1](https://webkit.org/blog/10855/async-clipboard-api/)):
  "The request to write to the clipboard must be triggered during a user
  gesture. A call to `clipboard.write` or `clipboard.writeText` outside the
  scope of a user gesture … will result in the immediate rejection of the
  promise." And: "Each `ClipboardItem` is initialized with a mapping of MIME
  type to `Promise`."
- `write` collects each item's promise after the check and writes when all
  have settled
  ([`ClipboardItemBindingsDataSource.cpp`](https://github.com/WebKit/WebKit/blob/24deebea51c995be1e5a8b7d63641e2d382366ba/Source/WebCore/Modules/async-clipboard/ClipboardItemBindingsDataSource.cpp#L144-L162)).
  It rejects if the pasteboard changed while it waited: something else
  copied in the meantime
  ([`didSetAllData`](https://github.com/WebKit/WebKit/blob/24deebea51c995be1e5a8b7d63641e2d382366ba/Source/WebCore/Modules/async-clipboard/Clipboard.cpp#L403-L413)).
- There is no prompt and no permission for writing.
- **Unverified**: that Chrome and Firefox on iOS follow this column because
  they are built on WebKit there. It was not checked.

### What this means for a write that waits on a WebSocket

- **Inference**: calling `write` with a `ClipboardItem` whose `text/plain`
  is a promise, inside the tap or key handler, and resolving the promise
  when the text arrives, passes every engine's check as read. It is the
  only form old WebKit accepted, and the only one that does not depend on
  the text arriving within five seconds. No engine's code that was read
  puts a time limit on the pending promise.
- `writeText` on arrival is simpler and works within five seconds on
  current engines. Past five seconds it prompts in Chromium and fails in
  Firefox and WebKit.
- Chromium also needs the document focused at the call. A key press or tap
  on the page implies that.
- A promise of a string needs Chrome 133. A promise of a `Blob` of type
  `text/plain` works from Chrome 98.

### Size at about 1 MiB

- No size check for text was found in the three write paths above.
- **Documented** ([Android, `TransactionTooLargeException`](https://developer.android.com/reference/android/os/TransactionTooLargeException)):
  "The Binder transaction buffer has a limited fixed size, currently 1MB,
  which is shared by all transactions in progress for the process." An
  Android clipboard write is a Binder call.
- **Source**: Chromium main catches that exception on a clipboard write and
  stores the text behind a content URI instead; the feature is on by default
  ([`ClipboardImpl.java`](https://github.com/chromium/chromium/blob/cdba4e557ce7c0d84fbf8e2635dbdba54fc5f540/ui/android/java/src/org/chromium/ui/base/ClipboardImpl.java#L833-L849),
  [`ui_android_features.cc`](https://github.com/chromium/chromium/blob/cdba4e557ce7c0d84fbf8e2635dbdba54fc5f540/ui/android/ui_android_features.cc#L51-L52)).
  If that fails too, Chrome shows its own failure message. The page is not
  told either way.
- **Inference**: 1 MiB of text is about 2 MiB as the UTF-16 an Android
  parcel carries, so a 1 MiB copy takes that path on Android.

## C. What the repo had already measured

Nothing. The search covered every `research/*` branch's `docs/research` and
the three `prototype/web-view-*` branches.

- [#240](https://github.com/jackgeek/climon2/issues/240) flagged it:
  "Unverified: that phone browsers accept a clipboard write started inside
  the tap and completed when the text arrives. To be checked in the web view
  prototype."
- The prototypes did not check it. In `prototypes/web-view-mobile`,
  `web-view-desktop` and `web-view-look`, the `clipboard.copy` command only
  shows a made-up toast ("Copied 42 characters from …") and writes nothing.
  Their only real clipboard writes are for select-and-copy: `writeText`
  called synchronously in the click handler with text already in hand.
- The phone prototype's README has it served over plain HTTP, where
  `navigator.clipboard` does not exist at all.
- The research notes mention the clipboard only in passing:
  `web-monitor-browser.md` (the async clipboard needs a secure context),
  `web-monitor-xterm.md` (do not load the clipboard addon; the 10 MB OSC
  cap), `web-monitor-keys.md` (Ctrl+V and paste). The two device runs
  (`web-monitor-web-push-devices`, `web-monitor-loss-recovery-devices`) did
  not touch the clipboard.
- [#239](https://github.com/jackgeek/climon2/issues/239) and the
  [#1137 decision](https://github.com/jackgeek/climon2/issues/1137#issuecomment-7780930876)
  restate the behaviour and do not record a check.

## What stayed unverified

Nothing was run, so every behaviour above is as read, not as seen. Beyond
that:

1. Which shipped Safari versions have the five-second rule and which still
   need the call inside the gesture. The commit names `safari-7624-branch`
   and no release.
2. A Home Screen web app on iOS, and Chrome and Firefox on iOS. No separate
   rule was found in the WebKit files read, and none was looked for outside
   them.
3. Whether WebKit before the change treated a WebSocket message handler as
   inside the gesture. Its forwarding constants (1 s for timers, 10 s for
   fetch) were seen; the WebSocket path was not traced.
4. That a pending `ClipboardItem` promise has no time limit in any engine.
   None was seen in the files read.
5. Size limits of the operating systems' clipboards (iOS, macOS, Windows,
   X11, Wayland) and of WebKit's and Firefox's hand-off to them. Firefox on
   Android was not read.
6. Which Chrome for Android releases have the oversized-clipboard fallback,
   and what other Android apps make of a clipboard that holds a content URI.
7. Windows Terminal through ConPTY, and any released version: only main was
   read.
8. Whether a default xterm build has ReGIS or SIXEL graphics compiled in.
9. iTerm2 printing the rest of a cut-off sequence on the screen.
10. tmux's hand-off to the outer terminal for a string this long, beyond the
    functions named.
11. GNOME Terminal, macOS Terminal and GNU screen were not read: the guide
    says they have no OSC 52 at all.
