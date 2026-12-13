#!/usr/bin/env python3
"""Reproduce and verify the vendored real-PR corpus (network required).

The corpus in ``fixtures/pr-corpus/`` is self-contained: the old/new bytes and
the human labels are committed.  This script is the *provenance* tool: it
documents exactly which pull requests and commits were used and can re-fetch
them from GitHub to prove that the vendored bytes really are the PR's
before/after state.

It is **not run in CI** (CI has no network) and is not required to use the
corpus or ``bench/pr_corpus.py``.

Pinned selection
----------------
The selection is pinned in ``fixtures/pr-corpus/manifest.json``: every case
names a merged PR on GitHub plus the ``base_sha`` (old side) and ``head_sha``
(new side) commit.  For squash/merge commits on the default branch, the commit
diff ``<base_sha>..<head_sha>`` is exactly the PR's diff.

Checks performed by ``--verify``
--------------------------------
1. **Patch equivalence.** Fetch the unified diff of ``base_sha..head_sha`` from
   ``https://github.com/<repo>/commit/<head_sha>.diff``, apply every hunk to the
   vendored old file, and require the result to equal the vendored new file
   byte-for-byte (and vice versa for deletions).  This is the check the task
   calls "old/base + patch must equal new/head".
2. **Raw-bytes equivalence.** Fetch ``https://raw.githubusercontent.com/
   <repo>/<sha>/<path>`` for ``base_sha`` and ``head_sha`` and require the
   SHA-256 of the downloaded bytes to match the manifest's ``sha256`` entries.
3. **Blob identity.** The manifest records GitHub's git blob SHA-1 for both
   sides (taken from the diff ``index`` lines / commit API); the script
   recomputes it from the downloaded bytes, so a wrong-but-consistent pair of
   local files cannot pass.

Usage
-----
    python3 scripts/fetch_pr_corpus.py --list     # print the pinned selection
    python3 scripts/fetch_pr_corpus.py --verify   # network: verify vendored bytes against GitHub
    python3 scripts/fetch_pr_corpus.py --update   # network: re-write vendored bytes (regeneration)

Requires only the Python standard library.  Unauthenticated GitHub requests are
rate limited (~60/hour for the REST API; ``raw.githubusercontent.com`` and the
``.diff`` endpoints do not count against that quota, and ``--verify`` uses no
REST API calls at all).
"""

from __future__ import annotations

import argparse
import hashlib
import json
import re
import sys
import urllib.error
import urllib.request
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parent.parent
DEFAULT_MANIFEST = REPO_ROOT / "fixtures" / "pr-corpus" / "manifest.json"
USER_AGENT = "cdiff-pr-corpus-fetch/1 (+https://github.com/CamTosh/cdiff)"


# ---------------------------------------------------------------------------
# networking


def http_get(url: str) -> bytes:
    request = urllib.request.Request(url, headers={"User-Agent": USER_AGENT})
    with urllib.request.urlopen(request, timeout=60) as response:
        return response.read()


def raw_url(repo: str, sha: str, path: str) -> str:
    return f"https://raw.githubusercontent.com/{repo}/{sha}/{path}"


def commit_diff_url(repo: str, sha: str) -> str:
    # Plain-text endpoint (not the REST API, so it does not consume the API quota).
    return f"https://github.com/{repo}/commit/{sha}.diff"


# ---------------------------------------------------------------------------
# unified diff handling


def parse_diff_files(diff_text: str) -> dict[str, list[dict]]:
    """Parse a git unified diff into ``{path: [hunks]}``.

    Each hunk is ``{"old_start": int, "old_count": int, "new_start": int,
    "new_count": int, "lines": [(tag, text), ...]}`` where tag is one of
    ``" "``, ``"-"``, ``"+"``, ``"\\"``.  Paths use the git ``b/`` side, i.e.
    the new path; added and deleted files are included.
    """
    files: dict[str, list[dict]] = {}
    current_path: str | None = None
    current_hunk: dict | None = None
    for line in diff_text.split("\n"):
        if line.startswith("diff --git "):
            match = re.match(r"diff --git a/(.*) b/(.*)$", line)
            if not match:
                current_path = None
                current_hunk = None
                continue
            current_path = match.group(2)
            files.setdefault(current_path, [])
            current_hunk = None
        elif line.startswith("@@ "):
            match = re.match(r"@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@", line)
            if match and current_path is not None:
                current_hunk = {
                    "old_start": int(match.group(1)),
                    "old_count": int(match.group(2) or 1),
                    "new_start": int(match.group(3)),
                    "new_count": int(match.group(4) or 1),
                    "lines": [],
                }
                files[current_path].append(current_hunk)
        elif current_hunk is not None and line[:1] in (" ", "-", "+", "\\"):
            current_hunk["lines"].append((line[:1], line[1:]))
    return files


def apply_hunks(old_text: str, hunks: list[dict], path: str) -> tuple[str, list[str]]:
    """Apply a file's hunks to *old_text*; return (new_text, errors).

    The unified-diff hunk lines are validated against the old text at their
    recorded offsets; the new text is assembled from context + added lines.
    A trailing ``\\ No newline at end of file`` marker strips the final newline,
    which is how the C# added-file case stays byte-exact.
    """
    old_lines = old_text.splitlines(keepends=True)
    errors: list[str] = []
    out: list[str] = []
    cursor = 0  # 0-based index into old_lines

    for index, hunk in enumerate(hunks):
        # An added file has old_start == 0 in `@@ -0,0 +1,N @@`.
        start = hunk["old_start"] - 1 if hunk["old_start"] > 0 else 0
        if index and start < cursor:
            errors.append(f"{path}: hunk {index + 1} overlaps the previous hunk")
            continue
        out.extend(old_lines[cursor:start])  # untouched lines before the hunk
        cursor = start
        old_consumed = 0
        new_emitted = 0
        last_tag = ""
        for tag, text in hunk["lines"]:
            if tag == "\\":
                if last_tag in (" ", "+") and out:
                    out[-1] = out[-1][:-1] if out[-1].endswith("\n") else out[-1]
                continue
            last_tag = tag
            if tag in (" ", "-"):
                if cursor >= len(old_lines):
                    errors.append(f"{path}: hunk {index + 1} runs past end of old file")
                    break
                actual = old_lines[cursor].rstrip("\r\n")
                if actual != text:
                    errors.append(
                        f"{path}: hunk {index + 1} mismatch at old line {cursor + 1}: "
                        f"diff {text!r} vs old {actual!r}"
                    )
                old_consumed += 1
                cursor += 1
            if tag == " ":
                out.append(old_lines[cursor - 1])
                new_emitted += 1
            elif tag == "+":
                out.append(text + "\n")
                new_emitted += 1
        if old_consumed != hunk["old_count"]:
            errors.append(
                f"{path}: hunk {index + 1} declares {hunk['old_count']} old lines, "
                f"consumed {old_consumed}"
            )
        if new_emitted != hunk["new_count"]:
            errors.append(
                f"{path}: hunk {index + 1} declares {hunk['new_count']} new lines, "
                f"emitted {new_emitted}"
            )
    out.extend(old_lines[cursor:])
    return "".join(out), errors


def sha256_hex(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def git_blob_sha1(data: bytes) -> str:
    return hashlib.sha1(b"blob %d\0" % len(data) + data).hexdigest()


# ---------------------------------------------------------------------------
# verification


def load_manifest(path: Path) -> dict:
    return json.loads(path.read_text())


def cmd_list(manifest: dict) -> int:
    for case in manifest["cases"]:
        print(
            f"{case['id']}: {case['repo']} PR #{case['pr']} — {case['title']}\n"
            f"  {case['url']}\n"
            f"  base_sha={case['base_sha']}  head_sha={case['head_sha']}  "
            f"license={case['license']}\n"
            f"  files={len(case['files'])}"
        )
        for entry in case["files"]:
            old = entry.get("old_path")
            new = entry.get("new_path")
            arrow = f"{old or '<added>'} -> {new or '<removed>'}"
            print(f"    [{entry['language']}] {arrow}")
    return 0


def verify_manifest(manifest: dict, root: Path, update: bool) -> int:
    failures: list[str] = []
    checked_files = 0
    for case in manifest["cases"]:
        repo = case["repo"]
        head_sha = case["head_sha"]
        base_sha = case["base_sha"]
        print(f"verify {case['id']} ({repo} PR #{case['pr']})")
        diff_text = http_get(commit_diff_url(repo, head_sha)).decode("utf-8", "replace")
        diff_files = parse_diff_files(diff_text)
        for entry in case["files"]:
            new_path = entry.get("new_path")
            old_path = entry.get("old_path") or new_path
            old_file = root / entry["old_file"]
            new_file = root / entry["new_file"]
            old_bytes = old_file.read_bytes()
            new_bytes = new_file.read_bytes()
            checked_files += 1
            if entry.get("old_path") is None:
                if old_bytes != b"":
                    failures.append(f"{case['id']}: added-file old side is not empty")
            # 1. patch equivalence
            hunks = diff_files.get(new_path)
            if hunks is None:
                failures.append(f"{case['id']}: {new_path!r} does not appear in the head commit diff")
            else:
                applied, errors = apply_hunks(old_bytes.decode("utf-8", "replace"), hunks, new_path)
                # The fetched diff correctly targets the new side; require exact bytes.
                applied_bytes = applied.encode("utf-8")
                if applied_bytes != new_bytes:
                    failures.append(
                        f"{case['id']}: {new_path!r}: applying the PR diff to the vendored old "
                        f"file does not reproduce the vendored new file"
                    )
                for message in errors:
                    failures.append(f"{case['id']}: {message}")
            # 2. raw-bytes equivalence
            for side, sha, path, local_bytes in (
                ("old", base_sha, old_path, old_bytes),
                ("new", head_sha, new_path, new_bytes),
            ):
                if path is None:
                    continue
                if entry.get("old_path") is None and side == "old":
                    continue
                fetched = http_get(raw_url(repo, sha, path))
                expected_sha = entry["sha256"][side]
                if sha256_hex(fetched) != expected_sha or fetched != local_bytes:
                    failures.append(
                        f"{case['id']}: {path} at {side} {sha[:12]}: raw bytes do not match "
                        f"the vendored file / manifest sha256"
                    )
                expected_blob = entry.get("blob_sha", {}).get(side)
                if expected_blob and git_blob_sha1(fetched) != expected_blob:
                    failures.append(
                        f"{case['id']}: {path} at {side}: git blob SHA-1 mismatch "
                        f"(expected {expected_blob})"
                    )
                if update:
                    local = old_file if side == "old" else new_file
                    local.write_bytes(fetched)
            print(f"  ok {new_path}")
    if update:
        print("\nvendored corpus updated from GitHub; re-run bench/pr_corpus.py --check")
    if failures:
        print("\nFAILURES:", file=sys.stderr)
        for message in failures:
            print(f"  - {message}", file=sys.stderr)
        return 1
    print(f"\nverified {checked_files} file pairs against GitHub: old/base + patch == new/head")
    return 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--manifest", default=str(DEFAULT_MANIFEST))
    parser.add_argument("--list", action="store_true", help="print the pinned PR/file selection")
    parser.add_argument("--verify", action="store_true", help="network: verify vendored bytes against GitHub")
    parser.add_argument("--update", action="store_true", help="network: re-write vendored bytes from GitHub")
    args = parser.parse_args(argv)
    manifest_path = Path(args.manifest).resolve()
    if not manifest_path.is_file():
        print(f"missing manifest: {manifest_path}", file=sys.stderr)
        return 1
    manifest = load_manifest(manifest_path)
    if args.list:
        return cmd_list(manifest)
    if not args.verify and not args.update:
        parser.print_help()
        return 0
    try:
        return verify_manifest(manifest, manifest_path.parent, update=args.update)
    except (urllib.error.URLError, TimeoutError) as exc:
        print(f"network error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
