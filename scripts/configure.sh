#!/usr/bin/env sh
set -eu
cd "$(dirname "$0")/.." || exit 1
if [ -e .env ]; then
    echo 'Configuration exists. Edit .env to change it.' >&2
    exit 1
fi
umask 077
set -C
key=$(openssl rand -hex 32)
password=$(openssl rand -hex 24)
printf 'ENCRYPTION_KEY=%s\nPOSTGRES_PASSWORD=%s\nSITE_URL=http://localhost:8080\n' "$key" "$password" > .env
printf '%s\n' 'Configuration saved. Keep .env private. Run docker compose up --build.'
