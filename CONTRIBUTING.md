# Contributing

Thanks for helping make `cdiff` better.

## Development

```bash
cargo build --workspace
cargo test --workspace
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
./scripts/check-boundaries.sh
```

The dependency boundaries are intentional. A frontend (`sd-cli`, `sd-http`,
`sd-mcp`) must not parse code or run git directly; it should build a
`DiffRequest` and call `sd-engine`. See [docs/architecture.md](docs/architecture.md).

Adding a language has its own end-to-end checklist:
[docs/adding-a-language.md](docs/adding-a-language.md).

## Pull requests

- Keep commits focused.
- Add or update tests for behavior changes.
- Update the README or `docs/` when the public contract changes.
- Run the full check suite before opening a PR.
- Do not include tokens, credentials, private repository paths or personal data.

## Commit style

Use Conventional Commits where practical:

```
feat(cli): accept git-style revision ranges
fix(git): handle root commits without a parent
docs(architecture): explain formatter boundaries
```

## License

By contributing, you agree that your contribution is licensed under the MIT
License.
