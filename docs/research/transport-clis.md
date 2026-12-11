# What the Tailscale, dev tunnel, ngrok and SSH command lines offer a program that drives them

Research for [Establish what the Tailscale, dev tunnel, ngrok and SSH command lines offer a program that drives them](https://github.com/jackgeek/climon2/issues/898),
a child of [Chart the transport plugin specification](https://github.com/jackgeek/climon2/issues/895).

Researched 2026-12-11. This file reports facts and decides no policy.

It builds on two earlier files and does not repeat them:

- [LNK] [What SSH forwards, Tailscale and dev tunnels guarantee to a TCP monitor link](https://github.com/jackgeek/climon2/blob/research/monitor-link-transports/docs/research/monitor-link-transports.md):
  who can reach a port, who can read the bytes, keepalive and lifetime.
- [WEB] [How Tailscale serve, dev tunnels, ngrok and Cloudflare Tunnel carry a WebSocket terminal](https://github.com/jackgeek/climon2/blob/research/web-monitor-tunnels/docs/research/web-monitor-tunnels.md):
  WebSocket support, headers, limits, access control.

Every claim cites a source from the list at the end. Marks used:

- **Unverified**: not confirmed from a primary source.
- **Inference**: follows from a cited statement but is not stated by it.
- **Consumer code**: not in the vendor's reference, but seen in the vendor's
  own program that drives the tool. Stronger than recall, weaker than a
  reference, and not run here.

What was run: only `tailscale` 1.104.2 and `ssh` (OpenSSH 10.6p1) help and
version output, on Linux. `devtunnel` and `ngrok` are not installed on the
research machine, so nothing about them was run. No tool was signed in to,
and no tunnel, forward or setting was created or changed.

## Summary

| | Tailscale | Dev tunnels | ngrok | SSH (OpenSSH) |
|---|---|---|---|---|
| Machine-readable status | `tailscale status --json`; LocalAPI over a local socket [T1][T3][T7] | Not in the reference [D1]. `--json` on most commands (Consumer code) [A1] | Agent HTTP API on `127.0.0.1:4040`, JSON, no authentication [N1] | None. `ssh -G` prints resolved options; `ssh -O check` reports a master [S1][S3] |
| Addresses | `Self.TailscaleIPs`, `Self.DNSName`, `tailscale ip` [T1][T3] | Text line from `devtunnel host`; `devtunnel connect` prints the loopback forwards [D1] | `GET /api/endpoints` gives each `url` [N1] | Chosen by the caller. A port `0` remote forward is reported as a log line [S1][S4] |
| Not signed in | `BackendState` is `NeedsLogin` [T3][T4] | `devtunnel user show` [D1]; `status` field in its JSON (Consumer code) [A2] | The agent fails with `ERR_NGROK_4018`, `105` or `107` [N6] | No sign-in. `BatchMode=yes` turns a prompt into a failure [S2] |
| Expired sign-in | `Self.KeyExpiry` and `Self.Expired` [T3] | Login token "valid for several days" [D1]; how expiry shows is **Unverified** | Authtokens are revoked, not timed out [N6] | Not applicable |
| Who owns the transport | The `tailscaled` daemon. The CLI only edits its configuration [T8][T9] | The `devtunnel host` process the caller starts [D1] | The `ngrok` process the caller starts, or an OS service [N3][N4] | The `ssh` process the caller starts, or a detached master [S1][S2] |
| Reconnects by itself | Yes, in the daemon [LNK] | **Unverified** for the CLI; it prints closed and restored lines (Consumer code) [A3] | Yes, "always attempts to re-establish connectivity" [N5] | No. `ssh` exits when the connection dies [LNK] |
| Failure reporting | Exit code 1 and a text line from plain `status`; HTTP 403 from LocalAPI [T2][T10] | Exit code and stderr (Consumer code) [A1][A2] | `ERR_NGROK_*` codes; logs as JSON lines on request [N2][N6] | Exit status 255 and text on stderr [S1] |
| Largest platform difference | Local socket kind differs on all three; macOS store builds lack Funnel [T5][T6][T13] | Install method only; nothing else documented [D2] | Config file path; service manager [N2][N4] | Windows lacks the control master and background mode [S6] |

## 1. Tailscale

Versions: CLI and source at tag `v1.104.2`, the version installed locally.

### Status and addresses

- `tailscale status --json` prints one JSON object. The help text warns
  "this format has changed between releases and might change more in the
  future" and points to `type Status` in `ipnstate.go` for the fields [T1].
  The docs call it "a machine-readable JSON response" with "format subject to
  change" [T12].
- Fields in `Status` a driver would read [T3]:
  - `BackendState`: one of `NoState`, `NeedsLogin`, `NeedsMachineAuth`,
    `Stopped`, `Starting`, `Running`. The enum also has `InUseOtherUser` [T4].
  - `AuthURL`: "current URL provided by control to authorize client".
  - `TailscaleIPs`: the node's addresses.
  - `Self` and `Peer`: `PeerStatus` records with `DNSName` ("the Peer's FQDN.
    It ends with a dot"), `TailscaleIPs`, `Online` ("whether node is connected
    to the control plane"), `Expired` and `KeyExpiry`.
  - `CurrentTailnet.MagicDNSSuffix`, `CertDomains`, and `Health` ("health check
    problems. Empty means everything is good").
- `tailscale ip [-1] [-4] [-6] [peer]` prints addresses, one per line, for
  this machine or a named peer. `--assert <ip>` checks an address [T1].
- `tailscale whois --json ip[:port]` names the machine and user behind a
  tailnet address [T1].
- `tailscale wait [--timeout d]` "block[s] until tailscaled is up, its backend
  is running, and the Tailscale interface is up and has a Tailscale IP address
  assigned", and "returns exit code 0 on success, and non-zero on failure or
  timeout". The help text presents it for a service that wants to bind to a
  tailnet address [T1].
- `tailscale serve status --json` and `tailscale funnel status --json` print
  the serve configuration [T1]. That is the `ServeConfig` type: `TCP`, `Web`
  keyed by `"$SNI_NAME:$PORT"`, and `Foreground` [T9]. It holds no ready-made
  URL (**Inference**; [WEB] notes the JSON form differs from the plain form).

### The LocalAPI

- The CLI is a client of an HTTP API served by `tailscaled`, under
  `/localapi/v0/`. `tailscale debug local-creds` prints how to reach it, for
  example `curl --unix-socket <path> http://local-tailscaled.sock/localapi/v0/status`
  [T7].
- The transport differs by platform [T5][T6][T7]:
  - Linux: Unix socket, default `/var/run/tailscale/tailscaled.sock` [T1].
  - Windows: named pipe `\\.\pipe\ProtectedPrefix\Administrators\Tailscale\tailscaled`.
    The source says only administrators may create pipes under that prefix,
    "which is what lets clients trust that whatever answers there is the
    Tailscale service". `local-creds` on Windows starts a proxy instead of
    printing a path.
  - macOS with the app (App Store or standalone): a loopback TCP port and a
    token. A separate CLI binary reads both from a "sameuserproof" file. The
    printed form is `curl -u:<token> http://localhost:<port>/localapi/v0/status`.
  - macOS with open source `tailscaled`: Unix socket `/var/run/tailscaled.socket`.
- Handlers check `PermitRead` or `PermitWrite` and answer HTTP 403 with a
  text body such as `status access denied` or `serve config denied`
  [T10]. On Unix a caller counts as a local admin if it is root, or is the
  configured operator user [T11]; `tailscale up --operator <user>` and
  `tailscale set --operator <user>` set that user, "to operate on tailscaled
  without sudo" [T1]. **Unverified**: exactly which callers get `PermitRead`
  on each platform.
- The top-level help says "This CLI is still under active development.
  Commands and flags will change in the future" [T1]. No stability statement
  for the LocalAPI was found (**Unverified**).
- `tailscale debug watch-ipn` and LocalAPI `watch-ipn-bus` stream state
  changes, so a driver need not poll [T1][T10]. The `debug` prefix suggests no
  stability promise (**Inference**).

### Not installed, not signed in, expired

- Not installed: no `tailscale` on the path. On macOS with the App Store app
  the CLI is `/Applications/Tailscale.app/Contents/MacOS/Tailscale` and is not
  on the path unless the user installs the launcher, which the standalone app
  puts at `/usr/local/bin/tailscale` [T12]. On Windows it is an `.exe` run
  from the Command Prompt [T12].
- Daemon not running: `status` returns the LocalAPI connection error [T2].
  **Unverified**: the exact message and exit code.
- Not signed in: `BackendState` is `NeedsLogin`, and `AuthURL` may hold the
  login link [T3]. Plain `tailscale status` prints `Logged out.` and exits 1.
  It does the same with `Tailscale is stopped.` for `Stopped` and `Machine is
  not yet approved by tailnet admin.` for `NeedsMachineAuth` [T2].
- **`tailscale status --json` exits 0 in every backend state.** The JSON
  branch returns before the state check [T2]. A driver must read
  `BackendState`; the exit code only tells it the daemon answered.
- Expired: node keys expire after 180 days by default [LNK]. `Self.KeyExpiry`
  is "the time at which the node key expired or will expire" and `Self.Expired`
  "means that this peer's node key has expired" [T3]. **Unverified**: which
  `BackendState` an expired key produces.
- `tailscale up --json` exists in the installed CLI [T1] but not in the docs
  page read [T12]. `tailscale login --timeout` bounds the wait for `Running`
  [T1]. Neither was needed here, since a plugin does not sign the user in.

### Starting, running and stopping

- Monitor link: nothing to start. The tailnet address is reachable once the
  backend is `Running` [LNK]. The driver only reads addresses.
- Web monitor: `tailscale serve <target>` or `tailscale funnel <target>` [T1].
  - Without `--bg` the CLI stays in the foreground. It opens a watch session
    on the daemon and stores its configuration under `Foreground`, keyed by
    that session's ID [T8]. The source says such a configuration is "valid
    for the life of that WatchIPNBus session" so that "ungraceful shutdowns of
    either the client or the LocalBackend [do] not expose ports that users are
    not aware of" [T9]. Killing the CLI process therefore removes the serve
    (**Inference** from that comment; not run).
  - With `--bg` the configuration is stored at the top level and the CLI
    exits after printing "started and running in the background" and the
    command that disables it [T8]. It then belongs to the daemon and outlives
    the driver. `tailscale serve --https=<port> off` or `tailscale serve reset`
    removes it [T1][T8]. **Unverified**: that it survives a daemon restart
    or reboot.
  - `tailscaled` does the proxying in both cases; no CLI process carries
    traffic [WEB].
- The foreground CLI prints `Available within your tailnet:` or `Available
  on the internet:` and the URL, then `Press Ctrl+C to exit.` [T8]. These are
  text for people. The URL can instead be built from `Self.DNSName` and the
  port [T3] (**Inference**).
- HTTPS serve "requires that the tailnet has enabled https cert provisioning".
  If it has not, the CLI starts "an interactive flow to enable this", which a
  driver without a terminal cannot complete [T8]. `--yes` exists to "update
  without interactive prompts" [T1]; **Unverified** whether it covers that
  flow.
- The serve configuration is written with an ETag and `If-Match` [T9], so two
  writers do not silently overwrite each other (**Inference**).

### Platform differences

- The local socket: see above.
- macOS variants: per the docs, only the open source `tailscaled` variant
  supports Funnel, and the App Store variant runs "sandboxed and running as
  the local user" [T13]. This agrees with [LNK]. (Read through an extract of
  the page; the serve row was not seen.)
- Unix socket serve targets are "Linux/macOS/BSD only" [T1].
- Linux: writes to `tailscaled` need root or the operator user [T11].
  `tailscale-online.target` runs `tailscale wait` for systemd users [T1].
- **Unverified**: how `tailscaled` is supervised on Windows and whether an
  unprivileged Windows user can change serve configuration.

## 2. Dev tunnels (`devtunnel`)

The CLI is closed source and was not installed here. Two kinds of source
were used: Microsoft's reference [D1][D2][D3], and Microsoft's Aspire
integration, a program that drives the same CLI [A1]–[A4], read at commit
`371d3b47`. The reference says "`devtunnel` CLI commands are in preview.
Command names and options may change in future releases" [D1].

### Status and addresses

- The reference documents only two global options, `--verbose` and `--help`,
  and no machine-readable output [D1].
- **Consumer code**: Aspire passes `--json --nologo` to `user show`,
  `user login`, `user logout`, `create`, `update`, `show`, `delete`, the
  `port` commands and the `access` commands, and parses standard output as
  one JSON object [A1][A2]. Some answers are wrapped, "update returns
  `{"tunnel":{"tunnelId":"name.usw2",...}}` and port create/show return
  `{"port":{...}}`" [A2]. Aspire's types read `tunnelId`, `hostConnections`,
  `clientConnections`, `description`, `labels`, and for a port `portNumber`,
  `protocol` and `clientConnections`, with case-insensitive names [A2][A4].
  Aspire requires CLI version 1.0.1435 or later [A1].
- `devtunnel host` has no JSON form in that code. Aspire runs
  `devtunnel host <id> --nologo` and reads its text with regular expressions
  [A3][A5]. The lines it recognises are:
  - `Hosting port: 7007`, `Connect via browser: https://abc-7007.usw2.devtunnels.ms`
    and `Inspect network activity: https://abc-7007-inspect.usw2.devtunnels.ms`;
  - the older `Hosting port 7007 at https://abc-7007.usw2.devtunnels.ms/`,
    which is the form the reference shows [D1];
  - `Ready to accept connections for tunnel <id>`;
  - `Connection to host tunnel relay` followed by closed, lost, disconnected,
    restored or connected.

  Its comments say labels and values "can arrive on separate lines/batches"
  and carry ANSI colour codes [A3]. The output format has already changed
  once (**Inference** from "a format documented by earlier versions").
- `devtunnel connect TUNNELID` prints `Connected to tunnel: <id>` and one
  `SSH: Forwarding from 127.0.0.1:3000 to host port 3000.` line per address
  [D1]. No JSON form is known (**Unverified**).

### Not installed, not signed in, expired

- Not installed: no `devtunnel` on the path. `devtunnel --version` prints
  the version [D1].
- Sign-in state: `devtunnel user show` shows "current login status" [D1].
  **Consumer code**: with `--json` it gives `status`, `provider` and
  `username`, and Aspire treats the user as signed in only when `status`
  equals `Logged in` [A4].
- "The login token is cached in the system secure key chain, and is valid for
  several days before expiration" [D1]. **Unverified**: what `user show`
  reports for an expired token, what a command fails with, and how the CLI
  behaves on Linux with no keychain service.
- Sign-in is interactive: a browser, or a device code with `-d` [D1]. Aspire
  runs `user login` through the shell so the CLI can open its own window [A1].
- "Most CLI commands can accept a `--access-token` argument with an
  appropriate token as an alternative to logging in"; tunnel access tokens
  "expire after some time (currently 24 hours)" [D3].

### Starting, running and stopping

- Web monitor: `devtunnel host -p <port>` hosts "a new temporary dev tunnel
  ... that is deleted once the connection is closed". `devtunnel create`,
  `devtunnel port create` and `devtunnel host TUNNELID` host a persistent one,
  whose URL is stable [D1][LNK].
- Monitor link: `devtunnel connect TUNNELID` on the dialling side, which opens
  loopback listeners on the host's port numbers [D1][LNK].
- Ownership: both are foreground processes owned by whoever started them.
  "Press Control-C to stop the dev tunnel host process and terminate any
  client connections" [D1]. No daemon or service mode is documented [D1].
  Aspire stops CLI calls by killing the whole process tree [A1].
- Reconnection: the closed and restored lines above show the host process
  outlives a lost relay connection (**Inference** from [A3]). **Unverified**:
  how long it retries and whether it ever gives up.
- The header settings the web monitor needs (`Host` and `Origin` unchanged
  [WEB]) are not CLI flags in the reference; it documents only `devtunnel port
  update --host-header` [D1]. Still **Unverified**, as in [WEB].

### Failure reporting

- **Consumer code**: a non-zero exit code with the reason on standard error.
  Aspire names exit code 1 "resource conflicts with existing" and 2 "resource
  not found" [A1][A2]. The reference documents no exit codes [D1].
- `--verbose` "prints debugging messages" [D1].
- Service limits (10 tunnels per user, 5 GB per month) are in [LNK].
  **Unverified**: how the CLI reports reaching one.

### Platform differences

- Install: winget or a PowerShell script on Windows, Homebrew or a script on
  macOS, a script or direct download on Linux. Direct downloads are listed
  for macOS arm64 and x64 and Linux x64 [D2].
- Nothing else is documented as differing. **Unverified**: the token store on
  each platform, and Linux arm64 availability.

## 3. ngrok

Not installed here. All claims are from ngrok's documentation, read as its
Markdown pages on 2026-12-11.

### Status and addresses

- "The ngrok agent exposes an HTTP API" at `http://127.0.0.1:4040/api` with
  authentication "None": "Because it's served on a local interface, the API
  has no authentication". All responses are `application/json` [N1].
- Stability: "The ngrok agent API never makes breaking changes to the API
  unless the caller explicitly opts in to a newer version" [N1]. This is the
  only one of the four tools with a written stability promise.
- `GET /api/endpoints` lists running endpoints with `name`, `url` and
  `upstream.url`. `GET /api/endpoints/:name` adds metrics and answers 404 for
  an unknown name [N1]. `/api/tunnels` is the deprecated older form [N1].
- `web_addr` moves the API or, set to `false`, turns it off. The default is
  `127.0.0.1:4040` [N2]. **Unverified**: what a second agent on the same
  machine does when the port is taken. A driver that did not start the agent
  cannot tell whose agent answers on 4040 (**Inference**; see also [WEB]).
- The console UI is on only "if standard out is a TTY" by default
  (`console_ui: iftty`) [N2], so a driver reading a pipe gets no screen
  drawing (**Inference**).
- Logs: `log` is `false` by default and can be `stdout`, `stderr` or a path.
  `log_format: json` gives "newline-separated JSON objects" [N2]. The current
  CLI reference lists no `--log` flag on `ngrok http` [N3], so a driver sets
  this in a config file passed with `--config`. **Unverified**: the names of
  the log events, and whether undocumented `--log` flags still work.

### Not installed, not signed in, expired

- Not installed: no `ngrok` on the path. `ngrok version` prints the version
  [N3].
- Sign-in is an authtoken, not a session. It is read from `agent.authtoken`
  in the config file [N2], the `--authtoken` flag [N3], or the
  `NGROK_AUTHTOKEN` environment variable, which "take[s] precedence over the
  corresponding values specified in the configuration file" [N7].
- Default config file [N2]:
  - Linux: `~/.config/ngrok/ngrok.yml`, or under `$XDG_CONFIG_HOME`.
  - macOS: `~/Library/Application Support/ngrok/ngrok.yml`.
  - Windows: `%LocalAppData%\ngrok\ngrok.yml`.
- `ngrok config check` "validate[s] the file and print[s] its location" [N2].
  It checks the file, not the token (**Inference**). No command that reports
  "signed in or not" without connecting was found (**Unverified**).
- Failure codes when a session starts [N6]:
  - `ERR_NGROK_4018`: "This ngrok session is not authenticated."
  - `ERR_NGROK_105`: the authtoken "does not look like a proper ngrok
    authtoken".
  - `ERR_NGROK_107`: "properly formed, but it is invalid", which "usually
    happens when you reset your authtoken", were removed from a team, or the
    credential "was explicitly revoked".
  - `ERR_NGROK_108`: the account's limit on simultaneous agent sessions.
  - `ERR_NGROK_121`: the agent version is too old for the account.
- Expiry: the docs describe revocation and reset, never a time limit [N6].
  **Unverified**: that authtokens never expire by age.
- **Unverified**: the process exit code for each of these, and whether the
  agent exits or keeps retrying after an authentication failure.

### Starting, running and stopping

- `ngrok http <port>` or `ngrok tcp <port>` starts one endpoint;
  `ngrok start <name>...`, `--all` or `--none` starts endpoints defined in
  the config file [N3]. The process stays in the foreground and is owned by
  whoever started it (**Inference**; the docs describe the service as the way
  "to run itself in the background" [N4]).
- A running agent can be changed without restarting: `POST /api/endpoints`
  creates an endpoint (201), `PUT` replaces one, `DELETE /api/endpoints/:name`
  stops one (204, or 404) [N1]. `ngrok start --none` plus the API is thus a
  way to run one agent for several endpoints (**Inference**).
- With no `--url`, an endpoint uses the account's one dev domain, which does
  not change between runs [WEB].
- Kept running: the agent heartbeats every 10 seconds with 15 seconds
  tolerance by default [N2], and "if the ngrok agent disconnects for any
  reason, it will automatically begin reconnecting ... always attempts to
  re-establish connectivity unless the ngrok service explicitly instructs it
  to stop" [N5].
- As a service: `ngrok service install --config <file>`, then `start`, `stop`,
  `restart`, `uninstall`. The service "starts when the machine boots",
  "automatically restarts after crashes" and behaves as `ngrok start --all`.
  "In most cases, installing ngrok as a service requires administrator
  privileges" [N4]. A plugin that must not need admin rights would run the
  agent as its own child instead (**Inference**).
- The ngrok service can stop or restart an agent remotely through the Tunnel
  Sessions API or the dashboard [N4].

### Failure reporting

- Errors carry `ERR_NGROK_<number>` codes with a documented page each [N6].
- `ngrok diagnose` tests connectivity step by step, and `--write-report`
  writes a JSON report [N3][N5].
- `ERR_NGROK_8012` is what a visitor sees when the agent cannot reach the
  local upstream [N6]; the agent keeps running (**Inference**).
- For a service, "exit code `5` or `Input/output error`" usually means the
  config file cannot be found or read [N4].

### Platform differences

- The config file path, above [N2].
- The service manager: a systemd unit with errors in syslog on Linux, a
  Windows service with errors in the event log, launchd on macOS [N4].
- The remote `restart` operation "isn't supported" on Windows [N4].
- No other difference is documented.

## 4. SSH (OpenSSH)

Versions: manual pages of the locally installed OpenSSH 10.6p1, and source
at tag `V_10_6_P1`. [LNK] covers who can reach a forward and keepalive.

### Status and addresses

- `ssh` has no machine-readable status output [S1].
- `ssh -G <host>` "print[s] its configuration after evaluating Host and Match
  blocks and exit[s]" [S1]. It shows what `ssh` would do for a host alias
  (user, hostname, port, forwards) without connecting.
- With a control master, `ssh -O check` "check[s] that the master process is
  running"; `-O conninfo` and `-O channels` report on it [S1]. `check` writes
  `Master running (pid=<n>)` to standard error and exits 0 [S5].
- Addresses are whatever the caller put in `-L` or `-R`. The exception is a
  remote forward to port `0`: "the listen port will be dynamically allocated
  on the server and reported to the client at run time. When used together
  with `-O forward`, the allocated port will be printed to the standard
  output" [S1]. Without `-O forward` it appears as the log line `Allocated
  port <n> for remote forward to <host>:<port>` [S4].

### Not installed, not signed in, expired

- Not installed: no `ssh` on the path; `ssh -V` prints the version. On
  Windows OpenSSH is an optional feature, not always installed [LNK].
- There is no sign-in. Authentication happens per connection with keys, an
  agent or a password. `BatchMode=yes` means "user interaction such as
  password prompts and host key confirmation requests will be disabled" [S2],
  so a connection that would have asked a question fails instead of hanging.
- An unknown host key is such a question. `StrictHostKeyChecking=accept-new`
  adds new keys without asking but still refuses changed ones [S2].
- `ConnectTimeout` bounds both the TCP connect and "the initial SSH protocol
  handshake and key exchange" [S2].
- **Unverified**: the exact standard error text for each failure (refused
  key, unknown host, unreachable host). A driver cannot tell them apart by
  exit status, which is 255 for all of them [S1].

### Starting, running and stopping

- `ssh -N` runs no remote command, "useful for just forwarding ports" [S1].
  Run as a child, it stays in the foreground, and the driver owns and kills
  it. `-n` or `StdinNull` is required "when ssh is run in the background" [S2].
- `-f` (`ForkAfterAuthentication`) makes `ssh` "go to background just before
  command execution". With `ExitOnForwardFailure=yes` it "will wait for all
  remote port forwards to be successfully established before placing itself in
  the background" [S2][S4]. The parent's exit then signals "forwards are up",
  but the driver no longer has a child to watch.
- Control master: `ControlMaster=yes` with a `ControlPath` socket lets later
  `ssh` commands manage one connection: `-O forward` adds forwards, `-O cancel`
  removes them, `-O exit` asks the master to exit, `-O stop` stops new
  multiplexing [S1]. `ControlPersist` keeps the master "in the background"
  after the first client leaves, forever or until idle for a set time [S2].
  The manual advises a `ControlPath` "in a directory that is not writable by
  other users" [S2].
- `ssh` does not reconnect. The forward lasts as long as the connection, and
  dead-peer detection is off unless `ServerAliveInterval` is set [LNK]. A
  driver must notice the exit and start `ssh` again.

### Failure reporting

- "ssh exits with the exit status of the remote command or with 255 if an
  error occurred" [S1]. Messages are plain text on standard error; `-E
  <file>` sends them to a file, and `LogLevel` sets how much is written [S1][S2].
- **A failed forward does not stop `ssh` by default.** `ExitOnForwardFailure`
  is `no` unless set [S2]. A refused remote forward then only logs `Warning:
  remote port forwarding failed for listen port <n>` and `ssh` keeps running;
  with `yes` the same event is fatal: `Error: remote port forwarding failed
  for listen port <n>` [S4]. A failed local forward gives `Could not request
  local forwarding.` in both cases, fatal only with `yes` [S4].
- `ExitOnForwardFailure` "does not apply to connections made over port
  forwardings", so a dead destination behind a healthy forward is not
  reported by `ssh` at all [S2].

### Platform differences

- Microsoft's Win32-OpenSSH project lists features that "will not work on
  Windows yet", including "Client ControlMaster" and "Background ssh execution
  mode" [S6]. So on Windows there is no `-O` control and no `-f`; the driver
  must keep `ssh -N` as its own child. The page was last edited 2023-06-20,
  so it may be out of date (**Unverified** against a current Windows build).
- **Unverified**: the OpenSSH version shipped with current Windows and
  macOS, and so which options above they accept.

## What a driver can and cannot rely on

Facts drawn together from the sections above; no decision is made here.

- Only ngrok promises a stable machine interface [N1]. Tailscale's JSON is
  documented as changeable [T1]. Dev tunnels' JSON is undocumented and its
  CLI is in preview [D1]. SSH offers text only [S1].
- Three ownership models exist. Tailscale: a system daemon carries the
  traffic, and a plugin only reads state or edits configuration [T8]. Dev
  tunnels, ngrok and SSH: a process the plugin starts carries the traffic and
  must be supervised [D1][N3][S1]. ngrok and SSH can also be detached (a
  service, a persistent master), and then outlive the plugin [N4][S2].
- "Not signed in" is a readable state for Tailscale [T3] and dev tunnels
  (Consumer code) [A4]. For ngrok it is known only when a start attempt
  fails [N6]. SSH has no such state.
- Signing in is interactive for Tailscale and dev tunnels (a browser or a
  device code) [T3][D1], and is a pasted token for ngrok [N2].
- Exit codes alone are not enough anywhere: `tailscale status --json` exits 0
  when logged out [T2], `ssh` exits 255 for every error and may not exit on a
  failed forward [S1][S4], and neither ngrok nor dev tunnels documents its
  exit codes [N3][D1].

## Unverified

Collected from the sections above.

- Tailscale: the message and exit code when `tailscaled` is not running; the
  `BackendState` of a node with an expired key; who gets LocalAPI read access
  on each platform; any LocalAPI stability promise; whether `--bg` serve
  survives a restart; whether `--yes` avoids the HTTPS enabling flow; how
  `tailscaled` is supervised on Windows.
- Dev tunnels: everything marked Consumer code was read in Aspire's source
  and not run: `--json`, `--nologo`, the JSON field names, the exit code
  meanings, and the `host` output lines. Also: how an expired login shows;
  the token store per platform; reconnect policy; CLI flags for keeping
  `Host` and `Origin`; how limits are reported; Linux arm64.
- ngrok: exit codes; whether the agent exits or retries after an
  authentication failure; log event names; any undocumented `--log` flag;
  behaviour when port 4040 is taken; whether authtokens expire by age.
- SSH: the standard error text of authentication and host key failures;
  whether the Windows limits in [S6] still hold; OpenSSH versions shipped
  with Windows and macOS.
- Method: nothing was run except local help and version output. The
  Tailscale docs pages [T12][T13] and the Win32-OpenSSH wiki [S6] were read
  through a fetch tool that returns extracts; quotes from them come from
  those extracts. All other sources were read as raw text.

## Sources

Tailscale (source at tag `v1.104.2`, commit `c3430f0d2b8a1d646ad3ae867e3470bac07f1fe0`):

- [T1] `tailscale` 1.104.2 help output, run locally on Linux 2026-12-11:
  `tailscale --help`, and `--help` of `status`, `serve`, `funnel`,
  `funnel status`, `ip`, `wait`, `whois`, `up`, `set`, `login`, `debug`.
- [T2] `cmd/tailscale/cli/status.go` (`runStatus`, `isRunningOrStarting`): <https://github.com/tailscale/tailscale/blob/v1.104.2/cmd/tailscale/cli/status.go#L76-L279>
- [T3] `ipn/ipnstate/ipnstate.go` (`Status`, `PeerStatus`): <https://github.com/tailscale/tailscale/blob/v1.104.2/ipn/ipnstate/ipnstate.go#L31-L343>
- [T4] `ipn/backend.go` (`State`): <https://github.com/tailscale/tailscale/blob/v1.104.2/ipn/backend.go#L27-L35>
- [T5] `paths/paths.go` (`DefaultTailscaledSocket`, `WindowsProtectedPipePrefix`): <https://github.com/tailscale/tailscale/blob/v1.104.2/paths/paths.go#L24-L61>
- [T6] `safesocket/safesocket_darwin.go` (sameuserproof): <https://github.com/tailscale/tailscale/blob/v1.104.2/safesocket/safesocket_darwin.go#L52-L80>
- [T7] `cmd/tailscale/cli/debug.go` (`runLocalCreds`): <https://github.com/tailscale/tailscale/blob/v1.104.2/cmd/tailscale/cli/debug.go#L511-L523>
- [T8] `cmd/tailscale/cli/serve_v2.go` (foreground session, HTTPS flow, messages): <https://github.com/tailscale/tailscale/blob/v1.104.2/cmd/tailscale/cli/serve_v2.go#L455-L512> and <https://github.com/tailscale/tailscale/blob/v1.104.2/cmd/tailscale/cli/serve_v2.go#L1036-L1047>
- [T9] `ipn/serve.go` (`ServeConfig`, `Foreground`, `ETag`): <https://github.com/tailscale/tailscale/blob/v1.104.2/ipn/serve.go#L53-L83>
- [T10] `ipn/localapi/localapi.go` and `ipn/localapi/serve.go` (`PermitRead`, `PermitWrite`, 403 answers): <https://github.com/tailscale/tailscale/blob/v1.104.2/ipn/localapi/localapi.go#L213-L220> and <https://github.com/tailscale/tailscale/blob/v1.104.2/ipn/localapi/serve.go#L29>
- [T11] `ipn/ipnserver/actor.go` (`connIsLocalAdmin`): <https://github.com/tailscale/tailscale/blob/v1.104.2/ipn/ipnserver/actor.go#L210-L258>
- [T12] "Tailscale CLI": <https://tailscale.com/docs/reference/tailscale-cli>
- [T13] "Three ways to run Tailscale on macOS": <https://tailscale.com/docs/concepts/macos-variants>

Dev tunnels:

- [D1] "Dev tunnels command-line reference" (updated 2026-11-26): <https://learn.microsoft.com/en-us/azure/developer/dev-tunnels/cli-commands>
- [D2] "Create and host a tunnel": <https://learn.microsoft.com/en-us/azure/developer/dev-tunnels/get-started>
- [D3] "Dev tunnels security": <https://learn.microsoft.com/en-us/azure/developer/dev-tunnels/security>
- [A1] Microsoft Aspire, `DevTunnelCli.cs` (arguments, exit code names, minimum version, process kill): <https://github.com/microsoft/aspire/blob/371d3b47d1fb814aeb4d594798b05de3186bbe88/src/Aspire.Hosting.DevTunnels/DevTunnelCli.cs>
- [A2] Microsoft Aspire, `DevTunnelCliClient.cs` (`CallCliAsJsonAsync`): <https://github.com/microsoft/aspire/blob/371d3b47d1fb814aeb4d594798b05de3186bbe88/src/Aspire.Hosting.DevTunnels/DevTunnelCliClient.cs#L537-L600>
- [A3] Microsoft Aspire, `DevTunnelOutputParser.cs`: <https://github.com/microsoft/aspire/blob/371d3b47d1fb814aeb4d594798b05de3186bbe88/src/Aspire.Hosting.DevTunnels/DevTunnelOutputParser.cs>
- [A4] Microsoft Aspire, `IDevTunnelClient.cs` (`UserLoginStatus`, `DevTunnelStatus`, `DevTunnelPortStatus`): <https://github.com/microsoft/aspire/blob/371d3b47d1fb814aeb4d594798b05de3186bbe88/src/Aspire.Hosting.DevTunnels/IDevTunnelClient.cs#L30-L78>
- [A5] Microsoft Aspire, `DevTunnelResourceBuilderExtensions.cs` (`host <id> --nologo`): <https://github.com/microsoft/aspire/blob/371d3b47d1fb814aeb4d594798b05de3186bbe88/src/Aspire.Hosting.DevTunnels/DevTunnelResourceBuilderExtensions.cs#L100>

ngrok:

- [N1] "ngrok CLI API": <https://ngrok.com/docs/agent/api>
- [N2] "Agent Config Version 3": <https://ngrok.com/docs/gateway/agent/config/v3>
- [N3] "ngrok Agent Command Line Interface": <https://ngrok.com/docs/gateway/agent/cli>
- [N4] "Running ngrok in the background": <https://ngrok.com/docs/gateway/agent/service>
- [N5] "ngrok CLI and SDK Connectivity" (heartbeats, reconnection, `ngrok diagnose`): <https://ngrok.com/docs/agent/diagnose>
- [N6] "Error reference" and the pages for `ERR_NGROK_105`, `107`, `108`, `121`, `4018`, `8012`: <https://ngrok.com/docs/errors/reference>, <https://ngrok.com/docs/errors/err_ngrok_4018>, <https://ngrok.com/docs/errors/err_ngrok_107>
- [N7] "Agent Configuration File" (environment variables): <https://ngrok.com/docs/gateway/agent/config>

OpenSSH (source at tag `V_10_6_P1`):

- [S1] `ssh(1)` manual page, OpenSSH 10.6p1 as installed locally: <https://github.com/openssh/openssh-portable/blob/V_10_6_P1/ssh.1>
- [S2] `ssh_config(5)` manual page, same version: <https://github.com/openssh/openssh-portable/blob/V_10_6_P1/ssh_config.5>
- [S3] `ssh -V` run locally: `OpenSSH_10.6p1, OpenSSL 3.6.5`.
- [S4] `ssh.c` (`ssh_confirm_remote_forward`, `forwarding_success`, local forward failure): <https://github.com/openssh/openssh-portable/blob/V_10_6_P1/ssh.c#L1904-L1988> and <https://github.com/openssh/openssh-portable/blob/V_10_6_P1/ssh.c#L2108-L2110>
- [S5] `mux.c` (`muxclient`, alive check): <https://github.com/openssh/openssh-portable/blob/V_10_6_P1/mux.c#L2439-L2443>
- [S6] Microsoft, Win32-OpenSSH wiki, "Project Scope" (last edited 2023-06-20): <https://github.com/PowerShell/Win32-OpenSSH/wiki/Project-Scope>
