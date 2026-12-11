# Monitor link: is the Noise hybrid forward secrecy extension fit to freeze?

Research for [Is the Noise hybrid forward secrecy extension sound enough to freeze into link revision 1?](https://github.com/jackgeek/climon2/issues/887),
a child of [issue 886](https://github.com/jackgeek/climon2/issues/886).

Surveyed 2026-12-11. This note reports facts and gives one recommendation. The map decides.

## How to read this note

- Every claim carries a source link. Sources are the specifications, the `snow` source and
  repository, the Noise mailing list archive, and the papers themselves.
- **[unverified]** marks a claim that could not be confirmed from a primary source in this
  session. Treat those as leads, not facts.
- **[reasoning]** marks a conclusion drawn here from the sources. No source states it.
- Access limits in this session:
  - `eprint.iacr.org` answered 403. PQNoise was read from the authors' own copy (dated
    2022-05-19), not the CCS 2022 version. Bindel et al. on hybrid KEM combiners,
    PQ-WireGuard and "Keeping up with the KEMs" were not read.
  - The SECITC 2024 paper by Renckens et al. could not be fetched (the host's TLS
    certificate chain did not verify). Only its abstract-level description was seen.
  - The Tailscale post, the two I2P specifications and the WireGuard list email were read
    through a summarising fetch, not as raw text.
  - FIPS 203 was not opened. Nyquist's source was not inspected.
  - Nothing was built or run. The spike named in the map was read, not rerun.
- Statements quoted from GitHub issue threads are the commenters' own claims.

## The answer

**The construction is fit to freeze. The extension document and `snow`'s feature are not
things to lean on.** Freeze `IKhfs` as climon2's own byte-exact handshake, written out in
full on the protocol pages, and plan for the day `snow` no longer provides it.

Four findings carry that answer:

1. **`IKhfs` is unambiguous and `snow` 0.10.0 implements it as written.** The specification's
   rule and its `IKhfs` table row agree, `snow` produces exactly that row, and the other
   places that write `IKhfs` down give the same token order. The specification's known
   errors are in other rows and in one word of prose.
2. **Nobody has proved anything about it.** No published analysis of the `hfs` modifier or
   of `IKhfs` was found. The confidentiality claim rests on a design argument: the ML-KEM
   secret goes through the same `MixKey` chain as every DH output.
3. **The specification is revision 1 from 2018, marked `unofficial/unstable`, and
   abandoned.** Three corrections have sat unmerged since 2019 and 2024. Its author began a
   different ML-KEM design for Noise on 2026-12-03 that does not use `hfs`.
4. **`snow` is about to delete the feature.** A pull request from the maintainer, opened
   2026-12-09, removes `hfs` entirely and calls it outdated and unmaintained. The feature
   exists in every release through 0.10.3.

No alternative is better under the map's standing constraints. PQNoise `pqIK` and the new
Noise `mlkem` modifier both replace static DH keys with static KEM keys, which changes
fingerprints and forces re-pairing. A hybrid DH function cannot exist for `es`, `ss` and
`se`. The one alternative that keeps the constraints is `IKpsk2` with the pre-shared key
slot fed by an in-band ML-KEM exchange. It uses only official Noise and survives `snow`'s
removal of `hfs`, but it is a bespoke design with no specification, and it mixes the secret
in at nearly the same point by nearly the same function. It is the fallback if the map will
not accept owning handshake code. See [Alternatives](#alternatives).

What later tickets depend on is in [Facts for later tickets](#facts-for-later-tickets).

## The specification

- The document is "KEM-based Hybrid Forward Secrecy for Noise" by Trevor Perrin, revision 1,
  dated 2018-11-17, status `unofficial/unstable`.
  ([noise_hfs.md](https://github.com/noiseprotocol/noise_hfs_spec/blob/master/noise_hfs.md))
- The repository has three commits, all from 2018-11-18. Nothing has been merged since.
  ([commit history](https://github.com/noiseprotocol/noise_hfs_spec/commits/master))
- Perrin announced it on the Noise list as a start, based on Rhys Weatherley's older
  extension, and explained the one change that matters for `IK`: the KEM public key moves
  after the first DH in the message so that it is encrypted.
  ([list, 2018-11-18](https://moderncrypto.org/mail-archive/noise/2018/001877.html))
- The Noise wiki lists it as "An unofficial/unstable extension spec exists."
  ([wiki page](https://github.com/noiseprotocol/noise_wiki/wiki/Hybrid-Forward-Secrecy))
- The Noise specification itself is revision 34, 2018-07-11, status `official/unstable`. It
  does not define `hfs`. Section 8.2 only allows for it: several algorithm names joined by
  plus signs "might be used in the DH section to specify 'hybrid' post-quantum forward
  secrecy". ([noise.md §8.2](https://github.com/noiseprotocol/noise_spec/blob/master/noise.md))
- On 2026-12-11 noiseprotocol.org replaced its pointer to extension work with "Due to recent
  developments, work is ongoing on using ML-KEM within Noise", and now calls the mailing
  list and the wiki "old, read-only".
  ([site commit](https://github.com/noiseprotocol/noiseprotocol.github.io/commit/e67450d0))
  That work is a new `mlkem` modifier, not `hfs`. See [Alternatives](#the-noise-mlkem-modifier).

### What it specifies

Two tokens and one modifier ([noise_hfs.md §4–5](https://github.com/noiseprotocol/noise_hfs_spec/blob/master/noise_hfs.md)):

- `e1`: the sender generates a KEM key pair and sends the public key "as if it was a static
  DH public key (i.e. using `EncryptAndHash()` if a key is available)".
- `ekem1`: the sender makes a ciphertext for the KEM public key it received and sends it the
  same way. Both sides then call `MixKey(kem_output)`.
- `hfs` adds `e1` directly after the first `e`, or directly after the DH in that message if
  there is one "(so that the public key will be encrypted)", and adds `ekem1` directly after
  the first `ee`. The KEM name follows the DH name after a plus sign.
- The `IKhfs` row:

  ```
  <- s
  ...
  -> e, es, e1, s, ss
  <- e, ee, ekem1, se
  ```

Its security section is two sentences: "Due to the Noise key derivation, even using a weak
KEM algorithm will not hurt the security of the protocol", and a note that KEM public keys
are sometimes sent in clear. It names no KEM and states no assumption on one.

## Security analysis

**None was found for `hfs` or `IKhfs`.** Searches for a symbolic or computational analysis
of the modifier returned only implementations and benchmarks.

- **PQNoise** (Angel, Dowling, Hülsing, Schwabe, Weber) proves confidentiality and
  authenticity in the fACCE model for patterns in which KEMs *replace* every DH. Its bounds
  are stated in terms of IND-CCA security of the KEMs, a randomness-hardening scheme (SEEC),
  the AEAD, and a "hash object" abstraction that it proves the Noise hash chain satisfies.
  It says the proof "applies to every PQNoise-protocol, including for example hybrid ones
  (which we don't specify here)". ([paper, 2022-05-19](https://cryptojedi.org/papers/pqnoise-20220519.pdf))
  `IKhfs` keeps its DH tokens, so it is not a PQNoise protocol and the theorems do not cover
  it. **[reasoning]** What does carry over is the proved statement that mixing an `ekem`
  secret into the Noise hash chain behaves as a pseudorandom key derivation.
- **Renckens et al., SECITC 2024** built hybrid patterns by combining Noise with PQNoise in
  Noise-C and measured them. It is a performance study and cites Perrin's HFS document as
  prior work. **[unverified]**: full text not reached.
  ([record](https://orbilu.uni.lu/handle/10993/63642))
- **NoisePQC++** (arXiv 2608.00954) implements `hfs` patterns over ML-KEM and benchmarks
  them. It offers no proof. ([paper](https://arxiv.org/abs/2608.00954))
- **Analyses of classical `IK`** exist for WireGuard's `IKpsk2`: Tamarin, a computational
  eCK proof, CryptoVerif, and Noise Explorer's ProVerif model.
  ([WireGuard: formal verification](https://www.wireguard.com/formal-verification/)) None
  models a KEM token.
- **Deployments are not analyses.** I2P specifies `IKhfs` and `XKhfs` over ML-KEM with
  rollout in progress, and gives NIST categories, not proofs.
  ([I2P ECIES hybrid](https://i2p.net/en/docs/specs/ecies-hybrid/),
  [I2P NTCP2 hybrid](https://i2p.net/en/docs/specs/ntcp2-hybrid/)) A libp2p working draft
  specifies `XXhfs` and lists test vectors as an open issue.
  ([libp2p/specs#727](https://github.com/libp2p/specs/pull/727)) Tailscale announced an
  ephemeral ML-KEM-768 step in its tunnel handshake on 2026-12-03, reviewed by a named
  cryptographer, with no published construction or report.
  ([Tailscale](https://tailscale.com/blog/pqc-key-exchange))

### The argument that stands in for a proof

**[reasoning]** For the map's property, a recording attacker who later breaks X25519:

- The attacker then knows every DH output, so it knows the chaining key up to `ee` and can
  decrypt `e1` and `ekem1`. It holds an ML-KEM public key and one ciphertext made for it.
  The key pair is used once. That is the plain IND-CPA setting; ML-KEM claims more.
- `MixKey(kem_output)` is `HKDF(ck, kem_output)` with a `ck` the attacker knows and an input
  it does not. The output is secret if HKDF extracts from the input when the salt is known.
  This is the same assumption hybrid TLS designs rest on. **[unverified]** as to the exact
  statement in the literature.
- Everything after `ekem1` descends from that chaining key: the reply's payload and both
  transport keys.
- With X25519 unbroken the handshake is `IK` plus one more `MixKey` and two more encrypted
  fields. The specification's claim that a weak KEM cannot hurt follows from that.

This is an argument, not a proof, and the note found nobody who has checked it.

## Weaknesses, errata and open questions

- **The word `snow` queries is a real typo.** §5 says "the `"hfs"` token is placed directly
  after this DH". It means `e1`. A fix has been open since 2019-08-29.
  ([noise_hfs_spec#2](https://github.com/noiseprotocol/noise_hfs_spec/pull/2))
- **Two table rows contradict the rule.** `KKhfs` shows `e, e1, es, ss` where the rule gives
  `e, es, e1, ss`; Perrin replied "I think you're right" on 2024-08-09 and did not merge it.
  ([#3](https://github.com/noiseprotocol/noise_hfs_spec/pull/3)) `INhfs` drops `ee` from its
  second message. ([#4](https://github.com/noiseprotocol/noise_hfs_spec/pull/4))
  **Neither touches `IKhfs`.**
- **No test vectors exist**, in the specification or in `snow`. `snow`'s only `hfs` tests
  run `NNhfs` and check that it completes, with the comment that the Kyber backend allows no
  deterministic test. ([tests/general.rs](https://github.com/mcginty/snow/blob/v0.10.3/tests/general.rs))
- **The initiation gets no hybrid protection.** `ekem1` is in the reply, so the initiator's
  static key and the initiation's payload are encrypted under X25519 alone. The map already
  lists the static key under identity hiding; the payload is the same exposure.
  **[reasoning]** from the token order.
- **The specification defers its KEM.** §6 says it lists no algorithm because it was unclear
  which would last. `MLKEM768` as a Noise name appears only in unmerged or third-party
  documents: `snow` PR 210, the libp2p draft, I2P, and Perrin's new draft.
- **The author hesitated over the same design questions.** He held HFS back until the
  general multi-algorithm case was clearer, then agreed to move with a narrow `hfs` modifier
  "since that doesn't preclude a more general naming-scheme in future".
  ([list, 2018-11-17](https://moderncrypto.org/mail-archive/noise/2018/001875.html))

## What `snow` 0.10.0 does

Read from `~/.cargo/registry/src/*/snow-0.10.0/`, which matches the
[v0.10.0 tag](https://github.com/mcginty/snow/tree/v0.10.0).

### Token placement

`apply_hfs_modifier` (`src/params/patterns.rs`) finds the first message holding `e`, inserts
`E1` after that message's first DH token if it has one and after `e` otherwise, then inserts
`Ekem1` after the first `ee`. For `IK` that yields `e, es, e1, s, ss` and `e, ee, ekem1, se`,
the specification's row. For `KK` it yields `e, es, e1, ss`: it follows the rule, not the
faulty table row.

### Processing

From `src/handshakestate.rs` and `src/symmetricstate.rs`:

- `E1`, writing: `kem.generate(rng)`, then `encrypt_and_mix_hash(kem.pubkey())`.
- `Ekem1`, writing: `kem.encapsulate(...)`, then `encrypt_and_mix_hash(ciphertext)`, then
  `mix_key(kem_output)`.
- Reading mirrors both, with `decapsulate` before `mix_key`.
- `encrypt_and_mix_hash` encrypts with `h` as associated data when a key is set, and always
  mixes what it put on the wire into `h`.

That is the specification as written. For `IKhfs` with ML-KEM-768 (public key 1184 bytes,
ciphertext 1088, secret 32):

| Message | Field | Bytes | Encrypted under | Nonce |
|---|---|---|---|---|
| Initiation | `e` | 32 | clear | |
| | `e1` | 1184 + 16 | key after `es` | 0 |
| | `s` | 32 + 16 | key after `es` | 1 |
| | payload | n + 16 | key after `ss` | 0 |
| Reply | `e` | 32 | clear | |
| | `ekem1` | 1088 + 16 | key after `ee` | 0 |
| | payload | n + 16 | key after `se` | 0 |

- Totals with empty payloads are 1296 and 1152, the sizes the spike measured.
- In plain `IK` the static key is encrypted at nonce 0. Here it moves to nonce 1.
- `h` absorbs, in order: both ephemeral public keys as sent, the encrypted `e1`, the
  encrypted `s`, the encrypted `ekem1`, and each encrypted payload.
- `ck` absorbs, in order: `es`, `ss`, `ee`, the ML-KEM secret, `se`.
- The ML-KEM secret enters `ck` only. It is never hashed into `h`, unlike a `psk`.
- The protocol name is longer than 32 bytes, so `h` starts as its SHA-256.
  ([noise.md §5.2](https://github.com/noiseprotocol/noise_spec/blob/master/noise.md))

### Limits of the implementation

- `KemChoice` has one variant, `Kyber1024`, backed by `pqcrypto-kyber`. There is no ML-KEM.
- `Kem::encapsulate` takes no randomness. A request to add it has been open since 2020-03.
  ([snow#83](https://github.com/mcginty/snow/issues/83))
- `Kem::generate` draws from the handshake's `Random`, the same one that gives the
  ephemeral DH key.
- The Trail of Bits review (2024-03) noted that the Kyber backend uses its own generator
  instead of the resolver's. It records no other `hfs` finding.
  ([report](https://github.com/trailofbits/publications/blob/bf5f47b1b4a53560e36b81655142329751230883/reviews/2024-03-agilebits-snow-securityreview.pdf))
- `MAXKEMPUBLEN` and `MAXKEMCTLEN` are 4096 and `MAXKEMSSLEN` is 32, so ML-KEM-768 fits.

### What "unstable" has meant

- **Added in 0.7.0** (merged 2020-02), from a 2019 pull request written against the
  specification. ([snow#39](https://github.com/mcginty/snow/issues/39),
  [snow#61](https://github.com/mcginty/snow/pull/61)) The source calls it the "unstable HFS
  extension" in one doc comment. The README does not mention it.
- **The token logic has not changed** from 0.7.0 to 0.10.3 beyond lint and error-handling
  edits (`git diff v0.7.0 v0.10.3 -- src/params/patterns.rs src/handshakestate.rs`).
- **The bytes behind the name `Kyber1024` did change.** 0.7 used `pqcrypto-kyber` 0.6, which
  was Kyber round 2; 0.8 moved to 0.7, round 3, under the same Noise name.
  ([snow#105](https://github.com/mcginty/snow/issues/105),
  [snow#110](https://github.com/mcginty/snow/pull/110)) The maintainer called Kyber support
  "still an experiment hidden behind a non-default feature flag".
  ([snow#106](https://github.com/mcginty/snow/pull/106#issuecomment-778785090))
- **ML-KEM never landed.** A pull request adding `MLKEM768` has been open since 2026-06-14.
  On 2026-12-07 a maintainer answered that they are discussing "the right (and most stable)
  direction forward" before merging anything. ([snow#210](https://github.com/mcginty/snow/pull/210))
- **Removal is proposed.** "Remove older HFS extension", opened 2026-12-09 by the
  maintainer: "This older version uses the now-unmaintained pqcrypto libraries and was
  implemented before the more standardized approaches to hybrid-PQ were in place. Removing
  this paves the way for a more stable implementation that we can support long-term." It
  deletes 720 lines and is not merged. ([snow#226](https://github.com/mcginty/snow/pull/226))
- **The maintainer's stated strategy** is the PSK slot now and PQNoise-derived work later.
  ([snow#223](https://github.com/mcginty/snow/issues/223))

## Alternatives

Compared for a pattern with static keys on both sides, under the map's constraints: static
keys, fingerprints and remembered pairings do not change.

| Way in | Specification | Analysis | Static keys | Verdict here |
|---|---|---|---|---|
| `hfs` (`IKhfs`) | revision 1, 2018, unofficial/unstable, abandoned | none | unchanged | fits; freeze it as climon2's own |
| PSK slot fed by a KEM (`IKpsk2`) | `psk` is official Noise; the in-band KEM part has none | `IKpsk2` well analysed; the KEM feed is not | unchanged | fallback |
| PQNoise `pqIK` | paper, 2022 | fACCE proof | replaced by KEM keys | breaks a standing constraint |
| Noise `mlkem` modifier | draft begun 2026-12-03 | none yet | replaced by hybrid keys | breaks a standing constraint; not ready |
| Hybrid DH function | none | n/a | n/a | not possible for `IK` |

### A pre-shared key slot fed by a KEM

- `psk` is part of Noise revision 34. `psk2` puts the token at the end of the second
  message; the token calls `MixKeyAndHash(psk)`.
  ([noise.md §9](https://github.com/noiseprotocol/noise_spec/blob/master/noise.md))
- WireGuard is `Noise_IKpsk2_25519_ChaChaPoly_BLAKE2s` and offers its pre-shared key "for,
  say, post-quantum resistance". ([WireGuard protocol](https://www.wireguard.com/protocol/))
  Its author's advice on 2026-12-02 was to fill that slot, from an offline secret or from
  post-quantum exchanges run through the tunnel.
  ([WireGuard list](https://lists.zx2c4.com/pipermail/wireguard/2026-December/009817.html))
- Rosenpass is the worked example: a separate protocol over Classic McEliece and Kyber whose
  output key goes into WireGuard's slot, with a ProVerif analysis.
  ([whitepaper](https://rosenpass.eu/whitepaper.pdf))
- `snow` supports it in its stable API, including setting the key during the handshake
  (`HandshakeState::set_psk`).
- **[reasoning]** For climon2 the KEM exchange would have to ride inside the one round trip:
  the ML-KEM public key in the initiation's payload, and the ciphertext *outside* the
  reply's Noise message, because the initiator needs the secret before it can process the
  reply's `psk` token. Then the ciphertext is neither encrypted nor hashed into `h`, and
  binding it to the handshake rests on ML-KEM's own behaviour on a changed ciphertext, or on
  a derivation step climon2 invents. That is a bespoke protocol around a standard one. It
  mixes the secret one token later than `hfs` does (`se` then `psk`, against `ekem1` then
  `se`) by a function that differs only in also hashing into `h`.
- **[reasoning]** Its one real advantage: it needs nothing from `snow` that is at risk.

### PQNoise

- `pqIK` is `-> skem, e, s` / `<- ekem, skem` with `<- s` known beforehand. Both sides hold
  static KEM keys. ([paper, Figure 2](https://cryptojedi.org/papers/pqnoise-20220519.pdf))
- It is the only candidate with a proof, and it gives post-quantum authentication, which the
  map puts out of scope.
- A CFRG draft states the underlying obstacle: a KEM "is not a drop-in replacement" for
  "implicit 'ephemeral-static' DH authentication in Noise". The same passage calls a KEM "a
  drop-in replacement for 'ephemeral-ephemeral' key exchange", which is the only place
  `hfs` uses one.
  ([draft-sfluhrer-cfrg-ml-kem-security-considerations-05](https://www.ietf.org/archive/id/draft-sfluhrer-cfrg-ml-kem-security-considerations-05.txt))
- A request to add PQNoise to `snow` has been open since 2022.
  ([snow#142](https://github.com/mcginty/snow/issues/142)) `clatter` 2.3.0 implements it in
  Rust with hybrid variants and no stated analysis or audit.
  ([docs.rs](https://docs.rs/clatter/latest/clatter/))

### The Noise `mlkem` modifier

- Perrin's draft, eight days old on the survey date and changing daily. It removes `ss`,
  replaces `es`/`se` with `skem` and `ee` with `ekem`, and adds a random nonce after each
  `psk`. `IK` becomes `IKnoss+mlkem`: `-> e, skem, s` / `<- ekem, skem`.
  ([NoiseMLKEM.md](https://github.com/noiseprotocol/noise_update/blob/main/NoiseMLKEM.md))
- Hybrid there means hybrid *keys*: an algorithm name such as `MLKEM768+448` makes every
  public key, ciphertext and secret a concatenation of an ML-KEM part and a DH part. Static
  keys grow an ML-KEM half.
- Its `snow` fork with 600 test vectors was moved to an `archived` branch on 2026-12-11 and
  described itself as "an experiment, not something to deploy".
  ([archived README](https://github.com/noiseprotocol/noise_update/blob/archived/snow-mlkem/MLKEM.md))
- It has no acknowledgement of `hfs` and no pattern that keeps DH static keys.
- **[reasoning]** This is where "the more standardized approaches" `snow`'s maintainer
  mentions are likely to land. It does not serve the map's destination.

### A hybrid DH function

**[reasoning]** Noise's `es`, `ss` and `se` need a function two parties can evaluate from
each other's long-lived public keys with no message. A KEM needs a ciphertext sent to a
public key. So no `25519+MLKEM768` "DH" can stand in for the DH in `IK`. Both PQNoise and
the `mlkem` draft make the same move for that reason: change the pattern. X-Wing combines
X25519 and ML-KEM-768 into one KEM, an individual Internet-Draft at revision 11, and helps
only once the pattern uses KEM tokens.
([draft-connolly-cfrg-xwing-kem](https://datatracker.ietf.org/doc/draft-connolly-cfrg-xwing-kem/))

## Facts for later tickets

- **The handshake is `-> e, es, e1, s, ss` / `<- e, ee, ekem1, se`.** `e1` and `ekem1` are
  encrypted and hashed like a static key; the ML-KEM secret goes through `MixKey` after
  `ee`. The table under [Processing](#processing) gives fields, sizes, keys and nonces.
- **Write the processing out on the protocol pages.** A reference to the HFS document
  inherits a typo and an unstable status. The pages are the specification.
- **The name.** `Noise_IKhfs_25519+MLKEM768_ChaChaPoly_SHA256` follows the HFS rule (KEM
  after DH) and Noise §8.2 (letters, digits and `/` only, so no hyphens). `snow` PR 210, the
  libp2p draft and I2P use the same algorithm name for the same construction. Perrin's new
  draft puts `MLKEM768` *first* and means something else by it.
- **`snow` cannot parse that name.** 0.10.0 through 0.10.3 accept only `Kyber1024`; the
  spike's override of `NoiseParams.name` stays necessary unless PR 210 merges.
- **Randomness.** `snow` gives the KEM no encapsulation randomness and shares one `Random`
  between the ephemeral key and `Kem::generate`. Caller-drawn bytes must reach the KEM by
  the resolver, as the spike did.
- **Known-answer tests must be climon2's own.** No vectors exist anywhere for `IKhfs` with
  ML-KEM. The independent implementation the map requires is the only cross-check.
- **Validation.** The HFS document says nothing about malformed KEM public keys or
  ciphertexts. Perrin's new draft says "Invalid public keys must abort the handshake". The
  pages need a rule. **[unverified]**: FIPS 203's own input checks were not read.
- **The initiation's payload is not hybrid-protected.** Anything secret against a recording
  attacker belongs in the reply or later.
- **Where the handshake code lives is now a decision.** If `snow` merges PR 226, the exact
  pin keeps working but later releases have no `hfs`. The choices are to stay on 0.10.x, to
  carry the handshake in the link crate, or to take the `IKpsk2` fallback.
- **Aside, the pin.** `snow` 0.10.0 is in the affected range of three advisories published
  2026-12-01, one of medium severity about retrying a failed handshake call.
  ([GHSA-hxgq-9wwm-g797](https://github.com/mcginty/snow/security/advisories/GHSA-hxgq-9wwm-g797),
  [GHSA-5396-6p4r-5hxg](https://github.com/mcginty/snow/security/advisories/GHSA-5396-6p4r-5hxg),
  [GHSA-wgf2-rcv2-vhhr](https://github.com/mcginty/snow/security/advisories/GHSA-wgf2-rcv2-vhhr))
  0.10.3 fixes them and still has `hfs`. Whether the link crate is exposed was not assessed.
- **Aside, the README.** `crates/climon2-link/README.md` says `snow` has had no formal
  audit. `snow`'s README now cites the 2024 Trail of Bits review linked above.
