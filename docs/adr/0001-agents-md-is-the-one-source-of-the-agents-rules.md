# 0001. AGENTS.md is the one source of the agents' rules

- Status: accepted
- Date: 2026-12-09

## Context

Three coding agents work on the repository (Claude Code, Codex, Gemini CLI), each reading its
own file: `CLAUDE.md`, `AGENTS.md`, `GEMINI.md`. The three held the same rules and were kept in
step by a script. A rule changed in one file and not run through the script reached one agent and
not the others, and every rule change touched three files in a diff.

## Decision

`AGENTS.md` at the root holds every rule. `CLAUDE.md` and `GEMINI.md` hold one line that imports
it (`@AGENTS.md`). A rule is changed in `AGENTS.md` only; the sync script is no longer run on the
repository. The rules of one checkout's owner, for their own machine, live in an `AGENTS.md`
above the checkout, which wins over the repository's.

## Consequences

- One file to read and to review; no script to forget.
- `AGENTS.md` is the name most agents look for first, so a new agent needs nothing more.
- Shorter `AGENTS.md` files per folder are possible later, for rules that only hold there.
- An agent that cannot import a file would see an almost empty `CLAUDE.md` or `GEMINI.md`: if one
  shows up, its file gets a copy again, made by a script, never by hand.
