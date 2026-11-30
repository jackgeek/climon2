# Can users bind Alt+letter, Alt+Shift+letter and Ctrl+Alt+letter?

This note answers one question for the monitor TUI's remappable key vocabulary: whether **`Alt+<letter>`**, **`Alt+Shift+<letter>`** and **`Ctrl+Alt+<letter>`** should be accepted as user bindings (not defaults). It asks, for each host, whether each combination reaches the TUI as a distinct key: distinct from plain letters, from `Alt+<lower-case letter>`, and from each other.

It extends two earlier notes and does not repeat them:

- **Browser keys:** branch `research/web-monitor-keys`, `docs/research/web-monitor-keys.md`. It covers Alt+letter in browsers, Alt+arrows, reserved keys and keyboard lock.
- **Terminal support:** branch `research/monitor-ui-terminals`, `docs/research/monitor-ui-terminals.md`. It covers which hosts answer the kitty keyboard query, and Ctrl+Shift+letter.

Sources are each project's own code and documentation, read on 2026-11-30. The revisions match the earlier notes where they overlap, and links are pinned to them:

| Project | Revision |
|---|---|
| xterm | [`xterm-snapshots` 5c75ead](https://github.com/ThomasDickey/xterm-snapshots/tree/5c75ead9a75d4b2e666ca06fa94503b5766ed93f) (xterm-412) |
| VTE | [5a6bd39](https://gitlab.gnome.org/GNOME/vte/-/tree/5a6bd39cb5d514188cd8acc8f14ee7ceecdb67b6) (0.85.0) |
| GNOME Terminal | [03f6508](https://gitlab.gnome.org/GNOME/gnome-terminal/-/tree/03f650862771da10f010121be8790955c8f857a1) |
| Konsole | [c1d67c4](https://invent.kde.org/utilities/konsole/-/tree/c1d67c4c9245e60e6d08fb0d5be0ef92098f70b4) (master, 27.03.70) |
| kitty | [2beca99](https://github.com/kovidgoyal/kitty/tree/2beca99b026c080ed191a9f94f99cb8ed517f752) (0.51.1) |
| WezTerm | [b65608c](https://github.com/wezterm/wezterm/tree/b65608c35ff43c8cc746945b48f1f6d96472e116) |
| Ghostty | [1d15433](https://github.com/ghostty-org/ghostty/tree/1d15433c6fc0618f4410b4df4fcf5882a0301675) (1.4.1-dev) |
| Alacritty | [791efff](https://github.com/alacritty/alacritty/tree/791efff6d74c66bee390c259e322626ca93aadb6) (0.18.0-dev) |
| foot | [7b91cd9](https://codeberg.org/dnkl/foot/src/commit/7b91cd92c30563be153f82769a9a6681bc554785) (1.28.0) |
| iTerm2 | [d47d140](https://github.com/gnachman/iTerm2/tree/d47d14052426f7a54fb5c159519f18a9ab1cf8b9) |
| Windows Terminal, ConPTY, conhost | [9a8127f](https://github.com/microsoft/terminal/tree/9a8127f201b7ef2c38e32280b9a72bf35db53d00) (1.27, main) |
| tmux | [c9f47ed](https://github.com/tmux/tmux/tree/c9f47ed13ec5ec60428b528281709353bd50724d) (next-3.9) |
| Zellij | [29fbeb1](https://github.com/zellij-org/zellij/tree/29fbeb1cf6c4aa3689989824ed49f5d521bd934a) (0.47.0-dev) |
| xterm.js | [196f7bc](https://github.com/xtermjs/xterm.js/tree/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b) |
| Chromium | [bdcf71f](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee) |
| Firefox | [7de980e](https://github.com/mozilla-firefox/firefox/tree/7de980e71adb1c292815c0c307fe6d58903f5698) |
| crossterm (the TUI's input parser) | [0.29](https://github.com/crossterm-rs/crossterm/tree/0.29), the version in climon2's `Cargo.lock`; lines read from the published 0.29.0 crate |
| GNOME desktop schemas | [gsettings-desktop-schemas b7c009e](https://gitlab.gnome.org/GNOME/gsettings-desktop-schemas/-/tree/b7c009e73dab7095372e399d8e33e9f1b282ee89) |

macOS Terminal, Safari and Edge are closed source, and Windows' input-language hotkey has no first-party description of its timing. Claims about them are marked. Nothing here was run on a real terminal, OS or browser. Open items are under [Unverified](#unverified).

## Summary

1. **`Alt+Shift+<letter>` is distinct from `Alt+<letter>` wherever Alt sends ESC.** Every host that prefixes ESC sends the shifted character after it: `Alt+t` is `ESC t`, `Alt+Shift+T` is `ESC T`. Under the kitty protocol they are `CSI 116;3u` and `CSI 116;4u`. Nothing in the chain (tmux, Zellij, ConPTY, crossterm) merges them. The risk is the hosts where Alt does not send ESC at all.
2. **Alt does not send ESC by default in xterm (UTF-8 locale) or on macOS** (Terminal.app, iTerm2, kitty, Alacritty, xterm.js in a browser). xterm silently drops the Alt; the macOS hosts type an Option character (`Option+t` is `†`, `Option+Shift+T` is `ˇ` on a US layout). WezTerm (left Option) and Ghostty (US layouts) do treat Option as Alt by default on macOS. **The TUI can fix xterm, and confirm it is fixed, by sending `CSI ? 1036 h` (metaSendsEscape).** It cannot fix the macOS hosts: the user must change a setting.
3. **`Ctrl+Alt+<letter>` is not portable.** In legacy encoding it is `ESC` + the C0 control (`Ctrl+Alt+t` is `ESC 0x14`), so it inherits every Ctrl+letter alias (`Ctrl+Alt+I` is `Alt+Tab`, `Ctrl+Alt+M` is `Alt+Enter`, `Ctrl+Alt+H` is `ESC BS`, `Ctrl+Alt+[` is `ESC ESC`). On Windows, Ctrl+Alt is AltGr. Windows Terminal and crossterm deliver it only when the layout makes no character for that key, and **xterm.js on Windows never sends it**: it treats Ctrl+Alt as a third-level shift and lets the browser type whatever character results.
4. **On Windows the default input-language hotkey is Left Alt+Shift**, but no source says it consumes `Alt+Shift+<letter>`. Firefox's own default accesskey modifier on Windows is Alt+Shift, which it would not ship if the letter were swallowed. A user with two keyboard layouts may still switch layout by accident when releasing Alt+Shift. This is a nuisance, not a lost key.
5. **Some `Alt+Shift+<letter>` keys collide with escape-sequence introducers.** `ESC O` is SS3. crossterm waits for a third byte after it, so `Alt+Shift+O` followed by `A` reads as Up, and followed by most other keys is dropped with that key. `ESC P` (DCS), `ESC N` (SS2) and `ESC X` (SOS) parse as plain Alt keys in crossterm. Refuse `Alt+Shift+O`; `Alt+[` is already outside the letter set.
6. **Browsers take several `Alt+Shift+<letter>` keys on Windows and Linux, but do not reserve them.** Chromium binds A, B, C, D, I (Chrome only), N, P, R, T, W, X and Z; Firefox uses Alt+Shift for page accesskeys. None is in Chromium's reserved set, and xterm.js calls `preventDefault()` on every Alt key it encodes, so they reach the TUI while the terminal has focus.

## Legacy encoding per host

"Legacy" is the xterm-style encoding a TUI gets when it has not enabled the kitty protocol, or when the host does not support it.

### Linux and BSD terminals

**xterm drops Alt in a UTF-8 locale unless metaSendsEscape is on.**

- **Defaults.** `metaSendsEscape` defaults to false ([`main.h` L209-L210](https://github.com/ThomasDickey/xterm-snapshots/blob/5c75ead9a75d4b2e666ca06fa94503b5766ed93f/main.h#L209-L210), configure default "no", [`configure.in` L415-L419](https://github.com/ThomasDickey/xterm-snapshots/blob/5c75ead9a75d4b2e666ca06fa94503b5766ed93f/configure.in#L415-L419)). `eightBitInput` defaults to true, and `eightBitMeta` to `locale` ([`xterm.man` L3601-L3611, L3666-L3694](https://github.com/ThomasDickey/xterm-snapshots/blob/5c75ead9a75d4b2e666ca06fa94503b5766ed93f/xterm.man#L3601-L3694)). Neither shipped app-defaults file (`XTerm.ad`, `UXTerm.ad`) sets them.
- **What that does.** In a UTF-8 locale `locale` resolves to false ([`charproc.c` L11718-L11728](https://github.com/ThomasDickey/xterm-snapshots/blob/5c75ead9a75d4b2e666ca06fa94503b5766ed93f/charproc.c#L11718-L11728)), so the Meta-shift step does nothing and the key goes out unmodified ([`input.c` L1475-L1540](https://github.com/ThomasDickey/xterm-snapshots/blob/5c75ead9a75d4b2e666ca06fa94503b5766ed93f/input.c#L1475-L1540)). `Alt+t` arrives as `t`, `Alt+Shift+T` as `T`, and `Ctrl+Alt+t` as `0x14`. In an 8-bit locale they arrive as `0xF4`, `0xD4` and `0x94` instead.
- **The fix the TUI can apply.** `CSI ? 1036 h` turns `metaSendsEscape` on ([`ctlseqs.txt` L1000-L1001](https://github.com/ThomasDickey/xterm-snapshots/blob/5c75ead9a75d4b2e666ca06fa94503b5766ed93f/ctlseqs.txt#L1000-L1001)), and it is tested before eightBitInput. On the usual X keymaps Alt carries the Meta modifier, so Alt then sends ESC ([`ctlseqs.txt` L2309-L2357](https://github.com/ThomasDickey/xterm-snapshots/blob/5c75ead9a75d4b2e666ca06fa94503b5766ed93f/ctlseqs.txt#L2309-L2357)). DECRQM (`CSI ? 1036 $ p`) reports whether it took. `CSI ? 1036 l` on exit restores it. VTE, foot and Ghostty also implement mode 1036 and already default it on (below).

**VTE (GNOME Terminal, Tilix, Ptyxis, and others) sends ESC.** Mode 1036 (`XTERM_META_SENDS_ESCAPE`) defaults to true ([`modes.py` L1264](https://gitlab.gnome.org/GNOME/vte/-/blob/5a6bd39cb5d514188cd8acc8f14ee7ceecdb67b6/src/modes.py#L1264)). VTE prefixes ESC to the key's text, which already carries Shift and has Ctrl applied ([`vte.cc` L5612-L5671](https://gitlab.gnome.org/GNOME/vte/-/blob/5a6bd39cb5d514188cd8acc8f14ee7ceecdb67b6/src/vte.cc#L5612-L5671)). GNOME Terminal binds only Alt+1 to Alt+0 among Alt keys, and menu mnemonics are off by default ([gschema L484-L520, L749](https://gitlab.gnome.org/GNOME/gnome-terminal/-/blob/03f650862771da10f010121be8790955c8f857a1/src/org.gnome.Terminal.gschema.xml#L484-L749)).

**Konsole sends ESC.** It prepends ESC to the event text when Alt is held and the keytab entry does not claim Alt ([`Vt102Emulation.cpp` L3305-L3315](https://invent.kde.org/utilities/konsole/-/blob/c1d67c4c9245e60e6d08fb0d5be0ef92098f70b4/src/Vt102Emulation.cpp#L3305-L3315)). It takes:

- **Alt+1 to Alt+0:** switch tab ([`ViewManager.cpp` L387-L393](https://invent.kde.org/utilities/konsole/-/blob/c1d67c4c9245e60e6d08fb0d5be0ef92098f70b4/src/ViewManager.cpp#L387-L393)).
- **Ctrl+Alt+N, M, S, U and 0:** next and previous profile, rename session, ZModem upload, and reset font size ([`SessionController.cpp` L798-L955](https://invent.kde.org/utilities/konsole/-/blob/c1d67c4c9245e60e6d08fb0d5be0ef92098f70b4/src/session/SessionController.cpp#L798-L955)).
- **Ctrl+Alt+H and Ctrl+Alt+G:** the SSH manager and quick commands plugins.

Konsole also implements the kitty protocol now, on by default in the profile ([`Profile.cpp` L153](https://invent.kde.org/utilities/konsole/-/blob/c1d67c4c9245e60e6d08fb0d5be0ef92098f70b4/src/profile/Profile.cpp#L153)). The earlier terminals note predates this.

**kitty sends ESC in legacy mode.** Its spec says that for a-z, digits and punctuation with shift, alt, ctrl, shift+alt or ctrl+alt, it outputs ESC if Alt is held, then the Ctrl mapping if Ctrl is held, otherwise the shifted key ([`keyboard-protocol.rst` L551-L580](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/docs/keyboard-protocol.rst#L551-L580)). The example table gives `ESC i`, `ESC I` and `ESC \t` for alt, shift+alt and alt+ctrl on `i`. Any other combination, such as Ctrl+Alt+Shift, becomes `CSI u` even in legacy mode. kitty takes `Ctrl+Shift+Alt+T` (set tab title, [`definition.py` L4496](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/kitty/options/definition.py#L4496)), and binds no Alt+letter or Ctrl+Alt+letter by default.

**WezTerm sends ESC.** For an ASCII character it upper-cases on Shift and then drops the Shift ([`termwiz/src/input.rs` L257-L268](https://github.com/wezterm/wezterm/blob/b65608c35ff43c8cc746945b48f1f6d96472e116/termwiz/src/input.rs#L257-L268)). It sends `ESC` + the Ctrl mapping for Ctrl+Alt, and `ESC` + the character for Alt ([L289-L316](https://github.com/wezterm/wezterm/blob/b65608c35ff43c8cc746945b48f1f6d96472e116/termwiz/src/input.rs#L289-L316)). Ctrl+Shift+letter goes through the `CSI u` path (L289). Its default keys use Ctrl+Shift+Alt only with `"`, `%` and arrows ([`default-keys.md` L79-L84](https://github.com/wezterm/wezterm/blob/b65608c35ff43c8cc746945b48f1f6d96472e116/docs/config/default-keys.md#L79-L84)).

**Ghostty sends ESC.** Mode 1036 (`alt_esc_prefix`) defaults to true ([`modes.zig` L405](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/terminal/modes.zig#L405)). C0 sequences get the ESC prefix when Alt is held ([`key_encode.zig` L450-L462](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/input/key_encode.zig#L450-L462)). A single-byte text is prefixed as it is, so shifted ASCII keeps its case ([L552-L578](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/input/key_encode.zig#L552-L578)). Any Ctrl combination with text that is not a C0 sequence, such as Ctrl+Alt+Shift+letter, becomes `CSI u` even in legacy mode (L476-L498). Ghostty on Linux takes `Ctrl+Shift+Alt+J` (write screen to file and open, [`Config.zig` L6783](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/config/Config.zig#L6783)), and Alt+1 to Alt+8 for tabs.

**Alacritty sends ESC.** Outside macOS, Alt always sends ESC before the key's text, when the text is one character ([`keyboard.rs` L77-L130](https://github.com/alacritty/alacritty/blob/791efff6d74c66bee390c259e322626ca93aadb6/alacritty/src/input/keyboard.rs#L77-L130)). No default binding uses Alt+letter on Linux.

**foot sends ESC.** It prefixes ESC when Alt is held and mode 1036 is set, which it is by default. Otherwise it falls back to 8-bit meta (mode 1034), and otherwise to no Alt at all ([`input.c` L1153-L1190](https://codeberg.org/dnkl/foot/src/commit/7b91cd92c30563be153f82769a9a6681bc554785/input.c#L1153-L1190), [`terminal.c` L1358](https://codeberg.org/dnkl/foot/src/commit/7b91cd92c30563be153f82769a9a6681bc554785/terminal.c#L1358)).

**GNOME desktop.** The window manager schema binds no Alt+letter or Ctrl+Alt+letter by default. It binds only Ctrl+Alt with arrows, Tab and Escape, and Alt with Tab, F-keys, Escape and space ([`org.gnome.desktop.wm.keybindings.gschema.xml.in` L55-L255](https://gitlab.gnome.org/GNOME/gsettings-desktop-schemas/-/blob/b7c009e73dab7095372e399d8e33e9f1b282ee89/schemas/org.gnome.desktop.wm.keybindings.gschema.xml.in#L55-L255)). The Ctrl+Alt+T "open terminal" key that Ubuntu users know is not in upstream GNOME's media-keys schema, so it is a distribution default; it was not traced.

### Windows

**Windows Terminal sends ESC, and applies an AltGr heuristic to Ctrl+Alt.**

- **The heuristic.** It treats Ctrl+Alt as AltGr when the key produced a graphical character. Only otherwise does it count Ctrl and Alt as pressed ([`terminalInput.cpp` L364-L398](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/terminal/input/terminalInput.cpp#L364-L398)).
- **Plain Alt.** For Alt it sends ESC, then the key's character with Shift applied, or the unmodified layout key with the Ctrl mapping for Ctrl+Alt ([L1285-L1342](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/terminal/input/terminalInput.cpp#L1285-L1342)).
- **Ctrl+Alt by layout.** On a US layout `Ctrl+Alt+t` is `ESC 0x14`. On German `Ctrl+Alt+Q` types `@`, and `Ctrl+Alt+E` types `€`.
- **Default bindings.** They take Ctrl+Alt+1 to 9, `Ctrl+Alt+,`, Alt+Shift with `-`, `+` and arrows, Alt+arrows, Alt+Enter, Alt+Space and Alt+F4 ([`defaults.json` L700-L752](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/cascadia/TerminalSettingsModel/defaults.json#L700-L752)). No Alt+letter or Alt+Shift+letter is bound at this revision.

**conhost (the classic console window).** Alt+key goes to the application as a key event. The window keeps only Alt+F4, Alt+Enter (fullscreen), Alt+Space, Alt+Esc and Alt+Tab ([`windowio.cpp` L420-L487](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/interactivity/win32/windowio.cpp#L420-L487)).

**ConPTY and crossterm.** On Windows the TUI reads console input records through crossterm, not bytes. crossterm reports the record's character, with modifiers taken from the control-key state. A control-code character is mapped back to the layout's key ([`windows/parse.rs` L204-L289](https://github.com/crossterm-rs/crossterm/blob/0.29/src/event/sys/windows/parse.rs#L204-L289)). So:

- **Alt+Shift+T** is `Char('T')` with ALT and SHIFT.
- **Ctrl+Alt+t on US** is `Char('t')` with CONTROL and ALT.
- **AltGr+Q on German** is `Char('@')` with CONTROL and ALT. The TUI must treat that as text, not as a binding.

**Ctrl+Alt is AltGr.** Windows reports AltGr as Ctrl+Alt (Left Ctrl + Right Alt). Chromium refuses Ctrl+Alt accelerators on Windows for this reason, with a DCHECK citing Raymond Chen ([`accelerator_table.cc` L410-L420](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#410); [The Old New Thing, 2004-03-29](https://devblogs.microsoft.com/oldnewthing/20040329-00/?p=40003)).

**Alt+Shift is the default input-language hotkey.** Microsoft documents `HKCU\Keyboard Layout\Toggle\Hotkey` with default `1`, "Key sequence enabled; use LEFT ALT+SHIFT to switch between locales". The other values are `2` for Ctrl+Shift, `3` for disabled and `4` for grave accent ([Microsoft Learn, Windows 2000 resource kit](https://learn.microsoft.com/en-us/previous-versions/windows/it-pro/windows-2000-server/cc976564(v=technet.10))). It acts only when more than one input language is installed. No Microsoft source found says whether `Alt+Shift+<letter>` still reaches the application. The evidence that it does:

- **Firefox's default.** Firefox's default content accesskey modifier on Windows and Linux is Alt+Shift, `ui.key.contentAccess = 5` ([`StaticPrefList.yaml` L20621-L20631](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/modules/libpref/init/StaticPrefList.yaml#L20621-L20631)), and Windows Terminal ships Alt+Shift+arrow defaults.
- **The known clash.** The one bug report about it ([Mozilla bug 899626](https://bugzilla.mozilla.org/show_bug.cgi?id=899626), unconfirmed) describes pressing Alt+Shift and *releasing* it, which switched the language. That suggests the hotkey fires on a bare Alt+Shift release.

The likely cost to a user who binds `Alt+Shift+<letter>` is an occasional accidental layout switch, not a lost key. This is unverified; see below.

### macOS

On macOS, Option is a character modifier, so `Alt+<letter>` and `Alt+Shift+<letter>` are typed characters unless the host treats Option as Alt. `Option+Shift+letter` gives a different character from `Option+letter`, but neither is an Alt key to the TUI.

| Host | Option as Alt by default? | Setting | Source |
|---|---|---|---|
| Terminal.app | No (unverified) | Profiles > Keyboard > "Use Option as Meta key" | [Apple Terminal User Guide](https://support.apple.com/guide/terminal/profiles-keyboard-settings-trmlkbrd/mac); the page does not state the default |
| iTerm2 | No: both Option keys `OPT_NORMAL` | Profiles > Keys: Left/Right Option "Esc+" | [`iTermProfilePreferences.m` L1278-L1279](https://github.com/gnachman/iTerm2/blob/d47d14052426f7a54fb5c159519f18a9ab1cf8b9/sources/Settings/iTermProfilePreferences.m#L1278-L1279) |
| kitty | No | `macos_option_as_alt` | [`definition.py` L3582-L3600](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/kitty/options/definition.py#L3582-L3600) |
| Alacritty | No (`None`) | `window.option_as_alt` | [`alacritty.5.scd` L193-L197](https://github.com/alacritty/alacritty/blob/791efff6d74c66bee390c259e322626ca93aadb6/extra/man/alacritty.5.scd#L193-L197), [`keyboard.rs` L105-L130](https://github.com/alacritty/alacritty/blob/791efff6d74c66bee390c259e322626ca93aadb6/alacritty/src/input/keyboard.rs#L105-L130) |
| WezTerm | **Left Option yes**, right Option composes | `send_composed_key_when_{left,right}_alt_is_pressed` | [`config.rs` L461-L465](https://github.com/wezterm/wezterm/blob/b65608c35ff43c8cc746945b48f1f6d96472e116/config/src/config.rs#L461-L465), [`keyboard-concepts.md` L103-L126](https://github.com/wezterm/wezterm/blob/b65608c35ff43c8cc746945b48f1f6d96472e116/docs/config/keyboard-concepts.md#L103-L126) |
| Ghostty | **Yes on U.S. Standard and U.S. International layouts**, else no | `macos-option-as-alt` | [`Config.zig` L3500-L3533](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/config/Config.zig#L3500-L3533) |

**With Option as Alt, Shift survives in iTerm2 and Ghostty:**

- **iTerm2** builds the Esc+ output from `charactersIgnoringModifiers` ([`iTermStandardKeyMapper.m` L245-L300](https://github.com/gnachman/iTerm2/blob/d47d14052426f7a54fb5c159519f18a9ab1cf8b9/sources/Keyboard/iTermStandardKeyMapper.m#L245-L300)). Apple defines that as "the characters generated by a key event as if no modifier key (except for Shift) applies" ([NSEvent docs](https://developer.apple.com/documentation/appkit/nsevent/charactersignoringmodifiers)). So `Option+Shift+T` is `ESC T`.
- **Ghostty** removes Option from the modifiers used for text translation when it is Alt ([`embedded.zig` L2050-L2066](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/apprt/embedded.zig#L2050-L2066)), so the text is `T` and the prefix gives `ESC T`.

**Terminal.app's encoding** with "Use Option as Meta key" on was not established (closed source).

### Multiplexers

**tmux keeps them distinct.** It parses `ESC T` as `M-T` and `ESC t` as `M-t`, and its own copy-mode table binds both `M-R` and `M-r` to different commands ([`key-bindings.c` L643, L649](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/key-bindings.c#L643-L649)). It writes a Meta key to the pane as ESC + the key ([`input-keys.c` L480-L493](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input-keys.c#L480-L493)). The root table binds no M-letter. M-n, M-o, M-p and M-1 to M-7 are bound only after the prefix ([L454-L463](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/key-bindings.c#L454-L463)). tmux never enables the kitty protocol for the pane (earlier note), so a TUI under tmux is always legacy.

**Zellij keeps them distinct, but its default preset takes many Alt keys.** In every mode but locked, its default "secondary" modifier, Alt, takes:

- **Letters:** Alt+f, n, i, o, h, j, k, l and p.
- **Shifted:** Alt+Shift+p.
- **Punctuation:** Alt+`=`, `+`, `-`, `[` and `]`.

The source is [`default.kdl` L8, L226-L245](https://github.com/zellij-org/zellij/blob/29fbeb1cf6c4aa3689989824ed49f5d521bd934a/zellij-utils/assets/keybinds/default.kdl#L226-L245). Binding both `Alt p` and `Alt Shift p` shows Zellij tells them apart. Keys it does not bind go to the pane as the raw bytes, or are re-encoded when the host and pane disagree about the kitty protocol ([`terminal_pane.rs` L1814-L1918](https://github.com/zellij-org/zellij/blob/29fbeb1cf6c4aa3689989824ed49f5d521bd934a/zellij-server/src/panes/terminal_pane.rs#L1814-L1918)). The re-encoding uses termwiz's xterm encoder, the WezTerm path above, so `ESC T` stays `ESC T`.

### How the TUI parses these (crossterm 0.29)

- **The basic cases.** `ESC c` is `Char('c')`+ALT. `ESC H` is `Char('H')`+ALT+SHIFT. `ESC 0x14` is `Char('t')`+ALT+CONTROL (crossterm's own tests, [`unix/parse.rs` L883-L915](https://github.com/crossterm-rs/crossterm/blob/0.29/src/event/sys/unix/parse.rs#L883-L915)).
- **ESC O and ESC [ are introducers.** `ESC O` is held for a third byte. `ESC O` + `A`–`D`, `H`, `F` or `P`–`S` becomes an arrow, Home, End or F1–F4, and any other third byte is a parse error that clears the buffer ([L44-L77](https://github.com/crossterm-rs/crossterm/blob/0.29/src/event/sys/unix/parse.rs#L44-L77)). So **`Alt+Shift+O` cannot be bound**: it either vanishes along with the next key, or turns into an arrow or function key. `ESC [` is CSI, but `[` is not a letter.
- **Other uppercase letters are safe.** `ESC P`, `ESC N` and `ESC X` (DCS, SS2 and SOS in output) fall through to the plain Alt branch, so they are safe for crossterm.
- **Case differs between encodings.** Under the kitty protocol crossterm gives `CSI 116;4u` as `Char('t')`+ALT+SHIFT, lower case ([L540-L562](https://github.com/crossterm-rs/crossterm/blob/0.29/src/event/sys/unix/parse.rs#L540-L562)), while legacy gives `Char('T')`+ALT+SHIFT. Windows gives `Char('T')`. The TUI's key matcher must fold case when SHIFT is set.
- **Escape timing.** `Alt+<letter>` in legacy encoding depends on ESC and the letter arriving together. crossterm treats a lone ESC as Escape only when no more input is ready (L35-L41). Over ssh or mosh a split read can turn Alt+t into Esc, t. tmux's `escape-time` has the same trade-off.

## The kitty keyboard protocol

With the disambiguate flag (`0b1`) the host reports Alt+key, Ctrl+Alt+key and Shift+Alt+key as `CSI code ; mods u` ([`keyboard-protocol.rst` L342-L375](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/docs/keyboard-protocol.rst#L342-L375)). The key code is always the un-shifted key; shift goes in the modifiers ([L150-L158](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/docs/keyboard-protocol.rst#L150-L158)). The modifier field is 1 + bits, with shift 1, alt 2 and ctrl 4 ([L186-L205](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/docs/keyboard-protocol.rst#L186-L205)):

| Key | Sequence |
|---|---|
| Alt+t | `CSI 116;3u` |
| Alt+Shift+T | `CSI 116;4u` |
| Ctrl+Alt+t | `CSI 116;7u` |
| Ctrl+Alt+Shift+T | `CSI 116;8u` |

All four are distinct, and none collides with Tab, Enter or Escape. Two limits remain:

- **macOS Option still composes.** If the OS consumes Option to make a character, the host gets "text input" with no modifiers: `alt+a -> CSI 0;;229u` for å ([L244-L262](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/docs/keyboard-protocol.rst#L244-L262)). With flag 1 alone, text keys are sent as plain text. The macOS Option-as-Alt setting is needed with the protocol too.
- **Windows AltGr stays a layer.** Windows Terminal: "In the context of KKP, AltGr acts more like a keyboard 'layer' toggle" ([`terminalInput.cpp` L1433](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/terminal/input/terminalInput.cpp#L1433)). A Ctrl+Alt key that makes a character is still sent as that character.

Hosts that answer the protocol are listed in the terminals note: kitty, Alacritty, foot, Ghostty, iTerm2, Windows Terminal 1.25+, and WezTerm and xterm.js only when their opt-in setting is on. Konsole now also supports it (above).

## Browsers and xterm.js

### What xterm.js sends

**Windows and Linux, or `macOptionIsMeta: true`.**

- **Alt and Alt+Shift.** Alt+A–Z sends `ESC` + the lower-case letter, upper-cased when Shift is held. `Alt+t` is `ESC t` and `Alt+Shift+T` is `ESC T` ([`Keyboard.ts` L333-L347](https://github.com/xtermjs/xterm.js/blob/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b/src/common/input/Keyboard.ts#L333-L347)).
- **Ctrl+Alt in that branch.** The same branch sends `ESC` + the C0 code when Ctrl is also held.
- **Windows overrides it.** `_isThirdLevelShift` is true for Ctrl+Alt (or AltGraph) on Windows, and for Option without Ctrl/Meta on macOS when `macOptionIsMeta` is false ([`CoreBrowserTerminal.ts` L947-L958](https://github.com/xtermjs/xterm.js/blob/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b/src/browser/CoreBrowserTerminal.ts#L947-L958)). When it is true, `keydown` returns before sending anything ([L894-L896](https://github.com/xtermjs/xterm.js/blob/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b/src/browser/CoreBrowserTerminal.ts#L894-L896)). `keypress` then sends only a produced character ([L1012-L1022](https://github.com/xtermjs/xterm.js/blob/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b/src/browser/CoreBrowserTerminal.ts#L1012-L1022)).
- **So on Windows, `Ctrl+Alt+<letter>` never reaches the TUI from xterm.js.** It is the AltGr character, or nothing. The check runs before the kitty encoder too.
- **Linux Ctrl+Alt.** On Linux, Ctrl+Alt+t is `ESC 0x14`.

**macOS with `macOptionIsMeta: false` (the default).** Option+letter is not encoded as Alt. The browser's composed character is typed: `Option+t` gives `†` and `Option+Shift+T` gives `ˇ` on a US layout. Dead keys such as Option+E start a composition. The web monitor can set `macOptionIsMeta: true` and get `ESC T`, at the cost of Option-typed characters.

**Kitty protocol.** xterm.js's kitty support is off by default (`vtExtensions.kittyKeyboard`, [`xterm.d.ts` L465-L474](https://github.com/xtermjs/xterm.js/blob/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b/typings/xterm.d.ts#L465-L474)). When the web monitor turns it on it uses the same modifier mapping, but the Windows Ctrl+Alt rule still applies.

### Browser bindings on Alt+Shift+letter

**Chromium, Windows and Linux.** These are all browser accelerators, not reserved keys. xterm.js calls `preventDefault()` on any Alt key it encodes ([`CoreBrowserTerminal.ts` L935-L939](https://github.com/xtermjs/xterm.js/blob/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b/src/browser/CoreBrowserTerminal.ts#L935-L939)), so they reach the terminal while it has focus.

| Key | Command | Source |
|---|---|---|
| Alt+Shift+A | focus inactive popup (accessibility) | [L178-L179](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#178) |
| Alt+Shift+B | focus bookmarks | [L141](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#141) |
| Alt+Shift+C | add new tab to group | [L318](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#318) |
| Alt+Shift+D | duplicate tab | [L142](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#142) |
| Alt+Shift+I | feedback (Google Chrome builds only) | [L126-L128](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#126) |
| Alt+Shift+N | new split tab | [L254](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#254) |
| Alt+Shift+P | create new tab group | [L319](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#319) |
| Alt+Shift+R | reading mode | [L180-L181](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#180) |
| Alt+Shift+T | focus toolbar | [L146](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#146) |
| Alt+Shift+W, X, Z | close tab group; next and previous tab group | [L320-L322](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#320) |

Chromium's only Ctrl+Alt+letter binding is Ctrl+Alt+N (new split tab, [L232](https://chromium.googlesource.com/chromium/src/+/bdcf71ff7fd91d32e06de0f059a2eba58fd9fcee/chrome/browser/ui/accelerator_table.cc#232)).

**Firefox, Windows and Linux.**

- **Page accesskeys use Alt+Shift+letter** (`ui.key.contentAccess = 5`, above). These fire only for elements with an `accesskey` attribute, which the web monitor page need not have.
- **Ctrl+Alt+letter:** Ctrl+Alt+X (AI chatbot sidebar), Ctrl+Alt+U (open tabs sidebar), Ctrl+Alt+Z (toggle sidebar), and on Linux Ctrl+Alt+R (reader mode) ([`browser-sets.inc.xhtml` L256-L331](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/base/content/browser-sets.inc.xhtml#L256-L331), letters in [`browserSets.ftl` L110-L135](https://github.com/mozilla-firefox/firefox/blob/7de980e71adb1c292815c0c307fe6d58903f5698/browser/locales/en-US/browser/browserSets.ftl#L110-L135)). On Windows these share the AltGr chord.

**Safari and macOS browsers.** Browser shortcuts use Cmd, and Option+Shift+letter types a character (above). With `macOptionIsMeta: false` they are not Alt keys. With it true they encode as `ESC` + letter. No Safari binding on Option+Shift+letter was found, but Safari is closed source.

## The table

Each cell answers: does the combination reach the TUI as its own key with the host's default settings?

- **distinct:** yes.
- **needs setting:** only after a user or TUI setting; the cell says which.
- **not distinct:** it arrives as another key.
- **swallowed:** nothing, or a character, arrives.
- **host-bound:** the host takes some letters by default, which are listed.

| Host | Alt+letter | Alt+Shift+letter | Ctrl+Alt+letter |
|---|---|---|---|
| xterm, UTF-8 locale | **not distinct** (plain letter); TUI can fix with `CSI ?1036h` | **not distinct**; same fix | **not distinct** (Ctrl+letter); same fix, then legacy C0 aliases |
| VTE / GNOME Terminal | distinct | distinct | distinct except C0 aliases (I, M, H, [) |
| Konsole | distinct | distinct | distinct except C0 aliases; host-bound N, M, S, U, H, G |
| kitty (legacy) | distinct | distinct | distinct except C0 aliases |
| WezTerm (Linux, Windows) | distinct | distinct | distinct except C0 aliases |
| Ghostty (Linux) | distinct | distinct | distinct except C0 aliases |
| Alacritty (Linux, Windows) | distinct | distinct | distinct except C0 aliases; Windows AltGr letters type characters |
| foot | distinct | distinct | distinct except C0 aliases |
| Windows Terminal + ConPTY | distinct | distinct (Left Alt+Shift may also switch input language; unverified) | **layout-dependent**: AltGr letters type characters; others distinct |
| conhost | distinct | distinct (same language caveat) | layout-dependent (same as above) |
| macOS Terminal.app | **needs setting** ("Use Option as Meta key") | needs setting; encoding unverified | needs setting |
| iTerm2 | **needs setting** (Option "Esc+") | needs setting, then distinct | needs setting |
| kitty, Alacritty (macOS) | **needs setting** (`macos_option_as_alt`, `option_as_alt`) | needs setting, then distinct | needs setting |
| WezTerm (macOS) | distinct with left Option; right Option composes | distinct with left Option | distinct with left Option |
| Ghostty (macOS) | distinct on US layouts, needs setting on others | same | same |
| tmux (passthrough) | distinct (as the outer terminal sends it) | distinct | distinct except C0 aliases |
| Zellij default preset | **host-bound** f, n, i, o, h, j, k, l, p; others distinct | **host-bound** P; others distinct | distinct except C0 aliases |
| kitty protocol, flag 1 (any supporting host) | distinct (`CSI c;3u`) | distinct (`CSI c;4u`) | distinct (`CSI c;7u`), but Windows AltGr letters stay characters |
| xterm.js, Chrome/Edge/Firefox tab, Windows | distinct | distinct (Chromium binds A, B, C, D, I, N, P, R, T, W, X, Z, preventable; same language caveat) | **swallowed** (third-level shift: character or nothing) |
| xterm.js, Chrome/Edge/Firefox tab, Linux | distinct | distinct (same Chromium bindings, preventable) | distinct except C0 aliases; Firefox binds R, U, X, Z |
| xterm.js, any macOS browser, `macOptionIsMeta: false` | **swallowed** (Option character) | **swallowed** (Option character) | `ESC` + C0 (Option ignored with Ctrl), not tested |
| xterm.js, macOS, `macOptionIsMeta: true` | distinct | distinct | distinct except C0 aliases |
| Any legacy host, letter **O** | distinct | **not distinct**: crossterm reads `ESC O` as SS3 | n/a |

"C0 aliases": in legacy encoding `Ctrl+Alt+I` = `Alt+Tab`, `Ctrl+Alt+M` = `Alt+Enter`, `Ctrl+Alt+J` = `Alt+Ctrl+J` (LF), `Ctrl+Alt+H` = `ESC BS`, and `Ctrl+Alt+[` = `ESC ESC`. These are the same keys the keyboard spec already refuses for Ctrl+letter.

## Recommendation

**Accept `Alt+<letter>` and `Alt+Shift+<letter>` as user bindings. Do not accept `Ctrl+Alt+<letter>`.**

Alt+Shift+letter is as distinct as Alt+letter everywhere Alt works at all: ESC + upper case in legacy, modifier 4 under kitty. Where Alt+letter is lost, Alt+Shift+letter is lost the same way. Both are acceptable as user bindings with these conditions:

- **Ask xterm for ESC.** Send `CSI ? 1036 h` on start, and restore it on exit (DECRQM first, or `CSI ? 1036 l`), so xterm stops dropping Alt.
- **Refuse `Alt+Shift+O`,** because of the SS3 collision.
- **Fold case** when matching an event that has SHIFT, because kitty-protocol events are lower case and legacy ones upper case.
- **Warn on macOS.** On macOS the key bindings screen should say that Option must be set to act as Alt (Esc+/Meta) in the terminal, or that the web monitor needs its Option-as-Meta setting.
- **Reuse the browser warning.** List Zellij's and Chromium's Alt+Shift bindings in the existing "This key may not reach the web monitor" warning. Chromium's are preventable, so the warning is optional for them.

Ctrl+Alt+letter fails in the two places climon2 most cares about:

- **The planned web monitor on Windows never sends it,** because xterm.js treats it as AltGr.
- **Windows and AltGr layouts turn it into a character** for any key that has an AltGr character.
- **In legacy encoding it inherits every Ctrl+letter alias.**

Only kitty-protocol hosts on Linux and macOS deliver it cleanly. That is too narrow for a vocabulary that must mean the same thing in every host.

## Unverified

- **Windows input-language hotkey timing.** Whether Left Alt+Shift switches language on release only when no other key was pressed, and whether it ever eats the letter in `Alt+Shift+<letter>`. No Microsoft source was found; the inference rests on Firefox's Alt+Shift accesskey default and one Mozilla bug report.
- **Terminal.app.** The default of "Use Option as Meta key" (believed off), and whether Option+Shift+T then sends `ESC T`.
- **Konsole menu mnemonics.** Whether Konsole's visible menu bar takes Alt+F, Alt+E and the like before the terminal sees them. Not traced.
- **Distribution defaults.** Distribution-added desktop shortcuts (Ubuntu's Ctrl+Alt+T, KDE Plasma's global Ctrl+Alt+T for Konsole) were not traced.
- **Other escape-sequence parsers.** How tmux and Zellij parse `ESC O <letter>` and `ESC P` from the outer terminal was not traced. Only crossterm was read.
- **xterm.js on macOS with Ctrl+Option+letter.** It is reasoned from the code path (third-level shift excludes Ctrl), not run.
- **Firefox's Ctrl+Alt sidebar keys.** Whether a page can `preventDefault()` them was not traced.
- **The crossterm citations.** Line numbers were read from the published crossterm 0.29.0 crate and are assumed to match the `0.29` tag.
