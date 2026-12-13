# Labelled real-PR corpus

This directory is a **small, self-contained, human-labelled corpus of real
merged GitHub pull requests** for measuring `cdiff`'s precision and recall.

Every file pair is the actual before/after state of a file in a merged PR. The
bytes were fetched from GitHub at the pinned commits, checked against GitHub's
own git blob SHA-1s (and SHA-256s of the vendored copy), and hand-labelled by
reading the PR patch and both sides of the file.

```bash
python3 bench/pr_corpus.py --check    # validate corpus + run engine + print metrics (CI-safe)
python3 bench/pr_corpus.py --report   # per-case table + aggregate metrics
python3 bench/pr_corpus.py --json     # machine-readable report
```

Manifest: [`manifest.json`](manifest.json) (source of truth).
Engine harness: [`../../bench/pr_corpus.py`](../../bench/pr_corpus.py).
Provenance / regeneration tool: [`../../scripts/fetch_pr_corpus.py`](../../scripts/fetch_pr_corpus.py)
(network only; not run in CI).

Current size: **13 merged PRs, 19 file pairs, 9 languages, 46 symbol labels,
10 container labels**, ~272 KB on disk.

## What this corpus is and is not

It **is** a curated set of real merged PRs chosen to exercise individual
semantic-change categories: symbol renames, signature/body modifications,
additions/removals, Rust `impl` container changes and trait-impl origin changes,
C++ namespace containers, TypeScript decorator/metadata changes,
constants/globals, plus attributes/annotations, preprocessor-wrapped files and one
value-equivalent source rewrite (labelled `modify`, because cdiff is
token-structural and does not claim equivalence).

It is **not** a statistically representative sample of all PRs. Thirteen PRs
cannot estimate a population-level precision or recall. It is a targeted probe:
it makes label errors and engine regressions obvious and gives the in-progress
extraction features concrete, real-world cases to be measured against. The
numbers below describe this corpus, not "accuracy of cdiff on GitHub".

Vendored files are tiny excerpts kept for testing/evaluation. All source
licenses are permissive (CC0-1.0, MIT, BSD-3-Clause, MIT OR Apache-2.0); the
license of every PR is recorded in the manifest, and the vendored files retain
their original headers.

## Layout

```
fixtures/pr-corpus/
  manifest.json                 # provenance + labels + baseline
  files/<case-id>/<name>.old    # before bytes (empty file for added files)
  files/<case-id>/<name>.new    # after bytes  (empty file for deleted files)
```

A *file pair* is one `old_path`/`new_path` entry in the manifest. A *case* is
one PR and may contain several file pairs (different files from the same PR, or
a subset of a large PR's files — see each case's `notes`).

## Provenance

| Case | Repository | PR | Language(s) | Files | Why included |
|---|---|---|---|---|---|
| `rust-just-3792` | casey/just | [#3792](https://github.com/casey/just/pull/3792) | Rust | `src/alias.rs`, `src/assignment.rs` | Removes the `'src` lifetime: generic-parameter changes on struct/type-alias/method signatures **and** changes to `impl` block generics (container layer). [CC0-1.0] |
| `rust-just-3502` | casey/just | [#3502](https://github.com/casey/just/pull/3502) | Rust | `tests/lib.rs`, `tests/assertions.rs` | Clean symbol renames of test helpers (`assert_eval_eq`→`assert_eval`, `assert_list_eq`→`assert_list`) plus a mechanically updated call-site file. [CC0-1.0] |
| `rust-fd-903` | sharkdp/fd | [#903](https://github.com/sharkdp/fd/pull/903) | Rust | `src/filetypes.rs` | **impl-origin change**: hand-written `impl Default for FileTypes` replaced by `#[derive(Default)]`; a method body also loses a closure wrapper. [MIT OR Apache-2.0] |
| `rust-fd-2173` | sharkdp/fd | [#2173](https://github.com/sharkdp/fd/pull/2173) | Rust | `src/filetypes.rs` | **Cross-file/container move context**: construction logic moved out of a `src/main.rs` closure into a new `FileTypes::from_types` method; the receiving pair shows an added method, four added tests and a derive-line change. [MIT OR Apache-2.0] |
| `php-composer-semver-186` | composer/semver | [#186](https://github.com/composer/semver/pull/186) | PHP | `src/CompilingMatcher.php`, `tests/CompilingMatcherTest.php` | Method body rewrite (cache keys become nested buckets) and two added test methods. [MIT] |
| `python-pypa-build-1318` | pypa/build | [#1318](https://github.com/pypa/build/pull/1318) | Python | `tests/conftest.py`, `src/build/util.py` | Two function-body edits, plus a value-equivalent set-literal rewrite in `util.py` labelled as a body `modify` (cdiff reports source-token changes, not semantic equivalence). [MIT] |
| `js-chalk-642` | chalk/chalk | [#642](https://github.com/chalk/chalk/pull/642) | JavaScript | `source/vendor/supports-color/browser.js` | Behaviour change inside a module-level `const` IIFE: constants/globals extraction probe. [MIT] |
| `ts-tsyringe-252` | microsoft/tsyringe | [#252](https://github.com/microsoft/tsyringe/pull/252) | TypeScript | `src/decorators/inject-all.ts`, `src/providers/injection-token.ts` | **Decorator/metadata change**: the `@injectAll` decorator factory gains an `isOptional` parameter and the `TokenDescriptor` interface gains the matching optional member. [MIT] |
| `csharp-newtonsoft-3132` | JamesNK/Newtonsoft.Json | [#3132](https://github.com/JamesNK/Newtonsoft.Json/pull/3132) | C# | `Src/Newtonsoft.Json.Tests/Serialization/DynamicFeatureSwitchTests.cs` | Added-file case (2 classes, a `const`, a method) wholly wrapped in `#if DNXCORE50`, plus the namespace declaration as a container add: preprocessor/extraction probe. [MIT] |
| `go-pflag-550` | spf13/pflag | [#550](https://github.com/spf13/pflag/pull/550) | Go | `int.go`, `numeric_error_go1.13_test.go` | Method-body modification (`errors.New`→`numericParseError`) and an added test function (plus the added `package pflag` declaration); merge-commit PR. [BSD-3-Clause] |
| `ruby-rubocop-16612` | rubocop/rubocop | [#16612](https://github.com/rubocop/rubocop/pull/16612) | Ruby | `lib/rubocop/cop/layout/empty_lines_around_access_modifier.rb` | Three small method-body fixes (end-of-file guards); merge-commit PR. [MIT] |
| `cpp-gsl-1280` | microsoft/GSL | [#1280](https://github.com/microsoft/GSL/pull/1280) | C++ | `include/gsl/dyn_array` | Compiler-attribute (annotation) added to an existing private constructor; extensionless GSL header. [MIT] |
| `cpp-gsl-1201` | microsoft/GSL | [#1201](https://github.com/microsoft/GSL/pull/1201) | C++ | `include/gsl/byte` | **Namespace-container change**: `BYTE_TYPE` macro removed and a new `gsl::impl` namespace introduced (two mutually exclusive `#if` branches = one logical namespace addition); two `to_byte` overloads change return type. [MIT] |

Selection method: small merged PRs were taken from recent default-branch
history and by bounded keyword search of commit/PR metadata; a PR was kept only
when at least one changed file was small enough to vendor whole (a few KiB),
because the harness feeds complete files to the engine. `base_sha` is the old
side; `head_sha` is the new side (for squash merges this is the squash commit on
the default branch, whose tree is the PR head tree; for merge-commit PRs it is
the merge commit, whose first parent is `base_sha`).

## How vendoring was verified

For every pair, both sides were fetched from
`https://raw.githubusercontent.com/<repo>/<sha>/<path>` (old at `base_sha`, new
at `head_sha`) and checked three ways:

1. `sha256` of the vendored bytes is recorded in the manifest and re-checked by
   the harness on every run;
2. `blob_sha` records GitHub's git blob SHA-1 for both sides. It was taken from
   the PR diff's `index <old>..<new>` lines (and the commit API for added files)
   and then recomputed locally with `git hash-object` from the vendored bytes.
   A manifest edit that silently changes a vendored file fails this check;
3. `scripts/fetch_pr_corpus.py --verify` fetches
   `https://github.com/<repo>/commit/<head_sha>.diff`, applies every unified-diff
   hunk to the vendored old file, and requires the result to equal the vendored
   new file byte-for-byte (and the raw bytes again against the manifest sha256).

The hunk applier was itself validated offline against `git diff --no-index`
output for all pairs before being committed.

Added files have `old_path: null` and a zero-byte `.old` file; the manifest
requires that shape (same for removed files). The C# added file deliberately
has no trailing newline, as in the PR.

### How the harness invokes the engine for these edge cases

`bench/pr_corpus.py` materialises **both sides of every pair as real files in a
temporary directory, using the file's real on-disk name** (e.g.
`DynamicFeatureSwitchTests.cs`, `dyn_array`, `filetypes.rs`). That means:

- added files get an actual zero-byte old side with the correct extension, so
  the engine really parses them (the C# case's 0/4 is a `#if`-extraction gap,
  verified by reproducing it with a real empty `.cs` file, not a "never ran"
  artifact);
- extension-based detection agrees with `--language`, which is still passed
  explicitly for every pair;
- the engine's echoed `language` field is cross-checked against the requested
  language, so an extensionless header (Microsoft GSL's `include/gsl/dyn_array`)
  or a mis-detected path becomes a corpus/engine error rather than silently
  scoring a different language.

## Label conventions

Labels are **human ground truth**, produced by reading the actual patch and both
versions of each file, not by copying engine output. Two independent layers:

### `labels.changes` — symbol layer

Objects with `type` ∈ {`add`, `remove`, `rename`, `move`, `modify`}, `name` as
`cdiff` reports it (rename → new name, remove → old name, move → name, modify →
new name), and optional `symbol_kind` (`function`, `method`, `class`,
`interface`, `type`, `enum`, `field`, `constant`, `constructor`, `module`, …).

Covered declaration kinds: functions, methods, classes/structs/interfaces,
enums, type aliases, fields/properties, constructors, constants/globals, and
module/package declarations with no container wrapper (e.g. a Go `package`
declaration introduced with an added file). Code that changes a declaration's
body or signature is a `modify` even when the change is a behaviour-preserving
refactor; the file-level `notes` say when that is the case.

### `labels.containers` — container layer

Objects with `type` ∈ {`add`, `remove`, `rename`, `move`, `modify`},
`container_kind` ∈ {`impl`, `trait`, `namespace`, `module`, `extension`}, and
`name`. This layer exists so that a changed `impl` block header (e.g. removal of
lifetime/generic parameters, or a trait-impl representation/origin change) is
not double-counted as children moving. Conventions used here:

- Rust `impl` blocks: `name` is the impl's self type; an optional
  `origin: {old, new}` records `inherent` / the implemented trait / `derive(...)`.
  Several changed impls can share a name (e.g. four `impl … Alias`) and the
  harness compares multisets, so repeated keys are counted correctly.
  `rust-fd-903` records `remove impl FileTypes origin {old: "trait Default",
  new: "derive(Default)"}` — the explicit trait impl is deleted and replaced by
  the derive.
- Rust `trait` declarations are ordinary interface symbols and are **not**
  container changes.
- `name` is the container's local identity, matching the engine:
  the self type for Rust `impl` blocks, the local name for namespaces (`impl`,
  not `gsl::impl`; the full scope is in `old`/`new.qualified_name`), modules and
  Swift extensions. `cpp-gsl-1201` records `add namespace impl` once although
  the header contains two mutually exclusive preprocessor branches that each
  declare it; its full scope is `gsl.impl`.
- Methods inside a changed impl get a symbol label only if their own
  signature/body changed (e.g. `should_ignore` in `rust-fd-903`); the impl
  container event explains the block-level change. A removed impl also removes
  its methods, so those `remove` labels stay in the symbol layer (cdiff reports
  the container removal and the child removal separately, as it does for
  removed files).

### Comparison rules

The harness keys both layers by `(type, name)` case-insensitively and compares
multisets (so duplicates are handled). `container_changes` from the engine is
matched only against `labels.containers`, never against `labels.changes`.

Labels are **per file pair**: e.g. a helper rename is labelled as a `rename` in
the file that defines it, and the file that only carries updated call sites is
labelled with `modify` for the functions whose bodies changed. This matches how
the harness runs the engine (one file pair per process); PR-level propagation
across files is out of scope for this corpus, and the corpus notes which PRs
have additional, unvendored files.

## Metrics

For each pair the harness extracts `(type, name)` multisets from the engine's
`changes` and `container_changes` arrays, then counts:

- **TP** — expected and reported;
- **FP** — reported but not expected;
- **FN** — expected but not reported;

and computes precision `TP/(TP+FP)`, recall `TP/(TP+FN)` and F1 per case
(aggregated over the case's file pairs), plus a **micro aggregate** over the
whole corpus. The **overall score** is the micro F1 over both layers combined.
Zero-denominator metrics are reported as `0.0` (not as 1.0).

## Baseline (measured)

Measured with the current release engine (`cargo build --release -p cdiff`) on
2026-12-13. `python3 bench/pr_corpus.py --json` reproduces it; the same numbers
are stored in the manifest's `baseline` block.

| Layer | TP | FP | FN | Precision | Recall | F1 |
|---|---:|---:|---:|---:|---:|---:|
| Symbol changes | 45 | 0 | 1 | 1.000 | 0.978 | 0.989 |
| Container changes | 10 | 0 | 0 | 1.000 | 1.000 | 1.000 |
| Combined | 55 | 0 | 1 | 1.000 | 0.982 | 0.991 |

The one miss is `cpp-gsl-1201`'s C++20 header: tree-sitter reports the file as
parse-degraded and one of the two `to_byte` overloads is not recovered after
error recovery. The engine still extracts the namespace container add, the new
`impl::byte` alias and one `to_byte` modify, so the case is 2/1/1 rather than a
blank file. This is a parser limitation, documented rather than tuned away in
the labels.

An older schema-1.0 snapshot (9 PRs, 14 pairs, no `container_changes` array)
scored symbol P 0.769 / R 0.714 / F1 0.741 and zero container recall by
construction. It is kept in git history, not in the manifest, because the
corpus and engine both changed afterwards.

## Coverage (honest)

Represented: symbol **rename**, signature/body **modify**, **add**/remove,
Rust `impl` **container** changes and **impl-origin** change (explicit trait
impl → derive), C++ **namespace container** addition, generic/lifetime parameter
changes, TypeScript **decorator factory/metadata** change, constants/globals,
annotation/attribute changes, cross-file-move context, and behaviour-equivalent
pairs expected to produce zero changes.

Not represented yet (candidate follow-ups):

- a literal namespace/module **rename or move** (the C++ case adds a namespace
  rather than renaming/moving one); container rename/move is covered by unit
  and extraction tests but not by this corpus yet;
- Java annotations, Python decorators, C# attributes as *usage* changes;
- moves of methods between two existing `impl` blocks (the fd case moves code
  from a free function into an existing impl, and only the receiving side is
  vendored);
- languages beyond the nine covered (Java, Swift, Bash, TSX, Zig, C are absent);
- deletions of whole files and a true formatter-only commit (the formatting case
  here is a semantic-equivalent set-literal reformat).

## Adding a case

1. Pick a merged PR small enough to vendor whole files (≤ a few KiB each). Note
   `base_sha`, `head_sha` and the license.
2. Fetch the old (`base_sha`) and new (`head_sha`) bytes of the file(s) from
   `raw.githubusercontent.com` and place them under
   `files/<case-id>/<name>.old` / `.new` (empty file for an added side).
3. Record `sha256` of both vendored files and GitHub's git blob SHA-1s; run
   `python3 scripts/fetch_pr_corpus.py --verify` to check patch-equivalence for
   the vendored set.
4. Read the patch and both files; write `labels.changes` /
   `labels.containers` per the conventions above. Every labelled name must occur
   in the relevant file (the harness rejects implausible names).
5. Add the case to `manifest.json` with `notes`; run
   `python3 bench/pr_corpus.py --check` — it validates structure, sha256, blob
   SHAs, label plausibility and engine runs, and exits non-zero only on
   corpus/engine errors.
6. Re-measure with `--json` and update the `baseline` block.

## CI / gating

`--check` is suitable for CI: it fails only when the **corpus** is invalid
(structure, sha256/blob identity, missing files, implausible labels) or the
**engine errors** on a pair (non-zero exit, invalid JSON, missing arrays,
language mismatch). It prints metrics but intentionally does **not** fail on
metric quality yet: the corpus is small and curated, so a hard threshold would
be an overclaim. A deliberate regression gate can be added later with a
separate flag (e.g. `--min-f1`) once enough real PRs are in the corpus.
