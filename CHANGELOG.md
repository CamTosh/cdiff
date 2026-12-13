# Changelog

## Unreleased

- inline comparison (`--old/--new`, `POST /v1/diff`, `diff_files`) reports each
  side's own path and can detect a file rename; `path` is still accepted as an
  alias for the new `old_path` field;
- a symbol renamed inside a moved or renamed file is reported as `rename`
  instead of being collapsed into the file change;
- `Language::ALL` and coverage tests fail when a language is missing a parser or
  a fixture case;
- CI validates the JSON schemas and tests on Windows, with locked builds.

## 0.1.0

Initial public release.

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
