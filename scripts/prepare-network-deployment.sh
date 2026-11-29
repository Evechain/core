#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROFILE="TESTNET"
NETWORK_ID="vector-testnet-1"
OUTPUT_DIR=""
VALIDATORS=4
BOOTSTRAP_SEEDS=""
RPC_DOMAIN=""
PUBLIC_HOST=""
DRAIN_POLICY_FILE=""
NODE_BIN="${VNETWORK_NODE_BIN:-$ROOT/target/release/vnetwork-node}"

usage() {
  cat <<'EOF'
Prepare encrypted node identities and a shared genesis file for a multi-node network.

Usage:
  scripts/prepare-network-deployment.sh [options]

Options:
  --profile TESTNET|PRODUCTION       Network profile (default: TESTNET)
  --network-id ID                    Network ID (default: vector-testnet-1)
  --output-dir PATH                  Output directory (default: deploy/testnet or deploy/production)
  --validators N                     Initial validator count (default: 4; minimum: 4)
  --bootstrap-seeds N                Non-validator bootstrap nodes (default: 0 for TESTNET, 1 for PRODUCTION)
  --rpc-domain HOST                  Required for PRODUCTION (e.g. rpc.example.net)
  --public-host HOST                 Required for PRODUCTION (P2P DNS name)
  --drain-policy-file PATH           Explicit operator-approved policy JSON; required for TESTNET and PRODUCTION
  --node-bin PATH                    Existing vnetwork-node binary
  -h, --help                         Show this help

The output contains encrypted private-key envelopes and passphrase files. Keep the
entire output directory secret, back it up securely, and never commit it.
EOF
}

while (($#)); do
  case "$1" in
    --profile) PROFILE="${2:?missing profile}"; shift 2 ;;
    --network-id) NETWORK_ID="${2:?missing network id}"; shift 2 ;;
    --output-dir) OUTPUT_DIR="${2:?missing output dir}"; shift 2 ;;
    --validators) VALIDATORS="${2:?missing validator count}"; shift 2 ;;
    --bootstrap-seeds) BOOTSTRAP_SEEDS="${2:?missing bootstrap count}"; shift 2 ;;
    --rpc-domain) RPC_DOMAIN="${2:?missing RPC domain}"; shift 2 ;;
    --public-host) PUBLIC_HOST="${2:?missing public host}"; shift 2 ;;
    --drain-policy-file) DRAIN_POLICY_FILE="${2:?missing drain policy file}"; shift 2 ;;
    --node-bin) NODE_BIN="${2:?missing node binary}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

PROFILE="$(printf '%s' "$PROFILE" | tr '[:lower:]' '[:upper:]')"
case "$PROFILE" in
  TESTNET|PRODUCTION) ;;
  *) echo "Only TESTNET and PRODUCTION may be provisioned by this script." >&2; exit 2 ;;
esac

if ! [[ "$NETWORK_ID" =~ ^[A-Za-z0-9][A-Za-z0-9._-]{2,127}$ ]]; then
  echo "Invalid NETWORK_ID; use 3-128 letters, digits, dots, underscores or hyphens." >&2
  exit 2
fi
if ! [[ "$VALIDATORS" =~ ^[0-9]+$ ]] || ((VALIDATORS != 4)); then
  echo "The supplied Compose and Kubernetes deployment manifests currently require exactly four validators." >&2
  exit 2
fi
if [[ -z "$BOOTSTRAP_SEEDS" ]]; then
  if [[ "$PROFILE" == "PRODUCTION" ]]; then BOOTSTRAP_SEEDS=1; else BOOTSTRAP_SEEDS=0; fi
fi
if ! [[ "$BOOTSTRAP_SEEDS" =~ ^[0-9]+$ ]] || ((BOOTSTRAP_SEEDS > 8)); then
  echo "Bootstrap seed count must be between 0 and 8." >&2
  exit 2
fi

if [[ -z "$DRAIN_POLICY_FILE" ]]; then
  echo "$PROFILE provisioning requires --drain-policy-file; transfer drain rates must be explicitly configured." >&2
  exit 2
fi

if [[ "$PROFILE" == "PRODUCTION" ]]; then
  for host in "$RPC_DOMAIN" "$PUBLIC_HOST"; do
    if [[ -z "$host" || "$host" == *"://"* || "$host" == */* || "$host" == *" "* ]]; then
      echo "PRODUCTION requires --rpc-domain and --public-host DNS names without schemes or paths." >&2
      exit 2
    fi
    if ! [[ "$host" =~ ^[A-Za-z0-9.-]+$ ]] || [[ "$host" == .* || "$host" == *. || "$host" == *..* ]]; then
      echo "Invalid DNS name: $host" >&2
      exit 2
    fi
  done
fi
if [[ "$DRAIN_POLICY_FILE" != /* ]]; then DRAIN_POLICY_FILE="$ROOT/$DRAIN_POLICY_FILE"; fi
if [[ ! -f "$DRAIN_POLICY_FILE" || -L "$DRAIN_POLICY_FILE" ]]; then
  echo "Drain policy file is missing or symlinked: $DRAIN_POLICY_FILE" >&2
  exit 2
fi
python3 - "$DRAIN_POLICY_FILE" <<'PY'
import json, pathlib, sys
policy = json.loads(pathlib.Path(sys.argv[1]).read_text(encoding="utf-8"))
if policy.get("policy_version") != 1:
    raise SystemExit("drain policy must declare policy_version=1")
for scope in (
    "same_wallet",
    "different_wallets_same_region",
    "different_regions_same_space",
    "different_spaces",
):
    rate = policy.get(scope) or {}
    bps = rate.get("bps")
    if rate.get("status") != "CONFIGURED_BPS" or not isinstance(bps, int) or not 0 <= bps <= 10000:
        raise SystemExit(f"drain policy {scope} must be explicitly CONFIGURED_BPS with integer bps 0..10000")
PY

if [[ -z "$OUTPUT_DIR" ]]; then
  if [[ "$PROFILE" == "PRODUCTION" ]]; then
    OUTPUT_DIR="$ROOT/deploy/production"
  else
    OUTPUT_DIR="$ROOT/deploy/testnet"
  fi
fi
if [[ "$OUTPUT_DIR" != /* ]]; then OUTPUT_DIR="$ROOT/$OUTPUT_DIR"; fi
if [[ -L "$OUTPUT_DIR" || "$OUTPUT_DIR" == *"/../"* || "$OUTPUT_DIR" == "$ROOT" || "$OUTPUT_DIR" == "/" ]]; then
  echo "Refusing unsafe output directory: $OUTPUT_DIR" >&2
  exit 1
fi

if [[ -e "$OUTPUT_DIR/genesis.json" || -e "$OUTPUT_DIR/validator-1" || -e "$OUTPUT_DIR/bootstrap-seed-1" ]]; then
  echo "Refusing to overwrite existing network identity material in $OUTPUT_DIR." >&2
  echo "Back up the directory and choose a new output directory; never regenerate keys over an existing genesis." >&2
  exit 1
fi

if [[ ! -x "$NODE_BIN" ]]; then
  echo "Building vnetwork-node release binary..."
  cargo build --manifest-path "$ROOT/Cargo.toml" --release -p vnetwork-node
fi
if [[ ! -x "$NODE_BIN" ]]; then
  echo "vnetwork-node binary not found or not executable: $NODE_BIN" >&2
  exit 1
fi

umask 077
mkdir -p "$OUTPUT_DIR"
chmod 0700 "$OUTPUT_DIR"

make_passphrase() {
  local path="$1"
  python3 - "$path" <<'PY'
import os, pathlib, secrets, sys
path = pathlib.Path(sys.argv[1])
path.parent.mkdir(parents=True, exist_ok=True)
fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
with os.fdopen(fd, "w", encoding="utf-8") as f:
    f.write(secrets.token_urlsafe(48) + "\n")
PY
}

echo "Creating $VALIDATORS encrypted validator identities..."
for i in $(seq 1 "$VALIDATORS"); do
  dir="$OUTPUT_DIR/validator-$i"
  mkdir -m 0700 "$dir"
  pass_file="$dir/key-passphrase"
  make_passphrase "$pass_file"
  passphrase="$(cat "$pass_file")"
  NETWORK_KEY_PASSPHRASE="$passphrase" "$NODE_BIN" init-key \
    --node-key "$dir/node-identity.json" \
    --validator-key "$dir/validator-key.json" \
    --validator \
    --profile "$(printf '%s' "$PROFILE" | tr '[:upper:]' '[:lower:]')" \
    > "$dir/init.json"
  chmod 0600 "$dir/node-identity.json" "$dir/validator-key.json" "$pass_file" "$dir/init.json"
  unset passphrase
done

echo "Creating $BOOTSTRAP_SEEDS encrypted bootstrap identities..."
for i in $(seq 1 "$BOOTSTRAP_SEEDS"); do
  dir="$OUTPUT_DIR/bootstrap-seed-$i"
  mkdir -m 0700 "$dir"
  pass_file="$dir/key-passphrase"
  make_passphrase "$pass_file"
  passphrase="$(cat "$pass_file")"
  NETWORK_KEY_PASSPHRASE="$passphrase" "$NODE_BIN" init-key \
    --node-key "$dir/node-identity.json" \
    --profile "$(printf '%s' "$PROFILE" | tr '[:upper:]' '[:lower:]')" \
    > "$dir/init.json"
  chmod 0600 "$dir/node-identity.json" "$pass_file" "$dir/init.json"
  unset passphrase
done

python3 - "$OUTPUT_DIR" "$NETWORK_ID" "$PROFILE" "$VALIDATORS" "$BOOTSTRAP_SEEDS" "$RPC_DOMAIN" "$PUBLIC_HOST" "$DRAIN_POLICY_FILE" <<'PY'
import json, pathlib, sys, time
out = pathlib.Path(sys.argv[1])
network_id, profile = sys.argv[2:4]
validator_count, seed_count = int(sys.argv[4]), int(sys.argv[5])
rpc_domain, public_host, drain_policy_path = sys.argv[6:9]
validators = []
for i in range(1, validator_count + 1):
    metadata = json.loads((out / f"validator-{i}" / "init.json").read_text())
    vm = metadata.get("validator_metadata")
    nm = metadata.get("node_metadata")
    if not vm or not nm:
        raise SystemExit(f"validator-{i} did not return both node and validator public metadata")
    validators.append({
        "validator_id": metadata["validator_id"],
        "node_id": metadata["node_id"],
        "validator_pubkey_hex": vm["public_key_hex"],
        "weight": 100,
        "active": True,
        "joined_epoch": 1,
    })
if len({v["node_id"] for v in validators}) != len(validators):
    raise SystemExit("generated validator node identities are not unique")
if len({v["validator_pubkey_hex"] for v in validators}) != len(validators):
    raise SystemExit("generated validator public keys are not unique")

genesis = {
    "network_id": network_id,
    "network_name": "Vector Network " + ("Production" if profile == "PRODUCTION" else "Testnet"),
    "profile": profile,
    "protocol_version": "vector-network/1.0.0",
    "genesis_timestamp_ms": time.time_ns() // 1_000_000,
    "genesis_epoch": 1,
    "initial_validators": validators,
    "allow_bootstrap_atlas": False,
    "consensus_parameters": {
        "quorum_threshold_bps": 6667,
        "consensus_algorithm_version": 1,
        "validator_fault_assumption": "BFT_ONE_THIRD_F",
        "initial_region_auth_ratio_bps": 0,
    },
}
if drain_policy_path:
    genesis["drain_policy"] = json.loads(pathlib.Path(drain_policy_path).read_text(encoding="utf-8"))
(out / "genesis.json").write_text(json.dumps(genesis, indent=2) + "\n", encoding="utf-8")
(out / "genesis.json").chmod(0o644)

env = [
    f"NETWORK_ID={network_id}",
    f"NETWORK_PROFILE={profile}",
]
if rpc_domain:
    env.append(f"RPC_DOMAIN={rpc_domain}")
if public_host:
    env.append(f"PUBLIC_HOST={public_host}")
(out / "compose.env").write_text("\n".join(env) + "\n", encoding="utf-8")
(out / "compose.env").chmod(0o600)
print(f"Generated shared {profile} genesis for {len(validators)} validators and {seed_count} bootstrap seeds.")
print("Validator private keys and passphrases remain in the protected output directory.")
PY

echo "Provisioning complete. Genesis: $OUTPUT_DIR/genesis.json"
echo "Compose environment: $OUTPUT_DIR/compose.env"
if [[ "$PROFILE" == "PRODUCTION" ]]; then
  echo "Next: run scripts/production-preflight.sh '$OUTPUT_DIR' before deploying."
fi
