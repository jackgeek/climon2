# Handing the default browser a one-time secret: findings

Research for
[Find how a command can hand the default browser a one-time secret that no other OS user can read (#2269)](https://github.com/jackgeek/climon2/issues/2269),
part of
[Chart the terminal interface for c2 web with pairing built in (#2265)](https://github.com/jackgeek/climon2/issues/2265).
It records facts only. Whether `c2 web` gets an action that opens this
machine's browser already paired is decided on #2270.

Everything here was read from the sources listed at the end, on 2026-12-25.
Nothing was measured on a real machine. "Not established" marks what the
sources did not settle.

## The question

A command wants to open the user's default browser at a loopback address and
give the page a one-time secret. The secret should appear in:

1. no process arguments that another OS user can read,
2. no file another OS user can read,
3. no browser history entry,
4. no request's address.

## Short answer

- **No platform's opener keeps a secret in the address out of process
  arguments.** On Linux and Windows the address becomes an argument of the
  browser's own process, whatever opener is used. On macOS the address
  reaches the browser as an Apple event, not as an argument, but only when
  the command calls Launch Services itself; the `open` tool puts it in its
  own arguments.
- **Who can read those arguments differs.** On Linux and macOS, by default,
  every OS user can. On Windows, by default, another standard user cannot;
  an administrator can.
- **The established fix is a private redirect file** (Jupyter, since
  notebook 5.7.3): the arguments hold only a file's path, and the file holds
  the secret. It meets goals 1 and 2. It does not work with every browser:
  a sandboxed browser may be unable to read the file, and the program that
  opens `.html` files may not be the default browser.
- **A secret in the fragment meets goal 4** and is never in a `Referer`.
  **Goal 3 is not met by removing the fragment in script**: Firefox keeps
  the first address in its history. Chromium and Safari: not established.
  A one-time code that is already used when it reaches history is worth
  nothing there ([THR-03](../for-humans/threat-model.md#thr-03)).
- **A launch with no secret is possible** and is what OAuth for native apps
  and the device flow do: the browser is opened at a plain address, and the
  proof travels by another route. Without a secret, the web monitor can tell
  the launched browser from another local visitor only by the user comparing
  a number, or by asking the OS who owns the connection, which has limits of
  its own (below).

## What each opener exposes

### Linux

- `xdg-open` is a shell script that takes the address as its argument and
  hands it to the desktop's own opener (`gio open`, `kde-open`, `exo-open`)
  as an argument, or finds the handler's desktop file itself
  [xdg-open]. The handler's `Exec` line receives the address through the
  `%u` or `%U` field code, "passed as a separate argument to the executable
  program" [desktop-entry]. So the address is in the arguments of two or
  three short-lived processes and then of a browser process.
- The desktop portal (`org.freedesktop.portal.OpenURI`) takes the address in
  a D-Bus call on the user's session bus, not in arguments, and takes a
  local file as a file descriptor (`OpenFile`); `OpenURI` refuses `file://`
  addresses [portal-openuri]. `xdg-open` uses the portal only inside a
  Flatpak or Toolbx environment [xdg-open]. The portal then starts the
  handler like any other launcher, so the browser's arguments still hold the
  address. A command that calls the portal itself removes only the
  intermediate processes. The portal documentation does not say how the
  chosen application is started; the statement about its arguments rests on
  the desktop entry specification.
- **Who can read arguments.** `/proc/<pid>/cmdline` holds a process's
  arguments. With the default mount option `hidepid=off`, "everybody may
  access all /proc/<pid>/ directories" [kernel-proc]. With
  `hidepid=noaccess` or `invisible`, "users may not access any /proc/<pid>/
  directories but their own" and "sensitive files like cmdline, sched*,
  status are now protected against other users"; a `gid=` option names a
  group that is exempt [kernel-proc]. `hidepid` is set by the machine's
  administrator. climon2 cannot rely on it.
- A process can overwrite its own argument strings after it starts
  [proc-cmdline]. That helps only a program holding its own secret. Here the
  secret would be in the browser's arguments and in the opener's, which
  climon2 does not control, and it is readable from the moment each starts.

### macOS

- Launch Services delivers an address to the application as a "get URL"
  Apple event (`'GURL'`), and a document as an "open document" event
  (`'odoc'`), after starting or activating the application
  [launch-services]. The address is not an argument of the browser. A
  command that calls Launch Services or `NSWorkspace` from its own process
  therefore puts the address in no process's arguments.
- The `open` tool is a separate process that takes the address as its
  argument, so the address is in `open`'s arguments while it runs. Python's
  `webbrowser` does this: `['/usr/bin/open', url]`. Its older method wrote a
  script to `osascript`'s standard input, which kept the address out of
  arguments, and is deprecated [py-webbrowser].
- **Who can read arguments.** The kernel returns a process's arguments only
  to the same OS user or to root [xnu-procargs]. `ps` is installed with the
  set-user-ID bit under `/bin` [adv-cmds-proj], so it reads as root and
  shows any user's arguments to anyone. It shows a process's environment
  only to root or that process's own user [adv-cmds-print]. So: arguments
  are readable by every OS user, the environment is not.

### Windows

- `ShellExecute` and `ShellExecuteEx` look up the handler registered for the
  file type or the address's scheme and run its command with the target
  substituted for `%1` [shell-launch] [uri-scheme]. The address is therefore
  on the browser process's command line. `start` is a `cmd.exe` built-in, so
  a command that runs `cmd /c start <address>` adds a `cmd.exe` process with
  the address on its command line too; calling `ShellExecuteEx` directly
  avoids that one. Python's `webbrowser` calls `os.startfile(url)`, which is
  `ShellExecute` [py-webbrowser].
- **Who can read a command line.** Reading it means opening the process, and
  "the system checks the requested access rights against the DACL in the
  process's security descriptor"; the default descriptor's access lists
  "come from the primary or impersonation token of the creator"; full access
  to another user's process needs `SeDebugPrivilege` [process-security].
  The default therefore keeps one standard user from reading another's
  command line and lets an administrator read it. The documentation read
  does not state the default access list entry by entry, so "another
  standard user cannot" is the documented design, not a measured result.
- **A second place it can land.** When the policy "Include command line in
  process creation events" is on, every new process's command line is
  written in plain text to the security event log (event 4688), and "any
  user with access to read the security events will be able to read the
  command line arguments". It is off by default [cmdline-audit]. Reading
  the security log needs administrator rights by default, which the threat
  model already puts outside it; the log does keep the value after the
  process has gone.

### Summary

| | Address in the opener's arguments | Address in the browser's arguments | Other OS users can read arguments by default |
|---|---|---|---|
| Linux, `xdg-open` | Yes | Yes | Yes, unless `/proc` is mounted with `hidepid` |
| Linux, portal called directly | No (D-Bus call) | Yes | Yes, as above |
| macOS, `open` | Yes | No (Apple event) | Yes |
| macOS, Launch Services called directly | No opener process | No (Apple event) | Nothing to read |
| Windows, `cmd /c start` | Yes | Yes | No for a standard user; yes for an administrator |
| Windows, `ShellExecuteEx` called directly | No opener process | Yes | As above |

## What established tools do

### Jupyter: a private redirect file

- Since notebook 5.7.3 Jupyter starts the browser "with a local file which
  redirects to the server address including the authentication token", and
  the changelog gives the reason: "This prevents another logged-in user from
  stealing the token from command line arguments and authenticating to the
  server" [jupyter-changelog].
- The file is `jpserver-<pid>-open.html` in Jupyter's runtime directory. The
  browser is opened at the file's `file:` address. The file is a small page
  whose `meta refresh` sends the browser to the server's address with
  `?token=...` in the query; its template says it exists for "passing the
  token without putting it in a command-line argument". It is deleted when
  the server stops [jupyter-serverapp] [jupyter-template].
- Jupyter creates the files it holds secrets in (its cookie secret and its
  server information file) with a helper that makes them mode `0600` and
  checks the mode before writing [jupyter-paths]. In the source read, the
  redirect file itself is opened with a plain `open(..., "w")`, not that
  helper [jupyter-serverapp]. Whether another OS user can read it then
  rests on the runtime directory's permissions. Not established for every
  platform.
- **What Jupyter's method does not give.** The token is a long-lived one,
  and it lands in the query of a request and in history. Jupyter's goal was
  goal 1 only.
- **Where it fails.** Jupyter has a setting to turn the file off, whose help
  text says: "some environments (like Windows Subsystem for Linux (WSL) and
  Chromebooks), launching a browser using a redirect file can lead the
  browser failing to load. This is because of the difference in file
  structures/paths between the runtime and the browser." With it off, the
  browser is launched "by using a URL and visible token (as before)"
  [jupyter-serverapp]. Sandboxed browsers are the other failure (next
  section).

### OAuth for native apps (RFC 8252): no secret through the launcher

- A command-line tool that signs in through the browser opens the browser at
  the authorization server and listens on a loopback port for the answer.
  The address it opens holds no secret. The secret (the authorization code)
  travels from the browser to the tool, in a loopback request
  [rfc8252 §7.3].
- The RFC's own security notes: loopback redirects "may be susceptible to
  interception by other apps accessing the same loopback interface on some
  operating systems", and the
  defence is PKCE: the tool keeps a secret it never sends to the browser,
  sends only its hash in the opened address, and proves knowledge of it
  afterwards, so an intercepted code is useless [rfc8252 §8.1]. The tool
  should listen on loopback only, and only while the request is open
  [rfc8252 §8.3].
- OAuth's current security practice lists "URLs stored/logged by browsers
  (history), proxy servers, and operating systems" as a known leak, says a
  value in a fragment "may also end up in the browser history", and
  recommends replay prevention as the countermeasure
  [rfc9700 §3, §4.3.1, §4.3.2].
- **How this maps.** In OAuth the party that must be proven is the tool, and
  it proves itself with a secret that stays in its own memory. For `c2 web`
  the party that must be proven is the browser, which has no channel to the
  terminal but the launch itself and the user's eyes.

### The device flow (RFC 8628, used by `gh auth login`): a code plus a comparison

- The tool shows a short code and opens the browser at a fixed address; the
  user types the code there. `gh auth login --web` does this, with an option
  to copy the code to the clipboard [gh-auth-login].
- The RFC allows an address that already contains the code
  (`verification_uri_complete`), "designed for non-textual transmission",
  and then requires the comparison: the server "SHOULD display the
  'user_code' to the user and ask them to verify that it matches", because
  the user no longer types it [rfc8628 §3.2, §3.3.1, §5.4]. It warns that
  short codes need rate limits [rfc8628 §5.1] and that someone who sees the
  code can finish first [rfc8628 §5.5].
- **How this maps.** This is climon2's existing shape: a code that only lets
  a browser ask, a limit on wrong guesses, and a number the user compares.
  The RFC treats a code in the opened address as acceptable only because the
  comparison stays.

### Tailscale on macOS: a same-user proof in a file

- Tailscale's macOS client serves its local API on a loopback TCP port. A
  client proves it is the same OS user by reading a token from a
  "sameuserproof" file that only that user can read, and presenting it
  [tailscale-safesocket]. This is the redirect file's idea without a
  browser: the secret moves through file permissions, never through
  arguments. It is evidence that file permissions are an accepted same-user
  proof, and it does not solve getting the value into a browser.

## A private redirect file and sandboxed browsers

- **Snap.** A snap browser reads the user's files through the `home`
  interface, which excludes hidden directories at the top of the home
  directory, and it has its own private `/tmp`. Canonical calls this "by
  design" [lp-1972762]. Jupyter's file under `~/.local/share/jupyter/`
  could not be opened by snap Firefox or Chromium on Ubuntu 22.04; a file
  under a non-hidden directory could [lp-1959417]. snapd 2.57 fixed it for
  Jupyter's own directory only [lp-1959417]. The wider report is still open
  [lp-1972762]. So, for a snap browser, the file must be under a non-hidden
  directory of the user's home, in a directory with mode `0700`; `/tmp`,
  `$XDG_RUNTIME_DIR`, `~/.cache` and `~/.local` do not work. Whether
  `$XDG_RUNTIME_DIR` is unreadable was not confirmed from a primary source;
  the reports name `/tmp` and hidden directories.
- **Flatpak.** A Flatpak application sees "no access to any host files"
  beyond its own, and `/tmp` is not shared unless asked for
  [flatpak-permissions]. Files reach it through the document portal:
  `flatpak run --file-forwarding` exports the named file or `file:` address
  "in the document store" and passes the application the exported path,
  with read and write permission, not kept afterwards [flatpak-run]. A
  Flatpak browser whose desktop file uses file forwarding should therefore
  open a redirect file from any directory. Not tested, and it depends on
  each browser's desktop file.
- **The file's handler may not be the default browser.** Opening a `file:`
  address or an `.html` file asks the OS for the handler of that file type.
  Opening an `http:` address asks for the handler of that scheme. These are
  separate settings on Linux (the `text/html` type and the
  `x-scheme-handler/http` type) and on Windows (the `.html` association and
  the `http` protocol). A redirect file can open in a different program from
  the default browser, including an editor.
- **Other environments.** WSL and Chromebooks, by Jupyter's own note
  [jupyter-serverapp]: the browser runs on another file system and cannot
  find the path.
- **Windows and macOS.** The user's temporary directory is inside their
  profile on Windows and is per user on macOS. No source read here states a
  case where the default browser there cannot open a file in it. Not
  established for a sandboxed browser from the Microsoft Store or Mac App
  Store.
- **What the file itself costs.** It is a file on disk holding the secret
  until it is deleted, readable by every program of the same OS user (inside
  the threat model's trust) and by root (outside the model). It must be
  created with its final permissions, never created open and narrowed
  afterwards. Its path enters the browser's history; the path is not a
  secret.

## Fragments, requests and history

- **Requests.** A fragment is never sent: "the fragment identifier is
  separated from the rest of the URI prior to a dereference" [rfc3986 §3.5].
  A `Referer` never contains one: a user agent "MUST NOT include the
  fragment and userinfo components" [rfc9110 §10.1.3]. Goal 4 holds for
  `<address>/#pair=<code>`.
- **Redirects carry a fragment along** when the new address has none
  [rfc9700 §4.1.3]. The web monitor issues no redirect to another site, so
  this does not apply today; it is a rule to keep.
- **History.** The address with its fragment is what the browser records
  for the visit. Removing the fragment in script replaces the tab's own
  session history entry. It does not reliably remove the first address from
  the browser's history database: in Firefox the replaced address is added
  and the original stays; the report has been open since 2012 and its
  maintainers note that this history is not covered by the specification
  [moz-753264]. Chromium and Safari: not established. Whether a browser's
  history sync sends the first address to the vendor: not established.
- **Session restore.** It restores the tab's session history entry, which
  after the replacement no longer holds the fragment. A crash between the
  page loading and the replacement would leave it. Not established from a
  primary source; it follows from the session entry being replaced.
- **What this means for a one-time code.** The browser's history is the
  user's own file, which no other OS user can read. A code that is used the
  moment the page loads is worthless in history afterwards. Goal 3 matters
  only for a secret that stays valid, or for the time before it is used.

## Passing no secret through the launcher

The launcher opens the plain address. Two ways exist to tie the browser
that arrives to the user at the terminal.

- **The user compares.** The page generates its key and shows the check
  number; the terminal shows the same number and the user approves. This is
  today's approval without the code. Nothing secret exists to leak. The
  limit: every visitor who can reach the port can ask at the same moment,
  another OS user included, so the comparison is the only barrier and the
  step is not "already paired". RFC 8628 keeps the comparison for the same
  reason [rfc8628 §5.4].
- **The OS says who connected.** A browser reaches the web monitor over
  loopback TCP. Peer credentials as on a Unix socket do not exist for TCP,
  but the OS can be asked afterwards who owns a connection:
  - Linux: the socket diagnostics interface returns each TCP socket's
    owner, "the socket owner UID" [sock-diag].
  - Windows: `GetExtendedTcpTable` with an owner class returns the process
    ID that owns each TCP endpoint [get-extended-tcp-table]; the process's
    user must then be looked up.
  - macOS: not established.

  Limits that hold on every platform:
  - It proves the OS user of the connecting process, not that the process is
    a browser, nor which page in it. The `Host` and `Origin` checks still
    have to keep hostile pages out.
  - A transport's local end (a tunnel client, an SSH forward) connects over
    loopback as the same OS user. Traffic it carries from elsewhere would
    pass an owner check. The threat model names "other OS users ... on a
    device running an SSH forward" as an adversary, so an owner check alone
    cannot be the proof while a transport is running.
  - The lookup happens after the connection is accepted and names a process
    by a number the OS reuses. The Windows documentation read does not say
    what an unprivileged caller sees for another user's endpoints.
  - A browser in another network namespace, a container or WSL reaches
    loopback through a relay process, if at all.

  No established tool was found that authenticates a browser this way.
  Tailscale's source shows the same-user proof it chose for loopback TCP on
  macOS is a file, not an owner lookup [tailscale-safesocket].

## The methods against the four goals

"Other users" means other OS users without administrator rights.

| Method | 1. Arguments | 2. Files | 3. History | 4. Request address |
|---|---|---|---|---|
| Open `<address>/#pair=<code>` with the platform's opener | Linux: readable by other users by default. macOS: readable while `open` runs; not present if Launch Services is called directly. Windows: not readable by other users by default | None | Recorded; Firefox keeps it after the page removes it | Never sent |
| Private redirect file, then the fragment | Path only | One file, private if created so; unreadable to some sandboxed browsers; may open in the wrong program | As above, plus the file's path | Never sent |
| Jupyter's redirect file as built | Path only | One file | Token recorded | Token in the query |
| Plain address, user compares the check number | No secret | None | No secret | No secret |
| Plain address, OS names the connection's owner | No secret | None | No secret | No secret; limits above |

## Not established

- Whether Chromium and Safari keep the first address in history after the
  page replaces it, and whether any browser's history sync sends it out.
- The exact default access list on a Windows process, and what
  `GetExtendedTcpTable` returns to an unprivileged caller for other users'
  endpoints.
- A way on macOS to learn the owner of a loopback TCP connection.
- Whether a snap browser can read `$XDG_RUNTIME_DIR`, and whether each
  Flatpak browser's desktop file uses file forwarding.
- Whether sandboxed browsers from the Microsoft Store or Mac App Store can
  open a file in the user's temporary directory.
- How the desktop portal starts the chosen handler, beyond what the desktop
  entry specification implies.
- Nothing here was run. Each platform claim is from documentation or source.

## Sources

- [xdg-open] xdg-utils, `scripts/xdg-open.in`:
  <https://gitlab.freedesktop.org/xdg/xdg-utils/-/blob/master/scripts/xdg-open.in>
- [desktop-entry] Desktop Entry Specification, "The Exec key":
  <https://specifications.freedesktop.org/desktop-entry/latest/exec-variables.html>
- [portal-openuri] XDG Desktop Portal, `org.freedesktop.portal.OpenURI`:
  <https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.OpenURI.html>
- [kernel-proc] Linux kernel documentation, "The /proc Filesystem", mount
  options: <https://docs.kernel.org/filesystems/proc.html>
- [proc-cmdline] Linux man-pages 6.20, `proc_pid_cmdline(5)`:
  <https://man7.org/linux/man-pages/man5/proc_pid_cmdline.5.html>
- [sock-diag] Linux man-pages, `sock_diag(7)`:
  <https://man7.org/linux/man-pages/man7/sock_diag.7.html>
- [launch-services] Apple, "Launch Services Concepts":
  <https://developer.apple.com/library/archive/documentation/Carbon/Conceptual/LaunchServicesConcepts/LSCConcepts/LSCConcepts.html>
- [xnu-procargs] Apple XNU, `bsd/kern/kern_sysctl.c`, `sysctl_procargsx`:
  <https://github.com/apple-oss-distributions/xnu/blob/main/bsd/kern/kern_sysctl.c>
- [adv-cmds-proj] Apple adv_cmds, project file, `ps` install mode:
  <https://github.com/apple-oss-distributions/adv_cmds/blob/main/adv_cmds.xcodeproj/project.pbxproj>
- [adv-cmds-print] Apple adv_cmds, `ps/print.c`:
  <https://github.com/apple-oss-distributions/adv_cmds/blob/main/ps/print.c>
- [shell-launch] Microsoft, "Launching Applications (ShellExecute,
  ShellExecuteEx, SHELLEXECUTEINFO)":
  <https://learn.microsoft.com/en-us/windows/win32/shell/launch>
- [uri-scheme] Microsoft, "Registering an Application to a URI Scheme":
  <https://learn.microsoft.com/en-us/previous-versions/windows/internet-explorer/ie-developer/platform-apis/aa767914(v=vs.85)>
- [process-security] Microsoft, "Process Security and Access Rights":
  <https://learn.microsoft.com/en-us/windows/win32/procthread/process-security-and-access-rights>
- [cmdline-audit] Microsoft, "Command line process auditing":
  <https://learn.microsoft.com/en-us/windows-server/identity/ad-ds/manage/component-updates/command-line-process-auditing>
- [get-extended-tcp-table] Microsoft, `GetExtendedTcpTable`:
  <https://learn.microsoft.com/en-us/windows/win32/api/iphlpapi/nf-iphlpapi-getextendedtcptable>
- [py-webbrowser] CPython, `Lib/webbrowser.py`:
  <https://github.com/python/cpython/blob/main/Lib/webbrowser.py>
- [jupyter-changelog] Jupyter Notebook changelog, 5.7.3:
  <https://jupyter-notebook.readthedocs.io/en/v6.5.4/changelog.html>
- [jupyter-serverapp] Jupyter Server, `jupyter_server/serverapp.py`
  (`use_redirect_file`, `browser_open_file`, `launch_browser`):
  <https://github.com/jupyter-server/jupyter_server/blob/main/jupyter_server/serverapp.py>
- [jupyter-template] Jupyter Server, `templates/browser-open.html`:
  <https://github.com/jupyter-server/jupyter_server/blob/main/jupyter_server/templates/browser-open.html>
- [jupyter-paths] Jupyter Core, `jupyter_core/paths.py` (`secure_write`,
  `jupyter_runtime_dir`):
  <https://github.com/jupyter/jupyter_core/blob/main/jupyter_core/paths.py>
- [lp-1959417] Launchpad bug 1959417, "browsers and other apps packaged as
  snaps can't read files under ~/.local/share/":
  <https://bugs.launchpad.net/ubuntu/+source/chromium-browser/+bug/1959417>
- [lp-1972762] Launchpad bug 1972762, Firefox snap cannot open files in
  `/tmp` or `~/.cache`:
  <https://bugs.launchpad.net/ubuntu/+source/firefox/+bug/1972762>
- [flatpak-permissions] Flatpak documentation, "Sandbox Permissions":
  <https://docs.flatpak.org/en/latest/sandbox-permissions.html>
- [flatpak-run] Flatpak command reference, `flatpak run --file-forwarding`:
  <https://docs.flatpak.org/en/latest/flatpak-command-reference.html>
- [rfc3986] RFC 3986, "Uniform Resource Identifier (URI): Generic Syntax":
  <https://www.rfc-editor.org/rfc/rfc3986>
- [rfc9110] RFC 9110, "HTTP Semantics":
  <https://www.rfc-editor.org/rfc/rfc9110>
- [rfc8252] RFC 8252, "OAuth 2.0 for Native Apps":
  <https://www.rfc-editor.org/rfc/rfc8252>
- [rfc8628] RFC 8628, "OAuth 2.0 Device Authorization Grant":
  <https://www.rfc-editor.org/rfc/rfc8628>
- [rfc9700] RFC 9700, "Best Current Practice for OAuth 2.0 Security":
  <https://www.rfc-editor.org/rfc/rfc9700>
- [gh-auth-login] GitHub CLI manual, `gh auth login`:
  <https://cli.github.com/manual/gh_auth_login>
- [moz-753264] Mozilla bug 753264, "history.replaceState creates NEW history
  items": <https://bugzilla.mozilla.org/show_bug.cgi?id=753264>
- [tailscale-safesocket] Tailscale, `safesocket/safesocket_darwin.go`:
  <https://github.com/tailscale/tailscale/blob/main/safesocket/safesocket_darwin.go>

Launchpad bugs and the Mozilla bug are the vendors' own trackers, cited for
what their maintainers state.
