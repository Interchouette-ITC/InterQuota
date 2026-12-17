# Security Policy

Security fixes target the latest `dev` branch.

## Reporting a vulnerability

Do not disclose an unfixed vulnerability in a public issue. Report it privately
through a [GitHub security advisory](https://github.com/Interchouette-ITC/InterQuota/security/advisories/new)
or email [contact@interchouette.net](mailto:contact@interchouette.net).
Include the impact and reproduction steps where possible.

## Credential storage

Connected account tokens are stored in the operating system credential store under
the `interquota` service. Account metadata and usage history live in the local
SQLite database and never include access tokens, refresh tokens, or API keys.

Local provider import reads provider-owned files and keyring entries in memory to
refresh usage. Those provider credentials are not copied into InterQuota storage.

The CLI and MCP surfaces return account identity, status, and usage windows only.
They do not return credentials.

### MCP trust model

- **stdio** is intended for a local IDE or agent that already runs as the same
  user. There is no bearer token on that transport.
- **HTTP** binds to loopback only and requires `INTERQUOTA_MCP_TOKEN` (at least
  32 characters). Any process running as the same user can read that token from
  the server process environment and call the loopback listener. That access
  yields usage and account metadata, not keyring secrets.

### Limits of local protection

A process with the same user privileges as a logged-in desktop session can usually
read the unlocked OS credential store, provider credential files, and process
memory while InterQuota refreshes. InterQuota does not attempt to defend against
that class of attacker.
