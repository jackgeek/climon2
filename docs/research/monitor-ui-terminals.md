# Host terminal support for the TUI's colour and keyboard queries

Research for [Establish which keys and colour queries host terminals support](https://github.com/jackgeek/climon2/issues/606), part of [#604](https://github.com/jackgeek/climon2/issues/604). It checks the design on `feature/monitor-ui-redo` (`docs/tui/colours.md`, `docs/tui/keyboard.md`) against the terminals named in `docs/for-humans/guide/terminals.md` (Windows Terminal and the VS Code integrated terminal on Windows; xterm, kitty, WezTerm, Alacritty, foot, Ghostty, iTerm2, GNOME Terminal and other VTE terminals, macOS Terminal, tmux and GNU screen in its clipboard notes), plus Zellij and ConPTY.

Sources are each project's own source code and documentation, read on 2026-11-29 at these revisions (links below are pinned to them):

| Project | Revision | Version in tree |
|---|---|---|
| xterm | [`xterm-snapshots` 5c75ead](https://github.com/ThomasDickey/xterm-snapshots/tree/5c75ead9a75d4b2e666ca06fa94503b5766ed93f) | xterm-412 |
| kitty | [2beca99](https://github.com/kovidgoyal/kitty/tree/2beca99b026c080ed191a9f94f99cb8ed517f752) | 0.51.1 |
| WezTerm | [b65608c](https://github.com/wezterm/wezterm/tree/b65608c35ff43c8cc746945b48f1f6d96472e116) | main (last release 20240203) |
| Alacritty | [791efff](https://github.com/alacritty/alacritty/tree/791efff6d74c66bee390c259e322626ca93aadb6) | 0.18.0-dev; OSC parsing in `vte` 0.15.0 |
| foot | [7b91cd9](https://codeberg.org/dnkl/foot/src/commit/7b91cd92c30563be153f82769a9a6681bc554785) | 1.28.0 |
| Ghostty | [1d15433](https://github.com/ghostty-org/ghostty/tree/1d15433c6fc0618f4410b4df4fcf5882a0301675) | 1.4.1-dev |
| iTerm2 | [d47d140](https://github.com/gnachman/iTerm2/tree/d47d14052426f7a54fb5c159519f18a9ab1cf8b9) | master |
| VTE | [5a6bd39](https://gitlab.gnome.org/GNOME/vte/-/tree/5a6bd39cb5d514188cd8acc8f14ee7ceecdb67b6) | 0.85.0 |
| GNOME Terminal | [03f6508](https://gitlab.gnome.org/GNOME/gnome-terminal/-/tree/03f650862771da10f010121be8790955c8f857a1) | master |
| xterm.js | [196f7bc](https://github.com/xtermjs/xterm.js/tree/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b) | 6.0.0 + master |
| VS Code | [dc4c0b4](https://github.com/microsoft/vscode/tree/dc4c0b48029ff0f6fd59fce11880ea247846e74d) | main |
| Windows Terminal, ConPTY | [9a8127f](https://github.com/microsoft/terminal/tree/9a8127f201b7ef2c38e32280b9a72bf35db53d00) | 1.27 (main) |
| tmux | [c9f47ed](https://github.com/tmux/tmux/tree/c9f47ed13ec5ec60428b528281709353bd50724d) | next-3.9 |
| Zellij | [29fbeb1](https://github.com/zellij-org/zellij/tree/29fbeb1cf6c4aa3689989824ed49f5d521bd934a) | 0.47.0-dev (last release 0.46.1) |
| libxkbcommon | [15b2b4e](https://github.com/xkbcommon/libxkbcommon/tree/15b2b4e47a350712c0ebd120a100c95a7c17e04e) | master |

These are development heads. Where a behaviour is recent, the release that introduced it is given when a changelog or release note says so. macOS Terminal and GNU screen are closed or were not read; what is said about them rests on a third-party test survey and is marked. Nothing here was run on a real terminal. Open items are collected under [Unverified](#unverified).

## Summary

1. **Every terminal on the list answers OSC 10 and 11, and all whose source was read answer OSC 4.** Replies are `rgb:` with 4 hex digits per channel by default everywhere read (Ghostty and iTerm2 can be set to 2). The terminator is not reliably the query's: kitty, WezTerm, xterm.js, Windows Terminal and iTerm2 always reply with ST, macOS Terminal always with BEL (survey), the rest mirror the query. The design's "accept BEL or ST, 1 to 4 digits" rule covers all of them.
2. **Multiplexers answer or forward colour queries themselves, and can stay silent.** tmux answers OSC 10/11 from colours it queried from the outer terminal (3.4+) and forwards unset OSC 4 entries to the most recently active client (3.6+), with a 500 ms timeout per request; when it knows no colour it sends nothing. Zellij forwards OSC 4/10/11 to the host one query at a time, each closed by a primary DA barrier or a 500 ms timeout. GNU screen does not answer (survey).
3. **The kitty keyboard query `CSI ? u` is answered by kitty, Alacritty, foot, Ghostty, iTerm2, Windows Terminal (1.25+), Zellij, and by WezTerm and xterm.js only when their opt-in setting is on.** VS Code turns xterm.js's on by default on main. xterm, VTE terminals, tmux, macOS Terminal and GNU screen never answer: the query is silently ignored. Because silence is the normal "no" answer, the query must be followed by primary DA (`CSI c`), as the kitty spec prescribes.
4. **An answer does not prove the keys will arrive enhanced.** Zellij answers `CSI ? 0 u` even with the protocol disabled, then ignores the push; and it answers for itself, not for the terminal outside it. Re-query after pushing.
5. **In legacy encoding, Ctrl+<digit> is unusable.** Every terminal read follows the VT220 table: Ctrl+2 is NUL (Ctrl+Space), Ctrl+3 is ESC, Ctrl+4 is Ctrl+\\, Ctrl+5 is Ctrl+] (climon2's default prefix), Ctrl+6 is Ctrl+^, Ctrl+7 is Ctrl+\_, Ctrl+8 is DEL (Backspace), and Ctrl+1, Ctrl+9 and Ctrl+0 send the bare digit. Ctrl+0 is also font-reset in most terminals, and VS Code takes Ctrl+1 to Ctrl+8.
6. **Ctrl+Shift+<letter> is Ctrl+<letter> in legacy encoding**, except in kitty and Ghostty, which send `CSI u` for it even in legacy mode. kitty takes Ctrl+Shift+S itself (paste from selection).
7. **Ctrl+PageUp and Ctrl+PageDown are taken by the host in GNOME Terminal (and so most VTE-based terminals' defaults are worth checking), WezTerm, Ghostty on Linux and VS Code on Windows and Linux.** Ctrl+Home, Ctrl+End and Ctrl+arrows encode distinctly everywhere (`CSI 1 ; 5 H/F/A/B/C/D`), but macOS takes Ctrl+Up, Ctrl+Down, Ctrl+Left and Ctrl+Right for Mission Control and Spaces.
8. **Zellij's default key preset takes Ctrl+S and Ctrl+T** (scroll and tab modes), plus Ctrl+B, G, H, N, O, P and Q.

## Colour queries

### What each terminal replies

| Host | OSC 4 `?` | OSC 10/11 `?` | Reply body | Terminator | Source |
|---|---|---|---|---|---|
| xterm | Yes | Yes, unless `allowColorOps` is false (default true) | `rgb:rrrr/gggg/bbbb` | Mirrors the query | [`misc.c` ReportAnsiColorRequest](https://github.com/ThomasDickey/xterm-snapshots/blob/5c75ead9a75d4b2e666ca06fa94503b5766ed93f/misc.c#L2636-L2655), [ReportColorRequest](https://github.com/ThomasDickey/xterm-snapshots/blob/5c75ead9a75d4b2e666ca06fa94503b5766ed93f/misc.c#L3568-L3594), [`xterm.man` allowColorOps](https://github.com/ThomasDickey/xterm-snapshots/blob/5c75ead9a75d4b2e666ca06fa94503b5766ed93f/xterm.man#L2416-L2420) |
| kitty | Yes | Yes | `rgb:rrrr/gggg/bbbb` (8-bit value doubled) | Always ST | [`window.py` report_color](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/kitty/window.py#L1985-L1990), [`screen.c` OSC suffix](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/kitty/screen.c#L4205-L4214) |
| WezTerm | Yes | Yes | `rgb:rrrr/gggg/bbbb` | Always ST ("neovim doesn't like the BEL version") | [`performer.rs`](https://github.com/wezterm/wezterm/blob/b65608c35ff43c8cc746945b48f1f6d96472e116/term/src/terminalstate/performer.rs#L945-L1017), [`osc.rs`](https://github.com/wezterm/wezterm/blob/b65608c35ff43c8cc746945b48f1f6d96472e116/wezterm-escape-parser/src/osc.rs#L25-L32), [ST](https://github.com/wezterm/wezterm/blob/b65608c35ff43c8cc746945b48f1f6d96472e116/wezterm-escape-parser/src/osc.rs#L616-L617) |
| Alacritty | Yes | Yes | `rgb:rrrr/gggg/bbbb` | Mirrors the query | [`term/mod.rs` dynamic_color_sequence](https://github.com/alacritty/alacritty/blob/791efff6d74c66bee390c259e322626ca93aadb6/alacritty_terminal/src/term/mod.rs#L1675-L1690); `vte` 0.15.0 `ansi.rs` picks the terminator from `bell_terminated` (line 1330, read from the crate source) |
| foot | Yes | Yes | `rgb:rrrr/gggg/bbbb` | Mirrors the query | [`osc.c` OSC 4](https://codeberg.org/dnkl/foot/src/commit/7b91cd92c30563be153f82769a9a6681bc554785/osc.c#L1331-L1337), [OSC 10/11](https://codeberg.org/dnkl/foot/src/commit/7b91cd92c30563be153f82769a9a6681bc554785/osc.c#L1409-L1419) |
| Ghostty | Yes | Yes | `rgb:rrrr/gggg/bbbb`; `rgb:rr/gg/bb` with `osc-color-report-format = 8-bit` | Mirrors the query | [`stream_handler.zig`](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/termio/stream_handler.zig#L1780-L1830), [`Config.zig` default](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/config/Config.zig#L3052), [`osc.zig` Terminator](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/terminal/osc.zig#L315-L340) |
| iTerm2 | Yes | Yes | `rgb:rrrr/gggg/bbbb`; 2 digits if the advanced setting `oscColorReport16Bits` (default YES) is off | Always ST | [`VT100Output.m` reportColor](https://github.com/gnachman/iTerm2/blob/d47d14052426f7a54fb5c159519f18a9ab1cf8b9/sources/VT100/VT100Output.m#L1201-L1218), [`iTermAdvancedSettingsModel.m`](https://github.com/gnachman/iTerm2/blob/d47d14052426f7a54fb5c159519f18a9ab1cf8b9/sources/Settings/iTermAdvancedSettingsModel.m#L982) |
| VTE (GNOME Terminal, etc.) | Yes | Yes | `rgb:rrrr/gggg/bbbb` | Mirrors the query | [`vteseq.cc` set_color_index](https://gitlab.gnome.org/GNOME/vte/-/blob/5a6bd39cb5d514188cd8acc8f14ee7ceecdb67b6/src/vteseq.cc#L1605-L1626), [`vte.cc` reply](https://gitlab.gnome.org/GNOME/vte/-/blob/5a6bd39cb5d514188cd8acc8f14ee7ceecdb67b6/src/vte.cc#L4983-L4996) |
| xterm.js (VS Code) | Yes | Yes | `rgb:rrrr/gggg/bbbb` from the theme | Always ST | [`CoreBrowserTerminal.ts`](https://github.com/xtermjs/xterm.js/blob/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b/src/browser/CoreBrowserTerminal.ts#L225-L240), [`XParseColor.ts`](https://github.com/xtermjs/xterm.js/blob/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b/src/common/input/XParseColor.ts#L75-L80) |
| Windows Terminal | Yes | Yes | `rgb:rrrr/gggg/bbbb` | Always ST (C1 ST if the app turned on 8-bit responses) | [`adaptDispatch.cpp` OSC 4](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/terminal/adapter/adaptDispatch.cpp#L3334-L3342), [OSC 10/11](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/terminal/adapter/adaptDispatch.cpp#L3420), [_ReturnOscResponse](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/terminal/adapter/adaptDispatch.cpp#L4875-L4880) |
| macOS Terminal | Not established | Yes (survey) | Not established | Always BEL (survey) | [terminal-colorsaurus survey](https://github.com/bash/terminal-colorsaurus/blob/main/doc/terminal-survey.md), third-party, tested Terminal 2.13 |
| GNU screen | Not established | No (survey) | | | Same survey |

The survey also records OSC 10/11 and DA1 working in kitty, foot, Alacritty, WezTerm, Ghostty, iTerm2, VS Code, xterm and Zellij at older releases, which agrees with the source reading.

### Multiplexers and ConPTY

**tmux** never passes a pane's output straight to the outer terminal; it parses it and answers queries itself.

- OSC 10 and 11 are answered from the pane's or window's style if set, otherwise from the colours tmux learned by sending `OSC 10;?` and `OSC 11;?` to each client terminal at attach ([`tty.c`](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/tty.c#L489), [`input_osc_10`](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input.c#L3466-L3485), [`input_osc_11`](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input.c#L3517-L3527), [`window_pane_get_bg`](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/window.c#L2841-L2855)). Added in 3.4 ([CHANGES](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/CHANGES#L996-L998)).
- OSC 4 is answered from the pane's palette if the entry was set; otherwise tmux sends `OSC 4;N;? ST` to the most recently active attached client and relays its reply ([`input_osc_4`](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input.c#L3268-L3299), [`input_add_request`](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input.c#L4047-L4090)). Forwarding was added in 3.6 ([CHANGES](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/CHANGES#L657-L660)); 3.3 answered only from tmux's own palette ([CHANGES](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/CHANGES#L1113)).
- Forwarded requests time out after 500 ms ([`INPUT_REQUEST_TIMEOUT`](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input.c#L76), reduced to that in 3.7 per [CHANGES](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/CHANGES#L515-L516)).
- When the colour is unknown (`-1`), tmux sends no reply at all ([`input_osc_colour_reply`](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input.c#L3238-L3264)). This happens when the outer terminal never answered tmux's own query.
- Reply format is always `rgb:rrrr/gggg/bbbb`, terminator mirrors the query (same function).
- **Order is preserved.** While a forwarded request is pending, later replies (including primary DA) are queued behind it ([`input_reply`](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input.c#L1240-L1257), [DA1 uses it](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input.c#L1661)), so a DA1 sentinel still marks the end of the colour replies.
- Passthrough (`DCS tmux; … ST`) needs `allow-passthrough` and would deliver the outer terminal's reply as tmux client input, not to the pane. It is not a usable route.

**Zellij** (at the head read) forwards OSC 4, 10 and 11 queries to the host terminal, unless the pane has a local colour override, in which case it answers that ([`grid.rs` OSC 4](https://github.com/zellij-org/zellij/blob/29fbeb1cf6c4aa3689989824ed49f5d521bd934a/zellij-server/src/panes/grid.rs#L5577-L5600), [OSC 10/11](https://github.com/zellij-org/zellij/blob/29fbeb1cf6c4aa3689989824ed49f5d521bd934a/zellij-server/src/panes/grid.rs#L5621-L5690), [`osc_color_reply_body`](https://github.com/zellij-org/zellij/blob/29fbeb1cf6c4aa3689989824ed49f5d521bd934a/zellij-server/src/panes/grid.rs#L1108-L1111)). Forwards go one at a time; each is closed by the host's primary DA reply or a 500 ms timeout, falling back to Zellij's cached copy ([`screen.rs`](https://github.com/zellij-org/zellij/blob/29fbeb1cf6c4aa3689989824ed49f5d521bd934a/zellij-server/src/screen.rs#L647), [`PendingForwardEntry`](https://github.com/zellij-org/zellij/blob/29fbeb1cf6c4aa3689989824ed49f5d521bd934a/zellij-server/src/screen.rs#L2258-L2277)). The forwarding module dates from PR [#5105](https://github.com/zellij-org/zellij/pull/5105), merged 2026-04-28, which "remove[d] STDIN cache to avoid stale color queries"; before it Zellij answered from colours cached at start-up. Terminator mirrors the query. Sixteen OSC 4 queries plus OSC 10 and 11 therefore cost eighteen serial host round-trips under Zellij.

**ConPTY** (Windows Terminal's own OpenConsole, and the `conpty.dll` VS Code now bundles) does not answer queries: "ConPTY should not respond to requests. That's the job of the terminal" ([`outputStream.cpp`](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/host/outputStream.cpp#L50-L65)). It forwards the program's VT output to the hosting terminal ([`_stream.cpp` WriteCharsVT](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/host/_stream.cpp#L400-L425)) and passes every OSC on its input side through to the program, whatever its input mode ([`InputStateMachineEngine.cpp` ActionOscDispatch](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/terminal/parser/InputStateMachineEngine.cpp#L579-L589)). It consumes only the first DA1 reply, which answers its own start-up DA1 ([same file](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/terminal/parser/InputStateMachineEngine.cpp#L483-L507)). VS Code's `terminal.integrated.windowsUseConptyDll` defaults to true on main and bundles conpty v1.25 ([`terminalConfiguration.ts`](https://github.com/microsoft/vscode/blob/dc4c0b48029ff0f6fd59fce11880ea247846e74d/src/vs/workbench/contrib/terminal/common/terminalConfiguration.ts#L496-L501)). The inbox conhost in older Windows builds was not read.

**climon2 itself**, if the monitor runs inside a climon2 session: the session engine ignores alacritty's `ColorRequest` events ([`engine.rs`](https://github.com/jackgeek/climon2/blob/main/crates/climon2-vt/src/engine.rs)) and strips `CSI ? u`, `CSI > 1 u` and `CSI < u` (`keyboard_protocol_negotiation_is_stripped` in `crates/climon2-vt/tests/live.rs`), so a nested monitor gets no colour or keyboard replies. It does get a DA1 reply.

## Kitty keyboard protocol

### The protocol, from the spec

From [`keyboard-protocol.rst`](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/docs/keyboard-protocol.rst):

- `CSI ? u` asks for the current flags; the reply is `CSI ? flags u`. `CSI > flags u` pushes, `CSI < n u` pops. Main and alternate screens keep separate stacks ([L312-L331](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/docs/keyboard-protocol.rst#L312-L331)). Push on entering the alternate screen and pop just before leaving it, if the program uses it ([quickstart L89-L97](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/docs/keyboard-protocol.rst#L89-L97)).
- **Detection:** send `CSI ? u` followed by primary DA; "If an answer for the device attributes is received without getting back an answer for the progressive enhancement the terminal does not support this protocol." To detect partial implementations, set the flags and query again ([L444-L458](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/docs/keyboard-protocol.rst#L444-L458)).
- **Flag 1 (disambiguate)** reports Esc, Alt+key, Ctrl+key, Ctrl+Alt+key and Shift+Alt+key as `CSI code ; mods u`, and keypad keys distinctly. Enter, Tab and Backspace keep their legacy bytes. Ctrl+C no longer produces SIGINT, since it arrives as `CSI 99 ; 5 u` ([L345-L372](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/docs/keyboard-protocol.rst#L345-L372)).
- The spec's own implementer list adds Alacritty, foot, Ghostty, iTerm2, Microsoft Terminal, WezTerm and xterm.js to kitty ([live page](https://sw.kovidgoyal.net/kitty/keyboard-protocol/)).

### Per host

| Host | Answers `CSI ? u` | Notes | Source |
|---|---|---|---|
| kitty | Yes | Originator; separate main/alt stacks | [`screen.c` report flags](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/kitty/screen.c#L4760-L4765) |
| Alacritty | Yes | Hard-wired on (`kitty_keyboard: true`) since 0.13.0 | [`ui_config.rs`](https://github.com/alacritty/alacritty/blob/791efff6d74c66bee390c259e322626ca93aadb6/alacritty/src/config/ui_config.rs#L126), [`term/mod.rs` report_keyboard_mode](https://github.com/alacritty/alacritty/blob/791efff6d74c66bee390c259e322626ca93aadb6/alacritty_terminal/src/term/mod.rs#L1275-L1285) |
| foot | Yes | | [`csi.c`](https://codeberg.org/dnkl/foot/src/commit/7b91cd92c30563be153f82769a9a6681bc554785/csi.c#L1628-L1632) |
| Ghostty | Yes | | [`stream_handler.zig` queryKittyKeyboard](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/termio/stream_handler.zig#L965-L975) |
| iTerm2 | Yes | Ignores set/push/pop in tmux integration mode | [`VT100Terminal.m`](https://github.com/gnachman/iTerm2/blob/d47d14052426f7a54fb5c159519f18a9ab1cf8b9/sources/VT100/VT100Terminal.m#L2695-L2758), [`VT100Output.m`](https://github.com/gnachman/iTerm2/blob/d47d14052426f7a54fb5c159519f18a9ab1cf8b9/sources/VT100/VT100Output.m#L937) |
| WezTerm | Only with `enable_kitty_keyboard = true` (default false) | Otherwise silent | [`config.rs`](https://github.com/wezterm/wezterm/blob/b65608c35ff43c8cc746945b48f1f6d96472e116/config/src/config.rs#L256-L259), [`performer.rs`](https://github.com/wezterm/wezterm/blob/b65608c35ff43c8cc746945b48f1f6d96472e116/term/src/terminalstate/performer.rs#L562-L572) |
| xterm.js | Only with `vtExtensions.kittyKeyboard` (default false) | | [`xterm.d.ts`](https://github.com/xtermjs/xterm.js/blob/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b/typings/xterm.d.ts#L465-L474), [`InputHandler.ts`](https://github.com/xtermjs/xterm.js/blob/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b/src/common/InputHandler.ts#L3579-L3586) |
| VS Code | Yes on main: `terminal.integrated.enableKittyKeyboardProtocol` defaults to true | Which VS Code release first shipped the true default was not established | [`terminalConfiguration.ts`](https://github.com/microsoft/vscode/blob/dc4c0b48029ff0f6fd59fce11880ea247846e74d/src/vs/workbench/contrib/terminal/common/terminalConfiguration.ts#L616-L622), [`xtermTerminal.ts`](https://github.com/microsoft/vscode/blob/dc4c0b48029ff0f6fd59fce11880ea247846e74d/src/vs/workbench/contrib/terminal/browser/xterm/xtermTerminal.ts#L283) |
| Windows Terminal | Yes, from 1.25 ([Preview 1.25 post](https://devblogs.microsoft.com/commandline/windows-terminal-preview-1-25-release/)); profile setting `compatibility.kittyKeyboardMode`, default true | When flags are set it sends kitty sequences instead of win32-input-mode | [`adaptDispatch.cpp`](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/terminal/adapter/adaptDispatch.cpp#L2086-L2110), [`MTSMSettings.h`](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/cascadia/TerminalSettingsModel/MTSMSettings.h#L120), [`terminalInput.cpp`](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/terminal/input/terminalInput.cpp#L225-L233) |
| ConPTY | Does not answer or act; passes the sequences on | See below | [`adaptDispatch.cpp`](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/terminal/adapter/adaptDispatch.cpp#L2086-L2110), [`VtIo.cpp`](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/host/VtIo.cpp#L125-L131) |
| Zellij | Always: `CSI ? 1 u` after a push, else `CSI ? 0 u` | Flag 1 only, no stack; `support_kitty_keyboard_protocol false` makes it ignore push but still answer `?0u` | [`grid.rs`](https://github.com/zellij-org/zellij/blob/29fbeb1cf6c4aa3689989824ed49f5d521bd934a/zellij-server/src/panes/grid.rs#L6372-L6411), [`options.rs`](https://github.com/zellij-org/zellij/blob/29fbeb1cf6c4aa3689989824ed49f5d521bd934a/zellij-utils/src/input/options.rs#L387-L392) |
| tmux | No | `CSI ? u` has no handler and is dropped; push and pop likewise | [`input.c` CSI table](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input.c#L1990-L2040) |
| xterm | No | Uses modifyOtherKeys instead (default 0) | [`xterm.man`](https://github.com/ThomasDickey/xterm-snapshots/blob/5c75ead9a75d4b2e666ca06fa94503b5766ed93f/xterm.man#L4701) |
| VTE | No | No kitty keyboard code in `src/` | VTE tree above (search) |
| macOS Terminal, GNU screen | No (not in the spec's implementer list; unverified) | | |

**Under tmux** the TUI gets no reply, so stays legacy. Ctrl+Shift+<letter> can reach a pane only through tmux's extended keys, which are off by default (`extended-keys` default `off`, [`options-table.c`](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/options-table.c#L480-L495)). With `extended-keys on`, tmux requests modifyOtherKeys mode 2 from the outer terminal and delivers modified keys to a pane only if the pane asked with `CSI > 4 ; 1 m` or `CSI > 4 ; 2 m` (format default `xterm`, `CSI 27 ; mod ; key ~`) ([`input.c` MODSET](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input.c#L1603-L1627), [`input-keys.c`](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input-keys.c#L686-L705), [CHANGES 3.5](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/CHANGES#L847-L851)). iTerm2's comments say a tmux "that supports the protocol … answers CSI ? u"; no such tmux exists at the head read.

**Under Zellij** the answer comes from Zellij, not the host. Zellij requests the protocol from the host only "if the host terminal supports it" (options doc), so on a legacy host Zellij still answers `?1u` after a push while Ctrl+Shift+S keeps arriving as 0x13 (inferred from the code; not run).

**Under ConPTY** (Windows Terminal), `CSI ? u` and `CSI > 1 u` written by the TUI pass through ConPTY to Windows Terminal, which answers and switches to kitty encoding (its kitty mode overrides the win32-input-mode ConPTY asked for). The `CSI ? 1 u` reply and the `CSI … u` key reports come back through ConPTY's input parser, whose default case passes unknown CSI through to a program with VT input enabled ([`ActionCsiDispatch`](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/terminal/parser/InputStateMachineEngine.cpp#L377-L552)). ConPTY's own key translation has the protocol force-disabled for now (GH#19847 TODO in [`VtIo.cpp`](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/host/VtIo.cpp#L125-L131)). This path was read, not run.

## Legacy key encoding

`CSI` is `ESC [`. "Legacy" means no kitty flags pushed and no modifyOtherKeys.

### Ctrl+<letter>, Ctrl+Shift+<letter>

Ctrl+<letter> is the C0 byte `letter & 0x1f` everywhere: Ctrl+R 0x12, Ctrl+S 0x13, Ctrl+T 0x14, Ctrl+Y 0x19 ([kitty ctrl table](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/docs/keyboard-protocol.rst#L675-L710)).

Ctrl+Shift+<letter> is the same byte as Ctrl+<letter> in xterm and every xkbcommon-based terminal ([`XkbToControl`](https://github.com/xkbcommon/libxkbcommon/blob/15b2b4e47a350712c0ebd120a100c95a7c17e04e/src/state.c#L2752-L2794)), VTE, Alacritty, foot, WezTerm, iTerm2, Windows Terminal ([`_makeCtrlChar`](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/terminal/input/terminalInput.cpp#L511-L534)) and tmux ([`input_key_vt10x`](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input-keys.c#L480-L532)). Exceptions:

- **kitty** and **Ghostty** send `CSI 115 ; 6 u` for Ctrl+Shift+S even in legacy mode ([spec example table](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/docs/keyboard-protocol.rst#L551-L586); Ghostty's [`ctrlSeq`](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/input/key_encode.zig#L708-L790) says "This only matches Kitty in behavior").
- **xterm.js** has no Ctrl+Shift+<letter> mapping in its legacy encoder ([`Keyboard.ts`](https://github.com/xtermjs/xterm.js/blob/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b/src/common/input/Keyboard.ts#L312-L333) only handles Ctrl without Shift) and leaves the key to the browser's keypress path; what reaches the program was not established.

Flow control is not a concern for Ctrl+S: raw mode clears `IXON`, and on Windows the TUI reads its console directly.

### Ctrl+<digit>

All sources read agree on the VT220-derived table (xkbcommon's comment cites [VT220 Table 3-5](https://vt100.net/docs/vt220-rm/chapter3.html#T3-5)):

| Key | Byte | Same as |
|---|---|---|
| Ctrl+1 | `1` | Typing 1 |
| Ctrl+2 | 0x00 | Ctrl+Space, Ctrl+@ |
| Ctrl+3 | 0x1b | Escape, Ctrl+[ |
| Ctrl+4 | 0x1c | Ctrl+\\ |
| Ctrl+5 | 0x1d | Ctrl+] (climon2's default prefix) |
| Ctrl+6 | 0x1e | Ctrl+^ |
| Ctrl+7 | 0x1f | Ctrl+\_, Ctrl+/ |
| Ctrl+8 | 0x7f | Backspace |
| Ctrl+9 | `9` | Typing 9 |
| Ctrl+0 | `0` | Typing 0 |

Sources: [xkbcommon](https://github.com/xkbcommon/libxkbcommon/blob/15b2b4e47a350712c0ebd120a100c95a7c17e04e/src/state.c#L2780-L2794) (xterm, Alacritty, foot and other X11/Wayland terminals get their text from it or from libX11's identical `XKBBind.c`), [VTE `keymap.cc`](https://gitlab.gnome.org/GNOME/vte/-/blob/5a6bd39cb5d514188cd8acc8f14ee7ceecdb67b6/src/keymap.cc#L156-L183), [kitty](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/docs/keyboard-protocol.rst#L675-L709), [Ghostty](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/input/key_encode.zig#L800-L812), [iTerm2](https://github.com/gnachman/iTerm2/blob/d47d14052426f7a54fb5c159519f18a9ab1cf8b9/sources/Keyboard/iTermStandardKeyMapper.m#L123-L157), [Windows Terminal](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/terminal/input/terminalInput.cpp#L511-L534), [tmux](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input-keys.c#L485-L532).

Deviations: **foot** sends `CSI 27 ; 5 ; 49 ~` (and so on) for Ctrl+1, Ctrl+9 and Ctrl+0, because it encodes any Ctrl key that yields no control character that way ([`input.c`](https://codeberg.org/dnkl/foot/src/commit/7b91cd92c30563be153f82769a9a6681bc554785/input.c#L1071-L1145)). **xterm.js** maps Ctrl+3 to Ctrl+8 but not Ctrl+1, Ctrl+2, Ctrl+9 or Ctrl+0 ([`Keyboard.ts`](https://github.com/xtermjs/xterm.js/blob/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b/src/common/input/Keyboard.ts#L312-L325)); those fall to the browser.

Hosts also take digits for themselves: Ctrl+0 resets the font in Alacritty ([`bindings.rs`](https://github.com/alacritty/alacritty/blob/791efff6d74c66bee390c259e322626ca93aadb6/alacritty/src/config/bindings.rs#L555)), foot ([`foot.ini`](https://codeberg.org/dnkl/foot/src/commit/7b91cd92c30563be153f82769a9a6681bc554785/foot.ini#L213)), WezTerm ([default keys](https://github.com/wezterm/wezterm/blob/b65608c35ff43c8cc746945b48f1f6d96472e116/docs/config/default-keys.md#L33)), Ghostty ([`Config.zig`](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/config/Config.zig#L6765)), GNOME Terminal ([gschema](https://gitlab.gnome.org/GNOME/gnome-terminal/-/blob/03f650862771da10f010121be8790955c8f857a1/src/org.gnome.Terminal.gschema.xml#L639-L640)) and Windows Terminal ([`defaults.json`](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/cascadia/TerminalSettingsModel/defaults.json#L778)). VS Code on Windows and Linux binds Ctrl+1 to Ctrl+8 to editor groups ([default keybindings](https://code.visualstudio.com/docs/reference/default-keybindings)) and keeps them from the terminal (`focusFirstEditorGroup` etc. in [`DEFAULT_COMMANDS_TO_SKIP_SHELL`](https://github.com/microsoft/vscode/blob/dc4c0b48029ff0f6fd59fce11880ea247846e74d/src/vs/workbench/contrib/terminal/common/terminal.ts#L508-L660)).

### Ctrl+PageUp/PageDown, Ctrl+Home/End, Ctrl+arrows

Encoding is uniform: Ctrl+PageUp `CSI 5 ; 5 ~`, Ctrl+PageDown `CSI 6 ; 5 ~`, Ctrl+Home `CSI 1 ; 5 H`, Ctrl+End `CSI 1 ; 5 F`, Ctrl+Up/Down/Right/Left `CSI 1 ; 5 A/B/C/D` (xterm with its default `modifyCursorKeys`/`modifyFunctionKeys` of 2, [`xterm.man`](https://github.com/ThomasDickey/xterm-snapshots/blob/5c75ead9a75d4b2e666ca06fa94503b5766ed93f/xterm.man#L4580-L4608); [kitty legacy functional keys](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/docs/keyboard-protocol.rst#L472-L523); [xterm.js](https://github.com/xtermjs/xterm.js/blob/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b/src/common/input/Keyboard.ts#L187-L225); tmux re-encodes them for panes in the same form, [`input-keys.c`](https://github.com/tmux/tmux/blob/c9f47ed13ec5ec60428b528281709353bd50724d/input-keys.c#L286-L316)). They are not ambiguous with any other key.

The problem is hosts that keep them:

| Host | Keeps | Source |
|---|---|---|
| GNOME Terminal | Ctrl+PageUp/PageDown (previous/next tab), Ctrl+Shift+PageUp/PageDown (move tab) | [gschema](https://gitlab.gnome.org/GNOME/gnome-terminal/-/blob/03f650862771da10f010121be8790955c8f857a1/src/org.gnome.Terminal.gschema.xml#L451-L464) |
| WezTerm | Ctrl+PageUp/PageDown (tabs), Ctrl+Shift+arrows (panes) | [default keys](https://github.com/wezterm/wezterm/blob/b65608c35ff43c8cc746945b48f1f6d96472e116/docs/config/default-keys.md#L58-L88) |
| Ghostty (not macOS) | Ctrl+PageUp/PageDown and Ctrl+Shift+Left/Right (tabs), marked `performable`, so only when the action can run | [`Config.zig`](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/config/Config.zig#L6880-L6904), [`Binding.zig` performable](https://github.com/ghostty-org/ghostty/blob/1d15433c6fc0618f4410b4df4fcf5882a0301675/src/input/Binding.zig#L44-L48) |
| VS Code (Windows, Linux) | Ctrl+PageUp/PageDown (previous/next editor), kept from the terminal | [`editorActions.ts`](https://github.com/microsoft/vscode/blob/dc4c0b48029ff0f6fd59fce11880ea247846e74d/src/vs/workbench/browser/parts/editor/editorActions.ts#L1282-L1333), [skip-shell list](https://github.com/microsoft/vscode/blob/dc4c0b48029ff0f6fd59fce11880ea247846e74d/src/vs/workbench/contrib/terminal/common/terminal.ts#L630-L631) |
| kitty | Ctrl+Shift+PageUp/PageDown (scroll); Ctrl+PageUp/PageDown free | [`definition.py`](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/kitty/options/definition.py#L4100-L4110) |
| Windows Terminal | Ctrl+Shift+PageUp/PageDown/Home/End/Up/Down (scroll); Ctrl alone free | [`defaults.json`](https://github.com/microsoft/terminal/blob/9a8127f201b7ef2c38e32280b9a72bf35db53d00/src/cascadia/TerminalSettingsModel/defaults.json#L765-L770) |
| macOS (system) | Ctrl+Up (Mission Control), Ctrl+Down (app windows), Ctrl+Left/Right (move between Spaces) | [Mac keyboard shortcuts](https://support.apple.com/en-us/102650), [VoiceOver guide](https://support.apple.com/guide/voiceover/vo36655/mac) |

### Other default keys the hosts take

- **kitty:** Ctrl+Shift+S is `paste_from_selection` ([`definition.py`](https://github.com/kovidgoyal/kitty/blob/2beca99b026c080ed191a9f94f99cb8ed517f752/kitty/options/definition.py#L4030)), and Ctrl+Shift+1 to 9 select windows (L4314 onward).
- **Zellij default preset:** Ctrl+S (Scroll mode), Ctrl+T (Tab mode), Ctrl+P, Ctrl+N, Ctrl+O, Ctrl+H, Ctrl+B, Ctrl+G and Ctrl+Q ([`keybinds/default.kdl`](https://github.com/zellij-org/zellij/blob/29fbeb1cf6c4aa3689989824ed49f5d521bd934a/zellij-utils/assets/keybinds/default.kdl#L226-L265)). The `unlock-first` preset frees them behind Ctrl+G.
- **tmux:** nothing beyond its prefix (Ctrl+B).
- Ctrl+S, Ctrl+Shift+S, Ctrl+T, Ctrl+R and Ctrl+Y are not in VS Code's skip-shell list, so they reach the terminal; none are bound by default in Windows Terminal, Alacritty, foot, WezTerm or GNOME Terminal (sources above).

## Implications for the design

**Unsafe in legacy mode, as defaults or vocabulary:**

- `Ctrl+Shift+S` (`sessions.large`) is Ctrl+S on every legacy host and is kitty's own key. The design already pairs it with prefix `s`; it should be treated as "kitty protocol only" and its warning shown on xterm, VTE terminals, macOS Terminal, tmux, GNU screen and WezTerm with defaults.
- `Ctrl+PageUp` / `Ctrl+PageDown` (`sessions.next` / `sessions.previous`) encode fine but never arrive in GNOME Terminal, WezTerm, Ghostty on Linux or VS Code on Windows and Linux. These commands need a second default key that those hosts pass through. Rule 1 ("every default works in legacy encoding") should be widened to "every default reaches the TUI on the supported hosts".
- `Ctrl+S` and `Ctrl+T` are taken by Zellij's default preset. Nothing can be done from inside; the palette and prefix keys remain the fallback.
- `Ctrl+<digit>` should be removed from the legacy vocabulary, or allowed only as a kitty-protocol key. Ctrl+1, 9 and 0 are plain digits; Ctrl+2 to Ctrl+8 duplicate Ctrl+Space, Escape, Ctrl+\\ (unbindable), Ctrl+] (the prefix), Ctrl+^, Ctrl+\_ and Backspace. Remap recording ("press the key") would already store the legacy meaning, but a settings file naming `Ctrl+5` would silently bind the prefix byte, and `Ctrl+3`/`Ctrl+4`/`Ctrl+8` the refused keys. Validation should refuse or rewrite them with the reason ("Ctrl+5 is sent as Ctrl+]").
- `Ctrl+Up/Down/Left/Right` are fine on Linux and Windows hosts but taken by macOS by default; avoid them as defaults.
- `Ctrl+Home` and `Ctrl+End` are safe everywhere read.

**Query timing and fallback:**

1. Send all queries in one write: the 16 OSC 4, OSC 10, OSC 11, `CSI ? u`, then primary DA `CSI c` last. Every host here answers DA1 (ConPTY passes through all but its own first one; tmux queues DA1 behind forwarded colour requests).
2. Treat the DA1 reply as "all answers are in" for `CSI ? u`: no `CSI ? flags u` before it means legacy. For colours, a missing reply before DA1 means unknown.
3. Keep a hard deadline for hosts that answer nothing. The multiplexers use 500 ms per forwarded request; Zellij serialises eighteen of them. A single overall cap of about 1 s for the keyboard decision, and not blocking the first frame on colours at all, fits both: draw with ANSI colours at once and enable RGB transitions when the values arrive.
4. Recognise and swallow late or unsolicited replies for the life of the TUI: OSC 4/10/11 replies ending in BEL or ST, and `CSI ? digits u`. Otherwise a late reply becomes keystrokes sent to the session (ESC ] looks like Alt+]).
5. After pushing `CSI > 1 u`, query `CSI ? u` again and use enhanced decoding only if it reports flag 1. That catches Zellij with the protocol disabled and partial implementations. It cannot catch a multiplexer that claims support on a legacy host, so the decoder must always accept legacy bytes too.
6. Push after switching to the alternate screen and pop before leaving it, since main and alternate screens keep separate stacks (kitty, Windows Terminal, xterm.js).
7. Parse 1 to 4 hex digits per channel and either terminator, as designed; Ghostty and iTerm2 can be configured to 2 digits.
8. A possible extra path for tmux and xterm users is modifyOtherKeys (`CSI > 4 ; 2 m`), which xterm, foot, WezTerm, Ghostty and tmux (with `extended-keys on`) honour. It has no reliable reply to detect, so it would only be an opt-in setting.

## Unverified

- macOS Terminal: OSC 4 support, and whether it answers `CSI ? u` (assumed not). The BEL terminator and OSC 10/11 support come only from the colorsaurus survey.
- GNU screen: colour and DA1 behaviour beyond the survey's "unsupported".
- Inbox conhost/ConPTY on Windows builds before the passthrough rewrite (used by VS Code only if `windowsUseConptyDll` is false, and by other hosts): not read.
- Which VS Code release first defaulted `enableKittyKeyboardProtocol` to true; which Windows Terminal stable release first shipped kitty support (1.25 preview announced 2026-03-05).
- Which Zellij release first shipped OSC forwarding (PR #5105 merged 2026-04-28; 0.44.2 was released 2026-05-05). Whether Zellij answers a pane's own DA1 before its in-flight forwards finish, which would let DA1 overtake colour replies.
- Whether Zellij on a legacy host answers `CSI ? 1 u` after a push (inferred from `grid.rs`, not run).
- What xterm.js sends for Ctrl+Shift+<letter> and for Ctrl+1, 2, 9 and 0 in legacy mode (left to the browser).
- Whether GNOME Terminal's Ctrl+PageUp/PageDown pass through when there is only one tab, and whether Ghostty's `performable` tab keys do (likely yes for Ghostty).
- iTerm2 and macOS Terminal default handling of Ctrl+PageUp/PageDown.
