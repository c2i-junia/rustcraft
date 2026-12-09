#!/bin/bash
# A dump of the hub's database, kept with the 6 before it. Started each night by
# rustcraft-backup.timer, through rustcraft-backup.service.
#
# The dump is Postgres's custom format (`pg_dump -Fc`, compressed), written aside then renamed:
# hub-YYYY-MM-DD.dump in the backups folder, private (it holds password hashes). A second run of
# the same day replaces that day's. The updater's own dump, hub-before-update.dump, is not
# counted. The machine's probe lists them for the web admin, whose Pulse warns when the last is
# more than 36 hours old. Restoring one: hub/README.md, "Backups". The data of the performance
# telemetry is left out, but its installations and daily rollup (README.md, "Performance
# telemetry"); the patterns take the daily partitions of the seconds too.
#
# Environment (/etc/default/rustcraft-backup): REPO (/srv/rustcraft-hub), BACKUPS
# (/var/backups/rustcraft-hub), KEEP (7).
set -euo pipefail

repo=${REPO:-/srv/rustcraft-hub}
backups=${BACKUPS:-/var/backups/rustcraft-hub}
keep=${KEEP:-7}

umask 077
install -d -m 700 "$backups"
dump=$backups/hub-$(date +%F).dump
docker compose -f "$repo/hub/compose.yaml" exec -T db pg_dump -U hub -Fc \
    --exclude-table-data='telemetry_sessions' --exclude-table-data='telemetry_batches' \
    --exclude-table-data='telemetry_seconds*' --exclude-table-data='telemetry_minutes' \
    --exclude-table-data='telemetry_events' --exclude-table-data='telemetry_snapshots' \
    --exclude-table-data='server_telemetry_*' \
    hub > "$dump.part"
mv "$dump.part" "$dump"
echo "rustcraft-backup: wrote $dump ($(stat -c %s "$dump") bytes)"

# the newest $keep daily dumps stay
find "$backups" -maxdepth 1 -name 'hub-[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9].dump' -printf '%T@ %p\n' |
    sort -rn | tail -n +$((keep + 1)) | cut -d' ' -f2- |
    while IFS= read -r old; do
        rm -f -- "$old"
        echo "rustcraft-backup: removed $old"
    done
# and a dump cut short a day ago
find "$backups" -maxdepth 1 -name 'hub-*.dump.part' -mmin +1440 -delete
