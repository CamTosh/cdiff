# Capability matrix

`cdiff` aims for a **consistent semantic model** with **language-specific
extraction**, not identical coverage across every language. A grammar is not a
feature: this matrix records what is actually extracted and tested.

Legend:

- ✅ extracted and covered by the extraction tests, language matrix and/or
  fixtures;
- ◐ partial: some forms are extracted, but the language has known gaps;
- — not extracted yet;
- n/a the language does not have the construct in the usual sense.

The machine-readable counterpart is `LanguageAdapter::capabilities()` in
`sd-lang` (`Full` / `Partial` / `None` / `NotApplicable`), which is kept honest
by `crates/sd-lang/tests/adapters.rs`.

## Baseline

| Declaration | Priority | Why |
|---|---|---|
| Functions | P0 | fundamental callable unit |
| Methods | P0 | methods are the OOP unit |
| Classes / structs | P0 | main structural units |
| Interfaces / traits / protocols | P1 | contracts and abstraction |
| Enums | P1 | type-level changes |
| Type aliases | P1 | public API changes |
| Constructors / initializers | P1 | initialization behavior |
| Properties / fields | P1 | data-model changes |
| Decorators / annotations / attributes | P1 | behavior and framework contracts |
| Generic / type parameters | P1 | type-level API shape |
| Constants / globals | P2 | useful, less universal |
| Modules / namespaces | P2 | organization |
| Containers (impl / trait / namespace / extension) | P2 | scoping and structural moves |
| Macros | P2 | language-specific |

## Extraction matrix

| Language | Functions | Methods | Classes / structs | Interfaces / traits / protocols | Enums | Type aliases | Constructors | Fields / properties | Constants / globals | Modules / namespaces | Macros | Decorators / annotations | Generics / type parameters |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| TypeScript | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ◐ | ✅ | n/a | ✅ | ✅ |
| JavaScript | ✅ | ✅ | ✅ | n/a | n/a | n/a | ✅ | ✅ | ◐ | n/a | n/a | ✅ | n/a |
| TSX | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ◐ | ✅ | n/a | ✅ | ✅ |
| Python | ✅ | ✅ | ✅ | n/a | n/a | ◐ | ✅ | ✅ | ◐ | n/a | n/a | ✅ | ◐ |
| Go | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | n/a | ✅ | ✅ | ✅ | n/a | n/a | ✅ |
| Rust | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | ✅ | ✅ | — | ✅ | ✅ |
| PHP | ✅ | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | ✅ | ◐ | ✅ | n/a | ✅ | n/a |
| C | ✅ | n/a | ✅ | n/a | ✅ | ◐ | n/a | ✅ | ◐ | n/a | — | ✅ | n/a |
| C++ | ✅ | ✅ | ✅ | n/a | ✅ | ◐ | ✅ | ✅ | ◐ | ✅ | — | ✅ | ✅ |
| Zig | ✅ | ✅ | ✅ | n/a | ✅ | — | n/a | ✅ | ✅ | n/a | n/a | n/a | n/a |
| Java | ✅* | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | ✅ |
| C# | ✅* | ✅ | ✅ | ✅ | ✅ | ◐ | ✅ | ✅ | ◐ | ✅ | n/a | ✅ | ✅ |
| Swift | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ◐ | n/a | — | ✅ | ✅ |
| Ruby | ✅ | ✅ | ✅ | n/a | n/a | n/a | ✅ | ◐ | ✅ | ✅ | n/a | n/a | n/a |
| Bash | ✅ | n/a | n/a | n/a | n/a | n/a | n/a | n/a | ✅ | n/a | n/a | n/a | n/a |

`*` Java/C# top-level functions are represented as methods in their source
model; the extractor reports the declarations that exist.

Notes on partial cells (`◐`):

- **constants/globals** are partial where only some public forms are extracted:
  TypeScript/JS/Python class the module-level `const`/`let`/`var` forms that are
  declarations but not every binding pattern; PHP/Java/C# constants are
  `const`/`static final` fields (there are no module-level constants in those
  languages); C/C++ skip `extern` declarations without an initializer; Swift
  classifies class-level properties as fields rather than constants.
- **type aliases**: Python PEP 695 `type` statements and simple C/C++ `typedef`
  aliases are extracted; complex function-pointer typedefs and legacy
  assignment-style Python aliases are not; C# `delegate` declarations are
  reported as type aliases, `using` aliases are not.
- **fields**: Ruby `attr_*` accessors are extracted as fields; other dynamically
  defined accessors are not.
- **generics**: Python/PEP 695 `type_parameters` are structured metadata, but
  `TypeVar`/`Generic[...]` declarations are not.
- **decorators** are `✅` where the grammar exposes the annotation form:
  C/C++ attributes are limited to the spellings the grammar parses
  (`[[...]]`, `__attribute__`, `alignas`); Go has no declaration decorators —
  its struct tags are preserved as field metadata instead.
- **enums**: Python and Go model enums through classes and iota constants, not
  a dedicated enum declaration syntax, so those cells are `n/a`.

## Structural containers

Containers are handled separately from declarations because a move that changes
one container would otherwise become one symbol move per child. Container
changes are reported in the `container_changes` array; symbol moves that are
explained by a container move are collapsed.

| Language | Containers | What is extracted |
|---|---|---|
| Rust | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | ✅ | ✅ | — | ✅ | ✅ |
| C++ | ✅ | ✅ | ✅ | n/a | ✅ | ◐ | ✅ | ✅ | ◐ | ✅ | — | ✅ | ✅ |
| C# | ✅* | ✅ | ✅ | ✅ | ✅ | ◐ | ✅ | ✅ | ◐ | ✅ | n/a | ✅ | ✅ |
| PHP | ✅ | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | ✅ | ◐ | ✅ | n/a | ✅ | n/a |
| TypeScript / TSX | ✅ | `namespace` / `module` declarations, nested |
| Swift | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ◐ | n/a | — | ✅ | ✅ |
| Ruby | ✅ | ✅ | ✅ | n/a | n/a | n/a | ✅ | ◐ | ✅ | ✅ | n/a | n/a | n/a |
| Java | ✅* | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | ✅ |
| Go, C, Python, JavaScript, Zig, Bash | n/a | no container declaration syntax in the semantic model |

Container semantics:

- a container has a signature (generic parameters, trait bounds, where
  clauses, attributes); a changed signature is a container `modify` with an
  `aspects: ["signature"]` attribute;
- a Rust `impl` origin change (e.g. inherent -> `impl Display for User`) is a
  single container `modify` with `attributes.origin` before/after and no
  per-method changes;
- moving or renaming a container collapses unchanged child symbols; a child
  that genuinely changed is reported as a `modify` with
  `moved_with_container`;
- add/remove of a container is reported in `container_changes`; child
  add/remove declarations are still reported in `changes` (the same layering
  used for added/removed files);
- a trait declaration is an `interface` symbol, so trait rename/signature
  changes are reported in `changes`; trait containers only scope their
  methods;
- a namespace that moves to a different parent without being renamed is
  currently reported as remove + add (see known gaps).

## Metadata

Decorators, annotations and attributes, and generic/type parameters, are
first-class `SymbolMetadata`:

- they are parsed out of the declaration, normalized (whitespace-collapsed) and
  stored as `decorators` and `generics` on each symbol;
- they are part of the signature hash and also exposed as structured change
  attributes:
  `attributes.metadata.decorators = {before, after}` and/or
  `attributes.metadata.generics = {before, after}`, with `metadata` in
  `attributes.aspects`;
- decorators are prefixed to the display signature; they are not duplicated
  into signature tokens.

| Language | Decorators / annotations / attributes | Generics / type parameters |
|---|---|---|
| TypeScript / TSX | class, method, field, property decorators; class decorator placement around `export` | functions, arrow functions, methods, classes, interfaces, type aliases |
| JavaScript | ✅ | ✅ | ✅ | n/a | n/a | n/a | ✅ | ✅ | ◐ | n/a | n/a | ✅ | n/a |
| Python | ✅ | ✅ | ✅ | n/a | n/a | ◐ | ✅ | ✅ | ◐ | n/a | n/a | ✅ | ◐ |
| Go | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | n/a | ✅ | ✅ | ✅ | n/a | n/a | ✅ |
| Rust | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | ✅ | ✅ | — | ✅ | ✅ |
| Java | ✅* | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | ✅ |
| C# | ✅* | ✅ | ✅ | ✅ | ✅ | ◐ | ✅ | ✅ | ◐ | ✅ | n/a | ✅ | ✅ |
| Swift | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ◐ | n/a | — | ✅ | ✅ |
| PHP | ✅ | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | ✅ | ◐ | ✅ | n/a | ✅ | n/a |
| Ruby, Bash, Zig | n/a | n/a for Ruby/Bash; Zig has comptime parameters, not generic declarations |
| C | ✅ | n/a | ✅ | n/a | ✅ | ◐ | n/a | ✅ | ◐ | n/a | — | ✅ | n/a |
| C++ | ✅ | ✅ | ✅ | n/a | ✅ | ◐ | ✅ | ✅ | ◐ | ✅ | — | ✅ | ✅ |

## Known gaps

Honest, current limitations:

- **Macros** are not expanded or extracted: C/C++ `#define`/function macros and
  Rust `macro_rules!`/macro invocations are skipped. They remain in the
  `—` column.
- **C/C++ preprocessor conditionals**: both branches of `#if`/`#else` are
  parsed; exact duplicate declarations produced by mutually exclusive branches
  are deduplicated (and a namespace/type declared identically in both branches
  is one logical container). If the same name is declared *differently* in two
  branches, the first declaration wins.
- **C/C++ type aliases**: simple `typedef`/`using` aliases are extracted;
  function-pointer typedefs and other complex declarator forms are partial.
- **Python type aliases**: PEP 695 `type X[T] = ...` is extracted; legacy
  assignment aliases are reported as values. Python `@property` accessors are
  extracted as methods and class-body assignments as fields. Python has no
  namespace declaration syntax, so the modules/namespaces column is `n/a`.
- **Ruby interfaces**: modules used as mixins are modules, not interfaces.
- **Java/C# constants** are `static final` / `const` fields and are reported as
  `const` symbols; there is no module-level constant declaration in those
  languages.
- **PHP global variables** (`$x` at file scope) are not extracted; PHP
  constants are.
- **Zig** has no namespace declaration syntax (files are modules); enums are
  extracted as enum symbols and their members are not separate constants.
- **Namespace move-to-new-parent without rename** is remove + add, not a
  single move (the container matcher pairs by scope path, not by subtree
  similarity).
- **Decorator coverage is grammar-deep, not framework-deep**: an attribute the
  tree-sitter grammar does not expose cannot be extracted; Swift property
  wrappers and C/C++ attribute spellings are covered to the extent the grammar
  parses them.
- Python PEP 695 default type parameters are a grammar error (parser recovery
  marks the file degraded).
- **Go struct tags** are field metadata, not declaration decorators; Go has no
  declaration decorator syntax.
- **Swift macros** (5.9+) are not extracted (the macros column is `—`).
- Parse-degraded files cap confidence at medium and add a `parse_degraded`
  warning; the real-PR corpus includes one such C++20 header where a
  declaration is not recovered.

## What is measured

The tests separate three questions:

1. **Extraction coverage** — does the language extract the declaration? The
   matrix tests, [`fixtures/languages`](../fixtures/languages) and the
   per-language `extraction_*` tests check this.
2. **Matching accuracy** — does a pair represent the same logical entity? The
   semantic fixture corpus checks expected rename/modify/add/remove results and
   flags ambiguous candidates.
3. **Real-change precision/recall** — against human-labelled real pull
   requests, see below.

Current coverage:

- workspace test suite: `cargo test --workspace` (169 tests at this revision);
- 8-test × 15-language matrix (120 language-mode cases);
- 42-case real fixture corpus across 15 languages, including field pairs and a
  formatting-only no-op pair per language;
- per-language extraction suites: 34 C-like, 16 TS/JS/TSX, 11 Python and 7 Go
  focused tests covering constants/globals, modules/namespaces, containers,
  origin, metadata and their change attributes;
- registry/capability-contract tests (`tests/adapters.rs`) so every language
  has exactly one adapter and the adapter capability table cannot silently
  drift from the documented matrix;
- container characterization tests (origin, signature, nested namespace,
  moves, adds/removes) in `sd-core`;
- per-language smoke benchmark and real fixture benchmark.

### Real-PR corpus

The labelled corpus in [`fixtures/pr-corpus`](../fixtures/pr-corpus) vendors
before/after bytes from **real merged pull requests** (13 PRs, 19 file pairs,
9 languages, 46 symbol labels, 10 container labels, 272 KB), with each pair
byte-verified against the PR (sha256 + git blob SHA-1 + unified-diff hunk
application). Labels are human ground truth from the patch and both files, not
engine output.

`bench/pr_corpus.py --check` scores symbol changes against the symbol labels and
container changes against the container labels, reporting per-case and
aggregate precision/recall/F1. Measured on the current engine (release build):

| Layer | TP | FP | FN | Precision | Recall | F1 |
|---|---:|---:|---:|---:|---:|---:|
| Symbol changes | 45 | 0 | 1 | 1.000 | 0.978 | 0.989 |
| Container changes | 10 | 0 | 0 | 1.000 | 1.000 | 1.000 |
| Combined | 55 | 0 | 1 | 1.000 | 0.982 | 0.991 |

The single miss is the parse-degraded C++20 header documented above. These
numbers are an **engineering regression signal on a small, curated corpus**, not
a statistical claim about arbitrary repositories. The *confidence* score remains
a heuristic matching score, not a calibrated probability.

## Adding a language

The full checklist is in [adding-a-language.md](adding-a-language.md). The
matrix and the adapter `capabilities()` table must be updated for the new
language, with honest ✅/◐/—/n/a entries.
