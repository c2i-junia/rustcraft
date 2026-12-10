# Architecture decision records

One file per decision that shaped the code and that someone may want to undo later:
`NNNN-short-title.md`, numbered in order, never renumbered. A decision replaced by a later one
stays, with a line at its top that names the one that replaces it.

The longer studies and designs a decision may come from are in `docs/rfcs/`.

## Decisions

- [0001. AGENTS.md is the one source of the agents' rules](./0001-agents-md-is-the-one-source-of-the-agents-rules.md)
- [0002. The changelog is written in fragments, one file per change](./0002-the-changelog-is-written-in-fragments.md)
- [0003. PROTOCOL_ID is counted from crates/protocol/changes/](./0003-protocol-id-is-counted-from-the-changes-folder.md)
- [0004. The repository is laid out by what each folder holds; the installed game keeps data/](./0004-the-repository-is-laid-out-by-what-each-folder-holds.md)
- [0005. The development scripts wait in tools/dev/ until xtask takes them](./0005-shell-scripts-wait-in-tools-dev.md)
- [0006. No Git LFS for now](./0006-no-git-lfs-for-now.md)
- [0007. Our crates are named with the rc_ prefix](./0007-crates-are-prefixed-rc.md)
- [0008. Nightly and stable channels first; preview later](./0008-nightly-and-stable-channels-first.md)
- [0009. No required pull requests until the CI is redesigned](./0009-no-required-pull-requests-until-the-ci-is-redesigned.md)

## Template

```markdown
# NNNN. Title, as a sentence that states the decision

- Status: proposed | accepted | replaced by NNNN
- Date: YYYY-MM-DD

## Context

What forced a choice: the problem, the constraints, what was measured.

## Decision

What was chosen, in a few sentences.

## Consequences

What it makes easier, what it makes harder, and what would make us revisit it.
```
