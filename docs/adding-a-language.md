# Adding a language

This is the full checklist for adding a language to `cdiff`. It covers the
grammar, extraction, contracts, fixtures, tests, benchmarks and documentation.

The rule is unchanged: parsing belongs in `sd-lang`, matching in `sd-core`,
orchestration in `sd-engine`, and frontends only translate their transport.

## 0. Decide: shared adapter or dedicated adapter?

Use the shared C-like adapter when the language’s declarations map cleanly to
the existing shape:

- functions / methods;
- classes / structs / enums / interfaces;
- constructors;
- namespaces / modules / impl blocks;
- a `body` field;
- a `name` field, or a C/C++-style declarator.

Use a dedicated module when the language needs materially different rules:

- different scoping or declaration shapes;
- language-specific local-variable normalization;
- overloads, protocols, extensions or attributes that need special handling;
- an AST where “find the declaration” is not a small `match`.

Dedicated examples: `typescript.rs`, `python.rs`, `go.rs`.
Shared example: `clike.rs`.

Both paths still use a real tree-sitter grammar.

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

## 3. Register the parser

Edit [`crates/sd-lang/src/lib.rs`](../crates/sd-lang/src/lib.rs):

```rust
Language::Kotlin => clike::parse(language, path, source),
```

or, for a dedicated adapter:

```rust
mod kotlin;
Language::Kotlin => kotlin::parse(path, source),
```

If using `clike`, add the grammar to `grammar()` in
[`crates/sd-lang/src/clike.rs`](../crates/sd-lang/src/clike.rs).

## 4. Add extraction rules

For the shared adapter, update these functions in `clike.rs`:

| Function | What to add |
|---|---|
| `grammar()` | The tree-sitter `LANGUAGE` constant |
| `classify()` | Declaration node kinds → `SymbolKind` |
| `should_recurse()` | File/body/namespace/container node kinds |
| `declaration_name()` | How to find the symbol name |
| `param_info()` | Parameter node kinds and parameter-name fields |
| `is_public()` | The language’s visibility rules |

You may also need to extend:

- `collect_type_body_tokens` for type bodies;
- `is_cpp_method`-style detection for declaration-only methods;
- `body` / declarator / name handling for unusual AST shapes.

For a dedicated adapter, follow the structure of `go.rs` or `python.rs`:

- parse with `Parser::set_language`;
- walk only declarations, not expressions;
- build `SymbolParts` via `make_symbol`;
- set `parse_quality` to `Degraded` when the root `has_error()`;
- collect signature tokens and body tokens;
- mark public symbols conservatively.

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
  (`42` cases, `15` languages);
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
- [`docs/architecture.md`](architecture.md) adapter row;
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
- [ ] parser dispatch;
- [ ] extraction/classification/public rules;
- [ ] default virtual path;
- [ ] request/response schema enums;
- [ ] CLI/HTTP/MCP hints and enums;
- [ ] grammar version in `EngineInfo`;
- [ ] realistic service fixture and format fixture;
- [ ] manifest expectations are exact;
- [ ] fixture/matrix language counts updated;
- [ ] matrix `Spec` entry;
- [ ] language-specific tests where needed;
- [ ] `language_bench.py` case;
- [ ] README/docs/CHANGELOG;
- [ ] fmt, clippy, tests, boundaries, schema, both benchmark checks;
- [ ] release build and CI green.
