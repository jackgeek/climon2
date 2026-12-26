# Transport plugins

Agreed specifications of transport plugins: optional programs that help a
browser reach the web monitor, or a monitor reach a relay, through a service
such as Tailscale or an SSH forward. Today the folder holds the evidence a
release needs before it ships them.

**Builds on:** [monitor-link](../monitor-link/README.md)

**Audience:** Contributors.

## Shared terms

A [plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts) is an
optional extension the user chooses. A
[transport plugin](../../../../GLOSSARY.md#protocol-and-plugin-concepts) is one
that makes one of two connections possible. It never carries session traffic
itself: it sets up a path and tells climon2 the address.

- In the [web role](../../../../GLOSSARY.md#protocol-and-plugin-concepts) it makes the port of the
  [web monitor](../../../../GLOSSARY.md#web-monitor) reachable from a browser
  on another device. A page open in such a browser is a
  [web view](../../../../GLOSSARY.md#web-monitor).
- In the [link role](../../../../GLOSSARY.md#protocol-and-plugin-concepts) it helps a
  [hub monitor](../../../../GLOSSARY.md#monitor-links) reach a
  [relay](../../../../GLOSSARY.md#monitor-links) over a
  [monitor link](../../../../GLOSSARY.md#monitor-links). It runs at one **end**
  of the link: beside the hub monitor (the hub end) or beside the relay (the
  relay end).

The **host** is the climon2 program that starts a plugin and talks to it: a
monitor, the web monitor or the relay. The **provider** is the outside
service a plugin drives, and the **provider program** is that service's own
command-line tool, such as `tailscale` or `ssh`. The **contract** is the
documented set of messages a host and a plugin exchange over the plugin's
standard input and output.

climon2 ships four **first-party plugins**: `tailscale`, `devtunnel`, `ngrok`
and `ssh`. Any other is a **third-party plugin**, which the user installs by
hand in the `plugins` folder of the
[climon2 home](../../../../GLOSSARY.md#installation).

The glossary also defines the
[transport address](../../../../GLOSSARY.md#protocol-and-plugin-concepts), the
[options file](../../../../GLOSSARY.md#protocol-and-plugin-concepts) and the
[plugin kind](../../../../GLOSSARY.md#protocol-and-plugin-concepts).
[ADR 0028](../../../adr/0028-transport-plugins-are-separate-programs.md) says
why a transport plugin is a separate program, and the
[contract reference](../../protocol/transport-plugin/README.md) is for people
who write one.

## Contents

| Document | Purpose |
|---|---|
| [acceptance.md](acceptance.md) | The scenarios, hostile-plugin evidence and recorded fixtures a release must pass before transport plugins are qualified. |
