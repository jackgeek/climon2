# The metadata file

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code reads the roles and ends (#2388). `c2 plugin options` prints the option tables (#2390), and the `[windows]` table comes with [#2442](https://github.com/jackgeek/climon2/issues/2442).**

A small [TOML](../TERMS.md#toml) file beside every
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts)'s
program, `climon2-transport-<name>.toml`. It says what the plugin supports, so
that climon2 can list the plugin and refuse one that does not fit without
starting it. The author writes it and ships it with the program. See the
[overview](../README.md), [glossary](../../../../GLOSSARY.md),
[terms](../TERMS.md) and the [shared rules](README.md).

```toml
web = true
link = ["hub", "relay"]

[options.public]
description = "Let anyone who knows the address reach the web monitor"
default = false

[options.program]
description = "The provider's program; found on PATH when absent"
example = "/usr/local/bin/provider"

[options.port]
description = "Not used any more"
default = 0
retired = true
```

## Rules for the file

- It is required. A plugin without one is not started.
- It is at most 16,384 bytes of valid TOML in
  [UTF-8](../TERMS.md#unicode-and-utf-8).
- It lies beside the program and passes the
  [same check of owner and permissions](files.md#the-check-before-every-start).
- A key climon2 does not know is ignored.

## Roles and ends

| Key | Type | Required | Meaning |
|---|---|---|---|
| `web` | Boolean | No | `true` if the plugin supports the [web role](../../../../GLOSSARY.md#protocol-and-plugin-concepts). Absent means `false`. |
| `link` | Array of strings | No | The ends of the [link role](../../../../GLOSSARY.md#protocol-and-plugin-concepts) it supports: `hub`, `relay`, both or neither. Absent means neither. Any other word is ignored. |

They are the words of the reply to [`hello`](hello.md#reply), and the two must
agree: a reply that lacks a role or end the file states is refused. A reply
that offers more is accepted, and the extra is never used.

A `web` or `link` of another type makes the whole file one that cannot be read.

A plugin wanted for a role or end its file lacks is never started. A missing
file, one that cannot be read and each missing role has its own
[sentence](errors.md#why-a-plugin-is-not-loaded).

## Options

One table for each option the plugin takes, `[options.<key>]`, where `<key>` is
the option's name in the [options file](options-file.md).

| Key | Type | Required | Meaning |
|---|---|---|---|
| `description` | String | Yes | What the option does, in one line. |
| `default` | Any | One of the two | The value used when the option is absent. |
| `example` | Any | One of the two | An example value, where the default is not a fixed one. The description then says what happens when the option is absent. |
| `retired` | Boolean | No | `true` for an option the plugin still accepts and no longer uses. The description says what replaced it. |

These tables are only for showing the user what there is to set.
`c2 plugin options transport <name>` prints them as an options file with every
line commented out, retired options last. It makes every text of the tables
[plain](README.md#plain-text) and shows at most 500 characters of a
description.

climon2 never checks a user's options against the tables, and a table that is
missing or wrong does not keep a plugin from starting, though
`c2 plugin check` reports a wrong one. The plugin is the only
judge of its options, in its answer to [`start`](start.md#answer).

## Interpreters on Windows

A plugin that is a script may name the interpreters that run it in a
`[windows]` table. It is ignored on Linux and macOS.
[#2442](https://github.com/jackgeek/climon2/issues/2442) builds it and adds its
form here.

## Related

- [A plugin's files](files.md) says where the file goes.
- The [rules on options](rules.md#options) say what may change between two
  versions of a plugin.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenarios PLG-04 and PLG-09.
