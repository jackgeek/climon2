# How a program opens a terminal window on Linux, macOS and Windows

Facts for
[Research how a program opens a terminal window on Linux, macOS and Windows (#2591)](https://github.com/jackgeek/climon2/issues/2591).
Which way climon2 uses is decided in
[#2595](https://github.com/jackgeek/climon2/issues/2595), not here.

**Status: read from documentation and source on 2026-12-27.** No window was
opened. Two checks ran on one Linux machine and are marked "observed". Nothing
was run on macOS or Windows. Claims without a primary source are marked
**unconfirmed** and listed together [at the end](#unconfirmed). Source links
point at the projects' main branches, so released versions can differ.

## Comparison

| Way | Terminal it opens | Command and directory | Needs | What the caller learns |
| --- | --- | --- | --- | --- |
| **Linux:** `xdg-terminal-exec` | The user's configured default, else the first suitable one installed | Argument list; `--dir=` | The script installed; a display in the environment | Depends on the terminal: it becomes the terminal process |
| **Linux:** `x-terminal-emulator -e` (Debian family) | The system-wide alternative, not a per-user choice | Argument list; directory inherited | A display in the environment | As above |
| **Linux:** a named terminal | The one named | Argument list, but the flag differs per terminal | A display, and for some a D-Bus session | As above |
| **macOS:** open a `.command` file | The user's default for that file type | An executable script file; the script sets both | A logged-in graphical session; iTerm2 and Ghostty ask first | That the app was asked to open the file, not that the script ran |
| **macOS:** Apple events (AppleScript) | The app named in the script | A shell command string in Terminal; a command field in iTerm2 and Ghostty | As above, and the user's Automation permission | The new window or tab object, or an error |
| **macOS:** `open -na App --args` | The app named | Argument list, if that app reads one | A logged-in graphical session | That the app launched |
| **Windows:** `CreateProcess` with `CREATE_NEW_CONSOLE` | The user's default terminal, else the console host | One command line string; `lpCurrentDirectory` | The user's interactive session | A process handle for the command itself, not the window |
| **Windows:** `wt.exe` | Windows Terminal always | Command line string; `-d`; `;` must be escaped | Windows Terminal installed; the interactive session | Little: it hands over and exits with 0 |

Three facts hold on all three systems:

- **No way reports that a window is visible.** The strongest evidence
  available is that the command inside the window started, which only the
  command itself can report.
- **A process outside the user's graphical session cannot be relied on to open
  a window**, even as the same user. SSH, services and containers are the
  usual cases.
- **"Default terminal" means something different on each:** a proposed
  specification on Linux, a file type handler on macOS, a real setting on
  Windows.

## Linux

### Choosing the terminal

**The Default Terminal specification is still a proposal.** Its reference
implementation is `xdg-terminal-exec`
([README](https://github.com/Vladimir-csp/xdg-terminal-exec#default-terminal-execution-specification),
[specification draft](https://gitlab.freedesktop.org/terminal-wg/specifications/-/merge_requests/3/diffs)).
All of the following is from that README:

- The user lists preferred terminals in `xdg-terminals.list`, or
  `<desktop>-xdg-terminals.list`, in the XDG config directories.
- With nothing listed, it falls back to installed desktop entries in the
  `TerminalEmulator` category.
- `--print-id`, `--print-path` and `--print-cmd` say which terminal would be
  used without opening it.

It is a separate program and may not be installed. GLib, which GNOME programs
use to start terminal programs, tries `xdg-terminal-exec` first, then a fixed
list from `kgx` and `gnome-terminal` to `xterm`
([gdesktopappinfo.c](https://gitlab.gnome.org/GNOME/glib/-/blob/main/gio/gdesktopappinfo.c)).

Other choices found:

- **Debian family:** `/usr/bin/x-terminal-emulator` is a system-wide
  alternative. A program registered for it must support `-e command`, with the
  arguments passed as if to `execvp`
  ([Debian Policy 11.8.3](https://www.debian.org/doc/debian-policy/ch-customized-programs.html#packages-providing-a-terminal-emulator)).
- **KDE:** reads `TerminalService` and `TerminalApplication` from its own
  configuration, falling back to Konsole and then `xterm`
  ([kterminallauncherjob.cpp](https://invent.kde.org/frameworks/kio/-/blob/master/src/gui/kterminallauncherjob.cpp)).
- **`$TERMINAL`:** a convention with no specification found. **Unconfirmed**
  which programs set or read it.

### Command, arguments and directory

`xdg-terminal-exec [options] command args...` passes the command and arguments
as they are, with no shell. `--dir=` becomes the terminal's own directory
option, or a change of directory when its desktop entry names none
([README](https://github.com/Vladimir-csp/xdg-terminal-exec#syntax)).
Observed with `--print-cmd` for `--dir=/tmp prog "a b" 'c;d'`: the command
became `foot`, `--working-directory=/tmp`, `-e`, `prog`, `a b`, `c;d`, each a
separate argument. The README warns that some terminals mangle arguments
(it names `sakura`) and that nothing handles that.

Calling a terminal directly means knowing its flags:

| Terminal | Command | Directory | Does the started process stay with the window? |
| --- | --- | --- | --- |
| [foot](https://codeberg.org/dnkl/foot/src/branch/master/doc/foot.1.scd) | after the options (`-e` is ignored) | `-D` | Yes. `footclient --no-wait` returns at once |
| [kitty](https://sw.kovidgoyal.net/kitty/invocation/) | after the options | `-d` | Yes, unless `--single-instance` or `--detach` |
| [Alacritty](https://github.com/alacritty/alacritty/blob/master/extra/man/alacritty.1.scd) | `-e` | `--working-directory` | Not checked |
| [WezTerm](https://wezterm.org/cli/start.html) | `start -- prog args` | `--cwd` | Only with `--always-new-process`; otherwise an existing instance may take it |
| [Ghostty](https://ghostty.org/docs/config/reference#initial-command) | `-e` | `--working-directory` | Yes with `-e`, which forces a new instance |
| [GNOME Terminal](https://gitlab.gnome.org/GNOME/gnome-terminal/-/blob/master/src/terminal-options.cc) | after `--` | `--working-directory` | No, a D-Bus server owns the window; `--wait` waits for the command |
| [Konsole](https://docs.kde.org/trunk_kf6/en/konsole/konsole/command-line-options.html) | `-e` | `--workdir` | Not when a single instance is shared; `--separate` forces a new process |

### Reaching the desktop

- **Wayland:** a client connects to the socket named by `WAYLAND_DISPLAY` in
  `XDG_RUNTIME_DIR`, and connecting fails with `NULL` otherwise
  ([wayland-client.c](https://gitlab.freedesktop.org/wayland/wayland/-/blob/main/src/wayland-client.c)).
- **X11:** a client needs `DISPLAY`, and authorisation from `XAUTHORITY` or
  `~/.Xauthority`
  ([X(7)](https://www.x.org/releases/current/doc/man/man7/X.7.xhtml)).
- **Terminals behind a D-Bus server**, such as GNOME Terminal, also need the
  session bus. The window then opens with the server's environment: GNOME
  Terminal's own error text blames a wrong or unset `DISPLAY` in its server
  ([terminal.cc](https://gitlab.gnome.org/GNOME/gnome-terminal/-/blob/master/src/terminal.cc)).
- **Focus** is separate from opening. On Wayland a launcher passes an
  activation token, usually in `XDG_ACTIVATION_TOKEN`, and the compositor may
  ignore it to prevent focus stealing
  ([xdg-activation](https://gitlab.freedesktop.org/wayland/wayland-protocols/-/blob/main/staging/xdg-activation/xdg-activation-v1.xml)).

How a process is started decides what it has:

- **Inside the desktop session:** it inherits the variables. A process that
  outlives the session keeps the old values, which may name a display that is
  gone.
- **systemd user service:** it gets the user manager's environment, not the
  desktop's
  ([environment.d](https://www.freedesktop.org/software/systemd/man/latest/environment.d.html)).
  Desktops add the display variables by
  [`systemctl --user import-environment`](https://www.freedesktop.org/software/systemd/man/latest/systemctl.html)
  or
  [`dbus-update-activation-environment --systemd`](https://dbus.freedesktop.org/doc/dbus-update-activation-environment.1.html).
  Observed: on one Hyprland machine `systemctl --user show-environment` lists
  `WAYLAND_DISPLAY`, `DISPLAY` and `DBUS_SESSION_BUS_ADDRESS`. A service
  started before the desktop does not gain them later. With lingering enabled
  the user manager runs with nobody logged in
  ([loginctl](https://www.freedesktop.org/software/systemd/man/latest/loginctl.html)).
- **SSH:** the login has no desktop variables of its own. With X11 forwarding
  `DISPLAY` is set, and points at the *client's* screen, so a window would open
  on the wrong machine
  ([X(7)](https://www.x.org/releases/current/doc/man/man7/X.7.xhtml),
  [sshd(8)](https://man.openbsd.org/sshd.8)).
- **Container:** it has the display only if the socket and variables were
  passed in. Even then, a terminal started there runs in the container.
- **WSL 2:** WSLg shows Linux X11 and Wayland windows on the Windows desktop
  ([Microsoft Learn](https://learn.microsoft.com/en-us/windows/wsl/tutorials/gui-apps)).

A program can ask logind whether the user has a graphical session:
`sd_uid_get_display()` returns the user's oldest graphical session, or the
oldest open session if none is graphical, so its type must be checked with
`sd_session_get_type()`
([sd_uid_get_display](https://www.freedesktop.org/software/systemd/man/latest/sd_uid_get_state.html),
[sd_session_get_type](https://www.freedesktop.org/software/systemd/man/latest/sd_session_is_active.html)).

### Knowing that it opened

- Success at starting the process says nothing about the window.
- Where the process stays with the window, an early exit is evidence of
  failure. foot exits with 230 for its own failures and otherwise with the
  command's code (foot(1)). Observed with no display: "failed to connect to
  wayland; no compositor running?" and exit code 230.
- Where a server owns the window, the launcher can exit with 0 once it has
  asked: `footclient --no-wait` does (footclient(1)).
- The draft specification leaves open whether the process waits
  ([README](https://github.com/Vladimir-csp/xdg-terminal-exec#desktop-entry-for-a-terminal)).
  So with the user's default terminal, exit code and timing have no fixed
  meaning.

## macOS

### Choosing the terminal

No system setting named "default terminal" was found: Apple's
[Terminal settings page](https://support.apple.com/guide/terminal/trmlstrtup/mac)
(macOS 27) has none. What exists is the default app for a file type:

- iTerm2's "Make iTerm2 Default Term" makes it the default for `.command`,
  `.tool`, `.zsh`, `.csh` and `.pl` files
  ([menu items](https://iterm2.com/documentation-menu-items.html)). In code it
  sets the shell role for `public.unix-executable`
  ([iTermLaunchServices.m](https://github.com/gnachman/iTerm2/blob/master/sources/System/iTermLaunchServices.m)).
- Ghostty's "set as default terminal" sets the same type
  ([AppDelegate.swift](https://github.com/ghostty-org/ghostty/blob/main/macos/Sources/App/AppDelegate.swift)).
- [WezTerm](https://github.com/wez/wezterm/blob/main/assets/macos/WezTerm.app/Contents/Info.plist)
  and [kitty](https://github.com/kovidgoyal/kitty/blob/master/setup.py)
  declare that they open that type and `.command` files.

A program can read the choice with
[`NSWorkspace.urlForApplication(toOpen:)`](https://developer.apple.com/documentation/appkit/nsworkspace),
which takes a file URL or a content type.

### Way 1: open a `.command` file

[`open file`](https://keith.github.io/xcode-man-pages/open.1.html) acts like a
double-click and uses the default app for the file (this link is a copy of
Apple's manual page). It respects the user's choice, and is the only way found
that does so without knowing the app.

- **Command and directory:** only a file is passed, so the caller writes an
  executable script, with shell quoting, that changes directory and runs the
  command. Something must delete the file later. Ghostty starts in the file's
  own directory; what Terminal does is **unconfirmed**.
- **It runs inside the user's shell.** iTerm2 and Ghostty type
  `<file>; exit` into the user's shell
  ([iTermApplicationDelegate.m](https://github.com/gnachman/iTerm2/blob/master/sources/AppKit/iTermApplicationDelegate.m),
  [AppDelegate.swift](https://github.com/ghostty-org/ghostty/blob/main/macos/Sources/App/AppDelegate.swift)).
  Ghostty's source says Terminal does the same.
- **It can stop at a question.** iTerm2 asks "OK to run ...?", which the user
  can silence for good. Ghostty asks "Allow Ghostty to execute ...?" every
  time. Until somebody at the machine answers, nothing runs.
- **It may be a tab.** iTerm2 opens a tab, a window or a split pane according
  to its settings (same source).

### Way 2: Apple events

| App | Request | Command form |
| --- | --- | --- |
| Terminal | `do script` in its [AppleScript dictionary](https://support.apple.com/guide/terminal/automate-tasks-using-applescript-and-terminal-trml1003/mac) | Text for the shell, so it must be shell-quoted and then AppleScript-quoted |
| [iTerm2](https://iterm2.com/documentation-scripting.html) | `create window with default profile command "..."` | A command string; returns the window |
| [Ghostty 1.3+](https://ghostty.org/docs/features/applescript) | `new window with configuration` | `command`, `initial working directory` and `environment variables` fields; returns the window |

AppleScript's [`quoted form of`](https://developer.apple.com/library/archive/technotes/tn2065/_index.html)
quotes one string for a shell.

- The app is named, so the user's default is not used unless looked up first,
  and each terminal needs its own script.
- macOS asks the user to allow one app to control another
  ([Apple Support](https://support.apple.com/guide/mac-help/allow-apps-to-automate-and-control-other-apps-mchl108e1718/mac),
  [Ghostty](https://ghostty.org/docs/features/applescript)). The prompt shows
  on the Mac's own screen, so a remote user cannot answer it.
- An app that sends Apple events needs
  [`NSAppleEventsUsageDescription`](https://developer.apple.com/documentation/bundleresources/information-property-list/nsappleeventsusagedescription),
  and with the hardened runtime the
  [Apple Events entitlement](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.automation.apple-events).
  How this applies to a plain command-line program, and which program the
  prompt names, is **unconfirmed**.

### Way 3: start the app with arguments

`open -na App --args ...` starts a new instance and passes the arguments
unread ([open(1)](https://keith.github.io/xcode-man-pages/open.1.html)).
[Ghostty](https://github.com/ghostty-org/ghostty/blob/main/src/main_ghostty.zig)
and [kitty](https://sw.kovidgoyal.net/kitty/invocation/) document this form.
No documentation was found that Terminal or iTerm2 take a command this way.
iTerm2's `iterm2:` URLs can carry a command but always show a dialog first
([URL scheme](https://iterm2.com/documentation-url-scheme.html)).

### Reaching the desktop

Apple's fullest account is
[Technical Note TN2083](https://developer.apple.com/library/archive/technotes/tn2083/_index.html).
It is old and archived, and no newer replacement was found.

- To use the window server reliably, a process must belong to a graphical
  login session. An SSH login gets a separate, non-graphical one.
- It says a process outside the session can partly work if it runs as root or
  as the user at the console, warns against relying on it, and says Apple
  planned to remove it. Whether `open` over SSH works on current macOS is
  **unconfirmed**.
- A launchd agent of session type `Aqua`, the default type, has full graphical
  access. `StandardIO` agents run only in non-graphical logins, `Background`
  agents in a per-user context outside any login, and daemons outside both.
- [`launchctl asuser`](https://keith.github.io/xcode-man-pages/launchctl.1.html)
  runs a command in the context of a user's session. The privileges it needs
  are **unconfirmed**.

A program can test for a session:
[`CGSessionCopyCurrentDictionary()`](https://developer.apple.com/documentation/coregraphics/cgsessioncopycurrentdictionary())
returns `NULL` outside a graphical session, and `SessionGetInfo` has a
`sessionHasGraphicAccess` flag (TN2083).

### Knowing that it opened

- [`NSWorkspace`](https://developer.apple.com/documentation/appkit/nsworkspace)
  open calls report the running app or an error to a completion handler. That
  covers the app, not the window or the command.
- iTerm2 returns "handled" even when the user cancels its question (source
  above), so a refused `.command` file looks like success.
- Apple events are the only way here that returns the new window or tab.

## Windows

### Way 1: `CreateProcess` with `CREATE_NEW_CONSOLE`

The new process gets
[its own console](https://learn.microsoft.com/en-us/windows/console/creation-of-a-console),
which means a new console window. Windows then picks the terminal.

**The default terminal is respected.** The system's console host looks up the
user's choice and hands the session to it
([specification](https://github.com/microsoft/terminal/blob/main/doc/specs/%23492%20-%20Default%20Terminal/spec.md)).

- The setting exists on all Windows 11 versions, and on Windows 10 22H2 since
  the update of 23 May 2023
  ([Microsoft Learn](https://learn.microsoft.com/en-us/windows/terminal/install#set-your-default-terminal-application)).
  From Windows 11 22H2 the default is Windows Terminal
  ([Microsoft Support](https://support.microsoft.com/en-us/windows/command-prompt-and-windows-powershell-6453ce98-da91-476f-8651-5c14d5777c20)).
- It is stored in `HKCU\Console\%%Startup` as `DelegationConsole` and
  `DelegationTerminal` (specification). A caller need not read it.
- **No hand-over happens** in session 0, on an invisible window station, with
  `CREATE_NO_WINDOW`, or when the start information asks for a hidden or
  minimised window. If the hand-over fails, the error is only logged and the
  ordinary console host carries on
  ([IoDispatchers.cpp](https://github.com/microsoft/terminal/blob/main/src/server/IoDispatchers.cpp)).

**Command and directory.**
[`CreateProcessW`](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createprocessw)
takes one string, which the new program splits itself. Quoting follows that
program's rules, usually those of
[`CommandLineToArgvW`](https://learn.microsoft.com/en-us/windows/win32/api/shellapi/nf-shellapi-commandlinetoargvw),
with special treatment of backslashes before a quotation mark. The directory
is a separate parameter, `lpCurrentDirectory`, and needs no quoting. No shell
is involved.

### Way 2: `wt.exe`

`wt [options] [command]` opens Windows Terminal whatever the default is
([command line](https://learn.microsoft.com/en-us/windows/terminal/command-line-arguments)).

- `-d` sets the directory and the command follows the options.
- **`;` separates `wt` commands**, so a `;` in the command must be written
  `\;`. The split is applied to every argument
  ([AppCommandlineArgs.cpp](https://github.com/microsoft/terminal/blob/main/src/cascadia/TerminalApp/AppCommandlineArgs.cpp)).
- It opens a new window by default, but the user's
  [`windowingBehavior`](https://learn.microsoft.com/en-us/windows/terminal/customize-settings/startup#new-instance-behavior)
  setting can make it a tab. `-w -1` always asks for a new window.
- Windows Terminal runs one instance per user, with a separate one for
  elevated use
  ([WindowEmperor.cpp](https://github.com/microsoft/terminal/blob/main/src/cascadia/WindowsTerminal/WindowEmperor.cpp)).
  The command is therefore not a child of the caller.
- It is a separate app
  ([installation](https://learn.microsoft.com/en-us/windows/terminal/install)),
  so a caller has to handle its absence.

### Reaching the desktop

- Only the interactive window station, `WinSta0`, can show windows, and each
  logon session has its own
  ([Window Stations](https://learn.microsoft.com/en-us/windows/win32/winstation/window-stations)).
- **Services** run in session 0, which does not support interaction with the
  user
  ([service changes](https://learn.microsoft.com/en-us/windows/win32/services/service-changes-for-windows-vista)).
  Whether `CREATE_NEW_CONSOLE` still succeeds there, with nothing visible, is
  **unconfirmed**, so its success should not be read as proof of a window.
- **SSH:** the OpenSSH server runs as a service, so its processes should be in
  session 0. This follows from the point above; no Microsoft page stating it
  was found, so it is **unconfirmed**. Its source also puts each login's
  processes in a job that is killed on close, though breaking away is allowed
  ([w32-doexec.c](https://github.com/PowerShell/openssh-portable/blob/latestw_all/contrib/win32/win32compat/w32-doexec.c)).
- **Crossing into the user's session** needs a privileged service:
  [`WTSQueryUserToken`](https://learn.microsoft.com/en-us/windows/win32/api/wtsapi32/nf-wtsapi32-wtsqueryusertoken)
  requires LocalSystem, and
  [`CreateProcessAsUserW`](https://learn.microsoft.com/en-us/windows/win32/api/processthreadsapi/nf-processthreadsapi-createprocessasuserw)
  then needs the desktop named as `winsta0\default`. A scheduled task with
  [`TASK_LOGON_INTERACTIVE_TOKEN`](https://learn.microsoft.com/en-us/windows/win32/api/taskschd/ne-taskschd-task_logon_type)
  runs only in an existing interactive session of a logged-on user.
- **Containers** do not support graphical programs
  ([Microsoft Learn](https://learn.microsoft.com/en-us/virtualization/windowscontainers/quick-start/lift-shift-to-containers)).

A program can test itself as the console host does: session 0 means no, and
otherwise the window station must have the `WSF_VISIBLE` flag
(IoDispatchers.cpp above).

### Knowing that it opened

- `CreateProcess` returns before the new process has finished starting (its
  documentation, above). A missing program or directory fails at once; a
  missing DLL shows only as an early exit.
- With `CREATE_NEW_CONSOLE` the caller holds a handle to the command itself,
  so it can see it exit. It is not told which terminal took the window.
- `wt.exe` hands its command line to the running instance and exits with 0,
  and does so even when its retries run out
  ([WindowEmperor.cpp](https://github.com/microsoft/terminal/blob/main/src/cascadia/WindowsTerminal/WindowEmperor.cpp)).
  Exit code 0 is not evidence of a window.

## Unconfirmed

1. macOS: whether `open` or an Apple event works from SSH on current versions
   when the same user is logged in at the screen.
2. macOS: which program the Automation prompt names for a command-line sender,
   and what happens when nobody is there to answer.
3. macOS: Terminal's own behaviour with a `.command` file: starting directory,
   window or tab, and any prompt.
4. macOS: whether making an app the handler for `public.unix-executable` also
   covers `.command` files. iTerm2's documentation implies it does.
5. macOS: what privileges `launchctl asuser` needs.
6. Windows: that processes started over OpenSSH run in session 0, and what
   `CREATE_NEW_CONSOLE` and `wt.exe` return there.
7. Windows: whether a console handed to Windows Terminal obeys
   `windowingBehavior`, and so can open as a tab.
8. Linux: which desktops and distributions install `xdg-terminal-exec` by
   default, and any common rule for `$TERMINAL`.
9. All: what each terminal does when the working directory does not exist.
