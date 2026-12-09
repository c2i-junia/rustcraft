---
kind: feature
area: hub
---
Hub operators: the machine of a hub can deploy main on its own. A new timer, rustcraft-autoupdate.timer, looks every 5 minutes whether main changes something the machine runs (the server, the packs, the hub, their Dockerfiles; not the client, the docs or the goldens alone) and the CI passed on the machine's side (formatting, clippy, the tests of shared and the server, the workflows Hub and Docker Image; the client's tests left aside), then asks the updater for that commit as Update the Hub does, once no world runs (at most 6 hours later). It deploys no commit an update failed on or a rollback left, never while an update runs, and writes each decision to /var/lib/rustcraft-update/autoupdate.log; touch autoupdate.paused there to pause it. The updater now accepts a request naming the commit to deploy, and installs the new version of the timer's script with its own. Install it as hub/README.md says (Automatic updates).
