# 0006. No Git LFS for now

- Status: accepted
- Date: 2026-12-09

## Context

The assets (textures, sounds, music, models) are in git. Veloren keeps its assets in Git LFS. The
repository weighs about 212 MiB packed: slow to clone on a poor connection, but not blocking.
Moving to LFS rewrites the whole history, which breaks every clone and every open branch, and
GitHub's LFS quotas of storage and bandwidth would have to be checked and maybe paid.

## Decision

The assets stay in plain git. LFS is not used.

## Consequences

- Clones, worktrees and the CI need nothing more than git.
- The repository keeps growing with each new sound or texture, and a changed binary keeps its old
  versions forever.
- To revisit when the packed repository goes past about 1 GiB, or when a clone becomes a real
  obstacle to contributors.
