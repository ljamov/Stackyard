#!/usr/bin/env python3
"""Sign update files from their BLAKE2b-512 hashes with the updater key.

Stackyard Pro's installers are built in its private repository, which does
not hold the updater key's password. The Sign updates workflow runs this
script with the key from this repository's secrets. It is given only file
names and hashes, never the files, and prints signatures in the format
`tauri signer sign` writes (.sig files): minisign signatures of the prehashed
file, which the app's updater checks against the public key in
tauri.conf.json.

Usage: TAURI_SIGNING_PRIVATE_KEY=... TAURI_SIGNING_PRIVATE_KEY_PASSWORD=... \
  sign-update.py <file name> <blake2b-512 hex> [<file name> <hex> ...]
Prints one line per file: <file name> <signature as base64>.
"""

import base64
import hashlib
import os
import sys
import time

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey


def scrypt_params(opslimit, memlimit):
    """libsodium's crypto_pwhash_scryptsalsa208sha256 parameter choice."""
    opslimit = max(opslimit, 32768)
    r = 8
    if opslimit < memlimit // 32:
        p = 1
        max_n = opslimit // (r * 4)
        n_log2 = 1
        while n_log2 < 63 and (1 << n_log2) <= max_n // 2:
            n_log2 += 1
    else:
        max_n = memlimit // (r * 128)
        n_log2 = 1
        while n_log2 < 63 and (1 << n_log2) <= max_n // 2:
            n_log2 += 1
        max_rp = min((opslimit // 4) // (1 << n_log2), 0x3FFFFFFF)
        p = max_rp // r
    return 1 << n_log2, r, p


def load_key(text, password):
    """Returns (key id, Ed25519 private key) from a minisign secret key box."""
    if not text.lstrip().startswith("untrusted comment:"):
        text = base64.b64decode(text.strip()).decode()
    lines = [line for line in text.splitlines() if line.strip()]
    blob = base64.b64decode(lines[1])
    sig_alg, kdf_alg, chk_alg = blob[0:2], blob[2:4], blob[4:6]
    if sig_alg != b"Ed" or chk_alg != b"B2":
        sys.exit("not a minisign secret key")
    salt = blob[6:38]
    opslimit = int.from_bytes(blob[38:46], "little")
    memlimit = int.from_bytes(blob[46:54], "little")
    keynum = blob[54:158]
    if kdf_alg == b"Sc":
        n, r, p = scrypt_params(opslimit, memlimit)
        stream = hashlib.scrypt(
            password.encode(), salt=salt, n=n, r=r, p=p,
            maxmem=2 * 128 * r * n + 1024 * 1024, dklen=len(keynum),
        )
        keynum = bytes(a ^ b for a, b in zip(keynum, stream))
    elif kdf_alg != b"\0\0":
        sys.exit("unknown key encryption")
    key_id, secret, checksum = keynum[0:8], keynum[8:72], keynum[72:104]
    if hashlib.blake2b(sig_alg + key_id + secret, digest_size=32).digest() != checksum:
        sys.exit("wrong password for the updater key")
    return key_id, Ed25519PrivateKey.from_private_bytes(secret[:32])


def sign(key_id, key, name, digest):
    signature = key.sign(digest)
    trusted = f"timestamp:{int(time.time())}\tfile:{name}"
    global_signature = key.sign(signature + trusted.encode())
    text = (
        "untrusted comment: signature from tauri secret key\n"
        + base64.b64encode(b"ED" + key_id + signature).decode() + "\n"
        + "trusted comment: " + trusted + "\n"
        + base64.b64encode(global_signature).decode() + "\n"
    )
    return base64.b64encode(text.encode()).decode()


def main(args):
    if not args or len(args) % 2:
        sys.exit(__doc__)
    key_id, key = load_key(
        os.environ["TAURI_SIGNING_PRIVATE_KEY"],
        os.environ.get("TAURI_SIGNING_PRIVATE_KEY_PASSWORD", ""),
    )
    for name, hex_digest in zip(args[0::2], args[1::2]):
        if "/" in name or "\\" in name or "\t" in name or "\n" in name:
            sys.exit(f"bad file name: {name!r}")
        digest = bytes.fromhex(hex_digest)
        if len(digest) != 64:
            sys.exit(f"{name}: a BLAKE2b-512 hash is 128 hex digits")
        print(name, sign(key_id, key, name, digest))


if __name__ == "__main__":
    main(sys.argv[1:])
