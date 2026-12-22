# Terminal look probes: what Windows Terminal and the VS Code terminal give the new look

Facts for
[Probe what Windows Terminal and the VS Code terminal give the new look (#1471)](https://github.com/jackgeek/climon2/issues/1471),
part of [the TUI's new look (#1455)](https://github.com/jackgeek/climon2/issues/1455).
They decide what [#1509](https://github.com/jackgeek/climon2/issues/1509)
asserts on Windows, and which limits the Windows pages state.

**Status: the probe is written and has not run on Windows.** The session
that wrote it ran on Linux, with no Windows machine, no PowerShell and no
GUI terminal. Every "Expected" below was read in the hosts' source at the
commits named under [Sources](#sources), and none of it was run. "Shown on
Linux" is what the probe recorded in tmux and in xterm.js's headless build
on Linux: it proves the probe works and shows those programs, and it is not
evidence about Windows. [The handoff](../agents/windows-terminal-look-handoff.md)
says how to run the probe on the owner's Windows 11 VM.

The probe program is `probes/terminal-look`, a crate outside the workspace
that is never built by the workspace's jobs and never shipped. It builds on
Windows, Linux and macOS. `probe ... <step>...` runs inside the terminal
being measured: it writes what the new look writes and records what the
host sends back, one JSON object per line. `scripts/look.ps1` runs every
step in the terminal it is started in, and starts `scripts/sampler.ps1`
beside it, which takes pictures of the window, reads its title and the
clipboard, and clicks and drags in it. `probe scan` reads the pictures.

## The facts

| Fact | Windows Terminal: expected | VS Code: expected | Measured on Windows |
| --- | --- | --- | --- |
| 1. OSC 10, 11 and 4 are answered | Yes, through ConPTY | Yes, through ConPTY | No |
| 2. 24-bit colour is drawn exactly (the brightened highlight, `fill`, the gray line, the backdrop) | Yes | Backgrounds and block glyphs yes; **text** foregrounds no where contrast is under 4.5 | No |
| 3. A title stack for `CSI 22 ; 0 t` and `CSI 23 ; 0 t` | **No**: both are ignored | **No**: both are ignored | No |
| 4. `🔗` in an OSC 2 title is shown | Yes, in the tab and the window title | The title is **not shown** by default | No |
| 5. SGR mouse reports carry Alt and Shift | Alt yes; Shift never | Alt yes; Shift never | No |
| 6. A right-click reaches the monitor while it takes the mouse | Yes, and the host does nothing else | Yes, **and VS Code also pastes the clipboard** | No |
| 7. The host's own Shift-drag selection over a program that takes the mouse | Yes | Yes | No |
| 8. An OSC 52 copy of 64 KiB arrives whole | Yes, if the pane has the focus | Yes | No |
| 9. Half and eighth blocks tile in the default font | Yes: the host draws them itself | Yes, with the default GPU renderer | No |

Each row is detailed below. The ones in bold change what the specification
promises on that host, so they are listed again under
[What needs the owner](#what-needs-the-owner).

## Environment

Not recorded yet. `scripts/environment.ps1` writes
`results/environment.json`: the Windows build, the display scaling, the
Windows Terminal and VS Code versions, and only those host settings that
change these facts (for example `builtinGlyphs`,
`terminal.integrated.minimumContrastRatio`, `terminal.integrated.tabs.title`)
where the user settings set them. The runs must use both hosts' default
settings.

## ConPTY in between

Both hosts run the shell, and so the monitor, in a pseudoconsole. In the
passthrough ConPTY that Windows Terminal 1.22 and later and VS Code's bundled
`conpty.dll` use, conhost forwards the program's output to the host
unchanged (apart from LF to CRLF without `DISABLE_NEWLINE_AUTO_RETURN`), and
never answers a query itself: "ConPTY should not respond to requests. That's
the job of the terminal." Replies the host sends back are passed to a
program that turned on VT input, OSC replies always, DCS replies whole, and
SGR mouse reports as they are. So for every fact here the host decides.
VS Code's ConPTY was not read separately; it is the same code at another
version.

## 1. Colour replies

`probe queries` sends the monitor's own host queries (OSC 4 for 0 to 15,
OSC 10, OSC 11, `CSI ? u`, `CSI ? 1036 $ p`), then a DECRQSS for SGR after
setting a 24-bit colour, then primary DA, and records every reply and when
it came.

- **Windows Terminal, expected:** answers all three, as
  `ESC ] 11 ; rgb:rrrr/gggg/bbbb ESC \` with 16-bit channels and ST, since
  1.22. DECRQSS reports the colour back as `38:2::r:g:b`.
- **VS Code, expected:** xterm.js answers all three from VS Code's theme, in
  the same form. Its DECRQSS reply is always `0m`, whatever is set, so it
  proves nothing about colour.
- **Shown on Linux:** xterm.js 6.0.0 headless answers DECRQSS with `0m` and
  primary DA, and, having no theme, no colour query. tmux 3.8 with no client
  attached answers none of the colour queries.

## 2. 24-bit colour

`probe colours` draws each of the look's colours, computed as `mix.rs` does
from the colours the host reported (Windows Terminal's default scheme where
a reply is missing), as a background bar and, one blue step away so the two
can be told apart, a foreground bar of `█`: two fixed colours, the 22%
highlight, the 30% `fill`, the 35% gray line, and the 50% and 40% backdrop.
A last row is bold `H` text in a colour of low contrast with its background.
`probe scan` then counts each exact colour in a picture of the window, and
for any it cannot find, names the commonest colour near it: what the host
drew instead.

- **Windows Terminal, expected:** every colour exact.
  `adjustIndistinguishableColors` defaults to `automatic`, which changes
  nothing unless Windows' high contrast mode is on, and touches only
  16-colour text even then. Faint, reverse and invisible change a colour by
  design; the look uses none of them for these colours.
- **VS Code, expected:** backgrounds exact, and the `█` bars exact, because
  xterm.js never adjusts box-drawing and block glyphs (U+2500 to U+259F).
  But `terminal.integrated.minimumContrastRatio` defaults to 4.5 on every
  platform, and xterm.js then moves the luminance of any other character's
  foreground, 24-bit included, until it has that contrast with its
  background. Text keeping its colour on the highlight, a status label on a
  quiet `fill`, and text behind the backdrop can therefore be drawn in
  another colour. The low-contrast row shows it: its exact text colour
  should be missing.
- **Shown on Linux:** both tmux and xterm.js keep every 24-bit colour in
  their cells exactly as written (read back from tmux's `capture-pane -e`
  and from xterm.js's buffer). Neither draws, so this says nothing about
  pixels.
- With Windows Terminal's default black background, the backdrop colours
  (`#060606`, `#070707`) are exact but cannot be told from the background
  by eye.

## 3. The title stack

`probe title` pushes the title, sets `c2probe title A`, enters the
alternate screen, pushes again, sets `🔗 climon2 (2)` and then `🔗 climon2`,
pops, leaves the alternate screen and pops again. The sampler records the
window's title and the names UI Automation gives its tabs at each step, and
again after the probe exits.

- **Windows Terminal, expected:** `CSI 22 t` and `CSI 23 t` are ignored: its
  window manipulation handles only 1, 2, 7, 8, 14, 16 and 18. ConPTY
  forwards them and does nothing else. After the monitor exits, the tab
  keeps `🔗 climon2`, the specification's stated limit for a host without a
  title stack.
- **VS Code, expected:** ignored too. xterm.js keeps a title stack only when
  its `windowOptions` allow `pushTitle` and `popTitle`, and VS Code allows
  neither.
- **Shown on Linux:** tmux 3.8 keeps a title stack: each pop restored the
  title before the matching push, `c2probe title A` and then the title
  before the probe. xterm.js 6.0.0 headless, with VS Code's window options,
  ignored both pops; with `pushTitle` and `popTitle` allowed, it restored
  both titles as tmux did.

## 4. `🔗` in the title

- **Windows Terminal, expected:** the title reaches the tab and, while the
  tab is active, the window title, whole: nothing in ConPTY or Windows
  Terminal caps or splits it, and `suppressApplicationTitle` defaults to
  false. Whether the tab's font draws the character is not known.
- **VS Code, expected:** the title is stored and not shown. The terminal
  tab's label defaults to `${process}` (`terminal.integrated.tabs.title`),
  not `${sequence}`, and the default window title has no terminal in it. So
  in VS Code with its default settings, the user sees no count from the
  title. A user who sets the tab label to `${sequence}` sees it.
- **Shown on Linux:** tmux 3.8 and xterm.js 6.0.0 headless both keep
  `🔗 climon2 (2)` and `🔗 climon2` whole.

## 5 to 7. The mouse

`probe mouse` turns on the monitor's mouse modes (1000, 1002, 1006), draws
a magenta box, and records every report, tagged with the gesture being made.
The sampler finds the box in a picture and makes each gesture with
synthetic input: a click, Alt and click, Shift and click, Alt and drag, a
right-click, Shift and drag across the words in the box, then Ctrl+C. It
sets the clipboard to a sentinel first, and records the clipboard after each
gesture. With `-ByHand`, a person makes each gesture.

- **Windows Terminal, expected:** reports carry Alt (+8) and Ctrl (+16).
  Shift always takes the mouse from the program for Windows Terminal's own
  selection, as its documentation says, so no report ever carries Shift.
  Alt-drag goes to the program; Windows Terminal's block selection needs
  Shift and Alt. A right-click goes to the program, and Windows Terminal
  neither copies, pastes nor opens a menu. The one exception: Ctrl and a
  left click on a link is taken by Windows Terminal. Shift-drag selects
  the words, and Ctrl+C copies them, with no report.
- **VS Code, expected:** the same for Alt, Ctrl, Shift and Alt-drag
  (xterm.js's Alt column selection is off while a program takes the mouse).
  A right-click is reported to the program, **and then VS Code's default
  `rightClickBehavior`, `copyPaste` on Windows, pastes the clipboard into
  the terminal** (it copies instead when the host has a selection), without
  looking at whether the program takes the mouse. Read in source, not run.
  Shift and a right-click opens VS Code's menu instead.
- **Shown on Linux:** nothing. Neither tmux without a client nor the
  headless xterm.js has a pointer.

## 8. OSC 52 at 64 KiB

`probe clipboard` writes OSC 52 as the monitor does (BEL-terminated) with
1,024, 65,536 (the monitor's cap) and 100,000 bytes of text. Before each,
the sampler sets the clipboard to a sentinel; after, it compares the
clipboard with the text written.

- **Windows Terminal, expected:** accepted whole. `compatibility.allowOSC52`
  defaults to true (since 1.22), no length limit was found in ConPTY,
  the parser or the clipboard path, and the payload is decoded as UTF-8
  text. Since 1.25 a copy is dropped silently unless the pane has the focus.
- **VS Code, expected:** accepted whole. VS Code always loads xterm.js's
  clipboard add-on, with no setting; xterm.js drops any OSC over 10,000,000
  characters.
- **Shown on Linux:** tmux 3.8 with `set-clipboard on` kept all three sizes
  whole in its paste buffer.

## 9. Half and eighth blocks

`probe glyphs` draws, in 24-bit colours, a session frame in half blocks
(12 by 5 cells), a solid 6 by 3 rectangle of `█`, the eighth blocks
`▁▂▃▄▅▆▇█` one cell apart, and, for the eye only, a rounded dialog line and
a scroll bar. `probe scan` takes the cell size from the rectangle, then
measures gaps inside the rectangle, gaps down each side of the frame, the
thickness of its top and bottom, and each eighth block's height and where
its bottom sits.

- **Windows Terminal, expected:** seamless. `builtinGlyphs` defaults to
  true (since 1.21), and Windows Terminal then draws U+2500 to U+259F
  itself, rounded corners included, to the cell's geometry rather than the
  font's. The default font is Cascadia Mono, 12 pt.
- **VS Code, expected:** seamless with the default WebGL renderer:
  `terminal.integrated.customGlyphs` defaults to true and xterm.js draws
  all of U+2500 to U+259F itself. If WebGL has failed in that window, VS
  Code falls back to its DOM renderer, which uses the font (Consolas, 14 px,
  line height 1), and seams are possible.
- **Shown on Linux:** nothing drawn. The scan itself is tested against
  synthetic pictures.

## What stays unmeasured

Until the probe runs on the VM, every fact in the table is unmeasured on
Windows. Even after a run, these stay unmeasured unless someone adds them:

- Any setting other than the defaults, and Windows' high contrast mode.
- Whether the tab's font in Windows Terminal draws `🔗`.
- VS Code's DOM renderer, which it uses only when WebGL fails.
- Windows Terminal and VS Code versions other than the ones on the VM.
- Real gestures by a person, if the synthetic input works: it uses
  `SetCursorPos`, `mouse_event` and `keybd_event`, which the hosts see as
  ordinary input, but a person's timing differs.

## What needs the owner

Three expectations, if the run confirms them, change what the
specification promises on Windows, and each is the owner's to decide:

1. **The title stack.** Neither host keeps one, so after the monitor exits
   the title stays `🔗 climon2` in both. The specification already states
   this limit for such a host; #1509 then asserts the push and pop are
   written, and the Windows pages say the title is not restored.
2. **VS Code does not show the title.** With default settings the count is
   invisible there (user story 109). Either the Windows pages state it, or
   the guide tells VS Code users to set `terminal.integrated.tabs.title` to
   include `${sequence}`.
3. **A right-click in VS Code also pastes.** The monitor would copy the
   selection and, at once, receive a paste of the clipboard, which it
   forwards to the session as typed input. That breaks "nothing is sent to
   the session" for the right-click copy (user story 96). Choices include
   ignoring a paste that arrives right after a right-click, not copying on a
   right-click in VS Code and leaving Copy selection, or stating the limit.

A fourth is smaller: **VS Code's minimum contrast** can redraw text that the
specification says keeps its colour (the highlight, `fill`, text behind the
backdrop). Block glyphs, frames and the gray line are exempt.

## Sources

- Windows Terminal and ConPTY: `microsoft/terminal` at
  [`78f1c0d`](https://github.com/microsoft/terminal/tree/78f1c0da18efc3c958f8ad6845db5913bb6751a3)
  (2026-12-18): `src/host/_stream.cpp` and `src/host/outputStream.cpp`
  (passthrough, no answers),
  `src/terminal/adapter/adaptDispatch.cpp` (colour replies, DECRQSS,
  `WindowManipulation`), `src/terminal/adapter/DispatchTypes.hpp`,
  `src/cascadia/TerminalCore/Terminal.cpp` and `TerminalApi.cpp` (title,
  `adjustIndistinguishableColors`, OSC 52 and the focus rule),
  `src/cascadia/TerminalControl/ControlInteractivity.cpp` and
  `src/terminal/input/mouseInput.cpp` (mouse),
  `src/cascadia/TerminalSettingsModel/MTSMSettings.h` (defaults),
  `src/renderer/atlas/BuiltinGlyphs.cpp`, and
  [Windows Terminal's selection documentation](https://learn.microsoft.com/windows/terminal/selection)
  for Shift over mouse mode.
- VS Code: `microsoft/vscode` at
  [`efda38e`](https://github.com/microsoft/vscode/tree/efda38e70c05a91a89e6d8261990aa2463b935bd):
  `src/vs/workbench/contrib/terminal/browser/xterm/xtermTerminal.ts`
  (`windowOptions`, the clipboard add-on, the renderer),
  `src/vs/workbench/contrib/terminal/common/terminalConfiguration.ts`
  (defaults), `src/vs/workbench/contrib/terminal/browser/terminalInstance.ts`
  (title), and
  `src/vs/workbench/contrib/terminalContrib/clipboard/browser/terminal.clipboard.contribution.ts`
  (right-click).
- xterm.js: `xtermjs/xterm.js` at
  [`196f7bc`](https://github.com/xtermjs/xterm.js/tree/196f7bca6f8c60137c8ee7dbfdbb7859c5b2fe7b),
  which VS Code runs (it pins a 6.1 beta): `src/common/InputHandler.ts`
  (title stack, DECRQSS), `src/browser/CoreBrowserTerminal.ts` (colour
  replies), `src/browser/services/MouseService.ts` and `SelectionService.ts`
  (Shift and Alt), `src/browser/renderer/shared/RendererUtils.ts` and
  `addons/addon-webgl/src/TextureAtlas.ts` (minimum contrast and its
  exemptions), `addons/addon-clipboard/src/ClipboardAddon.ts` and
  `src/common/parser/Constants.ts` (OSC 52 and its limit),
  `addons/addon-webgl/src/customGlyphs/CustomGlyphDefinitions.ts`.
- Linux runs: `probes/terminal-look/results/linux-tmux-tmux3.8.jsonl`
  (`scripts/linux-tmux.sh`) and
  `probes/terminal-look/results/linux-xterm-headless-6.0.0.jsonl`
  (`scripts/xterm-headless.mjs`), on Linux 7.2.
