# How a script interpreter starts as a transport plugin on Windows

Measured on 2026-12-12 for [Test on Windows how a script interpreter starts as a transport plugin](https://github.com/jackgeek/climon2/issues/980). The decision that waits on it is [Decide whether a Windows plugin may be a script run by a named interpreter](https://github.com/jackgeek/climon2/issues/979).

Everything here was run, not read. The probe is in `probes/windows-script-interpreter/`; each run's raw output is a `.jsonl` file under its `results/` folder, and `scripts/brief.py` prints a digest of a folder.

## The result in one table

"The plugin start" is the start fixed by the Windows decision: `CreateProcessW` by full path, three pipes, a handle list naming only them, `CREATE_NO_WINDOW`, and a kill-on-close job with no breakaway. The script starts `ping -n 120 127.0.0.1` as its own child (the "grandchild").

| Install | Name started | Starts, job in the attribute list | Starts, suspended then assigned | Which process answers | In the host's job | Alive 1 s after the host terminates the job, or after the host is killed |
| --- | --- | --- | --- | --- | --- | --- |
| No Python (Microsoft's stub) | `python`, `python3` | yes | yes | none: exits 9009 | the stub: yes | nothing |
| Classic 3.13.17 | real `python.exe` | yes | yes | the started process | all | nothing |
| Classic 3.13.17 | `py` | yes | yes | a child `python.exe` | all | nothing |
| Store 3.13 (Python 3.13.14) | `python`, `python3`, package `python3.13.exe` | yes | yes | the started process | Python: yes. Grandchild and console host: **no** | **the grandchild and the console host** |
| Install manager 26.5, runtime 3.14.11 | `python`, `python3`, `py` | yes | yes | a child, the real `python.exe` | launcher: yes. Real Python, grandchild, console host: **no** | **the grandchild and the console host** (the real Python ends with its launcher) |
| Install manager 26.5, runtime 3.14.11 | `%LOCALAPPDATA%\Python\bin\python3.14.exe` | yes | yes | the started process | all | nothing |
| Install manager 26.5, no runtime of its own | `python` | not run | yes | a child: the classic 3.13.17 it found in the registry | launcher only | the grandchild and the console host |
| Node 26.13.1 | `node` | yes | yes | the started process | all | nothing |
| Hosted `windows-2025`: Python 3.12.10, `py`, Node | `python`, `python3`, `py`, `node` | yes | yes | as the classic rows | all | nothing |

With no job at all, every start also works, and nothing ends when the host's (empty) job is terminated.

**Closing only stdin.** Every Python script saw end-of-file and exited within a second, through `py`, through the Store alias and through the install manager's launchers. Its grandchild stayed alive, as the script intends. Node also saw end-of-file, but its grandchild ended with it (see Node below).

## The machine

- Windows 11 Pro 25H2, build 26200.10251. App Installer 1.30.319.0.
- UAC is off (`EnableLUA` is 0): every process of the user has a full administrator token at high integrity.
- The probe host was not in a job itself, so nesting inside an outer job was not exercised.
- Already installed, and left alone: Python 3.13.17 from `winget`'s `Python.Python.3.13` (the classic installer with the `PATH` option on) in `%LOCALAPPDATA%\Programs\Python\Python313`, its `py.exe` in `%LOCALAPPDATA%\Programs\Python\Launcher`, and Node 26.13.1 in `C:\Program Files\nodejs`. The gate does not use this Python; it has its own in `C:\c2runner\python313`.
- The tool shell that ran the probe sets `PYTHONIOENCODING=utf-8:surrogateescape`. The driver script removes it, or every Python result would wrongly show UTF-8.

## Measurements

### 1. What a `PATH` walk finds

The system part of `PATH` comes first, then the user part. `WindowsApps` is the fifth user entry, after the two Python folders, the launcher folder and `.cargo\bin`. Full lists are in each `results/<install>/path.txt`, and every hit with its reparse data in `pathwalk.json`.

- **`python.exe`:** the classic `python.exe` (105,696 bytes, an ordinary file), then `WindowsApps\python.exe`.
- **`python3.exe`:** only `WindowsApps\python3.exe`. A classic install has no `python3.exe`.
- **`py.exe`:** the classic launcher. With the install manager present, `WindowsApps\py.exe` is a second, later hit.
- **`node.exe`:** `C:\Program Files\nodejs\node.exe`, on the system part.
- **Every `WindowsApps` hit** has length 0, attributes `0x420` (archive, reparse point) and tag `0x8000001B` (`IO_REPARSE_TAG_APPEXECLINK`). Its data holds the package family, the entry point and the real executable:

| State | `python.exe` and `python3.exe` point to |
| --- | --- |
| No Store Python | `Microsoft.DesktopAppInstaller_…!PythonRedirector`, `…\AppInstallerPythonRedirector.exe` |
| Store Python 3.13 | `PythonSoftwareFoundation.Python.3.13_…!Python`, `…\python3.13.exe`; also `python3.13.exe` |
| Store Python 3.13 and the install manager | still Store Python; the manager adds only `py.exe` and `pymanager.exe` |
| Install manager alone | `PythonSoftwareFoundation.PythonManager_…!Python.Exe` and `!Python3.Exe`, `…\python.exe` and `…\python3.exe` |

So the stub can be told from a real Python without running it: its reparse data names `AppInstallerPythonRedirector.exe`.

### 2. The file check on each hit

Read without following the link. "Passes" means items 6 and 7 of the Windows decision (owner, and nobody else with more than read and execute), setting item 8 aside.

| Hit | Owner | Items 6 and 7 |
| --- | --- | --- |
| Classic `python.exe` and its folder | Administrators; the user | pass |
| Classic `py.exe` and its folder | the user | pass |
| `node.exe` and its folder | SYSTEM | pass |
| A `WindowsApps` alias and the `WindowsApps` folder | Administrators | pass |
| The real executable behind an alias, and its folder under `C:\Program Files\WindowsApps` | SYSTEM | pass |
| Hosted runner: `C:\hostedtoolcache\windows\Python\3.12.10\x64\python.exe` and its folder | SYSTEM; Administrators | **fail**: Authenticated Users have modify (`0x001301BF`) |
| Hosted runner: `python3.exe` beside it | Administrators | **fail**, and it is a symlink to `python.exe` |

An ordinary open of an alias fails with error 1920. Item 8 (no reparse point) refuses every alias.

### 3. Starting

Every name on every install started in all three variants: the job in the attribute list, suspended then assigned then resumed, and no job. No Win32 error was seen. This includes the stub, the Store Python alias, the Store package's `python3.13.exe` by full path, and the install manager's aliases.

### 4. The conversation

- **Arguments and folders.** `sys.argv` is `[<script's full path>, "serve"]`, the working directory is the one the host gave, and `sys.path[0]` is the script's folder. The script has no extension and a `#!` first line; Python and Node both run it.
- **`sys.executable`.** Classic: the real `python.exe`, also under `py`. Store: `%LOCALAPPDATA%\Microsoft\WindowsApps\PythonSoftwareFoundation.Python.3.13_qbz5n2kfra8p0\python.exe`, not the path that was started. Install manager: `%LOCALAPPDATA%\Python\pythoncore-3.14-64\python.exe`.
- **As Python starts it** (3.12.10, 3.13.14, 3.13.17 and 3.14.11 alike): stdin and stdout use `cp1252`. Every line ends `0d 0a`. The request's `é` (sent as `c3 a9`) is read as `Ã©`. Printing `é→` raises `UnicodeEncodeError`, because `→` is not in the code page; nothing is written for that line.
- **After `reconfigure(encoding="utf-8", newline="\n")` on stdin and stdout:** lines end `0a`, the request is read correctly, and `é→` arrives as `c3 a9 e2 86 92 0a`.
- **Node:** LF and UTF-8 with no extra step.

### 5. Which process is the plugin

- **Real `python.exe`, Store Python, the `bin` launcher, Node:** the started process answers. Its children are a console host (`conhost.exe`) and the grandchild.
- **Classic `py.exe`:** `py.exe` → `python.exe` → grandchild.
- **Install manager's `python`, `python3`, `py`:** the launcher in `C:\Program Files\WindowsApps\PythonSoftwareFoundation.PythonManager_26.5.240.0_x64__qbz5n2kfra8p0\` → the real `python.exe` → grandchild.
- **The `bin` launcher** (`%LOCALAPPDATA%\Python\bin\python3.14.exe`, 644,608 bytes, an ordinary file) runs Python inside itself: there is no second process.

### 6. Job membership

- **Classic Python, classic `py`, the `bin` launcher, Node:** every process is in the host's job.
- **Store Python:** Python is in the host's job. The grandchild and the console host are in no job at all.
- **Install manager aliases:** only the launcher is in the host's job. The real Python is in another job (the launcher's own). The grandchild and the console host are in no job.
- **With no host job:** the stub, Store Python and the manager's launchers are still in some job, which Windows gives a packaged program. Classic `py` puts its child Python in a job of its own. Node is in a job too.

### 7. Ending

Alive one second later:

| Install | The host terminates the job | The host is ended with `TerminateProcess` | The host closes only stdin |
| --- | --- | --- | --- |
| Classic Python, `py`, `bin` launcher | nothing | nothing | the grandchild and console host, until the job is terminated |
| Store Python | grandchild, console host | grandchild, console host | grandchild and console host; terminating the job afterwards does not end them |
| Install manager aliases | grandchild, console host | grandchild, console host | the same as Store Python |
| Node | nothing | nothing | nothing: the grandchild ended with Node |

The script saw end-of-file in every case, including through both kinds of launcher.

### 8. Windows

No visible window appeared for an interpreter, a launcher's child or a grandchild on any install. Two runs recorded a new visible window of `explorer.exe` (the taskbar), which is not in the tree.

### 9. Handles

Neither the answering process nor the grandchild held a handle to the marker file on any install. A control run without the handle list found the marker in Python (handle `0x110`), so the check can see a leak.

### 10. The stub

- **Exit code:** 9009.
- **Text:** `Python was not found; run without arguments to install from the Microsoft Store, or disable this shortcut from Settings > Apps > Advanced app settings > App execution aliases.` followed by CR LF, on **stderr**. Nothing on stdout.
- **Time:** the text arrived between 91 and 324 ms after the start, and the process had exited by then.
- **No window and no Store.** No new process appeared outside the tree.
- **Reparse data:** names `AppInstallerPythonRedirector.exe` (see measurement 1).

### 11. First use of the install manager

Not measured as the ticket meant it. With no runtime of its own, the manager's `python` alias found the classic 3.13.17 through the registry and ran the script with it, in 128 ms, with nothing extra on stdout and no download. A machine with no Python at all could not be made here without removing the VM's classic Python, which the ticket protects.

Two things were seen on the way:

- The first `pymanager list` after installing printed a banner starting "Python install manager was successfully updated to 26.5." That command ran before the first alias start, so the probe cannot say whether the banner would have landed on a plugin's stdout.
- `py install 3.14` ended with "Global shortcuts directory is not on PATH", naming `%LOCALAPPDATA%\Python\bin`. The manager does not add that folder to `PATH` itself.

### 12. File redirection

- **The ticket's case** (the host makes the folder and `a.txt`; the script writes `b.txt` beside it): Store Python read `a.txt` and wrote `b.txt` at the real path. Nothing was redirected.
- **A new folder:** Store Python made `%LOCALAPPDATA%\climon2-probe-new` and wrote `c.txt` in it. The folder and file exist only under `%LOCALAPPDATA%\Packages\PythonSoftwareFoundation.Python.3.13_qbz5n2kfra8p0\LocalCache\Local\`, and Python's own `realpath` reports that path. This run used `python -c`, not the plugin start.
- **Install manager runtime:** `b.txt` at the real path.

So redirection follows the folder, not the file: a file written into a folder that already exists outside the package lands at the real path.

### 13. Node

Covered in the tables above. One thing differs from Python: Node is in a job of its own making, and a child started with `spawn` ends when Node exits, even after `unref()` and with no host job. A Node plugin would need `detached: true` to leave a child behind.

### 14. The hosted runner

`windows-2025` (Windows build 26100.33828, App Installer 1.26.510.0):

- `python.exe` and `python3.exe` are first found in `C:\hostedtoolcache\windows\Python\3.12.10\x64`; `python3.exe` there is a symlink to `python.exe`. The stub aliases are later hits.
- `py.exe` is `C:\Windows\py.exe`. `node.exe` is `C:\Program Files\nodejs\node.exe`.
- The tool cache fails the file check (measurement 2). `C:\Windows\py.exe` and `node.exe` pass.
- All four names start and behave as the classic rows, with CR LF and `cp1252` until `reconfigure`.

### The standard-user repeat

**Not measured.** Every result above is from an administrator token with UAC off. Three ways were tried:

- **A temporary account made from the desktop session:** refused by the session's permission check.
- **The gate's standard-user test account, from a job on the VM's own runner, with `Start-Process -Credential`:** the process ended at once with `0xC0000142`. The runner is a service in session 0, and a process started there under another logon cannot reach a desktop.
- **The same account through a scheduled task:** the task registered but never ran (result `0x41303`).

The gate's own cross-account test only impersonates that account; it never starts a process as it. The scripts for the attempts are `scripts/runner-standard-user.ps1` and `scripts/as-standard-user.ps1`. The measurement needs a standard user logged on at the desktop.

## Contradictions

With "What reading found" in the ticket:

- **Fact 3.** `winget`'s classic package does add Python to `PATH`. The installer's own default was not run: the "default options" row is this install with the Python folders taken off `PATH`, where `python` reaches the alias and `py` works.
- **Fact 5.** With no runtime of its own, the install manager did not install one: it used the classic Python it found.
- **Fact 7.** Store Python did not redirect a new file in an existing folder; it redirects new folders.
- **The measurement list** assumes a script can leave its grandchild running by exiting. A Node script cannot without `detached: true`.
- **Facts 1, 2, 4, 6 and 8** held. Fact 2's open points: the exit code is 9009 and the stream is stderr.

With pull request 395's measurement, quoted in the ticket:

- Giving the job in the attribute list did **not** fail with error 5 for any packaged program here: the stub, Store Python by alias and by package path, and the install manager's aliases all started. The error seen for Store PowerShell does not carry over.
- Programs started by a Store program being in no job **does** carry over, to Store Python and to the install manager's aliases.

With [Define the Windows differences for transport plugins](https://github.com/jackgeek/climon2/issues/939):

- **Item 14** ("the plugin and every program it starts die when the host exits or crashes") does not hold for a script run by Store Python or through an install manager alias: the programs the script starts are in no job and outlive the job and the host.
- **Item 18** held: no window appeared.
- **Items 17 and 20** held: no handle leaked, and stdin closing arrives as end-of-file, through launchers too.
- **Item 8** would refuse every `WindowsApps` alias, and also the hosted runner's `python3.exe`. **Item 7** would refuse the hosted runner's Python.

## What was changed on the VM

- **Installed and removed:** the Store's Python 3.13 package (3.13.3824.0). It had to go so that the install manager owned the `python` aliases.
- **Installed and left, with the owner's agreement:** the Python install manager 26.5.240.0 and its runtime 3.14.11 in `%LOCALAPPDATA%\Python`.
- **A side effect:** `WindowsApps\python.exe` and `python3.exe` now point to the install manager, not Microsoft's stub. `python` still reaches the classic 3.13.17, which is earlier on `PATH`; `python3` now starts 3.14.11 where it used to print "Python was not found".
- No account was added. The classic Python, its launcher and Node were not touched.
- A scheduled task named `climon2-probe-980` was registered for the gate's standard-user test account and removed again. Registering it may have given that account the right to log on as a batch job.
