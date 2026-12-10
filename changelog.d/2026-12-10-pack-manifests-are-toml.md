---
kind: mods
area: mods
---
A pack's manifest is now `pack.toml`, in TOML, so that any tool can read it: the fields are the same as in `pack.ron` (see `docs/reference/content-format.md`). A pack that still has a `pack.ron` and no `pack.toml` loads as before, with a warning in the log: write its manifest again as `pack.toml`.
