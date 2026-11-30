# Run a Vector Network Node

This guide covers joining an existing, operator-provisioned network. It does not authorize a new signer or allow a node to invent another genesis.

## Node, participant and signer identities

- **Full node:** stores/verifies network state and syncs with peers; it is not automatically a consensus signer.
- **Bootstrap seed:** helps nodes discover peers; it is not automatically a signer.
- **Signer:** participates in consensus only when its public key is authorized by shared genesis or a certified signer-membership transition.
- **Participant:** application-level identity enrolled through the challenge/join flow, distinct from the machine hosting the app.

Keep node, participant and signer keys separate. Never copy a signer private key to another operator.

## Obtain authenticated network material

Ask the network operator for the exact network ID and protocol version, shared public genesis, node-specific TOML, bootstrap multiaddresses and your own node-key passphrase. A signer key is separate and is issued only after the network authorizes the operator.

Do not accept genesis from an untrusted URL or generate a private per-node genesis for an existing network.

## Build and initialize a node key

```bash
git clone https://github.com/vnetworkx/v-kernelx.git
cd v-kernelx
cargo build --release -p vnetwork-node
```

Keep the passphrase outside Git and protect it with strict filesystem permissions:

```bash
umask 077
printf '%s' "$NODE_KEY_PASSPHRASE" > /secure/vnetwork/node-passphrase
chmod 600 /secure/vnetwork/node-passphrase

NETWORK_KEY_PASSPHRASE_FILE=/secure/vnetwork/node-passphrase \
  target/release/vnetwork-node init-key \
  --node-key /secure/vnetwork/node-identity.json \
  --profile live
```

## Configure and start

Use the node configuration supplied by the operator. Check that network ID/profile match the shared genesis, persistent storage is mounted, advertised P2P addresses are reachable, bootstrap peers are correct and public APIs are protected.

```bash
NETWORK_KEY_PASSPHRASE_FILE=/secure/vnetwork/node-passphrase \
  target/release/vnetwork-node \
  --config /secure/vnetwork/node.toml \
  --genesis-file /secure/vnetwork/genesis.json \
  run
```

Verify health and network identity:

```bash
curl -fsS https://your-node.example.net/healthz
curl -fsS https://your-node.example.net/v1/network/info
curl -fsS https://your-node.example.net/v1/network/status
```

## Live operations

A public Live network needs independent signer operators/failure domains, public DNS and P2P reachability, TLS, monitoring, durable WAL/snapshot storage, secure key custody, backups, recovery drills and incident response. Do not run all signers under one host/operator and call it decentralized.

Follow [Live Deployment](../operations/LIVE_DEPLOYMENT.md) and [Node Recovery](../operations/NODE_RECOVERY.md). Web4 activation is committed in shared genesis; do not toggle an environment variable on an already running network.
