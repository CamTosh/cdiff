# Changelog

## 0.3.3 — 2026-12-23

`schema_version` is `1.5`. All changes are additive.

### Added

- **Runtime control nodes.** TypeScript/JavaScript/TSX now extract `if`, guard,
  `switch` and `switch`-arm, loop-test and ternary conditions as entities
  separate from declarations. A condition change no longer appears only as the
  enclosing function `modify`.
- **`control_changes`** reports `add`/`remove`/`modify`/`move` deltas with
  expression text and token hash, enclosing declaration/container, source range,
  branch path/labels, match evidence, confidence and ambiguity attributes.
- **`control_coverage`** reports which languages extract control nodes, the
  old/new node counts and how many changed parsed files are in unsupported
  languages. An empty `control_changes` is not silently presented as "no
  condition changed".
- Identity policy: content-addressed ids inside file/enclosing/container/branch
  scope; exact-expression anchors; in-place expression changes are `modify`;
  unique same-expression moves are `move`; duplicate gaps and multiple move
  candidates are explicitly `ambiguous`; moved-and-changed conditions are
  remove + add. See [docs/control-nodes.md](docs/control-nodes.md).
- Text and TOON views include control rows and control coverage. JSON remains
  the lossless contract for evidence and attributes.
- New extraction tests (`crates/sd-lang/tests/controls.rs`) and engine tests
  (`crates/sd-engine/tests/controls.rs`) cover duplicate conditions, insertion
  above, branch separation, moves, remove/re-add, unsupported languages, merge
  commits and squash-style commits.

## 0.3.2 — 2026-12-14

Patch release. `schema_version` remains `1.4`.

### Fixed

- **a moved symbol is reported once.** When several removed files held
  equivalent copies of the same declaration and one copy moved into a new file,
  the matcher paired one copy as a `move` and reported the others as `remove`,
  so the same symbol appeared in both counts and `aggregates.changes` overstated
  the change set. Cross-file same-name pairs now require body evidence or a
  corroborating sibling move, a copy no longer consumes a surviving same-file
  declaration, and equivalent duplicate copies collapse into one `move`. On
  `157c70b`, `counts` is now `add=3 remove=1 rename=0 moved=2 modify=0`, with
  `file_changes` unchanged at 3 and the `main` signature change kept on its
  move row.

### Documentation

- README compares raw-patch, digest and full-view token sizes for five real
  commits, including the 128k context-window line.

## 0.3.1 — 2026-12-13

Follow-up to 0.3.0. `schema_version` is `1.4` (additive over 1.3).

### Changed

- **aggregate file counts are named explicitly.** `aggregates.files_seen` is
  every changed file (same as `coverage.files_seen`);
  `aggregates.files_with_changes` is the post-kind/public-filter count.
  `aggregates.files` is kept as a deprecated 1.3 alias. The primary grouping is
  **`aggregates.groups`** (there is no top-level `groups`), now documented for
  tool authors;
- **manifest TOON has one table.** A `--stat` response emits
  `manifest_files[type,path,add,del,role]` and omits the duplicate `files[]` and
  `file_changes[]` ID tables;
- **`refs --container <Type>`** qualifies an unqualified symbol for any surface
  (`refs cookie --container Store` is `refs Store.cookie`), so generic names
  such as `main` can be narrowed when the container is known; HTTP accepts
  `container=` and MCP accepts `container`;
- **`--fail-on stale-refs` is deliberately conservative.** It now gates only on
  unambiguous, non-degraded **renames**. Removing a common field produces real
  lexical `.name` matches on unrelated objects, and cross-parent moves are
  paired heuristically, so removals and moves are still reported with impact
  but do not fail CI. Validated on the real `2426f9a` commit (no false positive)
  and on a controlled rename (fires as expected).

## 0.3.0 — 2026-12-13

A reviewer-grade release: honest manifests, generated-file suppression and a
native digest for large commits. Additive; `schema_version` is `1.3`.

### Added

- **`--detail digest`** parses and matches the whole change set, then returns
  `changes: []` plus `aggregates` instead of hundreds of rows. `--group-by
  file|role|kind` selects the primary `groups` projection, and every digest
  carries `by_role` and `by_kind`; groups are bounded and marked truncated.
  Exposed as `detail=digest` in HTTP and MCP;
- **whole-set `aggregates`** are attached to summary/full responses too, so a
  paged response still reports totals by file, role and kind without fetching
  the other pages;
- **`--kind` / `--exclude-kind`** (HTTP `kind[]` / `exclude_kind[]`, MCP arrays)
  filter the matched change set before pagination and aggregation. A 206-change
  commit becomes 82 changes with `--exclude-kind field`;
- **generated-file suppression**: lockfiles, `*.tsbuildinfo`, minified bundles,
  source maps, `dist/`, `coverage/`, `node_modules/` and generated-code
  directories are skipped by default in git comparisons, listed as
  `coverage.skipped[]` with `reason: "generated"`, counted in
  `coverage.generated_files`, and classified `role: generated`.
  `--include-generated` (`include_generated` in HTTP/MCP) analyzes them;
  explicit `--old`/`--new` input is always analyzed;
- **migration direction**: paired files get `attributes.direction: up|down` and
  `attributes.migration: {name, direction}`, so `alter_column:gsd_m` in
  `.up.sql` no longer looks like a duplicate of the `.down.sql` row;
- **`--fail-on unparsed`** fails on skipped/degraded source (generated skips do
  not count), and **`--fail-on stale-refs`** fails when a rename/removal still
  has references on the compared tree;
- **`cdiff refs Type.member`** is now qualified by container: hits are counted
  only in files that mention the container, and only when qualified, member
  access or an object key in such a file matches. `ReportFrontendResponse.events`
  drops from 160 refs to the two real object-literal keys;
- TOON gains `aggregates`, `agg_kind`, `agg_role` and `agg_group` tables and
  reports `generated`/`manifest_files` in `coverage`.

### Fixed

- **Malformed documents no longer fake removals.** A degraded document parse
  (syntax error, trailing content, nesting limit) now collapses to a single
  non-breaking `modify` of `document` with
  `evidence: ["parse_degraded", "whole_document"]`. Keys on the healthy side are
  not reported as removed, `counts.breaking` stays `0`, and
  `--fail-on breaking` cannot fire on unparseable input;
- **impact checks qualify member names.** For `Store.cookie`, only
  `Store.cookie`, member access (`.cookie`, `?.cookie`, `Type::cookie`,
  `->cookie`) or a bare mention in the declaring file counts. Same-named locals
  in other files no longer inflate `references`, so a common field name stops
  looking like hundreds of stale call sites. Top-level names still use the
  whole-tree scan;
- **`--public-only` works in git mode.** The filter was only applied to inline
  diffs; the git path now uses the same shared predicate for symbol and
  container changes;
- **`fixtures/README.md` is `docs`.** Documentation markers are checked before
  the test/fixtures path heuristic, so README/CHANGELOG/Markdown files stay docs
  wherever they live;
- **`cdiff-api --version`** prints the version instead of failing argument
  parsing;
- degraded-parse warnings now carry the parser's first syntax-error
  line:column (or the document parser's reason) instead of always blaming
  tree-sitter;
- valid TypeScript that tree-sitter-typescript 0.23 reports as syntax errors
  no longer marks the file degraded: `export type * from`,
  `export type * as ns from`, variance annotations such as
  `interface Box<in T, out U>`, and type arguments on tagged templates (the
  `db.queryRow<...>` SQL-helper pattern). The rewrite is byte-for-byte, so
  ranges and extraction still address the original source;
- **manifest coverage is no longer misleading.** `--stat` reports
  `coverage.files_skipped = 0`, an empty `skipped[]` (nothing was skipped) and
  `coverage.manifest_only_files = files_seen`; `stats.files_skipped` is `0`.
  The summary still states that nothing was parsed;
- **`--fail-on breaking` and malformed documents** are covered by regression
  tests, as are `--public-only` in git mode, generated skipping, digest/kind
  filtering, refs qualification and migration direction.

## 0.2.0 — 2026-12-13

Agent-grade detail. All additions are additive; `schema_version` is `1.2`.

### Changed-line detail

- every semantic change carries `hunks`: old/new line ranges plus capped
  `-`/`+` lines, clipped to the symbol's range. A 1,900-line function with three
  edits is one change with three hunks; a hunk that crosses into a neighbouring
  symbol is clipped rather than shown whole;
- `hunks_truncated` and `hunks[].truncated` report caps (line count and the
  200-character per-line cap) instead of silently shrinking output. `--snippet-lines` (default 4 per side) and `--max-hunks`
  (default 8) control the bound; `--no-snippets` removes snippets entirely.

### Impact checks

- renames/removals now carry a `stale_references` impact and signature changes
  a `call_sites` impact. `git grep` scans the compared tree (worktree, index or
  revision) in one process; inline mode scans the supplied new source;
- `--impact indexed` is the default: one whole-tree scan classifies every site
  as `code`, `comment`, `string` or `doc`, and reports `code_references` and
  `text_references` separately. `--impact repo` is the cheaper plain textual
  scan (`method: "text_scan"`); inline mode scans the supplied source. Neither
  claims a type-checked reference graph;
- `--impact off|changed|indexed|repo` and `--impact-sites` bound the work and
  the output;
- `cdiff refs <symbol>` exposes the same indexed lookup **before** a change,
  with JSON/TOON/text output. It is a separate payload (`RefsResponse`), not a
  synthetic diff; sites are classified `code`, `comment`, `string` or `doc`.

### Baselines and pre-edit references

- `cdiff --baseline` writes the working tree as a **tree object** (temporary
  index, no refs, no real-index update) and prints the id. Snapshot before
  editing and `cdiff --baseline <tree>` afterwards shows only the edits made
  since, untracked files included because the comparison is tree-to-tree. The
  tree is unreferenced, so a normal `git gc` may remove it eventually;
- `git stash create` is documented as a trusted tracked-only alternative; no
  state is stored between runs and the baselines participate in normal git GC.

### Honest coverage

- every response has `coverage` with `files_seen`, `files_parsed`,
  `files_skipped`, `files_degraded`, a bounded `skipped[]` with reasons, the
  applied `scope`, `excluded_files`, `manifest_only` and `impact_scan`;
- a docs-only or unsupported-file-only change can no longer print “No semantic
  changes”: the summary states parsed/skipped counts, and `risk.reasons` gains
  `unparsed_changed_files` / `path_scope_excluded_files`;
- `stats.files_changed` now equals every changed file; `stats.files_parsed`
  and `stats.files_skipped` make the split explicit;
- a pure file rename/removal is counted in `stats.file_changes` and the
  summary, so it is not reported as "no changes";
- worktree comparisons include untracked (non-ignored) files; `--staged` still
  compares only the index.

### Document formats

- JSON and YAML object keys/values, TOML tables/array tables/keys, Markdown
  sections and SQL tables/columns/indexes/views/functions produce semantic
  changes, with file extension detection and `--language` support;
- JSONC comments and trailing commas are tolerated; trailing non-whitespace
  content and nesting deeper than 128 levels are `parse_degraded` with a
  whole-document change, not a crash or an empty result.

### Agent plumbing and contracts

- `--stat` / `detail=manifest` / MCP `diff_manifest`: a parse-free file manifest
  with per-file insertion/deletion counts and `manifest_only: true`;
- `--limit` / `--offset` pagination for `changes`, `container_changes` and
  manifest `file_changes`, with per-collection `pagination` totals and a
  next-page hint. Default page size is 100; `0` means unlimited;
- `--scope <path>` reports the excluded changed-file count and a bounded
  `coverage.excluded[]` path list; a rename that crosses the scope boundary is
  flagged instead of being counted twice;
- documented exit codes (`0`, `1` for `--fail-on changes|breaking`, `2`, `3`,
  `4`, `5`); stdout-only, no pager, no prompts;
- JSON schema `1.2` adds `detail`, `coverage`, `pagination`, `change.hunks`,
  `change.impact`, document languages, `fileChange.modify` and manifest counts;
  TOON view `1.2` adds `detail`, `coverage`, `page`, `hunks`, `impact` (with
  `method`), `role` columns and `skipped` tables;
- `changes[].role` and `file_changes[].role` classify each change or path as
  `source`, `test`, `docs`, `migration` or `config` (path heuristic, absent when
  unknown), so a docs-only or migration commit is explicit;
- HTTP query parameters and MCP tool arguments cover the new options; MCP adds
  `diff_manifest` and `references`; HTTP adds `GET /v1/refs`;
- prebuilt-binary installer (`scripts/install.sh`), MCP config example and
  `docs/agents.md` with an `AGENTS.md` snippet, recipes and trust rules.

### Language coverage

- **C/C++ macros**: `#define` object and function macros are extracted as
  `symbol_kind: "macro"` with their parameter signature and body. Preprocessor
  branches keep both definitions with a `branch` path on the location and a
  `branch` before/after attribute when the condition changes;
- **C/C++ typedefs**: multiple declarators in one `typedef`, function-pointer
  typedefs, array/function types and complex declarators are extracted; function
  pointer variables (`void (*fp)(int) = ...`) are declarations now;
- **Swift macros**: `macro` declarations (5.9+) are extracted with their
  attributes, generic parameters, parameter signature and external definition;
- **Python aliases**: legacy `Alias = Original` / `Alias = list[int]`
  assignments become type aliases; ALL_CAPS assignments stay constants;
- **namespace moves**: a namespace/module/extension moved under a different
  parent is paired by subtree similarity and reported as a container `move`
  instead of remove + add;
- **indexed whole-repo references** (`--impact indexed`, the default): candidate
  files are discovered with one `git grep`, read once, and lexically classified
  as `code`, `comment`, `string` or `doc`. Impact reports `code_references` and
  `text_references` separately with `method: "index"`; still no daemon or
  persistent index;
- **TOML**: `.toml` is a document format now, with tables, array tables,
  dotted/quoted keys, scalar/array/inline-table values and multi-line strings;
- **Prisma schemas**: `.prisma` files are parsed as document formats;
  `model`/`view`/`type`/`enum`/`datasource`/`generator` blocks, fields, enum
  values and `@@` attributes produce semantic changes. A line/block extractor
  is used instead of `tree-sitter-prisma` because that crate requires Rust 1.90
  while cdiff's MSRV is 1.87;
- **SQL migrations**: `.psql` is recognized as SQL; psql meta-commands and
  `COPY ... FROM stdin` payloads are skipped; dbmate `-- migrate:up` /
  `-- migrate:down` sections become `migrate:up`/`migrate:down` branches, and
  Prisma-style table constraints and `ALTER TABLE ... ADD CONSTRAINT` are
  extracted as constraints rather than fields;
- **dependency changes**: `dependency_changes` now reports added/removed
  import/include specifiers for TypeScript/JavaScript, Python, Go, Rust, C/C++,
  Java, C#, Swift, PHP, Ruby, Bash and Zig, and text/TOON render them;
- the real-PR corpus labels include the new macro and branch-aware declarations;
  measured symbol precision 1.000 / recall 0.980 / F1 0.990.

### Tests

- changed-hunk/snippet-cap/pagination tests, impact-check tests, baseline and
  pre-edit-reference tests, document-format tests, and an end-to-end
  throwaway-git-repository contract test covering coverage, impact sites,
  manifest, scope accounting and paging;
- C/C++ macro/typedef/branch, Swift macro, Python alias, namespace move and
  import/dependency tests;
- fixture corpus grows with JSON, YAML, TOML, Markdown and SQL pairs.

## 0.1.0 — 2026-12-13

First public release.

### Semantic model

- **constants and globals are public API**: TypeScript/JavaScript, Python,
  Rust, C, C++, PHP, Java, C#, Swift, Ruby, Bash and Zig extract `const`/`var`
  symbols (Go already did). Java/C# `const` fields and Ruby `attr_*` accessors
  are classified as constants/fields, and PHP now extracts every property in a
  multi-property declaration;
- **module and namespace declarations are public API**: Rust `mod` (inline and
  declaration-only), C++/C#/PHP/TypeScript namespaces and Java
  `package`/`module` declarations produce `module` symbols; Go `package`
  clauses are reported as module symbols. Module/namespace structural changes
  are reported once, through the container layer;
- **decorators/annotations/attributes and generics are first-class
  `SymbolMetadata`**: parsed and normalized per language, hashed into the
  signature, and exposed as `attributes.metadata.decorators` /
  `attributes.metadata.generics` (before/after) with `metadata` in
  `attributes.aspects`. Rust attributes, Java annotations, C#/PHP attributes,
  TS/Python decorators, Swift attributes and Go struct tags are covered;
- **a real container-change model**: Rust `impl` blocks (inherent/trait origin)
  and `trait` blocks, C++/C#/PHP/TypeScript namespaces/modules, Swift
  extensions and Ruby modules are extracted with scopes and signatures. A
  container move/rename collapses child moves, a Rust impl origin change is a
  single container `modify` with `attributes.origin`, impl generic/lifetime
  changes are a container `modify` with `attributes.signature`, and
  namespace/module declaration changes are reported through the container layer
  instead of duplicated as symbols;
- **labelled real-PR corpus**: [`fixtures/pr-corpus`](fixtures/pr-corpus)
  vendors 13 merged PRs (19 file pairs, 9 languages, 46 symbol + 10 container
  labels) verified byte-for-byte against GitHub, with `bench/pr_corpus.py`
  reporting symbol and container precision/recall/F1 against human labels.
  Measured on this release: symbol P 1.000 / R 0.978 / F1 0.989, container
  P 1.000 / R 1.000 / F1 1.000 (one known parse-degraded C++20 miss). CI runs
  `--check`;
- **extraction is refactored into per-language adapters behind a common
  `LanguageAdapter` interface** (`language`, `grammar`, `parse`,
  `capabilities`), with a `Capabilities` table used by tests and documented in
  the capability matrix. Dedicated TS/JS, Python and Go adapters; per-language
  C-like adapters over one shared traversal engine.

### Contracts and tooling

- response schema is now `1.1` (additive): `container_changes`,
  `counts.containers`, `stats.container_changes`; TOON gains a
  `container_changes` table and text output lists container changes;
- `docs/capability-matrix.md`, `docs/architecture.md`, `docs/design.md`,
  `docs/toon-v1.md`, `docs/adding-a-language.md`, README and fixture docs
  describe the measured support and the remaining gaps (macros, complex
  typedefs, preprocessor branch selection);
- `bench/pr_corpus.py --check` runs in CI;
- inline comparison (`--old/--new`, `POST /v1/diff`, `diff_files`) reports each
  side's own path and can detect a file rename; `path` is still accepted as an
  alias for the new `old_path` field;
- a symbol renamed inside a moved or renamed file is reported as `rename`
  instead of being collapsed into the file change;
- `Language::ALL`, coverage tests, the adapter registry and the capability
  contract fail when a language is missing a parser, adapter or fixture case;
- CI validates the JSON schemas and tests on Windows, with locked builds.

### Foundation

- semantic diff for TypeScript/TSX, JavaScript, Python, Go, Rust, PHP, C, C++, Zig, Java, C#, Swift, Ruby and Bash;
- rename, move, modify, add and remove at symbol level;
- cross-file moves, file-move collapse and rename propagation;
- git-native ranges, staged index and worktree comparison;
- JSON (default), TOON and text output;
- thin HTTP API with gzip;
- MCP stdio server;
- parallel parsing with rayon;
- single-commit SHA metadata;
- evidence-based risk and change counts;
- ambiguous-match flagging and `--public-only` filtering;
- per-language rename/modify/add/remove/format/type/move matrix tests;
- field/property extraction for typed languages;
- explicit capability matrix;
- per-language release smoke benchmark in CI;
- 24-case real fixture corpus with expected changes and a fixture benchmark.
