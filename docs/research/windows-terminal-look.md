# Terminal look probes: what Windows Terminal and the VS Code terminal give the new look

Facts for
[Probe what Windows Terminal and the VS Code terminal give the new look (#1471)](https://github.com/jackgeek/climon2/issues/1471),
part of [the TUI's new look (#1455)](https://github.com/jackgeek/climon2/issues/1455).
They decide what [#1509](https://github.com/jackgeek/climon2/issues/1509)
asserts on Windows, and which limits the Windows pages state.

**Status: measured on the owner's Windows 11 VM on 2026-12-23**, in Windows
Terminal 1.25.3551.0 and in VS Code 1.147.0, both with default settings.
Each "Result" below is what the probe recorded there; the raw output is in
`probes/terminal-look/results/`, in the folders named under
[Environment](#environment). Each "Expected" was read in the hosts' source at
the commits named under [Sources](#sources) before any run, and is kept so
the two can be compared. "Shown on Linux" is what the probe recorded in tmux
and in xterm.js's headless build on Linux: it shows those programs, and is
not evidence about Windows. [The handoff](../agents/windows-terminal-look-handoff.md)
says how the probe is run.

## Surprises

What the runs showed that the expectations did not say:

1. **Windows Terminal shows the shell's title again once the program
   exits.** Neither pop restored a title, as expected, and the tab still
   read `🔗 climon2` at the last step. But the tab did not keep it: started
   from `cmd` and from PowerShell 7, the title was the shell's own within
   a tenth of a second of the probe exiting. See
   [The title stack](#3-the-title-stack).
2. **Synthetic input does not show everything a hand does.** In Windows
   Terminal the synthetic drags produced a press and a release and no motion
   report between them, and the synthetic Shift-drag drew no selection; by
   hand, the same host sent motion reports and selected the words. In both
   hosts the synthetic Ctrl+C neither copied nor reached the probe. The
   results below say which run each one comes from.
3. **In VS Code, by hand, Ctrl+C after a Shift-drag did not copy.** The
   probe received the Ctrl+C as `\x03`, and the clipboard was unchanged.
   The by-hand run takes no picture, so it does not show whether a
   selection was on the screen at that moment; the synthetic Shift-drag
   did draw one. In Windows Terminal the same gestures by hand copied the
   words, twice.
4. **VS Code's paste on a right-click arrives before the release report**,
   and with bracketed paste on it is framed: the press report, then
   `CSI 200 ~`, the clipboard's text and `CSI 201 ~`, then the release.
   This confirms the expectation, and adds the order and the framing. See
   [The mouse](#5-to-7-the-mouse).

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
| 1. OSC 10, 11 and 4 are answered | Yes, through ConPTY | Yes, through ConPTY | Both: **yes**, all 18 replies |
| 2. 24-bit colour is drawn exactly (the brightened highlight, `fill`, the gray line, the backdrop) | Yes | Backgrounds and block glyphs yes; **text** foregrounds no where contrast is under 4.5 | Both **as expected**: Windows Terminal all exact; VS Code all exact but the low-contrast text |
| 3. A title stack for `CSI 22 ; 0 t` and `CSI 23 ; 0 t` | **No**: both are ignored | **No**: both are ignored | Windows Terminal: **no stack, but the shell's title is back after exit**. VS Code: **no stack**, seen with the tab label set to `${sequence}` |
| 4. `🔗` in an OSC 2 title is shown | Yes, in the tab and the window title | The title is **not shown** by default | Both **as expected**; the tab draws `🔗` |
| 5. SGR mouse reports carry Alt and Shift | Alt yes; Shift never | Alt yes; Shift never | Both **as expected**, by hand and synthetic |
| 6. A right-click reaches the monitor while it takes the mouse | Yes, and the host does nothing else | Yes, **and VS Code also pastes the clipboard** | Both **as expected**; VS Code's paste is bracketed, between press and release |
| 7. The host's own Shift-drag selection over a program that takes the mouse | Yes | Yes | Windows Terminal: **yes**, selected and copied, by hand. VS Code: **selected** (synthetic), but by hand **Ctrl+C reached the program and copied nothing** |
| 8. An OSC 52 copy of 64 KiB arrives whole | Yes, if the pane has the focus | Yes | Both: **yes**, and 100,000 bytes too |
| 9. Half and eighth blocks tile in the default font | Yes: the host draws them itself | Yes, with the default GPU renderer | Both: **yes**, no gap of one pixel |

Each row is detailed below. The expectations in bold change what the
specification promises on that host, so they are listed again under
[What needs the owner](#what-needs-the-owner).

## Environment

`scripts/environment.ps1` wrote `results/environment.json`:

- Windows 11 Pro 25H2, build 26200.10251, display scaling 100% (96 dpi).
  The file's `Product` says "Windows 10 Pro": that is what the registry's
  `ProductName` holds on Windows 11.
- Windows Terminal 1.25.3551.0. Its settings file sets none of the settings
  the script looks for in `profiles.defaults`. The default profile is
  Windows PowerShell 5.1, and the window was elevated.
- VS Code 1.147.0 (commit `8a14f0cc`), elevated, with a folder open. Its
  user settings set none of the settings the script looks for.
- PowerShell 7.7.1, which ran `look.ps1` in both hosts; Rust 1.96.0.

The runs:

| Folder under `results/` | Host | How |
| --- | --- | --- |
| `wt-20261223-130656` | Windows Terminal | Every step, synthetic input |
| `wt-20261223-131205` | Windows Terminal | The mouse step, gestures made by a person (`-ByHand -Steps mouse`) |
| `vscode-20261223-131829` | VS Code | Every step, synthetic input |
| `vscode-20261223-134106` | VS Code | The mouse step, gestures made by a person |
| `wt-20261223-134310` | Windows Terminal | The mouse step by hand again, with Shift held for the whole of its Shift steps |
| `vscode-20261223-140240` | VS Code | The title step, with `terminal.integrated.tabs.title` set to `${sequence}` for this run only; the pictures are cropped to the panel's header |
| `vscode-20261223-133331` | VS Code | The paste step, synthetic input (`-Steps paste`) |
| `wt-20261223-133429` | Windows Terminal | The paste step, synthetic input |
| `wt-title-after-exit-20261223.txt` | Windows Terminal | The title step under `cmd` and under PowerShell 7, each in a new window, with the window's title read every 100 ms |

They differ from the handoff in three ways, none of which changes a fact
here as far as the records show: the Windows Terminal runs used a second tab
of an existing window, not a new window; both hosts ran elevated; and VS
Code's terminal panel was not maximised. The windows were 1916 by 2078
pixels. In the Windows Terminal folders, the pictures that showed the shell's
prompt (`title-1`, `title-5`, `title-6` and `title-after-exit`) are
cropped to the tab strip, and the probe's empty `.done` marker files are
left out.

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
- **Result, Windows Terminal:** all 16 palette colours, the foreground
  (`cccccc`) and the background (`0c0c0c`) were answered in one burst 35 ms
  after the queries, each as `rgb:rrrr/gggg/bbbb` ended by ST. DECRQSS
  reported `0;38:2::1:2:3m`.
- **Result, VS Code:** the same 18 replies in the same form, 47 ms after the
  queries: foreground `cccccc`, background `191a1b`, and VS Code's own
  palette. DECRQSS reported `0m`.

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
- **Result, Windows Terminal:** all 16 colours were found exact, each bar
  5,130 pixels, and the low-contrast text too (`4a5260` on `303840`, 1,230
  pixels of text).
- **Result, VS Code:** the 14 bar colours were exact, each bar 8,250 pixels,
  and so was the low-contrast row's background. Its text colour `4a5260`
  was in no pixel of the picture: VS Code drew that text lighter, as
  `colours.png` shows.
- With Windows Terminal's default black background, the backdrop colours
  (`#060606`, `#070707`) are exact but cannot be told from the background
  by eye. The same holds for VS Code's (`#0d0d0e`, `#0f1010` on `#191a1b`).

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
- **Result, Windows Terminal:** no title stack. After the first pop the tab
  and the window title still read `🔗 climon2`, where a stack would give
  `c2probe title A`; after the second pop they still read `🔗 climon2`.
  But the title does not stay. In the full runs, the sample taken two
  seconds after the probe exited read `Administrator: Windows PowerShell`,
  the title before the run. A separate check ran the title step in a new
  window under each shell and read the window's title every 100 ms
  (`wt-title-after-exit-20261223.txt`): under `cmd` the title became `cmd`
  and then `Administrator: cmd`, and under PowerShell 7 it became
  `Administrator: pwsh`, each within a tenth of a second of the probe's
  exit. So a monitor started from either shell does not leave
  `🔗 climon2` behind. The check does not say whether the shell or the
  console puts the title back, and a monitor started with no shell, as a
  tab's own command line, was not measured.
- **Result, VS Code:** not measurable with default settings, because
  nothing in the window shows the title (see fact 4). One more run had the
  terminal tab's label set to `${sequence}`, the only setting changed in
  any run, and reset afterwards. The label then read `c2probe title A`,
  `🔗 climon2 (2)` and `🔗 climon2`, and stayed `🔗 climon2` after each
  pop: no title stack. Two seconds after the probe exited the label read
  `Administrator: C:\Program Files\PowerShell\7\pwsh.exe`, the shell's
  title, as in Windows Terminal.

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
- **Result, Windows Terminal:** the window title and the tab's name were
  `🔗 climon2 (2)` and then `🔗 climon2`, whole, with U+1F517 as written.
  The tab draws the character as a small link symbol (`title-2.png`).
- **Result, VS Code:** no title appeared anywhere. The window title did not
  change, UI Automation found neither title in any part of the window, and
  the terminal's tab read `probe` during the run and `pwsh` after it.

## 5 to 7. The mouse

`probe paste` turns on the same mouse modes and bracketed paste (2004), as
the monitor has them. For one line of text and then for three lines, the
sampler puts the text on the clipboard and right-clicks in the box; the
record keeps the order in which the reports and the text arrived.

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
- **Result, Windows Terminal, fact 5:** a click reported button 0, and Alt
  and click reported 8, for the press and the release. By hand, an Alt-drag
  sent its press (8), a motion report for each cell crossed (40) and its
  release (8). The synthetic Alt-drag sent only the press and the release.
  The Shift-click sent no report, synthetic and in the second by-hand run.
  The first by-hand run recorded reports without the Shift bit in that
  step; Shift was probably not down for those clicks, and that record is
  not counted.
- **Result, Windows Terminal, fact 6:** a right-click reported button 2,
  press and release, in both runs. The clipboard still held the sentinel
  and the pictures show no menu.
- **Result, Windows Terminal, fact 7:** by hand, the Shift-drag sent no
  report, and after Ctrl+C the clipboard held `c2probe-shift-drag-words`;
  the Ctrl+C did not reach the probe. Both by-hand runs gave this. The
  synthetic Shift-drag selected nothing.
- **Result, VS Code, fact 5:** the same codes: 0, and 8 with Alt. The
  synthetic Alt-drag sent its press (8), ten motion reports (40) and its
  release (8). The Shift-click sent no report. By hand, the same: Alt 8,
  motion 40 with Alt, and no report for the Shift-click.
- **Result, VS Code, fact 6:** the right-click reported button 2, and
  between its press and its release the probe received the clipboard's
  text. Without bracketed paste (the mouse step) it came as plain input.
  With bracketed paste on (the paste step) it came framed, in this order:
  the press report, `CSI 200 ~`, the text, `CSI 201 ~`, then the release
  report. The press, both markers and the text arrived in one read, and
  the release in the next. Three lines came the same way in one frame,
  with each CR LF on the clipboard sent as a single CR. VS Code asked
  nothing before either paste, and the clipboard was unchanged after.
- **Result, Windows Terminal, the paste step:** the press and the release
  reports only. Nothing was pasted.
- **Result, VS Code, fact 7:** the Shift-drag sent no report and selected
  the words (`mouse-shift-drag.png`). The synthetic Ctrl+C then changed
  nothing, as in Windows Terminal. By hand, the Shift-drag again sent no
  report, and the Ctrl+C after it reached the probe as `\x03` with the
  clipboard unchanged: nothing was copied. Whether a selection was showing
  when Ctrl+C was pressed is not recorded.
- By hand in VS Code, the right-click pasted what was on the clipboard at
  the time, the command line that started the run, as plain input after
  the press report.
- In Windows Terminal's synthetic run, the Escape sent after the right-click
  did not reach the probe either, though the one after the Alt-click did.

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
- **Result, both hosts:** after each write the clipboard equalled the text
  written, character for character: 1,024, 65,536 and 100,000. The pane had
  the focus each time.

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
- **Result, Windows Terminal:** cells of 9 by 19 pixels. No gap in the
  rectangle, down either side of the frame or in any eighth block. The
  frame's top and bottom bands were 0.47 and 0.53 of a cell, which is 9 and
  10 of 19 pixels. The eighth blocks stood 0.84, 2.11, 2.95, 3.79, 5.05,
  5.89, 7.16 and 8 eighths high: 2, 5, 7, 9, 12, 14, 17 and 19 pixels, each
  on the cell's bottom edge.
- **Result, VS Code:** cells of 11 by 25 pixels. No gap anywhere. The
  frame's bands were 0.48 of a cell each, and the eighth blocks 0.96, 1.92,
  2.88, 3.84, 4.8, 5.76, 6.72 and 8 eighths: 3, 6, 9, 12, 15, 18, 21 and 25
  pixels, each on the cell's bottom edge.
- By eye, in both `glyphs.png` pictures the frame, the rectangle, the
  rounded dialog line and the scroll bar are whole.

## What stays unmeasured

Open after these runs:

- **Whether the shell or the console puts Windows Terminal's title back**,
  and what the tab shows after a monitor started with no shell exits.
- **Why Ctrl+C did not copy after a Shift-drag in VS Code**: whether the
  selection was there, and what does copy it.

Not measured, and outside what the probe does:

- Any setting other than the defaults, and Windows' high contrast mode.
- VS Code's DOM renderer, which it uses only when WebGL fails.
- Windows Terminal and VS Code versions other than the ones on the VM.

## What needs the owner

Three results change what the specification promises on Windows, and each
is the owner's to decide:

1. **The title stack.** Windows Terminal keeps none, so the monitor's pop
   restores nothing there. Started from `cmd` or PowerShell, the tab shows
   the shell's title again as soon as the monitor exits, so the stated
   limit ("the host keeps `🔗 climon2`") does not show in those cases.
   VS Code keeps no stack either, and with its label set to `${sequence}`
   it too shows the shell's title after exit. #1509 asserts only that the
   push and the pop are written.
2. **VS Code does not show the title**, measured. With default settings the count is
   invisible there (user story 109). Either the Windows pages state it, or
   the guide tells VS Code users to set `terminal.integrated.tabs.title` to
   include `${sequence}`.
3. **A right-click in VS Code also pastes**, measured. The monitor would copy the
   selection and, at once, receive a paste of the clipboard, which it
   forwards to the session as typed input. Measured with bracketed paste
   on, the paste is framed by `CSI 200 ~` and `CSI 201 ~` and falls
   wholly between the right button's press and its release, so the
   monitor can recognise it. That breaks "nothing is sent to
   the session" for the right-click copy (user story 96). Choices include
   ignoring a paste that arrives right after a right-click, not copying on a
   right-click in VS Code and leaving Copy selection, or stating the limit.

A fourth is smaller and measured too: **VS Code's minimum contrast** redraws text that the
specification says keeps its colour where its contrast is low (the
highlight, `fill`, text behind the backdrop). Block glyphs, frames and the gray line are exempt.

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
- Windows runs: the three folders named under [Environment](#environment),
  each with `probe.jsonl` (what the host sent back), `sampler.jsonl` (what
  was seen outside it) and the pictures.
- Linux runs: `probes/terminal-look/results/linux-tmux-tmux3.8.jsonl`
  (`scripts/linux-tmux.sh`) and
  `probes/terminal-look/results/linux-xterm-headless-6.0.0.jsonl`
  (`scripts/xterm-headless.mjs`), on Linux 7.2.
