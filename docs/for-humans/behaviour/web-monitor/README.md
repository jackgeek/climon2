# Web monitor

Agreed specifications of the
[web monitor](../../../../GLOSSARY.md#web-monitor): the planned program, run
by `c2 web`, that shows the user's sessions in their browsers. Today the
folder holds the evidence a release needs before it ships one. Nothing here is
implemented.

**Builds on:** [monitor](../monitor/README.md)

**Audience:** Contributors.

## Shared terms

A [web view](../../../../GLOSSARY.md#web-monitor) is the browser side of the
web monitor: one open page. A **transport** is the means the user chooses to
carry traffic between a browser and the web monitor, such as a Microsoft dev
tunnel or an SSH port forward, and a **public address** is an address, other
than `localhost`, at which a transport makes the web monitor reachable. The
[threat model](../../threat-model.md) defines these, and says who climon2
defends the user against.

To **pair** a browser is to have the user admit it once, after which it can
prove by itself that it is theirs. Only a **paired browser** sees a session.

A **scenario** is one set-up and action with the result that must be seen.
Each has an ID, such as `WSIGN-04`, that never changes or moves to another
scenario.

## Contents

| Document | Purpose |
|---|---|
| [acceptance.md](acceptance.md) | The rules of evidence, the security goals with their scenarios, the test tools, the check by hand and the stated limits. |
| [acceptance-access.md](acceptance-access.md) | Scenarios: requests, signing in, pairing, revoking, limits and records. |
| [acceptance-sessions.md](acceptance-sessions.md) | Scenarios: messages, the terminal, control, clipboard copies and a lost connection. |
| [acceptance-interface.md](acceptance-interface.md) | Scenarios: layouts, keys, toasts, annotations, links, preferences and accessibility. |
| [acceptance-commands.md](acceptance-commands.md) | Scenarios: commands, settings, upgrades, notifications and measurements. |
