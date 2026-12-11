#!/usr/bin/env bash
set -Eeuo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
NETWORK_ID=""
METADATA_DIR=""
DRAIN_POLICY_FILE=""
OUTPUT_DIR=""
NODE_BIN="${EVECHAIN_NODE_BIN:-$ROOT/target/release/evechain-node}"

usage() {
  cat <<'EOF'
Assemble the canonical shared BETA genesis from independent operator-signed metadata.

Usage:
  scripts/assemble-shared-beta-genesis.sh \
    --network-id <operator-approved-permanent-id> \
    --operator-metadata-dir <directory-of-public-json-records> \
    --drain-policy-file <approved-drain-policy.json> \
    --output-dir <new-empty-directory> [--node-bin <evechain-node>]

The network ID must be agreed by the independent operators. The assembler
validates at least four different operator-signed records and never accepts
private keys or overwrites an existing genesis. Real organisational
independence still requires out-of-band verification.
EOF
}

while (($#)); do
  case "$1" in
    --network-id) NETWORK_ID="${2:?missing network id}"; shift 2 ;;
    --operator-metadata-dir) METADATA_DIR="${2:?missing metadata directory}"; shift 2 ;;
    --drain-policy-file) DRAIN_POLICY_FILE="${2:?missing drain policy file}"; shift 2 ;;
    --output-dir) OUTPUT_DIR="${2:?missing output directory}"; shift 2 ;;
    --node-bin) NODE_BIN="${2:?missing node binary}"; shift 2 ;;
    -h|--help) usage; exit 0 ;;
    *) echo "Unknown option: $1" >&2; usage >&2; exit 2 ;;
  esac
done

if [[ ! "$NETWORK_ID" =~ ^[A-Za-z0-9][A-Za-z0-9._-]{2,127}$ ]]; then
  echo "Pass the permanent Beta network ID agreed by the operators." >&2
  exit 2
fi
if [[ -z "$METADATA_DIR" || ! -d "$METADATA_DIR" || -L "$METADATA_DIR" ]]; then
  echo "--operator-metadata-dir must be a real directory, not a symlink." >&2
  exit 2
fi
if [[ -z "$DRAIN_POLICY_FILE" || ! -f "$DRAIN_POLICY_FILE" || -L "$DRAIN_POLICY_FILE" ]]; then
  echo "--drain-policy-file must point to a regular, explicitly approved JSON policy file." >&2
  exit 2
fi
if [[ -z "$OUTPUT_DIR" ]]; then
  echo "--output-dir is required." >&2
  exit 2
fi
if [[ "$OUTPUT_DIR" != /* ]]; then OUTPUT_DIR="$ROOT/$OUTPUT_DIR"; fi
if [[ -e "$OUTPUT_DIR" && ( ! -d "$OUTPUT_DIR" || -n "$(ls -A "$OUTPUT_DIR" 2>/dev/null)" ) ]]; then
  echo "Output directory must be new or empty; refusing to overwrite a genesis ceremony." >&2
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

python3 - "$DRAIN_POLICY_FILE" <<'PY'
import json, pathlib, sys
path = pathlib.Path(sys.argv[1])
policy = json.loads(path.read_text(encoding="utf-8"))
if policy.get("policy_version") != 1:
    raise SystemExit("drain policy_version must be 1")
for field in (
    "same_wallet",
    "different_wallets_same_region",
    "different_regions_same_space",
    "different_spaces",
):
    item = policy.get(field)
    if not isinstance(item, dict) or item.get("status") != "CONFIGURED_BPS":
        raise SystemExit(f"{field} must explicitly use status CONFIGURED_BPS")
    bps = item.get("bps")
    if isinstance(bps, bool) or not isinstance(bps, int) or not 0 <= bps <= 10000:
        raise SystemExit(f"{field}.bps must be an integer from 0 through 10000")
print("All four approved drain-policy scopes are configured.")
PY

python3 - "$METADATA_DIR" <<'PY'
import json, pathlib, sys
directory = pathlib.Path(sys.argv[1])
records = sorted(directory.glob("*.json"))
if len(records) < 4:
    raise SystemExit("canonical Beta requires at least four operator metadata JSON files")
operators, signers, nodes, peers, keys = set(), set(), set(), set(), set()
for path in records:
    value = json.loads(path.read_text(encoding="utf-8"))
    for field in ("operator_id", "signer_id", "node_id", "peer_id", "operator_signature"):
        if not isinstance(value.get(field), str) or not value[field].strip():
            raise SystemExit(f"{path.name}: missing public field {field}")
    for key in ("operator_id", "signer_id", "node_id", "peer_id"):
        target = {"operator_id": operators, "signer_id": signers, "node_id": nodes, "peer_id": peers}[key]
        if value[key] in target:
            raise SystemExit(f"duplicate {key}: {value[key]}")
        target.add(value[key])
    if value.get("public_metadata_version") != 1 or value.get("weight", 0) < 1:
        raise SystemExit(f"{path.name}: unsupported metadata version or weight")
    node_key = (value.get("node_metadata") or {}).get("public_key_hex")
    signer_key = (value.get("signer_metadata") or {}).get("public_key_hex")
    if not isinstance(node_key, str) or not isinstance(signer_key, str):
        raise SystemExit(f"{path.name}: missing public node or signer key")
    if node_key in keys or signer_key in keys:
        raise SystemExit(f"{path.name}: duplicate public key")
    keys.update((node_key, signer_key))
if len(operators) < 4:
    raise SystemExit("four distinct operator IDs are required")
print(f"Preflight found {len(operators)} distinct signed operator records.")
PY

mkdir -p "$OUTPUT_DIR"
chmod 0750 "$OUTPUT_DIR"
"$NODE_BIN" assemble-genesis --profile BETA --network-id "$NETWORK_ID" \
  --network-name "Evechain Beta" --operator-metadata-dir "$METADATA_DIR" \
  --drain-policy-file "$DRAIN_POLICY_FILE" \
  --output "$OUTPUT_DIR/genesis.json" > "$OUTPUT_DIR/assembly-result.json"
"$NODE_BIN" verify-genesis --genesis-file "$OUTPUT_DIR/genesis.json" > "$OUTPUT_DIR/genesis-verification.json"

python3 - "$OUTPUT_DIR" "$METADATA_DIR" <<'PY'
import hashlib, json, pathlib, sys, time
out, metadata = pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])
genesis = json.loads((out / "genesis.json").read_text(encoding="utf-8"))
assembly = json.loads((out / "assembly-result.json").read_text(encoding="utf-8"))
verification = json.loads((out / "genesis-verification.json").read_text(encoding="utf-8"))
records = {}
for path in sorted(metadata.glob("*.json")):
    value = json.loads(path.read_text(encoding="utf-8"))
    records[value["operator_id"]] = {
        "metadata_file": path.name,
        "sha256": hashlib.sha256(path.read_bytes()).hexdigest(),
        "signer_id": value["signer_id"],
        "node_id": value["node_id"],
        "peer_id": value["peer_id"],
    }
if not verification.get("valid") or assembly.get("genesis_commitment") != verification.get("genesis_commitment"):
    raise SystemExit("independent genesis verification did not match the assembler commitment")
ceremony = {
    "ceremony_version": 1,
    "profile": "BETA",
    "network_id": assembly["network_id"],
    "genesis_commitment": verification["genesis_commitment"],
    "genesis_sha256": hashlib.sha256((out / "genesis.json").read_bytes()).hexdigest(),
    "drain_policy": genesis["drain_policy"],
    "operator_metadata": records,
    "assembled_at_ms": time.time_ns() // 1_000_000,
    "requires_independent_operator_attestation": True,
}
path = out / "genesis-ceremony.json"
if path.exists():
    raise SystemExit("refusing to overwrite genesis-ceremony.json")
path.write_text(json.dumps(ceremony, indent=2) + chr(10), encoding="utf-8")
path.chmod(0o644)
for name in ("assembly-result.json", "genesis-verification.json", "genesis.operators.json", "genesis.json"):
    if not (out / name).is_file():
        raise SystemExit(f"expected assembler artifact is missing: {name}")
print(json.dumps(ceremony, indent=2))
PY

echo "Canonical Beta genesis assembled. Each operator must independently verify the same genesis-commitment and SHA-256 digest before any node starts."
