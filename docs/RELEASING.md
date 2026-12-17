# Releasing InterQuota

How to cut a stable release, resume a failed upload, and what each artifact is.

## Prerequisites

- Workspace version in `Cargo.toml` matches the release tag (`vX.Y.Z` ↔ `X.Y.Z`).
- Tag points at the commit you intend to ship and must not move afterward.
- Create a **published** (non-draft, non-prerelease) GitHub Release for that tag before
  or as you publish; the stable workflow refuses drafts and prereleases.
- Registry push secrets for Docker Hub and GHCR must be configured on the repo for
  MCP image publication.

Signing and notarization are **not** enabled by default. Installers and archives are
unsigned / ad-hoc until Authenticode and Apple notarization credentials are wired.

## Cut a stable release

1. Bump `[workspace.package].version` (and update `docs/CHANGELOG.md`).
2. Merge to `dev`, then tag the release commit: `git tag -a vX.Y.Z -m "InterQuota vX.Y.Z"`.
3. Push the tag and create a GitHub Release for `vX.Y.Z` (publish it; do not leave it draft).
4. The `Release` workflow runs on `release: published`.
5. Wait for prepare → reusable CI → archives + installers + MCP image → upload.

### Resume a failed run

Dispatch the `Release` workflow **from the tag** (`vX.Y.Z`). Steps are idempotent:
assets re-upload with `--clobber`. Do **not** move the tag.

### Local checks before tagging

```sh
make version-check TAG=vX.Y.Z
make ci
make package                # host target portable archive in dist/
make package-installers     # platform-default native formats
# Linux RPM (requires cargo-generate-rpm):
make package-rpm
```

## Rolling pre-release

Dispatch `Rolling pre-release` on `dev`. It runs Rust CI, builds portable archives
(rolling names without SemVer), native installers (workspace version in the name),
pushes `interquota-mcp:dev` (never `:latest`), and updates the
`interquota-pre-release` prerelease tag/release (overwrite).

Installer assets on that prerelease are overwritten each run.

## Artifact names

Stable portable archives (plus `.sha256` sidecars):

- `interquota-v{V}-x86_64-unknown-linux-gnu.tar.gz`
- `interquota-v{V}-aarch64-unknown-linux-gnu.tar.gz`
- `interquota-v{V}-aarch64-apple-darwin.tar.gz`
- `interquota-v{V}-x86_64-apple-darwin.tar.gz`
- `interquota-v{V}-x86_64-pc-windows-msvc.tar.gz`

Each archive contains `interquota`, `interquota-mcp`, `interquota-ui` (`.exe` on
Windows), `LICENSE`, and `InterQuota.png`.

Native installers:

- `interquota-{V}-linux-amd64.deb`
- `interquota-{V}-linux-arm64.deb`
- `interquota-{V}-linux-x86_64.rpm`
- `interquota-{V}-linux-aarch64.rpm`
- `interquota-{V}-linux-x86_64.AppImage`
- `interquota-{V}-linux-aarch64.AppImage`
- `interquota-{V}-windows-x64-setup.exe`
- `interquota-{V}-windows-x64.msi`
- `interquota-{V}-aarch64-apple-darwin.dmg`
- `interquota-{V}-x86_64-apple-darwin.dmg`

Also uploaded: per-file `.sha256` sidecars and aggregate `SHA256SUMS`, with build
provenance attestations on the release assets.

Rolling portable names omit the version: `interquota-<target>.tar.gz`.

## MCP container image

Images:

- Stable: `interchouette/interquota-mcp:{V}` and `:latest` (also mirrored on GHCR)
- Rolling: `interchouette/interquota-mcp:dev` only

Run (token required, at least 32 characters):

```sh
docker run --rm -p 8787:8787 \
  -e INTERQUOTA_MCP_TOKEN="$(openssl rand -hex 32)" \
  -v interquota-data:/data \
  interchouette/interquota-mcp:latest
```

The image binds `0.0.0.0:8787` inside the container (`INTERQUOTA_MCP_ALLOW_NON_LOOPBACK=1`).
Persist SQLite under `/data` (`INTERQUOTA_HOME`). Prefer a TLS-terminating reverse
proxy for any remote exposure. See [mcp.md](mcp.md).

Local image helpers: `make docker-build-dev`, `make docker-build-release`, and the
matching `docker-push-*` targets.

## Install notes (unsigned)

| Platform | Notes |
| -------- | ----- |
| Linux `.deb` / `.rpm` | Installs `interquota-ui` plus `interquota` and `interquota-mcp` under `/usr/bin`, desktop entry, and icon. |
| Linux AppImage | Mark executable and run; may need FUSE depending on the host. |
| macOS `.dmg` | Gatekeeper may block first open - use **Open Anyway** in Privacy & Security until notarization exists. |
| Windows NSIS / MSI | SmartScreen may warn until Authenticode signing exists. |

Portable archives remain the multi-OS source of truth for all three binaries.

## Verify checksums and attestations

```sh
sha256sum -c SHA256SUMS
# Or a single sidecar:
sha256sum -c interquota-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz.sha256
```

Provenance attestations are attached by the release workflow
(`actions/attest-build-provenance`). Verify with `gh attestation verify` against
the downloaded asset when needed.

## Human smoke checklist

After assets land, on each supported desktop you care about for the release:

- Clean install (or extract portable archive)
- First launch, tray left/right click behavior
- Import local / refresh for at least one provider
- Update or reinstall over the previous build
- Uninstall leaves no broken desktop entry

## Known gaps

- No Apple notarization or Windows Authenticode until certificates are configured.
- Linux arm64 jobs need an arm runner (or equivalent); AppImage bundling can be
  sensitive to Wayland/lib host packages on the builder.
- crates.io publication is out of scope for this pipeline.
