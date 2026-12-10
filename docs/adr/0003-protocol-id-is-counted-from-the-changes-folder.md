# 0003. PROTOCOL_ID is counted from crates/protocol/changes/

- Status: accepted
- Date: 2026-12-09

## Context

A game and a server compare a protocol number before they talk. It was an integer written by
hand: two branches that each changed the protocol both raised it to the same next number, merged
without a conflict, and a build of one could join a server of the other and fail at the first
message it did not know. The agents' briefs carried a rule just to reserve numbers.

## Decision

A change of the network protocol adds one file to `crates/protocol/changes/`: a short kebab-case
name and one paragraph that says what changed. `crates/protocol/build.rs` counts the files into
`PROTOCOL_ID`, the readable number, and hashes their sorted names into `PROTOCOL_HASH`, which is
what a game and a server compare. `0001-baseline-149.md` stands for the history before the
folder. No number is written by hand. `docs/reference/protocol.md` is generated from the folder at
each release (`cargo xtask protocol`).

## Consequences

- Two branches add two files, never the same number; once merged they count both.
- Two builds with different changes refuse each other even when they count as many files.
- The list of changes is documentation for free.
- A change that forgets its file keeps the old hash: a game and a server that do not speak the
  same messages could still meet. The review has to catch it, as before for the number.
