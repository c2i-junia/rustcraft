# 0005. The development scripts wait in tools/dev/ until xtask takes them

- Status: accepted
- Date: 2026-12-10

## Context

About twenty shell scripts (`cargo.sh`, `build-mods.sh`, `check.sh`, `prepush.sh`,
`test-hygiene.sh`, `headless.sh`...) are called by the Justfile, the CI, the Dockerfile and the
agents' rules. The plan is for their logic to move into `cargo xtask`, in Rust, and the Justfile
to keep only aliases. Rewriting them during the move of the folders would have mixed two risks.

## Decision

The living scripts move as they are to `tools/dev/`, a folder the plan did not have: move first,
rewrite later. Each one leaves `tools/dev/` when `xtask` does its work, not before. The
generators of the assets go to `tools/assetgen/`.

## Consequences

- The move changed paths only; every script behaves as before.
- `tools/dev/` is a waiting room, not a home: a new script goes there only when it cannot be a
  recipe of the Justfile or a task of `xtask`.
- Until they move, two languages hold the tooling's logic.
