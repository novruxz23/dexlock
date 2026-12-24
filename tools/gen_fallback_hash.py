#!/usr/bin/env python3
"""Generate a salted Argon2id PHC hash for DeXLock's emergency fallback passphrase.

Usage:
    python tools/gen_fallback_hash.py
    python tools/gen_fallback_hash.py --passphrase "your-passphrase"

Requires: argon2-cffi (`pip install argon2-cffi`)
Never store the plaintext passphrase in code, configs, or binaries.
"""

import argparse
import getpass
import sys


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Generate a salted Argon2id hash for DeXLock emergency unlock."
    )
    parser.add_argument(
        "--passphrase",
        help="Passphrase to hash (omit to enter securely without echoing).",
    )
    parser.add_argument(
        "--memory-kib",
        type=int,
        default=65536,
        help="Argon2id memory cost in KiB (default: 65536 = 64 MiB, fast on i5-4200M).",
    )
    parser.add_argument(
        "--time-cost",
        type=int,
        default=3,
        help="Argon2id iteration count (default: 3).",
    )
    parser.add_argument(
        "--parallelism",
        type=int,
        default=1,
        help="Argon2id parallelism lanes (default: 1).",
    )
    args = parser.parse_args()

    try:
        from argon2 import PasswordHasher, Type
    except ImportError:
        print(
            "Error: argon2-cffi is not installed. Run: pip install argon2-cffi\n"
            "Alternatively, run: dexlock-win.exe --gen-hash",
            file=sys.stderr,
        )
        return 1

    secret = args.passphrase
    if not secret:
        secret = getpass.getpass("Enter emergency recovery passphrase: ")
        confirm = getpass.getpass("Confirm passphrase: ")
        if secret != confirm:
            print("Error: Passphrases do not match.", file=sys.stderr)
            return 1

    if len(secret) < 8:
        print("Error: Passphrase must be at least 8 characters.", file=sys.stderr)
        return 1

    hasher = PasswordHasher(
        time_cost=args.time_cost,
        memory_cost=args.memory_kib,
        parallelism=args.parallelism,
        hash_len=32,
        salt_len=16,
        type=Type.ID,
    )
    phc_hash = hasher.hash(secret)
    print("\nAdd this value to C:\\ProgramData\\DeXLock\\dexlock.toml:\n")
    print(f'fallback_argon2id_hash = "{phc_hash}"\n')
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
