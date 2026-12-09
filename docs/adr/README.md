# Architecture decision records

One file per decision that shaped the code and that someone may want to undo later:
`NNNN-short-title.md`, numbered in order, never renumbered. A decision replaced by a later one
stays, with a line at its top that names the one that replaces it.

The longer studies and designs a decision may come from are in `docs/rfcs/`.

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
