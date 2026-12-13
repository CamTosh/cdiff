#!/usr/bin/env python3
"""Tiny warm-process latency benchmark for the cdiff CLI.

No external dependencies. Run from the repository root:

    python3 bench/bench.py
    python3 bench/bench.py --runs 100 --binary ./target/release/cdiff
"""

from __future__ import annotations

import argparse
import os
import statistics
import subprocess
import sys
import time

CASES = [
    (
        "small TS (2 functions)",
        [
            "diff",
            "--old",
            "bench/fixtures/ts/rename_old.ts",
            "--new",
            "bench/fixtures/ts/rename_new.ts",
            "--language",
            "typescript",
            "--format",
            "json",
        ],
    ),
    (
        "medium TS (formatting)",
        [
            "diff",
            "--old",
            "bench/fixtures/ts/format_old.ts",
            "--new",
            "bench/fixtures/ts/format_new.ts",
            "--language",
            "typescript",
            "--format",
            "json",
        ],
    ),
    (
        "large TS (1,080 LOC, 120 functions)",
        [
            "diff",
            "--old",
            "bench/fixtures/ts/large_old.ts",
            "--new",
            "bench/fixtures/ts/large_new.ts",
            "--language",
            "typescript",
            "--format",
            "json",
        ],
    ),
    (
        "python rename",
        [
            "diff",
            "--old",
            "bench/fixtures/py/old.py",
            "--new",
            "bench/fixtures/py/new.py",
            "--language",
            "python",
            "--format",
            "json",
        ],
    ),
    (
        "go rename + method modify",
        [
            "diff",
            "--old",
            "bench/fixtures/go/old.go",
            "--new",
            "bench/fixtures/go/new.go",
            "--language",
            "go",
            "--format",
            "json",
        ],
    ),
]


def percentile(values: list[float], fraction: float) -> float:
    values = sorted(values)
    index = max(0, min(len(values) - 1, int(len(values) * fraction) - 1))
    return values[index]


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--binary",
        default=os.path.join("target", "release", "cdiff"),
        help="Path to the release binary",
    )
    parser.add_argument("--runs", type=int, default=50)
    args = parser.parse_args()

    binary = os.path.abspath(args.binary)
    if not os.path.isfile(binary):
        print(f"missing binary: {binary}", file=sys.stderr)
        print("run: cargo build --release -p sd-cli", file=sys.stderr)
        return 1

    print(f"binary: {binary}")
    print(f"runs: {args.runs} (5 warmup)")
    print()
    print("| case | min | p50 | p95 | max |")
    print("|---|---:|---:|---:|---:|")

    for name, subcommand in CASES:
        command = [binary, *subcommand]
        for _ in range(5):
            subprocess.run(command, stdout=subprocess.DEVNULL, check=True)

        samples: list[float] = []
        for _ in range(args.runs):
            start = time.perf_counter()
            subprocess.run(command, stdout=subprocess.DEVNULL, check=True)
            samples.append((time.perf_counter() - start) * 1000.0)

        print(
            f"| {name} | {min(samples):.2f} ms | {statistics.median(samples):.2f} ms "
            f"| {percentile(samples, 0.95):.2f} ms | {max(samples):.2f} ms |"
        )

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
