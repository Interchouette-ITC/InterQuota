# InterQuota

<p align="center">
  <img src="./assets/InterQuota-white.png" alt="InterQuota" width="560" />
</p>

<p align="center">
  <strong>Native Rust app for coding-agent quotas - desktop, CLI, and MCP.</strong>
</p>

<p align="center">
  <a href="https://github.com/Interchouette-ITC/InterQuota/actions/workflows/ci-rust.yml"><img src="https://github.com/Interchouette-ITC/InterQuota/actions/workflows/ci-rust.yml/badge.svg?branch=dev" alt="Rust CI" /></a>
  <a href="https://codecov.io/gh/Interchouette-ITC/InterQuota"><img src="https://codecov.io/gh/Interchouette-ITC/InterQuota/branch/dev/graph/badge.svg" alt="codecov" /></a>
</p>

InterQuota is a native Rust application for reading coding-agent quotas. A
shared core powers the GPUI desktop app, the `interquota` CLI, and the
`interquota-mcp` server (stdio and authenticated loopback HTTP).

Canonical repo: [Interchouette-ITC/InterQuota](https://github.com/Interchouette-ITC/InterQuota).

## What you get today

| Piece             | Role                                                              |
| ----------------- | ----------------------------------------------------------------- |
| `interquota-core` | Provider readers, persistence, display labels, and robot DTOs     |
| `interquota-cli`  | Command-line client (`usage`, `providers`, `doctor`, …)           |
| `interquota-mcp`  | MCP server with read tools and resources (stdio or loopback HTTP) |
| `interquota-ui`   | GPUI desktop app (Home, Providers, Logs, tray)                    |

Supported providers include GitHub Copilot, Codex, Antigravity, Claude, Kiro,
Cursor, Grok, OpenCode Go, and Kimi. CLI and MCP share the
`schemas/interquota-v1.schema.json` contract.

## Desktop

The desktop app compiles HTML/SCSS templates to native GPUI. Dates start with
the local weekday. Home shows a quota overview and per-account cards; Providers
manages Connect and Import local; the tray surfaces lowest remaining quotas;
Logs holds the current-run diagnostics buffer.

Full UI behaviour (layout, drag-and-drop, settings, tray, Logs, window state,
and Linux graphics): [`desktop.md`](desktop.md).

## Quick start

```bash
git clone https://github.com/Interchouette-ITC/InterQuota.git
cd InterQuota
make ui          # or: make run
make cli ARGS='--help'
make mcp ARGS='--transport stdio'
make smoke       # MCP stdio initialize/tools-list + HTTP unauthorized rejection
make help        # all targets
```

Build and package:

```bash
make build
make release
make package     # release archive in dist/ (Python 3.11+; override with TARGET=...)
```

On Linux, if the GPU path fails, use `make ui-software` (or
`INTERQUOTA_UI_NATIVE_GPU=0 make ui`). Details: [`desktop.md`](desktop.md).

Quality gates: `make check`, `make lint`, `make test`, or `make ci`.

The manually dispatched pre-release workflow builds portable archives, native
installers, and the MCP `:dev` image, then updates the rolling
`interquota-pre-release` release. Publishing a `vX.Y.Z` GitHub Release runs the
stable pipeline: reusable CI, versioned archives and installers, MCP
`:version`/`:latest`, checksums, and provenance attestations. Artifacts are
unsigned until platform signing credentials are configured. See
[`RELEASING.md`](RELEASING.md).

## Workspace

```text
crates/interquota-core/   provider readers + persistence + robot DTOs
crates/interquota-cli/    interquota CLI
crates/interquota-mcp/    interquota-mcp (stdio / loopback HTTP)
crates/interquota-ui/     GPUI desktop (Home, Providers, Logs, tray)
schemas/                  interquota.v1 JSON Schema
docs/                     product docs (this hub)
docs/assets/              README wordmark and Q mark
docs-dev/                 developer notes
```

## Docs

| Doc                                                | Topic                                                |
| -------------------------------------------------- | ---------------------------------------------------- |
| [`desktop.md`](desktop.md)                         | Desktop UI, tray, Logs, window state, Linux graphics |
| [`cli.md`](cli.md)                                 | `interquota` CLI commands and JSON contract          |
| [`mcp.md`](mcp.md)                                 | MCP tools, resources, stdio and HTTP                 |
| [`RELEASING.md`](RELEASING.md)                     | Pre-release and stable release pipelines             |
| [`CHANGELOG.md`](CHANGELOG.md)                     | Release notes                                        |
| [`CONTRIBUTING.md`](CONTRIBUTING.md)               | Lint bar, Make targets, PR habits                    |
| [`CODE_OF_CONDUCT.md`](CODE_OF_CONDUCT.md)         | Community standards                                  |
| [`SECURITY.md`](SECURITY.md)                       | Vulnerability reporting                              |
| [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md) | Icon and mark notices                                |
| [`api-rust/`](api-rust/)                           | rustdoc after `make doc`                             |

## Contributing

1. Read [`CONTRIBUTING.md`](CONTRIBUTING.md).
2. Prefer Make targets (`make ci`) over ad-hoc cargo lines.
3. Keep provider-specific logic in `interquota-core`; CLI, MCP, and UI share
   robot DTOs and the JSON schema contract.
4. One concern per PR. Commits and docs in **English**.

## Thanks

**InterQuota** stands on excellent open-source projects:

| Project                                                                                       | Role here                                                                           |
| --------------------------------------------------------------------------------------------- | ----------------------------------------------------------------------------------- |
| [Rust](https://www.rust-lang.org/)                                                            | Core, CLI, MCP, and desktop crates                                                  |
| [GPUI](https://www.gpui.rs/) / [gpui-kit](https://gpui-kit.com)                               | Desktop shell and themed controls                                                   |
| [rangular](https://crates.io/crates/rangular)                                                 | HTML/SCSS templates compiled to GPUI                                                |
| [Tokio](https://tokio.rs/) / [reqwest](https://docs.rs/reqwest)                               | Async runtime and HTTP where readers need it                                        |
| [rusqlite](https://crates.io/crates/rusqlite)                                                 | Local usage history                                                                 |
| [keyring](https://crates.io/crates/keyring)                                                   | Platform credential storage                                                         |
| [Lobe Icons](https://github.com/lobehub/lobe-icons) / [Simple Icons](https://simpleicons.org) | Provider and support marks (see [`THIRD_PARTY_NOTICES.md`](THIRD_PARTY_NOTICES.md)) |

Thank you to their maintainers and communities.

## License

**Apache-2.0** (Apache License, Version 2.0). See [`../LICENSE`](../LICENSE).

<p align="center">
  <img src="./assets/Q.png" alt="InterQuota mark" width="128" height="128" style="margin-top: 1.25rem; margin-bottom: 0; vertical-align: middle;" />
</p>
