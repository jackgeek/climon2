# Starting and stopping

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code restarts and stops a plugin and reads its stderr (#2393), and starts the real process on Linux and macOS (#2396) and on Windows (#2441). A hub monitor starts the plugin a relay's record names (#2399) and stops it once no relay uses it (#2401), and a relay starts the one its user names (#2408); no web monitor starts one yet. `c2 monitor pair` starts one for a single pairing (#2402), and `c2 plugin check` an installed one to test it (#2435).**

The life of one
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts)
process, from the command that starts it to its end. The messages it exchanges
meanwhile are in the [order the shared rules give](README.md#order). See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md).

## How the host starts a plugin

The host makes the [check before every start](files.md#the-check-before-every-start)
and then runs the plugin's program directly, with no shell.

| Surrounding | What the plugin gets |
|---|---|
| Program | The plugin's file, by its full path. Nothing is looked up on `PATH`. |
| Arguments | One word, `serve`. |
| Environment | The user's, unchanged. climon2 adds no variable. |
| Working directory | The [climon2 home](../../../../GLOSSARY.md#installation), which a plugin must not rely on. |
| [Standard streams](../TERMS.md#standard-streams) | Messages on stdin and stdout, diagnostics on stderr. Each is a pipe. |
| Other open files | None. A plugin inherits nothing else the host has open. |
| Process group | On Linux and macOS, one of its own. |
| Job | On Windows, a [job object](https://learn.microsoft.com/windows/win32/procthread/job-objects) of its own. Nothing the plugin starts can leave it. |
| Console | On Windows, one of its own with no window. What the plugin starts shares it, unless the plugin asks for another. |

Everything that varies, such as the role, the port and the options, arrives in
a [message](README.md#contents).

Run in any other way, for instance by hand without `serve`, a plugin prints one
line that says it is a climon2 transport plugin, and exits.

## One process, one role

A plugin runs only while something wants it, as one long-lived process. That
process serves one role and, in the link role, one end.

**Several processes of one plugin may run at once for one climon2 home.** Each
[monitor](../../../../GLOSSARY.md#sessions) starts its own, which serves every
[relay](../../../../GLOSSARY.md#monitor-links) that monitor reaches through the
plugin. A relay on the same machine has another, and the
[web monitor](../../../../GLOSSARY.md#web-monitor) another for the web role.
Monitors do not know of each other's plugins, and climon2 coordinates nothing
between them. [Rule 25](rules.md#rule-25) says what follows for an author.

A monitor starts a plugin when it first dials a relay that names the plugin,
and stops it once none of its relays uses it: each was disconnected,
forgotten or given another transport. It never runs two processes of one
plugin. If a relay wants the plugin while it is still stopping, the monitor
starts the next process when the old one has ended.

## What the user sees

The host shows one of seven words for a plugin. Five are what the plugin last
reported in [`state`](state.md#the-states): `Starting`, `Sign-in needed`, `Up`,
`Retrying` and `Failed`. Two are the host's own:

| Word | When |
|---|---|
| `Not loaded` | The host did not start the plugin, or the plugin ended before it acknowledged [`start`](start.md). It is a warning, never an error: climon2 goes on without the plugin. A [sentence](errors.md#why-a-plugin-is-not-loaded) says why. |
| `Restarting` | The plugin crashed or broke the contract after a good start, and the host starts it again. |

The host does not start a plugin that is `Not loaded` again by itself. It makes
the checks afresh when the plugin is next wanted, as when another relay of the
monitor comes to use it.

## A crash and the restart

A plugin has had a **good start** once it has acknowledged `start`. What
happens when its process ends without a [`stop`](stop.md) depends on whether it
had one.

- **A protocol violation** makes the host kill the plugin at once, with every
  process it started. It gets no `stop` and no time. The host then treats it
  as a plugin that crashed.
- **A crash** is a plugin whose process exits, that closes its stdout, or
  that [stops reading its stdin](README.md#messages-on-the-wire). The host
  kills whatever the plugin started and left behind.
- **Last lines count.** What a plugin wrote before it exited is read before
  the exit is acted on, so a refusal in an answer, or a violation, is the
  reason the user reads. Only when the host finds the plugin gone by writing
  to it does it read nothing more.
- **The exit is that of the process the host started**, whatever still runs.
  A program the plugin started may hold the plugin's stdout open or go on
  writing to it: the plugin has exited all the same. So a plugin that is a
  small launcher must become the real program, as `exec` does in a shell, or
  stay until that program ends.
- **After a good start** the host starts the plugin again. Meanwhile it shows
  the state `Restarting`, with `it exited unexpectedly` or
  `it broke the contract`, until the new process has acknowledged `start`.
  The new process is a fresh one: it gets [`hello`](hello.md) and `start`
  again, with the same options, and nothing the old process said is kept. At
  the hub end an open [`resolve`](resolve.md) ends without candidates when the
  old process ends, and the new process is asked under new handles.
- **Before a good start** the plugin is `Not loaded`, with the same sentence,
  and is not started again until it is next wanted. This holds at a first
  start and at a restart alike.

The host waits before each restart. The delay is 1 second after the first
crash and doubles with each crash that follows, up to 60 seconds: 1, 2, 4, 8,
16, 32, 60, 60. It is counted from the moment the host sees the crash. Once a
plugin has stayed up for 60 seconds after a good start, the delay after its
next crash is 1 second again.

Before every restart the host makes the same checks as before a first start:
the plugin's files, its metadata file and its options. The options are the ones
the host read when the host itself started. A plugin that fails a check, and a
restarted plugin that the host refuses at `hello` or `start`, is `Not loaded`,
and the restarts end there.

An established [monitor link](../../../../GLOSSARY.md#monitor-links) or web
monitor session is not cut by any of this. A plugin's crash costs only what
the plugin itself contributed.

## Standard error

A plugin writes diagnostics to stderr as lines of text. The host reads them
from the first message until it kills the plugin, and keeps them only for its
own log:

- each line is made [plain](README.md#plain-text), so it cannot move a
  cursor, change a colour or hide part of itself where the log is read;
- a line feed ends a line, and an empty line is not kept;
- the first 500 [bytes](../TERMS.md#byte) of a line are kept, and bytes that
  are not [UTF-8](../TERMS.md#unicode-and-utf-8) read as U+FFFD;
- at most 65,536 bytes of lines are kept from one plugin process. A line is
  kept whole or not at all, and the first that does not fit ends the keeping;
- a process started after a crash has only what the process before it left
  of those 65,536 bytes. Once a process has stayed up 60 seconds after its
  good start, the process that follows its crash has all of them again.

No surface shows a plugin's stderr: not a state line, a notice or a prompt.
Text for the user goes in an [error's message](errors.md#an-error) or a
[prompt](show.md). A plugin must not write a secret to stderr.

## How a plugin ends

The host [stops](stop.md) a plugin with the message `stop` and a closed stdin,
and kills it 5 seconds later if it has not [exited](#a-crash-and-the-restart).
It may also kill it at any
time, with no notice.

Everything a plugin started ends with it. On Linux and macOS the host kills the
plugin's process group, so a plugin leaves the programs it starts in that
group: one it moves to another group or session is not ended. On Windows the
host ends the job the plugin runs in. On every system it does so as soon as
the plugin's own process has exited and what that wrote is read.

A host can itself be killed, and then sends nothing. The plugin's stdin closes
all the same, and the plugin must take everything down. For a plugin that does
not:

| System | When the host is killed |
|---|---|
| Linux | The plugin and everything in its process group are ended. This needs Linux 5.9 or later; on an older kernel Linux is as macOS. |
| Windows | The job ends the plugin and everything it started. |
| macOS | Nothing ends it. The plugin can outlive the host. This is a known limit. |

## Related

- [`stop`](stop.md) has the exact order of a stop.
- [Limits and deadlines](limits.md) lists every time and size named here.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenarios PLG-05, PLG-06 and WIRE-11 to WIRE-15.
