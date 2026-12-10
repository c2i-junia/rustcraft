# 0007. Our crates are named with the rc_ prefix

- Status: accepted
- Date: 2026-12-09

## Context

The code is to be split into smaller crates along the seams of `client`, `server` and `shared`,
so that an edit rebuilds less. Their names have to be chosen once. Bevy prefixes its crates
(`bevy_ecs`), Zed does not (`editor`). Names such as `client`, `server`, `shared` or `game`
collide with crates of crates.io and say nothing in a backtrace or a build log.

## Decision

The new crates are named `rc_<part>` (`rc_e2e`, `rc_modhost`, `rc_player`, `rc_ui`...), in a flat
`crates/` folder. Existing crates take the prefix when they are split or moved, not in a renaming
of their own.

## Consequences

- No collision with crates.io; our crates stand out in traces and in `cargo build --timings`.
- A rename of an existing crate touches every `use` of it: it is done along with the split that
  moves its code anyway.
- Until the split is done, old and new names live side by side.
