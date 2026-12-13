# cdiff — design notes

> Exploratory design notes. The [README](../README.md) and
> [architecture](architecture.md) describe the current implementation; this
> document records the reasoning and the roadmap.

## 1. Product thesis

`git diff` answers: *which lines changed?*

`cdiff` answers: *which symbols changed, and how?*

The target user is a reviewer or a coding agent facing a refactor where 400
lines changed but only a handful of things actually happened. The value is not
a prettier patch. It is a smaller, structured, deterministic answer:

- a function was renamed;
- a helper moved from one file to another;
- a public signature changed;
- a file was renamed and its child symbols moved with it;
- a formatting-only change produced no semantic changes.

An agent can then decide which files to read, which tests to run and what to
put in a pull-request description. A reviewer can focus on the semantic delta.

## 2. Non-goals

- Formal program equivalence.
- Executing code, builds or tests.
- Replacing `git diff` for applying patches.
- LLM-generated review comments inside the engine.
- Every language and every framework-specific construct in the first release.
- Reconstructing every intermediate refactoring across a long history.

“Semantic” means **structural plus reference-aware normalization**, not a proof
of behavioral equivalence.

## 3. Interfaces

The engine is shared by three thin frontends:

| Frontend | Best for |
|---|---|
| `cdiff` CLI | Local work, shell agents and git hooks |
| `cdiff-api` | Local sidecars, CI and hosted services |
| `cdiff-mcp` | Agent frameworks with MCP support |

The CLI is the reference for parameters. HTTP maps the same parameters to query
strings and a JSON body; MCP maps them to tool arguments.

### Git-native grammar

The goal is that an agent already fluent in `git diff` does not need a new
mental model:

| Command | Meaning |
|---|---|
| `cdiff` | `HEAD..WORKTREE` |
| `cdiff --staged` | `HEAD..INDEX` |
| `cdiff <rev>` | `<rev>..WORKTREE` |
| `cdiff A..B` | `A..B` |
| `cdiff A...B` | `merge-base(A,B)..B` |
| `cdiff --base origin/main` | `merge-base(origin/main,HEAD)..WORKTREE` |
| `cdiff -- <path>` | git-style path filter |

## 4. Architecture

```
CLI ─┐
HTTP ├─> sd-engine ─> sd-core
MCP ─┘        │        └─> sd-lang
              └─> sd-git

CLI/HTTP/MCP ─> sd-format ─> sd-core
```

| Crate | Responsibility |
|---|---|
| `sd-core` | Semantic model, normalization, matching, output schema |
| `sd-lang` | tree-sitter adapters for TS/TSX, JavaScript, Python, Go, Rust, PHP, C, C++, Zig, Java, C#, Swift, Ruby and Bash |
| `sd-git` | Git object access, raw diff, worktree/index, commit metadata |
| `sd-engine` | Shared orchestration: parse, match, stats, commit |
| `sd-format` | JSON, TOON and text renderers |
| `cdiff` | CLI transport |
| `cdiff-api` | HTTP transport |
| `cdiff-mcp` | MCP stdio transport |

The boundaries are enforced by `scripts/check-boundaries.sh`. Frontends must
not parse source or run git; `sd-engine` must not know about clap, axum or MCP.

TypeScript and JavaScript share a dedicated JS/TS extractor; Python and Go have
dedicated adapters. Rust, PHP, C, C++, Zig, Java, C#, Swift, Ruby and Bash share
a conservative C-like adapter. Every one of them still uses
its own tree-sitter grammar; “C-like” describes shared extraction logic, not a
regex or text-based fallback. Grammar coverage is not the same thing as equal
language-specific semantic maturity; the former is broad, the latter is
deliberately incremental.

## 5. Semantic model

For each file, the parser extracts:

- functions and methods;
- classes, interfaces, type aliases, structs, enums;
- parameters, return types, generics, decorators and modifiers;
- a normalized body fingerprint;
- imports and doc comments (roadmap).

Each symbol records:

- kind, name and qualified name;
- source ranges on both sides;
- a signature hash;
- a body hash;
- token shingles for fuzzy matching;
- visibility and parse quality.

## 6. Matching pipeline

1. **Exact identity** — kind, name, signature and body hash.
2. **Same qualified name** — same symbol even when the body changed.
3. **Exact body hash** — rename and move candidates.
4. **Same file/signature** — a replacement at roughly the same position.
5. **Parent mapping** — methods of a renamed or moved class/type.
6. **Fuzzy** — weighted body, signature, name, scope and size similarity.
7. **Residual** — add or remove.

Noise reduction is a first-class part of the pipeline:

- local variable names are normalized;
- parameter names are normalized where the language does not use them as
  contract (TypeScript, Go, Rust, C, C++, Java, C#, PHP, Zig), and preserved
  where they are contract (Python, Swift argument labels);
- a moved file does not produce one move per child symbol;
- a renamed class/type does not produce one move per method;
- a renamed callee does not mark every caller as modified;
- declaration order is ignored at module/class level;
- comments and formatting are ignored.

Every change carries a confidence score and evidence strings. A false positive
is more expensive than a false negative, so ambiguous matches are reported
conservatively.

## 7. Git integration

`sd-git` reads blobs through `git cat-file --batch`, gets the changed-file set
through `git diff --raw`, and never checks out a tree. The diff and content
processes are launched concurrently so their startup costs overlap.

The mode is endpoint-based. If the range contains exactly one commit, the
response includes its SHA. Multi-commit attribution is future work: it requires
walking commits and running the semantic diff per commit.

## 8. Output contracts

JSON is the canonical contract. It contains the engine version, grammar
versions, changes, locations, confidence, evidence, attributes, stats and
warnings.

TOON is a compact projection for LLM prompts, not a second contract. It
flattens the response into tabular arrays:

- `files` once, with numeric IDs;
- one row per change;
- optional `renames` and `signatures` tables;
- optional `commit` SHA for a single-commit range.

The response also carries `counts` (add/remove/rename/moved/modify/breaking)
and an evidence-based `risk` object. `confidence` is a heuristic match score,
not a calibrated probability; ambiguous candidates are explicitly marked and
capped below the high-confidence bucket. `public_only` filters to public symbols.

The HTTP API negotiates `application/json`, `text/toon` or `text/plain` and
supports gzip.

## 9. Benchmark plan

Metrics to publish:

- latency p50/p95 for single files, large files, git ranges and multi-file
  changes;
- token size JSON vs TOON;
- rayon scaling with one, four and default threads;
- rename/move precision and recall on a labelled corpus;
- zero false positives on formatting-only, local-rename and no-op refactors;
- percentage of changed lines explained by a semantic change or an ignored
  category.

The current benchmark scripts cover latency, TOON size, parallel scaling and
the git path. A 100-PR corpus with manual labels is the next evaluation step.

## 10. Roadmap

1. HTTP authentication, remote repositories and a concurrency semaphore.
2. A 100-PR benchmark corpus and a published report.
3. `--history` for multi-commit attribution.
4. Documentation and import/dependency changes.
5. A content-addressed cache keyed by blob OID and extractor version.
6. GitHub Action and MCP packaging.
7. Additional languages and deeper language-specific semantics after the current
   fourteen-language core is stable.

## 11. Risks

| Risk | Mitigation |
|---|---|
| “Semantic” is overclaimed | Strict definition, confidence and evidence |
| False positive rename/move | Conservative thresholds, no-op tests |
| tree-sitter parse errors | `parse_degraded`, confidence cap, warnings |
| Huge repositories | Fast mode, path filters, caching, limits |
| API abuse | Auth, quotas, timeouts, sandboxing |
| Name collision | `cdiff` is also an older Python diff viewer; check PATH and trademark |
| Benchmark overfitting | Separate dev/test splits, synthetic oracle plus real PRs |

## 12. Naming

`cdiff` is the project and crates.io package. The name has been used by an older
Python colored-diff tool, so packaging and PATH need care. The crates.io names
for `cdiff`, `cdiff-api`, `cdiff-mcp` and the `sd-*` internals are currently
free; verify trademark and domain before a larger launch.
