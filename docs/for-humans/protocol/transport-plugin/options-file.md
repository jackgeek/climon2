# The options file

**Status: agreed in [#2370](https://github.com/jackgeek/climon2/issues/2370). The host's code reads it and hands it over (#2392). A hub monitor starts the plugin a relay's record names (#2399), and a relay the one its user names (#2408); no web monitor starts one yet. `c2 monitor pair` starts one for a single pairing (#2402), and `c2 plugin check` an installed one to test it (#2435).**

The [options file](../../../../GLOSSARY.md#protocol-and-plugin-concepts) holds
what the user set for one
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts). The
host turns it into [JSON](../TERMS.md#json) and hands it over in
[`start`](start.md). See the [overview](../README.md),
[glossary](../../../../GLOSSARY.md), [terms](../TERMS.md) and the
[shared rules](README.md).

## The file

It is `transport-<name>.toml` in the
[climon2 home](../../../../GLOSSARY.md#installation), written by the user in
[TOML](../TERMS.md#toml). climon2 never creates or changes it. With no file
every option has its default.

One file serves every use of the plugin in that home: the
[web role](../../../../GLOSSARY.md#protocol-and-plugin-concepts) and both ends of the
[link role](../../../../GLOSSARY.md#protocol-and-plugin-concepts). A plugin therefore accepts an option that only another
of its roles uses.

```toml
# transport-mytunnel.toml
allow_emails = ["ada@example.com"]
public = false
```

With this file the plugin `mytunnel` receives:

```json
{"jsonrpc":"2.0","id":2,"method":"start","params":{"port":8080,"options":{"allow_emails":["ada@example.com"],"public":false}}}
```

## How it becomes JSON

- Each table becomes an object, each array an array, and each string, boolean
  and number the same value in JSON.
- The whole file is handed over, comments aside. With no file, or an empty
  one, `options` is `{}`.
- No order of the keys is promised. Today the host writes them sorted. Do not
  count on it.
- The host reads nothing into the options and checks no name or value. What a
  file may not hold is below.
- Nothing else reaches the plugin as an option: no part of `config.toml` and no
  other plugin's file.

A plugin never opens the file itself. `options` in `start` is its only source,
so it needs no TOML parser and always sees what the host saw.

## When it is read

The host reads every options file once, when the host itself starts. Each
`start` it sends afterwards carries what it read then, to a
[restarted plugin](starting-and-stopping.md#a-crash-and-the-restart) too. An
edit takes effect when the [monitor](../../../../GLOSSARY.md#sessions),
[web monitor](../../../../GLOSSARY.md#web-monitor) or
[relay](../../../../GLOSSARY.md#monitor-links) is next started.

## A file the host refuses

The host does not start the plugin, and shows it as `Not loaded` with
`its options in transport-<name>.toml were not accepted`, when the file:

- is larger than 16,384 bytes;
- cannot be read, or is not valid TOML in
  [UTF-8](../TERMS.md#unicode-and-utf-8);
- holds a value JSON cannot carry exactly: a date or a time, `nan`, `inf`, or
  a whole number beyond 9,007,199,254,740,992 either side of zero.

It does the same when it cannot list the climon2 home to look for options
files. A file within these limits always fits in the one line of `start`.

A plugin that does not accept what the file says answers `start` with
[`bad-options`](start.md#answer), and the user reads the same sentence with the
plugin's message after it.

## Related

- The [rules on options](rules.md#options): refuse what you do not know, and
  never change or drop an option.
- The [metadata file](metadata-file.md#options) tells the user which options
  there are.
- The [acceptance criteria](../../behaviour/transport-plugin/acceptance.md)
  name the evidence: scenario PLG-08.
