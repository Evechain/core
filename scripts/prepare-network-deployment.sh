#!/usr/bin/env bash
set -Eeuo pipefail

cat >&2 <<'EOF'
DEPRECATED: this command no longer generates signer keys or a network genesis.

A canonical shared Beta genesis MUST be assembled from operator-signed public
metadata generated separately by at least four independently controlled
operators. Do not put several signers under one machine or administrator.

Beta operator procedure:
  scripts/provision-independent-signer.sh <unique-operator-id> <private-output-dir> 100

After the four operators independently verify each other and send only their
operator-metadata.json files to the assembler:
  scripts/assemble-shared-beta-genesis.sh \
    --network-id <operator-approved-permanent-id> \
    --operator-metadata-dir <public-metadata-dir> \
    --output-dir <new-empty-output-dir>

For a disposable, single-host test fixture only:
  scripts/labs/prepare-local-multisigner-network.sh \
    --drain-policy-file <explicit-policy.json>

The local lab script deliberately produces a BETA-profile test chain whose
network ID is restricted to evechain-beta-local-*. It is not shared Beta.

Live production provisioning is intentionally outside this workflow.
EOF

if [[ "${1:-}" == "--help" || "${1:-}" == "-h" ]]; then
  exit 0
fi
exit 2
