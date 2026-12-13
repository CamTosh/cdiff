# Language fixture corpus

Each supported code language has two old/new pairs:

- `service/` — a realistic service refactor: one rename, one signature/body
  modification, one addition and one removal;
- `format/` — the same service with only a comment/formatting change, expected
  to produce zero semantic changes.

Languages with data members also have a `fields/` pair that renames a field or
property.

JSON, YAML, TOML, Markdown, SQL and Prisma have a `service/` pair only. Their
extractors are heuristic document parsers, so a formatting-only no-op is not
asserted. TOML also has a `format/` pair because comment/whitespace-only edits
are a useful regression check for the key/value extractor.

`manifest.json` is the source of truth. Every entry lists the language, case,
paths and expected `(change type, name)` pairs.

Benchmark-only inputs (large files, format-only and rename pairs used for
timing) live in [`bench/fixtures/`](../../bench/fixtures); they carry no
assertions and are not part of this corpus.

The end-to-end onboarding checklist is in
[`docs/adding-a-language.md`](../../docs/adding-a-language.md).

Feature-specific extraction tests (constants/globals, modules/namespaces,
containers, decorators/generics, origin changes) live in
`crates/sd-lang/tests/extraction_*.rs`; the labelled real-PR precision/recall
corpus is separate, in [`fixtures/pr-corpus`](../pr-corpus/README.md).

The corpus is consumed by:

```bash
cargo test -p sd-lang --test fixtures
python3 bench/fixture_bench.py --check
python3 bench/fixture_bench.py
```

To add a language, add a directory with `service` and `format` pairs (and
`fields` where applicable), then add the manifest entries with exact expected
changes. The test asserts 21 languages/49 cases, so update those counts
deliberately when extending the corpus.
