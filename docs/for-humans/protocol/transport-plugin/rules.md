# Rules for authors

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code enforces every rule marked `Host`. A hub monitor starts the plugin a relay's record names (#2399), and a relay the one its user names (#2408); no web monitor starts one yet. `c2 monitor pair` starts one for a single pairing (#2402), and `c2 plugin check` an installed one to test it (#2435).**

What the author of a
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts)
promises its users. climon2's own plugins keep every rule. See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md), which introduce the
words used here.

A plugin runs as the user and is not [sandboxed](../TERMS.md#sandboxing), so
most rules rest with its author. The last column says who keeps each one:

- **Host**: climon2 enforces it. A plugin that breaks it is refused or killed.
- **Author**: only the author can keep it. climon2 cannot tell, or does not
  act, when it is broken.

The command `c2 plugin check transport <name>` runs an installed plugin and
tests some of these rules. [What it tests](#what-c2-plugin-check-tests) says
which, and what a pass does not show.

The numbers are stable. A rule keeps its number for good, a new rule takes the
next free number whatever its section, and the number of a rule that is
withdrawn is not used again.

## Messages

| No. | Rule | Kept by |
|---|---|---|
| <a id="rule-1"></a>1 | **Write only messages to stdout.** Each is one [JSON](../TERMS.md#json) object in [UTF-8](../TERMS.md#unicode-and-utf-8) on one line, ended by a single line feed, as the [shared rules](README.md#messages-on-the-wire) say. | Host |
| <a id="rule-2"></a>2 | **Keep the order.** Send nothing before your reply to [`hello`](hello.md), and no `state`, `show`, `ask` or `ready` before you have acknowledged [`start`](start.md). | Host |
| <a id="rule-3"></a>3 | **Answer `hello` truthfully.** Pick a version the host offered, give the name you were started under, and claim every role and end your [metadata file](metadata-file.md) states. | Host |
| <a id="rule-4"></a>4 | **Do nothing because of `hello`.** Start nothing and contact nobody before `start`, so that a plugin can be asked what it is without effect. | Author |
| <a id="rule-5"></a>5 | **Let the contract grow.** Ignore a field or a notification you do not know, and answer a request you do not know with "[method not found](errors.md#the-numbers)". | Author |
| <a id="rule-6"></a>6 | **Never read a missing required field as "any".** Answer with an error, so that a fault never widens what you do. | Author |
| <a id="rule-7"></a>7 | **Use a capability only when the host announced it** in `hello`. | Author |

## States and codes

| No. | Rule | Kept by |
|---|---|---|
| <a id="rule-8"></a>8 | **Report a sign-in the whole plugin needs as the state `sign-in-needed`,** never as an error code, and stay in it until the sign-in exists. | Author |
| <a id="rule-9"></a>9 | **Use `not-signed-in` only for one [`resolve`](resolve.md) whose own login was refused.** | Author |
| <a id="rule-10"></a>10 | **Report a provider program that is missing or too old as `retrying` with `provider-missing`,** and check again by yourself, so that installing it needs no restart. | Author |
| <a id="rule-11"></a>11 | **Keep the transport up yourself.** Try again with a growing delay of your own, report each change in [`state`](state.md), and report `failed` only when you have given up. The host never tells you to retry. | Author |
| <a id="rule-12"></a>12 | **Answer a `resolve` you cannot answer yet with `not-ready` at once,** and send [`ready`](ready.md) when you can. | Author |
| <a id="rule-13"></a>13 | **Do not press the user.** A [prompt](show.md#no-deadline) may wait for hours. Withdraw it when it is no longer needed, and after `cancelled` do not ask again at once. | Author |

## Options

| No. | Rule | Kept by |
|---|---|---|
| <a id="rule-14"></a>14 | **Take your options only from `start`.** Do not open the [options file](options-file.md) yourself: it may have changed since the host read it. | Author |
| <a id="rule-15"></a>15 | **Refuse an option you do not know** with `bad-options`, and name the key. An option can widen who reaches the transport, so a mistyped one must not be ignored. | Author |
| <a id="rule-16"></a>16 | **Never change an option's name, type or meaning.** A new meaning is a new option. | Author |
| <a id="rule-17"></a>17 | **Never drop an option.** Retire it: go on accepting it, and ignore it. | Author |
| <a id="rule-18"></a>18 | **Never ignore an option that narrows access.** It keeps working, or you refuse to start while it is set, so that an upgrade never leaves a transport more open than the user wrote. | Author |
| <a id="rule-19"></a>19 | **Declare every option in the metadata file,** the retired ones too. | Author |

## Running and stopping

| No. | Rule | Kept by |
|---|---|---|
| <a id="rule-20"></a>20 | **Take the closing of stdin as [`stop`](stop.md),** wherever you are, with or without the message. A host that is killed can say nothing else. | Author |
| <a id="rule-21"></a>21 | **Take down everything you started and exit within 5 seconds of `stop`.** The host kills what is left. | Host |
| <a id="rule-22"></a>22 | **Survive a kill at any time.** Keep no state that a kill leaves broken for the next start. | Author |
| <a id="rule-23"></a>23 | **Run only when started with `serve`.** Started in any other way, print one line that says you are a climon2 transport plugin, and exit. | Author |
| <a id="rule-24"></a>24 | **Do not rely on the working directory,** and expect no environment variable from climon2. | Author |
| <a id="rule-25"></a>25 | **Expect [several of your processes](starting-and-stopping.md#one-process-one-role) at once for one [climon2 home](../../../../GLOSSARY.md#installation).** Assume no fixed local port, take no lock for the whole home, and notice when another of them has completed the sign-in. | Author |

## Trust

| No. | Rule | Kept by |
|---|---|---|
| <a id="rule-26"></a>26 | **The credential rule.** Keep a provider's credentials in the provider's own store or, where it has none, in the operating system's credential store. Never put one in `config.toml`, the climon2 home or any plain file, where a copy or a backup would carry it away. | Author |
| <a id="rule-27"></a>27 | **Private by default.** Start in the most private mode your provider offers, and open wider only through an option the user wrote. Opening a port must be the user's own decision. | Author |
| <a id="rule-28"></a>28 | **Safe for anyone to run.** Have no raised privileges, and never print or return a stored secret, on stderr included. You cannot know who started you, so have no authority of your own. | Author |
| <a id="rule-29"></a>29 | **No control interface of your own.** Turn off or protect any that your provider's program opens, since other programs on the machine could use it. | Author |
| <a id="rule-30"></a>30 | **A helper program gives nothing on its own.** It gets what it needs from your running plugin over a private channel. | Author |
| <a id="rule-31"></a>31 | **Never decide who gets in, and never make a credential for climon2.** Pairing and a link's keys stay with climon2 whatever a plugin does. | Author |
| <a id="rule-32"></a>32 | **Carry no [session](../../../../GLOSSARY.md#sessions) traffic through the plugin.** Set up the path with the provider's own means and report where it leads. | Author |
| <a id="rule-33"></a>33 | **In the [web role](../../../../GLOSSARY.md#protocol-and-plugin-concepts), deliver the browser's `Host` and `Origin` headers unchanged.** The [web monitor](../../../../GLOSSARY.md#web-monitor) checks both and has no mode for changed ones. | Author |
| <a id="rule-34"></a>34 | **Say what is weak.** List the security weaknesses of your transport in your plugin's documentation, in the [form below](#how-to-state-a-weakness). | Author |

## What `c2 plugin check` tests

`c2 plugin check transport <name>` plays the host against your installed
plugin and prints one line for each check. The
[commands guide](../../guide/commands.md#checking-a-plugin) shows a report.
A line that says `FAILED` names the rule by its number here.

| Rule | What the plugin must do to pass |
|---|---|
| [1](#rule-1) | Write only whole messages to stdout, in every run. |
| [2](#rule-2) | Send nothing before its reply to `hello`, and nothing that must wait before its answer to `start`. |
| [3](#rule-3) | Reply to `hello` for each role and end its metadata file states. Answer `unsupported-version` when offered only a version it cannot know. |
| [5](#rule-5) | Reply as usual to a `hello` with two extra fields. Answer an unknown request with the number `-32601` and the code `unsupported`. Go on after an unknown notification. |
| [15](#rule-15) | Answer a `start` whose one option it does not know with `bad-options`, and name that option in the message. |
| [20](#rule-20) | Exit within 5 seconds of stdin closing without a `stop`. |
| [21](#rule-21) | Exit within 5 seconds of `stop`, with every process it started already gone. |
| [23](#rule-23) | Print one line, on stdout or stderr, and exit, when run without `serve` and with stdin closed. |

The report also has lines for what no rule covers: the
[plugin's files](files.md#the-check-before-every-start), the form of its
[option tables](metadata-file.md#options), the user's
[options file](options-file.md), and the two
[10-second limits](limits.md#deadlines).

**What a pass means.** The plugin kept each of these rules in the runs the
command made. Apart from `hello`, which is tested for every role and end, each
is tested for one of them only.

**What it does not mean.** Without `--live` the command never starts the
transport: the only
`start` it sends must be refused. A pass says nothing about `state`,
`resolve`, prompts, the provider, or who can reach the user's machine. The
report ends with the numbers of the rules it did not test. Those are yours to
keep, the rules on [trust](#trust) above all. A process that the plugin moved
out of its process group is not seen either.

### A live run

`c2 plugin check transport <name> --live` makes the checks above and then runs
your plugin once, in one role or at one end, with the user's options and the
real provider, until the user presses Ctrl+C. The
[commands guide](../../guide/commands.md#trying-a-plugin-with-its-provider)
shows it. It prints every state, address and prompt, and then one line for each
of these:

| Line | What the plugin must do to pass |
|---|---|
| `start` with your options | Answer [`start`](start.md) without an error. |
| order, messages | Keep rules [2](#rule-2) and [1](#rule-1) for the whole run. |
| states | Name one of the five states in each [`state`](state.md), and give one of the [codes](errors.md) with `failed`. |
| addresses | Give at most 4 addresses, each in the form of its role or end. |
| prompts | Send each [`show`](show.md) and [`ask`](ask.md) in its form. |
| `resolve` | Answer [`resolve`](resolve.md) within 30 seconds, with only addresses climon2 can dial. Only with `--address`. |
| keeps running | Not exit before it is told to `stop`. |
| `stop`, processes | Keep rule [21](#rule-21). |

What did not happen in the run is `skipped`. The host puts up with some of these
faults in silence, so this is where you see them: a state it does not know, a
fifth address, a code that is not in the list. An error the contract lets a
plugin give, such as `provider-missing` or an address it cannot find, fails
nothing.

A pass still shows only what happened while you watched. Try the plugin with its
provider missing, stopped and signed out too.

## How to state a weakness

Users choose a transport by what it exposes. State each weakness in three
parts:

1. One plain sentence that says who can do what, with no hedging.
2. What the user can do about it, when there is something.
3. A link to the source: the provider's documentation, or your own
   measurement.

```text
Example Tunnels can read and change everything your browser sends and
receives. Use another transport for sessions the provider must not see.
Source: https://example.com/docs/tls
```

Keep limits, such as an idle timeout or a monthly quota, in a list of their
own. Remove a weakness only when a source shows it no longer holds.

## Related

- [ADR 0028](../../../adr/0028-transport-plugins-are-separate-programs.md#trust)
  records why the rules on trust are what they are.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenario DOCS-03, and for the host's rules WIRE-01,
  WIRE-02, WIRE-08 and WIRE-11.
