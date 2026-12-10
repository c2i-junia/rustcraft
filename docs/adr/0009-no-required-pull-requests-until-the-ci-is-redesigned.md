# 0009. No required pull requests until the CI is redesigned

- Status: accepted
- Date: 2026-12-09

## Context

The plan's second step was to protect `main`: every change, an agent's included, through a pull
request and GitHub's merge queue, the CI cut into levels with one `ci-ok` check. Today changes
are pushed straight to `main` after checks run locally, branches gathered in "trains" and pushed
by a script. Required pull requests add the queue's delay to each integration and take away the
direct push that repairs a red `main` at once.

## Decision

The owner set that step aside: pushing to `main` stays allowed, for people and agents, and no
pull request is required. The CI is not reorganised for a merge queue now; its workflows only
follow the paths that move.

## Consequences

- Integration stays as fast as the local checks are, and a broken `main` is fixed by a push.
- The checks that guard `main` are run on the integrator's machine (`just prepush`, the targeted
  tests), not on the runners: a missed check reaches `main`.
- To revisit with the redesign of the CI: levels of checks, a `ci-ok` job, then the merge queue.
