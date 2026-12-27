# User guide

How to install climon2, use the monitor and the other `c2` commands, and
configure them.

**Audience:** Users.

## Shared terms

You press the **escape prefix**, Ctrl+] by default, before a climon2 key,
so the keys climon2 uses never reach your command by accident. The
**climon2 home** is the folder where climon2 keeps session data, settings and
logs: `~/.climon2`, or the folder `CLIMON2_HOME` names.

A **relay** offers one machine's sessions to a monitor on another machine, and
that monitor is then a **hub monitor**; [Sessions on other machines](links.md)
introduces the rest of the vocabulary of links.

## Contents

| Document | Purpose |
|---|---|
| [install.md](install.md) | Supported platforms and every way to install climon2. |
| [monitor.md](monitor.md) | Using the monitor: switching sessions, attention, toasts and keys. |
| [links.md](links.md) | Watching another machine's sessions: `c2 relay`, pairing with a PIN, the links dialog, `c2 monitor` verbs, lost links and what links do and do not protect. |
| [commands.md](commands.md) | Every `c2` command: start, attach, detach, kill and list sessions, and the forms of every other command. |
| [web.md](web.md) | The web monitor: starting `c2 web`, its addresses, pairing and revoking browsers, stopping it, its page and its other commands. |
| [configuration.md](configuration.md) | Every setting in `config.toml`, with defaults and allowed values. |
| [terminals.md](terminals.md) | Supported terminals and shells, known limitations, and logs. |
