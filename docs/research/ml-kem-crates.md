# ML-KEM crates: which Rust implementation is fit to pin in the link crate

Research for [Which Rust ML-KEM crate is fit to pin in the link crate?](https://github.com/jackgeek/climon2/issues/888),
a child of the map in [issue 886](https://github.com/jackgeek/climon2/issues/886).

Surveyed 2026-12-11 with Rust 1.96.0 on x86_64 Linux.

## Answer

A Rust crate is fit. No C library is needed.

**Pin `ml-kem = { version = "=0.3.7", default-features = false, features = ["zeroize"] }`**
(RustCrypto, <https://github.com/RustCrypto/KEMs>). It is the only direct dependency to add to
`LINK_ALLOWLIST`. The `hazmat` feature the spike used is not needed.

Ranked:

1. **`ml-kem` 0.3.7** (RustCrypto). Pure safe Rust, FIPS 203 final, key generation from a
   seed and encapsulation from the caller's generator are both supported interfaces, the
   encapsulation key check is built into the key type, and most of its dependency tree is
   already under the link crate. Never audited.
2. **`libcrux-ml-kem` 0.0.13** (CE Labs, formerly Cryspen). The only candidate with
   machine-checked proofs and an interface that takes the random bytes as arguments by
   design. Runner-up because it declares itself pre-release, the proofs are partial (none
   for the NEON code an Apple Silicon build runs), it uses `unsafe` SIMD, and it adds `libc`
   and `rand` to the tree.
3. **`fips203` 0.5.0** (IntegrityChain). Pure safe Rust with no allocation and the fewest new
   crates, but one maintainer, a second `rand_core` (0.6) in the tree, and a decapsulation
   rounding fault that stood in the released 0.4.x line until October 2026.

Every other crate found is rejected: see [Searched and rejected](#searched-and-rejected).
If a C library were ever wanted, `mlkem-native` comes closest; see
[C-backed crates](#c-backed-crates-for-comparison).

The three ranked crates were run side by side in this session on one seed and one
encapsulation value, together with `ml-kem` 0.3.4. All four gave the same encapsulation key,
ciphertext, shared secret and implicit-rejection secret, byte for byte
([Cross-check](#cross-check-between-implementations)).

### Facts later tickets depend on

- **No `hazmat` feature.** `EncapsulationKey::encapsulate_with_rng(&mut rng)` is the
  supported interface, and it draws exactly 32 bytes through one `fill_bytes` call and
  passes them to `encapsulate_deterministic`. A generator that hands out the caller's 32
  bytes gives the same ciphertext and secret as the hazmat call. Confirmed by running it
  ([Probe](#probe-of-ml-kem-037)). The generator trait is `rand_core` 0.10, which the link
  crate already pins at `=0.10.1`.
- **`hazmat` changes documentation only.** `encapsulate_deterministic` is a plain `pub fn`
  with `#[cfg_attr(not(feature = "hazmat"), doc(hidden))]`. It compiles and is callable with
  the feature off. The crate documents it as "useful for testing against known vectors".
- **Key generation from a seed is the preferred form.** `DecapsulationKey768::from_seed(seed)`
  takes the 64-byte `d || z` seed, is not behind a feature, and the expanded key form is
  deprecated in its favour. `generate_from_rng` draws the same 64 bytes (two 32-byte fills)
  and gives the same key.
- **Encapsulation key check.** `EncapsulationKey768::new(&bytes)` performs the FIPS 203 §7.2
  modulus check and returns `Err(InvalidKey)`. The length check is the array type. There is
  no way to build an `EncapsulationKey` from bytes that skips it.
- **Bad ciphertext.** `decapsulate` cannot fail: a ciphertext of the right length that does
  not decrypt gives the implicit-rejection secret `J(z || c)`, selected in constant time.
  `decapsulate_slice` returns `Err` only for a wrong length. The handshake therefore learns
  of a bad ciphertext from the Noise authentication tag, never from the KEM.
- **Sizes, ML-KEM-768.** Encapsulation key 1184 bytes, ciphertext 1088, shared secret 32,
  key seed 64, encapsulation randomness 32.
- **Never audited.** The crate's README says so. This is the same standing as `snow` and the
  pairing crates, which the link crate's README already records as accepted risks.
- **The pin holds only `ml-kem` itself.** Its own requirements are caret ranges, so the exact
  versions of `module-lattice`, `kem`, `sha3`, `shake`, `keccak` and the rest are held by the
  workspace `Cargo.lock`, as for today's pins.
- **New crates in the link crate's tree: nine.** `ml-kem`, `kem`, `module-lattice`,
  `num-traits`, `autocfg` (a build dependency of `num-traits`), `sha3`, `keccak`,
  `sponge-cursor`, `shake`. The other ten it needs are already there.
- **The crate is being rewritten for speed now.** 0.3.5, 0.3.6 and 0.3.7 were all published
  on 2026-12-08 and 2026-12-09, and AVX2 and NEON backends were merged to the main branch on
  2026-12-10, after 0.3.7. The next release will not be the safe, intrinsic-free code read
  here. Each upgrade of the pin needs a fresh read.

## How to read this note

- Every claim carries a source. Sources are the published crate tarballs from
  `static.crates.io`, the crates.io API and sparse index, the projects' GitHub repositories
  read through the GitHub API, and the RustSec advisory database
  (<https://github.com/rustsec/advisory-db>).
- "Ran" means a throwaway project outside the repository built and executed the call in
  this session. "Read" means the source was read and not run.
- **[unverified]** marks a claim from memory or one that could not be confirmed from a
  primary source in this session.
- Limits of this session:
  - No candidate's own test suite was run. Statements about known-answer vectors describe
    the test files each project ships or holds in its repository.
  - No constant-time measurement was made. Constant-time statements are each project's own.
  - No bare-metal target is installed, so `no_std` builds were not made. `no_std` is reported
    from the `#![no_std]` attribute in the source.
  - The workspace was not built with the new dependency. The count of new crates comes from
    comparing `cargo tree` of a throwaway project against `cargo tree -p climon2-link` on
    `origin/main`.
  - The three ranked crates and the named second-tier crates were read by hand. The long tail
    was classified from each crate's manifest, description and a mechanical scan of its
    tarball (build script, C and assembly files, `asm!`, `unsafe`, dependencies, licence,
    minimum Rust version). The scan is the evidence for the one-line reasons there.

## What the search covered

`cargo search` was run for `ml-kem`, `mlkem`, `kyber`, `fips203`, `post-quantum`, `kem`,
`pqc`, `key encapsulation`, `crystals-kyber`, `x-wing` and `hpke-pq`. The crates.io API was
then paged in full for the text searches `ml-kem` (912 results), `mlkem` (161), `kyber`
(182), `fips203` (23) and `kem` (1161), and for the keywords `ml-kem` (145), `mlkem`,
`kyber` (51), `fips203`, `fips-203`, `post-quantum` (846), `kem` (72), `pqc` (149), `pq`,
`quantum-safe`, `key-encapsulation` and `lattice` (143). That gave **1754 distinct crates**.

For each, the sparse index entry gave the dependencies of the latest version. 259 crates
name ML-KEM, Kyber, FIPS 203 or X-Wing in their name or description. Of those, 171 depend on
another crate in the set, which makes them wrappers or applications: 59 on `ml-kem`, 13 on
`aws-lc-rs`, 11 on `libcrux-ml-kem`, 16 on the `pqcrypto` family, 8 on `oqs`. The other 88
have no such dependency. Those 88, the wrappers without a mainstream provider beneath them,
and the crates the ticket names were downloaded and scanned: 143 tarballs in all.

Listings checked: the RustCrypto KEMs index (<https://github.com/RustCrypto/KEMs>) lists
`ml-kem` and `x-wing`; `awesome-cryptography-rust`
(<https://github.com/rust-cc/awesome-cryptography-rust>) lists only `crypto-pq` for ML-KEM.
Neither turned up a crate the crates.io search had missed.

## Comparison

| | `ml-kem` 0.3.7 | `libcrux-ml-kem` 0.0.13 | `fips203` 0.5.0 |
|---|---|---|---|
| Published | 2026-12-09 | 2026-12-09 | 2026-10-23 |
| Downloads (all time) | 22.1 million | 5.8 million | 1.1 million |
| Licence | Apache-2.0 OR MIT | Apache-2.0 | MIT OR Apache-2.0 |
| Minimum Rust | 1.87 | 1.88 | 1.85 |
| Foreign code | none | none | none |
| Build script | none (one in `num-traits`, a compiler probe) | yes, sets SIMD `cfg` from the target; same in two dependencies | none |
| `unsafe` | none in `ml-kem` or `module-lattice` | 65 uses, AVX2 and NEON intrinsics | none (`deny(unsafe_code)`) |
| `no_std` | yes; `alloc` optional | yes with `std` off | yes; no `alloc` |
| Own randomness | none unless `getrandom` feature | none unless `rand` feature | none unless `default-rng` feature |
| FIPS 203 final | yes, since 0.2.0 (2024-08-16) | yes | yes, since 0.4.0 (2024-09-12) |
| Vectors | NIST ACVP (repository only), Wycheproof, accumulated | NIST ACVP, Wycheproof, NIST KATs (repository only) | NIST ACVP, Wycheproof, C2SP CCTV, accumulated |
| Audit | none; README says so | none found; partial F\* proofs | none found; OSS-Fuzz, `dudect` |
| RustSec, the crate | none | none | none |
| RustSec, its dependencies | `cmov`, `ctutils`, `keccak` (all fixed in the versions resolved) | `libcrux-sha3` ×3, `libcrux-intrinsics`, `libcrux-secrets` (all fixed in the versions resolved) | none |
| Key from seed | `DecapsulationKey768::from_seed`, supported | `mlkem768::generate_key_pair([u8; 64])`, the main interface | `KG::keygen_from_seed(d, z)`, supported |
| Encapsulation from caller's bytes | `encapsulate_with_rng` supported; `encapsulate_deterministic` hidden | `mlkem768::encapsulate(pk, [u8; 32])`, the main interface | `try_encaps_with_rng` supported; `encaps_from_seed` "for testing only" |
| Generator trait | `rand_core` 0.10 (in tree) | none needed | `rand_core` 0.6 (not in tree) |
| Encapsulation key check | in `EncapsulationKey::new`, cannot be skipped | separate `validate_public_key`; `encapsulate` does not call it | in `EncapsKey::try_from_bytes`, cannot be skipped |
| Bad ciphertext | implicit rejection, infallible | implicit rejection, infallible | implicit rejection, returns `Ok` |
| New crates in the link tree | 9 | 8 | 4 |
| Maintainers | RustCrypto KEMs team; one person has 237 of the commits | CE Labs team; six people with 350+ commits each | one person, volunteers |

Sources for the table are in the per-crate sections.

## `ml-kem` 0.3.7

Source read: the published tarball,
<https://static.crates.io/crates/ml-kem/ml-kem-0.3.7.crate>. Repository:
<https://github.com/RustCrypto/KEMs/tree/master/ml-kem>.

### Pure Rust and randomness

- `Cargo.toml` sets `build = false`. The tarball holds no C, assembly or `asm!`, and neither
  `ml-kem` 0.3.7 nor `module-lattice` 0.2.6 contains the word `unsafe`.
- `src/lib.rs` starts `#![no_std]`. Features: `alloc` (default), `getrandom`, `hazmat`,
  `pem`, `pkcs8`, `zeroize`. With `default-features = false` the only source of randomness
  is a generator the caller passes in. `getrandom` is not a dependency unless the
  `getrandom` feature of `kem` is turned on.
- `alloc` only affects speed and stack use: it caches the expanded public matrix (4.5 KiB
  for ML-KEM-768) and boxes large values (changelog, 0.3.5 and 0.3.2).
- In its dependency tree, `cmov` 0.5.4 uses `asm!` for constant-time moves on x86, x86_64
  and aarch64, and `keccak` 0.2.3, `hybrid-array` and `sponge-cursor` use `unsafe`. `cmov`
  and `hybrid-array` are already under the link crate. `num-traits` has a build script that
  probes the compiler through `autocfg`; it compiles nothing foreign.
- Ran: `cargo build` on x86_64 Linux and `cargo check` for `aarch64-apple-darwin` and
  `x86_64-pc-windows-msvc`, all with `default-features = false`, all clean on Rust 1.96.0.
  `features = ["zeroize"]` also builds and adds no crate.

### Standard and vectors

- README: "as described in FIPS 203 (final)". Changelog 0.2.0 (2024-08-16): "Update to FIPS
  203 final".
- `tests/README.md` says the tests use the NIST ACVP "internal projection" files
  `key-gen.json` and `encap-decap.json` from `usnistgov/ACVP-Server` commit `65370b8`. Those
  two tests and their JSON are excluded from the published crate (`exclude` in
  `Cargo.toml`) and are present in the repository
  (<https://github.com/RustCrypto/KEMs/tree/master/ml-kem/tests>).
- The published crate ships `tests/wycheproof.rs` (Wycheproof vectors) and
  `tests/accumulated.rs` (the C2SP CCTV accumulated procedure, with expected hashes "computed
  with libcrux-ml-kem 0.0.11").

### Audits, advisories, constant time

- README: "The implementation contained in this crate has never been independently
  audited! USE AT YOUR OWN RISK!" One third-party crate, `mlkem-rs`, calls `ml-kem` "the
  audited rustcrypto reference". That contradicts the crate's own README.
- RustSec has no advisory for `ml-kem`, `module-lattice` or `kem`, and GitHub lists no
  advisory for the `ml-kem` package.
- The changelog records security fixes that have no advisory: 0.1.1 (2024-06-04) "Fix
  potential Kyberslash attack"; 0.3.3 (2026-10-17) "Eliminate secret-dependent CBD table
  lookups"; 0.3.4 (2026-10-31) hardened reduction, equality and zeroization; 0.3.5
  (2026-12-08) operand-dependent timing in `Compress_d` on Arm Cortex-M3; 0.3.7 timing of
  the software multiply on plain RV32I. The last two concern targets climon2 does not build
  for.
- Constant time is by construction, through `ctutils` and `cmov`, and the repository's CI
  runs a constant-time check for Cortex-M3
  (<https://github.com/RustCrypto/KEMs/blob/master/.github/workflows/ml-kem.yml>). The crate
  makes no general constant-time claim. Issue
  [25](https://github.com/RustCrypto/KEMs/issues/25), "Evaluate whether compilation
  introduces a secret-dependent branch", has been open since 2024-06-03.
- Dependency advisories, all fixed in the versions resolved today: `cmov`
  RUSTSEC-2026-0003 (fixed 0.4.4; resolved 0.5.4), `ctutils` RUSTSEC-2026-0385 (fixed
  0.4.4; the workspace lock has 0.4.8), `keccak` RUSTSEC-2026-0012 (an opt-in assembly
  backend; fixed 0.1.6; resolved 0.2.3).
- Issue [389](https://github.com/RustCrypto/KEMs/issues/389) (open) concerns the deprecated
  expanded-key import accepting non-canonical encodings. The seed form does not go through
  that code.

### Interfaces the handshake needs

Read in `src/decapsulation_key.rs`, `src/encapsulation_key.rs`, `src/pke.rs` and
`kem-0.3.0/src/lib.rs`, and run in the [probe](#probe-of-ml-kem-037).

- `DecapsulationKey::from_seed(seed: Seed) -> Self`, public, no feature. The changelog for
  0.3.0 (2026-04-28) adds it, and the doc comment on the expanded form says "use
  `DecapsulationKey::from_seed` instead".
- `Encapsulate::encapsulate_with_rng<R: CryptoRng + ?Sized>(&self, rng: &mut R)`. Its body
  is `let m = B32::generate_from_rng(rng); self.encapsulate_deterministic(&m)`.
- `EncapsulationKey::encapsulate_deterministic(&self, m: &B32)`, public, hidden from the
  documentation without `hazmat`. The README describes `hazmat` as: "Enables
  `EncapsulationKey::encapsulate_deterministic`. Useful for testing purposes. Do NOT enable
  unless you know what you are doing."
- `EncapsulationKey::new(&Key<Self>) -> Result<Self, InvalidKey>` re-encodes the decoded
  coefficients and compares, which is the §7.2 modulus check, and quotes the standard's
  "shall not be run with an encapsulation key that has not been checked" in its comment.
  Changelog 0.3.0: "Validate encryption/encapsulation keys".
- `Decapsulate::decapsulate(&self, ct) -> SharedKey` re-encrypts and selects between the
  real and the rejection secret with `ct_select`. `decapsulate_slice(&[u8])` returns
  `Err(TryFromSliceError)` for a wrong length.
- With `zeroize`, `DecapsulationKey` wipes the decryption key, `d` and `z` on drop.

### Probe of `ml-kem` 0.3.7

A throwaway program built with `default-features = false` and no `hazmat`, with a generator
that hands out a fixed buffer and counts what is asked of it:

```
encapsulate_with_rng drew 32 bytes, 0 word calls; ct 1088 bytes, ss 32 bytes
encapsulate_with_rng == encapsulate_deterministic on the same 32 bytes
tampered ciphertext: a different, repeatable 32-byte secret, no error
short ciphertext: decapsulate_slice returns Err
encapsulation key with a coefficient of 4095: rejected by EncapsulationKey768::new
generate_from_rng drew 64 bytes and equals from_seed on the same 64 bytes
```

### Maintenance

- Owners on crates.io: one user and the `rustcrypto:kems` team. Contributors to the
  repository: one with 237 commits, then 31 (a bot), 9, 8, 6 and 5.
- 27 versions since 2023-08-24. Stable releases: 0.1.1 (2024-06-04), 0.2.0 (2024-08-16),
  0.2.1, 0.2.2 (2026-01-24), 0.2.3, 0.3.0 (2026-04-28), 0.3.2 (2026-05-10), 0.3.3
  (2026-10-17), 0.3.4 (2026-10-31), 0.3.5 and 0.3.6 (2026-12-08), 0.3.7 (2026-12-09 on
  crates.io; the changelog says 2026-12-08). 0.1.0 and two earlier versions are yanked.
- README: "MSRV increases are not considered breaking changes and can happen in patch
  releases." 0.3.4 raised it from 1.85 to 1.87.
- 0.3.5 replaced the arithmetic with 16-bit NTT kernels, and 0.3.6 the same day fixed a
  ciphertext encoding it had broken for custom parameter sets (not ML-KEM-768). Commits on
  the main branch after 0.3.7 add AVX2 and NEON NTT backends and parallel Keccak sampling
  (<https://github.com/RustCrypto/KEMs/commits/master/ml-kem>, 2026-12-09 to 2026-12-11).
- 0.3.4 passes the same cross-check and uses the same interfaces. It is the fallback if a
  release with more than three days of use is wanted. It lacks only the Cortex-M3 and RV32I
  fixes and the 0.3.5 speed-up.

### Dependency tree

`cargo tree -e normal,build` for `ml-kem = { version = "=0.3.7", default-features = false }`:

```
ml-kem 0.3.7
├── hybrid-array 0.4.16 ── ctutils 0.4.9 ── cmov 0.5.4;  typenum 1.20.1
├── kem 0.3.0 ── crypto-common 0.2.2;  rand_core 0.10.1
├── module-lattice 0.2.6 ── ctutils;  hybrid-array;  num-traits 0.2.19 ── [build] autocfg 1.5.1
├── rand_core 0.10.1
├── sha3 0.12.0 ── digest 0.11.3;  keccak 0.2.3 ── cfg-if, cpufeatures 0.3.2;  sponge-cursor 0.1.0
└── shake 0.1.0 ── digest;  keccak;  sponge-cursor
```

Already under `climon2-link` on `origin/main`: `hybrid-array`, `ctutils`, `cmov`, `typenum`,
`crypto-common` 0.2, `rand_core` 0.10.1, `digest` 0.11, `cfg-if`, `cpufeatures` 0.3,
`zeroize`. New: `ml-kem`, `kem`, `module-lattice`, `num-traits`, `autocfg`, `sha3`,
`keccak`, `sponge-cursor`, `shake`. All are Apache-2.0 OR MIT. The guard's allowlist checks
direct dependencies, so only `ml-kem` joins `LINK_ALLOWLIST`.

## `libcrux-ml-kem` 0.0.13

Source read: <https://static.crates.io/crates/libcrux-ml-kem/libcrux-ml-kem-0.0.13.crate>.
Repository: <https://github.com/celabshq/libcrux> (`cryspen/libcrux` redirects to it; the
crate's author field is "CE Labs").

- **Pure Rust.** No C or assembly files. `build.rs` only reads the target architecture and
  environment variables and emits `cfg` for SIMD; `libcrux-intrinsics` and `libcrux-sha3`
  have the same script. 65 uses of `unsafe`, in the AVX2 instantiation, the multiplexer and
  the NEON sampler. `libcrux-secrets` 0.0.9 uses `asm!`.
- **Randomness.** `default-features = false, features = ["mlkem768"]` builds with no
  generator: the `rand` feature is what adds the randomized interface. `rand` 0.10.5 is
  still in the tree, through `libcrux-traits`, with only `rand_core` beneath it.
- **Interface.** `mlkem768::generate_key_pair(randomness: [u8; 64])`,
  `mlkem768::encapsulate(&public_key, randomness: [u8; 32])` and
  `mlkem768::decapsulate(&private_key, &ciphertext)` are the main interface, not a test
  hook. The private key is the 2400-byte expanded form.
- **Key check.** `validate_public_key(&pk) -> bool` is a separate call. `encapsulate` does
  not make it, so a caller that forgets it breaks FIPS 203 §7.2. Ran: it returns `false` for
  a coefficient of 4095.
- **Bad ciphertext.** Implicit rejection, selected in constant time
  (`compare_ciphertexts_select_shared_secret_in_constant_time` in `src/ind_cca.rs`). Ran:
  same rejection secret as `ml-kem`.
- **Vectors.** The repository's `libcrux-ml-kem/tests` holds `acvp.rs`, `nistkats.rs` and
  `wycheproof.rs`. The published crate excludes `/tests`.
- **Verification.** README: the portable and AVX2 field arithmetic, NTT, serialization and
  generic high-level code are "formally verified using hax and F\*". The status file
  (<https://github.com/celabshq/libcrux/blob/main/libcrux-ml-kem/proofs/verification_status.md>)
  shows gaps: `ind_cpa` 0 of 21 functions, `sampling` 0 of 5, generic `serialize` correct
  for 2 of 20, and the NEON arithmetic, NTT, compression and serialization 0 throughout.
  The build script turns NEON on for every aarch64 target, which includes Apple Silicon.
- **Published criticism.** "Verification Theatre" (<https://eprint.iacr.org/2026/192>)
  reports thirteen faults in libcrux and hpke-rs that escaped verification, among them, in
  the ML-KEM specification and proofs, "a wrong decompression constant, a missing inverse
  NTT, and a false serialization proof". The fix,
  [pull request 1350](https://github.com/celabshq/libcrux/pull/1350) (merged 2026-03-10),
  states the changes "are purely in specs and in proofs, not in the executing Rust code".
- **Constant time.** README: "the implementation of constant time operations is
  best-effort, as there are no guarantees from the compiler", checked by inspecting the
  generated assembly, with an optional compile-time check of secret independence.
- **Advisories.** None for the crate. For its dependencies: `libcrux-intrinsics`
  RUSTSEC-2025-0133 (wrong results on some aarch64 builds, which gave wrong ML-KEM shared
  secrets; fixed 0.0.4), `libcrux-secrets` RUSTSEC-2026-0212 (constant-time select wrong on
  aarch64; fixed 0.0.6), `libcrux-sha3` RUSTSEC-2026-0074, -0207 and -0208 (each says it
  does not affect ML-KEM). All are fixed in the versions 0.0.13 pins.
- **Status.** Repository README: "libcrux is in pre-release (all of its crates are versioned
  < `0.1`). If you wish to use any of these crates in production, get in touch with the
  maintainers". No independent audit report was found in the repository. Whether one exists
  elsewhere is **[unverified]**.
- **Maintenance.** 30 versions since 2024-07-02; nine releases in 2026. Owned by one user
  and the `celabshq:crates` team. 0.0.13 pins its five libcrux dependencies with `=`.
- **Tree.** `libcrux-ml-kem`, `libcrux-intrinsics`, `libcrux-platform`, `libcrux-secrets`,
  `libcrux-sha3`, `libcrux-traits`, `libc` 0.2.191, `rand` 0.10.5, `rand_core` 0.10.1. Eight
  are new to the link crate. Licence Apache-2.0 only. Minimum Rust 1.88.

## `fips203` 0.5.0

Source read: <https://static.crates.io/crates/fips203/fips203-0.5.0.crate>. Repository:
<https://github.com/integritychain/fips203>.

- **Pure Rust.** No build script, no foreign code, `#![deny(unsafe_code)]`, `#![no_std]`,
  no allocation.
- **Randomness.** The default feature `default-rng` turns on `rand_core/getrandom`. With
  `default-features = false, features = ["ml-kem-768"]` it draws only from a passed-in
  generator.
- **Interface.** `KG::keygen_from_seed(d: [u8; 32], z: [u8; 32])` is supported (added in
  0.4.0). `try_encaps_with_rng(&mut rng)` is supported and uses `rand_core` **0.6**, a
  version the link crate does not have. `encaps_from_seed(&[u8; 32])` exists; the README
  says it "is for testing only".
- **Key check.** `EncapsKey::try_from_bytes` decodes every coefficient and fails on one
  outside `[0, q-1]`. Ran: it rejects a coefficient of 4095. `DecapsKey::try_from_bytes`
  makes the §7.3 hash check and also rejects secret coefficients of q or more.
- **Bad ciphertext.** Implicit rejection. Ran: same rejection secret as `ml-kem`.
- **Vectors.** README: NIST ACVP keyGen and encapDecap, Wycheproof, C2SP CCTV and Go's
  accumulated ML-KEM-768 test. The repository's `tests/nist_vectors` holds the three ACVP
  sets.
- **Constant time.** README: key generation, encapsulation and decapsulation "do not branch
  on secret data", apart from expanding the public matrix, "checked by source review, by
  cycle counts on the embedded target, and by the `dudect` measurements". Fuzzed in OSS-Fuzz.
- **Audit and advisories.** No audit found. No RustSec or GitHub advisory.
- **A fault in the last release line.** Changelog 0.5.0 (2026-10-23): "Decapsulation rounds
  Decompress to the nearest integer, as FIPS 203 eq. 4.8 requires. 0.4.x rounded up, so with
  a crafted key pair a correctly encapsulated ciphertext could decapsulate to the
  implicit-rejection key." 0.4.3 was the latest release from 2025-02-25 until then.
- **Maintenance.** One owner on crates.io. `SECURITY.md`: "maintained by a team of
  volunteers on a reasonable-effort basis". 14 versions; one release in 2026.
- **Tree.** New to the link crate: `fips203`, `rand_core` 0.6.4, `sha3` 0.10.9, `keccak`
  0.1.6. The rest (`digest` 0.10, `subtle`, `zeroize` and their dependencies) is already
  there.

## Cross-check between implementations

Each of four throwaway programs derived an ML-KEM-768 key from the seed `[7; 64]`,
encapsulated with `m = 00 01 … 1f`, and decapsulated the ciphertext with its first bit
flipped. Encapsulation key and ciphertext are shown as a 64-bit FNV-1a hash.

| Crate | Encapsulation key | Ciphertext | Shared secret | Rejection secret |
|---|---|---|---|---|
| `ml-kem` 0.3.7 | `eeeb344a55e61cac` | `4daaac309d6a50d1` | `75a179b7…041229b3` | `54be4855…fb028ac7` |
| `ml-kem` 0.3.4 | same | same | same | same |
| `libcrux-ml-kem` 0.0.13 | same | same | same | same |
| `fips203` 0.5.0 | same | same | same | same |

Full shared secret:
`75a179b7f03990ddbff0814aeab983a597db538edd9f89c1e8970821041229b3`. Full rejection secret:
`54be4855eeeedf80185fd998776d4992a012295add1b227f8fc3b78cfb028ac7`.

`libcrux-ml-kem` and `fips203` share no code with `ml-kem`, so either can serve as the
second implementation that reproduces the handshake's ML-KEM bytes, as a development
dependency of a test outside the link crate.

## C-backed crates, for comparison

None is needed. Recorded so the comparison is complete.

| Crate | Backed by | Seeded key generation | Encapsulation from caller's bytes | Notes |
|---|---|---|---|---|
| `aws-lc-rs` 1.19.0 | AWS-LC (C and assembly) | no | no | `DecapsulationKey::generate(alg)` and `EncapsulationKey::encapsulate()` take no randomness (`src/kem.rs`). RustSec advisories against `aws-lc-sys` in 2026. |
| `oqs` 0.11.0 | liboqs 0.13.0 (C) | `keypair_derand` | no | Last release 2025-05-01. The wrapper has no derandomized encapsulation. |
| `pqcrypto-mlkem` 0.1.1 | PQClean (C and assembly) | no | no | RUSTSEC-2026-0161: unmaintained, PQClean is being archived. RUSTSEC-2026-0585: makes neither FIPS 203 input check. |
| `pqcrypto-kyber` 0.8.1 | PQClean | no | no | Kyber round 3. RUSTSEC-2024-0381: replaced by `pqcrypto-mlkem`. |
| `rustls-post-quantum` 0.3.0-dev.2 | `aws-lc-rs` | — | — | TLS key exchange groups only. |
| `q-periapt-mlkem-native-sys` 0.2.1, `nexusq-native-backend` 0.1.0 | vendored `mlkem-native` (C and assembly, `cc`) | derandomized calls present in the source | derandomized calls present in the source | Small new projects; 558 and 102 downloads. |
| `kyberlib` with `fips` | `aws-lc-rs` | — | — | See the rejected list. |
| `pqc_kyber` with `avx2` | its own assembly (`cc`, `nasm-rs`) | — | — | See the rejected list. |
| `kyber-pqc-sys`, `kyber-rust`, `rivide`, `noqtis`, `knishio-kcore`, `oqs-safe` | their own or vendored C (`cc`) | — | — | Low use; `noqtis` and `knishio-kcore` are GPL. |
| `boring`, `openssl`, `wolfssl` | BoringSSL, OpenSSL, wolfSSL | — | — | ML-KEM interfaces not examined. **[unverified]** that each exposes ML-KEM. |

The C implementation that comes closest is **`mlkem-native`**
(<https://github.com/pq-code-package/mlkem-native>, v2.1.0, 2026-11-26). Its README states
that it is the default ML-KEM in liboqs since 0.13.0 and in AWS-LC since v1.50.0, that its C
code is proved memory- and type-safe with CBMC, and that all its AArch64 and x86_64 assembly
is proved functionally correct and constant-time in HOL Light. Its API has
`crypto_kem_keypair_derand` and `crypto_kem_enc_derand`. No mainstream Rust crate exposes
both: `aws-lc-rs` exposes neither and `oqs` only the first.

## Searched and rejected

One line each. "Scan" facts come from the tarball of the version named.

### Named in the ticket

- **`pqc-kem` 0.4.0** — a wrapper: it depends on `ml-kem` (and on `oqs` for its `hqc`
  feature) and adds `serde`, `serde_json`, `bs58`, `base64ct` and `thiserror`. README: "Not
  independently audited". Nothing the link crate needs that `ml-kem` lacks.
- **`kyberlib` 0.0.24** — its own pure-Rust ML-KEM with an optional `aws-lc-rs` backend
  (`fips` feature). 10,652 downloads, 17 versions, minimum Rust 1.89. Its README
  defers its hybrid and PKCS#8 crates "until the audit" and its `verified` feature is "a
  no-op today".
- **`pqc_kyber` 0.7.1** — Kyber round 3, not FIPS 203. Last release 2023-08-23.
  RUSTSEC-2023-0079 (KyberSlash, unpatched), RUSTSEC-2026-0289 (unmaintained),
  RUSTSEC-2026-0290 (the AVX2 backend skips implicit rejection, allowing key recovery).
- **`safe_pqc_kyber` 0.6.3** — fork of `pqc_kyber` with the KyberSlash fix. Still Kyber: its
  source never names FIPS 203. Last release 2024-06-20.

### Kyber round 3 or older, not FIPS 203

`pqc_kyber_kyberslash` 0.7.1, `pqc_kyber_edit` 0.7.2, `cosmian_kyber` 0.1.0, `pq-safe-kyber`
0.7.0 (all forks of `pqc_kyber`); `kyber` 0.1.1+deprecated ("use the `ml-kem` crate
instead"); `kyber-kem` 0.1.3 (also AGPL-3.0); `crystals-rs` 0.0.1 and `krystals` 0.0.1
(2022); `kyber-pke` 0.5.0 (wraps `pqc_kyber`); `pqcrypto-kyber-wasi` (2021).

### Not a KEM implementation

`kyber-rs` 0.1.0-alpha.9 (a port of the DEDIS `kyber` group-cryptography toolbox);
`hekate-pqc` (zero-knowledge circuit components, AGPL); `kybr`, `kyberswap` (clients for an
unrelated web service); `kybercheck` (a source scanner); `pq-oid`, `pq-key-encoder` (key
encodings); `wycheproof-ng-mlkem` (test vectors); `macula-keccak`, `latticegate-keccak`,
`latticegate-ct`, `latticegate-rng` (support crates); `hyde-tpm`, `majik-contact`,
`tidex6-registry`, `tidex6-verifier-v2`, `age-plugin-simplepq`, `anubis-rage`
(applications).

### Placeholders and empty crates

`ml-kem-rs` 0.1.2 ("Please use the crate fips203"), `mlkem` 0.0.1, `crystals` 0.0.0,
`quantz-ml-kem`, `pq-xwing-kem`, `pq-xwing-sig`, `pq-hpke`, `pq-ecies`, `pq-jwe`,
`vanargand-crypto`, `chimera-crypto-quantum`, `quantica` 0.0.0, `slain-mlkem` 0.0.0,
`mlkem-selkie` 0.0.0, `latrust-ml-kem` 0.1.0 ("experimental").

### Wrappers and forks of the three ranked crates

- Over `ml-kem` (59 crates in the listing): `x-wing` 0.1.1 (RustCrypto's X25519 plus
  ML-KEM-768 combiner; the map mixes the secret into Noise itself), `lupine-kem`,
  `confium-tc-ml-kem`, `kemvyra-kem`, `oxicrypto-pq`, `paraxiom-pqc` (GPL), `atep-core`,
  `kemeleon`, `cryptz-xwing`, the `reallyme-crypto-ml-kem-*` crates and the rest. Each adds
  code and dependencies and no assurance.
- Forks of `ml-kem` (same dependencies and interface names in the scan): `nexusq-ml-kem`
  4.2.0, `pqkeep-ml-kem` 0.3.4, `lib-q-ml-kem` 0.0.12. Each has under 1,000 downloads.
- Over `libcrux-ml-kem`: `libcrux-kem` 0.0.12 (adds X25519 and P-256), `crypt_guard` and
  `crypt_guard_core`, `rustls-provider-libcrux-pq`. Forks: `libcrux-ml-tkem` 0.0.3,
  `test-foo-bar-ml-kem` 0.0.9.
- Over `fips203`: `saorsa-pqc` 0.5.2 (27 dependencies, `std`), `cdk-rsx-crypto-mlkem`. Fork:
  `cdk-rsx-crypto-mlkem-portable` 0.5.0.

### Independent Rust implementations of FIPS 203

All are unaudited, and none approaches the use or review of the three ranked crates.
Downloads are all-time.

| Crate | Downloads | Reason |
|---|---|---|
| `graviola` 0.4.6 | 916,391 | Assembly throughout (152 `asm!`), aarch64 and x86_64 only with required CPU features, unconditional `getrandom` dependency, needs `std`, and its seeded calls `keygen_internal` and `encaps_internal` are `#[doc(hidden)]`. Not a fit for a crate that draws no randomness. |
| `ic-mlkem` 0.9.0 | 16,113 | AGPL-3.0-or-later; 19 `asm!`, 159 `unsafe`. |
| `rscrypto` 0.14.0 | 10,293 | Minimum Rust 1.100, above the repository's 1.96; 89 assembly files, 3,988 `unsafe`. |
| `macula-mlkem` 0.3.0 | 9,775 | Unconditional `getrandom` dependency; needs `std`; no seeded interface found by the scan. |
| `enc_rust` 0.3.1 | 8,022 | GPL-3.0-or-later; unconditional `getrandom` and `rand_chacha`. |
| `capy_kem` 0.1.9 | 5,998 | Last release 2024-07-07; unconditional `rand` and `serde`; no repository given. |
| `kemkem` 1.0.3 | 4,560 | Describes itself as "Unverified, unoptimized, and downright dirty". |
| `mlkem-rs` 0.12.0 | 3,866 | README: "it is not audited. if you need audited crypto for production, use `ml-kem`". |
| `pqc-ml-kem` 0.8.0 | 3,752 | Built on `num-bigint`; needs `std`, `serde_json`, `hex`. |
| `mlkem-fips203` 0.1.2 | 2,170 | Built on `num-bigint` and `polynomial-ring`; unconditional `getrandom`. |
| `rustpq` 0.3.0 | 1,519 | README: "has not yet been audited"; no vector tests found by the scan; last release 2025-12-07. |
| `backbone-ml-kem` 0.2.0 | 1,200 | Unconditional `getrandom`; three versions. |
| `qum` 0.10.0 | 750 | A file-encryption tool with its own ML-KEM inside; two versions. |
| `glomar` 0.5.0 | 689 | 30 assembly files; unconditional `getrandom`; its repository is on a forge of its own (`tee-git.com`) and was not examined. |
| `hiss` 0.5.4 | 646 | A Noise framework with its own ML-KEM; minimum Rust 1.97, above 1.96. |
| `lattice-kyber` 0.3.0 | 608 | 22 `unsafe`; seven versions. |
| `tafrah-ml-kem` 0.2.1 | 554 | No seeded interface or vector tests found by the scan. |
| `mlkem-ref` 0.0.1 | 446 | One version; unconditional `serde_json` and `hex`. |
| `rkyber` 0.2.1 | 321 | Three versions; `asm!` and `unsafe`. |
| `oxicrypt-ml-kem` 0.27.0 | 279 | Its description names ML-KEM-1024 only; four in-house dependencies. |
| `pqc-rs-ml-kem` 1.0.0 | 244 | Five versions; 244 downloads. |
| `svalinn` 1.1.0 | 210 | Two versions; unconditional `clap`. |
| `krypteia-quantica` 0.2.0 | 157 | Two versions. |
| `crypto-pq` 2.1.0 | 73 | Build script, 47 `asm!`, 400 `unsafe`. |
| `cipherbox-pqc-core` 0.7.0 | 62 | Unconditional `getrandom` and `argon2`; needs `std`. |
| `lgwks_auth` 0.3.3 | 61 | Minimum Rust 1.100.1, above 1.96. |
| `oxi-ssl-pkey` 0.1.0-alpha.2 | 53 | Alpha; minimum Rust 1.98, above 1.96. |
| `kyber-nz` 0.1.0 | 51 | One version; needs `std` and `rand`. |
| `latticegate-mlkem` 0.2.0 | 35 | Three versions; 35 downloads. |
| `oqs-native-ml-kem` 0.16.0 | 25 | Minimum Rust 1.97, above 1.96. |
| `quantaegis-ml-kem` 0.2.0 | 16 | Two versions. |
| `dcrypt-kem` 4.0.1 | 13,592 | One part of a larger suite with four in-house dependencies. |
| `scytale-cli`, `qtv-crypto`, `tc_ml_kem` | under 100 | One or two versions each. |

## Reproducing

- Listing: `https://crates.io/api/v1/crates?q=<term>&per_page=100&page=<n>` and
  `?keyword=<term>`, then `https://index.crates.io/<path>` for each crate's dependencies.
- Sources: `https://static.crates.io/crates/<name>/<name>-<version>.crate`.
- Advisories: `https://github.com/rustsec/advisory-db/tree/main/crates/<name>`.
- Trees: a new Cargo project with the single dependency line, then
  `cargo tree -e normal,build`; and `cargo tree --locked --offline -p climon2-link` on
  `origin/main`.
- The probe and the cross-check are a few dozen lines each: seed `[7; 64]`, `m = 0..32`, the
  calls named in the sections above.
