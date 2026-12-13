#!/usr/bin/env python3
"""Per-language rename smoke test and latency benchmark."""

from __future__ import annotations

import argparse
import json
import os
import statistics
import subprocess
import sys
import tempfile
import time
from pathlib import Path

CASES = {
    "typescript": (
        "ts",
        "export function fetch(id: number) { return id; }",
        "export function get(id: number) { return id; }",
    ),
    "javascript": (
        "js",
        "export function fetch(id) { return id; }",
        "export function get(id) { return id; }",
    ),
    "tsx": (
        "tsx",
        "export function fetch(id: number) { return id; }",
        "export function get(id: number) { return id; }",
    ),
    "python": (
        "py",
        "def fetch(id):\n    return id\n",
        "def get(id):\n    return id\n",
    ),
    "go": (
        "go",
        "package x\nfunc fetch(id int) int { return id }",
        "package x\nfunc get(id int) int { return id }",
    ),
    "rust": (
        "rs",
        "pub fn fetch(id: u32) -> u32 { id }",
        "pub fn get(id: u32) -> u32 { id }",
    ),
    "php": (
        "php",
        "<?php function fetch(int $id): int { return $id; }",
        "<?php function get(int $id): int { return $id; }",
    ),
    "c": (
        "c",
        "int fetch(int id) { return id; }",
        "int get(int id) { return id; }",
    ),
    "cpp": (
        "cpp",
        "int fetch(int id) { return id; }",
        "int get(int id) { return id; }",
    ),
    "zig": (
        "zig",
        "pub fn fetch(id: i32) i32 { return id; }",
        "pub fn get(id: i32) i32 { return id; }",
    ),
    "java": (
        "java",
        "class Api { int fetch(int id) { return id; } }",
        "class Api { int get(int id) { return id; } }",
    ),
    "csharp": (
        "cs",
        "class Api { int Fetch(int id) { return id; } }",
        "class Api { int Get(int id) { return id; } }",
    ),
    "swift": (
        "swift",
        "func fetch(_ id: Int) -> Int { return id }",
        "func get(_ id: Int) -> Int { return id }",
    ),
    "ruby": (
        "rb",
        "def fetch(id)\n  id\nend\n",
        "def get(id)\n  id\nend\n",
    ),
    "bash": (
        "sh",
        "#!/usr/bin/env bash\nfetch() {\n  echo \"$1\"\n}\n",
        "#!/usr/bin/env bash\nget() {\n  echo \"$1\"\n}\n",
    ),
}


def run(binary: str, language: str, ext: str, old: str, new: str, temp: Path) -> tuple[float, int]:
    old_path = temp / f"old.{ext}"
    new_path = temp / f"new.{ext}"
    old_path.write_text(old)
    new_path.write_text(new)
    command = [
        binary,
        "--old",
        str(old_path),
        "--new",
        str(new_path),
        "--language",
        language,
        "--format",
        "json",
    ]
    started = time.perf_counter()
    payload = subprocess.check_output(command)
    elapsed = (time.perf_counter() - started) * 1000.0
    data = json.loads(payload)
    changes = data.get("changes", [])
    if len(changes) != 1 or changes[0].get("type") != "rename":
        raise AssertionError(f"{language}: expected exactly one rename, got {changes}")
    if changes[0].get("name", "").lower() != "get":
        raise AssertionError(f"{language}: unexpected rename target {changes[0]}")
    return elapsed, len(payload)


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", default=os.path.join("target", "release", "cdiff"))
    parser.add_argument("--runs", type=int, default=15)
    parser.add_argument("--warmup", type=int, default=3)
    parser.add_argument("--check", action="store_true", help="Run one rename per language and exit.")
    args = parser.parse_args()

    binary = os.path.abspath(args.binary)
    if not os.path.isfile(binary):
        print(f"missing binary: {binary}", file=sys.stderr)
        return 1

    with tempfile.TemporaryDirectory(prefix="cdiff-languages-") as temp_dir:
        temp = Path(temp_dir)
        if args.check:
            for language, (ext, old, new) in CASES.items():
                run(binary, language, ext, old, new, temp)
                print(f"{language}: ok")
            return 0

        print(f"binary: {binary}")
        print(f"runs: {args.runs} ({args.warmup} warmup)")
        print()
        print("| language | p50 | p95 | JSON bytes |")
        print("|---|---:|---:|---:|")
        for language, (ext, old, new) in CASES.items():
            for _ in range(args.warmup):
                run(binary, language, ext, old, new, temp)
            samples = []
            size = 0
            for _ in range(args.runs):
                elapsed, size = run(binary, language, ext, old, new, temp)
                samples.append(elapsed)
            samples.sort()
            p50 = statistics.median(samples)
            p95 = samples[max(0, min(len(samples) - 1, int(len(samples) * 0.95) - 1))]
            print(f"| {language} | {p50:.2f} ms | {p95:.2f} ms | {size} |")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
