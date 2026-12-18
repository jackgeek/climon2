import base64, sys, hashlib
# make copy of n bytes: numbered lines so that a cut is visible; write copy and the OSC 52 sequence
n = int(sys.argv[1]); out = sys.argv[2]
buf = bytearray(); i = 0
while len(buf) < n:
    buf += b"%09d climon2 clipboard trial line\n" % i; i += 1
copy = bytes(buf[:n])
open(out + ".copy", "wb").write(copy)
seq = b"\x1b]52;c;" + base64.b64encode(copy) + b"\x07"
open(out + ".seq", "wb").write(seq)
print(n, "copy bytes; write", len(seq), "bytes; OSC string", len(seq) - 3, "sha", hashlib.sha256(copy).hexdigest()[:12])
