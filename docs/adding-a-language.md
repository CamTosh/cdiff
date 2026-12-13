# Adding a language

This is the full checklist for adding a language to `cdiff`. It covers the
grammar, the adapter, contracts, fixtures, tests, benchmarks and documentation.

The rule is unchanged: parsing belongs in `sd-lang`, matching in `sd-core`,
orchestration in `sd-engine`, and frontends only translate their transport.

## 0. Decide: dedicated adapter or shared C-like adapter?

Every code language is a `LanguageAdapter` in `crates/sd-lang/src/adapters/`. The
registry in `crates/sd-lang/src/adapters/mod.rs` maps each `Language::ALL`
variant to exactly one adapter.

Use the **shared C-like engine** (`crates/sd-lang/src/clike/`) when the
language’s declarations map cleanly to the existing shape:

- functions / methods;
- classes / structs / enums / interfaces;
- constructors;
- namespaces / modules / impl blocks;
- a `body` field;
- a `name` field, or a C/C++-style declarator.

The language module then only implements a `ClikeSpec` with its declaration
rules; traversal, token collection and symbol building are shared.

Use a **dedicated adapter** when the language needs materially different rules:

- different scoping or declaration shapes;
- language-specific local-variable normalization;
- overloads, protocols, extensions or attributes that need special handling;
- an AST where “find the declaration” is not a small `classify` hook.

Dedicated examples: `adapters/typescript.rs`, `adapters/python.rs`,
`adapters/go.rs`. Shared-engine examples: `adapters/rust.rs`,
`adapters/c.rs`, `adapters/php.rs`, `adapters/ruby.rs`.

Both paths use a real tree-sitter grammar.

## 1. Add the grammar

Add the grammar crate to the workspace and to `sd-lang`:

```toml
# Cargo.toml
[workspace.dependencies]
tree-sitter-kotlin = "0.x.y"

# crates/sd-lang/Cargo.toml
tree-sitter-kotlin.workspace = true
```

Then run:

```bash
cargo check -p sd-lang
```

Check:

- the crate builds on Rust 1.87 (the workspace MSRV);
- it uses `tree-sitter-language = 0.1` (the workspace pins `=0.1.5`);
- its ABI is compatible with the workspace’s `tree-sitter` version;
- the crate has an acceptable license.

Do not add a parser dependency to `sd-core`, `sd-cli`, `sd-http` or `sd-mcp`.

## 2. Add the `Language` variant

Edit [`crates/sd-core/src/model.rs`](../crates/sd-core/src/model.rs):

1. Add one line to the `languages!` list; the enum, `Language::ALL` and
   `as_str()` are generated from it.
2. Add the extension mapping in `from_extension()`.
3. Add aliases in `FromStr`.
4. Update the `FromStr` error message.

```rust
languages! {
    // ...
    Kotlin => "kotlin",
}
```

```rust
pub fn from_extension(path: &str) -> Option<Self> {
    // ...
    if path.ends_with(".kt") || path.ends_with(".kts") {
        Some(Language::Kotlin)
    } else {
        // ...
    }
}
```

Be careful with ambiguous extensions such as `.h` (currently C; use `.hpp` for
C++).

## 3. Create and register the adapter

Add `crates/sd-lang/src/adapters/kotlin.rs`, declare it in
[`crates/sd-lang/src/adapters/mod.rs`](../crates/sd-lang/src/adapters/mod.rs)
and add the adapter to that file’s `ADAPTERS` registry, in the same order as
the `languages!` list:

```rust
pub(crate) mod kotlin;

pub(crate) static ADAPTERS: &[&dyn LanguageAdapter] = &[
    // ...
    &kotlin::KotlinAdapter,
];
```

Implement `LanguageAdapter` from [`crates/sd-lang/src/lib.rs`](../crates/sd-lang/src/lib.rs):

```rust
use sd_core::model::{FileUnit, Language};
use crate::{Capabilities, LanguageAdapter, Support};

pub(crate) struct KotlinAdapter;

impl LanguageAdapter for KotlinAdapter {
    fn language(&self) -> Language {
        Language::Kotlin
    }

    fn grammar(&self) -> tree_sitter::Language {
        tree_sitter_kotlin::LANGUAGE.into()
    }

    fn parse(&self, path: &str, source: &str) -> FileUnit {
        // Dedicated adapter: parse and walk here.
        // Shared engine: `clike::parse(&KotlinSpec, path, source)`.
        parse_file(path, source)
    }

    fn capabilities(&self) -> Capabilities {
        CAPABILITIES
    }
}

const CAPABILITIES: Capabilities = Capabilities {
    functions: Support::Full,
    // ... one honest value per declaration class
};
```

`Capabilities` has one field per declaration class: `functions`, `methods`,
`classes`, `interfaces`, `enums`, `type_aliases`, `constructors`, `fields`,
`constants`, `modules`, `macros`, `decorators`, `generics`, `containers`. Use
`Support::Full` when every common form is extracted, `Partial` when documented
forms are missing, `None` when the language has the construct but the adapter
does not extract it, and `NotApplicable` when the language does not have the
construct in the usual sense. Do not claim equal maturity across languages.

The registry test in
[`crates/sd-lang/tests/adapters.rs`](../crates/sd-lang/tests/adapters.rs)
fails if a language is missing, duplicated, out of order, or has an unhealthy
capability table. Extend the capability expectations there when the new
language has notable `None`/`NotApplicable` cells.

## 4. Add extraction rules

### 4a. Dedicated adapter

Follow the structure of `adapters/go.rs` or `adapters/python.rs`:

- parse with `Parser::set_language`;
- walk declarations only, not expressions;
- build `SymbolParts` via `make_symbol` from
  [`crates/sd-lang/src/common.rs`](../crates/sd-lang/src/common.rs);
- set `parse_quality` to `Degraded` when the root `has_error()`;
- collect signature tokens and body tokens;
- mark public symbols conservatively;
- call `common::dedupe_symbols` / `common::dedupe_containers` before building
  the `FileUnit`.

### 4b. Shared C-like adapter

Implement `ClikeSpec` in the same module and pass `&KotlinSpec` to
`clike::parse`. The language module must contain all of the language’s rules;
[`crates/sd-lang/src/clike/mod.rs`](../crates/sd-lang/src/clike/mod.rs) must
never gain a `match language`.

| Hook | Responsibility |
|---|---|
| `grammar()` | The tree-sitter `LANGUAGE` constant |
| `classify()` | Declaration node kinds → `SymbolKind` |
| `should_recurse()` | Wrapper nodes to walk with the current scope |
| `declaration_name()` | Name and optional explicit qualified parent |
| `visibility()` | Public/private rule from the header or scope state |
| `attributes()` / `generics()` | Structured `SymbolMetadata` |
| `value_tokens()` | Body tokens of a constant/variable declaration |
| `header_text()` | Display header; the default stops at the first `{` |
| `item_override()` | Language-specific declarations and containers |
| `child_prelude()` | Per-child handling/state (PHP/C# namespace openers, Ruby sections, Rust attributes) |
| `enter_body()` / `exit_body()` | Per-body scope-state reset/restore |
| `collects_params()` | Whether parameter names become `$param` placeholders |
| `pad_body_tokens()` | Stable minimal body tokens (Bash) |
| `namespace_name()` / `namespace_is_absolute()` | Namespace normalization and absolute PHP namespaces |
| `skips_using_alias_declaration()` | C++ `using` recovery rule |

Container-bearing declarations (`impl`, `trait`, namespace, extension, module)
are usually handled from `item_override` with the walker helpers:
`walk_children`, `walk_item`, `open_namespace`, `scoped_namespace_block`,
`make_container`, `push_container`, `push_symbol`, `header_text`,
`header_tokens`, `attributes`, `generics`, `symbol_is_public` and
`type_body_tokens`.

Shared engine helpers in `clike/` include `qualify`, `split_qualified`,
`signature_body_fingerprint`, `abstract_body`, `base_type_name`,
`declarator_text`, `contains_kind`, `child_by_kind`, `named_children` and
`field_children`.

If the rules no longer fit these hooks, stop and use a dedicated adapter instead
of special-casing the engine.

### Semantic rules

Ask these explicitly:

- Is the parameter name part of the API? Preserve it if yes.
- Are decorators/attributes relevant to the signature?
- Are overloads distinct symbols?
- Do methods belong to a parent/type?
- Do `static`, `private`, `public`, `internal`, `pub` affect breaking risk?
- Does the language have named arguments or argument labels?

Do not add this logic to the matcher. Extract the right symbols and tokens in
`sd-lang`; the matcher works on the normalized model.

## 5. Add the default virtual path

Edit `default_path()` in [`crates/sd-engine/src/lib.rs`](../crates/sd-engine/src/lib.rs):

```rust
Language::Kotlin => "input.kt",
```

This is used when an inline request has no explicit path.

## 6. Update the JSON schemas

Add the language name to the inline enum in:

- [`docs/schema/request-v1.schema.json`](schema/request-v1.schema.json)
- [`docs/schema/response-v1.schema.json`](schema/response-v1.schema.json)

The response also supports `mixed` for multi-language repositories.

Run:

```bash
./scripts/validate-schema.sh
```

CI also runs this script, so a schema/example mismatch blocks the pull request.

## 7. Update CLI, HTTP and MCP language lists

These are user-facing strings and enums:

- `crates/sd-cli/src/main.rs` — `--language` help, hints, examples;
- `crates/sd-engine/src/lib.rs` — `language_from_str` hint;
- `crates/sd-http/src/main.rs` — error hints;
- `crates/sd-mcp/src/main.rs` — `diff_files` input schema and hint.

HTTP and MCP use `Language::from_str`; they do not need parser logic.

## 8. Add the grammar version

Edit `EngineInfo::current()` in
[`crates/sd-core/src/schema.rs`](../crates/sd-core/src/schema.rs) and add the
grammar version. This is returned by `GET /v1/version` and helps reproduce
parser behavior.

## 9. Add fixtures

Every language gets a real fixture pair in
[`fixtures/languages`](../fixtures/languages):

```text
fixtures/languages/kotlin/service/old.kt
fixtures/languages/kotlin/service/new.kt
fixtures/languages/kotlin/format/old.kt
fixtures/languages/kotlin/format/new.kt
```

The `service` pair should exercise, in realistic code:

- one rename;
- one signature/body modification;
- one addition;
- one removal.

The `format` pair should change only comments/formatting and must produce zero
semantic changes.

Add both entries to
[`fixtures/languages/manifest.json`](../fixtures/languages/manifest.json):

```json
{
  "language": "kotlin",
  "case": "service",
  "old": "kotlin/service/old.kt",
  "new": "kotlin/service/new.kt",
  "expected": [
    {"type": "rename", "name": "getUser"},
    {"type": "modify", "name": "saveUser"},
    {"type": "add", "name": "listUsers"},
    {"type": "remove", "name": "deleteUser"}
  ]
}
```

The fixture test compares the **exact** `(type, name)` set. If a real semantic
change is missing, fix the extractor; do not weaken the expectation.

Update the deliberate counts in:

- [`crates/sd-lang/tests/fixtures.rs`](../crates/sd-lang/tests/fixtures.rs)
  (`46` cases, `19` languages; the extra four are the document formats);
- [`fixtures/languages/README.md`](../fixtures/languages/README.md).

## 10. Add matrix cases

Add a `Spec` entry to
[`crates/sd-lang/tests/matrix.rs`](../crates/sd-lang/tests/matrix.rs) with:

- language and extension;
- one-line function, renamed function, modified function, formatted function;
- old/new type declaration;
- method source and method name (or `None`).

The matrix already asserts:

- rename;
- modify;
- add;
- remove;
- formatting no-op;
- type rename;
- file-move collapse;
- cross-file symbol move;
- method extraction.

Add language-specific tests to
[`crates/sd-lang/tests/languages.rs`](../crates/sd-lang/tests/languages.rs)
when the language has a feature the matrix cannot express, such as overloads,
decorators, macros or extensions.

## 11. Add benchmark coverage

Add a case to
[`bench/language_bench.py`](../bench/language_bench.py) so the synthetic
one-rename smoke check includes the language.

The real fixture benchmark reads `manifest.json` automatically, so adding the
two fixture entries is enough for:

```bash
python3 bench/fixture_bench.py --check
python3 bench/fixture_bench.py
```

Do not add timing assertions to CI. CI verifies correctness; benchmark numbers
are measured locally and published in the README.

## 12. Update documentation

Update:

- [`README.md`](../README.md) language table and supported-language sentence;
- [`docs/capability-matrix.md`](capability-matrix.md) status rows;
- [`docs/architecture.md`](architecture.md) extraction-adapter section;
- [`docs/design.md`](design.md) language/adapter notes;
- [`CHANGELOG.md`](../CHANGELOG.md);
- the `cdiff` and `sd-lang` crate descriptions if the list is duplicated there.

State explicitly whether the adapter is **dedicated** or **C-like**. Do not
claim equal semantic maturity.

## 13. Run the full gate

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
./scripts/check-boundaries.sh
./scripts/validate-schema.sh
python3 bench/language_bench.py --check
python3 bench/fixture_bench.py --check
python3 bench/pr_corpus.py --check
```

Then the release build:

```bash
cargo build --release --workspace
```

CI runs the same checks on Linux, macOS and Windows, plus the Rust 1.87 MSRV
check and the JSON schema validation job.

## 14. Review checklist

- [ ] grammar added to workspace and `sd-lang`;
- [ ] `Language` variant added to the `languages!` list, extension, aliases and error text;
- [ ] adapter module created and registered in `adapters/mod.rs` (same order as `languages!`);
- [ ] `LanguageAdapter` implemented: `language`, `grammar`, `parse`, `capabilities`;
- [ ] `Capabilities` filled honestly per declaration class;
- [ ] dedicated extractor or `ClikeSpec` hooks, without touching the engine’s language-agnostic rules;
- [ ] default virtual path;
- [ ] request/response schema enums;
- [ ] CLI/HTTP/MCP hints and enums;
- [ ] grammar version in `EngineInfo`;
- [ ] realistic service fixture and format fixture;
- [ ] manifest expectations are exact;
- [ ] fixture/matrix language counts updated;
- [ ] matrix `Spec` entry;
- [ ] language-specific tests where needed;
- [ ] capability table and `tests/adapters.rs` expectations updated;
- [ ] `language_bench.py` case;
- [ ] README/docs/CHANGELOG;
- [ ] fmt, clippy, tests, boundaries, schema, both benchmark checks;
- [ ] release build and CI green.
