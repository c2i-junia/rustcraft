# 0008. Nightly and stable channels first; preview later

- Status: accepted
- Date: 2026-12-09

## Context

The plan proposes three release channels, as Zed and Factorio have: a nightly build each night
`main` is green, a preview frozen on a release branch for a week of real play, and a stable
version promoted from the preview. A week of preview only tells something if players play on
that channel; today the official server has no steady traffic.

## Decision

Two channels first: **nightly** (each night `main` is green, `0.27.0-nightly.<date>`) and
**stable** (a tagged version, `0.27.0`, with its notes from `docs/releases/`). The preview
channel and its release branch come when the official server has regular players.

## Consequences

- Releases stay simple: one branch, tags on `main`.
- A stable version has had no week of play on a frozen build: the nightly is its test.
- Adding the preview later changes the release workflow only, not the version numbers.
