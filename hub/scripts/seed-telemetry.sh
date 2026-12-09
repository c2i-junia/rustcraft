#!/usr/bin/env bash
# Fills `telemetry_seed`, a database of the test Postgres, with a week of made-up performance
# telemetry (six players, two commits, the hitches and slow ticks of tests/common/seed.rs) and an
# admin, `Overseer` / `correct horse battery staple`, to look at the web admin's Performance pages.
#   scripts/seed-telemetry.sh [report.json]
# With a report's .json (<game folder>/perf-reports/), the snapshots hold it, for the perf viewer.
# Then serve it as it prints (README.md, "Running it locally").
set -euo pipefail
cd "$(dirname "$0")/.."

url=$(scripts/test-db.sh start)
export HUB_TEST_DATABASE_URL=$url
if [ -n "${1:-}" ]; then
    TELEMETRY_SEED_REPORT=$(realpath "$1")
    export TELEMETRY_SEED_REPORT
fi
cargo test --test telemetry_admin seed_a_week_to_look_at -- --ignored --exact --nocapture \
    | grep -E '^(seeded|snapshots|admin)'
echo "HUB_DATABASE_URL=${url%/*}/telemetry_seed"
echo "then: cargo run -- serve --public-url http://localhost:8080 --admin-dir ../web/admin/build \\"
echo "    --telemetry-dir <the snapshots folder above> --signing-key-file … --ip-secret-file …"
