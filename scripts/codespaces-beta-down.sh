#!/usr/bin/env bash
set -Eeuo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

PROJECT_NAME="evechain-beta-lab"
STATE_DIR="$ROOT/.codespaces"
PID_FILE="$STATE_DIR/readonly-proxy.pid"

if [[ -f "$PID_FILE" ]]; then
  pid="$(cat "$PID_FILE" 2>/dev/null || true)"
  if [[ "$pid" =~ ^[0-9]+$ ]] && kill -0 "$pid" 2>/dev/null; then
    kill "$pid" || true
  fi
  rm -f "$PID_FILE"
fi

if docker info >/dev/null 2>&1 && [[ -f deploy/beta/compose.env ]]; then
  docker compose \
    --project-name "$PROJECT_NAME" \
    --env-file deploy/beta/compose.env \
    -f deploy/docker-compose.beta.yml \
    down
fi

echo "Beta lab containers are stopped."
echo "Docker volumes, deploy/beta identities and genesis were preserved."
echo "No generated key material was deleted."
