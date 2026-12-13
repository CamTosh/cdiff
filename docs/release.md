# Releasing

## First publish (required)

crates.io trusted publishing can only be configured **after** a crate exists.
The first release therefore needs a one-time API token.

1. Create a crates.io token at <https://crates.io/settings/tokens>.
   Grant `publish-new` and `publish-update` for the initial release.
2. Add it as the GitHub Actions secret `CARGO_REGISTRY_TOKEN`:
   **Settings → Secrets and variables → Actions → New repository secret**.
3. Tag and push:

```bash
git tag -a v0.1.0 -m "v0.1.0"
git push origin v0.1.0
```

The `Release` workflow builds binaries and publishes the crates in dependency
order. The publish job skips safely if the secret is absent.

You can also run **Actions → Release → Run workflow** on `main` to publish
without rebuilding binaries.

## Manual publish

```bash
CARGO_REGISTRY_TOKEN=... ./scripts/publish-crates.sh
```

The script skips versions that already exist on crates.io.

## Move to trusted publishing

After the first successful publish:

1. Open each crate on crates.io → **Settings → Trusted Publishing**.
2. Add a GitHub publisher:
   - Repository owner: `CamTosh`
   - Repository name: `cdiff`
   - Workflow filename: `release.yml`
   - Environment: leave empty unless you add a GitHub environment.
3. Update the publish job to use OIDC instead of a long-lived token:

```yaml
permissions:
  contents: write
  id-token: write

# in the publish job
- uses: rust-lang/crates-io-auth-action@v1
  id: auth
- run: ./scripts/publish-crates.sh
  env:
    CARGO_REGISTRY_TOKEN: ${{ steps.auth.outputs.token }}
```

4. Delete the `CARGO_REGISTRY_TOKEN` secret.

See <https://crates.io/docs/trusted-publishing> for the current crates.io
requirements.
