#!/usr/bin/env bash
set -euo pipefail
container=$(docker run -d --rm --label fleet=1 -e POSTGRES_HOST_AUTH_METHOD=trust -p 127.0.0.1::5432 postgres:17-alpine)
trap 'docker stop "$container" > /dev/null' EXIT
port=$(docker port "$container" 5432/tcp | cut -d: -f2)
export DATABASE_URL="postgresql://postgres@127.0.0.1:$port/postgres"
for _ in {1..45}; do
  if docker exec "$container" pg_isready -h 127.0.0.1 -U postgres -q; then
    "$@"
    exit 0
  fi
  sleep 1
done
echo 'PostgreSQL did not start. Check Docker storage.' >&2
exit 1
