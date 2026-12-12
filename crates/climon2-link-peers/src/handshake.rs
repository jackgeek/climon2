//! The pinned-key handshake and the unit encryption of link revision 1,
//! written a second time for the link peers: the hybrid handshake
//! `Noise_IKhfs_25519+MLKEM768_ChaChaPoly_SHA256`, straight through, as the
//! "Pinned-key handshake" section of the link protocol's README states it.
//!
//! It shares no code with `climon2-link`'s handshake, so a stand-in built
//! on it checks the link code from outside. Its caller fixes every draw and
//! can alter the two ML-KEM fields before they are encrypted; every other
//! field is altered in the bytes. Like the rest of this crate it never
//! ships and is not for secrets.
//!
//! This file stands alone: it names only the standard library and the four
//! primitive crates (`curve25519-dalek`, `ml-kem`, `chacha20poly1305`,
//! `sha2`), so the link crate's wire tests can include it by `#[path]`.

use chacha20poly1305::ChaCha20Poly1305;
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use curve25519_dalek::montgomery::MontgomeryPoint;
use ml_kem::array::Array;
use ml_kem::kem::Decapsulate;
use ml_kem::{DecapsulationKey768, EncapsulationKey768, KeyExport};
use sha2::{Digest, Sha256};

/// The protocol name: 44 ASCII bytes, hashed into the handshake.
pub const NAME: &[u8] = b"Noise_IKhfs_25519+MLKEM768_ChaChaPoly_SHA256";
/// The size of a handshake initiation, its Length field not included.
pub const INITIATION: usize = 32 + (ENCAPSULATION_KEY + TAG) + (32 + TAG) + TAG;
/// The size of a handshake reply, its Length field not included.
pub const REPLY: usize = 32 + (CIPHERTEXT + TAG) + TAG;
/// The size of an ML-KEM-768 encapsulation key.
pub const ENCAPSULATION_KEY: usize = 1184;
/// The size of an ML-KEM-768 ciphertext.
pub const CIPHERTEXT: usize = 1088;
const TAG: usize = 16;

/// The X25519 public key of the private key `private`.
pub fn public_of(private: [u8; 32]) -> [u8; 32] {
    MontgomeryPoint::mul_base_clamped(private).to_bytes()
}

fn x25519(private: [u8; 32], public: [u8; 32]) -> [u8; 32] {
    MontgomeryPoint(public).mul_clamped(private).to_bytes()
}

fn sha256(parts: &[&[u8]]) -> [u8; 32] {
    let mut hash = Sha256::new();
    for part in parts {
        hash.update(part);
    }
    hash.finalize().into()
}

/// HMAC-SHA-256 (RFC 2104) under a 32-byte key.
fn hmac(key: &[u8; 32], parts: &[&[u8]]) -> [u8; 32] {
    let mut inner = [0x36; 64];
    let mut outer = [0x5c; 64];
    for (index, byte) in key.iter().enumerate() {
        inner[index] ^= byte;
        outer[index] ^= byte;
    }
    let digest = sha256(&[&[&inner[..]], parts].concat());
    sha256(&[&outer, &digest])
}

/// Noise's HKDF with two outputs.
fn hkdf(chaining: &[u8; 32], input: &[u8]) -> ([u8; 32], [u8; 32]) {
    let key = hmac(chaining, &[input]);
    let first = hmac(&key, &[&[1]]);
    let second = hmac(&key, &[&first, &[2]]);
    (first, second)
}

/// The nonce of the counter `counter`: four zero bytes, then the counter
/// as 64 bits, little-endian.
fn nonce(counter: u64) -> [u8; 12] {
    let mut nonce = [0; 12];
    nonce[4..].copy_from_slice(&counter.to_le_bytes());
    nonce
}

fn encrypt(key: &[u8; 32], counter: u64, associated: &[u8], plaintext: &[u8]) -> Vec<u8> {
    let payload = Payload {
        msg: plaintext,
        aad: associated,
    };
    ChaCha20Poly1305::new(key.into())
        .encrypt(&nonce(counter).into(), payload)
        .expect("a plaintext ChaCha20-Poly1305 takes")
}

fn decrypt(key: &[u8; 32], counter: u64, associated: &[u8], ciphertext: &[u8]) -> Option<Vec<u8>> {
    let payload = Payload {
        msg: ciphertext,
        aad: associated,
    };
    ChaCha20Poly1305::new(key.into())
        .decrypt(&nonce(counter).into(), payload)
        .ok()
}

/// One end's handshake state: Noise's `h`, `ck`, `k` and `n`.
struct Symmetric {
    hash: [u8; 32],
    chaining: [u8; 32],
    key: [u8; 32],
    counter: u64,
}

impl Symmetric {
    /// The state both ends start from: the name, the opening transcript,
    /// then the relay's static public key.
    fn start(prologue: &[u8], relay_public: &[u8; 32]) -> Self {
        let hash = sha256(&[NAME]);
        let mut state = Self {
            hash,
            chaining: hash,
            key: [0; 32],
            counter: 0,
        };
        state.mix_hash(prologue);
        state.mix_hash(relay_public);
        state
    }

    fn mix_hash(&mut self, data: &[u8]) {
        self.hash = sha256(&[&self.hash, data]);
    }

    fn mix_key(&mut self, input: &[u8]) {
        (self.chaining, self.key) = hkdf(&self.chaining, input);
        self.counter = 0;
    }

    fn encrypt(&mut self, plaintext: &[u8]) -> Vec<u8> {
        let ciphertext = encrypt(&self.key, self.counter, &self.hash, plaintext);
        self.counter += 1;
        self.mix_hash(&ciphertext);
        ciphertext
    }

    fn decrypt(&mut self, ciphertext: &[u8]) -> Option<Vec<u8>> {
        let plaintext = decrypt(&self.key, self.counter, &self.hash, ciphertext)?;
        self.counter += 1;
        self.mix_hash(ciphertext);
        Some(plaintext)
    }

    /// The transport of the end whose units go under the key `first` when
    /// `hub` is set, and under the second key otherwise.
    fn transport(&self, hub: bool) -> Transport {
        let (first, second) = hkdf(&self.chaining, &[]);
        let (send, receive) = if hub {
            (first, second)
        } else {
            (second, first)
        };
        Transport {
            handshake_hash: self.hash,
            send: Direction {
                key: send,
                counter: 0,
            },
            receive: Direction {
                key: receive,
                counter: 0,
            },
        }
    }
}

/// A hub monitor that has sent its handshake initiation.
pub struct Hub {
    state: Symmetric,
    own: [u8; 32],
    ephemeral: [u8; 32],
    decapsulation: DecapsulationKey768,
}

impl Hub {
    /// Builds the initiation of a hub monitor whose static private key is
    /// `own` and which pinned `relay_public`. `prologue` is the opening
    /// transcript. `ephemeral` and `seed` are the hub monitor's two draws:
    /// the X25519 ephemeral private key and the ML-KEM key seed.
    pub fn begin(
        prologue: &[u8],
        own: [u8; 32],
        relay_public: [u8; 32],
        ephemeral: [u8; 32],
        seed: [u8; 64],
    ) -> (Self, Vec<u8>) {
        Self::begin_with(prologue, own, relay_public, ephemeral, seed, |_| {})
    }

    /// As [`Hub::begin`], but `alter` changes the encapsulation key before
    /// it is encrypted, so the initiation still decrypts.
    pub fn begin_with(
        prologue: &[u8],
        own: [u8; 32],
        relay_public: [u8; 32],
        ephemeral: [u8; 32],
        seed: [u8; 64],
        alter: impl FnOnce(&mut [u8]),
    ) -> (Self, Vec<u8>) {
        let mut state = Symmetric::start(prologue, &relay_public);
        let decapsulation = DecapsulationKey768::from_seed(seed.into());
        let mut encapsulation = decapsulation.encapsulation_key().to_bytes().to_vec();
        alter(&mut encapsulation);
        // e, es, e1, s, ss, then the empty payload.
        let mut message = public_of(ephemeral).to_vec();
        state.mix_hash(&message);
        state.mix_key(&x25519(ephemeral, relay_public));
        message.extend(state.encrypt(&encapsulation));
        message.extend(state.encrypt(&public_of(own)));
        state.mix_key(&x25519(own, relay_public));
        message.extend(state.encrypt(&[]));
        let hub = Self {
            state,
            own,
            ephemeral,
            decapsulation,
        };
        (hub, message)
    }

    /// Reads the relay's reply. Nothing when its size is wrong or a part
    /// does not decrypt.
    pub fn finish(mut self, reply: &[u8]) -> Option<Transport> {
        if reply.len() != REPLY {
            return None;
        }
        let (ephemeral, rest) = reply.split_at(32);
        let (ciphertext, payload) = rest.split_at(CIPHERTEXT + TAG);
        let relay_ephemeral: [u8; 32] = ephemeral.try_into().ok()?;
        // e, ee, ekem1, se, then the empty payload.
        self.state.mix_hash(&relay_ephemeral);
        self.state.mix_key(&x25519(self.ephemeral, relay_ephemeral));
        let ciphertext = self.state.decrypt(ciphertext)?;
        let ciphertext = Array::try_from(&ciphertext[..]).ok()?;
        let secret = self.decapsulation.decapsulate(&ciphertext);
        self.state.mix_key(&secret);
        self.state.mix_key(&x25519(self.own, relay_ephemeral));
        self.state.decrypt(payload)?;
        Some(self.state.transport(true))
    }
}

/// What a relay made of a handshake initiation it accepted.
pub struct Answered {
    /// The handshake reply, without its Length field.
    pub reply: Vec<u8>,
    /// The hub monitor's static public key.
    pub hub_public: [u8; 32],
    /// The relay's transport.
    pub transport: Transport,
}

/// Answers `initiation` as the relay whose static private key is `own`.
/// `prologue` is the opening transcript. `ephemeral` and `randomness` are
/// the relay's two draws: the X25519 ephemeral private key and the
/// encapsulation randomness. Nothing when the initiation's size is wrong,
/// a part does not decrypt or the encapsulation key fails the FIPS 203
/// check.
pub fn answer(
    prologue: &[u8],
    own: [u8; 32],
    ephemeral: [u8; 32],
    randomness: [u8; 32],
    initiation: &[u8],
) -> Option<Answered> {
    answer_with(prologue, own, ephemeral, randomness, initiation, |_| {})
}

/// As [`answer`], but `alter` changes the ML-KEM ciphertext before it is
/// encrypted, so that part of the reply still decrypts. The relay goes on
/// with its own shared secret.
pub fn answer_with(
    prologue: &[u8],
    own: [u8; 32],
    ephemeral: [u8; 32],
    randomness: [u8; 32],
    initiation: &[u8],
    alter: impl FnOnce(&mut [u8]),
) -> Option<Answered> {
    if initiation.len() != INITIATION {
        return None;
    }
    let (hub_ephemeral, rest) = initiation.split_at(32);
    let (encapsulation, rest) = rest.split_at(ENCAPSULATION_KEY + TAG);
    let (hub_static, payload) = rest.split_at(32 + TAG);
    let hub_ephemeral: [u8; 32] = hub_ephemeral.try_into().ok()?;
    // The initiation: e, es, e1, s, ss, then the empty payload.
    let mut state = Symmetric::start(prologue, &public_of(own));
    state.mix_hash(&hub_ephemeral);
    state.mix_key(&x25519(own, hub_ephemeral));
    let encapsulation = state.decrypt(encapsulation)?;
    let hub_public: [u8; 32] = state.decrypt(hub_static)?.try_into().ok()?;
    state.mix_key(&x25519(own, hub_public));
    state.decrypt(payload)?;
    let encapsulation = Array::try_from(&encapsulation[..]).ok()?;
    let encapsulation = EncapsulationKey768::new(&encapsulation).ok()?;
    // The reply: e, ee, ekem1, se, then the empty payload.
    let mut reply = public_of(ephemeral).to_vec();
    state.mix_hash(&reply);
    state.mix_key(&x25519(ephemeral, hub_ephemeral));
    let (ciphertext, secret) = encapsulation.encapsulate_deterministic(&randomness.into());
    let mut ciphertext = ciphertext.to_vec();
    alter(&mut ciphertext);
    reply.extend(state.encrypt(&ciphertext));
    state.mix_key(&secret);
    state.mix_key(&x25519(ephemeral, hub_public));
    reply.extend(state.encrypt(&[]));
    Some(Answered {
        reply,
        hub_public,
        transport: state.transport(false),
    })
}

/// One direction's unit key and the counter of its next unit. A stand-in
/// may set either, to send what the link code never would.
pub struct Direction {
    pub key: [u8; 32],
    pub counter: u64,
}

/// One end's unit encryption once the handshake is over.
pub struct Transport {
    /// The handshake hash both ends reached.
    pub handshake_hash: [u8; 32],
    pub send: Direction,
    pub receive: Direction,
}

impl Transport {
    /// The ciphertext of this end's next unit. The associated data is empty.
    pub fn seal(&mut self, plaintext: &[u8]) -> Vec<u8> {
        let ciphertext = encrypt(&self.send.key, self.send.counter, &[], plaintext);
        self.send.counter += 1;
        ciphertext
    }

    /// The plaintext of the other end's next unit, or nothing when it does
    /// not decrypt.
    pub fn open(&mut self, ciphertext: &[u8]) -> Option<Vec<u8>> {
        let plaintext = decrypt(&self.receive.key, self.receive.counter, &[], ciphertext)?;
        self.receive.counter += 1;
        Some(plaintext)
    }
}
