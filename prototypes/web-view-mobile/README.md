# PROTOTYPE: the web view on a phone

Throwaway. It answers one question for
[Shape the web view's mobile controls and HTML interface](https://github.com/jackgeek/climon2/issues/241):
how the web view is laid out and reached by touch on a phone. Behaviour is the
redesigned TUI's; nothing here is production code.

Three variants of one page, switched with `?variant=A`, `B` or `C`, or the
yellow pill on the right edge (it is not at the bottom, because every variant
puts its controls there). `⚡` raises a toast; `ⓘ` shows the page's state.

| Variant | Layout | Text input |
|---|---|---|
| A | The TUI's shape: status drawer on top, two rows of keys above the keyboard, sessions from the left, palette below the drawer, annotations as the drawer grown downward | xterm.js's own hidden field |
| B | Thumb zone: status strip and one row of keys at the bottom, every panel a bottom sheet with its search at the bottom | The page's own hidden field |
| C | Session tabs on top, a compose line that sends a whole line, and a control pad in place of the keyboard | A visible compose line |

Real: xterm.js 6.0.0 (in `vendor/`), sticky Ctrl and Alt, key routing in
Direct and Prefixed mode. Fake: the sessions, events, and the "shell", which
echoes the bytes a session would receive and names control bytes and escape
sequences (`^C`, `⟨Alt+Up⟩`).

## Run

```sh
python3 -m http.server -d prototypes/web-view-mobile 8241 --bind <address the phone can reach>
```

Then open `http://<address>:8241/?variant=A` on the phone. Over plain HTTP the
page is not a secure context, so Paste falls back to a paste box.
