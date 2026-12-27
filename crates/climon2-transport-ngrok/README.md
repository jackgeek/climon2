# climon2-transport-ngrok

climon2's own [transport plugin](../../docs/for-humans/behaviour/transport-plugin/README.md)
for ngrok, installed in the version folder with its metadata file
`climon2-transport-ngrok.toml`. ngrok is a company that runs a service of the
same name: it gives a port on the user's machine an address on the internet, an
**endpoint**. `ngrok` is its command-line program, which the user installs. Its
login is an **authtoken**, a secret text the user copies from their ngrok
account.

## What it does

| Where it runs | What it does |
|---|---|
| Beside the web monitor ([#2427](https://github.com/jackgeek/climon2/issues/2427)) and beside a relay ([#2428](https://github.com/jackgeek/climon2/issues/2428)) | Finds `ngrok`, learns whether it has a login, and asks the user for their authtoken when it has none. It opens no endpoint yet: once there is a login it reports `failed`, "this climon2 cannot open an ngrok endpoint yet". |
| Beside a hub monitor | Nothing. A relay's ngrok address is one any hub monitor can dial, so the plugin has no hub end. climon2 does not start it there and says `Not loaded`. |

It drives the user's own `ngrok` program, version 3.39.14 or later, with three
commands and no other:

- `ngrok version`, once.
- `ngrok start --none`, with its log on standard output as JSON. It connects to
  the service with the user's login and opens no endpoint. Only such a start
  shows whether the login is good. The plugin ends it as soon as it shows that.
- `ngrok config add-authtoken`, once for each authtoken the user pastes.

**Finding the program.** The `program` option, a full path, or else `PATH`. It
never looks in the working directory. A program that is missing, will not run or
is too old is `retrying` with `provider-missing` and one step to take, and is
looked for again every 60 seconds. 3.39.14 is the only version the plugin's
decisions were measured against, so it is the oldest one taken
([Define what the ngrok plugin does](https://github.com/jackgeek/climon2/issues/935)).
On Windows the message names ngrok's own download, because the packages of
`winget` and of the Store were older than that when they were measured.

**The settings of a start.** `ngrok` reads the user's own configuration file
first, if there is one, and then a file of the plugin's that turns off ngrok's
local control interface, which any program on the machine could use. The
plugin's file holds nothing else. It is in a temporary folder only the user can
read, gone when the start is over. A plugin that is killed leaves it behind. The
plugin never opens the user's file: it looks only at its time and size.

## Options

| Option | What it holds |
|---|---|
| `program` | The full path of `ngrok`. |
| `domain` | A host name of two parts or more, in letters, digits and hyphens. No scheme, port, path or `*`. |
| `tcp_address` | Such a host name, a colon and a port from 1 to 65535. |
| `allow_emails` | A list of one email address or more. The part before the `@` is letters, digits and `.`, `_`, `%`, `+` and `-`, so no quotation mark and no backslash. |
| `public` | `true` or `false`, the default. |

Any other key, `authtoken` among them, a value of the wrong type and a value
outside these forms are `bad-options`, naming the option, in every role. Only
`program` is used so far. The others are read and checked, and wait for the
endpoints. An empty `allow_emails` is refused, so that a list with nobody in it
is never taken for no list.

## Signing in

The plugin asks for the authtoken in one hidden
[`ask`](../../docs/for-humans/protocol/transport-plugin/ask.md) prompt of its
host, which names the page of the ngrok account that shows it.

- **When it asks.** When `ngrok` says it has no authtoken (`ERR_NGROK_4018`), a
  malformed one (`ERR_NGROK_105`) or a revoked one (`ERR_NGROK_107`). The state
  is `sign-in-needed`, and the prompt says which of the three it is. The user is
  asked once for each. They are asked again when the authtoken they pasted is
  wrong too.
- **An answer that is no authtoken.** One that is not 1 to 256 letters, digits,
  `_` and `-`, or begins with a hyphen, is handed to no program. The plugin asks
  once more and says that it is malformed. Spaces around an authtoken are
  dropped.
- **Backing out.** If the user backs out, or the host has nowhere to prompt, the
  plugin does not ask again. The state's message names the command to run
  instead: `ngrok config add-authtoken`.
- **Trying again.** The plugin starts `ngrok` again every 60 seconds, and sooner
  when ngrok's configuration file has changed, for which it looks every 5
  seconds. So it notices an authtoken saved by hand or through another
  instance of the plugin, and withdraws its prompt with `prompt-done`.
- **`NGROK_AUTHTOKEN`.** `ngrok` takes its authtoken from this environment
  variable before its own file. When that one is malformed or revoked, a saved
  one would not be used, so the plugin says where it comes from and asks for
  none.
- **An authtoken that `ngrok` does not save.** The user is told in the plugin's
  own words, and the plugin does not hand it over again.

### Where the authtoken goes

From the prompt to `ngrok`, which keeps it in its own configuration file. The
plugin writes it to no file, log, state or message, and forgets it when the
command that saves it has begun.

**The limit.** `ngrok` takes an authtoken to save only as an argument of its
command. For the moment that command runs, other programs on the machine may be
able to read it. No other program the plugin runs is given it. This was accepted
when the plugin was decided
([#935](https://github.com/jackgeek/climon2/issues/935), item 10), and it is
the one exception to
[THR-04](../../docs/for-humans/threat-model.md#thr-04). A user who does not want
it can write the authtoken into ngrok's configuration file with an editor: the
plugin notices.

What `ngrok` prints may repeat an authtoken, so none of what the saving command
prints is passed on. Of a start, only the first line of an error that carries
one of ngrok's own codes is, and never for the three codes above. When that line
holds 32 characters or more in a row that an authtoken may have, only the code is
passed on. An error without a code is told in the plugin's own words.

## Working on it

[`climon2-plugin-base`](../climon2-plugin-base/README.md) holds everything that
is not about ngrok. `src/token.rs` holds the authtoken and is the only file that
makes an argument of it. `src/attempt.rs` reads the log of a start, and
`src/configuration.rs` holds the settings a start is given: both are there for
the endpoints to build on.

`tests/contract.rs` keeps the list of every option this plugin has ever shipped
(FP-03) and the values each takes (NG-03). `tests/start.rs` holds finding and
starting `ngrok`, on a clock the test moves (FP-04). `tests/sign_in.rs` plays the
sign-in line by line with no process, and `tests/sign_in_runs.rs` with the
provider stand-in (NG-01, FP-07). The tests that start the plugin with climon2's
own code are in `climon2-plugin-host/tests/plugin/ngrok.rs`.

**No test runs the real `ngrok`.** The provider stand-in plays the scripts in
`tests/scripts/`, whose authtoken is invented. Each says where its shape comes
from:

| Shape | Where it comes from |
|---|---|
| `ngrok version` | Seen from 3.39.14 on Linux. |
| The commands and their flags, `--none` among them | The help of 3.39.14 on Linux. |
| The log's form, `tunnel session started`, `command failed`, and the codes 4018 and 105 | Measured from `ngrok http` 3.39.14 on Linux for the plugin's decisions. |
| The same from `ngrok start --none` | Not measured. The plugin takes the log to be the same. |
| Code 107 in the same form | ngrok's documentation of the code. Not measured. |
| The errors' texts | [ngrok's list of errors](https://ngrok.com/docs/errors/). |
| Where ngrok's configuration file is on each system, that a later file has the last word, and the setting that turns the local interface off | [ngrok's documentation](https://ngrok.com/docs/agent/config/). The effect of the setting was measured on Linux; the file's version 3 form is from the documentation. |
| A user's file of the older version 2 beside the plugin's of version 3 | Not measured. |
| What `ngrok config add-authtoken` prints, and its exit code when it fails | Not measured. The plugin reads only whether the exit code is 0. |

Nothing was measured on macOS or Windows.
