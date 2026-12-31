#!/usr/bin/env bash
set -euo pipefail
export ENCRYPTION_KEY
ENCRYPTION_KEY=$(openssl rand -hex 32)
./target/debug/refercent &
server=$!
trap 'kill "$server" 2>/dev/null || true; wait "$server" || true' EXIT
for _ in {1..45}; do
    if ! kill -0 "$server" 2>/dev/null; then
        echo 'The API stopped. Check the PostgreSQL test connection.' >&2
        exit 1
    fi
    if curl -fs http://localhost:8080/health >/dev/null; then
        node scripts/smoke.mjs
        cd web || exit 1
        npm run e2e
        exit 0
    fi
    sleep 1
done
echo 'The API did not start. Check port 8080.' >&2
exit 1
