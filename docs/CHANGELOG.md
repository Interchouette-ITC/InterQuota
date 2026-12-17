# Changelog

Notable changes to InterQuota are documented here.

## Unreleased

### Added

- Mistral provider: **+ Import local** reads Vibe CLI (`~/.vibe`) and Vibe Desktop
  sign-ins and shows monthly Vibe and API budgets from the billing API.
- Stable and rolling release pipelines: five-target portable archives (CLI, MCP,
  UI, LICENSE, brand icon, checksums), native installers (deb, rpm, AppImage,
  NSIS, MSI, dual macOS DMGs), MCP container image (`:version`/`:latest` and
  `:dev`), reusable CI gate, and provenance attestations. See `docs/RELEASING.md`.
- `make package` / `package-installers` / `package-rpm` / `version-check` and
  Docker Make targets for local packaging.
- `INTERQUOTA_MCP_ALLOW_NON_LOOPBACK=1` for container HTTP binds.
- `interquota` CLI with providers, accounts, usage, refresh, history, doctor,
  completions, and MCP subcommands; JSON uses `interquota.v1`.
- `interquota-mcp` with stdio and authenticated loopback Streamable HTTP, read
  tools (`list_providers`, `list_accounts`, `get_usage`, `get_resets`,
  `get_history`, `usage_status`), and `interquota://` resources.
- Shared core paths, display labels, query facade, and robot DTOs used by CLI,
  MCP, and the desktop UI.
- `make smoke` for MCP stdio and HTTP unauthorized checks; Dependabot for Cargo
  and GitHub Actions.

### Changed

- Show the Saved date beside the provider name, with the reported plan and
  account email together underneath, on Home and tray usage cards. Account
  suffixes stay in Providers. Cursor reads the plan from its billing profile,
  Grok checks active subscriptions when billing doesn't report a tier (Free
  without one), Claude Desktop reads the plan from its organization, Kiro
  drops the "Kiro" prefix, and OpenCode shows Go or Free.
- Show providers as rows with the Interchouette purple palette and neutral
  provider icons, using GPUI Kit components.
- Use the tray icon as the window icon and a compact header with a smaller logo.
- Remove the File > Reload Saved Accounts menu item.
- Use Lobe Icons (MIT) for all provider icons.
- Replace "Refresh local" with **+ Import local** and **Connect** buttons; the Connect sign-in flow is not implemented yet.
- Show provider descriptions and local import status in the import button.

### Added

- Kimi provider icon.
- Claude **+ Import local** also reads a Claude Desktop sign-in on Linux, macOS,
  and Windows, so Claude Code is no longer required. Usage cards show the
  provider note, such as "No usage limits on this plan" for free Claude plans.
- Light, dark, and system themes, selectable in File > Settings > Theme or with
  the header icon.
- Help menu with documentation, feedback, a Support Development dialog, and an
  About dialog listing the version, stack, and open-source acknowledgments.
- Footer links: Support development (with a heart), the version (opens the
  repository), and About.
- Links in the About dialog for Interchouette (interchouette.net) and every
  cited project, plus an **ITC** button with the Interchouette owl.
- **Copy link** buttons in the Connect and Support dialogs to open links in any
  browser, with icons on the open-browser and copy actions.
- Buy Me a Coffee, PayPal, and Revolut icons (Simple Icons) in the Support
  development dialog.
- Minimizing the window moves it to the system tray.
- Rust toolchain, dependency audit, and cargo-deny configuration.
- Make targets for running, building, and packaging the workspace locally.

### Fixed

- Cursor **+ Import local** works again with current Cursor IDE versions, which
  encrypt the saved sign-in (`cursor-safe-storage:v1`); the token is decrypted
  with Cursor's key from the system keyring, Keychain, or Windows DPAPI.
- OpenCode Go **+ Import local** reads the sign-in that current OpenCode (CLI
  and desktop app) keeps in `~/.local/share/opencode/opencode.db`, or an
  `opencode` key in `auth.json`; it previously only looked for a
  `opencode-console/credential.json` file that OpenCode does not write.
- **+ Import local** on an account that is already saved now reports "No new
  accounts found" with the account's issue, instead of a failed sign-in.
- An OpenCode sign-in whose workspace has no OpenCode Go plan is a working
  account on the Free plan with the note "OpenCode reports no quota for Free",
  like a free Claude plan, instead of a sign-in error.
