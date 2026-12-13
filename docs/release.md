# Releasing

## One-time setup

Add a crates.io API token as a repository secret named
`CARGO_REGISTRY_TOKEN`. The token needs publish rights for the `cdiff`,
`cdiff-api`, `cdiff-mcp` and `sd-*` crates.

## Version bump

1. Update `version` in the root `Cargo.toml` workspace package section.
2. Run `cargo check --workspace` to refresh `Cargo.lock`.
3. Update `CHANGELOG.md`.
4. Commit and push.

## Tag

```bash
git tag -a v0.1.0 -m "v0.1.0"
git push origin v0.1.0
```

The `Release` workflow builds binaries for Linux, macOS (x86_64 and arm64) and
Windows, creates a GitHub release, then publishes the crates in dependency
order.

The publish job skips safely when `CARGO_REGISTRY_TOKEN` is absent. After adding
the secret, run the workflow manually from the Actions tab or re-run the failed
job.

## Manual publish

```bash
CARGO_REGISTRY_TOKEN=... ./scripts/publish-crates.sh
```

The script skips versions that already exist on crates.io.
