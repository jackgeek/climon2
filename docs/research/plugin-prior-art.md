# Plugins that are separate programs: prior art

Findings for
[Survey how established tools shape plugins that are separate programs (#899)](https://github.com/jackgeek/climon2/issues/899),
part of
[Chart the transport plugin specification (#895)](https://github.com/jackgeek/climon2/issues/895).

The survey covers seven plugin systems in which the host starts the plugin
as its own process: git credential helpers, git remote helpers, Docker
credential helpers, kubectl exec credential plugins, Terraform providers
(go-plugin), CNI plugins and age plugins. For each it records discovery and
naming, the wire format, versioning, lifecycle, how the host bounds a
misbehaving plugin, and the published vulnerabilities with their root
causes. The last section draws out what a small, long-lived contract for
third-party authors needs.

Sources are the projects' own documentation, specifications, source code
and security advisories, read on 2026-12-11 from each project's default
branch. Every claim carries a numbered source. Claims that could not be
traced to such a source are listed under [Unverified](#unverified) and
marked "(unverified)" where they appear.

## Summary

| System | Found by | Wire format | Version signal | Process lifetime |
| --- | --- | --- | --- | --- |
| git credential helper | config string; `git credential-NAME`, absolute path, or `!shell` | `key=value` lines on stdin/stdout, blank line ends | `capability[]` lines; unknown keys ignored | one process per operation |
| git remote helper | URL scheme; `git remote-TRANSPORT` | command lines on stdin, replies on stdout | first command is `capabilities` | one process per remote operation |
| Docker credential helper | config suffix; `docker-credential-SUFFIX` on `PATH` | verb in `argv[1]`; JSON or raw string on stdin; JSON on stdout | none | one process per operation |
| kubectl exec plugin | `command` in kubeconfig | JSON in an environment variable; JSON on stdout | `apiVersion` named in config and echoed by plugin | one process per credential refresh |
| Terraform provider | registry address, lock file, cache directory | one handshake line on stdout, then gRPC on a socket | two version numbers in the handshake, plus a negotiated list | long-lived child process |
| CNI plugin | `type` in config; file of that name in `CNI_PATH` | verb and parameters in environment; JSON on stdin and stdout | `cniVersion` in every message; `VERSION` verb | one process per operation |
| age plugin | name inside the recipient or identity string; `age-plugin-NAME` on `PATH` | text stanzas on stdin/stdout | state machine name in `argv` (`recipient-v1`) | one process per file operation |

Three findings recur across the systems:

1. **The plugin's name reaches the host from data the user did not write.**
   Where the name comes from a config file, a URL or an encoded string, it
   has been used to run a program the user never chose (CNI, age, git
   `ssh://`, kubeconfig).
2. **Line-based formats were injected through unchecked values.** Git's
   credential protocol was broken three times by newline and carriage
   return bytes in values, in git itself and in helpers written in other
   languages.
3. **No host surveyed puts a time limit on a running plugin.** Only
   go-plugin bounds anything by default, and only the start-up.

## Git credential helpers

**Discovery and naming.** The helper is named by the `credential.helper`
config string. Git turns it into a command by three rules: a leading `!`
makes the rest a shell snippet; an absolute path is used as written;
anything else has `git credential-` put in front. The result always runs
through the shell, with the operation appended as the last argument.
Authors are told to name the program `git-credential-$NAME` and put it on
`PATH` or `GIT_EXEC_PATH` [1]. Several helpers may be configured and are
tried in turn; an empty string resets the list [1].

**Wire format.** The operation (`get`, `store` or `erase`) is the last
argument. Details go to the helper's stdin, and for `get` the answer comes
back on stdout, in the same format both ways: one `key=value` per line,
ended by a blank line or end of file. A key may hold any byte but `=`,
newline and NUL; a value any byte but newline and NUL; there is no quoting;
a line may be at most 65535 bytes. Keys ending in `[]` repeat to form a
list [2]. The helper may write to stderr to tell the user something [1].

**Versioning.** There was no version signal for years; growth relied on two
rules that were in the format from the start: unknown attributes are
silently discarded, and a helper must silently ignore an operation it does
not know [1][2]. Later, `capability[]` lines were added: each side
announces what it understands, and a value that depends on a capability
must not be sent unless the other side announced it. A separate
`capability` operation prints `version 0` and one line per capability; a
caller treats a non-zero exit or a first line not starting with `version `
as "no capabilities" [2].

**Lifecycle.** A fresh process per operation. State that must survive is
handed back to git as opaque `state[]` values, which git returns on the
next call; each helper prefixes its own values and ignores others' [2].
`password_expiry_utc` lets git drop an expired answer [2].

**Bounding a misbehaving helper.** Git limits what a helper can change by
convention, not enforcement: "well behaving helpers should refrain" from
overriding attributes other than username and password [1]. A helper can
stop the chain with `quit=true` [1]. Git ignores `SIGPIPE` around the call
and refuses to write a value containing a newline [3]. No time limit on
the helper appears in the code path read [3] (unverified beyond that
function).

**Vulnerabilities.**

- **CVE-2020-5260.** A URL with an encoded newline injected extra lines
  into the stream sent to the helper, so the helper returned the password
  for one host and git sent it to another. Root cause: git wrote
  attacker-controlled values into a line-based format without checking for
  the line separator [4].
- **CVE-2020-11008.** After that fix, some malformed URLs made git send a
  "blank" request with no host or protocol. Many helpers treated a missing
  field as "match anything" and returned some stored password. Root cause:
  the host sent an incomplete request and helpers treated absence as a
  wildcard [5].
- **CVE-2024-52006 and CVE-2024-50338.** Git treats only LF and CRLF as
  line ends. Helpers written with .NET or Node.js line readers also treat a
  lone CR as a line end, so a URL with a CR injected lines again. Root
  cause: the two sides of the protocol disagreed on what ends a line. Git
  now refuses values containing CR unless `credential.protectProtocol` is
  turned off [6][7][3].
- **CVE-2025-23040 (GitHub Desktop) and CVE-2024-53263 (Git LFS).** The
  same class in two more programs that speak the protocol: a crafted URL
  made the credential request be read as naming a different host [8][9].
- **CVE-2024-53858 (GitHub CLI).** `gh`, acting as a credential helper,
  answered for any host and so sent tokens to non-GitHub submodule hosts.
  Root cause: a helper that did not limit the hosts it answers for [10].
- **CVE-2024-50349.** Git printed the decoded host name in its own
  password prompt, so a URL could carry terminal escape sequences that
  misled the user. Root cause: untrusted text shown on a terminal without
  removing control characters [11].

## Git remote helpers

**Discovery and naming.** A URL of the form `<transport>://<address>` that
git cannot handle itself makes git run `git remote-<transport>`; so does
`<transport>::<address>` and the `remote.<name>.vcs` setting. The helper
gets the remote's name and the URL as arguments, and `GIT_DIR` in its
environment [12]. The plugin's name therefore comes straight from a URL,
which may come from a `.gitmodules` file the user never read.

**Wire format.** Git writes commands to the helper's stdin, one per line,
and reads replies from stdout; a blank line ends a list. On a fatal error
the helper writes to stderr and exits [12].

**Versioning.** There is no version number. The first command is always
`capabilities`; the helper lists what it supports, and git uses only those
commands. A capability the helper marks as mandatory with a leading `*`
is a fatal error if git does not know it [12].

**Lifecycle.** One process for the length of one remote operation, as a
child of git [12].

**Bounding a misbehaving helper.** The bound is on *which* helper may run
and *who asked*. `protocol.<name>.allow` sets a policy per helper name:
`always`, `never`, or `user`, the last meaning "only when the user typed
this, not when a command such as recursive submodule setup chose it".
Known-safe transports default to `always`, the `ext` transport (which runs
an arbitrary command) to `never`, and every other helper to `user` [13].

**Vulnerabilities.**

- **CVE-2017-1000117** (unverified link between CVE number and fix; see
  [Unverified](#unverified)). An `ssh://` URL whose host began with `-` was
  passed to `ssh` as an argument and read as an option, running a command
  of the attacker's choice. Root cause: a value from a URL placed on a
  command line where it could be read as an option. The fix forbids such
  host names, port numbers and repository names [14].

## Docker credential helpers

**Discovery and naming.** `credsStore` (one helper for all registries) or
`credHelpers` (one per registry domain) in `~/.docker/config.json` holds
the *suffix* of the program name: `osxkeychain` means
`docker-credential-osxkeychain`, which must be on `PATH`. With nothing
configured, Docker looks for a platform default and otherwise stores the
credentials in the config file [15][16].

**Wire format.** The verb is the first argument: `store`, `get`, `erase`
or `list`. `store` reads a JSON object (`ServerURL`, `Username`, `Secret`)
from stdin. `get` and `erase` read the bare server URL from stdin, not
JSON. `get` writes a JSON object to stdout. Error text also goes to
*stdout*, and the client library recognises particular errors by matching
that text against fixed messages [15][16][17].

**Versioning.** None in the protocol. The reference library adds a
`version` verb that prints the helper's own version [18].

**Lifecycle.** One process per operation; the client collects all of
stdout and waits for exit [19].

**Bounding a misbehaving helper.** The reference client runs the helper
without a shell, passes stderr through to the user, and sets no time limit
and no output size limit [19].

**Vulnerabilities.**

- **CVE-2021-41092.** With a `credsStore` or `credHelpers` entry naming a
  helper that could not be run, `docker login my-registry` sent the
  credentials to `registry-1.docker.io` instead. Root cause: a plugin that
  failed to start was handled by continuing with a default, not by
  stopping [20].
- **CVE-2019-15752** (unverified; no vendor advisory found). Docker
  Desktop for Windows ran `docker-credential-wincred.exe` from a directory
  under `%PROGRAMDATA%` that low-privilege users could write to, so a
  planted program ran as an administrator. Root cause: a plugin directory
  writable by a less privileged user [21].
- **CVE-2025-15558.** The same class for Docker's CLI plugins (a sibling
  mechanism, not credential helpers): the CLI on Windows searched
  `C:\ProgramData\Docker\cli-plugins`, which does not exist by default and
  which any user can create. The fix removed the directory from the search
  list [22].
- **CVE-2019-1020014.** A double free in the helpers' own `List`
  functions: a memory-safety bug inside a plugin, not a contract flaw [23].

## kubectl exec credential plugins

**Discovery and naming.** There is no naming convention. The kubeconfig
file names the `command`, its `args` and extra `env`. A relative path with
a slash is resolved against the kubeconfig's directory; a bare name is
looked up on `PATH`. `installHint` is text shown when the program is
missing [24][25]. (kubectl's separate *command* plugins use a `kubectl-`
prefix on `PATH`, warn when one plugin shadows another, and cannot
override built-in commands [26].)

**Wire format.** Input is a JSON `ExecCredential` object in the
`KUBERNETES_EXEC_INFO` environment variable. Output is a JSON
`ExecCredential` on stdout carrying a token or a certificate and key.
Stdout carries only the answer; stderr goes to the user. The config
declares whether the plugin needs the terminal (`interactiveMode`: `Never`,
`IfAvailable`, `Always`), and the input tells the plugin whether it has
one [24][25].

**Versioning.** The config names the `apiVersion` the plugin speaks
(`client.authentication.k8s.io/v1`), and the plugin's answer must carry
the same one or it is rejected. A plugin that supports several versions
reads the wanted one from the input object [24][25]. Fields that were
optional in `v1beta1` became required in `v1` [24].

**Lifecycle.** One process per credential refresh. The answer may carry
`expirationTimestamp`; the host keeps the credential until then, until the
server answers 401, or until the host exits [24].

**Bounding a misbehaving plugin.** The plugin is run without a shell and
with no time limit [25]. The answer must decode, match the version, and
hold either a token or both halves of a key pair [25]. Since Kubernetes
1.35 the user's own preferences file (`kuberc`, separate from kubeconfig)
can set `credentialPluginPolicy` to `AllowAll`, `DenyAll` or `Allowlist`.
An allowlist that is empty or has an all-empty entry is an error, not
"allow all", so that a misspelt key cannot silently disable it; an unset
policy still means `AllowAll` for compatibility [27][25].

**Vulnerabilities.** No CVE specific to exec plugins was found. The
standing hazard is documented, not patched: "Only use kubeconfig files
from trusted sources. Using a specially-crafted kubeconfig file could
result in malicious code execution or file exposure" [28]. Root cause: the
file that says *where the cluster is* also says *which program to run*,
and such files are routinely passed between people. The allowlist above
answers this by moving the decision into a file that is not passed around.
Two older client-go advisories concern credentials written to logs at
high verbosity (CVE-2019-11250, CVE-2020-8565); they are about the host's
logging, not the plugin contract [29].

## Terraform providers (go-plugin)

**Discovery and naming.** A provider is named by a registry address
(`HOSTNAME/NAMESPACE/TYPE`), not by a search of `PATH`. `terraform init`
installs it from the registry or from a local mirror directory into a
cache, where the program is named `terraform-provider-TYPE`. A
`dev_overrides` block points a provider at a local directory for
development [30]. The versions and checksums chosen are written to a lock
file; later installs must match a recorded checksum, and before starting a
provider Terraform checks the cached package against the lock file again.
The documentation calls this trust on first use [31][32].

**Wire format.** Two layers. First, the plugin prints one line to stdout,
fields separated by `|`: go-plugin's own protocol version, the
application's protocol version, the network type (`unix` or `tcp`), the
address, the RPC protocol (`grpc`), and optionally a certificate. Then the
host connects to that address and everything else is gRPC, defined by
`.proto` files [33][34][35]. Terraform's own documentation says the
start-up handshake "is not currently documented" [35]; go-plugin's
`internals.md` documents the first five fields, and the sixth and a
seventh are visible only in the source [33][34].

**Versioning.** The handshake carries two numbers; a go-plugin version
other than `1` "will cause your plugin to not load" [33]. The host also
sends the list of application versions it accepts in
`PLUGIN_PROTOCOL_VERSIONS` and the plugin picks one [34]. Terraform's
rules: a major version changes on a break and is part of the protobuf
package name (`tfplugin5`, `tfplugin6`), so one plugin can serve several
majors; minor versions add only optional things, are "not represented
directly on the wire", and are found by feature detection. When there is
no common major, the error names the provider version that would work
[35]. The source shows the cost of an unplanned extension: a seventh
handshake field could not simply be appended, because old hosts split the
line into at most six parts, so it is sent only when the host sets an
environment variable to say it can cope [34].

**Lifecycle.** A long-lived child process that the host starts, uses for
many calls and then kills [35]. A "magic cookie" environment variable must
be set or the plugin prints "This binary is a plugin. These are not meant
to be executed directly" and exits; go-plugin describes the cookie as "a
very basic verification", and Terraform's value is a constant in public
source, so it is a guard against accidents, not a secret [34][36].

**Bounding a misbehaving plugin.** go-plugin's host side waits for the
handshake for `StartTimeout`, one minute by default, and fails with
"timeout while waiting for plugin to start"; it reports a plugin that
exits first, and a first line it cannot parse as "Unrecognized remote
plugin message". `Kill` asks the plugin to stop, waits two seconds, then
kills the process [37]. `SecureConfig` checks the program file against a
checksum before starting it, and `AutoMTLS` makes host and plugin
authenticate each other on the local socket with one-time certificates
[37]; Terraform turns `AutoMTLS` on unless `TF_DISABLE_PLUGIN_TLS` is set
[32]. Plugin stdout after the handshake and all of stderr are forwarded to
the host's log [38][32]. No per-call time limit is set by go-plugin
itself.

**Vulnerabilities.** GitHub's advisory database lists none for
`github.com/hashicorp/go-plugin`, and none for
`github.com/hashicorp/terraform` that concerns the plugin protocol (the
two listed are about `init` file writes and remote state) [39]. This is an
absence in one database, not proof there are none.

## CNI plugins

**Discovery and naming.** The network configuration's `type` field "matches
the name of the CNI plugin binary on disk". The host looks for a file of
that name in the directories listed in `CNI_PATH`, a list the administrator
supplies, not the user's `PATH`. The specification now says `type` "must
not contain characters disallowed in file paths for the system (e.g. / or
\\)", and the reference library rejects a name containing a path separator
[40][41].

**Wire format.** The verb and the fixed parameters travel in environment
variables (`CNI_COMMAND`, `CNI_CONTAINERID` and others); the configuration
is JSON on stdin; the result is JSON on stdout. A failure is a non-zero
exit with a JSON error object holding a numeric `code`, a `msg` and
`details`. Identifiers the host passes have a stated character set
(alphanumeric start, then alphanumerics, underscore, dot, hyphen) [40].

**Versioning.** The specification has its own semantic version,
independent of any implementation's release number, with released versions
kept as tags. Every configuration and every result carries `cniVersion`.
The `VERSION` verb makes a plugin list every version it supports; a
configuration lists the versions it supports; the host must pick the
highest in common. Within a major version the format "MUST remain
backwards and forwards compatible" [40].

**Lifecycle.** One process per operation (`ADD`, `DEL`, `CHECK`, `GC`,
`STATUS`, `VERSION`). The plugin keeps its own state on the host. The
specification states what the host may run at once: never two operations
for the same container in parallel [40]. `STATUS` lets the host ask "are
you ready?" without side effects, and the plugin answers with defined
error codes when, for example, a daemon it needs is down [40].

**Bounding a misbehaving plugin.** The specification sets no time limit.
The reference library runs the plugin under the caller's cancellable
context, so the embedding runtime chooses the limit, and it captures
stderr and attaches it to the error [42].

**Vulnerabilities.**

- **CVE-2021-20206.** `type` could contain `../`, so a network
  configuration could run any program on the machine, "such as 'reboot'".
  Root cause: a plugin name taken from configuration was joined to a
  directory without being checked [43]. The path-separator rule above is
  the fix [41].

## age plugins

**Discovery and naming.** The plugin's name is carried inside the data: a
recipient string begins `age1NAME1…` and an identity string
`AGE-PLUGIN-NAME-…`, and the host runs `age-plugin-NAME` from `PATH`. The
specification gives the name a grammar (`1*(ALPHA / DIGIT / "-" / "_" /
"." / "+")`), says it "MUST NOT contain path separators", and says "paths
relative to the current working directory MUST NOT be searched, even on
platforms or systems where this is the default". When two programs have
the same name, the first on `PATH` wins [44].

**Wire format.** Text stanzas on the plugin's stdin and stdout, in the
same format as the age file header: a line `-> command args…` followed by
a base64 body. A session is a series of phases; each phase has one side in
control and ends with `done`. The plugin never touches the terminal: to
show a message or ask for a PIN it sends `msg`, `confirm`,
`request-public` or `request-secret`, and the host does the asking, and
may answer `fail` if it has no way to [44].

**Versioning.** The host passes `--age-plugin=recipient-v1` or
`--age-plugin=identity-v1`; the name and version of the conversation are
one argument, and "a plugin MUST refuse to start if it does not know about
the requested state machine". Within a version, additions are allowed: in
a one-way phase unknown commands "MUST" be ignored, and in a two-way phase
answered with `unsupported`. To keep that promise honest the specification
allows "grease": either side may send random unknown commands, so an
implementation that fails on them is found early. The error-handling
section is still marked "TODO" [44].

**Lifecycle.** One process per file operation. The same program is
expected to serve other purposes (such as generating keys) when started
with other arguments. A plugin that needs something long-lived is expected
to be a short-lived program that talks to its own daemon. "Plugins MUST
NOT make any assumptions about the working directory" [44].

**Bounding a misbehaving plugin.** The specification says what a plugin's
early exit means for each use: during encryption the failure must reach
the user; during decryption the host may ignore it and try another plugin.
It defines no time limit [44].

**Vulnerabilities.**

- **GHSA-32gq-x56h-299c** (age, no CVE number; the same flaw in the Rust
  implementation is GHSA-4fg7-vxc8-qx5w, and in a Python binding
  CVE-2024-56327). "A plugin name containing a path separator may allow an
  attacker to execute an arbitrary binary", the name arriving in "an
  attacker-controlled recipient or identity string". Root cause: the same
  as CNI's, a plugin name taken from data and not checked before it became
  a path [45][46].

## What the vulnerabilities have in common

| Root cause | Cases | Sources |
| --- | --- | --- |
| Plugin name from untrusted data becomes a path | CNI `type`; age recipient strings | [43][45] |
| Untrusted file chooses the program to run | kubeconfig `exec`; git URL schemes | [28][13] |
| Plugin directory writable by another user | Docker Desktop `version-bin`; Docker CLI `cli-plugins` | [21][22] |
| Separator bytes in values of a line-based format | git LF, git CR, Credential Manager, GitHub Desktop, Git LFS | [4][6][7][8][9] |
| Two implementations parse the same bytes differently | CR as line end in .NET and Node.js | [6][7] |
| Missing field read as a wildcard | git blank host | [5] |
| Value read as a command-line option | git `ssh://-o…` | [14] |
| Plugin failure handled by falling back | Docker login to the wrong registry | [20] |
| Plugin answers more widely than asked | GitHub CLI tokens for any host | [10] |
| Untrusted text printed to a terminal | git prompt escape sequences | [11] |
| Secrets in host logs | client-go verbose logging | [29] |

## What a small, long-lived, third-party-friendly contract needs

Each point follows from the sources above. The reasoning from prior art to
climon2 is this survey's own; the decisions belong to the map's other
tickets.

1. **A name grammar, checked before any path is built.** A short allowed
   character set, no path separators, no leading `-` or `.`, checked by
   the host at the one place a name becomes a file name. CNI and age both
   shipped without the check and both had to add it [41][43][44][45].
2. **The plugin is chosen only by the user's own settings.** Never by an
   address, a link invitation, a relay's answer or anything a peer sends.
   kubeconfig and git URLs show the cost of letting passed-around data
   name a program, and both later added a user-side policy
   [13][27][28].
3. **A fixed search location that only the user can write.** Not the
   working directory (age says so in terms [44]); not a shared machine
   directory, least of all on Windows [21][22]. CNI's explicit directory
   list is the model, not an inherited `PATH` [40].
4. **No shell, and no untrusted value as an argument.** Run the program
   directly with a fixed argument list; send every variable value in the
   message body. Git's shell-run helper strings and the `ssh://-o` flaw
   are the counter-examples [1][14].
5. **Stdout carries only protocol; stderr is for the person.** kubectl,
   CNI, age and git all keep this split [1][24][40][44]. Docker's
   error-text-on-stdout, matched against fixed strings, is the design to
   avoid [16][17].
6. **A framing in which a value cannot break the frame.** A line-based
   `key=value` format with raw values was injected in five programs
   [4][6][7][8][9]. Use a format with real escaping (JSON, one object per
   line, as CNI and kubectl do) or length-prefixed frames, state the one
   line ending, and state size limits as git does (65535 bytes a line)
   [2]. Then reject control characters in fields that should not have
   them anyway.
7. **Requests are complete, and absence never means "any".** Every
   required field is always present; a plugin must refuse a request that
   lacks one [5].
8. **A version in the first exchange, with the rules for growth written
   down at version 1.** Name the version in the invocation (age) or the
   first message (CNI, kubectl) and have the plugin refuse a version it
   does not know [24][40][44]. Fix the rules for additions at the start:
   unknown fields ignored, unknown requests answered "unsupported", new
   behaviour announced by capability and never sent to a side that did not
   announce it [2][12][44]. go-plugin's seventh handshake field shows what
   happens when the first version leaves no room [34]. Version the
   *document*, separately from any climon2 release, as CNI does [40].
9. **A way to ask a plugin what it supports without side effects.** CNI's
   `VERSION` and `STATUS`, git's `capability` [2][40]. This is also what a
   conformance kit would call first.
10. **Errors with a stable machine code, apart from the human text.** CNI
    defines numeric codes and keeps the message separate [40]; Docker
    matches message text [17]; age left errors "TODO" [44]. A third-party
    contract should define them at version 1.
11. **The host sets every time limit.** None of the hosts surveyed limits
    a running plugin by default except go-plugin's one-minute start
    [19][25][37]. climon2 already has a 10-second dial bound and a
    30-second handshake deadline; the contract should state a start
    deadline, a per-request deadline and a stop sequence (ask, wait, kill;
    go-plugin waits two seconds [37]), and say that the host may kill the
    plugin at any time, so the plugin must tolerate it.
12. **Failure stops; it never falls back to something wider.** A plugin
    that is missing, fails to start, times out or answers badly produces
    an error the user sees, plus an install hint if one is configured
    [20][24]. It must not silently select another transport or address.
13. **Everything a plugin returns is an untrusted hint, checked by the
    host.** This matches the map's binding decision that a link-side
    plugin only supplies candidate addresses and the pinned-key handshake
    decides. The host validates the shape of each returned address, limits
    how many it accepts, and strips control characters before any
    plugin-supplied text reaches a terminal [11].
14. **The plugin gets the least it needs, and the contract says what that
    is.** State exactly which fields a request holds; never include key
    material or tokens the plugin does not need; never log request or
    response bodies at any verbosity [10][29]. A plugin may only widen
    nothing: it answers the question asked [10].
15. **The plugin never owns the terminal.** If a plugin must tell the user
    something (sign in to the provider, for instance), it asks the host to
    show it, as age does, and the host may refuse [44]. kubectl's
    `interactiveMode` is the weaker form of the same idea [24]. This fits
    a monitor that already owns the screen.
16. **Lifetime is decided, and state is the plugin's own business.**
    Short-lived, one process per request, is the simplest contract to
    write and to bound, and five of the seven systems use it. A tunnel
    that must stay up is a long-lived thing: either the contract has a
    long-lived mode with a readiness line and a defined stop (go-plugin's
    handshake line is the model [33]), or the plugin starts and manages its
    own background process as age expects of agents [44]. The contract
    should also say what the host may run at once, as CNI does [40],
    because one hub-side plugin may serve several monitors.
17. **No assumptions about the working directory or the environment.** age
    forbids relying on the working directory [44]; go-plugin offers
    `SkipHostEnv` to start a plugin without the host's environment [37].
    The contract should list the environment variables the host sets and
    say whether the rest of the environment is passed on.
18. **A guard against running the plugin by hand is cheap and optional.**
    go-plugin's magic cookie gives a clear message when a user runs the
    program directly; it is not a security measure [34][36].

Things the surveyed systems do that a small contract can leave out: a
registry with signed checksums and a lock file (Terraform [31]), mutual TLS
on a local socket (go-plugin [37]), and gRPC. They pay for themselves when
plugins are downloaded automatically and stay running; a transport plugin
that the user installs by hand and that speaks over its own stdin and
stdout needs none of them. Checking a recorded checksum before each start
[32][37] is the one piece worth weighing, since it would catch a plugin
file replaced behind the user's back.

## Unverified

- **CVE-2019-15752** rests on the NVD-derived GitHub advisory record only
  [21]. No Docker advisory or release note was found.
- **CVE-2017-1000117** is tied to the git 2.7.6 release note [14] by the
  NVD-derived record; the release note itself gives no CVE number.
- **"No time limit"** for git, Docker's helper client, client-go and the
  CNI and age specifications means none was seen in the files cited
  [3][19][25][40][44]. For git only the helper-launch function was read.
  Callers further out may impose limits of their own.
- **How the Docker CLI itself calls helpers** was read from the reference
  client library [17][19] and the CLI documentation [16], not from the
  CLI's source. The fix commit for CVE-2021-41092 was not read; the root
  cause given is the advisory's own description [20].
- **Terraform registry signing** is cited only through the lock file
  documentation's mention of signed checksums [31]; the publishing
  documentation was not read.
- **The Rust age advisory** GHSA-4fg7-vxc8-qx5w was not read directly; it
  is cited as described by the Go advisory and the pyrage record [45][46].
- **No go-plugin or exec-plugin CVE** was found by querying GitHub's
  advisory database by package [39]; other databases were not searched.
- **Kubernetes 1.35** as the release that introduced the credential plugin
  policy is inferred from the sentence "identical to that of Kubernetes
  versions prior to 1.35" [27].

## Sources

1. git, `gitcredentials(7)`: <https://git-scm.com/docs/gitcredentials>
   (`Documentation/gitcredentials.adoc`).
2. git, `git-credential(1)`, "Input/Output Format" and "Capability
   Input/Output Format": <https://git-scm.com/docs/git-credential#IOFMT>.
3. git, `credential.c` (`credential_write_item`, `run_credential_helper`):
   <https://github.com/git/git/blob/master/credential.c>.
4. git advisory GHSA-qm7j-c969-7j4q (CVE-2020-5260):
   <https://github.com/git/git/security/advisories/GHSA-qm7j-c969-7j4q>.
5. git advisory GHSA-hjc9-x69f-jqj7 (CVE-2020-11008):
   <https://github.com/git/git/security/advisories/GHSA-hjc9-x69f-jqj7>.
6. git advisory GHSA-r5ph-xg7q-xfrp (CVE-2024-52006):
   <https://github.com/git/git/security/advisories/GHSA-r5ph-xg7q-xfrp>.
7. Git Credential Manager advisory GHSA-86c2-4x57-wc8g (CVE-2024-50338):
   <https://github.com/git-ecosystem/git-credential-manager/security/advisories/GHSA-86c2-4x57-wc8g>.
8. GitHub Desktop advisory GHSA-36mm-rh9q-cpqq (CVE-2025-23040):
   <https://github.com/desktop/desktop/security/advisories/GHSA-36mm-rh9q-cpqq>.
9. Git LFS advisory GHSA-q6r2-x2cc-vrp7 (CVE-2024-53263):
   <https://github.com/git-lfs/git-lfs/security/advisories/GHSA-q6r2-x2cc-vrp7>.
10. GitHub CLI advisory GHSA-jwcm-9g39-pmcw (CVE-2024-53858):
    <https://github.com/cli/cli/security/advisories/GHSA-jwcm-9g39-pmcw>.
11. git advisory GHSA-hmg8-h7qf-7cxr (CVE-2024-50349):
    <https://github.com/git/git/security/advisories/GHSA-hmg8-h7qf-7cxr>.
12. git, `gitremote-helpers(7)`: <https://git-scm.com/docs/gitremote-helpers>.
13. git, `protocol.allow` configuration:
    <https://git-scm.com/docs/git-config#Documentation/git-config.txt-protocolallow>
    (`Documentation/config/protocol.adoc`).
14. git 2.7.6 release notes:
    <https://github.com/git/git/blob/master/Documentation/RelNotes/2.7.6.adoc>;
    CVE record: <https://github.com/advisories/GHSA-q5x8-47cx-6m4p>.
15. docker-credential-helpers README:
    <https://github.com/docker/docker-credential-helpers/blob/master/README.md>.
16. Docker CLI, `docker login` reference, "Credential stores" and
    "Credential helper protocol":
    <https://github.com/docker/cli/blob/master/docs/reference/commandline/login.md>.
17. docker-credential-helpers, `client/client.go`:
    <https://github.com/docker/docker-credential-helpers/blob/master/client/client.go>.
18. docker-credential-helpers, `credentials/credentials.go`:
    <https://github.com/docker/docker-credential-helpers/blob/master/credentials/credentials.go>.
19. docker-credential-helpers, `client/command.go`:
    <https://github.com/docker/docker-credential-helpers/blob/master/client/command.go>.
20. Docker CLI advisory GHSA-99pg-grm5-qq3v (CVE-2021-41092):
    <https://github.com/docker/cli/security/advisories/GHSA-99pg-grm5-qq3v>.
21. GitHub advisory record GHSA-pg68-prcj-h956 (CVE-2019-15752, from NVD):
    <https://github.com/advisories/GHSA-pg68-prcj-h956>.
22. Docker CLI advisory GHSA-p436-gjf2-799p (CVE-2025-15558):
    <https://github.com/docker/cli/security/advisories/GHSA-p436-gjf2-799p>.
23. GitHub advisory record GHSA-h8cp-ph26-xwmv (CVE-2019-1020014) and the
    fix:
    <https://github.com/docker/docker-credential-helpers/commit/1c9f7ede70a5ab9851f4c9cb37d317fd89cd318a>.
24. Kubernetes, "Authenticating", section "client-go credential plugins":
    <https://kubernetes.io/docs/reference/access-authn-authz/authentication/#client-go-credential-plugins>.
25. client-go, `plugin/pkg/client/auth/exec/exec.go`:
    <https://github.com/kubernetes/client-go/blob/master/plugin/pkg/client/auth/exec/exec.go>.
26. Kubernetes, "Extend kubectl with plugins":
    <https://kubernetes.io/docs/tasks/extend-kubectl/kubectl-plugins/>.
27. Kubernetes, "Kubectl user preferences (kuberc)", sections
    `credentialPluginPolicy` and `credentialPluginAllowlist`:
    <https://kubernetes.io/docs/reference/kubectl/kuberc/>.
28. Kubernetes, "Organizing Cluster Access Using kubeconfig Files":
    <https://kubernetes.io/docs/concepts/configuration/organize-cluster-access-kubeconfig/>.
29. GitHub advisory records GHSA-jmrx-5g74-6v2f (CVE-2019-11250) and
    GHSA-8cfg-vx93-jvxw (CVE-2020-8565):
    <https://github.com/advisories/GHSA-jmrx-5g74-6v2f>,
    <https://github.com/advisories/GHSA-8cfg-vx93-jvxw>.
30. Terraform, "CLI Configuration File", sections "Provider Installation",
    "Implied Local Mirror Directories" and "Development Overrides":
    <https://developer.hashicorp.com/terraform/cli/config/config-file>.
31. Terraform, "Dependency Lock File", section "Checksum verification":
    <https://developer.hashicorp.com/terraform/language/files/dependency-lock>.
32. Terraform, `internal/command/meta_providers.go`:
    <https://github.com/hashicorp/terraform/blob/main/internal/command/meta_providers.go>.
33. go-plugin, `docs/internals.md`:
    <https://github.com/hashicorp/go-plugin/blob/main/docs/internals.md>.
34. go-plugin, `server.go`:
    <https://github.com/hashicorp/go-plugin/blob/main/server.go>.
35. Terraform, `docs/plugin-protocol/README.md`:
    <https://github.com/hashicorp/terraform/blob/main/docs/plugin-protocol/README.md>.
36. Terraform, `internal/plugin/serve.go`:
    <https://github.com/hashicorp/terraform/blob/main/internal/plugin/serve.go>.
37. go-plugin, `client.go`:
    <https://github.com/hashicorp/go-plugin/blob/main/client.go>.
38. go-plugin README, "Features":
    <https://github.com/hashicorp/go-plugin/blob/main/README.md>.
39. GitHub advisory database, queried by package on 2026-12-11:
    <https://github.com/advisories?query=github.com%2Fhashicorp%2Fgo-plugin>.
40. CNI specification 1.1.0:
    <https://github.com/containernetworking/cni/blob/main/SPEC.md>.
41. CNI library, `pkg/invoke/find.go`:
    <https://github.com/containernetworking/cni/blob/main/pkg/invoke/find.go>.
42. CNI library, `pkg/invoke/raw_exec.go`:
    <https://github.com/containernetworking/cni/blob/main/pkg/invoke/raw_exec.go>.
43. GitHub advisory record GHSA-xjqr-g762-pxwp (CVE-2021-20206) and the fix:
    <https://github.com/advisories/GHSA-xjqr-g762-pxwp>,
    <https://github.com/containernetworking/cni/pull/808>.
44. C2SP, "Plugin system for age": <https://c2sp.org/age-plugin>
    (`age-plugin.md` in <https://github.com/C2SP/C2SP>).
45. age advisory GHSA-32gq-x56h-299c:
    <https://github.com/FiloSottile/age/security/advisories/GHSA-32gq-x56h-299c>.
46. pyrage advisory GHSA-47h8-jmp3-9f28 (CVE-2024-56327):
    <https://github.com/advisories/GHSA-47h8-jmp3-9f28>.
