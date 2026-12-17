# InterQuota CLI

The `interquota` binary reads and manages coding-agent quotas through the shared
core used by the desktop app and MCP server.

## Install / run

```sh
cargo run -p interquota-cli -- --help
# or
make cli ARGS='--help'
```

Override the data directory for tests or isolated profiles:

```sh
INTERQUOTA_HOME=/tmp/iq-home interquota usage --json
INTERQUOTA_DATABASE=/tmp/iq.sqlite interquota doctor
```

## Global flags

| Flag                       | Meaning                                 |
| -------------------------- | --------------------------------------- |
| `--format human\|json\|md` | Output format (default `human`)         |
| `--json`                   | Shorthand for `--format json`           |
| `--pretty`                 | Pretty-print JSON                       |
| `-v` / `--verbose`         | Tracing diagnostics on stderr (`debug`) |
| `INTERQUOTA_LOG`           | Optional `EnvFilter` override (stderr)  |

With no subcommand, `interquota` runs `usage`.

## Commands

| Command                                             | Purpose                           |
| --------------------------------------------------- | --------------------------------- |
| `providers list`                                    | Provider slugs and capabilities   |
| `providers detect`                                  | Probe local sign-ins              |
| `providers import <provider>`                       | Import local accounts             |
| `providers connect <provider>`                      | Interactive Connect / device flow |
| `providers remove <provider> <account-id>`          | Disconnect one account            |
| `accounts list [--provider]`                        | Saved identities                  |
| `usage [--provider] [--account]`                    | Latest usage windows              |
| `status`                                            | Full usage overview               |
| `refresh [--provider] [--account]`                  | Refresh selected accounts         |
| `history --provider <p> --account <id> [--limit N]` | Bounded history                   |
| `doctor`                                            | Local database and detect checks  |
| `completions <shell>`                               | bash / zsh / fish / powershell    |
| `mcp [--transport stdio\|http]`                     | Start the MCP server              |

## JSON contract

JSON output uses `schemaVersion: "interquota.v1"` with `generatedAt`, `command`,
`data`, `errors`, and `meta.runtime = "cli"`. The formal schema lives in
[`schemas/interquota-v1.schema.json`](../schemas/interquota-v1.schema.json).

## Exit codes

| Code | Meaning                             |
| ---- | ----------------------------------- |
| 0    | Success                             |
| 1    | Runtime failure or doctor attention |
| 2    | Missing tooling                     |
| 3    | Parse / configuration error         |
| 4    | Timeout                             |

Credentials and tokens are never printed.
