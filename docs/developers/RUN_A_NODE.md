# Run a node

This guide covers joining an existing Evechain network as a node operator. It does not provision a new network or authorize a new consensus signer.

## Roles and identities

- **Full node:** runs the network software, stores and verifies network state, and synchronizes with peers.
- **Bootstrap seed:** provides peer discovery/connectivity support. It is not automatically a signer.
- **Signer:** participates in consensus only when its public key is authorized by the shared genesis or a certified signer-membership transition.
- **Participant:** application-level membership associated with a client identity. It is separate from the host running a node.
- **Agent:** an independently keyed protocol actor with explicit Entity assignments and capabilities.

Keep node, participant, agent and signer keys separate. Do not copy one operator's signer key to another host.

## Obtain network configuration

Before starting, obtain the following from the network operator through an authenticated channel:

1. The exact network ID and protocol version.
2. The network's shared public genesis file.
3. A node-specific TOML configuration with storage path, node identity path, P2P listen/advertised addresses and bootstrap peers.
4. The allowed API bind address and TLS/reverse-proxy arrangement.
5. The required node profile and the passphrase handling procedure.

Do not accept an arbitrary genesis file from an untrusted endpoint. Do not generate a separate genesis for a node joining an existing network.

## Build the node

From a reviewed source revision or official release:

    git clone https://github.com/Evechain/core.git
    cd core
    cargo build --release -p evechain-node

The binary is target/release/evechain-node.

## Create a node identity

Store the passphrase file outside the repository. On Unix-like systems:

    umask 077
    install -d -m 700 /secure/evechain
    printf '%s' "$NODE_KEY_PASSPHRASE" > /secure/evechain/node-passphrase
    chmod 600 /secure/evechain/node-passphrase

    EVECHAIN_KEY_PASSPHRASE_FILE=/secure/evechain/node-passphrase \
      target/release/evechain-node init-key \
      --node-key /secure/evechain/node-identity.json \
      --profile live

This creates a node identity. It does not create a consensus signer membership. The profile must match the network and configuration supplied by the operator.

## Configure and start

The network operator should provide a node-specific configuration whose node_identity_path points to the identity created above. Keep storage on a persistent, access-controlled volume.

    EVECHAIN_KEY_PASSPHRASE_FILE=/secure/evechain/node-passphrase \
      target/release/evechain-node \
      --config /secure/evechain/node.toml \
      --genesis-file /secure/evechain/genesis.json \
      run

The node validates the configured network identity against the supplied genesis. Do not edit genesis fields locally to make a configuration start.

## Verify connectivity

Use the API endpoint configured by the operator:

    curl -fsS https://node.example.net/healthz
    curl -fsS https://node.example.net/readyz
    curl -fsS https://node.example.net/v1/network/info
    curl -fsS https://node.example.net/v1/network/status

Replace the example host with the operator-provided endpoint. Do not expose signer administration or internal node APIs as public endpoints. Use TLS for public traffic and an explicit CORS allowlist for browser applications.

## Becoming a signer

Running a node does not confer signer privileges. Signer membership is determined by the network's genesis or by a certified membership operation under its governance rules. Signer key issuance, custody, operator independence, upgrades and recovery are coordinated by the network. Never self-register a signer or reuse another operator's private key.

## Operations

Production operation requires independent signer operators and failure domains, durable storage, protected key custody, peer reachability, TLS, monitoring, backups, tested restore procedures and an incident response plan. Passing the repository's deployment readiness workflow does not provision these external controls.

See [Live deployment](../operations/LIVE_DEPLOYMENT.md), [node configuration](../reference/CONFIGURATION.md) and [security policy](../../SECURITY.md).
