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
git tag -a v0.3.0 -m "v0.3.0"
git push origin v0.3.0
```

Assets are named `<bin>-<target>.tar.gz` on Unix and
`<bin>-<target>.zip` on Windows (for example
`cdiff-aarch64-apple-darwin.tar.gz` and `cdiff-x86_64-pc-windows-msvc.zip`).
`scripts/install.sh` downloads those exact names from the latest or a pinned
release, so keep the naming stable:

```bash
curl -fsSL https://raw.githubusercontent.com/CamTosh/cdiff/main/scripts/install.sh | sh
VERSION=v0.3.0 ./scripts/install.sh --bin all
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

## Rebuild binaries for an existing tag

The `Release` workflow creates the GitHub Release and then attaches the four
platform archives to it. If a release's assets are missing (for example because
a runner image was retired), dispatch the workflow manually:

1. **Actions → Release → Run workflow** on `main`;
2. set `release_tag` to the existing tag as a full ref, e.g.
   `refs/tags/v0.3.0`;
3. run it. The binaries are built from that tag and attached to its release;
   the crates.io step skips versions that already exist.

Leave `release_tag` empty to run only the crates.io publish step.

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
