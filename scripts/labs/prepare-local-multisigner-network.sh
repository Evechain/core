#!/usr/bin/env bash
set -Eeuo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
NETWORK_ID="evechain-beta-local-lab"
OUTPUT_DIR="$ROOT/deploy/labs/local-beta"
DRAIN_POLICY_FILE=""
NODE_BIN="${EVECHAIN_NODE_BIN:-$ROOT/target/release/evechain-node}"
SIGNERS=4
LOCAL_OPERATOR_ID="local-provisioning-lab"

usage() {
  cat <<'EOF'
Prepare a disposable, single-host four-signer BETA-profile lab.

Usage:
  scripts/labs/prepare-local-multisigner-network.sh \
    --drain-policy-file <policy.json> [--network-id evechain-beta-local-<name>] \
    [--output-dir deploy/labs/<name>] [--node-bin <evechain-node>]

This script is only for local tests. All four signer identities are created
under one host and one local operator ID. It cannot produce canonical shared
Beta genesis and is rejected by scripts/prepare-network-deployment.sh.
EOF
}

while (($#)); do
  case "$1" in
    --network-id) NETWORK_ID="${2:?missing network id}"; shift 2 ;;
    --output-dir) OUTPUT_DIR="${2:?missing output directory}"; shift 2 ;;
    --drain-policy-file) DRAIN_POLICY_FILE="${2:?missing drain policy file}"; shift 2 ;;
    --node-bin) NODE_BIN="${2:?missing node binary}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

if [[ ! "$NETWORK_ID" =~ ^evechain-beta-local-[A-Za-z0-9._-]{1,96}$ ]]; then
  echo "Local fixture network IDs must begin evechain-beta-local-; canonical IDs are forbidden here." >&2
  exit 2
fi
if [[ -z "$DRAIN_POLICY_FILE" || ! -f "$DRAIN_POLICY_FILE" || -L "$DRAIN_POLICY_FILE" ]]; then
  echo "A regular, non-symlink --drain-policy-file is required." >&2
  exit 2
fi

python3 - "$DRAIN_POLICY_FILE" <<'PY'
import json, pathlib, sys
policy = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
if policy.get("policy_version") != 1:
    raise SystemExit("drain policy must declare policy_version=1")
for scope in ("same_wallet", "different_wallets_same_region", "different_regions_same_space", "different_spaces"):
    item = policy.get(scope) or {}
    bps = item.get("bps")
    if item.get("status") != "CONFIGURED_BPS" or not isinstance(bps, int) or not 0 <= bps <= 10000:
        raise SystemExit(f"{scope} must be CONFIGURED_BPS with integer bps in range 0..10000")
PY

if [[ "$OUTPUT_DIR" != /* ]]; then OUTPUT_DIR="$ROOT/$OUTPUT_DIR"; fi
OUTPUT_DIR="$(python3 - "$OUTPUT_DIR" "$ROOT" <<'PY'
import pathlib, sys
candidate, root = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2]).resolve()
labs = (root / "deploy" / "labs").resolve()
if candidate.is_symlink():
    raise SystemExit("refusing a symlinked output directory")
resolved = candidate.resolve(strict=False)
if not resolved.is_relative_to(labs) or resolved == labs:
    raise SystemExit("local lab output must be a child of deploy/labs")
print(resolved)
PY
)"
if [[ -e "$OUTPUT_DIR" && ( ! -d "$OUTPUT_DIR" || -n "$(ls -A "$OUTPUT_DIR" 2>/dev/null)" ) ]]; then
  echo "Refusing to overwrite existing local lab data: $OUTPUT_DIR" >&2
  exit 1
fi
if [[ ! -x "$NODE_BIN" ]]; then
  echo "Building evechain-node release binary..."
  cargo build --manifest-path "$ROOT/Cargo.toml" --release -p evechain-node
fi
if [[ ! -x "$NODE_BIN" ]]; then
  echo "evechain-node binary is missing or not executable: $NODE_BIN" >&2
  exit 1
fi
if [[ "$(id -u)" == "0" || "$(id -g)" == "0" ]]; then
  echo "Run the local lab provisioning script as a non-root user." >&2
  exit 1
fi

umask 077
mkdir -p "$OUTPUT_DIR"
chmod 0700 "$OUTPUT_DIR"
mkdir -p "$OUTPUT_DIR/discovery"

make_passphrase() {
  python3 - "$1" <<'PY'
import os, pathlib, secrets, sys
path = pathlib.Path(sys.argv[1])
fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
with os.fdopen(fd, "w", encoding="utf-8") as handle:
    handle.write(secrets.token_urlsafe(48) + chr(10))
PY
}

for i in 1 2 3 4; do
  dir="$OUTPUT_DIR/signer-$i"
  mkdir -m 0700 "$dir"
  pass_file="$dir/key-passphrase"
  make_passphrase "$pass_file"
  passphrase="$(cat "$pass_file")"
  EVECHAIN_KEY_PASSPHRASE="$passphrase" "$NODE_BIN" init-key \
    --node-key "$dir/node-identity.json" \
    --signer-key "$dir/signer-key.json" \
    --signer --operator-id "$LOCAL_OPERATOR_ID" --weight 100 --profile beta \
    > "$dir/init.json"
  chmod 0600 "$dir/node-identity.json" "$dir/signer-key.json" "$dir/init.json" "$pass_file"
  unset passphrase
done

python3 - "$OUTPUT_DIR" "$NETWORK_ID" "$DRAIN_POLICY_FILE" "$ROOT" <<'PY'
import json, os, pathlib, sys, time
out, network_id, policy_file, root = pathlib.Path(sys.argv[1]), sys.argv[2], pathlib.Path(sys.argv[3]), pathlib.Path(sys.argv[4])
signers = []
for index in range(1, 5):
    metadata = json.loads((out / f"signer-{index}" / "init.json").read_text(encoding="utf-8"))
    node = metadata.get("node_metadata") or {}
    signer = metadata.get("signer_metadata") or {}
    if not metadata.get("signer_id") or not metadata.get("node_id") or not node.get("public_key_hex") or not signer.get("public_key_hex"):
        raise SystemExit(f"signer-{index} init metadata is incomplete")
    signers.append({
        "signer_id": metadata["signer_id"],
        "node_id": metadata["node_id"],
        "signer_pubkey_hex": signer["public_key_hex"],
        "weight": 100,
        "active": True,
        "joined_epoch": 1,
    })
for key in ("signer_id", "node_id", "signer_pubkey_hex"):
    if len({item[key] for item in signers}) != 4:
        raise SystemExit(f"local fixture has duplicate {key} values")
policy = json.loads(policy_file.read_text(encoding="utf-8"))
genesis = {
    "network_id": network_id,
    "network_name": "Evechain Beta Local Lab",
    "profile": "BETA",
    "protocol_version": "vector-network/2.0.0",
    "web4_enabled": True,
    "genesis_timestamp_ms": time.time_ns() // 1_000_000,
    "genesis_epoch": 1,
    "initial_signers": signers,
    "allow_bootstrap_atlas": False,
    "drain_policy": policy,
    "consensus_parameters": {
        "quorum_threshold_bps": 6667,
        "consensus_algorithm_version": 1,
        "signer_fault_assumption": "BFT_ONE_THIRD_F",
        "initial_region_auth_ratio_bps": 0,
    },
}
(out / "genesis.json").write_text(json.dumps(genesis, indent=2) + chr(10), encoding="utf-8")
(out / "genesis.json").chmod(0o644)
relative = os.path.relpath(out.resolve(), (root / "deploy").resolve())
if not relative.startswith("."):
    relative = "./" + relative
env = [
    f"EVECHAIN_ID={network_id}",
    "EVECHAIN_PROFILE=BETA",
    "EVECHAIN_NAME=Evechain Beta Local Lab",
    "EVECHAIN_WEB4_ENABLED=true",
    f"EVECHAIN_RUNTIME_UID={os.getuid()}",
    f"EVECHAIN_RUNTIME_GID={os.getgid()}",
    f"EVECHAIN_BETA_LAB_DIR={relative}",
]
(out / "compose.env").write_text(chr(10).join(env) + chr(10), encoding="utf-8")
(out / "compose.env").chmod(0o600)
print(f"Created disposable local Beta-profile fixture: {network_id}")
print("All four signers intentionally share one local operator and host.")
PY

echo "Start only the local lab with:"
echo "docker compose --env-file deploy/labs/local-beta/compose.env -f deploy/docker-compose.beta.yml up --build -d"
