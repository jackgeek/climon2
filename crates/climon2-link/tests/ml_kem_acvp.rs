//! SEC-08: the `ml-kem` crate against NIST's ACVP known answers for
//! ML-KEM-768 (FIPS 203), through the calls the pinned-key handshake makes:
//! a key from its seed, encapsulation with given randomness, decapsulation
//! and the encapsulation key check. An upgrade of the crate that changes a
//! byte fails here.
//!
//! The cases are vendored in `vectors/ml_kem_768_acvp.txt`, whose header
//! names their source; no test downloads anything. The independent
//! reference, `vectors/handshake_reference.py`, passes the same cases.

use ml_kem::array::Array;
use ml_kem::kem::Decapsulate;
use ml_kem::{DecapsulationKey768, EncapsulationKey768, KeyExport};
use std::collections::BTreeMap;

/// One case: its function, NIST's case number and its named values, bytes
/// as hex text.
struct Case {
    function: String,
    number: String,
    values: BTreeMap<String, String>,
}

impl Case {
    fn bytes(&self, name: &str) -> Vec<u8> {
        let text = &self.values[name];
        let digit = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).expect("hex");
        (0..text.len()).step_by(2).map(digit).collect()
    }

    fn passes(&self) -> bool {
        self.values["passes"] == "true"
    }
}

/// The vendored cases, in file order. The layout is in the file's header.
fn cases() -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    let mut name = String::new();
    for line in include_str!("vectors/ml_kem_768_acvp.txt").lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(title) = line.strip_prefix('[') {
            let (function, number) = title
                .trim_end()
                .trim_end_matches(']')
                .split_once(' ')
                .expect("a title");
            cases.push(Case {
                function: function.to_owned(),
                number: number.to_owned(),
                values: BTreeMap::new(),
            });
            continue;
        }
        let values = &mut cases.last_mut().expect("a case before its values").values;
        if line.starts_with(' ') {
            values
                .get_mut(&name)
                .expect("a name before its bytes")
                .push_str(line.trim());
        } else if let Some((key, value)) = line.split_once(" = ") {
            values.insert(key.to_owned(), value.trim().to_owned());
        } else {
            name = line.trim().to_owned();
            values.insert(name.clone(), String::new());
        }
    }
    cases
}

fn of(function: &str) -> Vec<Case> {
    let mut cases = cases();
    cases.retain(|case| case.function == function);
    cases
}

fn array<N: ml_kem::ArraySize>(bytes: &[u8]) -> Array<u8, N> {
    Array::try_from(bytes).expect("a value of the size ML-KEM-768 fixes")
}

/// The decapsulation key NIST writes out in full. The handshake makes its
/// own from a seed; NIST's decapsulation cases give no seed.
fn expanded(bytes: &[u8]) -> Result<DecapsulationKey768, ml_kem::kem::InvalidKey> {
    #[expect(
        deprecated,
        reason = "NIST's decapsulation cases give only the expanded key"
    )]
    DecapsulationKey768::from_expanded(&array(bytes))
}

#[test]
fn sec_08_a_key_from_nists_seed_is_nists_key() {
    let cases = of("keyGen");
    assert_eq!(cases.len(), 25);
    for case in cases {
        let seed = [case.bytes("d"), case.bytes("z")].concat();
        let key = DecapsulationKey768::from_seed(array(&seed));
        assert_eq!(
            key.encapsulation_key().to_bytes()[..],
            case.bytes("ek"),
            "case {}",
            case.number
        );
        // The key from the seed is the key NIST writes out in full.
        assert!(
            Ok(key) == expanded(&case.bytes("dk")),
            "case {}",
            case.number
        );
    }
}

#[test]
fn sec_08_encapsulation_with_nists_randomness_gives_nists_bytes() {
    let cases = of("encapsulation");
    assert_eq!(cases.len(), 25);
    for case in cases {
        let key = EncapsulationKey768::new(&array(&case.bytes("ek"))).expect("a valid key");
        let (ciphertext, secret) = key.encapsulate_deterministic(&array(&case.bytes("m")));
        assert_eq!(ciphertext[..], case.bytes("c"), "case {}", case.number);
        assert_eq!(secret[..], case.bytes("k"), "case {}", case.number);
    }
}

/// A modified ciphertext gives the implicit-rejection secret, which is the
/// secret NIST records for it.
#[test]
fn sec_08_decapsulation_gives_nists_secret_for_good_and_modified_ciphertexts() {
    let cases = of("decapsulation");
    assert_eq!(cases.len(), 10);
    assert_eq!(cases.iter().filter(|case| !case.passes()).count(), 5);
    for case in cases {
        let key = expanded(&case.bytes("dk")).expect("a valid key");
        let secret = key.decapsulate(&array(&case.bytes("c")));
        assert_eq!(secret[..], case.bytes("k"), "case {}", case.number);
    }
}

#[test]
fn sec_08_the_encapsulation_key_check_passes_only_nists_valid_keys() {
    let cases = of("encapsulationKeyCheck");
    assert_eq!(cases.len(), 10);
    assert_eq!(cases.iter().filter(|case| !case.passes()).count(), 5);
    for case in cases {
        let key = EncapsulationKey768::new(&array(&case.bytes("ek")));
        assert_eq!(key.is_ok(), case.passes(), "case {}", case.number);
    }
}

/// The handshake never loads a decapsulation key, so nothing it calls makes
/// this check; the cases are run so that all 80 are.
#[test]
fn sec_08_a_decapsulation_key_with_a_modified_hash_is_refused() {
    let cases = of("decapsulationKeyCheck");
    assert_eq!(cases.len(), 10);
    assert_eq!(cases.iter().filter(|case| !case.passes()).count(), 5);
    for case in cases {
        let key = expanded(&case.bytes("dk"));
        assert_eq!(key.is_ok(), case.passes(), "case {}", case.number);
    }
}
