#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
PROFILE="BETA"
NETWORK_ID="vector-beta-1"
OUTPUT_DIR=""
SIGNERS=4
BOOTSTRAP_SEEDS=""
RPC_DOMAIN=""
PUBLIC_HOST=""
DRAIN_POLICY_FILE=""
WEB4_ENABLED="false"
NODE_BIN="${VNETWORK_NODE_BIN:-$ROOT/target/release/vnetwork-node}"

usage() {
  cat <<'EOF'
Prepare encrypted node identities and a shared genesis file for a multi-node network.

Usage:
  scripts/prepare-network-deployment.sh [options]

Options:
  --profile BETA|LIVE       Network profile (default: BETA)
  --network-id ID                    Network ID (default: vector-beta-1)
  --output-dir PATH                  Output directory (default: deploy/beta or deploy/live)
  --signers N                     Initial signer count (default: 4; minimum: 4)
  --bootstrap-seeds N                Non-signer bootstrap nodes (default: 0 for BETA, 1 for LIVE)
  --rpc-domain HOST                  Required for LIVE (e.g. rpc.example.net)
  --public-host HOST                 Required for LIVE (P2P DNS name)
  --drain-policy-file PATH           Explicit operator-approved policy JSON; required for BETA and LIVE
  --web4-enabled true|false           Commit Web4 feature activation into genesis (default: false)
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
    --signers) SIGNERS="${2:?missing signer count}"; shift 2 ;;
    --bootstrap-seeds) BOOTSTRAP_SEEDS="${2:?missing bootstrap count}"; shift 2 ;;
    --rpc-domain) RPC_DOMAIN="${2:?missing RPC domain}"; shift 2 ;;
    --public-host) PUBLIC_HOST="${2:?missing public host}"; shift 2 ;;
    --drain-policy-file) DRAIN_POLICY_FILE="${2:?missing drain policy file}"; shift 2 ;;
    --web4-enabled) WEB4_ENABLED="${2:?missing Web4 enabled value}"; shift 2 ;;
    --node-bin) NODE_BIN="${2:?missing node binary}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

PROFILE="$(printf '%s' "$PROFILE" | tr '[:lower:]' '[:upper:]')"
WEB4_ENABLED="$(printf '%s' "$WEB4_ENABLED" | tr '[:upper:]' '[:lower:]')"
case "$WEB4_ENABLED" in
  true|false) ;;
  *) echo "--web4-enabled must be true or false." >&2; exit 2 ;;
esac
case "$PROFILE" in
  BETA|LIVE) ;;
  *) echo "Only BETA and LIVE may be provisioned by this script." >&2; exit 2 ;;
esac

if ! [[ "$NETWORK_ID" =~ ^[A-Za-z0-9][A-Za-z0-9._-]{2,127}$ ]]; then
  echo "Invalid NETWORK_ID; use 3-128 letters, digits, dots, underscores or hyphens." >&2
  exit 2
fi
if ! [[ "$SIGNERS" =~ ^[0-9]+$ ]] || ((SIGNERS != 4)); then
  echo "The supplied Compose and Kubernetes deployment manifests currently require exactly four signers." >&2
  exit 2
fi
if [[ -z "$BOOTSTRAP_SEEDS" ]]; then
  if [[ "$PROFILE" == "LIVE" ]]; then BOOTSTRAP_SEEDS=1; else BOOTSTRAP_SEEDS=0; fi
fi
if ! [[ "$BOOTSTRAP_SEEDS" =~ ^[0-9]+$ ]] || ((BOOTSTRAP_SEEDS > 8)); then
  echo "Bootstrap seed count must be between 0 and 8." >&2
  exit 2
fi

if [[ -z "$DRAIN_POLICY_FILE" ]]; then
  echo "$PROFILE provisioning requires --drain-policy-file; transfer drain rates must be explicitly configured." >&2
  exit 2
fi

if [[ "$PROFILE" == "LIVE" ]]; then
  for host in "$RPC_DOMAIN" "$PUBLIC_HOST"; do
    if [[ -z "$host" || "$host" == *"://"* || "$host" == */* || "$host" == *" "* ]]; then
      echo "LIVE requires --rpc-domain and --public-host DNS names without schemes or paths." >&2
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
  if [[ "$PROFILE" == "LIVE" ]]; then
    OUTPUT_DIR="$ROOT/deploy/live"
  else
    OUTPUT_DIR="$ROOT/deploy/beta"
  fi
fi
if [[ "$OUTPUT_DIR" != /* ]]; then OUTPUT_DIR="$ROOT/$OUTPUT_DIR"; fi
OUTPUT_DIR="$(python3 - "$OUTPUT_DIR" "$ROOT" <<'PY'
import pathlib, sys
raw, root = sys.argv[1:3]
path = pathlib.Path(raw)
if ".." in path.parts:
    raise SystemExit("Refusing output paths containing '..' segments.")
root_path = pathlib.Path(root).resolve()
if path.is_symlink():
    raise SystemExit("Refusing a symlinked output directory.")
parent = path.parent.resolve(strict=True)
resolved = parent / path.name
if resolved in {pathlib.Path("/"), root_path, root_path / ".git"}:
    raise SystemExit(f"Refusing dangerous deployment output directory: {resolved}")
if root_path == resolved or root_path.is_relative_to(resolved):
    raise SystemExit(f"Refusing an output directory that contains the repository: {resolved}")
home = pathlib.Path.home().resolve()
if resolved == home:
    raise SystemExit("Refusing to use the home directory as deployment output.")
print(resolved)
PY
)" || {
  echo "Refusing unsafe output directory." >&2
  exit 1
}

if [[ -e "$OUTPUT_DIR" && ( ! -d "$OUTPUT_DIR" || -n "$(ls -A "$OUTPUT_DIR" 2>/dev/null)" ) ]]; then
  echo "Refusing to overwrite a non-empty or non-directory output path: $OUTPUT_DIR." >&2
  echo "Choose a fresh output directory; never regenerate keys over existing identity material." >&2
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

echo "Creating $SIGNERS encrypted signer identities..."
for i in $(seq 1 "$SIGNERS"); do
  dir="$OUTPUT_DIR/signer-$i"
  mkdir -m 0700 "$dir"
  pass_file="$dir/key-passphrase"
  make_passphrase "$pass_file"
  passphrase="$(cat "$pass_file")"
  NETWORK_KEY_PASSPHRASE="$passphrase" "$NODE_BIN" init-key \
    --node-key "$dir/node-identity.json" \
    --signer-key "$dir/signer-key.json" \
    --signer \
    --profile "$(printf '%s' "$PROFILE" | tr '[:upper:]' '[:lower:]')" \
    > "$dir/init.json"
  chmod 0600 "$dir/node-identity.json" "$dir/signer-key.json" "$pass_file" "$dir/init.json"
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

python3 - "$OUTPUT_DIR" "$NETWORK_ID" "$PROFILE" "$SIGNERS" "$BOOTSTRAP_SEEDS" "$RPC_DOMAIN" "$PUBLIC_HOST" "$DRAIN_POLICY_FILE" "$WEB4_ENABLED" <<'PY'
import json, os, pathlib, sys, time
out = pathlib.Path(sys.argv[1])
network_id, profile = sys.argv[2:4]
signer_count, seed_count = int(sys.argv[4]), int(sys.argv[5])
rpc_domain, public_host, drain_policy_path, web4_enabled_raw = sys.argv[6:10]
web4_enabled = web4_enabled_raw.lower() == "true"
signers = []
for i in range(1, signer_count + 1):
    metadata = json.loads((out / f"signer-{i}" / "init.json").read_text())
    vm = metadata.get("signer_metadata")
    nm = metadata.get("node_metadata")
    if not vm or not nm:
        raise SystemExit(f"signer-{i} did not return both node and signer public metadata")
    signers.append({
        "signer_id": metadata["signer_id"],
        "node_id": metadata["node_id"],
        "signer_pubkey_hex": vm["public_key_hex"],
        "weight": 100,
        "active": True,
        "joined_epoch": 1,
    })
if len({v["node_id"] for v in signers}) != len(signers):
    raise SystemExit("generated signer node identities are not unique")
if len({v["signer_pubkey_hex"] for v in signers}) != len(signers):
    raise SystemExit("generated signer public keys are not unique")

genesis = {
    "network_id": network_id,
    "network_name": "Vector Network " + ("Live" if profile == "LIVE" else "Beta"),
    "profile": profile,
    "protocol_version": "vector-network/2.0.0",
    "genesis_timestamp_ms": time.time_ns() // 1_000_000,
    "genesis_epoch": 1,
    "initial_signers": signers,
    "allow_bootstrap_atlas": False,
    "consensus_parameters": {
        "quorum_threshold_bps": 6667,
        "consensus_algorithm_version": 1,
        "signer_fault_assumption": "BFT_ONE_THIRD_F",
        "initial_region_auth_ratio_bps": 0,
    },
}
if web4_enabled:
    genesis["web4_enabled"] = True
if drain_policy_path:
    genesis["drain_policy"] = json.loads(pathlib.Path(drain_policy_path).read_text(encoding="utf-8"))
(out / "genesis.json").write_text(json.dumps(genesis, indent=2) + "\n", encoding="utf-8")
(out / "genesis.json").chmod(0o644)

runtime_uid = int(os.environ.get("VNETWORK_RUNTIME_UID", os.getuid()))
runtime_gid = int(os.environ.get("VNETWORK_RUNTIME_GID", os.getgid()))
if runtime_uid == 0 or runtime_gid == 0:
    raise SystemExit(
        "Docker Compose runtime identity must be non-root; run provisioning as an unprivileged operator "
        "or set VNETWORK_RUNTIME_UID/GID to a dedicated non-root account."
    )

env = [
    f"NETWORK_ID={network_id}",
    f"NETWORK_PROFILE={profile}",
    f"NETWORK_NAME={genesis['network_name']}",
    f"NETWORK_WEB4_ENABLED={str(web4_enabled).lower()}",
    # Compose builds the non-root node image with the operator's UID/GID so
    # mode-0600 bind-mounted passphrase files and the named data volumes work
    # without running the node process as root. Kubernetes uses the default 10001.
    f"VNETWORK_RUNTIME_UID={runtime_uid}",
    f"VNETWORK_RUNTIME_GID={runtime_gid}",
]
if rpc_domain:
    env.append(f"RPC_DOMAIN={rpc_domain}")
if public_host:
    env.append(f"PUBLIC_HOST={public_host}")
(out / "compose.env").write_text("\n".join(env) + "\n", encoding="utf-8")
(out / "compose.env").chmod(0o600)
print(f"Generated shared {profile} genesis for {len(signers)} signers and {seed_count} bootstrap seeds (web4_enabled={web4_enabled}).")
print("Signer private keys and passphrases remain in the protected output directory.")
PY

echo "Provisioning complete. Genesis: $OUTPUT_DIR/genesis.json"
echo "Compose environment: $OUTPUT_DIR/compose.env"
if [[ "$PROFILE" == "LIVE" ]]; then
  echo "Next: run scripts/live-preflight.sh '$OUTPUT_DIR' before deploying."
fi
