<!-- The title follows Conventional Commits: "feat(bedwars): each base has a team chest".
     Types and rules: CONTRIBUTING.md. -->

## What changes

<!-- What a player, an operator or a contributor sees differently, and why. Closes #... -->

## How it was checked

<!-- The commands you ran and what you looked at: targeted tests, `just test-fast`,
     `just check-content`, review snapshots of a screen... Say what you could not check. -->

## Checklist

- [ ] `just prepush` passes (test hygiene, formatting, clippy on what changed)
- [ ] The tests of what changed pass, and a new behaviour has a test of behaviour
      ("Writing tests" in `AGENTS.md`: no new golden, no literal count or text of the content)
- [ ] A change players or operators can see has its entry at the top of `CHANGELOG.txt`
- [ ] A change of the network protocol increments `PROTOCOL_ID` (`crates/protocol/src/lib.rs`)
- [ ] New texts have their key in every file of `data/lang/`
- [ ] The docs that describe what changed are up to date (`README.md`, `docs/`, `hub/README.md`)
