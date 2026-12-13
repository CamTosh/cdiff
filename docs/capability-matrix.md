# Capability matrix

`cdiff` aims for a **consistent semantic model** with **language-specific
extraction**, not identical coverage across every language. A grammar is not a
feature: this matrix records what is actually extracted and tested.

Legend:

- ✅ extracted and covered by the language matrix/fixtures;
- ◐ partial: some forms are extracted, but the language has gaps;
- — not extracted yet;
- n/a the language does not have the construct in the usual sense.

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
| Constants / globals | P2 | useful, less universal |
| Modules / namespaces | P2 | organization |
| Macros | P2 | language-specific |

## Extraction matrix

| Language | Functions | Methods | Classes / structs | Interfaces / traits / protocols | Enums | Type aliases | Constructors | Fields / properties | Constants / globals | Modules / namespaces | Macros |
|---|---|---|---|---|---|---|---|---|---|---|---|
| TypeScript | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ◐ | — | — |
| JavaScript | ✅ | ✅ | ✅ | — | — | — | ✅ | ✅ | ◐ | — | — |
| TSX | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ◐ | — | — |
| Python | ✅ | ✅ | ✅ | — | — | — | ✅ | ✅ | ◐ | ◐ | — |
| Go | ✅ | ✅ | ✅ | ✅ | — | ✅ | n/a | ✅ | ✅ | — | — |
| Rust | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | n/a | ✅ | ◐ | ◐ | — |
| PHP | ✅ | ✅ | ✅ | ✅ | ✅ | — | ✅ | ✅ | ◐ | ◐ | — |
| C | ✅ | n/a | ✅ | — | ✅ | ◐ | n/a | ✅ | ◐ | — | — |
| C++ | ✅ | ✅ | ✅ | — | ✅ | ✅ | ✅ | ✅ | ◐ | ◐ | — |
| Zig | ✅ | ✅ | ✅ | — | ✅ | — | n/a | ✅ | ◐ | — | — |
| Java | ✅* | ✅ | ✅ | ✅ | ✅ | — | ✅ | ✅ | ◐ | ◐ | — |
| C# | ✅* | ✅ | ✅ | ✅ | ✅ | ◐ | ✅ | ✅ | ◐ | ◐ | — |
| Swift | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ✅ | ◐ | ◐ | — |
| Ruby | ✅ | ✅ | ✅ | ◐ | — | — | ✅ | — | ◐ | ✅ | — |
| Bash | ✅ | n/a | n/a | n/a | n/a | n/a | n/a | n/a | — | n/a | n/a |

`*` Java/C# top-level functions are represented as methods in their source
model; the extractor reports the declarations that exist.

“Fields” includes data members in classes, structs, records and interfaces.
PHP currently extracts the first property in a declaration; Swift properties and
C# properties are included. Ruby `attr_*` accessors and Bash variables are not
yet extracted.

## Structural containers

Containers are handled separately from declarations:

- Rust `impl` blocks and traits, C++ namespaces, Swift extensions and Ruby
  modules establish parent scope and associate children with a type;
- moving a method between containers is treated as a parent move where the
  matcher can establish it;
- containers are not counted as ordinary function/class changes.

This is deliberately not a full container-change graph yet. A container change
without child changes can still be represented by the container’s own type
symbol; a richer “container changed” event is future work.

## Metadata

Signatures carry language-specific metadata as tokens where the grammar exposes
it: visibility modifiers, parameter and return types, generics/templates,
decorators, annotations, receivers and extension context. Metadata is preserved
in the signature hash; it is not flattened into a generic shape.

Known gaps:

- decorators/annotations are mostly part of the signature, not separate
  metadata fields;
- Rust inherent vs trait `impl` origin is not a separate change attribute;
- C/C++ macros are not expanded or extracted;
- Python properties are extracted as methods unless written as class
  assignments;
- Ruby accessors and Bash variables are not fields.

## What is measured

The tests separate two questions:

1. **Extraction coverage** — does the language extract the declaration? The
   matrix tests and [`fixtures/languages`](../fixtures/languages) check this.
2. **Matching accuracy** — does a pair represent the same logical entity?
   The semantic fixture corpus checks expected rename/modify/add/remove results
   and flags ambiguous candidates.

Current coverage:

- 65 tests;
- 8-test × 15-language-mode matrix (120 cases);
- 42 real fixture cases;
- per-language smoke benchmark and real fixture benchmark.

These are curated fixtures, not a statistical precision/recall corpus. A
labelled real-PR corpus is the next step; confidence remains a heuristic score,
not a calibrated probability.

## Adding a language

The full checklist is in [adding-a-language.md](adding-a-language.md). The
matrix must be updated for the new language, with honest ✅/◐/— entries.
