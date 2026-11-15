#!/usr/bin/env python3
"""Update signing for Toki releases (ed25519).

  keygen                     make a new update key: writes the PUBLIC key to
                             assets/update_key.pub and prints the PRIVATE seed once
                             (store it as the GitHub secret UPDATE_SIGNING_KEY; never commit it)
  pubkey                     print the public key of $UPDATE_SIGNING_KEY
  check                      fail if $UPDATE_SIGNING_KEY doesn't match assets/update_key.pub
  manifest --version V --tag T --repo OWNER/NAME --notes FILE --out latest.json \
           --asset macos-universal=PATH --asset windows-x86_64=PATH
                             write latest.json: url, size, sha256 and (with $UPDATE_SIGNING_KEY)
                             the base64 ed25519 signature of each asset's bytes

Needs: pip install cryptography
"""
import argparse
import base64
import datetime
import hashlib
import json
import os
import sys

from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PUB_FILE = os.path.join(ROOT, "assets", "update_key.pub")


def b64(b):
    return base64.b64encode(b).decode()


def load_key():
    seed = os.environ.get("UPDATE_SIGNING_KEY", "").strip()
    if not seed:
        return None
    raw = base64.b64decode(seed)
    if len(raw) != 32:
        sys.exit("UPDATE_SIGNING_KEY must be the base64 of a 32-byte ed25519 seed")
    return Ed25519PrivateKey.from_private_bytes(raw)


def pub_of(key):
    return b64(key.public_key().public_bytes(serialization.Encoding.Raw, serialization.PublicFormat.Raw))


def keygen(_):
    seed = os.urandom(32)
    key = Ed25519PrivateKey.from_private_bytes(seed)
    with open(PUB_FILE, "w") as f:
        f.write(pub_of(key) + "\n")
    print(f"public key written to {os.path.relpath(PUB_FILE, ROOT)} - commit it.\n")
    print("PRIVATE seed - save it as the GitHub secret UPDATE_SIGNING_KEY, then forget it:\n")
    print(b64(seed))
    print("\n(lose it and installed games can't verify new updates; leak it and others could sign updates)")


def pubkey(_):
    key = load_key() or sys.exit("UPDATE_SIGNING_KEY is not set")
    print(pub_of(key))


def check(_):
    key = load_key() or sys.exit("UPDATE_SIGNING_KEY is not set")
    committed = open(PUB_FILE).read().strip()
    if pub_of(key) != committed:
        sys.exit("UPDATE_SIGNING_KEY does not match assets/update_key.pub - games built from this "
                 "commit would reject the update. Run keygen again or fix the secret.")
    print("update key matches assets/update_key.pub")


def manifest(a):
    key = load_key()
    notes = open(a.notes).read().strip() if a.notes and os.path.exists(a.notes) else ""
    platforms = {}
    for spec in a.asset:
        plat, path = spec.split("=", 1)
        data = open(path, "rb").read()
        name = os.path.basename(path)
        platforms[plat] = {
            "url": f"https://github.com/{a.repo}/releases/download/{a.tag}/{name}",
            "size": len(data),
            "sha256": hashlib.sha256(data).hexdigest(),
            "signature": b64(key.sign(data)) if key else "",
        }
        print(f"{plat:16} {name:28} {len(data):>11} bytes  sha256 {platforms[plat]['sha256']}"
              + ("  signed" if key else "  UNSIGNED"))
    out = {
        "version": a.version,
        "notes": notes,
        "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "platforms": platforms,
    }
    with open(a.out, "w") as f:
        json.dump(out, f, indent=2)
        f.write("\n")


def main():
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)
    sub.add_parser("keygen").set_defaults(fn=keygen)
    sub.add_parser("pubkey").set_defaults(fn=pubkey)
    sub.add_parser("check").set_defaults(fn=check)
    m = sub.add_parser("manifest")
    m.add_argument("--version", required=True)
    m.add_argument("--tag", required=True)
    m.add_argument("--repo", required=True)
    m.add_argument("--notes")
    m.add_argument("--out", default="latest.json")
    m.add_argument("--asset", action="append", default=[], help="platform=path")
    m.set_defaults(fn=manifest)
    a = p.parse_args()
    a.fn(a)


if __name__ == "__main__":
    main()
