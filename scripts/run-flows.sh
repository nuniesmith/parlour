#!/usr/bin/env bash
# Run Parlour's database flow tests (the #[ignore]d tests in
# crates/server/tests/), one at a time, each against its own freshly
# created database in a throwaway Postgres container you started.
# See docs/FLOW-TESTS.md for how to start that container and remove it.
#
#   PG_CONTAINER=<name> PG_PORT=<host port> scripts/run-flows.sh [flow ...]
#
# With no arguments every flow file runs; otherwise only the named ones
# (e.g. `format_v2_flow max_rating_flow`). Logs go to
# target/flow-logs/<flow>.log; a summary is printed and the exit status
# is non-zero if any flow failed.
#
# What this script does NOT do, on purpose: start, stop or remove any
# container; drop any database; fetch anything from the network; read
# .env; or touch the live test instance. It only creates databases (via
# `docker exec <container> psql`, as psql isn't installed on the host)
# and runs `cargo test`.
set -euo pipefail

cd "$(dirname "$0")/.."

: "${PG_CONTAINER:?set PG_CONTAINER to the name of the throwaway Postgres container}"
: "${PG_PORT:?set PG_PORT to the host port it publishes on 127.0.0.1}"
PG_USER="${PG_USER:-parlour}"

if ! [[ "$PG_CONTAINER" =~ ^[A-Za-z0-9][A-Za-z0-9_.-]*$ ]]; then
  echo "PG_CONTAINER has characters a container name can't" >&2
  exit 2
fi
if ! [[ "$PG_PORT" =~ ^[0-9]{2,5}$ ]]; then
  echo "PG_PORT must be a port number" >&2
  exit 2
fi
if ! [[ "$PG_USER" =~ ^[a-z_][a-z0-9_]*$ ]]; then
  echo "PG_USER must be a plain role name" >&2
  exit 2
fi
# The live test instance's database is never a target.
case "$PG_CONTAINER" in
  parlour-work-db-1 | *parlour*-db-*)
    echo "refusing $PG_CONTAINER: that looks like a live instance's database" >&2
    exit 2
    ;;
esac
if [ "$(docker inspect -f '{{.State.Running}}' "$PG_CONTAINER" 2>/dev/null)" != "true" ]; then
  echo "container $PG_CONTAINER isn't running" >&2
  exit 2
fi
docker exec "$PG_CONTAINER" psql -U "$PG_USER" -d postgres -qtAc 'SELECT 1' >/dev/null

# The flows: every test file of the server crate (they are all DB flows,
# web_api.rs included), or the ones named.
flows=()
if [ "$#" -gt 0 ]; then
  for name in "$@"; do
    name="${name%.rs}"
    if ! [[ "$name" =~ ^[a-z0-9_]+$ ]] || [ ! -f "crates/server/tests/$name.rs" ]; then
      echo "no flow named $name in crates/server/tests" >&2
      exit 2
    fi
    flows+=("$name")
  done
else
  for file in crates/server/tests/*.rs; do
    name="$(basename "$file" .rs)"
    flows+=("$name")
  done
fi

logs="target/flow-logs"
mkdir -p "$logs"
stamp="$(date -u +%Y%m%d%H%M%S)"

echo "building the flows once…"
cargo test -p parlour-server --tests --no-run >"$logs/build.log" 2>&1 || {
  echo "the build failed; see $logs/build.log" >&2
  exit 1
}

passed=()
failed=()
for name in "${flows[@]}"; do
  db="flow_${name}_${stamp}"
  docker exec "$PG_CONTAINER" psql -U "$PG_USER" -d postgres -qc "CREATE DATABASE \"$db\"" >/dev/null
  url="postgres://$PG_USER@127.0.0.1:$PG_PORT/$db"
  if [[ "$name" == metadata_flow ]]; then
    # Only the local provider stubs use this disposable key.
    export PARLOUR_INTEGRATION_KEY
    PARLOUR_INTEGRATION_KEY=$(openssl rand -base64 32)
  fi
  started=$SECONDS
  if PARLOUR_TEST_DATABASE_URL="$url" \
    cargo test -p parlour-server --test "$name" -- --ignored --test-threads=1 \
    >"$logs/$name.log" 2>&1; then
    passed+=("$name")
    echo "PASS  $name  ($((SECONDS - started)) s)"
  else
    failed+=("$name")
    echo "FAIL  $name  ($((SECONDS - started)) s) — $logs/$name.log"
  fi
done

echo
echo "flows: ${#passed[@]} passed, ${#failed[@]} failed, of ${#flows[@]}"
if [ "${#failed[@]}" -gt 0 ]; then
  printf 'failed: %s\n' "${failed[@]}"
  exit 1
fi
