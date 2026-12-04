#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIR="${1:-$ROOT/deploy/live}"

if [[ ! -d "$DIR" || -L "$DIR" ]]; then
  echo "Live deployment directory is missing or symlinked: $DIR" >&2
  exit 1
fi
if [[ ! -f "$DIR/genesis.json" || ! -f "$DIR/compose.env" ]]; then
  echo "Expected genesis.json and compose.env in $DIR. Run prepare-network-deployment.sh first." >&2
  exit 1
fi

python3 - "$DIR" <<'PY'
import json, os, pathlib, re, stat, sys

def require(condition, message):
    if not condition:
        raise SystemExit("LIVE PREFLIGHT FAILED: " + message)

def secure_file(path, required=True):
    require(path.is_file() and not path.is_symlink(), f"missing regular file: {path.name}")
    mode = stat.S_IMODE(path.stat().st_mode)
    require(mode & 0o077 == 0, f"{path.name} is accessible by group/others (mode {mode:04o}); require 0600 or stricter")
    if required:
        require(path.stat().st_size > 0, f"{path.name} is empty")

def secure_directory(path):
    require(path.is_dir() and not path.is_symlink(), f"missing real directory: {path.name}")
    mode = stat.S_IMODE(path.stat().st_mode)
    require(mode & 0o077 == 0, f"{path.name} directory is accessible by group/others (mode {mode:04o}); require 0700 or stricter")

root = pathlib.Path(sys.argv[1]).resolve()
secure_directory(root)
secure_file(root / "compose.env")
genesis_path = root / "genesis.json"
require(genesis_path.is_file() and not genesis_path.is_symlink(), "genesis.json must be a regular file")
genesis = json.loads(genesis_path.read_text(encoding="utf-8"))
env = {}
for line in (root / "compose.env").read_text(encoding="utf-8").splitlines():
    if line and not line.lstrip().startswith("#") and "=" in line:
        key, value = line.split("=", 1)
        env[key] = value

network_id = genesis.get("network_id", "")
require(genesis.get("profile") == "LIVE", "genesis profile must be LIVE")
require(network_id and "sandbox" not in network_id.lower() and "beta" not in network_id.lower(),
        "live network_id must not contain sandbox or beta")
require(env.get("EVECHAIN_ID") == network_id, "compose.env EVECHAIN_ID does not match genesis")
require(env.get("EVECHAIN_PROFILE") == "LIVE", "compose.env EVECHAIN_PROFILE must be LIVE")
require(env.get("EVECHAIN_NAME") == genesis.get("network_name"), "compose.env EVECHAIN_NAME does not match genesis")
require(genesis.get("allow_bootstrap_atlas") is False, "allow_bootstrap_atlas must be false")
params = genesis.get("consensus_parameters") or {}
quorum = params.get("quorum_threshold_bps", 0)
require(isinstance(quorum, int) and quorum >= 6667 and quorum <= 10000,
        "consensus quorum must be between 6667 and 10000 basis points")
require(params.get("signer_fault_assumption") == "BFT_ONE_THIRD_F",
        "genesis must declare the supported BFT_ONE_THIRD_F fault assumption")

drain_policy = genesis.get("drain_policy") or {}
require(drain_policy.get("policy_version", 0) == 1, "live genesis requires drain policy version 1")
for scope in (
    "same_wallet",
    "different_wallets_same_region",
    "different_regions_same_space",
    "different_spaces",
):
    rate = drain_policy.get(scope) or {}
    bps = rate.get("bps")
    require(rate.get("status") == "CONFIGURED_BPS" and isinstance(bps, int) and 0 <= bps <= 10000,
            f"live drain policy scope {scope} must have an explicitly approved CONFIGURED_BPS value")

signers = genesis.get("initial_signers") or []
require(len(signers) == 4, "the supplied live deployment manifests require exactly four initial signers")
require(all(v.get("active") is True for v in signers), "all four initial live signers must be active")
ids = [v.get("signer_id") for v in signers]
nodes = [v.get("node_id") for v in signers]
pubkeys = [v.get("signer_pubkey_hex") for v in signers]
require(len(set(ids)) == len(ids) and all(ids), "signer IDs must be unique and non-empty")
require(len(set(nodes)) == len(nodes) and all(nodes), "signer node identities must be unique and non-empty")
require(len(set(pubkeys)) == len(pubkeys) and all(pubkeys), "signer public keys must be unique and non-empty")
total_weight = sum(v.get("weight", 0) for v in signers if v.get("active") is True)
require(total_weight > 0, "live genesis requires active signer weight")
for v in signers:
    if v.get("active") is True:
        weight = v.get("weight", 0)
        require(isinstance(weight, int) and weight > 0, f"invalid active weight for {v.get('signer_id')}")
        require(weight * 3 <= total_weight,
                f"{v.get('signer_id')} exceeds one-third of active signer weight; distribute supporting weight")

for i, signer in enumerate(signers, 1):
    directory = root / f"signer-{i}"
    secure_directory(directory)
    node_key = directory / "node-identity.json"
    signer_key = directory / "signer-key.json"
    passphrase = directory / "key-passphrase"
    metadata_file = directory / "init.json"
    for file_path in (node_key, signer_key, passphrase, metadata_file):
        secure_file(file_path)
    require(passphrase.read_text(encoding="utf-8").strip(), f"empty passphrase for signer-{i}")
    envelopes = {}
    for key_path, expected_role in ((node_key, "node"), (signer_key, "signer")):
        envelope = json.loads(key_path.read_text(encoding="utf-8"))
        require(envelope.get("cipher") == "AES-256-GCM" and envelope.get("kdf") == "Argon2id",
                f"{key_path.name} is not an Argon2id/AES-256-GCM encrypted key envelope")
        require(envelope.get("key_role") == expected_role,
                f"{key_path.name} has an unexpected key role")
        require(bool(envelope.get("ciphertext_hex")) and bool(envelope.get("salt_hex")) and bool(envelope.get("nonce_hex")),
                f"{key_path.name} is missing encrypted key material")
        require("private_key_hex" not in envelope, f"plaintext private key found in {key_path.name}")
        envelopes[expected_role] = envelope
    metadata = json.loads(metadata_file.read_text(encoding="utf-8"))
    node_metadata = metadata.get("node_metadata") or {}
    vm = metadata.get("signer_metadata") or {}
    require(metadata.get("node_id") == signer.get("node_id"), f"signer-{i} node ID does not match genesis")
    require(node_metadata.get("public_key_hex") == envelopes["node"].get("public_key_hex"),
            f"signer-{i} encrypted node key does not match init metadata")
    require(vm.get("public_key_hex") == envelopes["signer"].get("public_key_hex"),
            f"signer-{i} encrypted signer key does not match init metadata")
    require(envelopes["node"].get("public_key_hex") != envelopes["signer"].get("public_key_hex"),
            f"signer-{i} node and signer keys must be distinct")
    require(vm.get("public_key_hex") == signer.get("signer_pubkey_hex"),
            f"signer-{i} public key does not match genesis")
    require(metadata.get("signer_id") == signer.get("signer_id"),
            f"signer-{i} signer ID does not match genesis")

seed_dirs = sorted(root.glob("bootstrap-seed-*"))
require(seed_dirs, "at least one separately provisioned bootstrap seed is required")
signer_node_ids = set(nodes)
bootstrap_node_ids = set()
for seed in seed_dirs:
    secure_directory(seed)
    secure_file(seed / "node-identity.json")
    secure_file(seed / "key-passphrase")
    secure_file(seed / "init.json")
    require((seed / "key-passphrase").read_text(encoding="utf-8").strip(),
            f"{seed.name} passphrase is empty")
    metadata = json.loads((seed / "init.json").read_text(encoding="utf-8"))
    require(bool(metadata.get("peer_id")) and bool(metadata.get("node_id")),
            f"{seed.name} has incomplete public node metadata")
    envelope = json.loads((seed / "node-identity.json").read_text(encoding="utf-8"))
    require(envelope.get("cipher") == "AES-256-GCM" and envelope.get("kdf") == "Argon2id",
            f"{seed.name} node identity is not encrypted")
    require(envelope.get("key_role") == "node", f"{seed.name} key has an unexpected role")
    require(bool(envelope.get("ciphertext_hex")) and bool(envelope.get("salt_hex")) and bool(envelope.get("nonce_hex")),
            f"{seed.name} encrypted key is missing cipher material")
    require("private_key_hex" not in envelope, f"plaintext private key found in {seed.name}")
    require(envelope.get("public_key_hex") == (metadata.get("node_metadata") or {}).get("public_key_hex"),
            f"{seed.name} encrypted key does not match public identity metadata")
    bootstrap_node_ids.add(metadata["node_id"])
require(len(bootstrap_node_ids) == len(seed_dirs), "bootstrap node identities must be unique")
require(not (bootstrap_node_ids & signer_node_ids),
        "bootstrap node identities must be distinct from signer node identities")

for key in ("RPC_DOMAIN", "PUBLIC_HOST"):
    host = env.get(key, "")
    require(host and re.fullmatch(r"[A-Za-z0-9.-]+", host) and not host.startswith(".") and not host.endswith(".") and ".." not in host,
            f"compose.env must contain a valid {key} DNS name")
    require(host not in {"localhost", "example.com", "rpc.vectornetwork.example", "bootstrap.vectornetwork.example"},
            f"replace the documentation placeholder in {key} with a real DNS name")

print("Live preflight passed:")
print(f"  network_id={network_id}")
print(f"  initial_signers={len(signers)}")
print(f"  active_weight={total_weight}; quorum={quorum} bps")
print(f"  bootstrap_seeds={len(seed_dirs)}")
print("  encrypted key envelopes and 0600 secret files verified")
print("  shared genesis, network identity and DNS settings are consistent")
print("Note: this preflight does not prove DNS reachability, TLS issuance, independent signer ownership, HSM isolation, backups, or live consensus.")
PY