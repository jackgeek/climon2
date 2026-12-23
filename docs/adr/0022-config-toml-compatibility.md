# config.toml stays compatible across releases

Users write `config.toml` by hand, and an upgrade must never stop their sessions starting. We decided that every release keeps every [setting](../../GLOSSARY.md#configuration) a `config.toml` may hold with the same path, type and meaning, while defaults and the rules between limits stay free to change, and that climon2 changes the file only when the user asks it to with `c2 config set` or `c2 config unset`. The rules are the developer's, fixed as input to the [config registry specification](https://github.com/jackgeek/climon2/issues/963) and decided across its map, [#964](https://github.com/jackgeek/climon2/issues/964) (2026-12-12 and 2026-12-13).

## The rules

- **No setting is dropped.** A setting climon2 stops using becomes a [retired setting](../../GLOSSARY.md#configuration): the file may keep it with any value of any type, and it is ignored. Retirement is permanent: a retired setting never becomes live again, and its path is never given to another setting. Its old value is never carried to a setting that replaced it; a release that wants the old value honoured keeps the old setting live ([#973](https://github.com/jackgeek/climon2/issues/973)).
- **Unknown settings are ignored.** A setting climon2 does not know never stops it starting.
- **A setting's path, type and meaning never change.** A redesign adds a new setting and retires the old one.
- **A range or a set of allowed values never narrows.** It may widen.
- **Defaults stay free to change, and so do the rules between limits.** A release may change any default and may add or tighten a rule between limits that already exist.
- **A limit the file leaves unset gives way to the limits the file sets** ([#970](https://github.com/jackgeek/climon2/issues/970)). It starts at its default and moves just far enough to fit them: between two limits the unset one follows the set one, and where a sum is involved only a limit that stands alone on its side moves. A limit that has moved one way never moves back and never leaves its range. The values the file sets are never changed. This holds for the monitor's limits and the relay's alike, and so a changed default never makes a file's limits stop fitting together.

The [config registry](../../GLOSSARY.md#configuration) is the one list of every setting, and a committed list of every setting ever added, with its path, type and range, holds the registry to its own past: a line in it is never changed or removed ([#968](https://github.com/jackgeek/climon2/issues/968)).

## What "a value an older release accepted stays valid" does not cover

Three limits, stated so that a release that meets one is not a broken promise. Each refusal names the values involved.

1. **A ceiling the file sets lower than a release needs.** A ceiling the file sets is never exceeded. When a release's fixed sizes and its queues no longer fit inside it, that release refuses the file and names the least value that works. Raising a queue's default can do this to a file whose ceiling sits just above the least value.
2. **A new or tightened rule that the file's own values break.** A file that sets both sides of a new rule and breaks it is refused. Where the rule names a limit the file leaves unset, that limit gives way and nothing is refused.
3. **The two client keys.** `client.escape_prefix` and `client.take_control_key` cannot be the same key. A file that sets one to the other's default is refused, and so is a file that set one to a key a later release makes the other's default.

## Telling the user

Nothing tells the user at run time about a changed default or a retired setting. `c2 config` shows the running version's defaults, each limit that gave way with the setting it fits, and the retired settings the file still sets ([#969](https://github.com/jackgeek/climon2/issues/969), [#973](https://github.com/jackgeek/climon2/issues/973)).

The release notes list every changed default and every new or tightened rule between limits. They are generated from pull request titles, so a pull request that changes a setting's default, or adds or tightens a rule between limits, says so in its title.

## Only `c2 config set` and `c2 config unset` write the file

climon2 changes `config.toml` only when the user runs `c2 config set` or `c2 config unset`. The installer, an upgrade and every other command never create or change it ([#967](https://github.com/jackgeek/climon2/issues/967), as amended by [#969](https://github.com/jackgeek/climon2/issues/969)).

- **The two verbs change one setting at the user's request,** and keep every other byte of the file. A change that would turn a valid file into an invalid one is refused and writes nothing ([#1037](https://github.com/jackgeek/climon2/issues/1037)).
- **Nothing writes a full commented file.** A starter file would be written once and never refreshed, so its commented defaults would describe the release that wrote it and mislead once a later release changed one. Alacritty stopped generating its file for this reason. Instead `c2 config --defaults` prints every setting commented at the running version's default, naming that version and saying a later one may differ, for the user to save themselves. `c2 config` and the configuration guide, both rendered from the config registry, always show the running version's defaults, so neither can go stale.

## Considered options

- **Update the file in place at an upgrade,** refreshing climon2's own commented lines and adding new ones. Dropped by the developer on 2026-12-12. A survey of established tools ([#966](https://github.com/jackgeek/climon2/issues/966)) found none that refreshes its own lines inside a file the user edits: package managers hand an edited file back to the user to merge, tools that rewrite their live settings lose or misplace comments, and the rest print their defaults on request or keep a second, machine-owned file. Telling climon2's commented lines from a value the user commented out needs a rule or a marker no parser can check. And `toml_edit` cannot write an edited document back byte for byte: line endings, a byte order mark, a missing final newline and the order of dotted keys change ([#965](https://github.com/jackgeek/climon2/issues/965)). `c2 config set` keeps every byte by changing only the text of the one value it finds.
- **The installer writes a commented `config.toml` when none exists.** Rejected ([#967](https://github.com/jackgeek/climon2/issues/967)): it goes stale, as above, and the installer would have to find the climon2 home and meet the home owner check.
- **Restrict how a default may change,** so it never moves in a direction that can break a file. Rejected ([#970](https://github.com/jackgeek/climon2/issues/970)): seven memory and queue defaults could never change, and the default memory total could only rise.
- **Keep earlier defaults in force for a file that does not fit the newest ones, or record a defaults generation in the file** as Postfix's `compatibility_level` does. Rejected ([#970](https://github.com/jackgeek/climon2/issues/970)): every old set of defaults is kept forever, and climon2 does not write the file.
- **Never add a rule between limits that already exist, or add new rules that only warn.** Rejected ([#970](https://github.com/jackgeek/climon2/issues/970)): the developer wants rules free to change, and a rule that only warns needs code that copes when it is broken.
- **Keep checking a retired setting's type and range.** Rejected ([#973](https://github.com/jackgeek/climon2/issues/973)): an unused setting could then stop climon2 starting.

## Consequences

- A hand-set limit far from the defaults can squeeze the limits the file leaves unset to useless values with no error. `c2 config` shows every limit that moved.
- A release that drops a setting from its loader also adds a retired entry for it in the config registry; the committed list keeps its line.
- The rules bind from the first release. Before it, the developer may delete a setting outright, with its line in the committed list: `tui.keys.bindings` was deleted on 2026-12-17, when key bindings left `config.toml` for the saved key bindings file ([#1274](https://github.com/jackgeek/climon2/issues/1274)). `client.escape_prefix` and `client.take_control_key` are the only keys the file holds. `relay.limits.deadlines.shutdown_ms` was deleted the same day, because the relay accepted it and did nothing with it ([#1278](https://github.com/jackgeek/climon2/issues/1278)). The monitor's `monitor.limits.deadlines.shutdown_ms` stays. Eleven more limits were deleted the same way ([#1283](https://github.com/jackgeek/climon2/issues/1283)): `monitor.limits.memory.queue_bytes_total`, which only moved or refused other limits, and ten that nothing used: `discovery.stall_ms` of both sections, and the relay's `payload.assembly_records`, `payload.assembly_bytes`, `scheduling.loads`, `scheduling.starts`, `scheduling.newer_start_burst`, `deadlines.load_ms`, `deadlines.final_host_ms` and `deadlines.assembly_ms`.

## The monitor's other saved files

The monitor's preferences file and its saved key bindings file follow the same rules: fields and command IDs are never dropped or changed in path, type or meaning, one no longer used is retired, accepted and ignored, and what a release does not know is ignored. Each is detailed by its own issue: [the preferences file](https://github.com/jackgeek/climon2/issues/974) and [the saved key bindings file](https://github.com/jackgeek/climon2/issues/975).

The web monitor's [preferences file](../for-humans/behaviour/web-monitor/preferences.md) follows them too, the names its key row may hold among them ([#1345](https://github.com/jackgeek/climon2/issues/1345)). It has a registry of its own beside the TUI monitor's.
