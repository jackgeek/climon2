# PROTOTYPE: the Start session dialog

Throwaway, never merged. For
[Prototype the Start session dialog in the terminal, the browser and on a phone](https://github.com/jackgeek/climon2/issues/2594).
How should the dialog look and behave in the TUI monitor, a desktop browser
and on a phone? It sits on the two earlier look prototypes. Everything is fake.

| Variant | Shape |
|---|---|
| A | A form: Machine, Working directory, Command, Name, Colour, Detached; lists drop down |
| B | The command first, with the recent commands always under it |
| C | The fields at the left, and what the focused one offers at the right; on a phone, a page for each list |

- **Browser:** `python3 -m http.server -d prototypes 8141 --bind 127.0.0.1`, then
  `http://127.0.0.1:8141/web-view-look/?nosplash&open&d=A`. `&layout=phone` shows
  the phone layout. The yellow bar switches variants; **Scenes** loses the link, fails a
  launch and so on; **Spoken** shows roughly what a screen reader is told.
- **Terminal:** `python3 crates/climon2-monitor-tui/prototypes/tui_look_1284.py`,
  then `Ctrl+]` and `S`. `F12` then `d` switches variants.

Try the command `nope` (not found) or `ls | wc` (needs a shell), the directory
`/missing`, and Detached unticked on `yak` (no desktop).

Code: `web-view-look/start.js` and `start.css`; `look1284/start.py`.

**Decided 2026-12-27:** variant A. In the TUI the `+` shows only while the
sessions drawer has the keys. The Start session button of the TUI's sessions
list is not drawn here. The ticket has the whole answer.
