# Run a Vector Network Node

This guide is for developers joining an already provisioned network. It does not authorize a new signer or let a node invent its own genesis.

## Node roles

- **Full node**: stores and verifies network state and participates in peer synchronization; it is not automatically a consensus signer.
- **Bootstrap seed**: helps nodes discover peers; it is not a signer unless separately enrolled in the signer set.
- **Signer node**: runs a consensus signer identity that must be present in the shared genesis or a certified later signer-membership transition.
- **Participant**: application-level identity enrolled through the participant challenge/join flow. A participant is distinct from the node hosting its client.

Keep node, participant and signer keys distinct. Never copy one operator's signer key to another host.

## 1. Obtain network material from an operator

For a network that is already running, obtain through an authenticated operator channel:
- the exact network ID and protocol version;
- the shared public `genesis.json`;
- a node configuration with your assigned node name, node kind, listen and advertised P2P addresses, bootstrap peers and storage path;
- your own node key passphrase and any separately approved signer key material.

Do not accept a genesis from an untrusted URL or a different network. The node verifies persisted network/profile identity and genesis consistency at startup.

## 2. Build the node

~~~bash
git clone https://github.com/vnetworkx/v-kernelx.git
cd v-kernelx
cargo build --release -p vnetwork-node
~~~

## 3. Create a node identity

Use a protected passphrase file. The file should be accessible only to the node operator and must not be added to Git or a container image.

~~~bash
umask 077
printf '%s' "$NODE_KEY_PASSPHRASE" > /secure/vnetwork/node-passphrase
chmod 600 /secure/vnetwork/node-passphrase

NETWORK_KEY_PASSPHRASE_FILE=/secure/vnetwork/node-passphrase \
  target/release/vnetwork-node init-key \
  --node-key /secure/vnetwork/node-identity.json \
  --profile live
~~~

For a signer, signer enrollment is a separate operator-controlled step. Only generate a signer key if the network's governance/operators have explicitly authorized that signer and can add its public key through the network's approved genesis/epoch process. The Live genesis preflight requires four distinct active signers and enforces the BFT weight constraints.

## 4. Configure and start

Use the node-specific TOML from the network operator. Verify:
- `network_id` and `profile` match the shared genesis;
- `node_identity_path` points to your node key;
- the storage path is a durable, private volume;
- advertised P2P addresses are actually reachable;
- bootstrap peers resolve and include the correct Peer IDs when required;
- public API exposure is restricted and TLS is terminated at an approved edge;
- the node has the correct `NETWORK_KEY_PASSPHRASE_FILE`.

Start:

~~~bash
NETWORK_KEY_PASSPHRASE_FILE=/secure/vnetwork/node-passphrase \
  target/release/vnetwork-node \
  --config /secure/vnetwork/node.toml \
  --genesis-file /secure/vnetwork/genesis.json \
  run
~~~

Check health and network identity:

~~~bash
curl -fsS https://your-node.example.net/healthz
curl -fsS https://your-node.example.net/v1/network/info
curl -fsS https://your-node.example.net/v1/network/status
~~~

Do not expose an unrestricted node API or signer management surface. Configure CORS, rate limits, TLS, firewalls, metrics, alerting and log retention appropriate to the network.

## 5. Production operations

Use durable storage and back up the event WAL, consensus commit WAL, snapshots, node identity envelope and genesis. Test restore on an isolated host. Keep the running release pinned to an approved tag/digest; coordinate protocol upgrades across all signers and nodes.

For a new public Beta/Live deployment, do not create ad-hoc per-node genesis files. Use the shared deployment provisioner and preflight in [Live Deployment](../operations/LIVE_DEPLOYMENT.md). The public Compose manifest is a single-host staging topology, not a high-availability layout.
