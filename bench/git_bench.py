#!/usr/bin/env python3
"""Benchmark the git range path against a temporary one-file repository."""

from __future__ import annotations

import argparse
import os
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path


def git(repo: Path, *args: str) -> None:
    subprocess.run(
        ["git", "-C", str(repo), *args],
        check=True,
        stdout=subprocess.DEVNULL,
    )


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument(
        "--binary",
        default=os.path.join("target", "release", "cdiff"),
    )
    parser.add_argument("--runs", type=int, default=50)
    args = parser.parse_args()

    binary = os.path.abspath(args.binary)
    if not os.path.isfile(binary):
        print(f"missing binary: {binary}", file=sys.stderr)
        print("run: cargo build --release -p sd-cli", file=sys.stderr)
        return 1

    with tempfile.TemporaryDirectory(prefix="cdiff-git-") as temp:
        repo = Path(temp)
        git(repo, "init", "-q")
        git(repo, "config", "user.email", "bench@example.com")
        git(repo, "config", "user.name", "Bench")
        git(repo, "config", "commit.gpgsign", "false")

        (repo / "a.ts").write_text(
            "export function fetchUser(id: string): string {\n"
            "  return id.trim();\n"
            "}\n"
        )
        git(repo, "add", ".")
        git(repo, "commit", "-qm", "init")

        (repo / "a.ts").write_text(
            "export function getUser(id: string): string {\n"
            "  return id.trim();\n"
            "}\n"
        )
        git(repo, "add", ".")
        git(repo, "commit", "-qm", "rename")

        command = [
            binary,
            "diff",
            "--repo",
            str(repo),
            "--from",
            "HEAD~1",
            "--to",
            "HEAD",
            "--format",
            "json",
        ]
        for _ in range(5):
            subprocess.run(command, stdout=subprocess.DEVNULL, check=True)

        samples: list[float] = []
        for _ in range(args.runs):
            start = time.perf_counter()
            subprocess.run(command, stdout=subprocess.DEVNULL, check=True)
            samples.append((time.perf_counter() - start) * 1000.0)

        samples.sort()
        p95 = samples[max(0, min(len(samples) - 1, int(len(samples) * 0.95) - 1))]
        print("| case | min | p50 | p95 | max |")
        print("|---|---:|---:|---:|---:|")
        print(
            f"| git range, 1 file, 1 commit | {samples[0]:.2f} ms | "
            f"{statistics.median(samples):.2f} ms | {p95:.2f} ms | {samples[-1]:.2f} ms |"
        )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
