# cdiff

[![CI](https://github.com/CamTosh/cdiff/actions/workflows/ci.yml/badge.svg)](https://github.com/CamTosh/cdiff/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/cdiff.svg)](https://crates.io/crates/cdiff)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)

**Semantic diff for TypeScript/JavaScript/TSX, Python, Go, Rust, PHP, C, C++, Zig, Java, C#, Swift, Ruby and Bash — for humans and coding agents.**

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
- a reviewer wants to see API changes, moves and renames without line noise;
- CI needs to detect a breaking public signature change;
- a tool needs a stable JSON contract instead of parsing patch text.

It is **not** a formal equivalence checker, a code executor or a replacement for
`git diff` when applying a patch.

## Install

```bash
cargo install cdiff
```

This installs the `cdiff` CLI. The HTTP and MCP frontends are separate binaries:

```bash
cargo install cdiff-api
cargo install cdiff-mcp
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
| Python | `.py` `.pyi` | functions, methods, classes, constants/globals, decorators, generics | dedicated |
| Go | `.go` | functions, methods, structs, interfaces, types, constants, package, generics, struct tags | dedicated |
| Rust | `.rs` | functions, methods, structs, enums, traits, type aliases, constants, modules, attributes, generics, impl/trait containers | C-like |
| PHP | `.php` `.phtml` | functions, methods, classes, interfaces, traits, enums, constants, namespaces, attributes | C-like |
| C | `.c` `.h` | functions, structs, unions, enums, file-scope constants/globals | C-like |
| C++ | `.cc` `.cpp` `.cxx` `.hpp` `.hh` `.hxx` `.ipp` | functions, methods, classes, structs, unions, enums, aliases, constants/globals, namespaces, templates, attributes | C-like |
| Zig | `.zig` | functions, methods, structs, enums, unions, top-level constants/globals | C-like |
| Java | `.java` | methods, constructors, classes, interfaces, enums, records, constants, package/module, annotations, generics | C-like |
| C# | `.cs` | methods, constructors, classes, interfaces, structs, enums, records, delegates, constants, namespaces, attributes, generics | C-like |
| Swift | `.swift` | functions, methods, initializers, classes, structs, enums, protocols, extensions, type aliases, top-level constants, attributes, generics | C-like |
| Ruby | `.rb` `.rake` | methods, singleton methods, classes, modules, constants, globals, `attr_*` fields | C-like |
| Bash | `.sh` `.bash` | functions, top-level variables and readonly constants | C-like |

The semantic matcher is shared across languages. A rename, move, add, remove or
signature change has the same JSON shape everywhere, and a structural change
(namespace/impl/extension/module) is reported in a separate
`container_changes` array.

**Coverage is not equal maturity.** Every language is a `LanguageAdapter`
behind one interface; TypeScript/JavaScript share a dedicated JS/TS adapter and
Python/Go have dedicated adapters, while the other languages are per-language
adapters over a conservative shared C-like traversal. The JSON exposes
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

# Compact output for an agent
cdiff --format toon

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
6. **Format** JSON, TOON or text.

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

The corpus in [`fixtures/languages`](fixtures/languages) ([format docs](fixtures/languages/README.md)) contains 42 real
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
merged pull requests (13 PRs, 19 file pairs, 9 languages, 46 symbol labels and
10 container labels, 272 KB). Each pair is byte-verified against the PR
(sha256, git blob SHA-1 and unified-diff hunk application) and labelled by
reading the patch and both files — labels are not engine output.

`bench/pr_corpus.py --check` scores `changes` against symbol labels and
`container_changes` against container labels and prints per-case and aggregate
precision/recall/F1. Measured on the current release engine:

| Layer | TP | FP | FN | Precision | Recall | F1 |
|---|---:|---:|---:|---:|---:|---:|
| Symbol changes | 45 | 0 | 1 | 1.000 | 0.978 | 0.989 |
| Container changes | 10 | 0 | 0 | 1.000 | 1.000 | 1.000 |
| Combined | 55 | 0 | 1 | 1.000 | 0.982 | 0.991 |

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

- 169 tests, including an 8-test × 15-language-mode matrix (120 language cases), a 42-case real fixture corpus, 68 focused extraction tests for constants/globals, modules/namespaces, containers and decorator/generic metadata, format-only no-ops, field/property renames, cross-file moves, container moves/origin changes, class/type renames, rename propagation and local variable renames;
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
repository through git plumbing, never checks out a tree and stores no state.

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
- `medium` — ambiguous or low-confidence matches;
- `low` — no high/medium evidence.

`reasons` is deliberately a list of causes, not a probability. Ambiguous
candidates are marked in `attributes.ambiguous` and lower the confidence.

Use `--public-only` (HTTP `public_only=true`, MCP `public_only: true`) to keep
only changes to public symbols. Path filtering is already available with
`-- <path>` / repeated `path`.

## Agent integration

```bash
cdiff --format toon --base origin/main
cdiff --format json --from HEAD~10 --to HEAD
```

- **JSON** is the stable, full contract: evidence, confidence, attributes,
  timings.
- **TOON** is the compact agent view.
- **`--format agent`** is an alias for `--format toon`.
- `cdiff-mcp` exposes the same engine through MCP tools and defaults to TOON.

Example TOON output:

```text
v: "1.0"
lang: typescript
summary: "2 changes, 1 file, 6 lines, 4ms"
risk: high
risk_reasons[1]: breaking_public_change
counts: add=0 remove=0 rename=1 moved=0 modify=1 breaking=2
files[1]{id,path}:
  1,src/api.ts
changes[2]{n,type,kind,name,old_file,old_line,new_file,new_line,confidence,flags}:
  1,rename,fn,getUser,1,12,1,12,99,B
  2,modify,fn,login,1,31,1,31,95,B
renames[1]{n,from,to}:
  1,fetchUser,getUser
signatures[1]{n,before,after}:
  2,"login(email: string): Promise<Session>","login(email: string, remember: boolean): Promise<Session>"
```

`flags`: `B` breaking, `P` parse degraded, `?` low confidence, `A` ambiguous,
`x` none.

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
| `-- <path>` | repeated `path` |
| `--format` | `format` |
| `--pretty` | `pretty=true` |

Responses use `application/json`, `text/toon` or `text/plain`. Gzip is
negotiated with `Accept-Encoding: gzip`. Errors are JSON:
`{"error":{"code","message","hint"}}`.

## MCP

```bash
cdiff-mcp
```

Tools:

- `diff_worktree` — HEAD vs working tree, or HEAD vs index with `staged`.
- `diff_range` — any two revisions, with optional `merge_base` and path filters.
- `diff_files` — two source strings.

MCP tools return TOON by default; pass `format: "json"` for the full contract.

## Design notes

The early product and architecture notes are in [docs/design.md](docs/design.md).
They are exploratory; the README and [docs/architecture.md](docs/architecture.md)
describe the current implementation.

## Limitations

- “Semantic” means structural + reference-aware normalization, not formal
  equivalence.
- Local scope handling is lightweight: shadowing and forward references are
  heuristics, not compiler guarantees.
- `deep` and `auto` modes currently resolve to `fast`; whole-repo reference
  indexing and caching are not implemented.
- No docs/imports/dependency changes yet.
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
