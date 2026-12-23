# cdiff

[![CI](https://github.com/CamTosh/cdiff/actions/workflows/ci.yml/badge.svg)](https://github.com/CamTosh/cdiff/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/cdiff.svg)](https://crates.io/crates/cdiff)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**Semantic diff for TypeScript/JavaScript/TSX, Python, Go, Rust, PHP, C, C++, Zig, Java, C#, Swift, Ruby, Bash, JSON, YAML, TOML, Markdown and SQL — for humans and coding agents.**

`cdiff` answers a different question from `git diff`:

> What changed semantically between these two versions — renamed, moved, modified, added or removed symbols — rather than which lines moved?

It is git-native, local-first and deterministic. The core does not execute code
and does not call an LLM.

## Why

A refactor can touch 400 lines while changing only six things. A line diff
shows all 400. A reviewer has to reconstruct intent; an agent burns context on
formatting, moved blocks and renamed call sites.

`cdiff` parses both versions, matches symbols and returns the actual semantic
changes. It is the difference between “here is a patch” and “here is what
changed and where to look.”

It is useful when:

- an agent has just completed a large refactor and needs a compact summary;
- an agent renamed a symbol and must know whether stale call sites remain;
- a reviewer wants to see API changes, moves and renames without line noise;
- CI needs to detect a breaking public signature change;
- a docs-only or migration commit must not look like “nothing changed”;
- a tool needs a stable JSON contract instead of parsing patch text.

Every semantic response carries changed-line hunks, exact parsed/unparsed
coverage, per-file roles and, where meaningful, indexed reference checks.
Output is bounded and paginated so a 400-file diff cannot flood an agent's
context. See [docs/agents.md](docs/agents.md) for the agent integration guide.

It is **not** a formal equivalence checker, a code executor or a replacement for
`git diff` when applying a patch.

## Install

Prebuilt binaries need no Rust toolchain:

```bash
curl -fsSL https://raw.githubusercontent.com/CamTosh/cdiff/main/scripts/install.sh | sh
```

Install the MCP server too:

```bash
curl -fsSL https://raw.githubusercontent.com/CamTosh/cdiff/main/scripts/install.sh \
  | sh -s -- --bin all
```

The installer detects macOS, Linux and Windows (Git Bash/MSYS2) and
x86_64/arm64. Windows releases are `.zip`; the installer extracts them with
`unzip`, PowerShell or `tar`. If no asset exists for the platform it prints the
cargo fallback. With a Rust toolchain:

```bash
cargo install cdiff          # CLI
cargo install cdiff-mcp      # MCP stdio server
cargo install cdiff-api      # HTTP server
```

From source:

```bash
cargo build --release --workspace
# binaries: target/release/cdiff, cdiff-api, cdiff-mcp
```

## Languages

| Language | Extensions | Extracted declarations | Adapter |
|---|---|---|---|
| TypeScript / TSX | `.ts` `.mts` `.cts` `.tsx` | functions, methods, classes, interfaces, types, enums, constants, namespaces, decorators, generics | dedicated |
| JavaScript | `.js` `.mjs` `.cjs` `.jsx` | functions, methods, classes, arrow functions, constants, decorators | JS/TS |
| Python | `.py` `.pyi` | functions, methods, classes, constants/globals, PEP 695 and legacy assignment aliases, decorators, generics | dedicated |
| Go | `.go` | functions, methods, structs, interfaces, types, constants, package, generics, struct tags | dedicated |
| Rust | `.rs` | functions, methods, structs, enums, traits, type aliases, constants, modules, attributes, generics, impl/trait containers | C-like |
| PHP | `.php` `.phtml` | functions, methods, classes, interfaces, traits, enums, constants, namespaces, attributes | C-like |
| C | `.c` `.h` | functions, structs, unions, enums, typedefs (including function pointers), macros, file-scope constants/globals, preprocessor branches | C-like |
| C++ | `.cc` `.cpp` `.cxx` `.hpp` `.hh` `.hxx` `.ipp` | functions, methods, classes, structs, unions, enums, aliases/typedefs, macros, constants/globals, namespaces, templates, attributes, preprocessor branches | C-like |
| Zig | `.zig` | functions, methods, structs, enums, unions, top-level constants/globals | C-like |
| Java | `.java` | methods, constructors, classes, interfaces, enums, records, constants, package/module, annotations, generics | C-like |
| C# | `.cs` | methods, constructors, classes, interfaces, structs, enums, records, delegates, constants, namespaces, attributes, generics | C-like |
| Swift | `.swift` | functions, methods, initializers, classes, structs, enums, protocols, extensions, type aliases, macros, top-level constants, attributes, generics | C-like |
| Ruby | `.rb` `.rake` | methods, singleton methods, classes, modules, constants, globals, `attr_*` fields | C-like |
| Bash | `.sh` `.bash` | functions, top-level variables and readonly constants | C-like |
| JSON / JSONC | `.json` `.jsonc` | object keys, scalar/array values, nested key paths; comments and trailing commas tolerated | document |
| YAML | `.yaml` `.yml` | mapping keys, scalar/block/list values, nested key paths | document |
| TOML | `.toml` | tables, array tables, dotted/quoted keys, scalar/array/inline values, multi-line strings | document |
| Markdown | `.md` `.markdown` | sections (headings and their prose), preamble | document |
| SQL | `.sql` `.psql` | tables, columns, constraints, indexes, views, functions/types, DDL statements, dbmate `up`/`down` sections | document |
| Prisma | `.prisma` | models, fields, enums, enum values, composite types, datasource/generator config, `@@` attributes | document |

The semantic matcher is shared across languages. A rename, move, add, remove or
signature change has the same JSON shape everywhere, and a structural change
(namespace/impl/extension/module) is reported in a separate
`container_changes` array.

Runtime conditions are a separate additive layer. The TypeScript/JavaScript/TSX
adapter extracts `if`, guard, `switch`/`switch`-arm, loop-test and ternary
conditions into `control_changes`, with their expression, enclosing declaration,
branch path and source range. Other adapters do not extract control nodes yet;
`control_coverage.files_unsupported` says how many changed files that affected.
A condition delta never changes `changes`, `stats.semantic_changes` or risk. See
[docs/control-nodes.md](docs/control-nodes.md) for the identity policy and
ambiguity rules.

JSON, YAML, TOML, Markdown and SQL use conservative line/structure extractors
rather than tree-sitter. They are heuristic, but they are honest: a malformed
JSON file is reported as `parse_degraded` with a whole-document change, never as
“no changes”.

**Coverage is not equal maturity.** Every code language is a `LanguageAdapter`
behind one interface; TypeScript/JavaScript share a dedicated JS/TS adapter and
Python/Go have dedicated adapters, while the other code languages are
per-language adapters over a conservative shared C-like traversal. JSON, YAML,
TOML, Markdown and SQL are separate heuristic document extractors. The JSON exposes
confidence, evidence and risk so callers do not have to treat every match as
equally trustworthy.

The C-like adapter is still tree-sitter: each language has its own grammar
crate and its own classification/visibility/metadata/container rules. “C-like”
refers to the shared traversal/extraction engine, not a separate parser or a
regex-based fallback.

`confidence` is a **heuristic match score**, not a calibrated probability. A
`0.95` score means "strong structural evidence under the current rules", not
"95% chance this is correct".

Per-language extraction support, partials and known gaps are in
[docs/capability-matrix.md](docs/capability-matrix.md).

To add a new language, follow [docs/adding-a-language.md](docs/adding-a-language.md). It lists every code, schema, fixture, test, benchmark and documentation step.

## Quick start

```bash
# Inside a git repo: HEAD -> working tree
cdiff

# Staged changes only
cdiff --staged

# One revision -> working tree
cdiff HEAD~1

# Commit range, or PR-style merge base
cdiff main...HEAD

# Compare two files
cdiff \
  --old bench/fixtures/ts/rename_old.ts \
  --new bench/fixtures/ts/rename_new.ts \
  --language typescript

# Cheap manifest first: file list and line counts, no parsing
cdiff --stat --format toon

# Compact semantic output for an agent (paged to 100 changes by default;
# reference checks are indexed whole-tree scans)
cdiff --format toon

# Cheaper plain textual scan, with no code/comment/string classification
cdiff --format toon --impact repo

# Before editing: who uses this symbol?
cdiff refs getUser --format toon

# Record a baseline before editing, then diff only your own edits
BASE=$(cdiff --baseline)
cdiff --baseline "$BASE"

# Limit scope and report what was excluded
cdiff --scope src/ --format toon

# Pretty JSON for a human
cdiff --format json --pretty
```

JSON is the default. `--format text` gives a human summary; `--format toon`
gives a compact tabular view. Output goes to stdout; diagnostics go to stderr.

## How it works

1. **Parse** both versions with tree-sitter.
2. **Extract** symbols (functions, methods, types, fields, constants,
   namespaces) with structured decorator/generic metadata, plus the containers
   that scope them (`impl`/`trait`, namespaces/modules, extensions).
3. **Normalize** formatting, comments, trailing commas, local variable names,
   non-contract parameter names and declaration order.
4. **Match** symbols with exact identity, qualified name, body hash, fuzzy
   fingerprints, parent-move and container-mapping.
5. **Classify** `rename`, `move`, `modify`, `add`, `remove` for symbols and
   container-level add/remove/rename/move/origin/signature changes; collapse
   file/class/container moves and propagate renames so callers are not reported
   as modified.
6. **Attach detail**: changed-line hunks clipped to each symbol, exact
   parsed/skipped coverage, per-file roles (source/test/docs/migration/config)
   and lexical-index reference checks for renames, removals and signature
   changes. `cdiff refs <symbol>` reuses that index before a change exists.
7. **Bound and format** the result: page changes, cap snippets/sites, then emit
   JSON, TOON or text.

### Containers and metadata

`changes` is the symbol layer. `container_changes` is the structural layer:
Rust `impl`/`trait` blocks and modules, C++/C#/PHP/TypeScript namespaces, Swift
extensions and Ruby modules. A container move collapses the moves of its
children; a Rust `impl` keeps its origin, so moving a method from
`impl User` to `impl Display for User` is one container `modify` with
`attributes.origin` before/after. Module/namespace declaration changes are
reported through the container layer instead of being duplicated as module
symbols.

Decorators/annotations/attributes and generic parameters are first-class
metadata. They are hashed as part of the signature and exposed as
`attributes.metadata.decorators` / `attributes.metadata.generics` with
before/after values and `metadata` in `attributes.aspects`.

The dependency boundaries are enforced:

```
CLI ─┐
HTTP ├─> sd-engine ─> sd-core
MCP ─┘        │        └─> sd-lang
              └─> sd-git

CLI/HTTP/MCP ─> sd-format ─> sd-core
```

`sd-engine` is the only orchestrator. Frontends only translate their transport.
See [docs/architecture.md](docs/architecture.md).

## Metrics

Benchmarks run on a **MacBook Pro (Apple M1 Pro, 10-core CPU: 8 performance +
2 efficiency cores, 32 GB unified memory, macOS 26.5.2, arm64)**. Release build,
warm process, end-to-end wall time including process startup:

| Case | p50 | p95 |
|---|---:|---:|
| Small TypeScript file (2 functions) | 5.2 ms | 5.4 ms |
| TypeScript file, 1,080 LOC / 120 functions | 15.5 ms | 16.3 ms |
| Git range, 1 file / 1 commit | 16.7 ms | 17.1 ms |

The git case is dominated by `git diff` and `git cat-file --batch` startup; the
two processes are launched concurrently.

### Token efficiency

The full JSON contract is available, but it is not always the right format for
an LLM prompt. `--format toon` emits a compact projection: file paths once,
numeric file IDs, short symbol-kind codes and one row per change.

| Case | JSON tokens | TOON tokens | Saving |
|---|---:|---:|---:|
| Small TS (2 changes) | 490 | 175 | **64%** |
| TS 1,080 LOC (1 change) | 314 | 121 | **61%** |

Measured with `cl100k_base`; JSON is compact by default. Part of the saving is
the compact projection, not only TOON syntax. See [docs/toon-v1.md](docs/toon-v1.md).

#### Real commits: raw patch vs. digest

![Token size of five real commits on a log scale, comparing the raw patch with the cdiff digest and full view. The 157c70b raw patch is the only one past the 128k context window.](docs/token-size-five-commits.png)

*Log scale. The dashed line is a 128k context window. The 157c70b raw patch is the only one past it.*

Token size of five real commits, raw patch against cdiff digest and full view:

| Commit | Lines | Raw patch | Digest | Full view | Digest / raw | Full / raw |
|---|---:|---:|---:|---:|---:|---:|
| 157c70b | 272 | 284,141 | 579 | 1,391 | 491× | 204× |
| e9045d7 | 1,674 | 21,948 | 832 | 5,901 | 26.4× | 3.7× |
| 0bc0899 | 174 | 10,712 | 195 | 195 | 54.9× | 54.9× |
| 5fa775c | 199 | 4,973 | 267 | 522 | 18.6× | 9.5× |
| 89ee1a8 | 170 | 1,574 | 334 | 1,034 | 4.7× | 1.5× |

Across the five commits, the digest was a median 26× smaller; the full semantic
view, 9.5× smaller. The 491× is the extreme case, not the average.

The full view is not always tiny. On 89ee1a8 it is 66% of the patch, because the
patch is small and the deletion is useful code. The digest is still 4.7× smaller.
Digest first, then the detail you need.

### Parallelism

- inline mode parses old and new in two scoped threads;
- git mode parses changed files in parallel with rayon;
- old/new sides of one file are parsed with `rayon::join`;
- top-level declarations are extracted in parallel;
- HTTP runs on Tokio's multi-thread runtime and moves engine work to
  `spawn_blocking`.

40 changed TypeScript files × 20 functions, on the same Apple M1 Pro
(10-core CPU, 32 GB RAM):

| Threads | p50 | Speedup |
|---|---:|---:|
| `RAYON_NUM_THREADS=1` | 91.4 ms | — |
| `RAYON_NUM_THREADS=4` | 48.6 ms | **1.9×** |
| default (10 logical cores) | 38.8 ms | **2.4×** |

### Real fixture benchmark

The corpus in [`fixtures/languages`](fixtures/languages) ([format docs](fixtures/languages/README.md)) contains 49 real
old/new cases: a service refactor and a comment/formatting variant for every
language mode. The service case exercises rename, signature modification,
addition and removal in one realistic file.

Release build, 20 warm runs per language, on the same Apple M1 Pro
(10-core CPU, 32 GB RAM):

| Language | p50 | p95 |
|---|---:|---:|
| TypeScript | 4.8 ms | 5.4 ms |
| JavaScript | 5.1 ms | 10.3 ms |
| TSX | 4.8 ms | 9.9 ms |
| Python | 5.0 ms | 5.4 ms |
| Go | 5.0 ms | 5.6 ms |
| Rust | 5.1 ms | 5.5 ms |
| PHP | 5.1 ms | 5.5 ms |
| C | 5.0 ms | 5.3 ms |
| C++ | 5.0 ms | 5.6 ms |
| Zig | 5.1 ms | 5.3 ms |
| Java | 5.0 ms | 5.4 ms |
| C# | 5.2 ms | 5.4 ms |
| Swift | 5.1 ms | 5.9 ms |
| Ruby | 5.1 ms | 5.8 ms |
| Bash | 5.0 ms | 5.4 ms |

```bash
python3 bench/fixture_bench.py          # benchmark the real fixtures
python3 bench/fixture_bench.py --check  # verify every fixture; runs in CI
python3 bench/language_bench.py --check # synthetic one-rename smoke check
```

### Real-PR precision/recall corpus

[`fixtures/pr-corpus`](fixtures/pr-corpus) vendors before/after bytes from real
merged pull requests (13 PRs, 19 file pairs, 9 languages, 49 symbol labels and
10 container labels, 272 KB). Each pair is byte-verified against the PR
(sha256, git blob SHA-1 and unified-diff hunk application) and labelled by
reading the patch and both files — labels are not engine output.

`bench/pr_corpus.py --check` scores `changes` against symbol labels and
`container_changes` against container labels and prints per-case and aggregate
precision/recall/F1. Measured on the current release engine:

| Layer | TP | FP | FN | Precision | Recall | F1 |
|---|---:|---:|---:|---:|---:|---:|
| Symbol changes | 48 | 0 | 1 | 1.000 | 0.980 | 0.990 |
| Container changes | 10 | 0 | 0 | 1.000 | 1.000 | 1.000 |
| Combined | 58 | 0 | 1 | 1.000 | 0.983 | 0.992 |

The one miss is a C++20 header the parser reports as degraded. This is a small
curated corpus, an engineering regression signal rather than a statistical
claim; `confidence` remains a heuristic score, not a calibrated probability.

```bash
cargo build --release -p cdiff
python3 bench/pr_corpus.py --report   # metrics table
python3 bench/pr_corpus.py --check    # corpus + engine sanity (CI)
python3 bench/pr_corpus.py --json     # machine-readable metrics
```

### Correctness

- 255 tests, including an 8-test × 15-language-mode matrix (120 language cases), a 49-case real fixture corpus, 71 focused extraction tests for constants/globals, modules/namespaces, containers and decorator/generic metadata, format-only no-ops, field/property renames, cross-file moves, container moves/origin changes, class/type renames, rename propagation and local variable renames;
- changed-hunk, snippet-cap, pagination, impact-check, honest-coverage, baseline and pre-edit-reference tests, plus document-format (JSON/YAML/TOML/Markdown/SQL/Prisma) tests, including an end-to-end throwaway-git-repository contract test;
- C/C++ macro, multiple/complex typedef, preprocessor-branch, Swift-macro, Python-alias and namespace-move extraction tests, plus import/dependency-change tests;
- a 13-PR labelled real-PR corpus with measured symbol/container precision/recall (above);
- `cargo clippy --workspace --all-targets -- -D warnings` clean;
- dependency boundaries checked by `scripts/check-boundaries.sh`;
- deterministic output (same input, same type/name/location order).

Reproduce:

```bash
python3 bench/bench.py
python3 bench/git_bench.py
python3 bench/parallel_bench.py
python3 bench/language_bench.py
python3 bench/fixture_bench.py
python3 bench/pr_corpus.py --check
python3 bench/token_bench.py
./scripts/check-boundaries.sh
```

## Git-native usage

`cdiff` is an **additional tool**, not a replacement for git. It reads the
repository through git plumbing, never checks out a tree and keeps no refs,
index or cache state. `--baseline` writes only an unreferenced tree object (see
below). Worktree comparisons include untracked files that are not ignored;
`--staged` compares the index, where untracked files do not exist yet.

| Command | Meaning |
|---|---|
| `cdiff` | `HEAD..WORKTREE` |
| `cdiff --staged` | `HEAD..INDEX` |
| `cdiff <rev>` | `<rev>..WORKTREE` |
| `cdiff A..B` | `A..B` |
| `cdiff A...B` | `merge-base(A,B)..B` |
| `cdiff --base origin/main` | `merge-base(origin/main,HEAD)..WORKTREE` |
| `cdiff --from A --to B` | explicit endpoints |
| `cdiff --repo <path>` | run against another repository |
| `cdiff -- <path>...` | path filters, as in `git diff -- <path>` |
| `cdiff --baseline` | record the worktree as a tree object; prints its id |
| `cdiff --baseline <tree>` | `<tree>..WORKTREE`, including untracked files |
| `cdiff refs <symbol>` | whole-worktree references; no diff required |

Options go before `--`:

```bash
cdiff --format toon -- src/auth.ts src/api.ts
```

A useful alias:

```bash
git config --global alias.cdiff '!cdiff'
git cdiff
git cdiff --staged
git cdiff main...HEAD
```

When the range contains exactly one commit, the response includes its full
`commit` SHA string; TOON uses a short 12-character SHA. A multi-commit range or
a worktree/index comparison has no single commit, so `commit` is omitted.

## Baselines and pre-edit references

A dirty worktree mixes your edits with whatever was already there. `cdiff
--baseline` records the worktree as a **tree object** — no ref, no branch, no
index update — and prints the object id. Snapshot before editing, then compare
only what came after:

```bash
BASE=$(cdiff --baseline)    # before editing; prints a tree id
# ...edit...
cdiff --baseline "$BASE"    # only the edits since the baseline
```

`--baseline <tree>` snapshots the current worktree as a second tree and compares
the two, so untracked, non-ignored files are compared like tracked ones. The
same id also works with `--from` (`cdiff --from "$BASE"`), but a tree-to-worktree
comparison cannot tell which untracked files were already in the baseline, so
every untracked file looks newly added; prefer `--baseline <tree>`.

The tree is an unreferenced git object: it never moves a branch or changes the
index, and normal `git gc` may eventually remove it. Record a fresh baseline
when you need one.

A trusted manual recipe, if you would rather use git directly:

```bash
BASE=$(git stash create)    # writes a commit object; touches no ref or index
cdiff --from "$BASE"        # tracked changes only; stash create skips untracked
```

Before editing, ask who already uses a symbol. `cdiff refs` runs the same
one-shot lexical index as `--impact indexed`, but on its own:

```bash
cdiff refs getUser --format toon
cdiff refs User.fetch --format json --sites 50
cdiff refs cookie --container Store --format toon   # same as `refs Store.cookie`
```

Sites are classified `code`, `comment`, `string` or `doc`, and the response
reports `code_references` and `text_references` separately. It is a name-level
scan, not a type-checked call graph. Member names are qualified: for
`Store.cookie` the scan counts `Store.cookie`, member access (`.cookie`,
`?.cookie`, `Type::cookie`, `->cookie`) and bare mentions in files that mention
`Store`, so same-named locals elsewhere do not inflate the count. An
unqualified name such as `main` still scans the whole tree; use
`--container <Type>` (HTTP `container=`, MCP `container`) when the member’s
container is known.

## Risk and filtering

Every JSON response includes:

```json
"counts": {"add": 0, "remove": 0, "rename": 1, "moved": 0, "modify": 2, "breaking": 1},
"risk": {
  "level": "high",
  "reasons": ["breaking_public_change"]
}
```

The risk level is evidence-based:

- `high` — a breaking public change, or degraded parsing;
- `medium` — ambiguous/low-confidence matches, unparsed changed files, or
  changed files excluded by the path scope;
- `low` — no high/medium evidence.

`unparsed_changed_files` and `path_scope_excluded_files` mean the response is a
partial view. They are risk evidence precisely because a negative result from a
partial view must not be read as “nothing changed”.

`reasons` is deliberately a list of causes, not a probability. Ambiguous
candidates are marked in `attributes.ambiguous` and lower the confidence.

Use `--public-only` (HTTP `public_only=true`, MCP `public_only: true`) to keep
only changes to public symbols. Path filtering is already available with
`-- <path>` / repeated `path`.

### Digests, kinds and generated files

A large commit can produce hundreds of field-level changes. For review, ask for
the compact projection instead of paging through rows:

```bash
cdiff <range> --detail digest --exclude-kind field --impact off
```

`--detail digest` still parses and matches the whole set, then returns
`changes: []` plus `aggregates`:

- `aggregates.changes`, `.files_seen`, `.files_with_changes` and `.breaking`
  are whole-set totals. `files_seen` counts every changed file (same as
  `coverage.files_seen`); `files_with_changes` counts only files with a change
  after the kind/public filters. `aggregates.files` remains as a deprecated
  schema-1.3 alias for `files_with_changes`;
- `aggregates.by_kind` and `aggregates.by_role` break the set down without
  paging. They are siblings of `groups`, not fields inside it;
- `aggregates.groups` is the primary breakdown selected by
  `--group-by file|role|kind` (default `file`), with per-group kind counts.
  There is no top-level `groups` object: tool authors must read
  `aggregates.groups`. Groups are bounded (1000) and truncation is reported.

`--kind function,const` and `--exclude-kind field` filter the matched set (and
therefore the aggregates) before paging; HTTP and MCP accept `kind`,
`exclude_kind` and `group_by`. `--detail summary` is still a normal paged
response, just without snippets and impact.

Generated files (lockfiles, `*.tsbuildinfo`, minified bundles, source maps,
`dist/`, `coverage/`, `node_modules/`, generated-code directories) are skipped
by default in git comparisons and reported as `coverage.skipped[]` with
`reason: "generated"`; `coverage.generated_files` counts them and
`file_role` labels them `generated`. Pass `--include-generated`
(`include_generated=true` in HTTP, `include_generated` in MCP) to analyze them.
Inline `--old`/`--new` comparisons always analyze the explicit input.

## Agent integration

The full guide, including MCP configuration and a copy-paste `AGENTS.md` block,
is in [docs/agents.md](docs/agents.md).

```bash
# Cheap first call: no parsing, no semantic claims
cdiff --stat --format toon

# Bounded semantic view (100 changes/page by default)
cdiff --format toon --base origin/main

# Full contract with snippets, coverage and reference checks
cdiff --format json --from HEAD~10 --to HEAD
```

- **Before editing**, `cdiff refs <symbol>` gives the same indexed sites without
  needing a change. **Before editing in a dirty tree**, `cdiff --baseline`
  records the current worktree so the next diff contains only your edits.
- The default reference check is `indexed` for **every output format** (JSON,
  TOON, text) and every surface (CLI, HTTP, MCP); `--format` changes the
  projection, never the reference semantics. `--impact repo` is the explicit
  cheaper `text_scan`.
- **JSON** is the stable contract: evidence, confidence, attributes, hunks,
  coverage, per-file `role`, impact, pagination and timings.
- **TOON** is the compact projection of the same response.
- **`--format agent`** is an alias for `--format toon`.
- **`--stat`** is a parse-free manifest. `detail: "manifest"` is explicit, so a
  manifest can never be mistaken for a semantic result.
- Output is bounded by `--limit` (default 100; `0` = unlimited), `--offset`,
  `--snippet-lines` (default 4 per side), `--max-hunks` (default 8 per change)
  and `--impact-sites` (default 3 per change). The limit pages `changes`,
  `container_changes` and `file_changes` rows independently; totals stay in
  `counts`, `stats` and `pagination`, and `coverage.files_seen` always reports
  every changed file. Truncation is reported,
  never silent.
- Every response has `coverage`: `files_seen`, `files_parsed`,
  `files_skipped`, `files_degraded`, `generated_files`, a bounded `skipped[]`
  list with reasons, the applied path `scope`, `excluded_files` and a bounded
  `excluded[]` path list. A summary that reports no semantic changes always
  states how many files were parsed and how many were not analyzed.
- `--stat` is honest about being a manifest: `coverage.files_skipped` is `0`,
  `coverage.skipped[]` is empty (nothing was skipped), and
  `coverage.manifest_only_files` reports the listed files.
- Renames, removals and signature changes carry `impact`: the default
  whole-tree lexical index (`method: "index"`) or a plain textual scan
  (`method: "text_scan"` with `--impact repo`) for stale references or call
  sites, with a scope and capped sites. Indexed impact reports
  `code_references` and `text_references` separately and marks each site
  `code`, `comment`, `string` or `doc`. `status: "no_references_found"` means
  the search found none; it is not a type-checker proof.
- `changes[].role` and `file_changes[].role` are `source`, `test`, `docs`,
  `migration`, `config` or `generated` (path heuristic; absent for unknown
  files), so a docs-only or migration-only change is explicit rather than
  looking like routine code. Paired SQL migrations carry
  `attributes.direction: up|down` and `attributes.migration: {name, direction}`.
- `--fail-on changes|breaking|unparsed|stale-refs` makes CI exit 1 after
  printing the response when the condition matches. Generated skips do not
  count as unparsed. `stale-refs` is deliberately conservative: it gates on
  unambiguous **renames** only. Removals, cross-parent moves and ambiguous
  matches are still reported with impact, but they do not fail CI because
  lexical `.name` matches can point at unrelated same-named members. Review
  the `sites` before treating the gate as proof.

Example TOON output (trimmed):

```text
v: "1.5"
lang: typescript
summary: "2 changes, 0 container changes, 1 file change, 2 of 3 parsed, 8 lines, 27ms, 1 unparsed"
risk: high
risk_reasons[2]: breaking_public_change,unparsed_changed_files
counts: add=1 remove=0 rename=1 moved=0 modify=0 breaking=1 containers=0
detail: full
coverage: seen=3 parsed=2 skipped=1 degraded=0 generated=0 manifest=false manifest_files=0 excluded=0 skipped_truncated=false
changes[2]{n,type,kind,name,old_file,old_line,new_file,new_line,confidence,flags,role}:
  1,rename,fn,getUser,2,1,2,1,97,B,source
  2,add,const,extra,0,0,3,5,100,x,source
hunks[2]{n,old,new,removed,added,truncated}:
  1,1-1,1-1,"-export function fetchUser(id: string) {","+export function getUser(id: string) {",false
impact[1]{n,kind,status,method,refs,code,text,scope,sites,truncated}:
  1,stale,found,index,1,0,1,"repo:HEAD","README.md:2",false
skipped[1]{path,reason}:
  docs.txt,unsupported_language
```

`flags`: `B` breaking, `P` parse degraded, `?` low confidence, `A` ambiguous,
`x` none.

### Exit codes

| Code | Meaning |
|---:|---|
| 0 | Success. |
| 1 | `--fail-on changes` or `--fail-on breaking` matched; the response is already on stdout. |
| 2 | Invalid usage or request. |
| 3 | Git or file access error, including a file above `--max-file-bytes`. |
| 4 | Internal error. |
| 5 | Unexpected output error. |

## HTTP API

```bash
cdiff-api --host 127.0.0.1 --port 8787
```

Use `GET` for git ranges and `POST` for inline code or larger requests.

```bash
# Git range, compact output, gzip
curl --compressed \
  'http://127.0.0.1:8787/v1/diff?repo=.&revspec=main...HEAD&format=toon'

# Path filter
curl 'http://127.0.0.1:8787/v1/diff?revspec=HEAD~1..HEAD&path=src/auth.ts'

# Inline code
curl -X POST 'http://127.0.0.1:8787/v1/diff?format=json' \
  -H 'content-type: application/json' \
  -d '{"source":{"type":"inline","language":"typescript","old":"...","new":"..."},"options":{}}'

# Pre-edit references for one symbol
curl 'http://127.0.0.1:8787/v1/refs?symbol=getUser&repo=.&format=toon'
```

| CLI | HTTP |
|---|---|
| `--repo` | `repo` |
| `--from` / `--to` | `from` / `to` |
| `--staged` | `staged=true` |
| `--base` | `base` |
| `--merge-base` | `merge_base=true` |
| `--min-confidence` | `min_confidence` |
| `--public-only` | `public_only=true` |
| `--kind` / `--exclude-kind` | `kind=function,const` / `exclude_kind=field` |
| `--group-by` | `group_by=file\|role\|kind` |
| `--include-generated` | `include_generated=true` |
| `--stat` / `--detail` | `detail=manifest\|summary\|digest\|full` |
| `--impact` | `impact=off\|changed\|indexed\|repo` |
| `--limit` / `--offset` | `limit` / `offset` |
| `--snippet-lines` / `--max-hunks` | `snippet_lines` / `max_hunks` |
| `--no-snippets` | `snippets=false` |
| `-- <path>` / `--scope` | repeated `path` |
| `--format` | `format` |
| `--pretty` | `pretty=true` |
| `cdiff refs <symbol>` | `GET /v1/refs?symbol=...` |
| `cdiff refs <member> --container <Type>` | `GET /v1/refs?symbol=...&container=...` |

Responses use `application/json`, `text/toon` or `text/plain`. Gzip is
negotiated with `Accept-Encoding: gzip`. Errors are JSON:
`{"error":{"code","message","hint"}}`. `/v1/diff` follows
[response-v1.schema.json](docs/schema/response-v1.schema.json);
`/v1/refs` follows [refs-v1.schema.json](docs/schema/refs-v1.schema.json).

## MCP

```bash
cdiff-mcp
```

Tools:

- `diff_worktree` — HEAD vs working tree, or HEAD vs index with `staged`.
- `diff_range` — any two revisions, with optional `merge_base` and path filters.
- `diff_manifest` — cheap manifest (`--stat`), no parsing and no semantic
  claims. Use it first on large changes.
- `diff_files` — two source strings, including JSON/YAML/TOML/Markdown/SQL.
- `references` — pre-edit whole-repo reference lookup for one symbol, with
  `sites` classified `code`, `comment`, `string` or `doc`.

MCP tools return TOON by default; pass `format: "json"` for the full contract.
They accept `detail`, `impact`, `limit`, `offset`, `snippets`, `snippet_lines`,
`max_hunks`, `impact_sites`, `min_confidence` and `public_only`; `references`
accepts `symbol`, `repo`, `sites` and `format`. See
[`examples/mcp-config.json`](examples/mcp-config.json).

## Design notes

The early product and architecture notes are in [docs/design.md](docs/design.md).
They are exploratory; the README and [docs/architecture.md](docs/architecture.md)
describe the current implementation.

## Limitations

- “Semantic” means structural + reference-aware normalization, not formal
  equivalence.
- Local scope handling is lightweight: shadowing and forward references are
  heuristics, not compiler guarantees.
- `deep` and `auto` modes currently resolve to `fast`; there is no persistent
  reference graph or cache. The default `--impact indexed` builds a one-shot
  lexical whole-repo index (code vs comment/string/doc); `--impact repo` is the
  cheaper textual `git grep` scan. Neither is a type-checked reference graph,
  and `cdiff refs` uses the same index.
- JSON/YAML/TOML/Markdown/SQL extractors are heuristic line/structure parsers,
  not full language parsers. TOML support covers tables, array tables,
  dotted/quoted keys and multi-line values, but is not a full TOML validator.
- File roles are path heuristics, not build-system knowledge.
- Dependency changes are line-oriented specifier lists; they are not resolved
  packages or symbol-level import graphs.
- C/C++ preprocessor macros are extracted as declarations, not expanded;
  conditional branches are kept as branch-scoped declarations rather than one
  canonical definition.
- C/C++ macros are extracted and compared as declarations; they are not
  expanded. Rust macro definitions/invocations remain unextracted.
- No authentication, remote repository URLs or multi-tenant hosting for
  `cdiff-api`; run it locally.
- Multi-commit ranges expose no single commit yet. A `--history` mode is future
  work.
- `cdiff-api` has no global concurrency semaphore; add one for hosted use.
- `cdiff-mcp` processes stdio requests sequentially; each request is internally
  parallel.
- C/C++ preprocessor-heavy code and Swift argument labels are parsed
  structurally; they are not a compiler-grade semantic model.

## Name

`cdiff` is the project name and crates.io package. An older Python tool also
uses the name `cdiff`; if both are installed, check `PATH` and prefer the binary
installed by `cargo install cdiff`.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) and [docs/release.md](docs/release.md). The short version:

```bash
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
./scripts/check-boundaries.sh
```

## License

MIT. See [LICENSE](LICENSE).
