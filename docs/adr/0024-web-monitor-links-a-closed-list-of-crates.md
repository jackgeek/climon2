# The web monitor links a closed list of crates, with RustCrypto for its own cryptography

The [web monitor](../../GLOSSARY.md#web-monitor) reads what strangers send it (HTTP requests, WebSocket frames, JSON, a passkey's structures) and does cryptography: it checks signatures, encrypts notifications and speaks TLS to a [push service](../../GLOSSARY.md#web-monitor). The workspace had a crate for little of it. We decided that the web monitor writes none of that parsing and no cryptographic primitive itself. Each job goes to one synchronous crate from the lists below, and the web monitor's package (`climon2-web`) may depend on no other third-party crate. RustCrypto's crates do the web monitor's own signatures and encryption. AWS-LC, a library in C, does TLS and nothing else: it is the one `rustls` brings. The certificate authorities the web monitor accepts for a push service are Mozilla's list, compiled in, the same on Linux, macOS and Windows. Decided on [#1322](https://github.com/jackgeek/climon2/issues/1322), for [#1300](https://github.com/jackgeek/climon2/issues/1300). The owner chose between the options on [its pull request](https://github.com/jackgeek/climon2/pull/1463#issuecomment-7858527472).

`climon2-web` joined the workspace with [#1325](https://github.com/jackgeek/climon2/issues/1325), and links `httparse`, `serde_json` and `tracing`, and, for pairing ([#1332](https://github.com/jackgeek/climon2/issues/1332)), `p256`, `sha2`, `base64` and `serde`, and, for the socket a browser signs in on ([#1333](https://github.com/jackgeek/climon2/issues/1333)), `tungstenite`, and, to seal a notification and carry it to a push service ([#1418](https://github.com/jackgeek/climon2/issues/1418)), `aes-gcm`, `hkdf` and `ureq`, and, for the challenge of a pairing with a passkey ([#1362](https://github.com/jackgeek/climon2/issues/1362)), `hmac`, so far. Its build script uses `sha2` too, to check the pinned Bun that builds the page ([#1329](https://github.com/jackgeek/climon2/issues/1329)). The rest of this list is a plan: each other crate is linked by the ticket that first needs it.

## Crates new to the workspace

`Cargo.lock` pins the exact version and checksum of each. The version given is the line chosen.

| Crate | Version | Trusted for | Why this one |
|---|---|---|---|
| `httparse` | 1.10 | Reading an HTTP request's first line and headers. | It is the request parser of `hyper`, and `tungstenite` and `ureq` below already contain it, so it adds no code. The web monitor answers a closed list of paths with fixed headers, so it needs a parser and not a server. It has no dependency. |
| `tungstenite` | 0.30 | WebSocket after the upgrade: framing, masking, text encoding, close rules and the size limit. | It is the synchronous implementation that the async WebSocket crates wrap. It works over any byte stream, refuses a message over a set size and has no compression. Built with its `handshake` feature alone, so without TLS. |
| `p256` | 0.14 | Checking a browser's ECDSA P-256 signature and a passkey's. Signing the token that names the web monitor to a push service. Making the key pair of each notification, and the key agreement of Web Push encryption. | RustCrypto's P-256, which signs and checks through RustCrypto's `ecdsa` 0.17. Built with its `ecdsa`, `ecdh` and `getrandom` features alone, so with no reader of key files. It is Rust and needs no C compiler. It reads both encodings of a signature. It loads a given private key, so a published worked example can be reproduced, and it signs as [RFC 6979](https://www.rfc-editor.org/rfc/rfc6979) describes, so making a signature draws no random number. The owner chose it over AWS-LC; its limits are stated below. |
| `aes-gcm` | 0.11 | AES-128-GCM: sealing the one record of a notification. | RustCrypto's AES-GCM. Built with its `aes` feature alone, so it draws no randomness of its own. |
| `ureq` | 3.6 | The outbound HTTPS request to a push service, with `rustls` 0.23 for TLS, AWS-LC (`aws-lc-rs` 1.20) for the cryptography of TLS and `webpki-roots` 1.0 for the certificate authorities. | It is synchronous and starts no runtime. Built with its `rustls` feature alone: no compression, cookies or JSON. It can be held to HTTPS, told to follow no redirect and told to use no proxy. `rustls` uses AWS-LC by default, and the web monitor itself never names it. |
| `ciborium` | 0.2 | Reading CBOR: the attestation object a browser returns when a passkey is added. | It is the CBOR reader that `coset` is built on. It stops at one item and bounds its own recursion. |
| `coset` | 0.4 | Reading the passkey's public key, a COSE key. | Google's COSE types, which refuse a key with a repeated or mistyped label. It depends on `ciborium` alone. |
| `qrcode` | 0.15 | Drawing the pairing QR code in the terminal. | Built with no feature it has no dependency, and it draws with half-block characters itself. Its default features would bring an image library. |

## Crates the workspace already links

These are trusted elsewhere in climon2 already. The web monitor uses them for the same jobs.

| Crate | Trusted for |
|---|---|
| `serde` | Turning JSON into the web monitor's own types. |
| `serde_json` | Reading and writing JSON: every text message, every `POST` body and a passkey's client data. |
| `base64` | The base64url text that carries bytes inside JSON. |
| `tracing` | Writing the records of the web monitor's log, as every other climon2 program writes its own. |
| `hkdf` | The two key derivations of Web Push encryption. |
| `hmac` | HMAC-SHA-256, which makes and checks the challenge of a passkey. |
| `sha2` | SHA-256: the check number, and the hashes a passkey's signature covers. |
| `getrandom` | Random bytes from the operating system: challenges, salts and the secret behind a passkey's challenge. |

The last four are RustCrypto's `hkdf` 0.13, `hmac` 0.13 and `sha2` 0.11, and `getrandom` 0.4. The link code pins the first three to exact versions (`crates/climon2-link/Cargo.toml`), and a program holds one version of each, so the web monitor links those same versions.

## What the web monitor still writes itself

- **Answers and connections.** A status line and fixed headers, and the loop that accepts connections and holds their limits. Writing an answer is not parsing.
- **Web Push encryption, from RustCrypto's primitives.** [RFC 8291](https://www.rfc-editor.org/rfc/rfc8291) fixes the steps: one key agreement, two key derivations and one sealed record. No crate that does them met the rules here, so the web monitor writes those steps over `p256`, `hkdf` and `aes-gcm`, and its tests reproduce the RFC's worked example byte for byte.
- **The token for a push service.** Two small JSON objects and one signature ([RFC 8292](https://www.rfc-editor.org/rfc/rfc8292)). The web monitor only ever writes one and never reads one.
- **A passkey's checks.** Comparing the challenge, the address, the relying party and the flags, and reading the authenticator data, whose layout is fixed. Everything self-describing goes to a crate: JSON, CBOR, the COSE key, and the signature, whose encoding `p256` reads.

## On Linux, macOS and Windows

- **Certificate authorities.** On every platform the web monitor accepts a push service's certificate only if it leads to a certificate authority in Mozilla's list, which `webpki-roots` compiles into the program. It never reads the operating system's certificate store, a file or an environment variable to decide.
- **A C compiler.** TLS brings AWS-LC, which is C and assembly: the first such code in climon2. Building `climon2-web` needs a C compiler, which comes with the tools Rust already uses to link on each platform, and neither CMake nor Go. On 64-bit Intel Windows the assembly comes already assembled inside the crate, whose checksum `Cargo.lock` pins. The owner chose that over assembling it from source with a pinned NASM. Where NASM is installed, the crate uses it instead.
- **RustCrypto's crates** are Rust and compile nothing else. `aes-gcm` and `sha2` use the processor's own instructions for AES and SHA-256 where it has them and portable code where it does not, and decide when they run. So the three platforms, and two machines of one platform, do not all run the same code.
- **Everything else** is Rust with no code of its own for one platform.
- **Proof.** `probes/web-monitor-crates` builds these crates and does each job once: the RFC 8291 example, a published known answer for a signature, for SHA-256 and for HMAC-SHA-256, both signature encodings, the token for a push service, one port that answers HTTP and upgrades to a WebSocket, the HTTPS client's settings, a passkey's structures and a QR code. It has run on Linux, macOS and Windows 11, each on a 64-bit Intel machine, and its `results` folder holds what each run printed. On Windows neither NASM nor CMake was installed. It has not run on Apple silicon.

## Considered options

- **An HTTP server crate.** `tiny_http` was last released in 2022, adds a `Server` header that the agreed headers forbid, and runs its own threads, which would take the connection limits out of the web monitor's hands. `hyper`, `axum` and the servers built on them need an async runtime, which the owner ruled out.
- **Parsing HTTP, WebSocket frames or CBOR by hand.** Ruled out by the owner: a reviewed crate over hand-written parsing.
- **AWS-LC for the web monitor's own cryptography too**, with `climon2-web` naming `aws-lc-rs`. This record first proposed it: TLS brings AWS-LC anyway, so the program would hold one implementation of P-256 and not two. The owner turned it down for RustCrypto and accepted the cost stated under Consequences. With RustCrypto the web monitor's own cryptography is Rust, from the project whose crates the link code already uses, and the C library is reached through TLS alone.
- **`ring`** for the web monitor's own cryptography. Rejected. Its last release was in March 2025, `rustls` and `ureq` both moved their default to `aws-lc-rs`, and it cannot load a given key-agreement key, so the RFC's worked example could not be run against it.
- **OpenSSL.** Rejected. It is a far larger C library than this needs, and each platform would have to find it or build it.
- **A Web Push crate.** Rejected, each for a different reason. Mozilla's `ece` uses OpenSSL unless given a backend we would write ourselves, and it chooses the padding, so it cannot make every notification one size ([ADR 0020](0020-notifications-use-web-push.md)). `web-push` builds on `ece` with OpenSSL and its senders are async. `web-push-native` has one maintainer and few users, and adds no padding.
- **A token crate.** Rejected. Their work is reading and checking tokens, which the web monitor never does.
- **`reqwest`'s blocking client.** Rejected: it runs an async runtime inside.
- **The platform's own TLS** (`native-tls`). Rejected. It is a different library on each platform, so three behaviours to test, and OpenSSL on Linux.
- **The operating system's certificate check** (`rustls-platform-verifier`). Rejected. On Windows and macOS it has the operating system look up whether a certificate was revoked, which contacts hosts that the web monitor did not choose and that are no push service, where ADR 0020 has it send to a push host and nowhere else. On Linux it depends on a certificate file that may be missing. It would also be three checks to test.
- **`webauthn-rs`** for passkeys. Rejected. It makes its own random challenges, so it cannot carry the [agreed challenge](../for-humans/protocol/web-view/sign-in.md#pairing-with-a-passkey) that lets the web monitor keep nothing between two requests. It also brings attestation, certificate parsing and a second set of cryptography crates, for one algorithm and no attestation.
- **`webauthn_rp` and `passkey-types`.** Rejected. The first has one maintainer and few users. The second is written for authenticators and browsers: it holds the structures and none of the checks a web monitor makes.
- **`qrcodegen`.** Rejected: a sound encoder, last released in 2022, that draws nothing.

## Consequences

- The architecture guard holds both lists. The guard refuses a dependency of `climon2-web` outside them. It also refuses a listed crate that does not come from crates.io, and `tungstenite`, `p256`, `aes-gcm`, `ureq` or `qrcode` built with any feature but the ones the first table names. `aws-lc-rs` is on neither list: the web monitor reaches TLS's library through `ureq` alone. Build dependencies count, because they run on the machine that builds a release. Test-only dependencies do not: the stand-ins check the web monitor with code of their own.
- The guard and this document must name the same crates, and a test fails when they differ. A crate new to the workspace is added by amending this ADR with the owner's approval. One the workspace already links is added to the second table by the ticket that needs it.
- The monitor library and client embedding may still link none of the crates in the first table ([ADR 0011](0011-monitor-library-and-client-embedding.md), rule 1).
- None of these crates starts an async runtime, and none may be built with a feature that does.
- Each listed crate brings others. The guard does not list those; `Cargo.lock` does, and a change to it is reviewed. An upgrade of a listed crate is a deliberate change with its own review. An upgrade of `hkdf`, `hmac` or `sha2` is a change to the link code as well, which pins them.
- **Two implementations of P-256.** The program holds RustCrypto's, for the web monitor's own work, and AWS-LC's, inside TLS. The owner accepted this cost. Choosing RustCrypto removes neither AWS-LC nor the C compiler.
- **Stated limits of the cryptography crates.** By their own documentation, the arithmetic of `p256` and the ECDSA of `ecdsa` have never been independently audited, and `p256` is written to take the same time whatever a secret's value but has not been assessed for it on common processors. `aes-gcm` records one audit, by NCC Group in 2020 and so of an earlier version, with no significant findings. `hkdf`, `hmac`, `sha2` and `getrandom` state none. The owner accepted this risk. Checking a browser's signature is what lets a visitor in ([ADR 0018](0018-web-credential-is-a-non-exportable-signing-key.md)), and a notification's privacy rests on the encryption ([ADR 0020](0020-notifications-use-web-push.md)), so both rest on these crates being right.
- The web monitor's tests hold these crates to published known answers, as the probe does and as the link code's tests do for its own crates. A known answer shows that a crate computes what the standard says. It does not show how long the crate takes, or that it has no other fault.
- `ecdsa` is 0.17.1 or later. Its authors withdrew 0.17.0, which had a fault in signing with another curve, P-521. climon2 does not use that curve.
- **Stated limits of the certificate check.** A push service whose certificate leads only to an authority outside Mozilla's list is refused, so notifications do not work on a network that replaces certificates with its own, or for a host the user listed that uses a private authority. Nothing else is affected. The web monitor does not look up whether a certificate was revoked. The list is as old as the release: a change to Mozilla's list arrives with the next climon2 upgrade.
- A certificate authority that vouches wrongly lets whoever holds that certificate, on the network path, act as a push service. They gain what a push service is trusted with and no more, because a notification is encrypted to the browser before it leaves. The [threat model](../for-humans/threat-model.md) says so.
- `ureq` uses a proxy named in the environment unless told not to. Whether the web monitor uses one is decided with the ticket that sends. That ticket ([#1418](https://github.com/jackgeek/climon2/issues/1418)) tells it to use none: a proxy would be one more party that learns where a notification goes, and nothing in the threat model trusts one. On a network that reaches the internet only through a proxy, notifications do not work.
- `webpki-roots` is under a licence for data, CDLA-Permissive-2.0, which asks that its text be made available where the list is shared. `deny.toml` allows that licence for this one crate.
