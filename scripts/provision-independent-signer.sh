#!/usr/bin/env bash
set -Eeuo pipefail

usage() {
  cat >&2 <<'EOF'
Usage:
  scripts/provision-independent-signer.sh <operator-id> <output-directory> [weight]

Required environment:
  EVECHAIN_KEY_PASSPHRASE_FILE  Path to this operator's private passphrase file

Optional environment:
  EVECHAIN_NODE_BIN             Node executable (default: evechain-node)
  EVECHAIN_PROFILE              BETA only (default: BETA)

The only file to send to the genesis assembler is operator-metadata.json.
Never send node-identity.json, signer-key.json, or the passphrase file.
EOF
  exit 2
}

if [[ "$#" -lt 2 || "$#" -gt 3 ]]; then usage; fi
operator_id="$1"
output_dir="$2"
weight=100
if [[ "$#" -eq 3 ]]; then weight="$3"; fi
node_bin="$(printenv EVECHAIN_NODE_BIN || printf '%s' 'evechain-node')"
profile="$(printenv EVECHAIN_PROFILE || printf '%s' 'BETA')"
passphrase_file="$(printenv EVECHAIN_KEY_PASSPHRASE_FILE || true)"

if [[ ! "$operator_id" =~ ^[A-Za-z0-9][A-Za-z0-9._-]{0,127}$ ]]; then
  echo "operator-id must be 1-128 alphanumeric, dot, underscore or hyphen characters" >&2
  exit 2
fi
if [[ ! "$weight" =~ ^[1-9][0-9]*$ ]]; then
  echo "weight must be a positive integer" >&2
  exit 2
fi
profile="$(printf '%s' "$profile" | tr '[:lower:]' '[:upper:]')"
case "$profile" in
  BETA) ;;
  *) echo "This independent-operator workflow is Beta-only; Live production onboarding is out of scope." >&2; exit 2 ;;
esac
if [[ "$operator_id" == "local-provisioning-lab" ]]; then
  echo "The local lab operator ID cannot be used for shared Beta signer onboarding." >&2
  exit 2
fi
if [[ -z "$passphrase_file" || ! -f "$passphrase_file" || -L "$passphrase_file" ]]; then
  echo "Set EVECHAIN_KEY_PASSPHRASE_FILE to an existing passphrase file" >&2
  exit 2
fi
if ! command -v "$node_bin" >/dev/null 2>&1; then
  echo "Node executable not found: $node_bin" >&2
  exit 127
fi

umask 077
chmod 0600 "$passphrase_file"
if [[ -e "$output_dir" || -L "$output_dir" ]]; then
  echo "Output directory already exists; refusing to overwrite key material: $output_dir" >&2
  exit 1
fi
mkdir -m 0700 -p "$output_dir"

node_key="$output_dir/node-identity.json"
signer_key="$output_dir/signer-key.json"
metadata_file="$output_dir/operator-metadata.json"

"$node_bin" --key-passphrase-file "$passphrase_file" init-key \
  --node-key "$node_key" \
  --signer-key "$signer_key" \
  --signer \
  --operator-id "$operator_id" \
  --weight "$weight" \
  --profile "$(printf '%s' "$profile" | tr '[:upper:]' '[:lower:]')" > "$metadata_file"

chmod 0600 "$node_key" "$signer_key"
chmod 0644 "$metadata_file"

python3 - "$metadata_file" "$operator_id" "$weight" <<'PY'
import json
import sys

path, expected_operator, expected_weight = sys.argv[1:]
with open(path, "r", encoding="utf-8") as handle:
    metadata = json.load(handle)

valid = (
    metadata.get("public_metadata_version") == 1
    and metadata.get("operator_id") == expected_operator
    and metadata.get("weight") == int(expected_weight)
    and isinstance(metadata.get("operator_signature"), str)
    and len(metadata["operator_signature"]) == 128
    and isinstance(metadata.get("node_id"), str)
    and isinstance(metadata.get("peer_id"), str)
    and isinstance(metadata.get("signer_id"), str)
    and isinstance(metadata.get("node_metadata"), dict)
    and isinstance(metadata.get("signer_metadata"), dict)
)
if not valid:
    raise SystemExit("evechain-node returned incomplete operator-signed public metadata")
PY

cat <<EOF
Operator identity provisioned locally.

Profile:       $profile
Operator ID:   $operator_id
Voting weight: $weight
Metadata:      $metadata_file
Node key:      $node_key  [PRIVATE - DO NOT SHARE]
Signer key:    $signer_key  [PRIVATE - DO NOT SHARE]
Passphrase:    $passphrase_file  [PRIVATE - DO NOT SHARE]

Send only operator-metadata.json to the genesis assembler.
Verify that your organisation independently controls this signer and its infrastructure.
EOF
