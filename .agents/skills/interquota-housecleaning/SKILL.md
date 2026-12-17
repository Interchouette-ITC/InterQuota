---
name: interquota-housecleaning
description: >-
  InterQuota codebase health pass: scan Rust crates, docs, scripts, make, and
  packaging for dead code, AI/plan jargon, em dashes, host paths, stale honesty
  claims, duplication, and Clippy debt; emit a Cursor Plan (DO/DON'T) under
  .cursor/plans/ for the user to Build or skip; never apply until they Build.
  Use when the user asks for housecleaning, deep housecleaning, code health
  check, cleanup recipe, clean-code pass, or ironing readability/stability.
---

# InterQuota housecleaning

Default scope: `crates/`, `scripts/`, `docs/`, `make/`, `packaging/`,
`schemas/`, `docker/`, `Makefile`, `.github/workflows/` (plus user-named paths).

Do not invent work under gitignored trees (`docs-dev/`, `.cursor/` plans already
on disk are fine as the plan destination).

## Depth

| Trigger                                     | Blast radius                                                                           |
| ------------------------------------------- | -------------------------------------------------------------------------------------- |
| housecleaning / code health check / cleanup | Full health pass inside scope                                                          |
| deep housecleaning / iron the codebase      | Same workflow; wider: cross-crate duplication, constant ownership, module organization |

Both modes are **plan-first**. Never edit source until the user **Builds** the
Cursor Plan (or explicitly says apply / go / execute after the plan exists).

## Workflow (hard)

1. **Plan mode** - switch to Cursor **Plan** mode immediately. Do not stay in Agent and dump a cleanup list in chat.
2. **Scope** - user paths, or the default scope above. Do not leave scope.
3. **Scan** - checklist below. Every finding is **DO** or **DON'T**. No optional, no nice-to-have, no "consider".
4. **Emit a real Cursor Plan** - write under **`.cursor/plans/`** (product tree, not home) using the template. That plan is what the user reviews and may **Build** or discard.
5. **Stop.** Do not apply. Do not start edits. Short chat note only: plan is ready; Build to execute.
6. **Apply** - only after the user Builds the plan (or equivalent explicit go). Only approved DO items. Smallest correct diffs. No drive-by.
7. **Gates** - run the gate commands below. Failures are blockers. Prefer fixing product code over changing tests; edit a test only when the test itself is wrong. Never weaken or delete a test to greenwash a cleanup.

```mermaid
flowchart LR
  trigger[Trigger] --> planMode[SwitchPlanMode]
  planMode --> scope[LockScope]
  scope --> scan[Scan]
  scan --> cursorPlan[WriteCursorPlan]
  cursorPlan --> wait[Stop]
  wait --> build[UserBuildsOrSkips]
  build --> apply[Apply]
  apply --> gates[FmtLintTest]
```

### Plan delivery (hard)

- **Required:** a real plan file under `.cursor/plans/` the user can Build or not.
- **Forbidden:** treating a markdown DO/DON'T dump in chat as the plan.
- Chat may only point at the plan ("plan ready - Build to apply").

## Plan template

```markdown
# Housecleaning - <scope>

## DO

- path: change (why)

## DON'T

- path: excluded (why)

## Gates

- make fmt && make lint && make test
- make smoke when MCP/CLI smoke paths are in scope or touched
```

## Scan checklist

### Dead / unused

- unused imports, functions, modules
- remove or wire; **no** `#[allow(dead_code)]`

### AI / prose slop

- handoff tone, "Phase N", milestone labels in code/comments → delete
- stub crate prose ("later slice", placeholder handoff) → factual current status
- French in shipped text → English
- em dash U+2014 → hyphen
- host-absolute paths in shipped text → delete
- stale honesty claims (packaging / UI / CI enforcement) that contradict current tree
- do not document gitignored paths as if they ship

### Rust quality

- `make lint` must pass
- split oversized functions; struct for arg groups
- `thiserror` in libs when errors land; `///` on `pub` items
- magic paths/constants → named const or config

### Workspace layout

- one owner per concern across `interquota-core`, `interquota-cli`, `interquota-mcp`, and `interquota-ui`
- shared schema / robot DTO contracts stay in sync with `schemas/`
- brand and packaging asset paths must match real tracked files

### Duplication

- one owner per concern; no parallel stacks masking bugs
- provider display labels, paths, and robot fields must not drift across crates without a shared definition or contract test

## Hard bans

- No weakening tests to greenwash
- No claiming enforcement that is not wired
- Nothing optional: DO or DON'T only
- No file or folder deletion without explicit written permission
- No cross-product names in shipped InterQuota text
- No plan jargon, agent process language, or host paths in shipped docs/comments

## Gates after apply

```bash
make fmt
make lint
make test
```

When MCP or CLI smoke paths are in scope or touched:

```bash
make smoke
```

Treat gate failures as blockers. Do not claim done until they pass.
