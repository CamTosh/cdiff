#!/usr/bin/env python3
"""Compare JSON and TOON payload sizes for the same semantic diff.

Token counts use tiktoken when it is installed; byte counts are always shown.

    python3 bench/token_bench.py
    python3 bench/token_bench.py --binary ./target/release/cdiff
"""

from __future__ import annotations

import argparse
import os
import subprocess
import sys

CASES = [
    (
        "small TS",
        [
            "diff",
            "--old",
            "bench/fixtures/ts/rename_old.ts",
            "--new",
            "bench/fixtures/ts/rename_new.ts",
            "--language",
            "typescript",
        ],
    ),
    (
        "large TS (1,080 LOC)",
        [
            "diff",
            "--old",
            "bench/fixtures/ts/large_old.ts",
            "--new",
            "bench/fixtures/ts/large_new.ts",
            "--language",
            "typescript",
        ],
    ),
]


def encode_tokens(text: str) -> int | None:
    try:
        import tiktoken  # type: ignore
    except Exception:
        return None
    encoding = tiktoken.get_encoding("cl100k_base")
    return len(encoding.encode(text))


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--binary",
        default=os.path.join("target", "release", "cdiff"),
    )
    args = parser.parse_args()
    binary = os.path.abspath(args.binary)
    if not os.path.isfile(binary):
        print(f"missing binary: {binary}", file=sys.stderr)
        return 1

    print("| case | JSON bytes | TOON bytes | byte saving | JSON tokens | TOON tokens | token saving |")
    print("|---|---:|---:|---:|---:|---:|---:|")
    for name, subcommand in CASES:
        payloads = {}
        for fmt in ("json", "toon"):
            result = subprocess.run(
                [binary, *subcommand, "--format", fmt],
                stdout=subprocess.PIPE,
                check=True,
            )
            payloads[fmt] = result.stdout.decode()
        json_bytes = len(payloads["json"].encode())
        toon_bytes = len(payloads["toon"].encode())
        json_tokens = encode_tokens(payloads["json"])
        toon_tokens = encode_tokens(payloads["toon"])
        byte_saving = (1.0 - toon_bytes / json_bytes) * 100.0
        if json_tokens is not None and toon_tokens is not None:
            token_saving = (1.0 - toon_tokens / json_tokens) * 100.0
            token_cols = f"{json_tokens} | {toon_tokens} | {token_saving:.1f}%"
        else:
            token_cols = "- | - | -"
        print(
            f"| {name} | {json_bytes} | {toon_bytes} | {byte_saving:.1f}% | {token_cols} |"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
