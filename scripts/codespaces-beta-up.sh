#!/usr/bin/env bash
set -Eeuo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

PROJECT_NAME="evechain-beta-lab"
NETWORK_ID="${EVECHAIN_BETA_LAB_ID:-evechain-beta-codespaces-lab}"
BUILDER_IMAGE="evechain-beta-codespaces-builder:local"
STATE_DIR="$ROOT/.codespaces"
OUTPUT_DIR="$ROOT/deploy/beta"
POLICY_FILE="$STATE_DIR/beta-lab-drain-policy.json"
NODE_BIN="$ROOT/target/release/evechain-node"
PROXY_PID_FILE="$STATE_DIR/readonly-proxy.pid"
PROXY_LOG="$STATE_DIR/readonly-proxy.log"

fail() {
  echo "ERROR: $*" >&2
  exit 1
}

for command in docker curl python3 id; do
  command -v "$command" >/dev/null 2>&1 || fail "Required command is missing: $command"
done

RUNTIME_UID="$(id -u)"
RUNTIME_GID="$(id -g)"
[[ "$RUNTIME_UID" != 0 && "$RUNTIME_GID" != 0 ]] || fail "The Codespaces operator must have a non-root UID and GID."

docker info >/dev/null 2>&1 || fail "Docker is not running. Rebuild the Codespace using the committed .devcontainer configuration."

mkdir -p "$STATE_DIR"
chmod 0700 "$STATE_DIR"
umask 077

echo "Evechain disposable Beta laboratory"
echo "Repository revision: $(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
echo "Network ID: $NETWORK_ID"
echo "This creates a new lab genesis. It does not join an existing public Beta network."

# Build the actual Core node image once; reuse it for all four Compose services.
REBUILD_BUILDER=false
if docker image inspect "$BUILDER_IMAGE" >/dev/null 2>&1; then
  BUILDER_RUNTIME_USER="$(docker image inspect --format '{{.Config.User}}' "$BUILDER_IMAGE")"
  if [[ "$BUILDER_RUNTIME_USER" == "$RUNTIME_UID:$RUNTIME_GID" ]]; then
    echo "Reusing the previously built node image: $BUILDER_IMAGE"
  else
    echo "Rebuilding node image: its runtime user ($BUILDER_RUNTIME_USER) does not match $RUNTIME_UID:$RUNTIME_GID."
    REBUILD_BUILDER=true
  fi
else
  REBUILD_BUILDER=true
fi

if [[ "$REBUILD_BUILDER" == true ]]; then
  echo "Building evechain-node and eve CLI from the checked-out Core source..."
  docker build \
    --build-arg "EVECHAIN_RUNTIME_UID=$RUNTIME_UID" \
    --build-arg "EVECHAIN_RUNTIME_GID=$RUNTIME_GID" \
    --tag "$BUILDER_IMAGE" \
    --file deploy/Dockerfile.node .
fi
BUILDER_RUNTIME_USER="$(docker image inspect --format '{{.Config.User}}' "$BUILDER_IMAGE")"
[[ "$BUILDER_RUNTIME_USER" == "$RUNTIME_UID:$RUNTIME_GID" ]] ||
  fail "Builder image runtime user $BUILDER_RUNTIME_USER does not match operator $RUNTIME_UID:$RUNTIME_GID."

mkdir -p "$ROOT/target/release"
CONTAINER_ID="$(docker create "$BUILDER_IMAGE")"
cleanup_extract() {
  docker rm -f "$CONTAINER_ID" >/dev/null 2>&1 || true
}
trap cleanup_extract EXIT
docker cp "$CONTAINER_ID:/usr/local/bin/evechain-node" "$NODE_BIN"
cleanup_extract
trap - EXIT
chmod 0755 "$NODE_BIN"
test -x "$NODE_BIN" || fail "evechain-node extraction failed"

# Zero-fee values are only for this disposable test network.
if [[ ! -f "$POLICY_FILE" ]]; then
  cat > "$POLICY_FILE" <<'JSON'
{
  "policy_version": 1,
  "same_wallet": {"status": "CONFIGURED_BPS", "bps": 0},
  "different_wallets_same_region": {"status": "CONFIGURED_BPS", "bps": 0},
  "different_regions_same_space": {"status": "CONFIGURED_BPS", "bps": 0},
  "different_spaces": {"status": "CONFIGURED_BPS", "bps": 0}
}
JSON
  chmod 0600 "$POLICY_FILE"
fi

if [[ ! -s "$OUTPUT_DIR/genesis.json" ]]; then
  if [[ -d "$OUTPUT_DIR" ]] && [[ -n "$(find "$OUTPUT_DIR" -mindepth 1 -maxdepth 1 -print -quit)" ]]; then
    fail "$OUTPUT_DIR already contains partial or unrecognised data. I will not delete or regenerate key material automatically. Inspect it before continuing."
  fi

  echo "Generating a new shared BETA genesis and four lab signer identities..."
  EVECHAIN_RUNTIME_UID="$RUNTIME_UID" \
  EVECHAIN_RUNTIME_GID="$RUNTIME_GID" \
    bash scripts/prepare-network-deployment.sh \
      --profile BETA \
      --network-id "$NETWORK_ID" \
      --output-dir deploy/beta \
      --signers 4 \
      --bootstrap-seeds 0 \
      --drain-policy-file "$POLICY_FILE" \
      --node-bin "$NODE_BIN"
else
  echo "Existing lab genesis found; verifying it rather than replacing it."
  python3 - "$OUTPUT_DIR/genesis.json" "$NETWORK_ID" <<'PY'
import json, pathlib, sys
genesis = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
expected = sys.argv[2]
if genesis.get("profile") != "BETA" or genesis.get("network_id") != expected:
    raise SystemExit("Existing deploy/beta/genesis.json does not match this lab network. No keys were changed.")
PY
fi

[[ -s "$OUTPUT_DIR/compose.env" ]] || fail "Missing deploy/beta/compose.env"
for i in 1 2 3 4; do
  for file in node-identity.json signer-key.json key-passphrase; do
    [[ -s "$OUTPUT_DIR/signer-$i/$file" ]] || fail "Missing deploy/beta/signer-$i/$file"
  done
done

# Check file readability as the image's runtime identity without opening or
# printing any mounted identity or passphrase contents.
docker run --rm \
  --user "$RUNTIME_UID:$RUNTIME_GID" \
  --entrypoint /bin/sh \
  --volume "$OUTPUT_DIR:/beta:ro" \
  "$BUILDER_IMAGE" \
  -ec 'for file in /beta/genesis.json /beta/signer-1/node-identity.json /beta/signer-1/signer-key.json /beta/signer-1/key-passphrase /beta/signer-2/node-identity.json /beta/signer-2/signer-key.json /beta/signer-2/key-passphrase /beta/signer-3/node-identity.json /beta/signer-3/signer-key.json /beta/signer-3/key-passphrase /beta/signer-4/node-identity.json /beta/signer-4/signer-key.json /beta/signer-4/key-passphrase; do
    if [ ! -r "$file" ]; then
      printf "ERROR: Runtime user cannot read %s\n" "$file" >&2
      exit 1
    fi
  done'
echo "Generated genesis, identity, signer-key, and passphrase files are readable by runtime user $RUNTIME_UID:$RUNTIME_GID."

# Compose derives each default image name as <project>-<service> when the
# service has a build section but no explicit image property.
for service in node-1 node-2 node-3 node-4; do
  docker tag "$BUILDER_IMAGE" "$PROJECT_NAME-$service"
done

COMPOSE=(docker compose --project-name "$PROJECT_NAME" --env-file "$OUTPUT_DIR/compose.env" -f deploy/docker-compose.beta.yml)
"${COMPOSE[@]}" config --quiet

echo "Starting the four Beta node containers..."
"${COMPOSE[@]}" up --detach --no-build

echo "Waiting for all four Node APIs..."
ports=(8080 8081 8082 8083)
for port in "${ports[@]}"; do
  deadline=$((SECONDS + 180))
  until curl --silent --show-error --fail "http://127.0.0.1:$port/healthz" >/dev/null 2>&1; do
    if (( SECONDS >= deadline )); then
      "${COMPOSE[@]}" logs --tail=100 >&2 || true
      fail "Node API on port $port did not become healthy within 180 seconds."
    fi
    sleep 2
  done
  echo "Node API $port is responding."
done

echo "Verifying shared network identity, state and peer connectivity..."
python3 - "$NETWORK_ID" <<'PY'
import json, time, urllib.request, sys

network_id = sys.argv[1]
ports = (8080, 8081, 8082, 8083)

def read_status(port):
    request = urllib.request.Request(
        f"http://127.0.0.1:{port}/v1/network/status",
        headers={"Accept": "application/json"},
    )
    with urllib.request.urlopen(request, timeout=10) as response:
        return json.load(response)

deadline = time.monotonic() + 120
last = []
while time.monotonic() < deadline:
    try:
        statuses = [read_status(port) for port in ports]
        last = statuses
        if all(int(item.get("connected_peers", 0)) > 0 for item in statuses):
            break
    except Exception:
        pass
    time.sleep(3)
else:
    counts = [item.get("connected_peers", 0) for item in last]
    raise SystemExit(f"Peer connectivity did not converge. Last connected peer counts: {counts}")

for index, item in enumerate(last, 1):
    if item.get("profile") != "BETA":
        raise SystemExit(f"Node {index} reports profile {item.get('profile')!r}, expected BETA")
    if item.get("network_id") != network_id:
        raise SystemExit(f"Node {index} reports a different network ID")
    if item.get("protocol_version") != "vector-network/2.0.0":
        raise SystemExit(f"Node {index} reports an unexpected protocol version")
    if not item.get("genesis_commitment") or not item.get("state_root"):
        raise SystemExit(f"Node {index} omitted its genesis commitment or state root")
    if int(item.get("active_signers", 0)) != 4:
        raise SystemExit(f"Node {index} does not report all four active lab signers")

genesis_values = {item["genesis_commitment"] for item in last}
state_roots = {item["state_root"] for item in last}
heights = {int(item["height"]) for item in last}

if len(genesis_values) != 1:
    raise SystemExit("The four nodes do not report the same genesis commitment")
if len(state_roots) != 1 or len(heights) != 1:
    raise SystemExit("The four nodes have not converged on the same height and state root")

for index, item in enumerate(last, 1):
    print(json.dumps({
        "node": index,
        "network_id": item["network_id"],
        "profile": item["profile"],
        "height": item["height"],
        "connected_peers": item["connected_peers"],
        "active_signers": item["active_signers"],
        "genesis_commitment": item["genesis_commitment"],
        "state_root": item["state_root"],
    }, indent=2))
PY

# Start a narrow GET-only proxy. The direct Node API ports remain unforwarded.
if [[ -f "$PROXY_PID_FILE" ]]; then
  old_pid="$(cat "$PROXY_PID_FILE" 2>/dev/null || true)"
  if [[ "$old_pid" =~ ^[0-9]+$ ]] && kill -0 "$old_pid" 2>/dev/null; then
    echo "Read-only proxy is already running (PID $old_pid)."
  else
    rm -f "$PROXY_PID_FILE"
  fi
fi

if [[ ! -f "$PROXY_PID_FILE" ]]; then
  nohup python3 scripts/codespaces-readonly-proxy.py \
    >> "$PROXY_LOG" 2>&1 </dev/null &
  proxy_pid=$!
  echo "$proxy_pid" > "$PROXY_PID_FILE"
  sleep 1
  kill -0 "$proxy_pid" 2>/dev/null || {
    cat "$PROXY_LOG" >&2 || true
    fail "The read-only proxy did not start."
  }
fi

curl --silent --show-error --fail http://127.0.0.1:8088/healthz >/dev/null
curl --silent --show-error --fail http://127.0.0.1:8088/v1/explorer/network >/dev/null

echo
echo "BETA LAB IS RUNNING."
echo "Private node APIs: ports 8080-8083 (do not forward these)."
echo "Read-only proxy: port 8088 (the only port to forward)."
echo "Local API test: http://127.0.0.1:8088/v1/explorer/network"
echo "In the Codespaces PORTS tab, make port 8088 Public only when ready to test from outside."
echo "This is a disposable single-Codespace BETA lab, not the official public Beta network."
