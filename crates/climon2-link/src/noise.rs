//! The cryptography of a link connection: the pinned-key handshake of link
//! revision 1 and the encryption of the units that follow it.
//!
//! The handshake is the Noise pattern `IK` with hybrid forward secrecy,
//! `Noise_IKhfs_25519+MLKEM768_ChaChaPoly_SHA256`: an X25519 exchange and an
//! ML-KEM-768 exchange on every connection. It is written straight through
//! from the "Pinned-key handshake" section of the link protocol's README:
//! `e, es, e1, s, ss`, then `e, ee, ekem1, se`. There is one handshake, with
//! no pattern to interpret and no name to parse. Both payloads are empty and
//! must stay so: the initiation's is encrypted before any ML-KEM secret
//! exists.
//!
//! This module draws no randomness. Its caller hands it every draw.

use crate::keys::{KEY_SIZE, PublicKey, StaticKey};
use chacha20poly1305::ChaCha20Poly1305;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use curve25519_dalek::montgomery::MontgomeryPoint;
use hkdf::Hkdf;
use ml_kem::kem::Decapsulate;
use ml_kem::{DecapsulationKey768, EncapsulationKey768, KeyExport};
use sha2::{Digest, Sha256};

/// The Noise protocol name of link revision 1: 44 ASCII bytes, longer than
/// a hash, so the handshake hash starts as their SHA-256.
const PROTOCOL: &[u8] = b"Noise_IKhfs_25519+MLKEM768_ChaChaPoly_SHA256";
/// The size of the authentication tag that ends every encrypted part.
pub(crate) const TAG_SIZE: usize = 16;
/// The size of an ML-KEM-768 key seed, FIPS 203's `d` then `z`.
pub(crate) const SEED_SIZE: usize = 64;
/// The size of ML-KEM's encapsulation randomness, FIPS 203's `m`.
pub(crate) const ENCAPSULATION_RANDOMNESS_SIZE: usize = 32;
/// The size of an ML-KEM-768 encapsulation key.
const ENCAPSULATION_KEY_SIZE: usize = 1184;
/// The size of an ML-KEM-768 ciphertext.
const CIPHERTEXT_SIZE: usize = 1088;
/// The size of a handshake initiation: the ephemeral key, the encrypted
/// encapsulation key, the encrypted static key and the empty payload's tag.
pub(crate) const INITIATION_SIZE: usize =
    KEY_SIZE + (ENCAPSULATION_KEY_SIZE + TAG_SIZE) + (KEY_SIZE + TAG_SIZE) + TAG_SIZE;
/// The size of a handshake reply: the ephemeral key, the encrypted
/// ciphertext and the empty payload's tag.
pub(crate) const REPLY_SIZE: usize = KEY_SIZE + (CIPHERTEXT_SIZE + TAG_SIZE) + TAG_SIZE;
/// The counter Noise reserves: no message is sent or accepted with it.
const LAST_COUNTER: u64 = u64::MAX;

/// The public key that belongs to the private key `private`.
pub(crate) fn public_of(private: &[u8; KEY_SIZE]) -> [u8; KEY_SIZE] {
    MontgomeryPoint::mul_base_clamped(*private).to_bytes()
}

/// The X25519 output of `private` and `public`. An all-zero output is not
/// checked for; Noise revision 34 §12.1 advises against the check.
fn exchange(private: &[u8; KEY_SIZE], public: &[u8; KEY_SIZE]) -> [u8; KEY_SIZE] {
    MontgomeryPoint(*public).mul_clamped(*private).to_bytes()
}

/// Noise's HKDF over HMAC-SHA-256 with two outputs.
fn derive(chaining: &[u8; 32], input: &[u8]) -> ([u8; 32], [u8; 32]) {
    let mut output = [u8::default(); 64];
    Hkdf::<Sha256>::new(Some(chaining), input)
        .expand(&[], &mut output)
        .expect("64 bytes is a length HKDF-SHA-256 gives");
    let (first, second) = output.split_at(32);
    (
        first.try_into().expect("32 bytes"),
        second.try_into().expect("32 bytes"),
    )
}

/// One key and the counter of the next message under it.
struct Cipher {
    key: [u8; 32],
    counter: u64,
}

impl Cipher {
    fn new(key: [u8; 32]) -> Self {
        Self { key, counter: 0 }
    }

    /// The nonce of the next message: four zero bytes, then the counter as
    /// 64 bits, little-endian.
    fn nonce(&self) -> chacha20poly1305::Nonce {
        let mut nonce = [0; 12];
        nonce[4..].copy_from_slice(&self.counter.to_le_bytes());
        nonce.into()
    }

    /// Whether every counter this key may use has been used.
    fn spent(&self) -> bool {
        self.counter == LAST_COUNTER
    }

    /// The next message under this key, or nothing once the key is spent.
    fn seal(&mut self, associated: &[u8], plaintext: &[u8]) -> Option<Vec<u8>> {
        if self.spent() {
            return None;
        }
        let payload = Payload {
            msg: plaintext,
            aad: associated,
        };
        let cipher = ChaCha20Poly1305::new(&self.key.into());
        let ciphertext = cipher.encrypt(&self.nonce(), payload).ok()?;
        self.counter += 1;
        Some(ciphertext)
    }

    /// The plaintext of `ciphertext`, when it is the next message under
    /// this key, unaltered. A message that does not decrypt uses no counter.
    fn open(&mut self, associated: &[u8], ciphertext: &[u8]) -> Option<Vec<u8>> {
        if self.spent() {
            return None;
        }
        let payload = Payload {
            msg: ciphertext,
            aad: associated,
        };
        let cipher = ChaCha20Poly1305::new(&self.key.into());
        let plaintext = cipher.decrypt(&self.nonce(), payload).ok()?;
        self.counter += 1;
        Some(plaintext)
    }
}

/// One end's handshake state: Noise's `h`, `ck`, and `k` with its `n`.
struct Handshake {
    hash: [u8; 32],
    chaining: [u8; 32],
    cipher: Cipher,
}

impl Handshake {
    /// The state both ends start from: the protocol name, then the opening
    /// transcript, then the relay's static public key.
    fn start(prologue: &[u8], relay: &[u8; KEY_SIZE]) -> Self {
        let hash: [u8; 32] = Sha256::digest(PROTOCOL).into();
        let mut handshake = Self {
            hash,
            chaining: hash,
            // No key yet: the first `mix_key` sets one before any part is
            // encrypted, so what stands here is never used.
            cipher: Cipher::new(Default::default()),
        };
        handshake.mix_hash(prologue);
        handshake.mix_hash(relay);
        handshake
    }

    fn mix_hash(&mut self, data: &[u8]) {
        let mut hash = Sha256::new();
        hash.update(self.hash);
        hash.update(data);
        self.hash = hash.finalize().into();
    }

    fn mix_key(&mut self, input: &[u8]) {
        let (chaining, key) = derive(&self.chaining, input);
        self.chaining = chaining;
        self.cipher = Cipher::new(key);
    }

    /// `plaintext` encrypted under the current key, with the handshake hash
    /// as associated data, and mixed into the hash.
    fn encrypt(&mut self, plaintext: &[u8]) -> Vec<u8> {
        let ciphertext = self
            .cipher
            .seal(&self.hash, plaintext)
            .expect("a handshake key encrypts at most two parts");
        self.mix_hash(&ciphertext);
        ciphertext
    }

    /// The plaintext of `ciphertext`, which is mixed into the hash, or
    /// nothing when it does not decrypt.
    fn decrypt(&mut self, ciphertext: &[u8]) -> Option<Vec<u8>> {
        let plaintext = self.cipher.open(&self.hash, ciphertext)?;
        self.mix_hash(ciphertext);
        Some(plaintext)
    }

    /// The plaintext of `ciphertext` when it decrypts to exactly `N` bytes.
    fn decrypt_exact<const N: usize>(&mut self, ciphertext: &[u8]) -> Option<[u8; N]> {
        self.decrypt(ciphertext)?.try_into().ok()
    }

    /// The two unit keys: the first encrypts the hub monitor's units, the
    /// second the relay's.
    fn split(&self) -> (Cipher, Cipher) {
        let (hub, relay) = derive(&self.chaining, &[]);
        (Cipher::new(hub), Cipher::new(relay))
    }
}

/// The hub monitor's half of a handshake, between its two messages.
pub(crate) struct Initiator {
    handshake: Handshake,
    own: StaticKey,
    ephemeral: [u8; KEY_SIZE],
    decapsulation: DecapsulationKey768,
}

impl Initiator {
    /// Begins a handshake with the relay whose pinned key is `relay`, over
    /// the opening transcript `prologue`: the state to finish it with, and
    /// the handshake initiation. `ephemeral` and `seed` are the hub
    /// monitor's two draws: its X25519 ephemeral private key and its ML-KEM
    /// key seed.
    pub(crate) fn begin(
        prologue: &[u8],
        own: &StaticKey,
        relay: &PublicKey,
        ephemeral: [u8; KEY_SIZE],
        seed: [u8; SEED_SIZE],
    ) -> (Self, Vec<u8>) {
        let relay = relay.as_bytes();
        let mut handshake = Handshake::start(prologue, relay);
        // e
        let mut message = public_of(&ephemeral).to_vec();
        handshake.mix_hash(&message);
        // es
        handshake.mix_key(&exchange(&ephemeral, relay));
        // e1
        let decapsulation = DecapsulationKey768::from_seed(seed.into());
        message.extend(handshake.encrypt(&decapsulation.encapsulation_key().to_bytes()));
        // s
        message.extend(handshake.encrypt(own.public().as_bytes()));
        // ss
        handshake.mix_key(&exchange(own.private(), relay));
        message.extend(handshake.encrypt(&[]));
        let initiator = Self {
            handshake,
            own: own.clone(),
            ephemeral,
            decapsulation,
        };
        (initiator, message)
    }

    /// Finishes the handshake with the relay's `reply`: the transport, or
    /// nothing when the reply has another size or does not decrypt. An
    /// altered ML-KEM ciphertext needs no check of its own: it decapsulates
    /// to another secret, and the payload's tag then fails.
    pub(crate) fn finish(mut self, reply: &[u8]) -> Option<Transport> {
        let (relay_ephemeral, rest) = ephemeral_and_rest::<REPLY_SIZE>(reply)?;
        let (ciphertext, payload) = rest.split_at(CIPHERTEXT_SIZE + TAG_SIZE);
        let handshake = &mut self.handshake;
        // e
        handshake.mix_hash(relay_ephemeral);
        // ee
        handshake.mix_key(&exchange(&self.ephemeral, relay_ephemeral));
        // ekem1
        let ciphertext: [u8; CIPHERTEXT_SIZE] = handshake.decrypt_exact(ciphertext)?;
        handshake.mix_key(&self.decapsulation.decapsulate(&ciphertext.into()));
        // se
        handshake.mix_key(&exchange(self.own.private(), relay_ephemeral));
        handshake.decrypt(payload)?;
        let (send, receive) = handshake.split();
        Some(Transport { send, receive })
    }
}

/// A handshake as the relay has answered it.
pub(crate) struct Answered {
    /// The static public key the hub monitor proved it holds.
    pub(crate) hub: PublicKey,
    /// The handshake reply, to send back.
    pub(crate) reply: Vec<u8>,
    pub(crate) transport: Transport,
}

/// Answers the handshake initiation `initiation` as the relay whose
/// identity key is `own`, over the opening transcript `prologue`.
/// `ephemeral` and `randomness` are the relay's two draws: its X25519
/// ephemeral private key and its encapsulation randomness. Nothing when the
/// initiation has another size, does not decrypt, or holds an encapsulation
/// key that fails the check FIPS 203 requires: the three are one answer, so
/// the caller cannot show which step failed.
pub(crate) fn answer(
    prologue: &[u8],
    own: &StaticKey,
    ephemeral: [u8; KEY_SIZE],
    randomness: [u8; ENCAPSULATION_RANDOMNESS_SIZE],
    initiation: &[u8],
) -> Option<Answered> {
    let (mut handshake, hub, encapsulation) = read_initiation(prologue, own, initiation)?;
    // The whole message decrypted. Only now is the key checked.
    let encapsulation = EncapsulationKey768::new(&encapsulation.into()).ok()?;
    // e
    let mut reply = public_of(&ephemeral).to_vec();
    handshake.mix_hash(&reply);
    // ee
    handshake.mix_key(&exchange(&ephemeral, &hub.ephemeral));
    // ekem1
    let (ciphertext, secret) = encapsulation.encapsulate_deterministic(&randomness.into());
    reply.extend(handshake.encrypt(&ciphertext));
    handshake.mix_key(&secret);
    // se
    handshake.mix_key(&exchange(&ephemeral, &hub.public));
    reply.extend(handshake.encrypt(&[]));
    let (receive, send) = handshake.split();
    Some(Answered {
        hub: PublicKey::from_bytes(hub.public),
        reply,
        transport: Transport { send, receive },
    })
}

/// The ephemeral public key that starts a handshake message of `N` bytes,
/// and what follows it. Nothing when `message` has another size.
fn ephemeral_and_rest<const N: usize>(message: &[u8]) -> Option<(&[u8; KEY_SIZE], &[u8])> {
    let message: &[u8; N] = message.try_into().ok()?;
    message.split_first_chunk()
}

/// The hub monitor's two X25519 public keys, as its initiation gave them.
struct HubKeys {
    ephemeral: [u8; KEY_SIZE],
    public: [u8; KEY_SIZE],
}

/// The relay's handshake once it has read `initiation`, with the hub
/// monitor's keys and its encapsulation key, which is not yet checked.
fn read_initiation(
    prologue: &[u8],
    own: &StaticKey,
    initiation: &[u8],
) -> Option<(Handshake, HubKeys, [u8; ENCAPSULATION_KEY_SIZE])> {
    let (ephemeral, rest) = ephemeral_and_rest::<INITIATION_SIZE>(initiation)?;
    let (encapsulation, rest) = rest.split_at(ENCAPSULATION_KEY_SIZE + TAG_SIZE);
    let (hub_static, payload) = rest.split_at(KEY_SIZE + TAG_SIZE);
    let mut handshake = Handshake::start(prologue, own.public().as_bytes());
    // e
    handshake.mix_hash(ephemeral);
    // es
    handshake.mix_key(&exchange(own.private(), ephemeral));
    // e1
    let encapsulation = handshake.decrypt_exact(encapsulation)?;
    // s
    let public: [u8; KEY_SIZE] = handshake.decrypt_exact(hub_static)?;
    // ss
    handshake.mix_key(&exchange(own.private(), &public));
    handshake.decrypt(payload)?;
    let hub = HubKeys {
        ephemeral: *ephemeral,
        public,
    };
    Some((handshake, hub, encapsulation))
}

/// The two unit keys of an established connection, one for each direction,
/// each with its own counter.
pub(crate) struct Transport {
    send: Cipher,
    receive: Cipher,
}

impl Transport {
    /// The ciphertext of the next unit this end sends, holding `plaintext`.
    /// Nothing once this end's counter is at 2^64 − 1: no unit is ever sent
    /// with it.
    pub(crate) fn seal(&mut self, plaintext: &[u8]) -> Option<Vec<u8>> {
        self.send.seal(&[], plaintext)
    }

    /// Whether this end has sent its last unit: its counter is at 2^64 − 1.
    pub(crate) fn spent(&self) -> bool {
        self.send.spent()
    }

    /// The plaintext of `message`, when it is the next unit the other end
    /// sent, unaltered.
    pub(crate) fn open(&mut self, message: &[u8]) -> Option<Vec<u8>> {
        self.receive.open(&[], message)
    }

    /// A transport whose next unit each way has the counter `counter`.
    #[cfg(test)]
    pub(crate) fn at_counter(mut self, counter: u64) -> Self {
        self.send.counter = counter;
        self.receive.counter = counter;
        self
    }
}

/// A pair of transports for the crate's tests: the hub monitor's and the
/// relay's, after a handshake with fixed keys and draws.
#[cfg(test)]
pub(crate) fn test_transports() -> (Transport, Transport) {
    let hub_key = StaticKey::from_private([0x11; KEY_SIZE]);
    let relay_key = StaticKey::from_private([0x22; KEY_SIZE]);
    let (initiator, initiation) = Initiator::begin(
        b"prologue",
        &hub_key,
        &relay_key.public(),
        [0x33; KEY_SIZE],
        [0x44; SEED_SIZE],
    );
    let answered = answer(
        b"prologue",
        &relay_key,
        [0x55; KEY_SIZE],
        [0x66; ENCAPSULATION_RANDOMNESS_SIZE],
        &initiation,
    )
    .expect("an initiation the relay answers");
    let hub = initiator.finish(&answered.reply).expect("a reply");
    (hub, answered.transport)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// The module-level vector of the vector file, which the independent
    /// reference computed: each name's bytes. The layout is in the file's
    /// header.
    fn module_vector() -> BTreeMap<String, Vec<u8>> {
        let text = include_str!("../tests/vectors/handshake_vectors.txt");
        let mut vector: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        let mut name = String::new();
        let lines = text.lines().skip_while(|line| *line != "[module]").skip(1);
        for line in lines.take_while(|line| !line.starts_with('[')) {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            if line.starts_with(' ') {
                let text = line.trim();
                let digit = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).expect("hex");
                let bytes = (0..text.len()).step_by(2).map(digit);
                vector.get_mut(&name).expect("a name").extend(bytes);
            } else {
                name = line.trim().to_owned();
                vector.insert(name.clone(), Vec::new());
            }
        }
        vector
    }

    fn fixed<const N: usize>(vector: &BTreeMap<String, Vec<u8>>, name: &str) -> [u8; N] {
        vector[name][..].try_into().expect("a value of its size")
    }

    /// The handshake of the module-level vector, checked against its bytes.
    fn vector_handshake(vector: &BTreeMap<String, Vec<u8>>) -> (Transport, Transport) {
        let hub_key = StaticKey::from_private(fixed(vector, "hub_static"));
        let relay_key = StaticKey::from_private(fixed(vector, "relay_static"));
        assert_eq!(hub_key.public().as_bytes()[..], vector["hub_public"]);
        assert_eq!(relay_key.public().as_bytes()[..], vector["relay_public"]);
        let (initiator, initiation) = Initiator::begin(
            &vector["prologue"],
            &hub_key,
            &relay_key.public(),
            fixed(vector, "hub_ephemeral"),
            fixed(vector, "ml_kem_seed"),
        );
        assert_eq!(initiation.len(), 1296);
        assert_eq!(initiation, vector["initiation"]);

        let answered = answer(
            &vector["prologue"],
            &relay_key,
            fixed(vector, "relay_ephemeral"),
            fixed(vector, "ml_kem_randomness"),
            &initiation,
        )
        .expect("the reply");
        assert_eq!(answered.reply.len(), 1152);
        assert_eq!(answered.reply, vector["reply"]);
        assert_eq!(answered.hub, hub_key.public());

        assert_eq!(initiator.handshake.hash, answered_hash(vector, &relay_key));
        let hub = initiator.finish(&answered.reply).expect("the handshake");
        (hub, answered.transport)
    }

    /// The handshake hash a relay reaches on the vector, read from the
    /// state it holds after the initiation; the hub monitor's must equal it
    /// at the same point.
    fn answered_hash(vector: &BTreeMap<String, Vec<u8>>, relay_key: &StaticKey) -> [u8; 32] {
        let (handshake, ..) =
            read_initiation(&vector["prologue"], relay_key, &vector["initiation"])
                .expect("the initiation");
        handshake.hash
    }

    /// SEC-08: climon2's module-level frozen vector, through both handshake
    /// messages, the handshake hash and two units each way.
    #[test]
    fn sec_08_the_handshake_gives_the_module_level_frozen_vector() {
        let vector = module_vector();
        let (mut hub, mut relay) = vector_handshake(&vector);
        for unit in ["hub_unit_1", "relay_unit_1", "hub_unit_2", "relay_unit_2"] {
            let (sender, receiver) = match unit.starts_with("hub") {
                true => (&mut hub, &mut relay),
                false => (&mut relay, &mut hub),
            };
            let plaintext = &vector[&format!("{unit}_plaintext")];
            let message = sender.seal(plaintext).expect("a unit");
            assert_eq!(message, vector[unit], "{unit}");
            assert_eq!(receiver.open(&message).as_ref(), Some(plaintext), "{unit}");
        }
    }

    /// SEC-08: the handshake hash both ends finish with is the vector's.
    #[test]
    fn sec_08_both_ends_finish_with_the_vectors_handshake_hash() {
        let vector = module_vector();
        let relay_key = StaticKey::from_private(fixed(&vector, "relay_static"));
        let (mut relay, hub, encapsulation) =
            read_initiation(&vector["prologue"], &relay_key, &vector["initiation"])
                .expect("the initiation");
        // The relay's half of the reply, as `answer` writes it.
        let ephemeral: [u8; KEY_SIZE] = fixed(&vector, "relay_ephemeral");
        relay.mix_hash(&public_of(&ephemeral));
        relay.mix_key(&exchange(&ephemeral, &hub.ephemeral));
        let encapsulation = EncapsulationKey768::new(&encapsulation.into()).expect("a valid key");
        let randomness: [u8; 32] = fixed(&vector, "ml_kem_randomness");
        let (ciphertext, secret) = encapsulation.encapsulate_deterministic(&randomness.into());
        relay.encrypt(&ciphertext);
        relay.mix_key(&secret);
        relay.mix_key(&exchange(&ephemeral, &hub.public));
        relay.encrypt(&[]);
        assert_eq!(relay.hash[..], vector["handshake_hash"]);
    }

    #[test]
    fn a_public_key_is_derived_from_its_private_key() {
        let vector = module_vector();
        let public = public_of(&fixed(&vector, "relay_static"));
        assert_eq!(public[..], vector["relay_public"]);
    }

    #[test]
    fn a_unit_opens_once_in_order_and_unaltered() {
        let (mut hub, mut relay) = test_transports();
        let first = hub.seal(b"first").expect("a unit");
        let second = hub.seal(b"second").expect("a unit");
        assert_eq!(relay.open(&second), None, "out of order");
        let mut altered = first.clone();
        altered[0] ^= 1;
        assert_eq!(relay.open(&altered), None, "altered");
        assert_eq!(relay.open(&first), Some(b"first".to_vec()));
        assert_eq!(relay.open(&first), None, "repeated");
        assert_eq!(relay.open(&second), Some(b"second".to_vec()));
    }

    /// The counter rule: the unit with the counter 2^64 − 2 is the last an
    /// end sends, and none is sent or accepted with the counter 2^64 − 1.
    #[test]
    fn no_unit_is_sent_or_opened_with_the_last_counter() {
        let (hub, relay) = test_transports();
        let mut hub = hub.at_counter(u64::MAX - 1);
        let mut relay = relay.at_counter(u64::MAX - 1);
        assert!(!hub.spent());
        let last = hub.seal(b"last").expect("the last unit");
        assert_eq!(relay.open(&last), Some(b"last".to_vec()));
        assert!(hub.spent());
        assert_eq!(hub.seal(b"one more"), None);
        // What a broken end would send with the reserved counter is refused.
        let mut broken = Cipher::new(hub.send.key);
        broken.counter = u64::MAX - 1;
        broken.seal(&[], b"last").expect("the same last unit");
        let forged = ChaCha20Poly1305::new(&broken.key.into())
            .encrypt(&broken.nonce(), &b"reserved"[..])
            .expect("a ciphertext");
        assert_eq!(relay.open(&forged), None);
    }

    #[test]
    fn a_handshake_message_of_another_size_is_refused() {
        let vector = module_vector();
        let relay_key = StaticKey::from_private(fixed(&vector, "relay_static"));
        let answer = |initiation: &[u8]| {
            answer(
                &vector["prologue"],
                &relay_key,
                [1; KEY_SIZE],
                [2; 32],
                initiation,
            )
        };
        let initiation = &vector["initiation"];
        assert!(answer(initiation).is_some());
        assert!(answer(&initiation[..INITIATION_SIZE - 1]).is_none());
        assert!(answer(&[&initiation[..], &[0]].concat()).is_none());
        assert!(answer(&[]).is_none());

        let begin = || {
            let hub_key = StaticKey::from_private(fixed(&vector, "hub_static"));
            let ephemeral = fixed(&vector, "hub_ephemeral");
            let seed = fixed(&vector, "ml_kem_seed");
            Initiator::begin(
                &vector["prologue"],
                &hub_key,
                &relay_key.public(),
                ephemeral,
                seed,
            )
            .0
        };
        let reply = &vector["reply"];
        assert!(begin().finish(reply).is_some());
        assert!(begin().finish(&reply[..REPLY_SIZE - 1]).is_none());
        assert!(begin().finish(&[&reply[..], &[0]].concat()).is_none());
        assert!(begin().finish(&[]).is_none());
    }
}
