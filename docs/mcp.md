# InterQuota MCP

`interquota-mcp` exposes read-only quota tools over MCP stdio or authenticated
loopback Streamable HTTP. Mutations stay on the `interquota` CLI and desktop app.

## Run

```sh
# stdio (IDE default)
cargo run -p interquota-mcp -- --transport stdio
# or
make mcp ARGS='--transport stdio'

# same server via the CLI
interquota mcp --transport stdio
```

HTTP (loopback only):

```sh
export INTERQUOTA_MCP_TOKEN="$(openssl rand -hex 32)"
export INTERQUOTA_MCP_BIND=127.0.0.1:8787
interquota-mcp --transport http
```

Clients call `http://127.0.0.1:8787/mcp` with `Authorization: Bearer <token>`.
The listener rejects non-loopback binds, missing/short tokens, wrong bearer
values, and any non-empty `Origin` header.

`INTERQUOTA_MCP_TOKEN` lives in the process environment. Any process running as
the same user can read it and call the loopback MCP endpoint. That grants read
access to usage and account metadata, not stored credentials. Prefer a dedicated
token and avoid exporting it into shared shells.

## Cursor / IDE stdio

Use the launcher script so development and installed binaries both work:

```json
{
  "mcpServers": {
    "interquota": {
      "command": "bash",
      "args": ["scripts/interquota-mcp.sh"]
    }
  }
}
```

## Tools

| Tool             | Purpose                                          |
| ---------------- | ------------------------------------------------ |
| `list_providers` | Provider capabilities                            |
| `list_accounts`  | Saved accounts (`provider` optional)             |
| `get_usage`      | Latest windows (`provider` / `account` optional) |
| `get_resets`     | Reset times derived from latest windows          |
| `get_history`    | Bounded history (`provider`, `account`, `limit`) |
| `usage_status`   | Compact health summary for agents                |

Tool results use `structuredContent` with the same `interquota.v1` envelope as
the CLI (`meta.runtime = "mcp"`). Payloads never include credentials.

## Resources

| URI                              | Content                           |
| -------------------------------- | --------------------------------- |
| `interquota://providers`         | Provider capability JSON          |
| `interquota://status/{provider}` | Compact usage status for one slug |

## Data location

Uses the same SQLite path as the desktop and CLI
(`INTERQUOTA_HOME` / `INTERQUOTA_DATABASE` overrides apply).

## Container image

Published images:

- `interchouette/interquota-mcp:{version}` and `:latest` on stable releases
- `interchouette/interquota-mcp:dev` from the rolling pre-release / `:dev` workflow

The image runs Streamable HTTP on port 8787, binds `0.0.0.0` inside the
container, and stores data under `/data` (`INTERQUOTA_HOME`). Set
`INTERQUOTA_MCP_TOKEN` (at least 32 characters) at run time. Non-loopback binds
require `INTERQUOTA_MCP_ALLOW_NON_LOOPBACK=1` (set in the image). Prefer a
TLS-terminating reverse proxy for remote clients.

```sh
docker run --rm -p 8787:8787 \
  -e INTERQUOTA_MCP_TOKEN="$(openssl rand -hex 32)" \
  -v interquota-data:/data \
  interchouette/interquota-mcp:latest
```

Build locally with `make docker-build-dev` or `make docker-build-release`. See
[RELEASING.md](RELEASING.md) for registry mirrors and release tagging.
