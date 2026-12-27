# Terminals, limitations and logs

Which terminals and shells climon2 supports, what it cannot do, and where it
logs problems.

## Terminal compatibility

The session daemon keeps its own copy of each session's terminal, built on
Alacritty's `alacritty_terminal` 0.26.0. It answers your command's questions
about the terminal itself, and never asks your real terminal anything.
`TERM=xterm-256color` and `COLORTERM=truecolor` describe the part of xterm
that climon2 is tested against, not all of xterm. They replace any values your
command would otherwise inherit.

On macOS and Linux, interactive shells are tested on GNU bash 5.x only. macOS `/bin/bash` 3.2 is
not supported for interactive sessions. `install.sh` still runs under
`/bin/bash`.

### Windows

On Windows, climon2 is tested in Windows Terminal and in the VS Code
integrated terminal with its default settings. The tested shells are
PowerShell 7 (`pwsh`) installed from its MSI package, Windows PowerShell 5.1
(`powershell`) and `cmd.exe`. The tested full-screen apps are vim for
Windows and Microsoft Edit. Other terminals, such as the
classic console window or an SSH session, and other shells are not tested but
not blocked. `exec`, `attach` and `monitor` need a console on stdin and stdout:
redirected input or output is refused as a missing terminal is on Unix, with
125.

How the commands behave on Windows is in [Commands](commands.md#on-windows).

## Limitations

- **Only basic keyboard input.** Requests for the Kitty keyboard protocol or
  modifyOtherKeys are removed. Application keypad keys may not come through
  exactly.
- **Unmarked pastes look like typing.** Only bracketed pastes skip key
  bindings. A paste that is not bracketed and contains Ctrl+] or one
  of the monitor's own keys can trigger them.
- **Bindings hide keys from apps.** The escape prefix is always caught (press
  it twice to send it). The take-control key is caught on the take control
  screen. You can change both in the config file, but not turn them off.
- **Repeats on reattach.** Every attach sends all saved history again, so your
  terminal's scrollback can hold copies of it.
- **Not restored on attach:** colour palette changes, keyboard protocol modes
  and hyperlinks. Your terminal's own title is not restored when you leave
  `c2 exec` or `c2 attach`. It keeps the session's title (by default
  `c2 exec <command> <args...>`). The monitor sets
  [a title of its own](monitor.md#your-terminals-title) and puts yours back.
- **Saved cursor on the alternate screen.** If a session is redrawn while an
  app is on the alternate screen, the normal screen's saved cursor is set to
  the current cursor. They usually match, but can differ after a resize while
  that screen was hidden.
- **Live output is filtered.** climon2 either answers terminal queries or
  removes them. It removes OSC 52 clipboard access (see
  [Clipboard copies](#clipboard-copies)), palette changes, every
  other OSC sequence (such as OSC 7 and shell-integration marks), and DCS,
  APC, PM and SOS strings. Hyperlinks (OSC 8) show as plain text. Control
  characters in titles are percent-encoded. Control strings and CSI sequences
  longer than 4096 bytes are dropped.
- **Session size is 2 to 500 columns by 1 to 200 rows.** On a bigger terminal
  the session sits in the top-left corner. It is drawn from the daemon's copy
  of the screen instead of being passed straight through. A cursor position
  the app saved while the session was drawn this way is not kept once your
  terminal and the session are the same size. Terminals under 2 columns wide
  are not supported.
- **Only attaching to yourself directly is caught.** Other loops, such as two
  sessions each attached inside the other, are up to you to avoid.
- **Little is restored after a crash.** If the session daemon vanishes, the
  client can only reset text styles, cursor visibility, mouse, focus,
  bracketed-paste, cursor-key and keypad modes, and synchronized output, then
  restore termios. It cannot leave the alternate screen or restore anything
  else.
- **Combining marks have no limit.** Alacritty 0.26.0 stores a cell's
  combining marks without a cap, so a stream of them makes the daemon use more
  and more memory. Test results for other Alacritty versions do not apply to
  0.26.0.
- **Windows has limitations of its own.** They are listed under
  [Windows limitations](#windows-limitations).

### Clipboard copies

A program copies text by writing OSC 52, an escape sequence asking the
terminal to set its clipboard. A session's copies never reach your terminal
by themselves. The session keeps its last copy, up to 1 MiB by default. In
the [monitor](monitor.md#copies), each copy shows a toast, and `Ctrl+Y`
fetches it and sends it to your clipboard. `c2 exec` and `c2 attach` drop
every copy: they have no way to ask you first. A program asking to read
your clipboard gets nothing.

Text you select in the monitor yourself goes to your clipboard when you
right-click or run the Copy selection command, in
[Snapshot mode](monitor.md#snapshot-mode) too. Such a copy is at most 64 KiB.
See [Selecting and copying text](monitor.md#selecting-and-copying-text).

The monitor writes both kinds of copy as OSC 52, and cannot tell whether your
terminal accepted one. These need the feature switched on:

- **tmux**: `set -g set-clipboard on` in `~/.tmux.conf`. Its default,
  `external`, ignores copies from programs inside it.
- **iTerm2**: turn on **Applications in terminal may access clipboard**
  (Settings, General, Selection).
- **xterm**: remove `SetSelection` from the `disallowedWindowOps` resource,
  which lists it by default, or set `allowWindowOps` to true.

Windows Terminal, kitty, WezTerm, Alacritty, foot and Ghostty accept copies
with their default settings. GNOME Terminal and other VTE-based terminals,
macOS Terminal and GNU screen do not support OSC 52 at all. There, use the
terminal's own selection, which in many terminals is Shift and drag.

#### Large copies

The monitor always writes a copy as one OSC 52 sequence, and some terminals
limit how long one may be. None of them tells the monitor. So after a copy
over about 439 KiB the monitor says
`Sent to your terminal's clipboard. Check it: some terminals cut or drop a copy this large`.
Paste it somewhere and look at its end. Text you select yourself stays under
every limit below but the last, that of an xterm built without graphics.
These limits were read from each
terminal's source code in December 2026, at the version named:

| Terminal | Largest copy it takes | A larger copy |
|---|---|---|
| iTerm2 (3.5.14 to 3.7.9) | About 768 KiB | Is cut short. The shortened text goes on the clipboard, and the rest may show on the screen. |
| tmux (3.8a), with `set-clipboard on` | About 768 KiB | Is dropped. Raise `input-buffer-size` to take more: `set -g input-buffer-size 2097152` takes a copy of 1 MiB. The option needs tmux 3.6 or later. |
| xterm (patch 414), built with ReGIS or SIXEL graphics | About 439 KiB | Is ignored. Raise the `maxStringParse` resource to take more. |
| xterm (patch 414), built without them | About 14 KiB | Is ignored. Raise `maxStringParse`. |

Inside tmux, the outer terminal's limit applies as well, because tmux
passes the copy on to it. kitty, Ghostty, WezTerm, Alacritty, foot and
Windows Terminal take a copy of 1 MiB with their default settings. Of
those, kitty stops at 512 MB and Ghostty at about 6 MiB.

A session's own limit and the monitor's are one setting,
`monitor.limits.payload.clipboard_kib` (see
[Copies](monitor.md#copies)). No value of it makes a terminal take more.
Set at or below your terminal's limit, it makes climon2 refuse a larger
copy and say so, where the terminal would cut or drop it silently.

### Windows limitations

- **Programs started by the Microsoft Store build of PowerShell 7 can outlive
  their session.** The Store build runs in a session like any other shell, but
  Windows does not let a session keep track of the programs it starts. Ending
  the session still ends those that use the session's window. One started
  hidden, in its own window, or a graphical app, such as with
  `Start-Process -WindowStyle Hidden`, can keep running. The MSI build of
  PowerShell 7, `powershell` and `cmd.exe` do not have this gap.
- **Working directories over 260 characters.** `c2 exec` cannot start a command
  in one, whatever the long-path setting: it exits 126 with "command cannot be
  executed".
- **An Escape can be lost as the window gains or loses focus.** In a terminal
  that sends Escape as a plain byte, Windows drops it when the terminal's
  report of the focus change arrives in the same instant, before climon2 sees
  either. The monitor avoids this in Windows Terminal, and in VS Code while
  `terminal.integrated.enableKittyKeyboardProtocol` is on, as it is by
  default. Elsewhere, press Escape again.
- **Ctrl+Break does nothing in the VS Code integrated terminal.** That terminal
  delivers neither an event nor a key for it. In Windows Terminal, Ctrl+Break
  reaches the session's command as it would outside climon2.
- **A right-click in the VS Code integrated terminal also pastes.** With its
  default settings on Windows, VS Code pastes the clipboard on every
  right-click. When the right-click copies text you selected in the
  [monitor](monitor.md#selecting-and-copying-text), the monitor drops that
  paste. Any other right-click pastes into the session.
- **Reloading the VS Code window ends a session started from a task.** VS Code
  ends a task terminal's programs on "Reload Window", so the attached client
  is lost and an ordinary session ends with it. A session in a regular
  integrated terminal survives the reload. To keep a task's session, start it
  kept (`c2 exec --keep`, or `c2 exec --detached` and then `c2 attach`).
- **Sign-out and shutdown end every session.** Windows ends every process you
  own, and no exit status is promised. The next `c2 list` cleans up what they
  leave behind.
- **The programs are not code-signed.** A zip downloaded with a browser and
  extracted in Explorer carries Windows' mark for files from the internet, so
  SmartScreen may warn when `install.exe` runs; run `Unblock-File` on the zip
  before extracting it. Files installed with `install.ps1` carry no such mark.
  Where Smart App Control is enforcing, it may block unsigned programs
  whatever their origin. Integrity rests on `SHA256SUMS` and the release's
  build-provenance attestations.
- **What the bundled ConPTY adds is dropped.** A session's pseudoconsole starts
  its output by negotiating with a terminal: `ESC [ 1 t`, `ESC [ c`,
  `CSI ? 1004 h` (focus reporting on) and `CSI ? 9001 h` (win32-input-mode
  on). climon2 drops these from the start of the output, so your terminal never
  receives them, they are not in the screen restored on attach, and
  win32-input-mode is never turned on. From the command's first output on,
  output passes on unchanged.
- **Keys plain VT input cannot express arrive as their plain form.** climon2
  reads your terminal's keys as VT sequences, so Shift+Enter, for example,
  arrives in the session as Enter.
- **Focus reports wait for the session to ask.** A session receives focus
  changes as `CSI I` and `CSI O` only after it turns focus reporting on, as on
  Unix. Your terminal's own pseudoconsole passes on climon2's "focus reporting
  off" and then turns it straight back on for itself.
- **A lone Escape waits 50 ms.** climon2 holds an Escape until it knows
  whether a paste follows, and Windows reads an Escape and the key after it,
  sent together, as Alt with that key. So on Windows an Escape with no key
  after it reaches the session 50 ms later, and an Escape followed by another
  key within 50 ms may arrive as Alt with that key.

## Diagnostics

When climon2 itself fails, it exits 125 and names a log file. Logs hold
climon2's own messages. They never hold what is on the terminal, command
arguments or environment values.

- Release builds log at INFO level. `CLIMON2_LOG` takes a tracing filter to
  change that.
- Each session log is capped at 8 MiB.
- Every client run writes its own session log.
- A log is deleted once nothing has been written to it for seven days and its
  session, or the `c2` process that wrote it, has ended. A monitor or a relay
  that is still running keeps its log however long it has been quiet. The next
  `c2` command that uses the climon2 home deletes the old logs.
