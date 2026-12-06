# Run an Evechain node

A full node joins an existing Evechain network, verifies and replicates its state, and participates in peer synchronization. **You do not need to clone or compile Core to run a released node.** Use the published container image.

## Roles and identities

- **Full node:** runs the network software, stores and verifies network state, and synchronizes with peers.
- **Bootstrap seed:** provides peer discovery/connectivity support. It is not automatically a signer.
- **Signer:** participates in consensus only when its public key is authorized by the shared genesis or a certified signer-membership transition.
- **Participant:** application-level membership associated with a client identity. It is separate from the host running a node.
- **Agent:** an independently keyed machine principal with explicit Entity assignments and capabilities.

Keep node, participant, Agent and signer keys separate. Do not copy one operator's signer key to another host.

## Obtain network configuration

Before starting, obtain the exact network ID and protocol version, shared public genesis file, node-specific TOML configuration, bootstrap multiaddresses, allowed API bind/TLS arrangement, and the network's node enrollment procedure from the operator. Generate your own private node identity and protect its passphrase locally. Do not generate a separate genesis for a node joining an existing network.

## Create a node identity locally

Do not receive or reuse another operator's private node key. Generate a unique node identity on the host that will run the node. The signer key is separate; do not generate or activate signer material unless the network's governance process has authorized that role.

Create a protected host directory and passphrase file. The container uses UID/GID 10001:

    sudo install -d -o 10001 -g 10001 -m 0700 /secure/evechain
    sudo install -o 10001 -g 10001 -m 0600 /dev/null /secure/evechain/node-passphrase

Write the passphrase to that file using your approved host secret manager. Do not commit the file or put the passphrase in shell history.

Run the node-key initializer from the published image:

    docker run --rm \
      --mount type=bind,src=/secure/evechain,dst=/secure/evechain \
      --env EVECHAIN_KEY_PASSPHRASE_FILE=/secure/evechain/node-passphrase \
      --entrypoint /usr/local/bin/evechain-node \
      ghcr.io/evechain/evechain-node:0.2.0 \
      init-key \
      --node-key /secure/evechain/node-identity.json \
      --profile LIVE

The command writes a new encrypted node identity into the mounted directory. Configure `node_identity_path` in your TOML to `/etc/evechain/keys/node-identity.json` and mount that file read-only when starting the node. The network operator should receive the public peer/node metadata required by its enrollment policy, never your private key.

## Use the published container

The versioned node image includes `evechain-node` and the `eve` CLI:

    docker pull ghcr.io/evechain/evechain-node:0.2.0

The GHCR package must be **Public** for anonymous pulls. If Docker reports an authorization error, ask an organization maintainer to change the package visibility or authenticate with a token that has permission to read the package. Package visibility is configured separately from repository visibility.

The image runs as an unprivileged user (UID/GID 10001). Prepare the node configuration so its paths match the following mounts:

- `node_identity_path = "/etc/evechain/keys/node-identity.json"`
- `storage_path = "/var/lib/evechain/data"`
- P2P listen/advertised addresses and bootstrap peers must match the operator's configuration.
- Keep the API behind a TLS-terminating reverse proxy. Do not expose internal administration routes.

Create persistent storage:

    docker volume create evechain-node-data

Start with network material supplied by the operator:

    docker run --detach \
      --name evechain-node \
      --restart unless-stopped \
      --publish 9000:9000/tcp \
      --publish 127.0.0.1:8080:8080/tcp \
      --mount type=bind,src=/secure/evechain/node.toml,dst=/etc/evechain/node.toml,readonly \
      --mount type=bind,src=/secure/evechain/genesis.json,dst=/etc/evechain/genesis.json,readonly \
      --mount type=bind,src=/secure/evechain/node-identity.json,dst=/etc/evechain/keys/node-identity.json,readonly \
      --mount type=bind,src=/secure/evechain/node-passphrase,dst=/run/evechain/node-passphrase,readonly \
      --mount type=volume,src=evechain-node-data,dst=/var/lib/evechain \
      --env EVECHAIN_KEY_PASSPHRASE_FILE=/run/evechain/node-passphrase \
      ghcr.io/evechain/evechain-node:0.2.0 \
      --config /etc/evechain/node.toml \
      --genesis-file /etc/evechain/genesis.json \
      run

This example assumes P2P listens on TCP port 9000 and the API on 0.0.0.0:8080. Change published ports to match the approved configuration. The API is mapped to host loopback; expose it externally only through a TLS gateway and explicit access policy.

The node identity and passphrase must be readable by the container UID while remaining inaccessible to other users. Use Docker secrets or a production secret manager where available. Do not make private files world-readable to solve a mount-permission problem.

Inspect startup and health:

    docker logs --follow evechain-node
    curl -fsS http://127.0.0.1:8080/healthz
    curl -fsS http://127.0.0.1:8080/v1/network/info

The network ID and profile must match the shared genesis. A node must synchronize before being treated as ready for network operations.

## Build from source (Core contributors)

Build from source only when developing Core itself or testing an unreleased commit:

    git clone https://github.com/Evechain/core.git
    cd core
    cargo build --release -p evechain-node -p evechain-cli

The binaries are `target/release/evechain-node` and `target/release/eve`.

## Becoming a signer

Running a node does not confer signer privileges. Signer membership is determined by the network's genesis or by a certified membership operation under its governance rules. Signer key issuance, custody, operator independence, upgrades and recovery are coordinated by the network. Never self-register a signer or reuse another operator's private key.

Production operation requires independent signer operators and failure domains, durable storage, protected key custody, peer reachability, TLS, monitoring, backups, tested restore procedures and an incident response plan. A container image or passing deployment workflow does not provision these external controls.

See [Live deployment](../operations/LIVE_DEPLOYMENT.md), [node configuration](../reference/CONFIGURATION.md) and [Security](../../SECURITY.md).
