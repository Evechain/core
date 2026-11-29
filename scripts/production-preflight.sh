#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
DIR="${1:-$ROOT/deploy/production}"

if [[ ! -d "$DIR" || -L "$DIR" ]]; then
  echo "Production deployment directory is missing or symlinked: $DIR" >&2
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
        raise SystemExit("PRODUCTION PREFLIGHT FAILED: " + message)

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
require(genesis.get("profile") == "PRODUCTION", "genesis profile must be PRODUCTION")
require(network_id and "devnet" not in network_id.lower() and "testnet" not in network_id.lower(),
        "production network_id must not contain devnet or testnet")
require(env.get("NETWORK_ID") == network_id, "compose.env NETWORK_ID does not match genesis")
require(env.get("NETWORK_PROFILE") == "PRODUCTION", "compose.env NETWORK_PROFILE must be PRODUCTION")
require(env.get("NETWORK_NAME") == genesis.get("network_name"), "compose.env NETWORK_NAME does not match genesis")
require(genesis.get("allow_bootstrap_atlas") is False, "allow_bootstrap_atlas must be false")
params = genesis.get("consensus_parameters") or {}
quorum = params.get("quorum_threshold_bps", 0)
require(isinstance(quorum, int) and quorum >= 6667 and quorum <= 10000,
        "consensus quorum must be between 6667 and 10000 basis points")
require(params.get("validator_fault_assumption") == "BFT_ONE_THIRD_F",
        "genesis must declare the supported BFT_ONE_THIRD_F fault assumption")

drain_policy = genesis.get("drain_policy") or {}
require(drain_policy.get("policy_version", 0) == 1, "production genesis requires drain policy version 1")
for scope in (
    "same_wallet",
    "different_wallets_same_region",
    "different_regions_same_space",
    "different_spaces",
):
    rate = drain_policy.get(scope) or {}
    bps = rate.get("bps")
    require(rate.get("status") == "CONFIGURED_BPS" and isinstance(bps, int) and 0 <= bps <= 10000,
            f"production drain policy scope {scope} must have an explicitly approved CONFIGURED_BPS value")

validators = genesis.get("initial_validators") or []
require(len(validators) == 4, "the supplied production deployment manifests require exactly four initial validators")
require(all(v.get("active") is True for v in validators), "all four initial production validators must be active")
ids = [v.get("validator_id") for v in validators]
nodes = [v.get("node_id") for v in validators]
pubkeys = [v.get("validator_pubkey_hex") for v in validators]
require(len(set(ids)) == len(ids) and all(ids), "validator IDs must be unique and non-empty")
require(len(set(nodes)) == len(nodes) and all(nodes), "validator node identities must be unique and non-empty")
require(len(set(pubkeys)) == len(pubkeys) and all(pubkeys), "validator public keys must be unique and non-empty")
total_weight = sum(v.get("weight", 0) for v in validators if v.get("active") is True)
require(total_weight > 0, "production genesis requires active validator weight")
for v in validators:
    if v.get("active") is True:
        weight = v.get("weight", 0)
        require(isinstance(weight, int) and weight > 0, f"invalid active weight for {v.get('validator_id')}")
        require(weight * 3 <= total_weight,
                f"{v.get('validator_id')} exceeds one-third of active validator weight; distribute voting weight")

for i, validator in enumerate(validators, 1):
    directory = root / f"validator-{i}"
    secure_directory(directory)
    node_key = directory / "node-identity.json"
    validator_key = directory / "validator-key.json"
    passphrase = directory / "key-passphrase"
    metadata_file = directory / "init.json"
    for file_path in (node_key, validator_key, passphrase, metadata_file):
        secure_file(file_path)
    require(passphrase.read_text(encoding="utf-8").strip(), f"empty passphrase for validator-{i}")
    envelopes = {}
    for key_path, expected_role in ((node_key, "node"), (validator_key, "validator")):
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
    vm = metadata.get("validator_metadata") or {}
    require(metadata.get("node_id") == validator.get("node_id"), f"validator-{i} node ID does not match genesis")
    require(node_metadata.get("public_key_hex") == envelopes["node"].get("public_key_hex"),
            f"validator-{i} encrypted node key does not match init metadata")
    require(vm.get("public_key_hex") == envelopes["validator"].get("public_key_hex"),
            f"validator-{i} encrypted validator key does not match init metadata")
    require(envelopes["node"].get("public_key_hex") != envelopes["validator"].get("public_key_hex"),
            f"validator-{i} node and validator keys must be distinct")
    require(vm.get("public_key_hex") == validator.get("validator_pubkey_hex"),
            f"validator-{i} public key does not match genesis")
    require(metadata.get("validator_id") == validator.get("validator_id"),
            f"validator-{i} validator ID does not match genesis")

seed_dirs = sorted(root.glob("bootstrap-seed-*"))
require(seed_dirs, "at least one separately provisioned bootstrap seed is required")
validator_node_ids = set(nodes)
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
require(not (bootstrap_node_ids & validator_node_ids),
        "bootstrap node identities must be distinct from validator node identities")

for key in ("RPC_DOMAIN", "PUBLIC_HOST"):
    host = env.get(key, "")
    require(host and re.fullmatch(r"[A-Za-z0-9.-]+", host) and not host.startswith(".") and not host.endswith(".") and ".." not in host,
            f"compose.env must contain a valid {key} DNS name")
    require(host not in {"localhost", "example.com", "rpc.vectornetwork.example", "bootstrap.vectornetwork.example"},
            f"replace the documentation placeholder in {key} with a real DNS name")

print("Production preflight passed:")
print(f"  network_id={network_id}")
print(f"  initial_validators={len(validators)}")
print(f"  active_weight={total_weight}; quorum={quorum} bps")
print(f"  bootstrap_seeds={len(seed_dirs)}")
print("  encrypted key envelopes and 0600 secret files verified")
print("  shared genesis, network identity and DNS settings are consistent")
print("Note: this preflight does not prove DNS reachability, TLS issuance, independent validator ownership, HSM isolation, backups, or live consensus.")
PY