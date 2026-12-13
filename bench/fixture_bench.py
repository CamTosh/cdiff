#!/usr/bin/env python3
"""Run the real fixture corpus through the release CLI and benchmark it."""

from __future__ import annotations

import argparse
import json
import os
import statistics
import subprocess
import sys
import time
from pathlib import Path


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", default=os.path.join("target", "release", "cdiff"))
    parser.add_argument("--manifest", default="fixtures/languages/manifest.json")
    parser.add_argument("--runs", type=int, default=20)
    parser.add_argument("--check", action="store_true", help="Verify every fixture and exit.")
    args = parser.parse_args()

    binary = os.path.abspath(args.binary)
    if not os.path.isfile(binary):
        print(f"missing binary: {binary}", file=sys.stderr)
        return 1

    root = Path(args.manifest).parent
    cases = json.loads(Path(args.manifest).read_text())
    if not cases:
        print("empty fixture manifest", file=sys.stderr)
        return 1

    def run(case: dict) -> tuple[float, int]:
        old_path = root / case["old"]
        new_path = root / case["new"]
        command = [
            binary,
            "--old",
            str(old_path),
            "--new",
            str(new_path),
            "--language",
            case["language"],
            "--format",
            "json",
        ]
        started = time.perf_counter()
        payload = subprocess.check_output(command)
        elapsed = (time.perf_counter() - started) * 1000.0
        data = json.loads(payload)
        actual = sorted((change["type"], change["name"]) for change in data["changes"])
        expected = sorted((change["type"], change["name"]) for change in case["expected"])
        if actual != expected:
            raise AssertionError(
                f"{case['language']}/{case['case']}: expected {expected}, got {actual}"
            )
        return elapsed, len(payload)

    if args.check:
        for case in cases:
            run(case)
            print(f"{case['language']}/{case['case']}: ok")
        return 0

    print(f"binary: {binary}")
    print(f"fixtures: {len(cases)}")
    print(f"runs: {args.runs} per language")
    print()
    print("| language | p50 | p95 | JSON bytes |")
    print("|---|---:|---:|---:|")

    by_language: dict[str, list[dict]] = {}
    for case in cases:
        if case["case"] != "service":
            continue
        by_language.setdefault(case["language"], []).append(case)

    for language, language_cases in by_language.items():
        case = language_cases[0]
        for _ in range(3):
            run(case)
        samples = []
        size = 0
        for _ in range(args.runs):
            elapsed, size = run(case)
            samples.append(elapsed)
        samples.sort()
        p50 = statistics.median(samples)
        p95 = samples[max(0, min(len(samples) - 1, int(len(samples) * 0.95) - 1))]
        print(f"| {language} | {p50:.2f} ms | {p95:.2f} ms | {size} |")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
