# cdiff architecture

The codebase is split by responsibility, not by transport. A frontend must be
replaceable without touching the semantic engine or git access.

## Layers

```
sd-cli ─┐
sd-http ─┼─> sd-engine ─> sd-core
sd-mcp ─┘        │        └─> sd-lang
                 └─> sd-git

sd-cli/sd-http/sd-mcp ─> sd-format ─> sd-core
```

| Crate | Responsibility | Must not contain |
|---|---|---|
| `sd-core` | Symbol model, normalization, matching, classification, request/response schema | Git access, CLI parsing, HTTP, MCP |
| `sd-lang` | Tree-sitter adapters for TS/TSX, JavaScript, Python, Go, Rust, PHP, C, C++, Zig, Java, C#, Swift, Ruby and Bash, plus document extractors for JSON, YAML, TOML, Markdown and SQL | Git access, transport |
| `sd-git` | Git connection: raw diff, `cat-file --batch`, worktree/index reads, commit metadata | Parsing, matching, output formatting |
| `sd-engine` | Shared orchestration: resolve `DiffRequest`, parse, match, stats, commit | CLI arguments, HTTP, MCP, TOON/JSON rendering |
| `sd-format` | JSON, TOON and text renderers | Git, parsing, matching |
| `sd-cli` | CLI arguments, stdout, exit codes | Git logic, parsing, matching |
| `sd-http` | HTTP params, query/body, content type, gzip, status codes | Git logic, parsing, matching |
| `sd-mcp` | MCP stdio methods, tool schemas, tool calls | Git logic, parsing, matching |

`sd-engine` is the only orchestrator. Frontends translate their transport into a
`DiffRequest` and render the resulting `DiffResponse`.

After matching, the engine attaches detail while the sources are still
available: changed-line hunks (`sd-core::detail`), exact parsed/skipped
coverage, and textual reference checks (`sd-core::impact` over `sd-git`'s
`git grep`). Pagination is applied last, so every page carries its own snippets
and the response totals stay exact.

## Request flow

```
CLI args / HTTP query+body / MCP tool args
        │
        ▼
   DiffRequest
        │
        ▼
   sd-engine::Engine::execute
        │
   ┌────┴───────────────┐
   ▼                    ▼
inline source       git source
   │                    │
   ▼                    ▼
sd-lang parse       sd-git read
   └────────┬───────────┘
            ▼
   sd-core matcher
            ▼
      DiffResponse
            ▼
   sd-format renderer
            ▼
stdout / HTTP body / MCP content
```

## Transport matrix

| Capability | CLI | HTTP | MCP |
|---|---|---|---|
| Git worktree | `cdiff` | `GET /v1/diff` | `diff_worktree` |
| Staged/index | `cdiff --staged` | `staged=true` | `diff_worktree` with `staged:true` |
| Revision range | `cdiff A..B` | `revspec=A..B` | `diff_range` |
| PR merge base | `cdiff A...B` | `revspec=A...B` | `diff_range` + `merge_base` |
| Inline files | `--old/--new` | `POST /v1/diff` body | `diff_files` |
| Path filters / scope | `-- path`, `--scope` | repeated `path` | `paths` array |
| Manifest (`--stat`) | `--stat` | `detail=manifest` | `diff_manifest` |
| Reference checks | `--impact off\|changed\|indexed\|repo` (default indexed) | `impact=...` | `impact` |
| Pre-edit references | `cdiff refs <symbol>` | `GET /v1/refs` | `references` |
| Worktree baseline | `cdiff --baseline` | not exposed | not exposed |
| Paging | `--limit`, `--offset` | `limit`, `offset` | `limit`, `offset` |
| Snippets | `--snippet-lines`, `--max-hunks` | same snake_case | same snake_case |
| JSON | default | `format=json` | `format:"json"` |
| TOON | `--format toon` | `format=toon` | default |
| Text | `--format text` | `format=text` | `format:"text"` |
| Gzip | n/a | `Accept-Encoding: gzip` | n/a |

The parameter names are intentionally aligned. The CLI remains the reference
for local usage; HTTP and MCP are adapters over the same `DiffRequest`.

## Semantic model

`sd-lang` turns a file into a `FileUnit`:

- **symbols** — functions, methods, classes/structs, interfaces, enums, type
  aliases, constructors, fields, constants/globals and module/namespace
  declarations, with ranges, normalized signature/body hashes, token shingles,
  visibility and structured `SymbolMetadata` (decorators/annotations/attributes
  and generic parameters);
- **containers** — named or target-bound scopes that can move independently of
  their children: Rust `impl`/`trait` blocks and modules, C++/C#/PHP/TypeScript
  namespaces, Swift extensions and Ruby modules. A Rust `impl` records its
  origin (inherent or `impl Trait for Type`); a symbol records its nearest
  container.

`sd-core` matches symbols and containers separately. `changes` is the symbol
layer; `container_changes` is the structural layer, because one container move
must not become one symbol move per child. Modules/namespaces are extracted as
`module` symbols for inspection, but their add/remove/rename/move is reported
through the container layer. Classes and structs remain ordinary symbols.

Control nodes are a third, additive layer. A `ControlNode` records a runtime
predicate with kind, expression text/hash, enclosing declaration/container,
source range, branch path/labels and parse quality. `sd-core/src/control.rs`
matches them inside their scope and emits `control_changes`; it does not change
symbol matching. Only the TypeScript/JavaScript/TSX adapter extracts control
nodes in this revision. `control_coverage.files_unsupported` makes the gap
explicit. See [control-nodes.md](control-nodes.md).

## Extraction adapters

Every code language is a `LanguageAdapter` in `sd-lang`, and the registry in
`crates/sd-lang/src/adapters/mod.rs` contains exactly one adapter per
`Language::ALL` variant:

```rust
pub trait LanguageAdapter: Sync {
    fn language(&self) -> Language;
    fn grammar(&self) -> tree_sitter::Language;
    fn parse(&self, path: &str, source: &str) -> FileUnit;
    fn capabilities(&self) -> Capabilities;
}

pub fn adapter(language: Language) -> &'static dyn LanguageAdapter;
pub fn adapters() -> &'static [&'static dyn LanguageAdapter];
pub fn capabilities(language: Language) -> Capabilities;
```

`sd_lang::parse` is a thin dispatch on top of the registry; `sd-engine` only
calls `parse`. Adapters live in `crates/sd-lang/src/adapters/`:

- `typescript` covers TS, TSX and JavaScript through three small adapter structs
  sharing one implementation; `python` and `go` are dedicated adapters;
- Rust, C, C++, PHP, Java, C#, Swift, Ruby, Bash and Zig have one adapter module
  each over the shared C-like traversal engine in
  `crates/sd-lang/src/clike/mod.rs`, because their declaration shapes are
  similar but their scoping, visibility, attribute and container rules are not.

The engine contains no language-specific declaration matching: each adapter
module supplies a `ClikeSpec` with hooks for grammar, classification,
declaration names, visibility, metadata (decorators/generics), containers and
traversal/body specifics (C/C++ declarators, PHP namespace-semicolon state, Ruby
visibility sections, Bash and Zig declarations). The engine keeps token
collection, scope walking and symbol/container construction; helpers shared by
every extractor stay in `crates/sd-lang/src/common.rs`.

`Capabilities` declares which declaration classes the adapter extracts
(`Full`, `Partial`, `None`, `NotApplicable`) for functions, methods, classes,
interfaces, enums, type aliases, constructors, fields, constants, modules,
macros, decorators, generics and containers. `crates/sd-lang/tests/adapters.rs`
enforces registry coverage and capability sanity, so the capability matrix has
a code-side counterpart.

## Threading

- `sd-engine` uses `rayon` to parse changed git files concurrently.
- `sd-lang` uses `rayon` for top-level declarations and `rayon::join` for old/new sides.
- `sd-http` runs on Tokio's multi-thread runtime and wraps `Engine::execute` in
  `spawn_blocking`; CPU work then uses the rayon pool.
- `sd-mcp` reads stdio sequentially, but every tool call uses the same
  rayon-backed engine.
- `RAYON_NUM_THREADS=1` is the supported switch for single-threaded debugging.

## Error model

`sd-engine::EngineError` carries:

- a stable `code` (`INVALID_REQUEST`, `GIT_ERROR`, `FILE_TOO_LARGE`, ...);
- a plain-English `message`;
- an optional `hint`;
- an HTTP status and a CLI exit code.

The CLI prints:

```
cdiff: <message>
hint: <hint>
```

HTTP returns:

```json
{"error": {"code": "...", "message": "...", "hint": "..."}}
```

MCP returns the same message as an `isError: true` tool result.

## Invariants

1. No frontend parses source code or runs git directly.
2. No formatter knows about git or parsing.
3. `sd-engine` does not know about clap, axum or MCP.
4. JSON is the canonical contract; TOON is a compact projection of the same
   `DiffResponse`.
5. The JSON request/response schemas live in `sd-core` and are versioned.
6. A new transport should be a new small crate that builds a `DiffRequest` and
   calls `Engine::execute`.
7. A new output format should be added to `sd-format`, not to a frontend.
8. A new language should be added to `sd-lang`, not to the matcher or frontends.
9. Every code language has exactly one `LanguageAdapter`; a new code language is a new
   adapter module plus a registry entry, not an `if` in another language's code.
10. Extraction coverage is tracked in [capability-matrix.md](capability-matrix.md)
    and in the adapter `capabilities()` table; do not claim equal semantic
    maturity across languages.
