#!/usr/bin/env bash
set -Eeuo pipefail

usage() {
  cat >&2 <<'EOF'
Provision a non-signing Beta seed/RPC node identity on one operator-controlled host.

Usage:
  scripts/provision-independent-rpc-node.sh <operator-id> <output-directory>

Required environment:
  EVECHAIN_KEY_PASSPHRASE_FILE  Local, mode-0600 passphrase file

Optional:
  EVECHAIN_NODE_BIN             evechain-node executable (defaults to target/release)

This creates a node identity only. No consensus signer key is generated.
The provider is not approved until its real HTTPS URL, node ID and Peer ID
are included in a quorum-signed NetworkManifest v2.
EOF
  exit 2
}

if [[ "$#" -ne 2 ]]; then usage; fi
operator_id="$1"
output_dir="$2"
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
node_bin="${EVECHAIN_NODE_BIN:-$root/target/release/evechain-node}"
passphrase_file="${EVECHAIN_KEY_PASSPHRASE_FILE:-}"

if [[ ! "$operator_id" =~ ^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$ || "$operator_id" == "local-provisioning-lab" ]]; then
  echo "operator-id must be a distinct non-lab identifier." >&2
  exit 2
fi
if [[ -z "$passphrase_file" || ! -f "$passphrase_file" || -L "$passphrase_file" ]]; then
  echo "EVECHAIN_KEY_PASSPHRASE_FILE must point to this operator's local passphrase file." >&2
  exit 2
fi
if [[ -e "$output_dir" || -L "$output_dir" ]]; then
  echo "Refusing to overwrite an existing node identity directory: $output_dir" >&2
  exit 1
fi
if [[ ! -x "$node_bin" ]]; then
  cargo build --manifest-path "$root/Cargo.toml" --release -p evechain-node
fi
if [[ ! -x "$node_bin" ]]; then
  echo "evechain-node executable not found: $node_bin" >&2
  exit 127
fi

umask 077
chmod 0600 "$passphrase_file"
mkdir -m 0700 -p "$output_dir"
node_key="$output_dir/node-identity.json"
public_file="$output_dir/node-public.json"
passphrase="$(cat "$passphrase_file")"
EVECHAIN_KEY_PASSPHRASE="$passphrase" "$node_bin" init-key \
  --node-key "$node_key" --profile beta > "$public_file"
unset passphrase
chmod 0600 "$node_key"
chmod 0644 "$public_file"

python3 - "$public_file" "$operator_id" "$output_dir/provider-public.json" <<'PY'
import json, pathlib, sys
raw_path = pathlib.Path(sys.argv[1])
operator_id = sys.argv[2]
output_path = pathlib.Path(sys.argv[3])
value = json.loads(raw_path.read_text(encoding="utf-8"))
node = value.get("node_metadata") or {}
public_key = node.get("public_key_hex")
node_id = value.get("node_id")
peer_id = value.get("peer_id")
if not all(isinstance(item, str) and item for item in (public_key, node_id, peer_id)):
    raise SystemExit("evechain-node did not return a complete public node identity")
record = {
    "metadata_version": 1,
    "operator_id": operator_id,
    "role": "NON_SIGNING_PUBLIC_NODE",
    "profile": "BETA",
    "node_id": node_id,
    "peer_id": peer_id,
    "node_public_key_hex": public_key,
    "consensus_signer": False,
}
output_path.write_text(json.dumps(record, indent=2) + chr(10), encoding="utf-8")
output_path.chmod(0o644)
print(json.dumps(record, indent=2))
PY

cat <<EOF
Non-signing Beta node identity provisioned.

Node key:       $node_key  [PRIVATE - DO NOT SHARE]
Public record:  $output_dir/provider-public.json
Passphrase:     $passphrase_file  [PRIVATE - DO NOT SHARE]

No signer key was generated. Deploy this node on your own host and obtain
approval by adding its actual HTTPS URL, node ID and Peer ID to a signed
NetworkManifest v2. Only then advertise it as an approved provider.
EOF
