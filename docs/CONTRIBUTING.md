# Contributing

Keep changes in small, reviewable PRs. Run `make ci` (check, lint, test, smoke)
before proposing a Rust change. Preserve Apache-2.0 attribution when adapting
Quota code. Avoid putting provider-specific logic in CLI, MCP, or UI crates;
extend `interquota-core` instead. CLI and MCP share robot DTOs and the
`schemas/interquota-v1.schema.json` contract.

On Debian/Ubuntu, install the Linux dependencies needed by the GPUI desktop
application before running workspace checks or generating documentation:

```sh
sudo apt-get install pkg-config libfontconfig1-dev libfreetype6-dev libxkbcommon-dev libxkbcommon-x11-dev libwayland-dev libxcb-shape0-dev libxcb-xfixes0-dev libssl-dev
```

Run `make audit` and `make deny` for dependency checks. Their policies are in
`.cargo/audit.toml` and `deny.toml`. The latter documents temporary exceptions
for unmaintained transitive dependencies awaiting upstream migration.
