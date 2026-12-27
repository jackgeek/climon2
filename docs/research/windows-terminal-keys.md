# What Windows Terminal sends for each key, with and without the kitty flag

Facts for
[The test harness's Windows Terminal model should speak the kitty keyboard protocol (#2109)](https://github.com/jackgeek/climon2/issues/2109).

**Status: measured on 2026-12-25** on the owner's Windows 11 VM (build 26200),
in Windows Terminal 1.25.3551.0 with its default settings, a US keyboard
layout and an elevated window. `probes/terminal-keys/keys.ps1` pressed each key
with `SendInput` and recorded what the console gave it; the raw output is in
`probes/terminal-keys/results/wt-20261225-231457/keys.jsonl`.

The flag is the [kitty keyboard protocol](https://sw.kovidgoyal.net/kitty/keyboard-protocol/)'s
"disambiguate escape codes", which the monitor pushes with `CSI > 1 u`.

## Findings

1. **With the flag pushed, Windows Terminal sends no key records.** Every key is
   a VT sequence or plain text, although win32-input-mode is still on (it
   answered `CSI ? 9001 $ p` with "set" before the flag was pushed). How this
   shows: with the console's VT input off, a key record sent by the host
   arrives with the Num Lock bit, which was on (`a` without the flag: state
   32). With the flag, `a` arrives with state 0, which is what the console
   makes of plain text, and a kitty sequence arrives as its characters, one by
   one, with no key code.
2. **Which keys change.** Escape; Ctrl or Alt with a character; and Enter, Tab
   and Backspace with a modifier become `CSI code ; modifiers u`. Text keys,
   and Enter, Tab and Backspace alone, stay as they were. Cursor and editing
   keys keep their xterm form, always as CSI: application cursor mode changes
   nothing.
3. **F1, F2 and F4 are `CSI P`, `CSI Q` and `CSI S`**, not `ESC O P`. F3 is
   `CSI 13 ~`, and `CSI 13 ; 2 ~` with Shift. xterm.js, which VS Code uses,
   sends the legacy form for F1 to F4 in the harness's model of it.
4. **Num Lock adds 128 to the modifiers of Escape, Enter, Tab, Backspace and
   Break**, and of no other key measured: Escape is `CSI 27 ; 129 u` with Num
   Lock on and `CSI 27 u` with it off. Ctrl+A is `CSI 97 ; 5 u` either way.
5. **Ctrl+Break is `CSI 3 ; 5 u` with the flag**, so the program gets no
   `CTRL_BREAK_EVENT`. Without the flag it gets the event.
6. **Shift+Enter is `ESC CR` in both cases**, the bytes of Alt+Enter without
   the flag. The records without the flag show why: an Alt and an Enter press
   are put in place of the Enter. Windows Terminal's default settings are
   presumed to bind it so; they were not read.

## Every key

As a program with VT input on reads them, with Num Lock off for the third
column. "Same" means that the flag changes nothing.

| Key | Without the flag | With the flag |
|---|---|---|
| `a` | `a` | same |
| `A` | `A` | same |
| `1` | `1` | same |
| `!` | `!` | same |
| `/` | `/` | same |
| `?` | `?` | same |
| `[` | `[` | same |
| `Space` | space | same |
| `Enter` | `CR` | same |
| `Tab` | `\x09` | same |
| `Backspace` | `\x7f` | same |
| `Escape` | `ESC` | `CSI 27u` |
| `Up` | `CSI A` | same |
| `Down` | `CSI B` | same |
| `Left` | `CSI D` | same |
| `Right` | `CSI C` | same |
| `Home` | `CSI H` | same |
| `End` | `CSI F` | same |
| `PageUp` | `CSI 5~` | same |
| `PageDown` | `CSI 6~` | same |
| `Insert` | `CSI 2~` | same |
| `Delete` | `CSI 3~` | same |
| `F1` | `ESC OP` | `CSI P` |
| `F2` | `ESC OQ` | `CSI Q` |
| `F3` | `ESC OR` | `CSI 13~` |
| `F4` | `ESC OS` | `CSI S` |
| `F5` | `CSI 15~` | same |
| `F12` | `CSI 24~` | same |
| `Shift+Space` | space | same |
| `Shift+Enter` | `ESC CR` | same |
| `Shift+Tab` | `CSI Z` | `CSI 9;2u` |
| `Shift+Backspace` | `\x7f` | `CSI 127;2u` |
| `Shift+Escape` | `ESC` | `CSI 27;2u` |
| `Shift+Up` | `CSI 1;2A` | same |
| `Shift+Left` | `CSI 1;2D` | same |
| `Shift+Home` | `CSI 1;2H` | same |
| `Shift+PageUp` | `CSI 5;2~` | same |
| `Shift+Delete` | `CSI 3;2~` | same |
| `Shift+F1` | `CSI 1;2P` | same |
| `Shift+F3` | `CSI 1;2R` | `CSI 13;2~` |
| `Shift+F5` | `CSI 15;2~` | same |
| `Ctrl+a` | `\x01` | `CSI 97;5u` |
| `Ctrl+b` | `\x02` | `CSI 98;5u` |
| `Ctrl+c` | `\x03` | `CSI 99;5u` |
| `Ctrl+g` | `\x07` | `CSI 103;5u` |
| `Ctrl+h` | `\x08` | `CSI 104;5u` |
| `Ctrl+i` | `\x09` | `CSI 105;5u` |
| `Ctrl+m` | `CR` | `CSI 109;5u` |
| `Ctrl+o` | `\x0f` | `CSI 111;5u` |
| `Ctrl+s` | `\x13` | `CSI 115;5u` |
| `Ctrl+1` | `1` | `CSI 49;5u` |
| `Ctrl+[` | `ESC` | `CSI 91;5u` |
| `Ctrl+]` | `\x1d` | `CSI 93;5u` |
| `Ctrl+\` | `\x1c` | `CSI 92;5u` |
| `Ctrl+/` | `\x1f` | `CSI 47;5u` |
| `Ctrl+Space` | a NUL record | `CSI 32;5u` |
| `Ctrl+Enter` | `\x0a` | `CSI 13;5u` |
| `Ctrl+Backspace` | `\x08` | `CSI 127;5u` |
| `Ctrl+Up` | `CSI 1;5A` | same |
| `Ctrl+Left` | `CSI 1;5D` | same |
| `Ctrl+Home` | `CSI 1;5H` | same |
| `Ctrl+PageUp` | `CSI 5;5~` | same |
| `Ctrl+Delete` | `CSI 3;5~` | same |
| `Ctrl+F1` | `CSI 1;5P` | same |
| `Ctrl+F5` | `CSI 15;5~` | same |
| `Ctrl+F12` | `CSI 24;5~` | same |
| `Alt+a` | `ESC a` | `CSI 97;3u` |
| `Alt+x` | `ESC x` | `CSI 120;3u` |
| `Alt+1` | `ESC 1` | `CSI 49;3u` |
| `Alt+/` | `ESC /` | `CSI 47;3u` |
| `Alt+[` | `ESC [` | `CSI 91;3u` |
| `Alt+Backspace` | `ESC \x7f` | `CSI 127;3u` |
| `Alt+Up` | `CSI 1;3A` | same |
| `Alt+Down` | `CSI 1;3B` | same |
| `Alt+Left` | `CSI 1;3D` | same |
| `Alt+Home` | `CSI 1;3H` | same |
| `Alt+PageUp` | `CSI 5;3~` | same |
| `Alt+F1` | `CSI 1;3P` | same |
| `Alt+F5` | `CSI 15;3~` | same |
| `Alt+Shift+x` | `ESC X` | `CSI 120;4u` |
| `Ctrl+Shift+s` | `\x13` | `CSI 115;6u` |
| `Ctrl+Shift+x` | `\x18` | `CSI 120;6u` |
| `Ctrl+Shift+Enter` | `\x0a` | `CSI 13;6u` |
| `Ctrl+Shift+Left` | `CSI 1;6D` | same |
| `Ctrl+Alt+g` | `ESC \x07` | `CSI 103;7u` |
| `Ctrl+Alt+x` | `ESC \x18` | `CSI 120;7u` |
| `Ctrl+Alt+Shift+x` | `ESC \x18` | `CSI 120;8u` |
| `Ctrl+Break` | the event `CTRL_BREAK_EVENT` | `CSI 3;5u` |

## Which versions

Microsoft's release notes name the protocol first for
[1.25 Preview](https://devblogs.microsoft.com/commandline/windows-terminal-preview-1-25-release/)
(1.25.622.0, March 2026), and list corrections to it in 1.25.2733.0. No version
but 1.25.3551.0 was measured.

## Limits

- `SendInput` makes key events as a keyboard driver does, but it is not a hand
  on a keyboard. The console's view cannot show how many reads the host's
  bytes came in.
- Chords that Windows or Windows Terminal act on were left out, among them
  Alt+Enter, Alt+F4, Ctrl+Tab, Ctrl+Escape, Alt+Escape and F11.
- Not measured: AltGr, dead keys, the numeric keypad and other layouts.
