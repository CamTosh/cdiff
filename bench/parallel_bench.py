#!/usr/bin/env python3
"""Show that git-mode parsing scales across files.

Creates a temporary repository with N changed TypeScript files and runs cdiff
with different RAYON_NUM_THREADS values.
"""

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


def write_repo(repo: Path, files: int, functions: int) -> None:
    for i in range(files):
        source = "".join(
            f"export function file{i}_fn{j}(value: string): string {{\n"
            f"  const normalized = value.trim();\n"
            f"  return normalized.toLowerCase();\n"
            f"}}\n"
            for j in range(functions)
        )
        (repo / f"file{i}.ts").write_text(source)


def rename_one_function(repo: Path, files: int) -> None:
    for i in range(files):
        path = repo / f"file{i}.ts"
        path.write_text(
            path.read_text().replace(f"file{i}_fn0(", f"file{i}_renamed(")
        )


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", default=os.path.join("target", "release", "cdiff"))
    parser.add_argument("--files", type=int, default=40)
    parser.add_argument("--functions", type=int, default=20)
    parser.add_argument("--runs", type=int, default=15)
    args = parser.parse_args()

    binary = os.path.abspath(args.binary)
    if not os.path.isfile(binary):
        print(f"missing binary: {binary}", file=sys.stderr)
        return 1

    with tempfile.TemporaryDirectory(prefix="cdiff-parallel-") as temp:
        repo = Path(temp)
        git(repo, "init", "-q")
        git(repo, "config", "user.email", "bench@example.com")
        git(repo, "config", "user.name", "Bench")
        git(repo, "config", "commit.gpgsign", "false")
        write_repo(repo, args.files, args.functions)
        git(repo, "add", ".")
        git(repo, "commit", "-qm", "init")
        rename_one_function(repo, args.files)

        command = [binary, "--repo", str(repo), "--format", "json"]
        configs = [("1 thread", "1")]
        if os.cpu_count() and os.cpu_count() >= 4:
            configs.append(("4 threads", "4"))
        configs.append(("default", None))

        print(f"repo: {args.files} files x {args.functions} functions")
        print("| threads | p50 | p95 |")
        print("|---|---:|---:|")
        baseline = None
        for label, threads in configs:
            env = os.environ.copy()
            if threads is None:
                env.pop("RAYON_NUM_THREADS", None)
            else:
                env["RAYON_NUM_THREADS"] = threads
            for _ in range(3):
                subprocess.run(command, stdout=subprocess.DEVNULL, check=True, env=env)
            samples = []
            for _ in range(args.runs):
                start = time.perf_counter()
                subprocess.run(command, stdout=subprocess.DEVNULL, check=True, env=env)
                samples.append((time.perf_counter() - start) * 1000.0)
            samples.sort()
            p50 = statistics.median(samples)
            p95 = samples[max(0, min(len(samples) - 1, int(len(samples) * 0.95) - 1))]
            if baseline is None:
                baseline = p50
            speedup = baseline / p50
            print(f"| {label} | {p50:.2f} ms | {p95:.2f} ms |")
            if label != "1 thread":
                print(f"speedup vs 1 thread: {speedup:.2f}x")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
