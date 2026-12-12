"""The independent reference for the pinned-key handshake (SEC-08).

No published vector exists for `Noise_IKhfs_25519+MLKEM768_ChaChaPoly_SHA256`,
so outside authority reaches climon2's handshake code in two steps. This
script proves itself against published answers, and its frozen bytes then
prove the Rust. It shares no code with the link crate or the `ml-kem` crate:
X25519 is written from RFC 7748, ChaCha20-Poly1305 from RFC 8439 and
ML-KEM-768 from FIPS 203, over Python integers and the standard library's
SHA-2, SHA-3 and HMAC. It is not for secrets and never ships.

    python3 -I handshake_reference.py           check everything
    python3 -I handshake_reference.py --write   and rewrite the vector file

It checks, in order, and stops at the first failure:

1. the published cacophony vector for `Noise_IK_25519_ChaChaPoly_SHA256`,
   with the two hybrid forward secrecy tokens (`e1`, `ekem1`) switched off;
2. all 80 of NIST's ACVP cases for ML-KEM-768, in `ml_kem_768_acvp.txt`;
3. that the four frozen vectors it computes are, byte for byte, the file
   `handshake_vectors.txt`, which the Rust tests read.

The handshake follows the "Pinned-key handshake" section of the link
protocol's README: Noise revision 34's operations, with `e1` after `es` in
the initiation and `ekem1` after `ee` in the reply.
"""
import hashlib, hmac, os, sys

HERE = os.path.dirname(os.path.abspath(__file__))
VECTORS = os.path.join(HERE, 'handshake_vectors.txt')
ACVP = os.path.join(HERE, 'ml_kem_768_acvp.txt')

# --- X25519 (RFC 7748) and ChaCha20-Poly1305 (RFC 8439) ---------------------

P = 2**255 - 19

def x25519(k, u):
    k = bytearray(k); k[0] &= 248; k[31] &= 127; k[31] |= 64
    k = int.from_bytes(k, 'little'); u = int.from_bytes(u, 'little') & ((1 << 255) - 1)
    x1, x2, z2, x3, z3, swap = u, 1, 0, u, 1, 0
    for t in reversed(range(255)):
        kt = (k >> t) & 1; swap ^= kt
        if swap: x2, x3, z2, z3 = x3, x2, z3, z2
        swap = kt
        A = x2 + z2; AA = A * A; B = x2 - z2; BB = B * B; E = AA - BB
        C = x3 + z3; D = x3 - z3; DA = D * A; CB = C * B
        x3 = (DA + CB) ** 2 % P; z3 = x1 * (DA - CB) ** 2 % P
        x2 = AA * BB % P; z2 = E * (AA + 121665 * E) % P
    if swap: x2, x3, z2, z3 = x3, x2, z3, z2
    return (x2 * pow(z2, P - 2, P) % P).to_bytes(32, 'little')

def pub(k): return x25519(k, (9).to_bytes(32, 'little'))

def rotl(v, c): return ((v << c) & 0xffffffff) | (v >> (32 - c))

def qr(s, a, b, c, d):
    s[a] = (s[a] + s[b]) & 0xffffffff; s[d] = rotl(s[d] ^ s[a], 16)
    s[c] = (s[c] + s[d]) & 0xffffffff; s[b] = rotl(s[b] ^ s[c], 12)
    s[a] = (s[a] + s[b]) & 0xffffffff; s[d] = rotl(s[d] ^ s[a], 8)
    s[c] = (s[c] + s[d]) & 0xffffffff; s[b] = rotl(s[b] ^ s[c], 7)

def block(key, counter, nonce):
    s = [0x61707865, 0x3320646e, 0x79622d32, 0x6b206574]
    s += [int.from_bytes(key[i:i+4], 'little') for i in range(0, 32, 4)]
    s += [counter] + [int.from_bytes(nonce[i:i+4], 'little') for i in range(0, 12, 4)]
    w = s[:]
    for _ in range(10):
        qr(w,0,4,8,12); qr(w,1,5,9,13); qr(w,2,6,10,14); qr(w,3,7,11,15)
        qr(w,0,5,10,15); qr(w,1,6,11,12); qr(w,2,7,8,13); qr(w,3,4,9,14)
    return b''.join(((w[i] + s[i]) & 0xffffffff).to_bytes(4, 'little') for i in range(16))

def chacha(key, counter, nonce, data):
    out = bytearray()
    for i in range(0, len(data), 64):
        ks = block(key, counter + i // 64, nonce)
        out += bytes(a ^ b for a, b in zip(data[i:i+64], ks))
    return bytes(out)

def poly1305(key, msg):
    r = int.from_bytes(key[:16], 'little') & 0x0ffffffc0ffffffc0ffffffc0fffffff
    s = int.from_bytes(key[16:], 'little'); a = 0; p = (1 << 130) - 5
    for i in range(0, len(msg), 16):
        n = int.from_bytes(msg[i:i+16] + b'\x01', 'little')
        a = (a + n) * r % p
    return ((a + s) & ((1 << 128) - 1)).to_bytes(16, 'little')

def pad16(b): return b'\x00' * (-len(b) % 16)

def seal(key, n, ad, pt):
    nonce = b'\x00' * 4 + n.to_bytes(8, 'little')
    otk = block(key, 0, nonce)[:32]
    ct = chacha(key, 1, nonce, pt)
    mac = ad + pad16(ad) + ct + pad16(ct) + len(ad).to_bytes(8, 'little') + len(ct).to_bytes(8, 'little')
    return ct + poly1305(otk, mac)

def open_(key, n, ad, ct):
    """The plaintext, or None when the tag is not this ciphertext's."""
    pt = chacha(key, 1, b'\x00' * 4 + n.to_bytes(8, 'little'), ct[:-16])
    return pt if len(ct) >= 16 and seal(key, n, ad, pt) == ct else None

# --- ML-KEM-768 (FIPS 203) --------------------------------------------------
# `keygen`, `encaps` and `decaps` are the standard's ML-KEM.KeyGen_internal,
# Encaps_internal and Decaps_internal; `ek_ok` and `dk_ok` are its input
# checks for an encapsulation key and a decapsulation key.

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

# --- Noise revision 34, with the two hybrid forward secrecy tokens ----------

def sha(b): return hashlib.sha256(b).digest()
def hm(k, b): return hmac.new(k, b, hashlib.sha256).digest()
def hkdf(ck, ikm):
    t = hm(ck, ikm); o1 = hm(t, b'\x01'); o2 = hm(t, o1 + b'\x02'); return o1, o2

class Sym:
    """One end's handshake hash, chaining key, key and counter."""
    def __init__(self, name, prologue):
        self.h = name.ljust(32, b'\x00') if len(name) <= 32 else sha(name)
        self.ck = self.h; self.k = None; self.n = 0
        self.mix_hash(prologue)
    def mix_hash(self, d): self.h = sha(self.h + d)
    def mix_key(self, ikm): self.ck, self.k = hkdf(self.ck, ikm); self.n = 0
    def enc(self, pt):
        c = seal(self.k, self.n, self.h, pt); self.n += 1
        self.mix_hash(c); return c
    def dec(self, c):
        pt = open_(self.k, self.n, self.h, c); self.n += 1
        self.mix_hash(c); return pt
    def split(self): return hkdf(self.ck, b'')

IK = b'Noise_IK_25519_ChaChaPoly_SHA256'
HYBRID = b'Noise_IKhfs_25519+MLKEM768_ChaChaPoly_SHA256'
assert len(HYBRID) == 44

class Stopped(Exception):
    """An end ended the handshake: `who` stopped, after `messages` were sent."""
    def __init__(self, who, why, messages, facts):
        self.who, self.why, self.messages, self.facts = who, why, messages, facts

def handshake(name, prologue, i_s, i_e, r_s, r_e, payloads, seed=None, m=None,
              spoil_ek=None, spoil_ct=None):
    """One handshake, each end doing its own computation on what the other
    sent. `seed` and `m` are the hub monitor's ML-KEM key seed and the relay's
    encapsulation randomness; without them the two ML-KEM tokens are off and
    the pattern is plain `IK`. `spoil_ek` and `spoil_ct` change the
    encapsulation key or the ciphertext before its sender encrypts it.
    Returns both messages, the handshake hash, the two unit keys and what
    each end learned."""
    hybrid = seed is not None
    ini, res = Sym(name, prologue), Sym(name, prologue)
    rs = pub(r_s); ini.mix_hash(rs); res.mix_hash(rs)

    # The initiation, as the hub monitor writes it: e, es, e1, s, ss.
    e = pub(i_e); m1 = e
    ini.mix_hash(e); ini.mix_key(x25519(i_e, rs))
    if hybrid:
        ek, dk = keygen(seed[:32], seed[32:])
        if spoil_ek: ek = spoil_ek(ek)
        m1 += ini.enc(ek)
    m1 += ini.enc(pub(i_s)); ini.mix_key(x25519(i_s, rs)); m1 += ini.enc(payloads[0])

    # The initiation, as the relay reads it.
    facts = {}
    got_e, at = m1[:32], 32
    res.mix_hash(got_e); res.mix_key(x25519(r_s, got_e))
    if hybrid:
        got_ek = res.dec(m1[at:at + 1200]); at += 1200
        if got_ek is None: raise Stopped('relay', 'encapsulation key tag', [m1], facts)
        facts['encapsulation_key'] = got_ek
    got_s = res.dec(m1[at:at + 48]); at += 48
    if got_s is None: raise Stopped('relay', 'static key tag', [m1], facts)
    res.mix_key(x25519(r_s, got_s))
    if res.dec(m1[at:]) != payloads[0]: raise Stopped('relay', 'payload tag', [m1], facts)
    if hybrid and not ek_ok(got_ek): raise Stopped('relay', 'encapsulation key check', [m1], facts)

    # The reply, as the relay writes it: e, ee, ekem1, se.
    re = pub(r_e); m2 = re
    res.mix_hash(re); res.mix_key(x25519(r_e, got_e))
    if hybrid:
        secret, ct = encaps(got_ek, m)
        if spoil_ct: ct = spoil_ct(ct)
        m2 += res.enc(ct); res.mix_key(secret)
        facts['relay_secret'] = secret
    res.mix_key(x25519(r_e, got_s)); m2 += res.enc(payloads[1])

    # The reply, as the hub monitor reads it.
    got_re, at = m2[:32], 32
    ini.mix_hash(got_re); ini.mix_key(x25519(i_e, got_re))
    if hybrid:
        got_ct = ini.dec(m2[at:at + 1104]); at += 1104
        if got_ct is None: raise Stopped('hub', 'ciphertext tag', [m1, m2], facts)
        facts['ciphertext'] = got_ct
        facts['hub_secret'] = decaps(dk, got_ct); ini.mix_key(facts['hub_secret'])
    ini.mix_key(x25519(i_s, got_re))
    if ini.dec(m2[at:]) != payloads[1]: raise Stopped('hub', 'payload tag', [m1, m2], facts)

    assert ini.h == res.h and ini.split() == res.split()
    return m1, m2, ini.h, ini.split(), facts

def units(keys, plaintexts):
    """Transport messages under the two unit keys: the hub monitor sends the
    first, then the ends take turns. The associated data is empty."""
    n = [0, 0]; out = []
    for i, p in enumerate(plaintexts):
        way = i % 2
        out.append(seal(keys[way], n[way], b'', p)); n[way] += 1
    return out

# --- 1. The published Noise vector ------------------------------------------
# The `Noise_IK_25519_ChaChaPoly_SHA256` case of cacophony's vectors, as the
# `snow` crate carried it in `tests/vectors/cacophony.txt`.

CACOPHONY = {
    'prologue': '4a6f686e2047616c74',
    'init_static': 'e61ef9919cde45dd5f82166404bd08e38bceb5dfdfded0a34c8df7ed542214d1',
    'init_ephemeral': '893e28b9dc6ca8d611ab664754b8ceb7bac5117349a4439a6b0569da977c464a',
    'resp_static': '4a3acbfdb163dec651dfa3194dece676d437029c62a408b4c5ea9114246e4893',
    'resp_ephemeral': 'bbdb4cdbd309f1a1f2e1456967fe288cadd6f712d65dc7b7793d5e63da6b375b',
    'resp_public': '31e0303fd6418d2f8c0e78b91f22e8caed0fbe48656dcf4767e4834f701b8f62',
    'handshake_hash': '0b0f68fb0c27e03ce9b97565995ed4838cc0581b762ef72b062f6a546419fad7',
    'messages': [
        ('4c756477696720766f6e204d69736573',
         'ca35def5ae56cec33dc2036731ab14896bc4c75dbb07a61f879f8e3afa4c7944'
         '718da798efbcd91528520204f904b9bd6c7413dccdc214d951e15253e39987f1'
         '8146e8cd0873654207148333479d4d16c289f0294b29960a72f48e0b7bba2e89'
         '083169825e59642148d492020664ccf7'),
        ('4d757272617920526f746862617264',
         '95ebc60d2b1fa672c1f46a8aa265ef51bfe38e7ccb39ec5be34069f144808843'
         '5361e70b2ed446e6c9ec387d1d6b3b840f194e373979d241b203c4acafccf5'),
        ('462e20412e20486179656b',
         '050e9f3c8fac16b68dbce8f8c4bfbf6617c897f9ada4aa29aa19c8'),
        ('4361726c204d656e676572',
         '344233a6cabb7141d80f3da2fedc311d9646bbb0f505afe403a667'),
        ('4a65616e2d426170746973746520536179',
         '62cdeeb172ad7ade7aa7d9e069da5790f12331bfa00177787a1d0810c67dc3b2b4'),
        ('457567656e2042f6686d20766f6e2042617765726b',
         '029bead1b40992327044d409d9a1f3ad8f36c3c452775d557e18bbeb2e8dfcead32d514024'),
    ],
}

def check_cacophony():
    x = bytes.fromhex; v = CACOPHONY
    payloads = [x(p) for p, _ in v['messages']]
    assert pub(x(v['resp_static'])) == x(v['resp_public'])
    m1, m2, hh, keys, _ = handshake(IK, x(v['prologue']), x(v['init_static']),
                                    x(v['init_ephemeral']), x(v['resp_static']),
                                    x(v['resp_ephemeral']), payloads[:2])
    got = [m1, m2] + units(keys, payloads[2:])
    for index, (message, (_, want)) in enumerate(zip(got, v['messages'])):
        assert message.hex() == want, f'cacophony message {index}'
    assert hh.hex() == v['handshake_hash'], 'cacophony handshake hash'
    print('cacophony: the published Noise_IK_25519_ChaChaPoly_SHA256 vector is reproduced')

# --- The layout the vector file and the ACVP file share ---------------------

def parse(text):
    """The sections of a file: (title, {name: bytes or text}) in file order."""
    sections = []; name = None
    for line in text.splitlines():
        if not line.strip() or line.startswith('#'): continue
        if line.startswith('['):
            sections.append((line.strip()[1:-1], {})); name = None
        elif line[0] == ' ':
            sections[-1][1][name] += bytes.fromhex(line.strip())
        elif ' = ' in line:
            key, value = line.split(' = ', 1); sections[-1][1][key] = value.strip()
        else:
            name = line.strip(); sections[-1][1][name] = b''
    return sections

def entry(name, value):
    value = value.hex()
    return name + '\n' + ''.join(f'    {value[i:i+64]}\n' for i in range(0, len(value), 64))

# --- 2. NIST's ML-KEM-768 cases ---------------------------------------------

def check_acvp():
    counts = {}
    for title, v in parse(open(ACVP, encoding='ascii').read()):
        function = title.split()[0]; counts[function] = counts.get(function, 0) + 1
        passes = v.get('passes') == 'true'
        if function == 'keyGen':
            good = keygen(v['d'], v['z']) == (v['ek'], v['dk'])
        elif function == 'encapsulation':
            good = encaps(v['ek'], v['m']) == (v['k'], v['c'])
        elif function == 'decapsulation':
            # A modified ciphertext gives the implicit-rejection secret,
            # which is the `k` NIST records for it.
            good = decaps(v['dk'], v['c']) == v['k'] and passes == (v['reason'] == 'valid decapsulation')
        elif function == 'encapsulationKeyCheck':
            good = ek_ok(v['ek']) == passes
        elif function == 'decapsulationKeyCheck':
            good = dk_ok(v['dk']) == passes
        else:
            good = False
        assert good, f'ACVP case [{title}]'
    want = {'keyGen': 25, 'encapsulation': 25, 'decapsulation': 10,
            'encapsulationKeyCheck': 10, 'decapsulationKeyCheck': 10}
    assert counts == want, f'ACVP cases present: {counts}'
    print("ACVP: all 80 of NIST's ML-KEM-768 cases pass")

# --- 3. climon2's frozen vectors --------------------------------------------

def run(a, b): return bytes(range(a, b))
def framed(message): return len(message).to_bytes(2, 'big') + message

# The opening exchange of the protocol pages' examples; its transcript is the
# prologue of a link connection.
REQUEST = bytes.fromhex('63326c696e6b0d0a02010001') + bytes(14)
REPLY = bytes.fromhex('0100010100010000000000000000000000000000')
# The Hello page's example, monitor instance included; a relay's is zeros.
HUB_HELLO = bytes.fromhex('0100000005322e342e300000000561746c61730000000000100000'
                          '8f3a510ce7449b20d618a37f05bec2d1')
RELAY_HELLO = (b'\x01' + (5).to_bytes(4, 'big') + b'2.5.1' + (5).to_bytes(4, 'big')
               + b'forge' + bytes(4) + (16384).to_bytes(4, 'big') + bytes(16))
# The keys and the randomness of a whole connection. The static keys, the
# ephemeral keys and the opening exchange are those of the vector frozen
# before the handshake was hybrid.
CONNECTION = {
    'hub_static': bytes([0x11]) * 32, 'relay_static': bytes([0x22]) * 32,
    'hub_draw_1': run(0x40, 0x60), 'hub_draw_2': run(0x80, 0xc0),
    'relay_draw_1': run(0x60, 0x80), 'relay_draw_2': run(0xc0, 0xe0),
}

def connection(**spoil):
    c = CONNECTION
    return handshake(HYBRID, REQUEST + REPLY, c['hub_static'], c['hub_draw_1'],
                     c['relay_static'], c['relay_draw_1'], [b'', b''],
                     seed=c['hub_draw_2'], m=c['relay_draw_2'], **spoil)

def large_coefficient(ek):
    """`ek` with its first 12-bit coefficient set to 4095, above the modulus."""
    return bytes([0xff, ek[1] | 0x0f]) + ek[2:]

def flipped_bit(ct):
    return bytes([ct[0] ^ 1]) + ct[1:]

def module_vector():
    inputs = {
        'prologue': b'climon2 pinned-key handshake, module-level vector',
        'hub_static': run(0xa0, 0xc0), 'hub_ephemeral': run(0x80, 0xa0),
        'relay_static': run(0xc0, 0xe0), 'relay_ephemeral': run(0xe0, 0x100),
        'ml_kem_seed': run(0x00, 0x40), 'ml_kem_randomness': run(0x40, 0x60),
    }
    plaintexts = [b'the first unit from the hub monitor', b'the first unit from the relay',
                  b'', run(0, 100)]
    m1, m2, hh, keys, facts = handshake(
        HYBRID, inputs['prologue'], inputs['hub_static'], inputs['hub_ephemeral'],
        inputs['relay_static'], inputs['relay_ephemeral'], [b'', b''],
        seed=inputs['ml_kem_seed'], m=inputs['ml_kem_randomness'])
    assert len(m1) == 1296 and len(m2) == 1152
    assert facts['hub_secret'] == facts['relay_secret']
    sealed = units(keys, plaintexts)
    names = ['hub_unit_1', 'relay_unit_1', 'hub_unit_2', 'relay_unit_2']
    out = dict(inputs, hub_public=pub(inputs['hub_static']),
               relay_public=pub(inputs['relay_static']),
               initiation=m1, reply=m2, handshake_hash=hh)
    for name, plaintext, message in zip(names, plaintexts, sealed):
        out[name + '_plaintext'] = plaintext; out[name] = message
    return out

def connection_vector():
    m1, m2, _, keys, facts = connection()
    assert facts['hub_secret'] == facts['relay_secret']
    # Each Hello is one unit on stream 0: four bytes of stream, no flags.
    hellos = [bytes(5) + HUB_HELLO, bytes(5) + RELAY_HELLO]
    hub_hello, relay_hello = units(keys, hellos)
    c = CONNECTION
    return dict(c, hub_public=pub(c['hub_static']), relay_public=pub(c['relay_static']),
                request=REQUEST, reply=REPLY,
                initiation=framed(m1), handshake_reply=framed(m2),
                hub_hello=framed(hub_hello), relay_hello=framed(relay_hello))

def bad_key_vector():
    try: connection(spoil_ek=large_coefficient)
    except Stopped as stopped:
        # Every tag was good; only the FIPS 203 check stopped the relay.
        assert (stopped.who, stopped.why) == ('relay', 'encapsulation key check')
        (m1,) = stopped.messages
        assert len(m1) == 1296
        return {'encapsulation_key': stopped.facts['encapsulation_key'], 'initiation': framed(m1)}
    raise AssertionError('the relay answered a bad encapsulation key')

def altered_ciphertext_vector():
    try: connection(spoil_ct=flipped_bit)
    except Stopped as stopped:
        # The ciphertext's own tag was good. The hub monitor decapsulated the
        # implicit-rejection secret, so its key differs and the payload fails.
        assert (stopped.who, stopped.why) == ('hub', 'payload tag')
        facts = stopped.facts
        z = CONNECTION['hub_draw_2'][32:]
        assert facts['hub_secret'] == hashlib.shake_256(z + facts['ciphertext']).digest(32)
        assert facts['hub_secret'] != facts['relay_secret']
        return {'ciphertext': facts['ciphertext'], 'handshake_reply': framed(stopped.messages[1]),
                'relay_secret': facts['relay_secret'], 'hub_secret': facts['hub_secret']}
    raise AssertionError('the hub monitor accepted an altered ciphertext')

HEADER = """\
# climon2's frozen vectors for the pinned-key handshake (SEC-08),
# Noise_IKhfs_25519+MLKEM768_ChaChaPoly_SHA256.
#
# Computed by handshake_reference.py, which shares no code with the link
# crate. `python3 -I handshake_reference.py --write` rewrites this file, and
# CI fails when the script's output differs from it. Do not edit it by hand.
#
# Layout: `[title]` starts a vector. A name alone on a line is followed by
# its bytes as indented lines of hex; a name with no bytes is empty.
#
# The fixed ML-KEM draws. Each end draws twice from its caller's randomness.
# The hub monitor draws 32 bytes of X25519 ephemeral private key, then the
# 64-byte ML-KEM key seed, FIPS 203's `d` then `z`. The relay draws 32 bytes
# of X25519 ephemeral private key, then 32 bytes of encapsulation randomness,
# FIPS 203's `m`. In [module] the seed is the bytes 00 to 3f and the
# encapsulation randomness the bytes 40 to 5f. In the three connection
# vectors the seed is the bytes 80 to bf and the encapsulation randomness
# the bytes c0 to df.
"""
NOTES = {
    'module': """\
# The handshake alone. The keys are private keys. The two messages have no
# Length field and their payloads are empty. The four units are transport
# messages with empty associated data, sent in the order written: each
# direction's first has counter 0 and its second counter 1.
""",
    'connection': """\
# A whole link connection as it is on the wire, Length fields included. The
# prologue is `request` then `reply`, the opening exchange of the protocol
# pages' examples. `hub_draw_1` and `hub_draw_2` are the hub monitor's two
# draws in order, `relay_draw_1` and `relay_draw_2` the relay's. Each Hello
# is one unit on stream 0: the hub monitor's is the Hello page's example, the
# relay's is `2.5.1`, `forge`, 16,384 and a monitor instance of 16 zero bytes.
""",
    'bad encapsulation key': """\
# The connection above, except that the hub monitor sends this encapsulation
# key: its own with the first coefficient set to 4095, above the modulus.
# Every part of the initiation decrypts. The key fails the check FIPS 203
# requires, so the relay ends the connection with no reply.
""",
    'altered ciphertext': """\
# The connection above, except that the relay flips the lowest bit of the
# ML-KEM ciphertext's first byte before it encrypts it, and goes on with its
# own secret. The ciphertext part of the reply decrypts. The hub monitor
# decapsulates the implicit-rejection secret, not the relay's, so the
# payload's tag fails and the dial fails.
""",
}

def vectors():
    made = {'module': module_vector(), 'connection': connection_vector(),
            'bad encapsulation key': bad_key_vector(),
            'altered ciphertext': altered_ciphertext_vector()}
    text = HEADER
    for title, values in made.items():
        text += f'\n{NOTES[title]}[{title}]\n' + ''.join(entry(n, v) for n, v in values.items())
    # The file reads back as what was written.
    assert parse(text) == [(title, values) for title, values in made.items()]
    return text

if __name__ == '__main__':
    check_cacophony()
    check_acvp()
    text = vectors()
    if sys.argv[1:] == ['--write']:
        open(VECTORS, 'w', encoding='ascii', newline='\n').write(text)
        print('vectors: handshake_vectors.txt is rewritten')
    else:
        frozen = open(VECTORS, encoding='ascii', newline='').read()
        if frozen != text:
            sys.exit('vectors: handshake_vectors.txt differs from what this script computes; '
                     'if the change is meant, rewrite the file with --write')
        print('vectors: handshake_vectors.txt is what this script computes')
