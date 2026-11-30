# The web monitor serves plain HTTP on loopback and leaves TLS to the transport

A browser on another device must reach the [web monitor](../../GLOSSARY.md#web-monitor) over HTTPS, because browsers allow the features the [web view](../../GLOSSARY.md#web-monitor) needs only in a secure context: HTTPS, or `localhost`. We decided that the web monitor listens on TCP loopback only, serves plain HTTP, and never terminates TLS or holds a certificate. The transport the user chooses (a dev tunnel, Tailscale serve, ngrok or an SSH forward) supplies HTTPS and reachability, and its provider, where it has one, is trusted to read and alter traffic, as the [threat model](../for-humans/threat-model.md) states. The web monitor defends everything else itself: its own credential on every connection, exact `Host` and `Origin` checks, and a credential the browser never sends automatically. Decided on [#235](https://github.com/jackgeek/climon2/issues/235).

## Considered options

- **The web monitor terminates TLS with its own certificate.** Rejected. A browser cannot pin a certificate or trust it on first use for a page load, and public certificate authorities do not issue for private addresses, so every phone would need a private certificate authority installed ([#232](https://github.com/jackgeek/climon2/issues/232)). It would also not remove the provider from the path of a tunnel that terminates TLS itself.
- **Encrypting end to end inside the transport**, as monitor links do. Rejected. The page's script arrives through the transport, so whoever terminates TLS can replace the script that would do the encrypting.
- **A setting to listen on a LAN or tailnet address.** Rejected. It would serve plain HTTP to another device, where the browser refuses a secure context.
- **A Unix domain socket in place of TCP.** Rejected for now. It would keep other OS users off the listener, but dev tunnels and ngrok can only target a TCP port, and Tailscale needs root to target a socket. Other OS users are answered by the credential instead (THR-06).

## Consequences

- The web monitor cannot tell by itself where it is reachable or whether its port is open to anyone. It learns its public addresses only from a setting, later filled in by a transport plugin, and accepts only `localhost` until one is given.
- `Host` must be `localhost` on any port or exactly a listed public address, and `Origin` must name the same host and port as `Host`. Forwarded headers can only tighten that result.
- A dev tunnel rewrites `Host` and `Origin` to localhost values by default, so it is supported only with `--host-header unchanged --origin-header unchanged`.
- Because a transport may rewrite or hide headers, no security goal rests on the `Origin` check alone.
- If the default port is taken the web monitor refuses to start: another port would un-pair every browser, and the holder may be an impostor.
