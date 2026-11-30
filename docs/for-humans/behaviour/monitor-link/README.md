# Monitor links

Agreed specifications of monitor links: how a monitor on one machine sees and
drives the sessions on another, and the evidence a release needs before it
ships them.

**Builds on:** [monitor](../monitor/README.md)

**Audience:** Contributors.

## Shared terms

A [monitor link](../../../../GLOSSARY.md#monitor-links) is a connection,
authenticated and encrypted by climon2 itself, between two programs on
different machines. The [relay](../../../../GLOSSARY.md#monitor-links) serves
its machine's sessions. The
[hub monitor](../../../../GLOSSARY.md#monitor-links) is a monitor that
presents and drives them. A session the hub monitor reaches through a monitor
link is a [remote session](../../../../GLOSSARY.md#monitor-links); one on its
own machine is a [local session](../../../../GLOSSARY.md#monitor-links).

The two ends first trust each other through a
[link invitation](../../../../GLOSSARY.md#monitor-links): the relay shows a
short one-time number, the **PIN**, and the hub monitor's user types it in.
That exchange creates a [pairing](../../../../GLOSSARY.md#monitor-links):
each end remembers the other's public key, so later links need no PIN, until
one end **forgets** the other.

## Promises to the reader

Some decisions of the specification are promises to the people who run
monitor links, not behaviour a test can see. The
[user guide](../../guide/links.md#security) tells users the same, and the
[protocol](../../protocol/monitor-link/README.md#what-links-do-not-defend)
tells integrators.

- **Traffic analysis is not defended.** The existence of a link, its timing,
  its volume and the timing of keystrokes are visible to anyone on the path
  (threat model, [#192](https://github.com/jackgeek/climon2/issues/192), goal 4).
- **An administrator is outside the threat model.** Administrator or root on
  either machine can read everything climon2 holds there, and on Windows can
  bypass the protections of the `links/` folder (#192, item 7).
- **The cryptographic crates are pinned and unaudited, an accepted risk.** The
  published constructions are built on crates pinned to exact versions, and
  at least one, `snow`, has had no formal audit (#192, item 12).
- **`links/` holds secrets.** It holds each end's private key and its
  remembered pairings in plain owner-only files, with no keychain or
  passphrase, so anyone who reads them can impersonate that end until the
  other end forgets it (#192, item 11).
- **Copying a home clones its keys.** A copy of a climon2 home or its `links/`
  folder is a second holder of the same identity, which neither end can tell
  from the first. A home belongs to one computer
  ([ADR 0014](../../../adr/0014-one-home-one-host.md)), so a copy on another
  computer is refused until it is forced, and a forced copy still has the
  keys.

## Contents

| Document | Purpose |
|---|---|
| [acceptance.md](acceptance.md) | The scenarios, adversarial evidence and recorded fixtures a release must pass before monitor links are qualified. |
