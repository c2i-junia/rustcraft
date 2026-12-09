---
kind: feature
area: ui
---
The main menu tells which build is running: beside the version, the branch and the commit it was built from (v0.26 · main@3dd695b9), with a \* when it was built with uncommitted changes; a long branch name is cut, a release built from a tag shows the tag, and a dev build says dev. Builds without git (Docker, CI) take them from RUSTCRAFT_BRANCH and RUSTCRAFT_COMMIT, else GitHub's GITHUB_HEAD_REF or GITHUB_REF_NAME, else unknown; the server image gets the branch as a build argument as it gets the commit.
