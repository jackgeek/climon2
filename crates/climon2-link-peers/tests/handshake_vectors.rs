//! SEC-08: the link peers' own handshake gives the bytes of climon2's
//! frozen vectors, which the independent reference computed
//! (`climon2-link/tests/vectors/handshake_reference.py`). The link crate,
//! this handshake and the reference must then agree byte for byte.

use climon2_link_peers::handshake::{self, Hub, answer, answer_with, public_of};
use std::collections::BTreeMap;

/// The vectors of the vector file: each title's named bytes. The layout is
/// in the file's header.
fn vectors() -> BTreeMap<String, BTreeMap<String, Vec<u8>>> {
    let text = include_str!("../../climon2-link/tests/vectors/handshake_vectors.txt");
    let mut vectors: BTreeMap<String, BTreeMap<String, Vec<u8>>> = BTreeMap::new();
    let (mut title, mut name) = (String::new(), String::new());
    for line in text.lines() {
        if line.trim().is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix('[') {
            title = rest.trim_end().trim_end_matches(']').to_owned();
            vectors.insert(title.clone(), BTreeMap::new());
        } else if line.starts_with(' ') {
            let text = line.trim();
            let digit = |at: usize| u8::from_str_radix(&text[at..at + 2], 16).expect("hex");
            let bytes = (0..text.len()).step_by(2).map(digit);
            let vector = vectors.get_mut(&title).expect("a title before its values");
            vector
                .get_mut(&name)
                .expect("a name before its bytes")
                .extend(bytes);
        } else {
            name = line.trim().to_owned();
            let vector = vectors.get_mut(&title).expect("a title before its values");
            vector.insert(name.clone(), Vec::new());
        }
    }
    vectors
}

fn key<const N: usize>(vector: &BTreeMap<String, Vec<u8>>, name: &str) -> [u8; N] {
    vector[name][..]
        .try_into()
        .expect("a value of its fixed size")
}

/// The whole connection's inputs, which the two failure vectors share.
struct Connection {
    prologue: Vec<u8>,
    hub_static: [u8; 32],
    relay_static: [u8; 32],
    hub_draws: ([u8; 32], [u8; 64]),
    relay_draws: ([u8; 32], [u8; 32]),
}

fn connection(vector: &BTreeMap<String, Vec<u8>>) -> Connection {
    Connection {
        prologue: [&vector["request"][..], &vector["reply"]].concat(),
        hub_static: key(vector, "hub_static"),
        relay_static: key(vector, "relay_static"),
        hub_draws: (key(vector, "hub_draw_1"), key(vector, "hub_draw_2")),
        relay_draws: (key(vector, "relay_draw_1"), key(vector, "relay_draw_2")),
    }
}

/// `message` without its Length field, which must state its size.
fn unframed(message: &[u8]) -> &[u8] {
    let (length, message) = message.split_at(2);
    assert_eq!(
        usize::from(u16::from_be_bytes([length[0], length[1]])),
        message.len()
    );
    message
}

#[test]
fn sec_08_the_peers_handshake_gives_the_module_level_vector() {
    let vector = &vectors()["module"];
    let relay_public = public_of(key(vector, "relay_static"));
    assert_eq!(relay_public[..], vector["relay_public"]);
    let (hub, initiation) = Hub::begin(
        &vector["prologue"],
        key(vector, "hub_static"),
        relay_public,
        key(vector, "hub_ephemeral"),
        key(vector, "ml_kem_seed"),
    );
    assert_eq!(initiation.len(), handshake::INITIATION);
    assert_eq!(initiation, vector["initiation"]);
    let answered = answer(
        &vector["prologue"],
        key(vector, "relay_static"),
        key(vector, "relay_ephemeral"),
        key(vector, "ml_kem_randomness"),
        &initiation,
    )
    .expect("an initiation the relay answers");
    assert_eq!(answered.reply.len(), handshake::REPLY);
    assert_eq!(answered.reply, vector["reply"]);
    assert_eq!(answered.hub_public[..], vector["hub_public"]);
    let mut relay = answered.transport;
    let mut hub = hub
        .finish(&answered.reply)
        .expect("a reply the hub monitor accepts");
    assert_eq!(hub.handshake_hash[..], vector["handshake_hash"]);
    assert_eq!(relay.handshake_hash[..], vector["handshake_hash"]);
    for unit in ["hub_unit_1", "relay_unit_1", "hub_unit_2", "relay_unit_2"] {
        let (sender, receiver) = match unit.starts_with("hub") {
            true => (&mut hub, &mut relay),
            false => (&mut relay, &mut hub),
        };
        let plaintext = &vector[&format!("{unit}_plaintext")];
        let message = sender.seal(plaintext);
        assert_eq!(message, vector[unit], "{unit}");
        assert_eq!(receiver.open(&message).as_ref(), Some(plaintext), "{unit}");
    }
}

#[test]
fn sec_08_the_peers_handshake_gives_the_whole_connection_vector() {
    let vector = &vectors()["connection"];
    let inputs = connection(vector);
    let relay_public = public_of(inputs.relay_static);
    let (hub, initiation) = Hub::begin(
        &inputs.prologue,
        inputs.hub_static,
        relay_public,
        inputs.hub_draws.0,
        inputs.hub_draws.1,
    );
    assert_eq!(initiation, unframed(&vector["initiation"]));
    let answered = answer(
        &inputs.prologue,
        inputs.relay_static,
        inputs.relay_draws.0,
        inputs.relay_draws.1,
        &initiation,
    )
    .expect("an initiation the relay answers");
    assert_eq!(answered.reply, unframed(&vector["handshake_reply"]));
    let mut relay = answered.transport;
    let mut hub = hub
        .finish(&answered.reply)
        .expect("a reply the hub monitor accepts");
    let hub_hello = unframed(&vector["hub_hello"]);
    assert_eq!(
        relay.open(hub_hello).map(|unit| hub.seal(&unit)),
        Some(hub_hello.to_vec())
    );
    let relay_hello = unframed(&vector["relay_hello"]);
    assert_eq!(
        hub.open(relay_hello).map(|unit| relay.seal(&unit)),
        Some(relay_hello.to_vec())
    );
}

/// Vector 3: every part of the initiation decrypts, and the relay still
/// gives no reply, because the key fails the FIPS 203 check.
#[test]
fn sec_08_the_peers_relay_gives_no_reply_to_a_bad_encapsulation_key() {
    let vectors = vectors();
    let inputs = connection(&vectors["connection"]);
    let vector = &vectors["bad encapsulation key"];
    let (_, initiation) = Hub::begin_with(
        &inputs.prologue,
        inputs.hub_static,
        public_of(inputs.relay_static),
        inputs.hub_draws.0,
        inputs.hub_draws.1,
        |encapsulation| encapsulation.copy_from_slice(&vector["encapsulation_key"]),
    );
    assert_eq!(initiation, unframed(&vector["initiation"]));
    let answered = answer(
        &inputs.prologue,
        inputs.relay_static,
        inputs.relay_draws.0,
        inputs.relay_draws.1,
        &initiation,
    );
    assert!(answered.is_none());
}

/// Vector 4: the altered ciphertext's part of the reply decrypts, and the
/// hub monitor still refuses the reply, on the payload's tag.
#[test]
fn sec_08_the_peers_hub_refuses_a_reply_with_an_altered_ciphertext() {
    let vectors = vectors();
    let inputs = connection(&vectors["connection"]);
    let vector = &vectors["altered ciphertext"];
    let (hub, initiation) = Hub::begin(
        &inputs.prologue,
        inputs.hub_static,
        public_of(inputs.relay_static),
        inputs.hub_draws.0,
        inputs.hub_draws.1,
    );
    let answered = answer_with(
        &inputs.prologue,
        inputs.relay_static,
        inputs.relay_draws.0,
        inputs.relay_draws.1,
        &initiation,
        |ciphertext| ciphertext.copy_from_slice(&vector["ciphertext"]),
    )
    .expect("an initiation the relay answers");
    assert_eq!(answered.reply, unframed(&vector["handshake_reply"]));
    assert!(hub.finish(&answered.reply).is_none());
}

#[test]
fn a_message_of_another_size_or_with_one_bit_changed_is_refused() {
    let vector = &vectors()["connection"];
    let inputs = connection(vector);
    let begin = || {
        Hub::begin(
            &inputs.prologue,
            inputs.hub_static,
            public_of(inputs.relay_static),
            inputs.hub_draws.0,
            inputs.hub_draws.1,
        )
    };
    let answer = |initiation: &[u8]| {
        answer(
            &inputs.prologue,
            inputs.relay_static,
            inputs.relay_draws.0,
            inputs.relay_draws.1,
            initiation,
        )
    };
    let (_, initiation) = begin();
    let reply = answer(&initiation)
        .expect("an initiation the relay answers")
        .reply;
    assert!(answer(&initiation[1..]).is_none());
    assert!(begin().0.finish(&reply[1..]).is_none());
    // One bit in each field of each message.
    for at in [0, 32, 32 + 1200, 32 + 1200 + 48] {
        let mut altered = initiation.clone();
        altered[at] ^= 1;
        assert!(answer(&altered).is_none(), "initiation byte {at}");
    }
    for at in [0, 32, 32 + 1104] {
        let mut altered = reply.clone();
        altered[at] ^= 1;
        assert!(begin().0.finish(&altered).is_none(), "reply byte {at}");
    }
    let mut hub = begin().0.finish(&reply).expect("the reply itself");
    let mut relay = answer(&initiation).expect("an answer").transport;
    let mut unit = hub.seal(b"unit");
    unit[0] ^= 1;
    assert!(relay.open(&unit).is_none());
}
