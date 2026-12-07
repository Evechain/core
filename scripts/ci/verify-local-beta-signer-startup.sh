#!/usr/bin/env bash
set -Eeuo pipefail

: "${GITHUB_WORKSPACE:?GITHUB_WORKSPACE is required}"
: "${GITHUB_RUN_ID:?GITHUB_RUN_ID is required}"
: "${RUNNER_TEMP:?RUNNER_TEMP is required}"

NODE_BIN="$GITHUB_WORKSPACE/target/release/evechain-node"
GENESIS_FILE="$GITHUB_WORKSPACE/deploy/labs/ci-beta/genesis.json"

if [[ ! -x "$NODE_BIN" || ! -f "$GENESIS_FILE" ]]; then
  echo "The local Beta node binary or generated genesis is missing." >&2
  exit 1
fi

run_node_identity() {
  local index="$1"
  local log="$RUNNER_TEMP/beta-local-signer-$index.log"
  local status=0

  timeout --signal=TERM --kill-after=5s 15s env \
    EVECHAIN_PROFILE=BETA \
    "EVECHAIN_ID=evechain-beta-local-ci-$GITHUB_RUN_ID" \
    "EVECHAIN_NAME=Evechain Beta Local Lab" \
    EVECHAIN_ENABLE_P2P=false \
    EVECHAIN_ENABLE_PUBLIC_API=false \
    EVECHAIN_NODE_KIND=SIGNER_NODE \
    EVECHAIN_ENABLE_SIGNER=true \
    "EVECHAIN_GENESIS_FILE=$GENESIS_FILE" \
    "EVECHAIN_NODE_IDENTITY=$GITHUB_WORKSPACE/deploy/labs/ci-beta/signer-$index/node-identity.json" \
    "EVECHAIN_SIGNER_KEY_PATH=$GITHUB_WORKSPACE/deploy/labs/ci-beta/signer-$index/signer-key.json" \
    "EVECHAIN_KEY_PASSPHRASE_FILE=$GITHUB_WORKSPACE/deploy/labs/ci-beta/signer-$index/key-passphrase" \
    "EVECHAIN_STORAGE_PATH=$RUNNER_TEMP/evechain-beta-local-signer-$index" \
    EVECHAIN_QUORUM_THRESHOLD_BPS=6667 \
    "$NODE_BIN" run >"$log" 2>&1 || status=$?

  if [[ "$status" -ne 124 ]]; then
    cat "$log"
    echo "beta-local-signer-$index did not stop after the expected graceful SIGTERM (exit=$status)." >&2
    return 1
  fi
  if ! grep -q "recovered durable node state" "$log"; then
    cat "$log"
    echo "beta-local-signer-$index did not complete durable-state recovery." >&2
    return 1
  fi
  if ! grep -q "shutting down node loop" "$log"; then
    cat "$log"
    echo "beta-local-signer-$index did not log graceful node-loop shutdown." >&2
    return 1
  fi
  echo "beta-local-signer-$index loaded its genesis and keys, recovered storage, and shut down cleanly."
}

for index in 1 2 3 4; do
  run_node_identity "$index"
done
