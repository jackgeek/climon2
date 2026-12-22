# Monitor to host

The bytes the monitor writes to its host terminal to advertise whether a
session needs [attention](../../../../GLOSSARY.md#status-and-attention), to
set the host's title, to ring the bell, and to put a session's
[clipboard copy](../../../../GLOSSARY.md#status-and-attention) or a
[text selection](../../../../GLOSSARY.md#restoration-and-presentation) on the
host's clipboard. The shared rules are in the overview's
[monitor-to-host section](../README.md#monitor-to-host-status-and-bell).

**Audience:** Integrators and Contributors.

## Shared terms

A session needs attention when its command is waiting for the user. The
status reports are
[OSC](../TERMS.md#osc) 7501 escape sequences: the host reads them to show
whether any session the monitor watches needs attention. The monitor's own
title, an OSC 2 sequence, is separate from them: it shows the user the same
count in the host's window title. A
[toast](../TERMS.md#toast) is a short message the monitor draws over its
screen; the bell is a single [BEL](../TERMS.md#bel) byte it writes as one
appears.

## Contents

| Document | Purpose |
|---|---|
| [report-attention.md](report-attention.md) | Report that a connected session needs attention. |
| [report-monitoring.md](report-monitoring.md) | Report continued monitoring with no session needing attention. |
| [report-clear.md](report-clear.md) | Clear the monitor's status advertising when it exits. |
| [title.md](title.md) | Planned: set the host's title to `🔗 climon2 (n)`, saving and restoring the host's own title. |
| [bell.md](bell.md) | Ring one host bell per toast the monitor presents. |
| [clipboard-write.md](clipboard-write.md) | Write a session's copy to the host's clipboard when the copy command has pulled it, or, planned, a text selection the user copies. |
