#!/usr/bin/env bash
set -Eeuo pipefail
umask 077

: "${GITHUB_WORKSPACE:?GITHUB_WORKSPACE is required}"
: "${GITHUB_RUN_ID:?GITHUB_RUN_ID is required}"
: "${RUNNER_TEMP:?RUNNER_TEMP is required}"

NODE_BIN="$GITHUB_WORKSPACE/target/release/evechain-node"
GENESIS_FILE="$GITHUB_WORKSPACE/deploy/labs/ci-beta/genesis.json"
SIGNER_DIR="$GITHUB_WORKSPACE/deploy/labs/ci-beta"
TRUST_DIR="$RUNNER_TEMP/evechain-beta-ci-trust"
MANIFEST_FILE="$TRUST_DIR/network-manifest.json"
RPC_FILE="$TRUST_DIR/rpc-endpoints.json"
PEERS_FILE="$TRUST_DIR/bootstrap-peers.json"

if [[ ! -x "$NODE_BIN" || ! -f "$GENESIS_FILE" ]]; then
  echo "The local Beta node binary or generated genesis is missing." >&2
  exit 1
fi
mkdir -m 0700 "$TRUST_DIR"

# This is a disposable, explicitly CI-only test manifest. It is signed by the
# generated local fixture signer keys and is never published or used by real Beta.
python3 - "$SIGNER_DIR" "$RPC_FILE" "$PEERS_FILE" <<'PY'
import json
import pathlib
import sys

root = pathlib.Path(sys.argv[1])
rpc_path = pathlib.Path(sys.argv[2])
peers_path = pathlib.Path(sys.argv[3])
metadata = [
    json.loads((root / f"signer-{index}" / "init.json").read_text(encoding="utf-8"))
    for index in range(1, 5)
]
endpoints = []
for index, item in enumerate(metadata[:2], start=1):
    endpoints.append({
        "url": f"https://rpc-{index}.ci.evechain.org",
        "operator_id": f"ci-rpc-operator-{index}",
        "node_id": item["node_id"],
        "peer_id": item["peer_id"],
    })
peers = [
    f"/dns4/seed-{index}.ci.evechain.org/tcp/{9000 + index}/p2p/{metadata[index - 1]['peer_id']}"
    for index in range(1, 5)
]
rpc_path.write_text(json.dumps(endpoints, indent=2) + chr(10), encoding="utf-8")
peers_path.write_text(json.dumps(peers, indent=2) + chr(10), encoding="utf-8")
rpc_path.chmod(0o600)
peers_path.chmod(0o600)
PY

"$NODE_BIN" create-manifest \
  --genesis-file "$GENESIS_FILE" \
  --rpc-endpoints-file "$RPC_FILE" \
  --bootstrap-peers-file "$PEERS_FILE" \
  --sequence 1 \
  --validity-seconds 3600 \
  --output "$MANIFEST_FILE"

# Every fixture signer signs the same canonical payload with its own encrypted
# key and its own passphrase file. Four-of-four is intentional for this CI lab.
for index in 1 2 3 4; do
  signer_dir="$SIGNER_DIR/signer-$index"
  signer_id="$(python3 - "$signer_dir/init.json" <<'PY'
import json, sys
print(json.load(open(sys.argv[1], encoding="utf-8"))["signer_id"])
PY
)"
  EVECHAIN_KEY_PASSPHRASE_FILE="$signer_dir/key-passphrase" \
    "$NODE_BIN" sign-manifest \
      --manifest-file "$MANIFEST_FILE" \
      --genesis-file "$GENESIS_FILE" \
      --signer-key "$signer_dir/signer-key.json" \
      --signer-id "$signer_id"
done

"$NODE_BIN" verify-manifest \
  --genesis-file "$GENESIS_FILE" \
  --manifest-file "$MANIFEST_FILE" > "$TRUST_DIR/manifest-verification.json"

python3 - "$TRUST_DIR/manifest-verification.json" "$MANIFEST_FILE" <<'PY'
import json, sys
report = json.load(open(sys.argv[1], encoding="utf-8"))
manifest = json.load(open(sys.argv[2], encoding="utf-8"))
assert report.get("valid") is True, report
assert report.get("profile") == "BETA", report
assert report.get("sequence") == 1, report
assert report.get("valid_signatures", 0) >= 3, report
assert len(manifest.get("bootstrap_peers", [])) >= 2, manifest
print("CI-only quorum-signed Beta manifest verified:", report["manifest_hash"])
PY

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
    "EVECHAIN_NETWORK_MANIFEST_FILE=$MANIFEST_FILE" \
    "EVECHAIN_NODE_IDENTITY=$SIGNER_DIR/signer-$index/node-identity.json" \
    "EVECHAIN_SIGNER_KEY_PATH=$SIGNER_DIR/signer-$index/signer-key.json" \
    "EVECHAIN_KEY_PASSPHRASE_FILE=$SIGNER_DIR/signer-$index/key-passphrase" \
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
  echo "beta-local-signer-$index loaded its signed manifest and genesis, recovered storage, and shut down cleanly."
}

for index in 1 2 3 4; do
  run_node_identity "$index"
done
