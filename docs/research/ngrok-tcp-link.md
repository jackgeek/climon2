# How ngrok carries a raw TCP monitor link

Research for [Establish how ngrok carries a raw TCP monitor link](https://github.com/jackgeek/climon2/issues/897),
a child of [Chart the transport plugin specification](https://github.com/jackgeek/climon2/issues/895).
It asks of ngrok the questions that
[the earlier transport research](https://github.com/jackgeek/climon2/blob/research/monitor-link-transports/docs/research/monitor-link-transports.md)
answered for SSH forwards, Tailscale and dev tunnels.

Researched 2026-12-11. This file reports facts and decides no policy. climon2
treats ngrok as an untrusted byte pipe regardless of what is written here.

Every claim cites a primary source from the list at the end. Claims marked
**Unverified** could not be confirmed from a primary source; claims marked
**Inference** follow from a cited statement but are not themselves stated by
the source.

Setting used throughout: the *relay* listens on a TCP port on machine R; the
*hub monitor* on machine H dials it. An ngrok *agent* (the `ngrok` CLI, an SDK
embedded in a program, or `ssh -R`) runs on or near R.

## Summary

| | ngrok public TCP endpoint |
|---|---|
| Carries raw TCP | Yes: "any network service with a TCP-based protocol" [N1] |
| How it is created | An agent on R's side dials out to ngrok and asks for a `tcp://` endpoint: `ngrok tcp <port>`, an SDK call, or `ssh -R` [N1] |
| Address the hub dials | `<n>.tcp[.<region>].ngrok.io:<port>`, hostname and port both chosen by ngrok [N1][N2] |
| Address stability | Fixed only with a reserved *TCP Address* (paid plans). Otherwise "randomly assigned"; persistence across restarts **Unverified** |
| Account needed | R's side: yes, and on the free plan a verified payment method. H's side: none (**Inference**) |
| Default reachability | Anyone on the internet who knows host and port; ngrok adds no authentication unless a Traffic Policy is attached [N1][N5] |
| Who can read or alter the bytes | ngrok: a plain TCP endpoint carrying an unencrypted protocol is readable by ngrok [N6] |
| What the relay sees as its peer | The agent (normally loopback), not the hub; the hub's address is available only through PROXY protocol or an SDK [N1] |
| Idle behaviour | Connections idle for 5 minutes are closed [N1] |
| Hard limits (free plan) | 5,000 TCP connections/month, 100 connections/min, 1 GB transfer out/month, 3 online endpoints, 3 agents [N3] |
| Reconnect | CLI and SDK agents heartbeat (10 s interval, 15 s tolerance) and reconnect by themselves; `ssh -R` does not [N7][N8][N9] |
| macOS / Linux / Windows | All three, plus FreeBSD [N10] |

## 1. How a TCP endpoint is created and addressed

- An agent "dials out to ngrok's network over TLS on port 443, and traffic
  addressed to your endpoint travels back down that same connection"; no
  inbound port is opened on R [N11]. The default connect address is
  `connect.ngrok-agent.com:443` [N7].
- Three ways to create a TCP endpoint from R's side [N1]:
  - CLI: `ngrok tcp 22`, or `ngrok tcp 192.168.1.2:5432` to forward to any
    address the agent can reach.
  - SDK (Go, JavaScript, Python, Rust): the program itself holds the session
    and receives connections; no separate agent process [N1][N11].
  - `ssh -R 0:localhost:22 v2@connect.ngrok-agent.com tcp`, with no ngrok
    software installed [N1][N9].
- The public address is "a random ngrok-controlled hostname and a random port.
  You can't choose the hostname or the port" [N1]. Examples in the
  documentation: `1.tcp.ngrok.io:12345`, `1.tcp.eu.ngrok.io:12345` [N1][N2].
  "There's no standard scheme for TCP URLs, so ngrok renders them as `tcp://`"
  [N1].
- The port the hub dials is unrelated to the port the relay listens on
  (**Inference** from the random port and the free choice of upstream [N1]).
- The port "is uniquely assigned to your account, but other ports on that same
  hostname may be assigned to other accounts" [N2]. A CNAME from one's own
  domain to the ngrok hostname works, but then "all ports on that hostname,
  even those provisioned to other accounts, are then available on your domain"
  [N1].
- The hostname has no static IP: endpoint IPs "may change frequently and
  without notice", and hostnames also return `AAAA` records [N2][N12]. The hub
  must therefore dial by name and re-resolve.
- Learning the assigned address: the CLI agent's local API at
  `http://127.0.0.1:4040/api` (no authentication) lists running endpoints with
  their `url` (`GET /api/endpoints`; `GET /api/tunnels` is deprecated) [N13].
  SDK listeners return the URL directly (`listener.url()`, `tun.url()`) [N1].
- An agent endpoint "remains online while that agent is connected" [N14]; it
  does not exist when the agent is not running.

### Address stability

- A **TCP Address** is a reserved host-and-port pair. ngrok "randomly assigns
  the hostname and port of the TCP Address when you create it, after which they
  don't change"; if deleted "there's no way to provision the same one again"
  [N2]. It is used with `--url tcp://1.tcp.eu.ngrok.io:12345` [N1].
- A TCP Address is pinned to one point of presence chosen at creation;
  connections "always route to the TCP Address's point of presence". The agent
  may connect through a different one [N2]. Points of presence: `ap`, `au`,
  `eu`, `in`, `jp`, `sa`, `us`, `us-cal-1` [N15].
- TCP Addresses "aren't available on the free plan"; Hobbyist includes 1 and
  Pay-as-you-go includes 1 with up to 100, extra ones at $0.005 per hour [N2].
- Without a TCP Address the endpoint gets a "randomly assigned" address [N1].
  The documentation promises stability across agent restarts for the HTTP dev
  domain [N3] and says a TCP Address is what makes a TCP endpoint's URL
  "static" [N1], but never says in so many words what happens to a random TCP
  address on restart. **Unverified**: that a random address changes on every
  agent start, and whether it survives an automatic session reconnect.
  **Inference**: it should be treated as changing.

## 2. Account and plan requirements

- R's side needs an ngrok account: the CLI and SDKs authenticate with an
  authtoken from the dashboard, which "works on multiple machines or devices"
  [N16]; `ssh -R` authenticates with an SSH public key uploaded to the
  dashboard instead [N9].
- "TCP endpoints are only available on a free plan after adding a valid payment
  method to your account" [N1]. The free plan otherwise "has no time limit and
  needs no credit card" [N3], so the card requirement is specific to TCP.
- H's side: nothing in the documentation requires the dialling side to have an
  account or any ngrok software for a `public` endpoint, which "receives
  traffic from the internet" [N5]. **Inference**: the hub needs only the
  address.
- Plans [N4][N17]: Free ($0, $5 one-time credit), Hobbyist ($10/month),
  Pay-as-you-go ($20/month base). TCP is available on all three, with the card
  condition on Free.
- Agent versions are supported for 14 months; afterwards, on the free plan, an
  end-of-life agent "can no longer connect to ngrok's cloud network" [N18].

## 3. Limits

| Resource | Free | Hobbyist | Pay-as-you-go |
|---|---|---|---|
| TCP connections per month | 5,000 | 5,000 included | 5,000 included, then $2 per 100k |
| TCP connection rate | 100/min | 150/min | 600/min |
| Data transfer out per month | 1 GB | 5 GB included | 5 GB included, then $0.10/GB |
| Online endpoints | 3 | 3 | Unlimited |
| Concurrent agents | 3 | 3 | Unlimited |
| Reserved TCP Addresses | None | 1 | 1 included, up to 100 |

Sources: [N3][N4][N17].

- Reaching the monthly TCP connection quota: "New TCP connections are refused
  until the quota resets on the first day of next month" (`ERR_NGROK_729`)
  [N3][N19]. Reaching the data transfer quota: "Your endpoints stop serving
  traffic" [N3]. A fourth agent "can't start" [N3].
- Every redial by a hub monitor is one TCP connection against the quota
  (**Inference**). 5,000 per month is about one every nine minutes.
- No limit on data transmitted per connection [N1].
- "Data transfer out" is "outbound from ngrok's network to clients, including
  traffic forwarded to agents" [N20]; **Inference**: both directions of a link
  count.
- Endpoint hours: "Public endpoints started with your development domain don't
  accrue endpoint hours"; other endpoints accrue one for each clock hour with
  traffic, at $0.02 per hour, which on Free is "Not included (can spend
  credit)" [N4][N17][N20]. A TCP endpoint is not on the dev domain.
  **Inference**: a TCP endpoint that carries traffic draws down the free plan's
  $5 one-time credit (about 250 active hours). **Unverified**: that ngrok bills
  free TCP endpoints this way, and what happens when the credit runs out
  ("usage stops" is stated for credits generally [N17]).
- The sources disagree on overage. The free plan limits page says free TCP
  connections stop at 5,000 and that only Pay-as-you-go lifts the limit [N3];
  the pricing page says Free "can spend credit at $2 per 100k" and Hobbyist
  gets "5k included, then $2 per 100k" [N17]. **Unverified** which is current.
- **Unverified**: what a dialler observes when the per-minute connection rate
  is exceeded.
- If ngrok fails while handling a TCP connection "it closes the connection ...
  there's no mechanism to transmit information about what error code ngrok
  encountered" [N1]. The hub sees only a closed connection.

## 4. Idle and reconnect behaviour

### Established connections

- TCP endpoints have a 5-minute "Client Idle Timeout" and a 5-minute "Server
  Idle Timeout" [N1]. Changing them means contacting ngrok support [N1].
  The table describes both rows with the same words ("Time since data was last
  transmitted by the upstream service"), which looks like a documentation
  error. **Unverified**: whether data in one direction resets both timers.
  **Inference**: a link that sends application data in both directions more
  often than every 5 minutes is not closed for idleness.
- **Unverified**: whether TCP keepalive probes (which carry no data) count as
  activity. Nothing in the documentation says so.

### Agent session

- CLI and SDK agents send "application-level heartbeat messages"; if no
  response arrives "within the tolerance window, it terminates the connection
  and begins reconnecting". Defaults: `heartbeat_interval` 10 s,
  `heartbeat_tolerance` 15 s. The service heartbeats the agent too [N7][N16].
- Reconnection is automatic, restarts from DNS resolution, backs off slowly and
  "always attempts to re-establish connectivity unless the ngrok service
  explicitly instructs it to stop" [N7]. The Rust SDK exposes the heartbeat
  settings and a reconnect policy [N21].
- `ssh -R`: "Your endpoints won't automatically reconnect if there is a network
  interruption" [N9].
- "Free endpoints have no timeout—they can stay online indefinitely" [N3].
- **Unverified**: what happens to established TCP connections through the
  endpoint when the agent's session drops and reconnects. **Inference**: they
  are lost, since traffic travels down the session's single connection [N11].

## 5. Who can reach the endpoint

- A `public` endpoint "receives traffic from the internet via the ngrok cloud
  service's global points of presence" [N5]. A TCP endpoint has no
  authentication of its own: the documentation says "you often want to secure
  them" and offers only two Traffic Policy actions for TCP, "because the TCP
  protocol is low-level" [N1]:
  - **IP restriction** (`restrict-ips`, phase `on_tcp_connect`): allow and deny
    CIDR lists evaluated against "the layer 4 source IP"; a denied connection
    "is closed" and "the upstream server is never reached". Both the IPv4 and
    IPv6 ranges of a client must be listed [N22]. It costs 10 Traffic Policy
    Units per use, at $0.10 per 100,000 [N23].
  - **Mutual TLS** (`terminate-tls`): ngrok terminates TLS, so the client must
    speak TLS and ngrok reads the plaintext [N1][N6]. Not usable by a plain TCP
    dialler (**Inference**).
- So by default anyone who learns or guesses the host and port can open a TCP
  connection to the relay (**Inference** from the above). The address space is
  a shared hostname and a port number [N2].
- Alternatives to a public endpoint: an `internal` binding can "only receive
  traffic forwarded to them from other Endpoints in your ngrok account", and a
  `kubernetes` binding is reachable only inside a cluster [N5]. Neither is
  diallable by a plain TCP client on H (**Inference**).
- Two endpoints with the same URL "automatically form a 'pool' and share
  incoming traffic" [N24]. **Inference**: a second agent started on the same
  reserved TCP Address with pooling enabled would receive some of the hub's
  connections.

## 6. What ngrok can read or alter

- The agent-to-ngrok connection "always uses TLS, whatever endpoint type you
  use" [N6]. The hub-to-ngrok leg of a plain TCP endpoint has no encryption
  added by ngrok (**Inference** from the table below).
- ngrok's own table: "TCP carrying an unencrypted protocol | Nowhere [TLS
  terminates] | Yes [ngrok can read the traffic], because the protocol itself
  isn't encrypted". Where the upstream terminates its own TLS, or the protocol
  is otherwise encrypted end to end, ngrok "forwards encrypted bytes it can't
  read" [N6].
- Elsewhere: "ngrok doesn't read the bytes on a TCP or TLS endpoint, so these
  connections record metadata only" [N25]. This describes what is recorded, not
  what is technically possible.
- Metadata ngrok keeps for each TCP connection: client IP, endpoint, duration,
  bytes in and out, kept 24 hours on Free and 72 hours on paid plans. It
  "can't [be] turn[ed] off" [N6][N25].
- No source states that ngrok cannot alter the bytes of a TCP endpoint.
  **Inference**: ngrok is on the path in the clear and can.

## 7. What the relay sees as its TCP peer

- With the CLI agent or `ssh -R`, the upstream "doesn't know the client's
  original IP address because the traffic comes from the ngrok agent" [N1].
  The relay's TCP peer is the agent: a loopback address when the agent runs on
  R (**Inference**), or the agent machine's address when it forwards across a
  network.
- PROXY protocol: `--upstream-proxy-protocol=2` (or `proxy_protocol` in the
  agent configuration) makes the agent prepend a PROXY protocol header carrying
  "the original client IP address"; "You need to configure your upstream
  service to handle the PROXY protocol header". Not available with `ssh -R`
  [N1].
- With an SDK the program accepts the connection itself, and the Rust SDK's
  connection exposes `remote_addr()`, "the client address that initiated the
  connection to the ngrok" service [N21].
- In every case the address is one ngrok reports; it is not evidence of who the
  peer is.

## 8. Platform availability

- The CLI runs on Windows (x86-64, x86), macOS (Intel, Apple Silicon), Linux
  (x86-64, x86, arm, arm64 and others) and FreeBSD; minimum 64 MB memory and
  25 MB disk [N10].
- SDKs exist for Go, JavaScript, Python and Rust [N1]. The Rust SDK repository
  is active (last push 2026-12-08) [N21]. **Unverified**: which operating
  systems the Rust SDK supports.

## Sources

ngrok documentation, read 2026-12-11 as the Markdown twin of each page (append
`.md` to the URL):

- [N1] "TCP Agent Endpoints": <https://ngrok.com/docs/gateway/endpoints/tcp>
- [N2] "TCP Addresses": <https://ngrok.com/docs/gateway/domains/tcp-addresses>
- [N3] "Free Plan Limits": <https://ngrok.com/docs/pricing-limits/free-plan-limits>
- [N4] "Pricing and Limits": <https://ngrok.com/docs/pricing-limits>
- [N5] "Endpoint Bindings": <https://ngrok.com/docs/gateway/endpoints/bindings>; "Public Endpoints": <https://ngrok.com/docs/gateway/endpoints/public-endpoints>
- [N6] "What data ngrok can see": <https://ngrok.com/docs/gateway/security-dev-productivity/what-data-ngrok-can-see>
- [N7] "Agent connectivity": <https://ngrok.com/docs/gateway/agent/connectivity>
- [N8] "Agent Configuration File, version 3": <https://ngrok.com/docs/gateway/agent/config/v3>
- [N9] "SSH reverse tunnel agent": <https://ngrok.com/docs/gateway/agent/ssh-reverse-tunnel-agent>
- [N10] "Install the ngrok CLI": <https://ngrok.com/docs/gateway/agent/install>
- [N11] "ngrok agents" overview: <https://ngrok.com/docs/gateway/agent>
- [N12] "IP addresses": <https://ngrok.com/docs/gateway/domains/ip-addresses>
- [N13] "Agent API": <https://ngrok.com/docs/gateway/agent/api>
- [N14] "Agent Endpoints": <https://ngrok.com/docs/gateway/endpoints/agent-endpoints>
- [N15] "Points of presence": <https://ngrok.com/docs/gateway/points-of-presence>
- [N16] Same page as [N8], sections `authtoken`, `heartbeat_interval`, `heartbeat_tolerance`
- [N17] "ngrok Pricing" (machine-readable): <https://ngrok.com/pricing.md>
- [N18] "Version support policy": <https://ngrok.com/docs/gateway/agent/version-support-policy>
- [N19] "ERR_NGROK_729": <https://ngrok.com/docs/errors/err_ngrok_729>
- [N20] "Pricing Glossary": <https://ngrok.com/docs/pricing-limits/pricing-glossary>
- [N22] "Restrict IPs" action: <https://ngrok.com/docs/gateway/traffic-policy/actions/restrict-ips>
- [N23] "Traffic Policy Unit pricing": <https://ngrok.com/docs/pricing-limits/traffic-policy-unit-pricing>
- [N24] "Endpoint Pooling": <https://ngrok.com/docs/gateway/endpoints/endpoint-pooling>
- [N25] "TCP connections" in Traffic Inspector: <https://ngrok.com/docs/obs/traffic-inspection/tcp-connections>

ngrok source:

- [N21] `ngrok/ngrok-rust` at commit `e8a744df3149be39bdc57c5cee6cc68daad27575`
  (2026-12-08), `ngrok/src/session.rs` (heartbeat settings, `ReconnectPolicy`)
  and `ngrok/src/conn.rs` (`remote_addr`):
  <https://github.com/ngrok/ngrok-rust/tree/e8a744df3149be39bdc57c5cee6cc68daad27575>

## Method notes

- Documentation pages were read as ngrok's own Markdown renderings
  (`https://ngrok.com/docs/llms-full.txt` and per-page `.md` twins), fetched
  directly, so quoted phrases are verbatim. The pages are undated and
  unversioned; prices and limits are as published on 2026-12-11.
- The `ngrok` agent and the ngrok service are closed source. Only the Rust SDK
  was read as source, and only by searching two files for the named items.
- No behaviour was tested empirically. No ngrok account was used.
