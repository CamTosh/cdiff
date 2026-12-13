# Language fixture corpus

Each supported language has two old/new pairs:

- `service/` — a realistic service refactor: one rename, one signature/body
  modification, one addition and one removal;
- `format/` — the same service with only a comment/formatting change, expected
  to produce zero semantic changes.

`manifest.json` is the source of truth. Every entry lists the language, case,
paths and expected `(change type, name)` pairs.

The end-to-end onboarding checklist is in
[`docs/adding-a-language.md`](../../docs/adding-a-language.md).

The corpus is consumed by:

```bash
cargo test -p sd-lang --test fixtures
python3 bench/fixture_bench.py --check
python3 bench/fixture_bench.py
```

To add a language, add a directory with `service` and `format` pairs, then add
two manifest entries with exact expected changes. The test asserts 15
languages/30 cases, so update those counts deliberately when extending the
corpus.
