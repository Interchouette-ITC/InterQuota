# Changelog

Notable changes to InterQuota are documented here.

## Unreleased

### Changed

- Show providers as rows with the Interchouette purple palette and neutral
  provider icons, using GPUI Kit components.
- Use the tray icon as the window icon and a compact header with a smaller logo.
- Remove the File > Reload Saved Accounts menu item.
- Use Lobe Icons (MIT) for all provider icons.
- Replace "Refresh local" with **+ Import local** and **Connect** buttons; the Connect sign-in flow is not implemented yet.
- Show provider descriptions and local import status in the import button.

### Added

- Kimi provider icon.
- Light, dark, and system themes, selectable in File > Settings > Theme or with
  the header icon.
- Help menu with documentation, feedback, a Support Development dialog, and an
  About dialog listing the version, stack, and open-source acknowledgments.
- Footer links: Support development (with a heart), the version (opens the
  repository), and About.
- Links in the About dialog for Interchouette (interchouette.net) and every
  cited project, plus an **ITC** button with the Interchouette owl.
- Buy Me a Coffee, PayPal, and Revolut icons (Simple Icons) in the Support
  development dialog.
- Minimizing the window moves it to the system tray.
- Rust toolchain, dependency audit, and cargo-deny configuration.
- Manual pre-release and draft-release workflows for five build targets.
- Make targets for running, building, and packaging the workspace locally.

