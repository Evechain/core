#!/usr/bin/env bash
set -euo pipefail

export PATH="/root/.cargo/bin:/usr/local/go/bin:$PATH"
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RAW_SANDBOX_DIR="${SANDBOX_DIR:-$ROOT/.sandbox}"
EVECHAIN_ID="${EVECHAIN_ID:-vector-sandbox-1}"
CONSENSUS_TIMEOUT_MS="${EVECHAIN_CONSENSUS_TIMEOUT_MS:-5000}"

resolve_safe_sandbox_dir() {
  local raw="$1"
  if [[ -z "$raw" || "$raw" == *".."* ]]; then
    echo "Refusing unsafe sandbox directory path: '$raw'" >&2
    exit 1
  fi
  if [[ -L "$raw" ]]; then
    echo "Refusing symlinked sandbox directory: '$raw'" >&2
    exit 1
  fi
  python3 - "$raw" "$ROOT" "${HOME:-}" <<'PY'
import os, pathlib, sys
raw, root, home = sys.argv[1:4]
p = pathlib.Path(raw)
if ".." in p.parts:
    raise SystemExit(f"Refusing '..' path segment in sandbox dir: {raw}")
parent = p.parent.resolve() if not p.exists() else p.resolve()
resolved = (parent / p.name) if not p.exists() else parent
root_res = pathlib.Path(root).resolve()
forbidden = {pathlib.Path("/"), root_res, root_res / ".git"}
if home:
    forbidden.add(pathlib.Path(home).resolve())
if resolved in forbidden or resolved in root_res.parents:
    raise SystemExit(f"Refusing dangerous sandbox directory target: {resolved}")
print(str(resolved))
PY
}

SANDBOX_DIR="$(resolve_safe_sandbox_dir "$RAW_SANDBOX_DIR")"

has_valid_owner_marker() {
  local dir="$1"
  [[ -f "$dir/.evechain-sandbox-owner" ]] && grep -q '^owner=evechain-sandbox$' "$dir/.evechain-sandbox-owner"
}

safe_clean_sandbox_dir() {
  local target="$1"
  if [[ -L "$target" ]]; then
    echo "Refusing to delete symlinked directory: '$target'" >&2
    exit 1
  fi
  if [[ ! -d "$target" ]]; then
    return 0
  fi
  if ! has_valid_owner_marker "$target" && [[ ! -f "$target/.evechain-sandbox-marker" ]]; then
    echo "Refusing to delete '$target' because .evechain-sandbox-owner marker is missing (user data preserved)." >&2
    exit 1
  fi
  rm -rf -- "$target"
}

if [[ -d "$SANDBOX_DIR" ]]; then
  if ! has_valid_owner_marker "$SANDBOX_DIR" && [[ ! -f "$SANDBOX_DIR/.evechain-sandbox-marker" ]]; then
    if [[ -n "$(ls -A "$SANDBOX_DIR" 2>/dev/null || true)" ]]; then
      echo "Refusing to use non-empty unmanaged directory '$SANDBOX_DIR' without .evechain-sandbox-owner marker." >&2
      exit 1
    fi
  fi
fi

if [[ "${SANDBOX_CLEAN:-0}" == "1" ]]; then
  safe_clean_sandbox_dir "$SANDBOX_DIR"
fi

mkdir -p "$SANDBOX_DIR"
cat > "$SANDBOX_DIR/.evechain-sandbox-owner" <<EOF
owner=evechain-sandbox
network_id=${EVECHAIN_ID}
canonical_dir=${SANDBOX_DIR}
EOF
chmod 0600 "$SANDBOX_DIR/.evechain-sandbox-owner"
echo "evechain-sandbox" > "$SANDBOX_DIR/.evechain-sandbox-marker"

PASSPHRASE_FILE="$SANDBOX_DIR/.sandbox_passphrase"
if [[ -z "${EVECHAIN_KEY_PASSPHRASE:-}" ]]; then
  if [[ ! -f "$PASSPHRASE_FILE" ]]; then
    (
      umask 077
      python3 - "$PASSPHRASE_FILE" <<'PY'
import pathlib, secrets, sys
p = pathlib.Path(sys.argv[1])
p.write_text(secrets.token_urlsafe(24))
p.chmod(0o600)
PY
    )
  fi
  EVECHAIN_KEY_PASSPHRASE="$(cat "$PASSPHRASE_FILE")"
fi
export EVECHAIN_KEY_PASSPHRASE

echo "Building evechain-node and vn binaries..."
cargo build -q -p evechain-node -p evechain-cli --manifest-path "$ROOT/Cargo.toml"
NODE_BIN="$ROOT/target/debug/evechain-node"

for i in 1 2 3 4; do
  mkdir -p "$SANDBOX_DIR/node$i/data"
  if [[ ! -f "$SANDBOX_DIR/node$i/init.json" ]]; then
    "$NODE_BIN" init-key \
      --node-key "$SANDBOX_DIR/node$i/node.key.json" \
      --signer-key "$SANDBOX_DIR/node$i/signer.key.json" \
      --signer-id "signer_$i" \
      --operator-id "local-sandbox-lab" \
      --profile sandbox \
      --signer > "$SANDBOX_DIR/node$i/init.json"
  fi
done

python3 - "$SANDBOX_DIR" "$EVECHAIN_ID" <<'PY'
import json, pathlib, sys

sandbox_dir = pathlib.Path(sys.argv[1])
network_id = sys.argv[2]
signers = []
peers = []
for i in range(1, 5):
    init = json.loads((sandbox_dir / f"node{i}" / "init.json").read_text())
    signer_pk = init["signer_metadata"]["public_key_hex"]
    signers.append({
        "signer_id": f"signer_{i}",
        "node_id": init["node_id"],
        "signer_pubkey_hex": signer_pk,
        "weight": 100,
        "active": True,
        "joined_epoch": 1,
    })
    p2p_port = 17100 + i
    peers.append(f"/ip4/127.0.0.1/tcp/{p2p_port}/p2p/{init['peer_id']}")

genesis = {
    "network_id": network_id,
    "network_name": "Vector Local Sandbox",
    "profile": "SANDBOX",
    "protocol_version": "vector-network/2.0.0",
    "web4_enabled": True,
    "genesis_timestamp_ms": 1764150000000,
    "initial_signers": signers,
    "allow_bootstrap_atlas": True,
    "drain_policy": {
        "policy_version": 1,
        "same_wallet": {"status": "CONFIGURED_BPS", "bps": 0},
        "different_wallets_same_region": {"status": "CONFIGURED_BPS", "bps": 0},
        "different_regions_same_space": {"status": "CONFIGURED_BPS", "bps": 50},
        "different_spaces": {"status": "CONFIGURED_BPS", "bps": 150},
    },
}

genesis_path = sandbox_dir / "genesis.json"
if genesis_path.exists():
    existing = json.loads(genesis_path.read_text())
    if existing.get("network_id") != network_id or existing.get("initial_signers") != signers:
        raise SystemExit(
            f"Incompatible existing genesis.json in {sandbox_dir} "
            f"(existing network_id={existing.get('network_id')}, expected={network_id}). "
            "Pass SANDBOX_CLEAN=1 to perform a verified clean reset."
        )
else:
    genesis_path.write_text(json.dumps(genesis, indent=2))

for i in range(1, 5):
    p2p_port = 17100 + i
    api_port = 18080 + i
    boot = [p for j, p in enumerate(peers, 1) if j != i]
    toml_cfg = f'''network_id = "{network_id}"
network_name = "Vector Local Sandbox"
profile = "SANDBOX"
protocol_version = "vector-network/2.0.0"
web4_enabled = true
node_name = "vn-dev-node-{i}"
node_kind = "SIGNER_NODE"
enable_p2p = true
enable_public_api = true
enable_signer = true
enable_relay_server = false # The current node binary does not implement a relay server.
p2p_listen_addresses = ["/ip4/127.0.0.1/tcp/{p2p_port}"]
advertised_addresses = ["/ip4/127.0.0.1/tcp/{p2p_port}"]
bootstrap_peers = {json.dumps(boot)}
discovery_mode = "hybrid"
public_api_bind = "127.0.0.1:{api_port}"
public_api_url = "http://127.0.0.1:{api_port}"
storage_path = "{(sandbox_dir / f'node{i}' / 'data').as_posix()}"
node_identity_path = "{(sandbox_dir / f'node{i}' / 'node.key.json').as_posix()}"
signer_key_path = "{(sandbox_dir / f'node{i}' / 'signer.key.json').as_posix()}"
signer_id = "signer_{i}"
quorum_threshold_bps = 6667
allow_bootstrap_atlas = true
'''
    (sandbox_dir / f"node{i}" / "node.toml").write_text(toml_cfg)
PY

for i in 1 2 3 4; do
  if [[ -f "$SANDBOX_DIR/node$i/node.pid" ]] && kill -0 "$(cat "$SANDBOX_DIR/node$i/node.pid")" 2>/dev/null; then
    echo "Node $i already running (pid $(cat "$SANDBOX_DIR/node$i/node.pid"))"
  else
    cfg_path="$SANDBOX_DIR/node$i/node.toml"
    EVECHAIN_CONSENSUS_TIMEOUT_MS="$CONSENSUS_TIMEOUT_MS" \
    EVECHAIN_KEY_PASSPHRASE="$EVECHAIN_KEY_PASSPHRASE" \
      "$NODE_BIN" \
      --config "$cfg_path" \
      --genesis-file "$SANDBOX_DIR/genesis.json" \
      run > "$SANDBOX_DIR/node$i/node.log" 2>&1 &
    pid=$!
    echo "$pid" > "$SANDBOX_DIR/node$i/node.pid"
    cat > "$SANDBOX_DIR/node$i/node.meta" <<EOF
pid=${pid}
binary=${NODE_BIN}
config=${cfg_path}
sandbox_dir=${SANDBOX_DIR}
EOF
  fi
done

echo "Waiting for 4 signer nodes to become healthy & peer-connected..."
for i in 1 2 3 4; do
  api_port=$((18080 + i))
  ok=0
  for _ in $(seq 1 40); do
    if curl -fsS "http://127.0.0.1:$api_port/healthz" >/dev/null 2>&1; then
      ok=1
      break
    fi
    sleep 0.25
  done
  if [[ "$ok" -ne 1 ]]; then
    echo "Node $i failed to start on port $api_port. Logs:" >&2
    cat "$SANDBOX_DIR/node$i/node.log" >&2 || true
    exit 1
  fi
done

for _ in $(seq 1 30); do
  peers_n1="$(curl -fsS "http://127.0.0.1:18081/healthz" | python3 -c 'import sys,json; print(json.load(sys.stdin)["connected_peers"])')"
  if [[ "$peers_n1" -ge 3 ]]; then
    break
  fi
  sleep 0.25
done

echo "4-node Evechain sandbox is UP (dir=$SANDBOX_DIR):"
for i in 1 2 3 4; do
  api_port=$((18080 + i))
  summary="$(curl -fsS "http://127.0.0.1:$api_port/healthz" | python3 -c "import sys,json; d=json.load(sys.stdin); print('node_id=' + str(d['node_id']) + ' height=' + str(d['height']) + ' peers=' + str(d['connected_peers']))")"
  echo "  Node $i: http://127.0.0.1:$api_port ($summary)"
done
