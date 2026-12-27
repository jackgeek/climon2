# climon2-transport-devtunnel

climon2's own [transport plugin](../../docs/for-humans/behaviour/transport-plugin/README.md)
for Microsoft dev tunnels, installed in the version folder with its metadata
file `climon2-transport-devtunnel.toml`. A **dev tunnel** is an address at
Microsoft's service that forwards to a port on the user's machine. `devtunnel`
is Microsoft's command-line program for them, which the user installs.

## What it does

| Where it runs | What it does |
|---|---|
| Beside a hub monitor | Finds `devtunnel`, signs the user in, and says how that stands. It reaches no relay yet ([#2424](https://github.com/jackgeek/climon2/issues/2424)): until a user is signed in a relay's address is `not-ready`, and after that `unsupported`, "this climon2 cannot reach a relay through a dev tunnel yet". |
| Beside the web monitor ([#2422](https://github.com/jackgeek/climon2/issues/2422)) and beside a relay ([#2423](https://github.com/jackgeek/climon2/issues/2423)) | Not built: it reports `failed`, "this climon2 cannot set up a dev tunnel yet", and starts no program. |

Beside a hub monitor it drives the user's own `devtunnel` program, version
1.0.2214 or later: `devtunnel --version` once, then `devtunnel user show
--json` 5 seconds after each answer, and `devtunnel user login -d` while nobody
is signed in. It runs no other command, so it creates, changes and opens
nothing, and it keeps no file of its own.

- **Finding the program.** The `program` option, a full path, or else `PATH`.
  It never looks in the working directory, and on Windows it runs only an
  `.exe`, also when the option names another file. A program that is missing,
  will not run or is too old is `retrying` with `provider-missing` and one step to take:
  `winget` on Windows, `brew` on macOS, Microsoft's install page on Linux. It
  is looked for again every 60 seconds. A changed `PATH` is seen only when the
  monitor starts again.
- **The version.** 1.0.2214 is the only version the plugin's decisions were
  measured against, so it is the oldest one taken
  ([Define what the dev tunnel plugin does](https://github.com/jackgeek/climon2/issues/937)).
  There is no newest one.
- **State.** `up` when the program is there and a user is signed in.
  `sign-in-needed` when `user show` gives any status but `Logged in`, or ends
  with exit code 3. `retrying` with `provider-error` and the program's own
  first line when it ends in another way, does not answer within 15 seconds,
  or answers in a form the plugin does not know. It never sends
  `not-signed-in`.

## Options

| Option | What it holds |
|---|---|
| `program` | The full path of `devtunnel`. |
| `account` | `microsoft`, the default, or `github`: the kind of account to sign in with. |
| `allow_anonymous` | `true` or `false`. Read and checked; nothing uses it until the web role is built. |
| `label` | 1 to 39 letters, digits, hyphens and underscores. Read and checked; nothing uses it until a tunnel is made. |

Any other key, a value of the wrong type and a value outside these forms are
`bad-options`, naming the option, in every role.

## Signing in

Sign-in is by **device code** only: the user opens a web page on any device
and types a short code there. It works over SSH and on a machine with no
desktop. The plugin runs `devtunnel user login -d`, with `-g` for a GitHub
account, and shows the page's address and the code in one
[`show`](../../docs/for-humans/protocol/transport-plugin/show.md) prompt of
its host. The login itself stays with `devtunnel`: the plugin never sees it
and stores nothing.

- **What is shown.** A line of the sign-in is taken only when it names one
  address, that address is a device sign-in page of the account's provider,
  and the word after `code` or `code:` is 4 to 16 capital letters, digits and
  hyphens.
  The pages are `https://microsoft.com/devicelogin`,
  `https://login.microsoft.com/device` and `https://www.microsoft.com/link`
  for a Microsoft account, and `https://github.com/login/device` for GitHub.
  Nothing else the program prints reaches the user. A line that names any
  other address, or a page with no such code, ends the run, and the user is
  told to sign in with `devtunnel user login -d` themselves.
- **Where the code goes.** Into the prompt, and nowhere else: no state, no
  line of standard error and no file holds it.
- **When the prompt goes.** The plugin withdraws it with `prompt-done` when
  `user show` reports a login, however the sign-in was completed: through
  this plugin, another one running for the same user, or `devtunnel` itself.
- **Once.** The sign-in is offered once each time the user is found signed
  out. If they back out, or the host does not show the prompt, the plugin
  ends the run at once, stays in `sign-in-needed` and goes on asking who is
  signed in, without prompting again. When a login has appeared and is lost,
  as exit code 3 says, the sign-in is offered once more.
- **A code that is not used.** When the run ends with nobody signed in, the
  plugin withdraws the code and tells the user, once, to sign in with
  `devtunnel` themselves. A run that ends with exit code 0 has two answers of
  `user show` in which to be borne out, since the first may be older than the
  login. The plugin starts no other run by itself.
- **A host with nowhere to prompt.** The plugin ends the run and never starts
  another. The state's message says how to sign in.
- **A look that fails.** When `user show` gives no answer the state is
  `retrying`, and the sign-in is left as it is.
- **Stopping.** The run of `devtunnel user login -d` ends with the plugin: at
  `stop`, and when its standard input closes.

## Working on it

[`climon2-plugin-base`](../climon2-plugin-base/README.md) holds everything that
is not about dev tunnels. `tests/contract.rs` keeps the list of every option
this plugin has ever shipped (FP-03) and the values each takes (DT-09), and
`tests/hub.rs` runs the hub end on a clock the test moves. `tests/sign_in.rs`
plays the sign-in line by line with no process, and `tests/sign_in_runs.rs`
with the provider stand-in (DT-01, FP-07). The tests that start the plugin with
climon2's own code are in `climon2-plugin-host/tests/plugin/devtunnel.rs`.

**No test runs the real `devtunnel`.** The provider stand-in plays the scripts
in `tests/scripts/`, whose users and codes are invented. Each says where its
shape comes from:

| Shape | Where it comes from |
|---|---|
| `devtunnel --version`, with the service in reach and without it | Seen from 1.0.2214 on Linux. |
| `user show --json` for a signed-in user | Seen from 1.0.2214 on Linux; the values are invented. |
| `user show --json` with nobody signed in; exit code 3 and `Login required.`; exit code 1 and the line of a service out of reach | Measured for the plugin's decisions on Linux. The last two were seen from other commands, not from `user show`. |
| The sign-in's sentence for a GitHub account | The texts the 1.0.2214 program holds. Not seen printed. |
| The sign-in's sentence for a Microsoft account, and the pages' addresses | The sentence Microsoft's sign-in service gives programs to show. Not seen printed by `devtunnel`. |
| A code in capital letters, digits and hyphens | The examples in the providers' documentation. A code in another form is not shown, and the user is told to sign in with `devtunnel`. |
| The stream the sign-in prints on, what it prints after a login, how it ends when a code is not used, and its exit codes | Not measured. The plugin reads both streams and depends on none of the rest but exit code 0. |

Nothing was measured on macOS or Windows.
