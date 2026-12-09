# Changes of the network protocol

One file per change. A branch that changes a network message, or an enum sent in one
(`BlockDirection`, `ItemType`, ...), adds a Markdown file here: nothing else, no number to pick,
no line shared with another branch.

```
crates/protocol/changes/
├── 0001-baseline-149.md    everything before this folder existed
├── protocol-hash.md
└── your-change.md          <- add yours
```

- **Name**: a few words in kebab-case that say what changed (`ender-chest.md`,
  `party-team-key.md`). No number, no date: two branches must not pick the same name by accident,
  and a name is never changed once it is on `main` (the name is what is hashed).
- **Content**: one short paragraph that says what changed on the wire, with the types and fields
  involved in backticks, as the lines of the baseline do.

What the build makes of the folder (`build.rs`, `src/version.rs`):

- `PROTOCOL_ID` is the number of the baseline plus one per file added since. It is what players
  and operators read ("protocol 150").
- `PROTOCOL_HASH` is a hash of the sorted file names. It is what a client and a server compare:
  two branches that each added a different file have the same `PROTOCOL_ID` and different hashes,
  and refuse each other as "another version" instead of misreading each other.

A new block or item needs no file: a client takes the numbers of the blocks and the items of its
server. A change of the status packet or of the relay's packets needs none either: they have
formats of their own.

`docs/reference/protocol.md` is generated from this folder by `just xtask protocol`, which
`cargo xtask release` runs: a feature branch leaves the page alone, so that two branches do not
both rewrite it (`just xtask protocol --check` tells whether the page is up to date).
