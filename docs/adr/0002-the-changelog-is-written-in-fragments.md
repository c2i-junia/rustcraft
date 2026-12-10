# 0002. The changelog is written in fragments, one file per change

- Status: accepted
- Date: 2026-12-09

## Context

`CHANGELOG.txt` was one file that every branch with a visible change appended to. Two branches
always conflicted on it; `merge=union` in `.gitattributes` hid the conflicts but mixed the
entries in any order, and an entry sometimes landed under the wrong version. The file had grown
to 318 KB.

## Decision

A change players or operators can see adds one file to `changelog.d/`, `<date>-<slug>.md`: a
header with `kind` and `area`, then the text for the players, in the tone the changelog always
had. `cargo xtask release <version>` assembles the fragments into `docs/releases/<version>.md`,
regenerates `CHANGELOG.md` (the last versions; the older ones in `docs/releases/archive/`) and
removes the fragments it used. `just xtask changelog` checks them. Nobody edits `CHANGELOG.md`
or `docs/releases/` by hand.

## Consequences

- Two branches add two different files: no conflict, no `merge=union`.
- A fragment is reviewed with the change it describes, and the release decides the version.
- The entries are grouped by kind and area at the release, not in the order of the pushes.
- A change without a fragment is missing from the notes: the review, and later the CI, has to
  ask for one.
