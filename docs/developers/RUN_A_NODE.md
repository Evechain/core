# Run a Vector Network Node

This procedure covers joining a network whose operators have already provisioned its genesis, protocol version and peer topology. It does not authorize a new signer or create a replacement network.

## Understand the identities first

| Identity | Purpose | Created or authorized by |
| --- | --- | --- |
| Node | Identifies the network process to peers | Node operator |
| Participant | Represents an enrolled network participant | Challenge-response enrollment |
| Wallet key | Authorizes operations under a wallet's policy | Wallet authority |
| Agent | Identifies a machine actor within Web4 | Agent registration and independent key enrollment |
| Signer | Proposes and supports consensus transitions | Shared genesis or certified signer-membership transition |

A full node is not automatically a signer. A bootstrap seed supports discovery; it is not automatically a signer. A participant identity does not authenticate the node process.

## 1. Obtain the network configuration

Obtain these materials from a trusted network operator over an authenticated channel:

- the exact network ID and protocol version;
- the canonical shared genesis.json;
- a node-specific TOML configuration;
- bootstrap peer multiaddresses and advertised addresses;
- the node-key passphrase delivery method;
- the expected API URL and network profile.

A signer operator must also receive separately authorized signer material. Never copy another operator's signer private key or generate a private per-node genesis when joining an existing network.

Verify the source and checksum of the genesis with the operator before starting. The genesis commitment defines the network identity and initial consensus parameters.

## 2. Build the node

~~~bash
git clone https://github.com/Evechain/core.git
cd core

cargo build --release -p vnetwork-node
~~~

The executable is target/release/vnetwork-node.

## 3. Create an encrypted node identity

Create a protected directory and passphrase file. Supply the passphrase through a secret manager or protected file rather than a checked-in configuration.

~~~bash
umask 077
mkdir -p /secure/vnetwork
printf '%s' "$NETWORK_KEY_PASSPHRASE" > /secure/vnetwork/node-passphrase
chmod 600 /secure/vnetwork/node-passphrase

NETWORK_KEY_PASSPHRASE_FILE=/secure/vnetwork/node-passphrase \
  target/release/vnetwork-node init-key \
  --node-key /secure/vnetwork/node-identity.json \
  --profile live
~~~

The command creates the node identity envelope and prints public metadata. Keep the envelope and passphrase separate. The encrypted key file is not a substitute for protecting its passphrase.

The init-key command can also create signer material, but do not use signer options unless the network's operators have authorized that key and the corresponding public key is committed to the correct signer set.

## 4. Prepare the node configuration

Start from config/node.example.toml and create a node-specific copy outside the repository:

~~~bash
cp config/node.example.toml /secure/vnetwork/node.toml
~~~

Edit every placeholder to match the operator-issued network configuration. In particular:

- set the exact network ID, name, profile and supported protocol version;
- set a unique node name and the correct node kind;
- configure P2P listen and advertised multiaddresses;
- configure trusted bootstrap peers;
- point storage and node identity paths to persistent, protected locations;
- set the intended API bind address and public HTTPS URL;
- configure TLS directly or declare that TLS terminates at the trusted reverse proxy;
- keep signer settings disabled unless this node is an authorized signer.

Node configuration rejects unknown fields and validates security-sensitive profile constraints. A Live configuration must not use plaintext-key fallback or bootstrap-Atlas privileges. A public non-loopback API must use TLS directly or explicitly declare trusted reverse-proxy TLS termination, and its public URL must use HTTPS.

## 5. Start the node with the shared genesis

~~~bash
NETWORK_KEY_PASSPHRASE_FILE=/secure/vnetwork/node-passphrase \
  target/release/vnetwork-node \
  --config /secure/vnetwork/node.toml \
  --genesis-file /secure/vnetwork/genesis.json \
  run
~~~

The config and genesis must describe the same network. Do not edit a deployed genesis to enable Web4, change a signer set or change consensus policy. The compatibility field web4_enabled is committed as part of historical genesis; an existing network requires a separately reviewed and quorum-authorized migration to change that history.

## 6. Verify identity and readiness

Use the endpoint configured for the node:

~~~bash
curl -fsS https://node.example.net/healthz
curl -fsS https://node.example.net/readyz
curl -fsS https://node.example.net/v1/network/info
curl -fsS https://node.example.net/v1/network/status
~~~

Check at least:

- the returned network ID and protocol version match the operator's values;
- the node has connected to the expected peers;
- the reported storage and synchronization health are acceptable;
- its height and state root converge with the network;
- it is not being reported as a signer unless it is authorized to sign.

Health and readiness are not the same signal. The readiness response reflects whether the node is in a usable network state; do not rely on a single liveness probe to assess ledger integrity.

## Operational notes

Keep the node's storage on durable storage. Protect the node identity, signer identity and their passphrases. Monitor logs, peer connectivity, height, state root, storage health and signer status. Coordinate software upgrades with network operators, particularly when a protocol change affects proposal or certificate verification.

For recovery and operational procedures, see [Node Recovery](../operations/NODE_RECOVERY.md), [Node Monitoring](../operations/NODE_MONITORING.md), [Configuration](../operations/CONFIGURATION.md) and the [Live Deployment Runbook](../operations/LIVE_DEPLOYMENT.md).
