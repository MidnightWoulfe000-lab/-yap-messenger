#!/usr/bin/env python3
"""Independent vectors for the profile backup formats (spec version 1.3, sections 3, 5 and 9).

Pure Python, standard library only: SHA-256, HMAC and HKDF come from hashlib/hmac; XChaCha20-Poly1305
and the X25519 public key are written out here from RFC 8439 and RFC 7748 so that no Rust code is
involved. Run it from this directory and it rewrites the files the Rust test `backup_vectors.rs`
compares against. A second implementation can check itself with these files.
"""
import hashlib, hmac, struct

ALPHABET = "0123456789ABCDEFGHJKMNPQRSTVWXYZ"


# ---- HKDF-SHA256 -------------------------------------------------------------------------
def hkdf(ikm, salt, info, n=32):
    prk = hmac.new(salt, ikm, hashlib.sha256).digest()
    out, t, i = b"", b"", 1
    while len(out) < n:
        t = hmac.new(prk, t + info + bytes([i]), hashlib.sha256).digest()
        out += t
        i += 1
    return out[:n]


# ---- ChaCha20 / HChaCha20 / Poly1305 / XChaCha20-Poly1305 ---------------------------------
M = 0xFFFFFFFF


def rotl(v, n):
    return ((v << n) & M) | (v >> (32 - n))


def qr(s, a, b, c, d):
    s[a] = (s[a] + s[b]) & M; s[d] = rotl(s[d] ^ s[a], 16)
    s[c] = (s[c] + s[d]) & M; s[b] = rotl(s[b] ^ s[c], 12)
    s[a] = (s[a] + s[b]) & M; s[d] = rotl(s[d] ^ s[a], 8)
    s[c] = (s[c] + s[d]) & M; s[b] = rotl(s[b] ^ s[c], 7)


CONST = [0x61707865, 0x3320646E, 0x79622D32, 0x6B206574]


def rounds(s):
    for _ in range(10):
        qr(s, 0, 4, 8, 12); qr(s, 1, 5, 9, 13); qr(s, 2, 6, 10, 14); qr(s, 3, 7, 11, 15)
        qr(s, 0, 5, 10, 15); qr(s, 1, 6, 11, 12); qr(s, 2, 7, 8, 13); qr(s, 3, 4, 9, 14)


def chacha_block(key, counter, nonce12):
    init = CONST + list(struct.unpack("<8I", key)) + [counter] + list(struct.unpack("<3I", nonce12))
    s = init[:]
    rounds(s)
    return struct.pack("<16I", *[(a + b) & M for a, b in zip(s, init)])


def hchacha(key, nonce16):
    s = CONST + list(struct.unpack("<8I", key)) + list(struct.unpack("<4I", nonce16))
    rounds(s)
    return struct.pack("<8I", *(s[0:4] + s[12:16]))


def chacha_xor(key, counter, nonce12, data):
    out = bytearray()
    for i in range(0, len(data), 64):
        block = chacha_block(key, counter + i // 64, nonce12)
        out += bytes(x ^ y for x, y in zip(data[i:i + 64], block))
    return bytes(out)


def poly1305(key, msg):
    r = int.from_bytes(key[:16], "little") & 0x0FFFFFFC0FFFFFFC0FFFFFFC0FFFFFFF
    s = int.from_bytes(key[16:], "little")
    p = (1 << 130) - 5
    acc = 0
    for i in range(0, len(msg), 16):
        n = int.from_bytes(msg[i:i + 16] + b"\x01", "little")
        acc = ((acc + n) * r) % p
    return ((acc + s) & ((1 << 128) - 1)).to_bytes(16, "little")


def pad16(b):
    return b + b"\x00" * (-len(b) % 16)


def xchacha_seal(key, nonce24, aad, plain):
    sub = hchacha(key, nonce24[:16])
    n12 = b"\x00" * 4 + nonce24[16:]
    otk = chacha_block(sub, 0, n12)[:32]
    ct = chacha_xor(sub, 1, n12, plain)
    mac = poly1305(otk, pad16(aad) + pad16(ct) + struct.pack("<QQ", len(aad), len(ct)))
    return ct + mac


# ---- X25519 public key (RFC 7748) ---------------------------------------------------------
P = 2**255 - 19


def x25519_public(sk):
    k = bytearray(sk); k[0] &= 248; k[31] &= 127; k[31] |= 64
    k = int.from_bytes(k, "little")
    x1, x2, z2, x3, z3, swap = 9, 1, 0, 9, 1, 0
    for t in range(254, -1, -1):
        kt = (k >> t) & 1
        swap ^= kt
        if swap:
            x2, x3, z2, z3 = x3, x2, z3, z2
        swap = kt
        a = (x2 + z2) % P; aa = a * a % P; b = (x2 - z2) % P; bb = b * b % P
        e = (aa - bb) % P; c = (x3 + z3) % P; d = (x3 - z3) % P
        da = d * a % P; cb = c * b % P
        x3 = (da + cb) ** 2 % P; z3 = x1 * ((da - cb) ** 2) % P
        x2 = aa * bb % P; z2 = e * (aa + 121665 * e) % P
    if swap:
        x2, x3, z2, z3 = x3, x2, z3, z2
    return (x2 * pow(z2, P - 2, P) % P).to_bytes(32, "little")


# ---- recovery code ------------------------------------------------------------------------
symbols = (ALPHABET + ALPHABET[:28]).encode()
assert len(symbols) == 60
digest = hashlib.sha256(b"Yap recovery code check v1\x00" + symbols).digest()
bits20 = int.from_bytes(digest[:3], "big") >> 4
check = "".join(ALPHABET[(bits20 >> (15 - 5 * i)) & 31] for i in range(4))
shown = "-".join((symbols.decode() + check)[i:i + 4] for i in range(0, 64, 4))
root = hkdf(symbols, b"Yap backup root salt v1", b"Yap backup root key v1")

# ---- a container --------------------------------------------------------------------------
salt = bytes(range(16))
nonce = bytes(range(100, 124))
body = bytes(i % 251 for i in range(4096))
header = b"YBS1" + bytes([1, 2, 1, 0]) + salt + nonce + struct.pack(">I", len(body))
assert len(header) == 52
key = hkdf(root, salt, b"Yap backup key v1\x00" + header)
container = header + xchacha_seal(key, nonce, header, body)
header1 = b"YBS1" + bytes([1, 1, 1, 0]) + salt + nonce + struct.pack(">I", len(body))
key1 = hkdf(symbols, salt, b"Yap backup key v1\x00" + header1)
container1 = header1 + xchacha_seal(key1, nonce, header1, body)


# ---- a YBK1 body (no groups: group bundles hold random Kyber keys) ------------------------
def lp(s):
    return bytes([len(s.encode())]) + s.encode()


own_sk = bytes([7] * 32)
own_pk = b"\x05" + x25519_public(own_sk)
f1_pk = b"\x05" + x25519_public(bytes([8] * 32))
f2_pk = b"\x05" + x25519_public(bytes([9] * 32))


def cid(pk):
    return hashlib.sha256(pk).digest()


created = 1_800_000_000_000
week = created // 604_800_000
b = b"YBK1" + bytes([1, 0]) + struct.pack(">QQQ", created, 7, 1_799_999_000) + bytes(range(16, 32))
b += own_pk + own_sk + lp("Ravi") + struct.pack(">I", 5) + b"photo" + bytes([1])
b += struct.pack(">H", 2)
b += f1_pk + lp("Asha") + bytes([1]) + struct.pack(">Q", 1_799_000_000_000) + bytes([0x31] * 32) + struct.pack(">Q", week)
b += f2_pk + lp("Ben") + bytes([0]) + struct.pack(">Q", 1_799_100_000_000) + bytes([0x32] * 32) + struct.pack(">Q", week - 1)
b += struct.pack(">H", 0)  # groups
b += bytes([1]) + bytes([1]) + cid(f1_pk)  # one pin
b += struct.pack(">H", 1) + bytes([1]) + cid(f2_pk)  # one archived
b += struct.pack(">H", 1) + bytes([1]) + cid(f1_pk) + struct.pack(">Q", 0xFFFFFFFFFFFFFFFF)  # one mute, always
b += bytes([1]) + lp("Close") + struct.pack(">H", 2) + bytes([1]) + cid(f1_pk) + bytes([1]) + cid(f2_pk)
fixed = len(b) + 2
pad = (4096 - fixed % 4096) % 4096
b += struct.pack(">H", pad) + b"\x00" * pad
assert len(b) % 4096 == 0
ybk = b

# ---- YNP1 messages with fixed fields -------------------------------------------------------
recipient = f1_pk
bundle = bytes([3]) * 1784  # arbitrary 1,784 bytes: the vector is about the layout and the digest
sig = bytes([0x5A] * 64)
notice = b"YNP1" + bytes([1]) + struct.pack(">QQ", 1_800_000_000, created) + recipient + bytes([0x44] * 16) + bundle + bytes([0x55] * 16)
signing = b"Yap new phone notice v1\x00" + notice
notice += sig
assert len(notice) == 1934
ndigest = hashlib.sha256(b"Yap new phone notice digest v1\x00" + notice).digest()
reply = b"YNP1" + bytes([2]) + struct.pack(">Q", 1_800_000_000) + ndigest + bytes([0x66] * 16) + struct.pack(">Q", created + 5)
rsigning = b"Yap new phone reply v1\x00" + reply
reply += sig
assert len(reply) == 133
third = b"YNP1" + bytes([3]) + notice
assert len(third) == 1939

out = {
    "code-shown.txt": shown, "code-check.txt": check, "code-root.hex": root.hex(),
    "container-kdf2.hex": container.hex(), "container-kdf1.hex": container1.hex(),
    "container-key-kdf2.hex": key.hex(),
    "ybk1-body.hex": ybk.hex(), "ybk1-body.sha256": hashlib.sha256(ybk).hexdigest(),
    "ynp1-notice.hex": notice.hex(), "ynp1-notice-signing.hex": signing.hex(),
    "ynp1-digest.hex": ndigest.hex(), "ynp1-reply.hex": reply.hex(),
    "ynp1-reply-signing.hex": rsigning.hex(), "ynp1-superseded.hex": third.hex(),
    "own-public.hex": own_pk.hex(),
}
for name, text in out.items():
    with open(name, "w") as f:
        f.write(text + "\n")
print("wrote", len(out), "files")


# ---- the group vector: parsed here independently (spec 3.3, 3.4, version 1.4 and later) ------
# `ybk1-group-body.hex` is written once by the Rust test `regenerate_the_group_vector` (a group
# bundle holds random post-quantum keys, which this script cannot build). This part reads it back
# byte by byte, with its own offsets, and checks every field of the rejoin record, including the
# own fallback inbox key that sits straight after the own name.
def check_group_vector(path="ybk1-group-body.hex"):
    try:
        raw = bytes.fromhex(open(path).read().strip())
    except FileNotFoundError:
        print("no", path, "(run the Rust generator first)")
        return
    pos = 0

    def take(n):
        nonlocal pos
        v = raw[pos:pos + n]
        assert len(v) == n, "short read at %d" % pos
        pos += n
        return v

    def u8():
        return take(1)[0]

    def u16():
        return struct.unpack(">H", take(2))[0]

    assert take(4) == b"YBK1" and u8() == 1
    pair_secrets = u8() == 0  # flag 0 means friend records carry pair secrets
    take(24)  # created, counter, epoch
    take(16)  # backup id
    take(33 + 32)  # identity public and private
    take(u8())  # name
    take(struct.unpack(">I", take(4))[0])  # photo
    take(1)  # hide-names flag
    for _ in range(u16()):  # friends
        take(33); take(u8()); take(1); take(8)
        if pair_secrets:
            take(32 + 8)
    assert u16() == 1, "one group"
    take(16)  # group id
    name = take(u8())
    desc = take(u16())
    own_name = take(u8())
    own_fallback = take(32)
    assert own_name == b"Ravi G", own_name
    assert own_fallback == bytes([0x77] * 32), "own fallback key straight after the own name"
    assert own_fallback != bytes(32), "never all zero"
    heads = u8()
    assert 1 <= heads <= 16 and take(32 * heads)
    rn = u8()
    assert 1 <= rn <= 8
    for _ in range(rn):
        member = take(33)
        assert member[0] == 0x05
        take(1784)
        take(32)
    record_len = 16 + 1 + len(name) + 2 + len(desc) + 1 + len(own_name) + 32 + 1 + 32 * heads + 1 + rn * (33 + 1784 + 32)
    assert u8() == 0  # pins
    assert u16() == 0 and u16() == 0  # archived, mutes
    assert u8() == 0  # tabs
    pad = u16()
    assert take(pad) == bytes(pad) and pos == len(raw) and len(raw) % 4096 == 0
    print("group vector ok: record of", record_len, "bytes, own fallback key at its place")


check_group_vector()
