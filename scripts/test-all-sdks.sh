#!/usr/bin/env bash
set -euo pipefail

export PATH="/root/.cargo/bin:/usr/local/go/bin:$PATH"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
# The SDK examples use EVECHAIN_NETWORK_ID. Keep the old doubled name as a\n# compatibility fallback for callers of earlier harness revisions.\nEVECHAIN_ID="${EVECHAIN_NETWORK_ID:-${EVECHAIN_EVECHAIN_ID:-vector-devnet-1}}"
DEFAULT_ENDPOINT="${EVECHAIN_ENDPOINT:-http://127.0.0.1:18081}"
# Program and join writes are proposer-only. The acceptance sandbox starts
# signer_1 on node 1, and every committed height begins at round 1 (signer_1).
# Keep every SDK write on the scheduled proposer instead of deliberately
# sending later clients to non-proposer nodes and treating the correct 409 as
# an SDK failure. Cross-node replication is verified separately afterwards.
PROPOSER_ENDPOINT="${EVECHAIN_PROPOSER_ENDPOINT:-$DEFAULT_ENDPOINT}"

echo "Scheduled proposer endpoint for all SDK write workflows: $PROPOSER_ENDPOINT"
echo "[1/5] Running Rust SDK workflow..."
EVECHAIN_ENDPOINT="$PROPOSER_ENDPOINT" EVECHAIN_NETWORK_ID="$EVECHAIN_ID" \
  cargo run -q --manifest-path "$ROOT/examples/rust/Cargo.toml"

echo "[2/5] Running JavaScript SDK workflow..."
EVECHAIN_ENDPOINT="$PROPOSER_ENDPOINT" EVECHAIN_NETWORK_ID="$EVECHAIN_ID" \
  node "$ROOT/examples/javascript/workflow.mjs"

echo "[3/5] Running TypeScript SDK workflow..."
"$ROOT/node_modules/.bin/tsc" -p "$ROOT/sdks/typescript/tsconfig.json" --noEmit
if command -v tsx >/dev/null 2>&1; then
  EVECHAIN_ENDPOINT="$PROPOSER_ENDPOINT" EVECHAIN_NETWORK_ID="$EVECHAIN_ID" \
    tsx "$ROOT/examples/typescript/workflow.ts"
elif command -v bun >/dev/null 2>&1; then
  EVECHAIN_ENDPOINT="$PROPOSER_ENDPOINT" EVECHAIN_NETWORK_ID="$EVECHAIN_ID" \
    bun "$ROOT/examples/typescript/workflow.ts"
else
  echo "ERROR: neither tsx nor bun available to execute TypeScript SDK workflow" >&2
  exit 1
fi

echo "[4/5] Running Python SDK workflow..."
EVECHAIN_ENDPOINT="$PROPOSER_ENDPOINT" EVECHAIN_NETWORK_ID="$EVECHAIN_ID" \
  python3 "$ROOT/examples/python/workflow.py"

echo "[5/5] Running Go SDK workflow..."
EVECHAIN_ENDPOINT="$PROPOSER_ENDPOINT" EVECHAIN_NETWORK_ID="$EVECHAIN_ID" \
  go -C "$ROOT/examples/go" run .

echo "ALL 5 SDK LIVE WORKFLOWS SUCCEEDED (Rust, JavaScript, TypeScript, Python, Go)."
