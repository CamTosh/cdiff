#!/usr/bin/env python3
"""Precision/recall harness for the labelled real-pull-request corpus.

The corpus under ``fixtures/pr-corpus/`` vendors the before/after bytes of a
handful of files from real merged GitHub pull requests, together with *human*
labels: what a careful reviewer would say changed.  This script validates the
corpus and runs every ``old``/``new`` pair through the ``cdiff`` CLI, scoring
the engine's ``changes`` and ``container_changes`` arrays against those labels.

Two layers are evaluated independently, exactly as the labels are stored:

* symbol changes -- ``changes[*]{type,name}`` against ``labels.changes``
* container changes -- ``container_changes[*]{type,name}`` against
  ``labels.containers``

Both are keyed by ``(type, name)``, case-insensitively, and compared as
multisets so that repeated names (e.g. two changed ``impl`` blocks for the same
type) are counted correctly.

Usage::

    python3 bench/pr_corpus.py --check     # validate + run + metrics; exit 1 only on corpus/engine errors
    python3 bench/pr_corpus.py --report    # human-readable per-case table + aggregate
    python3 bench/pr_corpus.py --json      # machine-readable report
    python3 bench/pr_corpus.py --binary target/release/cdiff --manifest fixtures/pr-corpus/manifest.json

The script is stdlib-only and makes no timing assertions: corpus/engine
correctness only.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_MANIFEST = REPO_ROOT / "fixtures" / "pr-corpus" / "manifest.json"
DEFAULT_BINARY = REPO_ROOT / "target" / "release" / "cdiff"

SUPPORTED_LANGUAGES = {
    "typescript",
    "tsx",
    "javascript",
    "python",
    "go",
    "rust",
    "php",
    "c",
    "cpp",
    "zig",
    "java",
    "csharp",
    "swift",
    "ruby",
    "bash",
}

CHANGE_TYPES = {"add", "remove", "rename", "move", "modify"}
CONTAINER_KINDS = {"impl", "trait", "namespace", "module", "extension"}

# cdiff's response uses "move"; its summary counts use "moved". Accept either
# spelling when reading engine output so the harness survives schema polish.
TYPE_ALIASES = {"moved": "move"}

EMPTY_BLOB_SHA1 = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"


# ---------------------------------------------------------------------------
# small helpers


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def git_blob_sha1(data: bytes) -> str:
    header = b"blob %d\0" % len(data)
    return hashlib.sha1(header + data).hexdigest()


def normalize_type(value: object) -> str:
    text = str(value or "").strip().lower()
    return TYPE_ALIASES.get(text, text)


def read_bytes(path: Path) -> bytes:
    return path.read_bytes()


_TOKEN_CACHE: dict[tuple[str, str], bool] = {}


def token_present(name: str, text: str) -> bool:
    """Return True if *name* occurs in *text* as a whole identifier.

    Identifiers in the supported languages may contain letters, digits, ``_``,
    ``$`` and may end with ``?``/``!`` (Ruby).  The check is deliberately
    permissive about surrounding punctuation: it only rejects a match that is
    glued to another identifier character.
    """
    key = (name, text)
    if key in _TOKEN_CACHE:
        return _TOKEN_CACHE[key]
    first = name[:1]
    last = name[-1:]
    prefix = r"(?<![A-Za-z0-9_$])" if (first.isalnum() or first in "_$") else ""
    suffix = r"(?![A-Za-z0-9_$])" if (last.isalnum() or last in "_$") else ""
    found = re.search(prefix + re.escape(name) + suffix, text) is not None
    _TOKEN_CACHE[key] = found
    return found


def prf(tp: int, fp: int, fn: int) -> dict:
    precision = tp / (tp + fp) if (tp + fp) else 0.0
    recall = tp / (tp + fn) if (tp + fn) else 0.0
    f1 = 2 * precision * recall / (precision + recall) if (precision + recall) else 0.0
    return {
        "tp": tp,
        "fp": fp,
        "fn": fn,
        "precision": round(precision, 4),
        "recall": round(recall, 4),
        "f1": round(f1, 4),
    }


def counter_intersection(expected: list[tuple[str, str]], actual: list[tuple[str, str]]):
    """Multiset TP/FP/FN for two lists of keys."""
    remaining: dict[tuple[str, str], int] = {}
    for key in expected:
        remaining[key] = remaining.get(key, 0) + 1
    tp = 0
    fp = 0
    for key in actual:
        if remaining.get(key, 0) > 0:
            remaining[key] -= 1
            tp += 1
        else:
            fp += 1
    fn = sum(remaining.values())
    return tp, fp, fn


# ---------------------------------------------------------------------------
# manifest validation


class ValidationError(Exception):
    pass


def validate_corpus(manifest: dict, root: Path) -> tuple[list[str], dict]:
    """Validate the manifest + vendored bytes.

    Returns ``(errors, stats)``.  Errors are human-readable strings; stats is a
    summary used by the report.  A manifest that fails validation must not be
    scored (labels/bytes are not trustworthy), so callers treat a non-empty
    error list as a corpus error.
    """
    errors: list[str] = []
    stats = {
        "prs": 0,
        "file_pairs": 0,
        "languages": [],
        "symbol_labels": 0,
        "container_labels": 0,
        "cases": [],
    }

    def err(message: str) -> None:
        errors.append(message)

    if not isinstance(manifest, dict):
        return ["manifest: top level must be a JSON object"], stats
    if not isinstance(manifest.get("schema_version"), int):
        err("manifest: schema_version must be an integer")
    cases = manifest.get("cases")
    if not isinstance(cases, list) or not cases:
        return errors + ["manifest: cases must be a non-empty list"], stats

    seen_ids: set[str] = set()
    languages: set[str] = set()

    for case_index, case in enumerate(cases):
        where = f"cases[{case_index}]"
        if not isinstance(case, dict):
            err(f"{where}: must be an object")
            continue
        case_id = case.get("id")
        if not isinstance(case_id, str) or not case_id:
            err(f"{where}: id must be a non-empty string")
            case_id = where
        elif case_id in seen_ids:
            err(f"{where}: duplicate case id {case_id!r}")
        else:
            seen_ids.add(case_id)
            stats["cases"].append(case_id)
        for key in ("repo", "title", "url", "base_sha", "head_sha", "license"):
            if not isinstance(case.get(key), str) or not case.get(key):
                err(f"{case_id}: {key} must be a non-empty string")
        if not isinstance(case.get("pr"), int):
            err(f"{case_id}: pr must be an integer")
        case_languages: set[str] = set()
        files = case.get("files")
        if not isinstance(files, list) or not files:
            err(f"{case_id}: files must be a non-empty list")
            continue
        stats["prs"] += 1
        for file_index, entry in enumerate(files):
            fwhere = f"{case_id}.files[{file_index}]"
            if not isinstance(entry, dict):
                err(f"{fwhere}: must be an object")
                continue
            language = entry.get("language")
            if language not in SUPPORTED_LANGUAGES:
                err(f"{fwhere}: unsupported language {language!r}")
            else:
                case_languages.add(language)
            old_path = entry.get("old_path")
            new_path = entry.get("new_path")
            if old_path is None and new_path is None:
                err(f"{fwhere}: at least one of old_path/new_path must be set")
            for path_key in ("old_path", "new_path"):
                value = entry.get(path_key)
                if value is not None and not isinstance(value, str):
                    err(f"{fwhere}: {path_key} must be a string or null")
            sides: dict[str, tuple[Path, bytes]] = {}
            for side in ("old", "new"):
                rel = entry.get(f"{side}_file")
                if not isinstance(rel, str) or not rel:
                    err(f"{fwhere}: {side}_file must be a non-empty string")
                    continue
                path = root / rel
                if not path.is_file():
                    err(f"{fwhere}: missing vendored file {rel}")
                    continue
                data = read_bytes(path)
                sides[side] = (path, data)
            if len(sides) != 2:
                continue
            stats["file_pairs"] += 1
            sha = entry.get("sha256")
            if not isinstance(sha, dict) or not isinstance(sha.get("old"), str) or not isinstance(
                sha.get("new"), str
            ):
                err(f"{fwhere}: sha256 must be an object with old/new hex strings")
            else:
                for side in ("old", "new"):
                    actual = sha256_hex(sides[side][1])
                    if sha[side] != actual:
                        err(
                            f"{fwhere}: sha256.{side} mismatch: manifest {sha[side]} "
                            f"!= vendored {actual}"
                        )
            blob_sha = entry.get("blob_sha")
            if blob_sha is not None:
                if not isinstance(blob_sha, dict):
                    err(f"{fwhere}: blob_sha must be an object when present")
                else:
                    for side in ("old", "new"):
                        expected = blob_sha.get(side)
                        if expected is None:
                            continue
                        if not isinstance(expected, str) or len(expected) != 40:
                            err(f"{fwhere}: blob_sha.{side} must be a 40-char git SHA-1")
                            continue
                        actual = git_blob_sha1(sides[side][1])
                        if expected != actual:
                            err(
                                f"{fwhere}: blob_sha.{side} mismatch: expected {expected}, "
                                f"vendored bytes hash to {actual}"
                            )
            # Added/deleted files: the missing side must be an empty vendored file.
            if old_path is None and sides["old"][1] != b"":
                err(f"{fwhere}: added file must have an empty old_file")
            if new_path is None and sides["new"][1] != b"":
                err(f"{fwhere}: deleted file must have an empty new_file")
            labels = entry.get("labels")
            if not isinstance(labels, dict):
                err(f"{fwhere}: labels must be an object")
                continue
            changes = labels.get("changes")
            containers = labels.get("containers")
            if not isinstance(changes, list):
                err(f"{fwhere}: labels.changes must be a list")
                changes = []
            if not isinstance(containers, list):
                err(f"{fwhere}: labels.containers must be a list")
                containers = []
            stats["symbol_labels"] += len(changes)
            stats["container_labels"] += len(containers)
            old_text = sides["old"][1].decode("utf-8", "replace")
            new_text = sides["new"][1].decode("utf-8", "replace")
            for label_index, label in enumerate(changes):
                lwhere = f"{fwhere}.labels.changes[{label_index}]"
                if not isinstance(label, dict):
                    err(f"{lwhere}: must be an object")
                    continue
                change_type = normalize_type(label.get("type"))
                if change_type not in CHANGE_TYPES:
                    err(f"{lwhere}: invalid type {label.get('type')!r}")
                name = label.get("name")
                if not isinstance(name, str) or not name:
                    err(f"{lwhere}: name must be a non-empty string")
                    continue
                if change_type == "add" and not token_present(name, new_text):
                    err(f"{lwhere}: added symbol {name!r} not found in new file")
                elif change_type == "remove" and not token_present(name, old_text):
                    err(f"{lwhere}: removed symbol {name!r} not found in old file")
                elif change_type == "rename" and not token_present(name, new_text):
                    err(f"{lwhere}: renamed symbol {name!r} not found in new file")
                elif change_type in ("modify", "move") and not (
                    token_present(name, old_text) or token_present(name, new_text)
                ):
                    err(f"{lwhere}: symbol {name!r} not found in either file")
            for label_index, label in enumerate(containers):
                lwhere = f"{fwhere}.labels.containers[{label_index}]"
                if not isinstance(label, dict):
                    err(f"{lwhere}: must be an object")
                    continue
                change_type = normalize_type(label.get("type"))
                if change_type not in CHANGE_TYPES:
                    err(f"{lwhere}: invalid type {label.get('type')!r}")
                kind = label.get("container_kind")
                if kind not in CONTAINER_KINDS:
                    err(f"{lwhere}: invalid container_kind {kind!r}")
                name = label.get("name")
                if not isinstance(name, str) or not name:
                    err(f"{lwhere}: name must be a non-empty string")
                    continue
                if not (token_present(name, old_text) or token_present(name, new_text)):
                    err(f"{lwhere}: container name {name!r} not found in either file")
        for language in sorted(case_languages):
            languages.add(language)

    if not stats["file_pairs"]:
        err("manifest: no valid file pairs")

    stats["languages"] = sorted(languages)
    return errors, stats


# ---------------------------------------------------------------------------
# engine execution


def run_pair(binary: Path, old_file: Path, new_file: Path, language: str) -> dict:
    command = [
        str(binary),
        "--old",
        str(old_file),
        "--new",
        str(new_file),
        "--language",
        language,
        "--format",
        "json",
    ]
    try:
        completed = subprocess.run(
            command,
            check=False,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
        )
    except OSError as exc:
        return {"error": f"failed to run {binary}: {exc}"}
    if completed.returncode != 0:
        stderr = completed.stderr.decode("utf-8", "replace").strip()
        return {
            "error": f"engine exited {completed.returncode}: {stderr[:400] or '<no stderr>'}",
            "command": command,
        }
    try:
        payload = json.loads(completed.stdout)
    except json.JSONDecodeError as exc:
        return {"error": f"engine output is not valid JSON: {exc}", "command": command}
    if not isinstance(payload, dict) or not isinstance(payload.get("changes"), list):
        return {"error": "engine JSON has no changes array", "command": command}
    changes = []
    for change in payload["changes"]:
        if isinstance(change, dict):
            changes.append((normalize_type(change.get("type")), str(change.get("name") or "").lower()))
    raw_containers = payload.get("container_changes")
    if raw_containers is None:
        raw_containers = []
        container_field = False
    elif isinstance(raw_containers, list):
        container_field = True
    else:
        return {"error": "engine JSON container_changes is not a list", "command": command}
    containers = []
    for container in raw_containers:
        if isinstance(container, dict):
            containers.append(
                (
                    normalize_type(container.get("type") or container.get("kind")),
                    str(container.get("name") or "").lower(),
                )
            )
    return {
        "changes": changes,
        "containers": containers,
        "container_field": container_field,
        "schema_version": payload.get("schema_version"),
        "language": payload.get("language"),
        "engine": payload.get("engine"),
        "warnings": payload.get("warnings", []),
    }


def materialize_pair(tmp_root: Path, case_id: str, entry: dict, root: Path) -> tuple[Path, Path]:
    """Write both sides of a file pair to disk with their real file names.

    The engine is always given an actual file for each side, even for added
    (``old_path: null``) or deleted files, and the on-disk name keeps the
    original extension so extension-based checks agree with ``--language``.
    Extensionless headers (e.g. Microsoft GSL) are passed with ``--language``
    and verified via the language echoed in the engine response.
    """
    old_path = entry.get("old_path")
    new_path = entry.get("new_path")
    name_source = old_path or new_path
    basename = Path(name_source).name
    case_dir = tmp_root / case_id
    old_dir = case_dir / "old"
    new_dir = case_dir / "new"
    old_dir.mkdir(parents=True, exist_ok=True)
    new_dir.mkdir(parents=True, exist_ok=True)
    if old_path is None:
        old_arg = old_dir / basename
        old_arg.write_bytes(b"")
    else:
        old_arg = old_dir / Path(old_path).name
        old_arg.write_bytes((root / entry["old_file"]).read_bytes())
    if new_path is None:
        new_arg = new_dir / basename
        new_arg.write_bytes(b"")
    else:
        new_arg = new_dir / Path(new_path).name
        new_arg.write_bytes((root / entry["new_file"]).read_bytes())
    return old_arg, new_arg


# ---------------------------------------------------------------------------
# evaluation


def evaluate(manifest: dict, root: Path, stats: dict, binary: Path) -> dict:
    case_reports = []
    total_symbol = [0, 0, 0]
    total_container = [0, 0, 0]
    container_field_seen = False
    file_reports = []
    engine_errors: list[str] = []
    tmp_root = Path(tempfile.mkdtemp(prefix="pr-corpus-run-"))

    try:
        for case in manifest["cases"]:
            expected_changes: list[tuple[str, str]] = []
            expected_containers: list[tuple[str, str]] = []
            for entry in case["files"]:
                expected_changes.extend(
                    (normalize_type(label.get("type")), str(label.get("name") or "").lower())
                    for label in entry["labels"]["changes"]
                )
                expected_containers.extend(
                    (normalize_type(label.get("type")), str(label.get("name") or "").lower())
                    for label in entry["labels"]["containers"]
                )
            actual_changes: list[tuple[str, str]] = []
            actual_containers: list[tuple[str, str]] = []
            for entry in case["files"]:
                old_arg, new_arg = materialize_pair(tmp_root, case["id"], entry, root)
                file_id = f"{case['id']}:{entry.get('new_path') or entry.get('old_path')}"
                result = run_pair(binary, old_arg, new_arg, entry["language"])
                if "error" in result:
                    engine_errors.append(f"{file_id}: {result['error']}")
                    file_reports.append({"file": file_id, "error": result["error"]})
                    continue
                reported_language = result.get("language")
                if reported_language and reported_language != entry["language"]:
                    message = (
                        f"engine reported language {reported_language!r} for a pair requested "
                        f"as {entry['language']!r} (old={old_arg.name}, new={new_arg.name})"
                    )
                    engine_errors.append(f"{file_id}: {message}")
                    file_reports.append({"file": file_id, "error": message})
                    continue
                actual_changes.extend(result["changes"])
                actual_containers.extend(result["containers"])
                container_field_seen = container_field_seen or result["container_field"]
                file_reports.append(
                    {
                        "file": file_id,
                        "language": entry["language"],
                        "engine_language": reported_language,
                        "old_arg": old_arg.name,
                        "new_arg": new_arg.name,
                        "actual_changes": [list(item) for item in result["changes"]],
                        "actual_containers": [list(item) for item in result["containers"]],
                    }
                )
            sym_tp, sym_fp, sym_fn = counter_intersection(expected_changes, actual_changes)
            con_tp, con_fp, con_fn = counter_intersection(expected_containers, actual_containers)
            total_symbol[0] += sym_tp
            total_symbol[1] += sym_fp
            total_symbol[2] += sym_fn
            total_container[0] += con_tp
            total_container[1] += con_fp
            total_container[2] += con_fn
            case_reports.append(
                {
                    "id": case["id"],
                    "repo": case["repo"],
                    "pr": case["pr"],
                    "title": case["title"],
                    "url": case["url"],
                    "languages": sorted({entry["language"] for entry in case["files"]}),
                    "file_pairs": len(case["files"]),
                    "symbols": prf(sym_tp, sym_fp, sym_fn),
                    "containers": prf(con_tp, con_fp, con_fn),
                }
            )
    finally:
        shutil.rmtree(tmp_root, ignore_errors=True)

    symbols = prf(*total_symbol)
    containers = prf(*total_container)
    combined_tp = total_symbol[0] + total_container[0]
    combined_fp = total_symbol[1] + total_container[1]
    combined_fn = total_symbol[2] + total_container[2]
    overall = prf(combined_tp, combined_fp, combined_fn)
    return {
        "corpus": {
            "prs": stats["prs"],
            "file_pairs": stats["file_pairs"],
            "languages": stats["languages"],
            "symbol_labels": stats["symbol_labels"],
            "container_labels": stats["container_labels"],
        },
        "binary": str(binary),
        "engine_errors": engine_errors,
        "container_field_seen": container_field_seen,
        "cases": case_reports,
        "files": file_reports,
        "aggregate": {
            "symbols": symbols,
            "containers": containers,
            "overall": overall,
        },
    }


# ---------------------------------------------------------------------------
# reporting


def format_prf(metrics: dict) -> str:
    return (
        f"{metrics['tp']:>2}/{metrics['fp']:>2}/{metrics['fn']:>2} "
        f"{metrics['precision']:.2f} {metrics['recall']:.2f} {metrics['f1']:.2f}"
    )


def print_report(report: dict) -> None:
    corpus = report["corpus"]
    print(
        f"corpus: {corpus['prs']} PRs, {corpus['file_pairs']} file pairs, "
        f"{len(corpus['languages'])} languages ({', '.join(corpus['languages'])}), "
        f"{corpus['symbol_labels']} symbol labels, {corpus['container_labels']} container labels"
    )
    print(f"binary: {report['binary']}")
    print()
    header = (
        f"{'case':<34} {'pairs':>5}  {'sym TP/FP/FN':>12} {'P':>4} {'R':>4} {'F1':>4}  "
        f"{'cnt TP/FP/FN':>12} {'P':>4} {'R':>4} {'F1':>4}"
    )
    print(header)
    print("-" * len(header))
    for case in report["cases"]:
        sym = case["symbols"]
        con = case["containers"]
        print(
            f"{case['id']:<34} {case['file_pairs']:>5}  "
            f"{sym['tp']:>3}/{sym['fp']:>3}/{sym['fn']:>3}     "
            f"{sym['precision']:>4.2f} {sym['recall']:>4.2f} {sym['f1']:>4.2f}  "
            f"{con['tp']:>3}/{con['fp']:>3}/{con['fn']:>3}     "
            f"{con['precision']:>4.2f} {con['recall']:>4.2f} {con['f1']:>4.2f}"
        )
    agg = report["aggregate"]
    print()
    sym = agg["symbols"]
    con = agg["containers"]
    overall = agg["overall"]
    print(
        "symbol changes    : "
        f"TP={sym['tp']} FP={sym['fp']} FN={sym['fn']} "
        f"precision={sym['precision']:.3f} recall={sym['recall']:.3f} F1={sym['f1']:.3f}"
    )
    print(
        "container changes : "
        f"TP={con['tp']} FP={con['fp']} FN={con['fn']} "
        f"precision={con['precision']:.3f} recall={con['recall']:.3f} F1={con['f1']:.3f}"
    )
    print(
        "overall (combined): "
        f"TP={overall['tp']} FP={overall['fp']} FN={overall['fn']} "
        f"precision={overall['precision']:.3f} recall={overall['recall']:.3f} "
        f"F1={overall['f1']:.3f}"
    )
    if not report["container_field_seen"]:
        print()
        print(
            "note: the engine response contains no `container_changes` array, so "
            "container labels are scored against an empty prediction set."
        )
    if report["engine_errors"]:
        print()
        print("engine errors:", file=sys.stderr)
        for message in report["engine_errors"]:
            print(f"  - {message}", file=sys.stderr)


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--binary", default=str(DEFAULT_BINARY), help="cdiff binary (default: target/release/cdiff)")
    parser.add_argument("--manifest", default=str(DEFAULT_MANIFEST), help="corpus manifest path")
    parser.add_argument("--check", action="store_true", help="validate corpus and engine; exit non-zero on corpus/engine errors")
    parser.add_argument("--report", action="store_true", help="print the human-readable per-case table")
    parser.add_argument("--json", action="store_true", help="print a machine-readable JSON report")
    args = parser.parse_args(argv)

    manifest_path = Path(args.manifest).resolve()
    binary = Path(args.binary).resolve()
    if not manifest_path.is_file():
        print(f"missing manifest: {manifest_path}", file=sys.stderr)
        return 1
    if not binary.is_file():
        print(f"missing cdiff binary: {binary}", file=sys.stderr)
        print("build it with: CARGO_HOME=$PWD/.cargo-home cargo build --offline --locked -p sd-cli --release", file=sys.stderr)
        return 1
    try:
        manifest = json.loads(manifest_path.read_text())
    except (OSError, json.JSONDecodeError) as exc:
        print(f"could not read manifest {manifest_path}: {exc}", file=sys.stderr)
        return 1

    errors, stats = validate_corpus(manifest, manifest_path.parent)
    if errors:
        print("corpus validation FAILED:", file=sys.stderr)
        for message in errors:
            print(f"  - {message}", file=sys.stderr)
        return 1

    report = evaluate(manifest, manifest_path.parent, stats, binary)
    if args.json:
        print(json.dumps(report, indent=2))
    else:
        # --report is the default human mode; --check also prints metrics.
        print_report(report)

    if args.check:
        if report["engine_errors"]:
            return 1
        print()
        print("corpus validation: OK")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
