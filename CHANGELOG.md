# Changelog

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
