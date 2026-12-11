# Hybrid handshake: what can independently reproduce a vector

Research for [What can independently reproduce a hybrid handshake vector?](https://github.com/jackgeek/climon2/issues/889),
a child of [the hybrid handshake map](https://github.com/jackgeek/climon2/issues/886).

Surveyed 2026-12-11. This note reports facts and options, and says which option the
researcher would pick. It decides nothing.

## How to read this note

- Every claim carries a source link, a path in this repository or in a pinned crate's
  source, or the words "run in this session" for an experiment.
- **[unverified]** marks a claim that was not confirmed from a primary source in this
  session. Treat those as leads, not facts.
- Experiments ran on the research machine: Python 3.14.8, OpenSSL 3.6.5, `snow` 0.10.0,
  `ml-kem` 0.3.7. Their scripts are in the appendix so they can be run again. They are
  throwaway code, not a reviewed reference.
- Not read in this session: the FIPS 203 PDF itself. The Python ML-KEM in the appendix was
  written from the standard's algorithms as the researcher knows them, and is trusted only
  because it reproduces the NIST, Wycheproof and accumulated vectors listed below.

## The answer

**No published vector exists for the handshake climon2 plans to use.** The Noise `hfs`
specification has none, `snow` ships none, cacophony has none, and the one Noise library
that publishes "hfs" vectors (noise-c) implements an older, different construction. The
frozen vector must be climon2's own, as the whole-connection vector already is. What can
be anchored to outside authority is each part: the Noise `IK` skeleton to the cacophony
vector, as today, and ML-KEM-768 to the NIST ACVP vectors.

**An independent reference is cheap to keep.** In this session a Python script that shares
no code with `snow` or with the Rust `ml-kem` crate reproduced every byte of an
`IKhfs` + ML-KEM-768 handshake that `snow` 0.10.0 and `ml-kem` 0.3.7 produced: the 1296-byte
initiation, the 1152-byte reply, the handshake hash and the first transport message. It is
`noise_ik.py`'s existing primitives, 32 new lines for the two `hfs` tokens, and 116 lines
of ML-KEM-768 over `hashlib`.

The ways to keep the reference, with what each costs to carry:

| | Option | New code to own | Needs beyond `python3` | Independence of the ML-KEM part | Main cost |
|---|---|---|---|---|---|
| A | ML-KEM-768 written out in the reference script, over `hashlib` | about 120 lines of Python | nothing | written from FIPS 203; checked against NIST ACVP | the ACVP files are not in any pinned crate's source, so the check needs them fetched or a subset vendored |
| B | `kyber-py` as the KEM | a few lines of glue | `pip install kyber-py` (or about 1,500 vendored lines) | third-party pure Python, MIT OR Apache-2.0 | first third-party Python dependency of a reference script; not packaged by Arch or Debian |
| C | OpenSSL's command line as the KEM | DER wrapping and subprocess glue | OpenSSL 3.5 or later | mature C implementation, unrelated to RustCrypto | Ubuntu 24.04 (the CI image) ships OpenSSL 3.0, which has no ML-KEM |
| D | Go's `crypto/mlkem` and `crypto/mlkem/mlkemtest` | the whole reference again in Go, or a helper program | Go 1.26 or later | mature Go implementation | a second toolchain for one script |
| E | The pq-crystals C reference (`standard` branch) | a C driver, a build step | a C compiler | the designers' reference code | vendored C or a fetch-and-build step |

**Pick: A.** It is the only option that keeps the property both scripts have today: one
file, standard library only, run with `python3 -I`, every primitive written out from its
specification and first checked against that specification's published vectors. It adds
no dependency and no toolchain, and SHA3 and SHAKE are in `hashlib`'s guaranteed set. Its
weakness, that the ML-KEM is home-written, is the same weakness the scripts already
accept for X25519, ChaCha20-Poly1305 and ristretto255, and it is answered the same way,
by reproducing the official vectors before printing anything. If a second opinion on the
KEM is wanted when the vector is frozen, C is free on any machine with OpenSSL 3.5: one
key generation and one encapsulation from the ACVP file were confirmed against the
OpenSSL command line in this session.

Facts later tickets depend on:

- The 64-byte key seed is FIPS 203's `d || z`, in that order. `ml-kem` 0.3.7's
  `DecapsulationKey768::from_seed` (`let (d, z) = seed.split()` in
  `src/decapsulation_key.rs`), OpenSSL's `seed` parameter and `kyber-py`'s `key_derive`
  all read it that way, and the handshake experiment below used a seed whose halves
  differ.
- The 32 bytes of encapsulation randomness are FIPS 203's `m`, the input of
  `ML-KEM.Encaps_internal`. ACVP's encapsulation tests supply exactly `ek` and `m`.
- `snow` 0.10.0 orders `IKhfs` as `-> e, es, e1, s, ss` and `<- e, ee, ekem1, se`. That
  agrees with the `IKhfs` row of the `hfs` specification's table. The table's `KKhfs` row
  contradicts the specification's own rule, so `IK` is unaffected but the specification
  is not a careful document: revision 1, "unofficial/unstable", unchanged since 2018.
- For `ekem1` the writer runs `EncryptAndHash(ciphertext)` and then `MixKey(kem_output)`.
- The protocol name is longer than 32 bytes
  (`Noise_IKhfs_25519+MLKEM768_ChaChaPoly_SHA256` is 44), so `h` starts as
  `SHA-256(name)` and not as the name itself, which is what
  `Noise_IK_25519_ChaChaPoly_SHA256` (exactly 32 bytes) gives today.
- NIST's own intermediate values are for the FIPS 203 draft and must not be used. C2SP
  CCTV's published accumulated hashes are for the draft too.

## What the reference scripts depend on today

- `crates/climon2-link/tests/vectors/noise_ik.py` (156 lines) imports `hashlib`, `hmac`,
  `json` and `sys`, nothing else. X25519 (RFC 7748) and ChaCha20-Poly1305 (RFC 8439) are
  written out over Python integers. Its docstring gives the invocation
  `python3 -I noise_ik.py <cacophony.txt>` and says the cacophony file "is in the source of
  the pinned `snow` crate, `tests/vectors/cacophony.txt`". It asserts the cacophony `IK`
  vector first, then prints the frozen bytes.
- `crates/climon2-link/tests/vectors/pairing_reference.py` (374 lines) imports `hashlib`,
  `hmac` and `struct`, nothing else. ristretto255, CPace, HKDF and ChaCha20-Poly1305 are
  written out. Its docstring: "It first reproduces the published vectors of those
  documents, then prints climon2's own frozen vectors ... Run it to see where those
  literals came from; nothing runs it automatically."
- Nothing runs either script. They are named only in comments and prose:
  `crates/climon2-link/tests/handshake.rs`, `tests/pairing_vectors.rs`,
  `src/pairing/keys.rs` and `README.md`. No workflow under `.github/workflows/`, no
  `xtask` source and no file under `tools/` mentions them (searched in this session). The
  Rust tests hold the bytes as literals.
- So the convention is: one file per reference, standard library only, no network, the
  one external input (cacophony) taken from a pinned crate's source on disk, run by hand.
- The frozen whole-connection vector in `tests/handshake.rs` and the published-vector test
  in `src/noise.rs` both encode `Noise_IK_25519_ChaChaPoly_SHA256`. The cacophony test
  stays valid for the `IK` skeleton only if the crate can still run plain `IK` in a test.
  That is a question for the slicing ticket, not this one.

Python on the research machine is 3.14.8. `hashlib.algorithms_guaranteed` there includes
`sha3_256`, `sha3_512`, `shake_128` and `shake_256`, the four functions ML-KEM needs (run
in this session). The standard library has no ML-KEM: the
[hashlib page](https://docs.python.org/3.14/library/hashlib.html) and the
[cryptographic services index](https://docs.python.org/3.14/library/crypto.html) for 3.14
do not mention it (both fetched and searched in this session). CI installs Python 3.13
with `actions/setup-python` in `.github/workflows/check.yml`, and the Ubuntu 24.04 runner
image carries Python 3.12.3
([runner image readme](https://github.com/actions/runner-images/blob/main/images/ubuntu/Ubuntu2404-Readme.md)).

## Published vectors for Noise `hfs` or Noise with Kyber or ML-KEM

None that fits. What was checked:

- **The `hfs` specification.** "KEM-based Hybrid Forward Secrecy for Noise", Trevor
  Perrin, revision 1, status "unofficial/unstable", dated 2018-11-17. It contains no test
  vectors and names no KEM: "This document doesn't list any such algorithms". The
  repository's last commit to the text is 2018-11-18.
  ([noise_hfs.md](https://github.com/noiseprotocol/noise_hfs_spec/blob/025f0f60cb3b94ad75b68e3a4158b9aac234f8cb/noise_hfs.md))
- **An inconsistency in that specification.** Section 5 says `e1` follows the first `e`
  "unless there is a DH operation in this same message, in which case the `"hfs"` token is
  placed directly after this DH (so that the public key will be encrypted)". The table
  below it lists `KKhfs` as `-> e, e1, es, ss`, with `e1` before the DH, and `INhfs`'s
  reply as `<- e, ekem1, se` with no `ee`. The `IKhfs` row, `-> e, es, e1, s, ss` and
  `<- e, ee, ekem1, se`, follows the rule. (Same source.)
- **`snow` 0.10.0.** Its three vector files, `tests/vectors/cacophony.txt`, `snow.txt` and
  `snow-extended.txt`, contain no `hfs` entry (`grep -c hfs` gives 0 for each, in the
  crate source under `~/.cargo/registry`). Its only `hfs` test is a round-trip,
  `test_NNhfs_sanity_session` in `tests/general.rs`, which checks that both sides agree
  and compares no fixed bytes. `apply_hfs_modifier` in `src/params/patterns.rs` puts `e1`
  after the first DH of the message that has `e`, and `ekem1` after `ee`; its comment
  quotes the specification and queries its wording ("[should be "e1"?]").
  `src/handshakestate.rs` handles `Token::Ekem1` on write as `encrypt_and_mix_hash` of
  the ciphertext and then `mix_key` of the KEM output.
- **cacophony.** The published file, as bundled in `snow`, has no `hfs` vector. A GitHub
  code search of the cacophony repository for "hfs" returned nothing.
- **The Noise wiki's vector format** has an optional `"hybrid": "25519|448|NewHope"` key,
  which is noise-c's scheme, not a KEM field.
  ([Test vectors](https://github.com/noiseprotocol/noise_wiki/wiki/Test-vectors))
- **noise-c** is the one library with published "hfs" vectors:
  `tests/vector/noise-c-hybrid.txt`, 2.4 MB, including eight
  `Noise_IKhfs_25519+448_*` and eight `Noise_IKhfs_25519+NewHope_*` entries. They are no
  use here. noise-c's `IKhfs` is `-> e, f, es, s, ss` and `<- e, f, ee, ff, se`: a second
  Diffie-Hellman (`f`, `ff`) with a hybrid ephemeral sent by both sides, from the earlier
  design the `hfs` specification acknowledges ("an earlier spec from Rhys Weatherley").
  The tokens, their positions and the message layout all differ from `e1`/`ekem1`.
  ([patterns.c](https://github.com/rweather/noise-c/blob/cfe25410979a87391bb9ac8d4d4bef64e9f268c6/src/protocol/patterns.c),
  [noise-c-hybrid.txt](https://github.com/rweather/noise-c/blob/cfe25410979a87391bb9ac8d4d4bef64e9f268c6/tests/vector/noise-c-hybrid.txt))
- **nyquist** (Go). Its `testdata/` holds `cacophony.txt`, `noise-c-basic.txt` and
  `snow.txt` only, and a code search of the repository for "hfs" returned nothing.
  ([Yawning/nyquist](https://github.com/Yawning/nyquist)) That nyquist once carried Kyber
  support, and that the "Post Quantum Noise" paper has its own vectors, are
  **[unverified]** recollections; that design replaces DH with KEMs and is not `hfs`.
- **I2P** deploys `hfs` with ML-KEM under modified names such as
  `Noise_IKhfselg2_25519+MLKEM768_ChaChaPoly_SHA256`, and its proposal states the same
  `e1`/`ekem1` placement "as specified in Noise HFS spec section 5". The proposal text has
  no handshake byte vectors, and I2P's handshakes carry other changes, so it would not
  reproduce climon2's bytes anyway.
  ([Proposal 169](https://geti2p.net/spec/proposals/169-pq-crypto))
- **Other projects.** A GitHub code search finds several projects that hold their own
  `IKhfs` or `XXhfs` ML-KEM-768 vectors, each generated by the project for its own framing
  and none an authority. One, for example, keeps `ikhfs-mlkem768.json` beside a second
  TypeScript implementation, for `Noise_IKhfs_25519+MLKEM768_ChaChaPoly_BLAKE2b`.
  ([luxdotdev/polaris](https://github.com/luxdotdev/polaris/tree/HEAD/packages/protocol/src/relay/party))
  This shows the name form `25519+MLKEM768` is what others converge on, and that a
  home-made second implementation is how others meet the same need.

## Independent ML-KEM implementations

"Seed" means key generation from the caller's `d || z`. "Coins" means encapsulation from
the caller's 32-byte `m`.

| Implementation | Language | Licence | Size | Seed | Coins | NIST vectors | Maintenance |
|---|---|---|---|---|---|---|---|
| Appendix script | Python, `hashlib` only | this repository's | 116 lines | yes | yes | all 80 ACVP ML-KEM-768 cases pass (this session) | ours |
| `kyber-py` 1.2.0 | pure Python | MIT OR Apache-2.0 | 2,324 lines in the wheel; about 1,500 on the ML-KEM path | yes: `key_derive(seed)`, `_keygen_internal(d, z)` | yes, through the underscore method `_encaps_internal(ek, m)` | all 80 ACVP ML-KEM-768 cases pass (this session) | 1.2.0 released 2025-12-17; last commit 2026-11-16 |
| OpenSSL 3.5+ | C | Apache-2.0 | system library | yes: `seed` key generation parameter | yes: `ikme`, documented as test-only | one ACVP key generation and one encapsulation matched (this session) | first-party; 3.6.5 on the research machine |
| Go `crypto/mlkem` | Go | BSD-3-Clause **[unverified]** | standard library | yes: `NewDecapsulationKey768(seed)` | yes, from Go 1.26: `mlkemtest.Encapsulate768(ek, random)` | not run | first-party |
| pq-crystals/kyber, `standard` branch | C | CC0 or Apache-2.0 | reference tree | yes: `crypto_kem_keypair_derand` | yes: `crypto_kem_enc_derand` | not run | last commit to `standard` 2024-08-21 |
| pyca `cryptography` 47+ | Python over a C/Rust backend | Apache-2.0 OR BSD-3-Clause **[unverified]** | binary wheel | yes: `from_seed_bytes` | **no**: `encapsulate()` takes no argument | not run | first-party |

Notes on each:

- **`kyber-py`.** Pure Python; its ML-KEM module imports only `os` and `hashlib`; the
  optional `pkcs` extra needs `ecdsa`. The README warns "Under no circumstances should
  this be used for cryptographic applications" and that it is "not constant time", which
  does not matter for a reference that handles no secrets. It is on PyPI only: Arch has no
  `python-kyber-py` package and Debian's source index has none (both checked in this
  session). The repository added Wycheproof ML-KEM tests on 2026-11-15.
  ([PyPI](https://pypi.org/project/kyber-py/),
  [repository](https://github.com/GiacomoPope/kyber-py))
- **OpenSSL.** "This functionality was added in OpenSSL 3.5." Key generation: `"seed"`,
  "a 64-byte random value (seed), which is the concatenation of the 32-byte d and z
  parameters described in FIPS 203". Encapsulation: `"ikme"`, "enables testing, as per
  FIPS 203, section 6.2, algorithm 17. This parameter should not be used for purposes
  other than testing."
  ([EVP_PKEY-ML-KEM](https://docs.openssl.org/3.5/man7/EVP_PKEY-ML-KEM/),
  [EVP_KEM-ML-KEM](https://docs.openssl.org/3.5/man7/EVP_KEM-ML-KEM/))
  The commands that worked in this session, on 3.6.5:
  `openssl genpkey -algorithm ML-KEM-768 -pkeyopt hexseed:<128 hex>` and
  `openssl pkeyutl -encap -pubin -keyform DER -inkey <SPKI> -pkeyopt hexikme:<64 hex> -out ct -secret ss`.
  The encapsulation key must be wrapped in a SubjectPublicKeyInfo header first.
  Availability: Debian 13 (trixie) has OpenSSL 3.5.x and Debian 12 has 3.0.x
  ([Debian sources](https://sources.debian.org/src/openssl/)); the Ubuntu 24.04 runner
  image has OpenSSL 3.0.13
  ([runner image readme](https://github.com/actions/runner-images/blob/main/images/ubuntu/Ubuntu2404-Readme.md));
  Arch has 3.6.5. Fedora and RHEL were not checked.
- **Go.** "The new crypto/mlkem package implements ML-KEM-768 and ML-KEM-1024"
  ([Go 1.24 notes](https://go.dev/doc/go1.24)). "Encapsulate768 implements derandomized
  ML-KEM-768 encapsulation (ML-KEM.Encaps_internal from FIPS 203) using the provided
  encapsulation key ek and 32 bytes of randomness. It must only be used for known-answer
  tests." ([crypto/mlkem/mlkemtest](https://pkg.go.dev/crypto/mlkem/mlkemtest), new in
  [Go 1.26](https://go.dev/doc/go1.26)) The repository has no Go today.
- **pq-crystals.** The `standard` branch's `ref/kem.h` declares both `_derand` functions.
  ([kem.h](https://github.com/pq-crystals/kyber/blob/standard/ref/kem.h),
  [LICENSE](https://github.com/pq-crystals/kyber/blob/standard/LICENSE)) mlkem-native, a
  maintained C90 descendant, exists and was pushed to on 2026-12-10; its API and licence
  were not read. ([mlkem-native](https://github.com/pq-code-package/mlkem-native))
- **pyca `cryptography`.** The ML-KEM classes are "Added in version 47.0.0" and
  `encapsulate()` returns "(shared_secret, ciphertext)" with no way to supply randomness,
  so it cannot produce a fixed reply and is out.
  ([ML-KEM page](https://cryptography.io/en/latest/hazmat/primitives/asymmetric/mlkem/))
  Which backends support it was not checked.
- **Other PyPI names.** `mlkem` 0.2.0 (classifier "Programming Language :: C"), `pqcrypto`
  1.0.0, `liboqs-python` 0.16.0.2, `quantcrypt` 1.0.1 and `fips203` 0.5.0 (bindings to the
  Rust `fips203` crate) are all wrappers over compiled code, from their PyPI metadata.
  None was examined further. A Rust-backed one would also weaken the "no shared code"
  claim if the link crate ever chose that Rust crate.
- **A second Rust crate as the reference** (for example `libcrux-ml-kem` or `fips203`) was
  not surveyed. It would not help the Noise half, which still needs a second
  implementation.

## The official ML-KEM known-answer material

### NIST ACVP vectors (the authority for final FIPS 203)

- Where: `usnistgov/ACVP-Server`, `gen-val/json-files/ML-KEM-keyGen-FIPS203` and
  `ML-KEM-encapDecap-FIPS203`. Each directory has `prompt.json` (inputs),
  `expectedResults.json` (answers) and `internalProjection.json` (both together, the file
  to use). A third directory, `ML-KEM-encapDecap-FIPS203-tr1`, was not examined.
  ([json-files at the commit read](https://github.com/usnistgov/ACVP-Server/tree/c719d09ba78c58c8a2083f0967c23fafb2e088bc/gen-val/json-files))
- Size: key generation `internalProjection.json` is 558,841 bytes and encapsulation and
  decapsulation is 1,466,549 bytes. Cut down to the ML-KEM-768 groups and re-serialised
  compactly they are about 184 KB and 479 KB.
- Format: JSON; `testGroups`, each with `parameterSet` and, in the second file,
  `function`; hex strings in upper case. The files changed twice in July 2026 (corrections
  to empty and over-long cases), so a copy should record its commit.
- Coverage for ML-KEM-768, as read from the files in this session:

  | File and group | Cases | Fields | Covers |
  |---|---|---|---|
  | keyGen, `AFT` | 25 | `d`, `z`, `ek`, `dk` | key generation from a seed |
  | encapDecap, `encapsulation` (`AFT`) | 25 | `ek`, `m`, `c`, `k` | encapsulation from given randomness |
  | encapDecap, `decapsulation` (`VAL`) | 10 | `dk`, `c`, `k`, `reason` | 5 valid; 5 "modified ciphertext", whose `k` is the implicit-rejection secret |
  | encapDecap, `encapsulationKeyCheck` | 10 | `ek`, `testPassed`, `reason` | 5 valid; 5 "noisy linear system values too large" (the modulus check) |
  | encapDecap, `decapsulationKeyCheck` | 10 | `dk`, `testPassed`, `reason` | 5 valid; 5 "modified H" (the hash check) |

  So all four things the ticket asks about are covered: a seed, given randomness, bad
  encapsulation keys and bad ciphertexts.
- Licence: the repository's API reports none and no `LICENSE.md` exists at the root; as
  a United States government work it is presumably public domain **[unverified]**.
- They are not on disk. `ml-kem` 0.3.7's `tests/README.md` says its tests use these two
  internal projection files, but the published crate does not contain them (its `tests/`
  directory has no JSON). That differs from `cacophony.txt`, which `snow` does ship.

### FIPS 203 intermediate values: draft only

NIST's example-files page now reads "All information was moved to the PQC Archive page",
and the archive says of `PQC-Intermediate-Values-nov2023.zip`: "the intermediate values
below were for the draft versions of ML-KEM and ML-DSA. Please use the correct test
vectors for the final versions. The Cryptographic Algorithm Validation Program (CAVP)
provides full test vectors for ML-KEM and ML-DSA on their GitHub page".
([PQC Archive](https://csrc.nist.gov/Projects/post-quantum-cryptography/pqc-archive))
NIST's general
[example values page](https://csrc.nist.gov/projects/cryptographic-standards-and-guidelines/example-values)
has no ML-KEM entry, and the [FIPS 203 page](https://csrc.nist.gov/pubs/fips/203/final)
links only the PDF and a spreadsheet of potential updates. No intermediate values for
final FIPS 203 were found from NIST.

### Other vector sets

- **C2SP CCTV ML-KEM** (CC0): intermediate values for every step, bad encapsulation keys,
  "unlucky" sampling cases, `strcmp` cases and an "accumulated" procedure that hashes
  10,000 or 1,000,000 derived tests into one 32-byte value. Its last change was
  2024-01-30, before the final standard, and its text says it targets the draft.
  ([README](https://github.com/C2SP/CCTV/blob/b88c4b206254ac543df240097e0f1fcc6a664821/ML-KEM/README.md))
  The accumulated procedure is still useful with a final-standard hash: `ml-kem` 0.3.7's
  `tests/accumulated.rs` records "CCTV's published hashes target the FIPS 203 draft ... so
  these values are for final FIPS 203, computed with libcrux-ml-kem 0.0.11", and gives
  `f959d18d3d1180121433bf0e05f11e7908cf9d03edc150b2b07cb90bef5bc1c1` for 10,000 ML-KEM-768
  tests. The appendix script produced the same value (run in this session, 2 minutes 15
  seconds), where CCTV's page still lists `f7db260e...`.
- **Wycheproof** (Apache-2.0), `testvectors_v1/`: `mlkem_768_keygen_seed_test.json` (100
  cases), `mlkem_768_encaps_test.json` (265, of which 132 invalid keys or inputs),
  `mlkem_768_test.json` (201 decapsulation cases from a seed, 40 invalid) and
  `mlkem_768_semi_expanded_decaps_test.json` (9). The first three are 0.75 to 1 MB each.
  ([wycheproof](https://github.com/C2SP/wycheproof/tree/c0cfeee0654850a5f407628a00381e6e685227cd/testvectors_v1))
  The appendix script agreed with every valid case in the first three files and rejected
  every invalid one (run in this session). `ml-kem` 0.3.7 runs Wycheproof in its own
  tests, from a path outside the published crate.

## Experiments in this session

All under a scratch directory, with downloaded files kept apart and read by `python3 -I`.

1. **A from-the-standard ML-KEM-768 in Python** (appendix A, 116 lines, `hashlib` only):
   passes all 25 key generation, 25 encapsulation, 10 decapsulation, 10 encapsulation-key
   and 10 decapsulation-key ACVP cases for ML-KEM-768, in 0.2 seconds; agrees with
   Wycheproof as above; reproduces the final-standard accumulated hash.
2. **`kyber-py` 1.2.0** (wheel SHA-256
   `517f4c8f5009f5b4dfb8f4bfd0f6d631bf56e0cad3f709282e6450e5d8eda6aa`): passes the same
   80 ACVP cases through `_keygen_internal`, `_encaps_internal` and `decaps`, and
   `key_derive(seed)` equals `_keygen_internal(seed[:32], seed[32:])`.
3. **OpenSSL 3.6.5 command line**: key generation from the first ACVP ML-KEM-768 seed
   gave the ACVP `ek`; encapsulation with `hexikme` on the first ACVP encapsulation case
   gave the ACVP `c` and `k`.
4. **The whole handshake** (appendix B, 32 lines on top of `noise_ik.py` and appendix A):
   a copy of the map's spike, changed only to print its bytes, ran `snow` 0.10.0 with
   `ml-kem` 0.3.7 under the name `Noise_IKhfs_25519+MLKEM768_ChaChaPoly_SHA256`, prologue
   `opening`, statics `01`×32 and `02`×32, ephemerals `03`×32 and `04`×32, key seed
   `00` to `3f`, encapsulation randomness `06`×32, empty payloads. The Python script produced
   the same 1296-byte initiation, 1152-byte reply, handshake hash
   (`7c0ed4877498e921d1606140e8d6f6a418150d59ef735b5f66916b019ada179a`) and first
   20-byte transport message. The climon2 workspace was not built or tested.

## What option A would need decided

- Where the ACVP check gets its file. The choices are an argument naming a downloaded
  `internalProjection.json` (as `cacophony.txt` is an argument today, but with no copy on
  disk to point at), a vendored ML-KEM-768 subset beside the script (about 660 KB for all
  80 cases, far less for a handful), or a few cases written into the script as literals
  (one key generation case alone is 7.3 KB of hex).
- Whether the hybrid reference extends `noise_ik.py` or replaces it. The plain `IK` run
  against cacophony is the only link from the script's Noise code to a published vector,
  so the plain pattern is worth keeping in the script even if the crate stops speaking it.
- Whether the Rust side also runs ACVP against `ml-kem`, so the crate is anchored to NIST
  directly and not only through the frozen vector. That belongs to the ticket choosing
  the ML-KEM implementation.

## Appendix A: the ML-KEM-768 script used in the experiments

Throwaway code from this session, kept so the measurements can be repeated. `keygen`,
`encaps` and `decaps` are FIPS 203's `ML-KEM.KeyGen_internal`, `Encaps_internal` and
`Decaps_internal`.

```python
"""ML-KEM-768 (FIPS 203) over Python integers and hashlib, written from the standard."""
import hashlib

Q, K, DU, DV = 3329, 3, 10, 4

def brv(i): return int(format(i, '07b')[::-1], 2)
ZETA = [pow(17, brv(i), Q) for i in range(128)]
GAMMA = [pow(17, 2 * brv(i) + 1, Q) for i in range(128)]

def ntt(f):
    f = f[:]; i = 1; n = 128
    while n >= 2:
        for start in range(0, 256, 2 * n):
            z = ZETA[i]; i += 1
            for j in range(start, start + n):
                t = z * f[j + n] % Q; f[j + n] = (f[j] - t) % Q; f[j] = (f[j] + t) % Q
        n //= 2
    return f

def intt(f):
    f = f[:]; i = 127; n = 2
    while n <= 128:
        for start in range(0, 256, 2 * n):
            z = ZETA[i]; i -= 1
            for j in range(start, start + n):
                t = f[j]; f[j] = (t + f[j + n]) % Q; f[j + n] = z * (f[j + n] - t) % Q
        n *= 2
    return [x * 3303 % Q for x in f]

def mul(a, b):
    c = [0] * 256
    for i in range(128):
        a0, a1, b0, b1 = a[2*i], a[2*i+1], b[2*i], b[2*i+1]
        c[2*i] = (a0 * b0 + a1 * b1 * GAMMA[i]) % Q; c[2*i+1] = (a0 * b1 + a1 * b0) % Q
    return c

def add(a, b): return [(x + y) % Q for x, y in zip(a, b)]
def sub(a, b): return [(x - y) % Q for x, y in zip(a, b)]
def dot(a, b):
    acc = [0] * 256
    for x, y in zip(a, b): acc = add(acc, mul(x, y))
    return acc

def sample_ntt(seed):
    out = []; n = 840
    while True:
        b = hashlib.shake_128(seed).digest(n); out = []
        for i in range(0, n, 3):
            d1 = b[i] + 256 * (b[i+1] % 16); d2 = b[i+1] // 16 + 16 * b[i+2]
            if d1 < Q: out.append(d1)
            if d2 < Q: out.append(d2)
        if len(out) >= 256: return out[:256]
        n *= 2

def cbd(seed, nonce, eta=2):
    b = int.from_bytes(hashlib.shake_256(seed + bytes([nonce])).digest(64 * eta), 'little')
    bit = lambda i: (b >> i) & 1
    return [(sum(bit(2*i*eta + j) for j in range(eta)) - sum(bit(2*i*eta + eta + j) for j in range(eta))) % Q
            for i in range(256)]

def encode(f, d): return sum(x << (d * i) for i, x in enumerate(f)).to_bytes(32 * d, 'little')
def decode(b, d):
    v = int.from_bytes(b, 'little'); m = (1 << d) - 1
    return [((v >> (d * i)) & m) % (Q if d == 12 else 1 << d) for i in range(256)]
def compress(f, d): return [((x << d) * 2 + Q) // (2 * Q) % (1 << d) for x in f]
def decompress(f, d): return [(y * Q + (1 << (d - 1))) >> d for y in f]

def matrix(rho): return [[sample_ntt(rho + bytes([j, i])) for j in range(K)] for i in range(K)]

def pke_keygen(d):
    g = hashlib.sha3_512(d + bytes([K])).digest(); rho, sigma = g[:32], g[32:]
    a = matrix(rho)
    s = [ntt(cbd(sigma, n)) for n in range(K)]
    e = [ntt(cbd(sigma, K + n)) for n in range(K)]
    t = [add(dot(a[i], s), e[i]) for i in range(K)]
    return b''.join(encode(x, 12) for x in t) + rho, b''.join(encode(x, 12) for x in s)

def pke_encrypt(ek, m, r):
    t = [decode(ek[384*i:384*(i+1)], 12) for i in range(K)]; a = matrix(ek[384*K:])
    y = [ntt(cbd(r, n)) for n in range(K)]
    e1 = [cbd(r, K + n) for n in range(K)]; e2 = cbd(r, 2 * K)
    u = [add(intt(dot([a[j][i] for j in range(K)], y)), e1[i]) for i in range(K)]
    v = add(add(intt(dot(t, y)), e2), decompress(decode(m, 1), 1))
    return b''.join(encode(compress(x, DU), DU) for x in u) + encode(compress(v, DV), DV)

def pke_decrypt(dk, c):
    u = [decompress(decode(c[32*DU*i:32*DU*(i+1)], DU), DU) for i in range(K)]
    v = decompress(decode(c[32*DU*K:], DV), DV)
    s = [decode(dk[384*i:384*(i+1)], 12) for i in range(K)]
    return encode(compress(sub(v, intt(dot(s, [ntt(x) for x in u]))), 1), 1)

def keygen(d, z):
    """ML-KEM.KeyGen_internal(d, z): the encapsulation key and the decapsulation key."""
    ek, dk = pke_keygen(d)
    return ek, dk + ek + hashlib.sha3_256(ek).digest() + z

def ek_ok(ek):
    return len(ek) == 384 * K + 32 and b''.join(
        encode(decode(ek[384*i:384*(i+1)], 12), 12) for i in range(K)) == ek[:384*K]

def dk_ok(dk):
    return len(dk) == 768 * K + 96 and hashlib.sha3_256(dk[384*K:768*K+32]).digest() == dk[768*K+32:768*K+64]

def encaps(ek, m):
    """ML-KEM.Encaps_internal(ek, m): the shared secret and the ciphertext."""
    g = hashlib.sha3_512(m + hashlib.sha3_256(ek).digest()).digest()
    return g[:32], pke_encrypt(ek, m, g[32:])

def decaps(dk, c):
    """ML-KEM.Decaps_internal(dk, c), with implicit rejection."""
    ek = dk[384*K:768*K+32]; h = dk[768*K+32:768*K+64]; z = dk[768*K+64:]
    m = pke_decrypt(dk[:384*K], c)
    g = hashlib.sha3_512(m + h).digest()
    if pke_encrypt(ek, m, g[32:]) != c:
        return hashlib.shake_256(z + c).digest(32)
    return g[:32]
```

## Appendix B: the `IKhfs` driver used in the experiments

It loads the repository's `noise_ik.py` for X25519, the AEAD and the symmetric state, and
appendix A for the KEM. Its second argument is a file of `M1`, `M2`, `H` and `T1` hex
lines printed by the Rust side.

```python
"""IKhfs (Noise rev 34 + hfs rev 1, token order as snow 0.10.0 applies it) with ML-KEM-768,
on the repository's noise_ik.py primitives (path in argv[1]) and the from-the-standard mlkem768.py."""
import importlib.util, os, sys
def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path); m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m); return m
n = load('noise_ik', sys.argv[1]); kem = load('mlkem768', os.path.join(os.path.dirname(os.path.abspath(__file__)), 'mlkem768.py'))
NAME = b'Noise_IKhfs_25519+MLKEM768_ChaChaPoly_SHA256'

def ikhfs(prologue, i_s, i_e, r_s, r_e, seed, coins, payloads):
    ini = n.Sym(NAME, prologue); res = n.Sym(NAME, prologue); rs_pub = n.pub(r_s)
    for st in (ini, res): st.mix_hash(rs_pub)
    ek, dk = kem.keygen(seed[:32], seed[32:])
    # -> e, es, e1, s, ss
    e_pub = n.pub(i_e); m1 = e_pub; ini.mix_hash(e_pub); ini.mix_key(n.x25519(i_e, rs_pub))
    m1 += ini.enc(ek); m1 += ini.enc(n.pub(i_s)); ini.mix_key(n.x25519(i_s, rs_pub)); m1 += ini.enc(payloads[0])
    res.mix_hash(e_pub); res.mix_key(n.x25519(r_s, e_pub)); res.enc(ek); res.enc(n.pub(i_s))
    res.mix_key(n.x25519(r_s, n.pub(i_s))); res.enc(payloads[0])
    # <- e, ee, ekem1, se
    re_pub = n.pub(r_e); m2 = re_pub; res.mix_hash(re_pub); res.mix_key(n.x25519(r_e, e_pub))
    secret, ct = kem.encaps(ek, coins); m2 += res.enc(ct); res.mix_key(secret)
    res.mix_key(n.x25519(r_e, n.pub(i_s))); m2 += res.enc(payloads[1])
    ini.mix_hash(re_pub); ini.mix_key(n.x25519(i_e, re_pub)); ini.enc(ct); ini.mix_key(kem.decaps(dk, ct))
    ini.mix_key(n.x25519(i_s, re_pub)); ini.enc(payloads[1])
    assert ini.h == res.h
    k1, _ = ini.split()
    return m1, m2, ini.h, n.aead(k1, 0, b'', b'unit')

m1, m2, h, t1 = ikhfs(b'opening', bytes([1]) * 32, bytes([3]) * 32, bytes([2]) * 32, bytes([4]) * 32,
                      bytes(range(64)), bytes([6]) * 32, [b'', b''])
got = {'M1': m1.hex(), 'M2': m2.hex(), 'H': h.hex(), 'T1': t1.hex()}
want = dict(l.split() for l in open(sys.argv[2]) if l.split()[0] in got)
for k in got: print(k, len(got[k]) // 2, 'bytes', 'MATCH' if got[k] == want[k] else 'DIFFER')
```
