# What the transport plugin decisions assume about Windows, measured

Measured on 2026-12-14 for [Test on Windows what the transport plugin decisions assume](https://github.com/jackgeek/climon2/issues/976). The decision under test is [Define the Windows differences for transport plugins](https://github.com/jackgeek/climon2/issues/939), with the three additions from [Decide whether a Windows plugin may be a script run by a named interpreter](https://github.com/jackgeek/climon2/issues/979).

Everything here was run, not read. The probe is in `probes/windows-plugin-assumptions/`; each run's raw output is a `.jsonl` file under its `results/` folder, and `scripts/brief.py` prints a digest of a folder. The interpreter measurements reuse the probe of issue 980 in `probes/windows-script-interpreter/`.

## Where it stands

| Item | Result |
| --- | --- |
| 1. Hidden console | **Holds.** |
| 2. Graceful stop of `ngrok` and `devtunnel` | **Holds:** each exits 0 within 100 ms of Ctrl+Break. `winget`'s `ngrok` could not be measured: ngrok refuses it as too old. |
| 3. Jobs | **Holds**, also with the host inside a job. |
| 4. Handles | **Holds.** |
| 5. Tailscale | Serve and Funnel **hold**. A second Windows user is refused with "Tailscale already in use by …", exit 1. Serve by a standard user who holds the client is **not measured.** |
| 6. OpenSSH ask-pass | **Holds.** |
| 7. SSH agent | **Holds**, also after a reboot. |
| 8. Credential Manager | **Holds**: works at the desktop, error 1312 over SSH. |
| 9. Provider programs | **Holds.** Both packaged `ngrok` builds are older than the ngrok plugin's minimum. |
| 10. The file check | **Holds.** |
| Added: a standard user at the desktop | **Holds** for classic Python and Node: everything is in the host's job and ends with it. The Store aliases and the install manager are **not measured** for a standard user. |
| Added: the install manager's MSI edition | Everything is in the host's job and ends with it. |
| Added: `python.exe` and `python3.exe` in the commands folder | The same as `python3.14.exe`: everything is in the host's job and ends with it. |

No measurement contradicts an item of the Windows decision. Three things were found that the decisions do not say; see "Found on the way".

## The machine

- Windows 11 Pro 25H2, build 26200.10251, a QEMU virtual machine. One user logged on, over Remote Desktop.
- UAC is off (`EnableLUA` is 0): every process of the user has a full administrator token at high integrity. There is no "standard prompt" for this user. Where a lesser token was wanted, `runas /trustlevel:0x20000` made one: the Administrators group is deny-only in it, and its integrity level is still high.
- Tailscale 1.104.7, connected. OpenSSH `OpenSSH_for_Windows_9.5p2, LibreSSL 3.8.2`. `devtunnel` 1.0.2214+1f0bfebb14. `ngrok` 3.3.1 from `winget` and 3.39.11-msix-stable from the Store.
- The probe's driver was in no job.

## Measurements

"The plugin start" is the start fixed by the Windows decision: `CreateProcessW` by full path, three pipes, a handle list naming only them, `CREATE_NO_WINDOW`, started suspended, assigned to a kill-on-close job with no breakaway, then resumed.

### 1. Hidden console

`results/console/`. The stand-in plugin starts four children of its own: A and B each as the head of a new process group in a nested job, C in the plugin's group with no job of its own, and D with `CREATE_BREAKAWAY_FROM_JOB`.

- The plugin has a console and no console window: `GetConsoleWindow` returns 0. It is not the driver's console.
- A, B and C share the plugin's console: `GetConsoleProcessList` in each lists the plugin and the others.
- One `conhost.exe` appears as a child of the plugin. No visible window appeared in any of 13 runs.
- `GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, A's process ID)` succeeded. Only A's handler ran. B, C and the plugin, which all had handlers, received nothing. A exited 1 to 2 ms later.

### 3. Jobs

`results/console/`, twelve runs: the host in no job, in a plain outer job and in a kill-on-close outer job, each with four endings.

- **Membership.** The plugin, its console host and all its children are in the host's job, including A, B and F, which are also in nested jobs.
- **Breakaway.** D's start fails with error 5 every time.
- **A nested job on its own.** Assigning a suspended child to a new job from inside the host's job succeeded every time. Terminating B's job ended B only; C and the plugin lived on.
- **The host terminates the job:** nothing alive one second later.
- **The host closes its only handle to the job:** nothing alive one second later.
- **The host is ended with `TerminateProcess`:** nothing alive one second later.
- **The host sends `stop` and closes stdin:** the plugin saw end-of-file and exited within 1 ms. C, F and the console host were still alive at that moment; terminating the job ended them. F had in fact ended a moment after the plugin, because the plugin held the only handle to F's nested job.
- All of this was the same with the host inside either kind of outer job.

### 4. Handles

`results/console/`. The host holds an inheritable file handle and an inheritable event handle that are not in the handle list.

- With the handle list, neither the plugin, its children nor its console host holds either object (43 to 67 handles examined in each).
- The control run without the handle list (`control-no-handle-list.jsonl`) finds both in the plugin, so the check can see a leak. The plugin's own children still hold neither, because the plugin starts them with a handle list too.

### 5. Tailscale

`results/tailscale/`. Each command was started from the plugin start as a provider child, left for 6 seconds, ended with `TerminateProcess`, and `tailscale serve status --json` was asked in a loop.

- **`serve --https=8443 http://127.0.0.1:18080`** and **`serve --tcp=18081 tcp://127.0.0.1:18080`** both start with no elevation prompt and appear under `Foreground` in the status. Three runs each with the full token, one each with the Administrators group deny-only.
- **Gone how soon.** The first status asked after the kill already answered `{}`. That answer arrived 11 to 17 ms after the kill in all eight runs.
- **Funnel, before it was enabled for the tailnet.** `tailscale funnel --https=8443 …` printed "Funnel is not enabled on your tailnet. To enable, visit: https://login.tailscale.com/f/funnel?node=…" and then **waited**; it did not exit. The status stayed `{}`. Those three runs were overwritten by the later ones; the text is quoted from them.
- **Funnel, enabled.** The same command starts with no elevation prompt, prints "Available on the internet:" and appears under `Foreground` with `AllowFunnel`. After the kill the first status answered `{}`, 22 ms later or sooner, in three runs.
- **A second Windows user's refusal** (`results/standard-user/tailscale*`, run as the standard account; see "A standard user"). Every command exits 1 within 190 ms and prints one line on stderr, nothing on stdout:
  - `serve --https=…` and `serve --tcp=…`: `error getting serve config: getting serve config: 401 Unauthorized: Tailscale already in use by <machine>\<user>, pid <n>`
  - `serve status --json`: `getting serve config: 401 Unauthorized: Tailscale already in use by <machine>\<user>, pid <n>`
  - `status`: `failed to connect to local tailscaled (which appears to be running as tailscaled.exe, pid <n>). Got error: 401 Unauthorized: Tailscale already in use by <machine>\<user>, pid <n>`
  - `funnel --https=…`: `getting client status: ` followed by the `status` line.
- **Serve by a standard user who holds the client:** not measured. The client on this VM belongs to the administrator, and the standard account was not made its user.

### 6. OpenSSH ask-pass

`results/ssh/askpass-*.jsonl`. `ssh.exe` is a provider child of the plugin with stdin on `NUL`, `SSH_ASKPASS` naming the probe, `SSH_ASKPASS_REQUIRE=force`, no `DISPLAY`, and one more variable holding a pipe name. The server is this VM's own `sshd`, bound to 127.0.0.1.

- Both questions went to the helper, each in a new helper process, as the one argument. `ssh` connected and printed `connected`. No window appeared.
- The helper shares the plugin's hidden console.
- The helper reached the plugin over the named pipe: one instance, the current user only (`D:P(A;;GA;;;<user>)`), remote clients refused, a random 128-bit name from one environment variable.
- **The unknown-host question,** exactly (four lines, LF between them, one trailing space):

  ```text
  The authenticity of host '[127.0.0.1]:22022 ([127.0.0.1]:22022)' can't be established.
  ED25519 key fingerprint is SHA256:nQxWHMSLAxWx5ypTiaweYKX/to3/lJpVYtAPcAylXQU.
  This key is not known by any other names.
  Are you sure you want to continue connecting (yes/no/[fingerprint])? 
  ```

- **The passphrase question,** exactly (one trailing space):

  ```text
  Enter passphrase for key 'C:\Users\jack\AppData\Local\Temp\climon2-probe-ssh\id_probe': 
  ```

- `SSH_ASKPASS_PROMPT` was **not set** in the helper for either question. The decision's guidance expected `ssh.exe` to set it and never clear it. Its advice stands either way: recognise a question by its text.

### 7. SSH agent

`results/ssh/agent-*` and `no-agent-*`.

- The `ssh-agent` service was `Disabled`. `ssh-add -l` then says "Error connecting to agent: No such file or directory", exit 2.
- With the service started: `ssh -o AddKeysToAgent=yes` asked for the passphrase once and the key appeared in `ssh-add -l`. The second connection asked nothing and connected.
- With the service stopped again: `ssh` connected and asked for the passphrase.
- **After a reboot** (`reboot-*`, with the service set to `Automatic`): the service was running, `ssh-add -l` still listed the key, and `ssh` connected in 172 ms with no question sent to the helper.

### 8. Credential Manager

`results/ssh/cred-*`.

- **At the desktop** (`SESSIONNAME` `RDP-Tcp#0`): `CredWriteW` of a generic credential with `CRED_PERSIST_LOCAL_MACHINE` succeeded, `CredReadW` returned the secret and persist 2, `CredDeleteW` succeeded, and the next read failed with 1168 (not found).
- **In a session opened over SSH into the VM:** the write, the read and the delete each failed with **1312**, `ERROR_NO_SUCH_LOGON_SESSION`. The token there carries `NT AUTHORITY\NETWORK`.

### 9. Provider programs

`results/programs/`.

| `PATH` entry | Kind | Points to | Starts by full path |
| --- | --- | --- | --- |
| `%LOCALAPPDATA%\Microsoft\WinGet\Links\devtunnel.exe` | symlink (`0xA000000C`), length 0 | `…\WinGet\Packages\Microsoft.devtunnel_…\devtunnel.exe` | yes |
| `%LOCALAPPDATA%\Microsoft\WinGet\Links\ngrok.exe` | symlink, length 0 | `…\WinGet\Packages\Ngrok.Ngrok_…\ngrok.exe` | yes |
| `%LOCALAPPDATA%\Microsoft\WindowsApps\ngrok.exe` (Store) | app execution alias (`0x8000001B`), length 0 | `C:\Program Files\WindowsApps\ngrok.ngrok_3.39.11.0_x64__1g87z0zv29zzc\ngrok.exe` | yes |
| `C:\Program Files\Tailscale\tailscale.exe` | ordinary file, owner SYSTEM | | yes |
| `C:\Windows\System32\OpenSSH\ssh.exe` | ordinary file, owner TrustedInstaller | | yes |

- All were started with the plugin start's child settings (handle list, nested job) and were in the nested job. No window.
- `WindowsApps` comes before `WinGet\Links` on this `PATH`, so with both builds installed a walk finds the Store `ngrok` first.
- An ordinary open of the Store alias fails with error 1920, as for the Python aliases.
- **Configuration.** Both builds name `%LOCALAPPDATA%\ngrok\ngrok.yml` when it is missing. After the owner ran `config add-authtoken` with each build, the file is at that real path and no copy is under `%LOCALAPPDATA%\Packages`; the Store build started a tunnel with it. Which build made the folder first was not recorded, so a Store build alone might still redirect a folder it creates, as Store Python did.

### 10. The file check

`results/filecheck/`. Read with the full token and with the Administrators-deny-only token; the two read the same.

| Path | Owner | Items 6 and 7 |
| --- | --- | --- |
| The climon2 home, `%LOCALAPPDATA%\climon2` | Administrators | pass |
| The version folder `0.1.0-rc.1` and each of its nine files | Administrators | pass |
| `plugins\`, made through the shell as Explorer's New folder does, full token | the user | pass |
| A file copied into it with the shell's copy engine | the user | pass |
| The same folder and file made from the deny-only token | the user | pass |
| `C:\climon2-probe-shared` and a file in it | the user | **fail**: Authenticated Users have modify (`0x001301BF`) |

Every passing access list is the profile's: SYSTEM, Administrators and the user with full control, inherited. None is a reparse point.

### 2. Graceful stop

`results/providers/`. Each program is a provider child of the plugin: the head of a new process group in the plugin's hidden console, in a nested job. The plugin waits for the program's ready line, then calls `GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, <its process ID>)`.

| Program | Runs | Exited after Ctrl+Break | Exit code |
| --- | --- | --- | --- |
| Store `ngrok` 3.39.11, `http 18080 --log stdout --log-format json` | 3 | 5 to 7 ms | 0 |
| `devtunnel host <tunnel>` 1.0.2214 | 4 | 62 to 67 ms | 0 |
| `devtunnel connect <tunnel>` | 3 | 47 to 84 ms | 0 |

- Each is a single process, in the nested job, with no window. Nothing was alive when the job was then terminated.
- **`ngrok` logs** "received stop request" and "session closing" and exits. Nothing is left on ngrok's side that this probe can see: the endpoint belongs to the session.
- **`devtunnel host` leaves** the persistent tunnel and its port. `devtunnel show` reported "Host connections: 0" at its first answer after the stop, 1.2 s later.
- **`devtunnel connect` leaves** the service's count behind for a while: `devtunnel show` still said "Client connections: 1" six seconds after the client had exited. While connected it listens on 127.0.0.1 and ::1 at the port's number.
- **`winget`'s `ngrok` 3.3.1 never starts a tunnel.** ngrok refuses it: "Your ngrok-agent version "3.3.1" is too old. The minimum supported agent version for your account is "3.31.0"", `ERR_NGROK_121`, exit 1 within 240 ms.

Before sign-in (`results/providers-not-signed-in/`):

- `ngrok http 18080` (both builds): exits 1 within 220 ms with `ERR_NGROK_4018` on stderr.
- `devtunnel host -p 18080`: exits 3 after 1.3 s with "Tunnel service error: Request not permitted. Unauthorized tunnel creation access: Anonymous does not have 'create' access scope…" on stderr.
- `devtunnel user show`: prints "Not logged in." and exits **0**.

### Added by the interpreter decision

`results/interpreter/`, with the probe and method of issue 980.

- **`python.exe` and `python3.exe` in `%LOCALAPPDATA%\Python\bin`:** hard links of 644,608 bytes, like `python3.14.exe`. The started process answers, every process is in the host's job, and nothing is alive after the job is terminated or the host is killed.
- **The MSI edition** (`python-manager-26.5.msi` from python.org, in `C:\Program Files\PyManager`, which it adds to the machine `PATH`): `python.exe`, `python3.exe` and `py.exe` are ordinary files of 390,144 bytes. Each starts the real `python.exe` of the runtime as a child. The launcher, the real Python, the grandchild and the console host are all in the host's job, and nothing is alive after the job is terminated or the host is killed. So the escape seen with the Store edition's aliases does not happen with the MSI edition.
- **A standard user at the desktop:** see "A standard user" below.

### A standard user

`results/standard-user/`, made by `scripts/run-standard-user.ps1`, which runs `scripts/as-standard-user.ps1` as the VM's standard account.

- **The token.** The account is a member of Users only. It was started from the administrator's desktop session as a secondary logon (`CreateProcessWithLogonW`, with its profile loaded and its own environment), in a hidden console. Its token carries `NT AUTHORITY\INTERACTIVE` and medium integrity, has no Administrators group at all, and is in the desktop's session. The account has never signed in at the logon screen, so no Store package is registered for it and its `WindowsApps` folder is empty.
- **The script plugin** (`interpreter/`, the probe of issue 980). With classic Python 3.13.17 (`C:\c2runner\python313\python.exe`) and Node 26.13.1, five runs each: the interpreter, the program it starts and the console host are all in the host's job, by the start's attribute and by assignment alike. Nothing is alive after the host terminates the job or is killed. After the host closes only stdin the interpreter exits and the program it started lives on until the job is terminated. No window, no leaked handle. All as with the administrator token.
- **Not measured for a standard user:** the Store aliases and the install manager, which are where the administrator's runs found programs outside the job. A `PATH` walk as this account finds no `python.exe`, `python3.exe` or `py.exe` at all. Measuring them needs the account signed in at the logon screen with Python installed from the Store.
- **The file check** (`results/filecheck/standard-user.jsonl`). In the account's own profile, a climon2 home, a `plugins\` made through the shell and a file copied into it with the shell's copy engine are owned by the account, carry the profile's access list (SYSTEM, Administrators and the user, full control, inherited) and **pass** items 6 and 7. A folder the account made under `C:\`, and a file in it, are owned by the account and **fail** item 7: Authenticated Users have modify (`0x001301BF`).
- **Tailscale:** refused; see item 5.

## Found on the way

- **Both packaged `ngrok` builds are too old for the ngrok plugin.** `winget`'s `Ngrok.Ngrok` is 3.3.1 and the Store's is 3.39.11; [Define what the ngrok plugin does](https://github.com/jackgeek/climon2/issues/935) requires 3.39.14 or later. ngrok itself refuses 3.3.1 on a free account (`ERR_NGROK_121`). The Store's 3.39.11 works with ngrok and stopped cleanly here, but the plugin would still call it too old.
- **`tailscale funnel` waits when Funnel is not enabled on the tailnet.** It prints an enable link and stays up, as `serve --https` does without HTTPS certificates.
- **The dev tunnel service's client count lags.** It still showed one client six seconds after `devtunnel connect` had exited.
- **`devtunnel user show` exits 0 when nobody is logged in.** Only its text says so.

## What was not measured

1. **The Store aliases and the install manager as a standard user.** It needs the standard account signed in at the logon screen, with Python installed from the Store.
2. **`tailscale serve` by a standard user who holds the client.** It needs the standard account to be the one connected to Tailscale.
3. **`winget`'s `ngrok` 3.3.1 stopping**, which ngrok refuses to run.

## What was changed on the VM

Still in place; nothing left to measure needs them:

- `devtunnel` and `ngrok` from `winget`, and `ngrok` from the Store. The owner is signed in to `devtunnel`, and `%LOCALAPPDATA%\ngrok\ngrok.yml` holds an authtoken. Funnel is enabled for the tailnet.
- The Windows feature OpenSSH Server. `sshd` listens on 127.0.0.1:22022 only, its firewall rule is disabled, and `C:\ProgramData\ssh\administrators_authorized_keys` holds one throwaway key. The key pair is in `%TEMP%\climon2-probe-ssh`.
- The `ssh-agent` service is `Automatic` and running (it was `Disabled`), and its store holds the throwaway key.

Made and removed again:

- For the standard-user run: `C:\Users\Public\climon2-probe-976`, `C:\climon2-probe-shared-standard`, and in the standard account's profile `climon2\`, `climon2-probe\` and two items in its `Temp`.
- `plugins\` and `plugins-filtered\` in the climon2 home, and `C:\climon2-probe-shared`.
- The Python install manager's MSI edition. The machine `PATH` is as it was.
- A second copy of the install manager's MSIX, which `winget` added beside the Store's when asked for the MSI; the Store's was kept.

To undo the rest: `scripts/ssh-setup.ps1 -Remove`, remove the OpenSSH Server feature, `ssh-add -D` with the agent running and set the service back to `Disabled`, and `winget uninstall` the three packages.
