# Evechain Core

Evechain is a distributed network built around a deterministic Rust protocol core. This repository contains the node runtime, consensus and storage implementations, HTTP/WebSocket API, command-line tools, language and native bindings, client SDKs, examples, deployment assets and the network Explorer.

The Rust implementation is authoritative for protocol validation and state transitions. SDKs and API clients submit signed requests; they do not maintain an alternative ledger or bypass node authorization and consensus.

## Choose a starting point

| Goal | Start here |
|---|---|
| Build the repository and run a local network | [Developer quickstart](docs/developers/QUICKSTART.md) |
| Connect an application to a network | [SDKs](docs/sdk/README.md) |
| Run a node on an existing network | [Run a node](docs/developers/RUN_A_NODE.md) |
| Provision a new Beta or Live network | [Live deployment guide](docs/operations/LIVE_DEPLOYMENT.md) |
| Understand the implementation | [Architecture](docs/architecture/overview.md) |
| Use the command-line tools | [CLI reference](docs/reference/CLI.md) |
| Integrate with the HTTP API | [HTTP API reference](docs/reference/HTTP_API.md) |
| Contribute changes | [Contributing](CONTRIBUTING.md) |

## Run the local development network

Prerequisites: Rust stable (the repository toolchain includes rustfmt and clippy), Python 3, Bash and curl. Node.js, Bun and Go are needed for the full SDK and Explorer checks; Docker is only needed for container workflows.

    git clone https://github.com/Evechain/core.git
    cd core

    cargo build --workspace
    ./scripts/sandbox-up.sh
    ./scripts/health-check.sh

The sandbox starts four local signer nodes and exposes their APIs on loopback ports 18081–18084. The default network ID is vector-sandbox-1. This is a disposable development network, not a public Beta or Live network.

Check the first node:

    curl -fsS http://127.0.0.1:18081/healthz
    curl -fsS http://127.0.0.1:18081/v1/network/info

Stop the sandbox with:

    ./scripts/sandbox-down.sh

The sandbox owns its data under .sandbox/. Do not place unrelated files in that directory. The script checks its ownership markers before cleaning up.

## Connect an application

The TypeScript SDK is published as @evechain/ts-sdk. The JavaScript SDK is published as @evechain/sdk.

    npm install @evechain/ts-sdk

    import { ClientIdentity, EvechainClient } from "@evechain/ts-sdk";

    const endpoint = process.env.EVECHAIN_ENDPOINT ?? "http://127.0.0.1:18081";
    const networkId = process.env.EVECHAIN_NETWORK_ID ?? "vector-sandbox-1";

    const identity = ClientIdentity.generate("example-application");
    const client = new EvechainClient(endpoint, identity, networkId);

    const network = await client.connect();
    const membership = await client.join(["NETWORK"]);

    console.log({ network: network.network_id, membership });

Use the API endpoint and network ID supplied by the operator of the network you intend to join. Persist and protect identity material across restarts; generating a new identity creates a different participant. See the [SDK guides](docs/sdk/README.md) for JavaScript, TypeScript, Python, Go and Rust.

## Run a node on an existing network

A node operator must provide the network's exact public genesis file, compatible node configuration and bootstrap multiaddresses. Do not create a new genesis when joining an existing network.

Build the node:

    cargo build --release -p evechain-node

Create a node identity with a passphrase file stored outside the repository:

    umask 077
    install -d -m 700 /secure/evechain
    printf '%s' "$NODE_KEY_PASSPHRASE" > /secure/evechain/node-passphrase
    chmod 600 /secure/evechain/node-passphrase

    EVECHAIN_KEY_PASSPHRASE_FILE=/secure/evechain/node-passphrase \
      target/release/evechain-node init-key \
      --node-key /secure/evechain/node-identity.json \
      --profile live

Start the node with the configuration and shared genesis supplied by the operator:

    EVECHAIN_KEY_PASSPHRASE_FILE=/secure/evechain/node-passphrase \
      target/release/evechain-node \
      --config /secure/evechain/node.toml \
      --genesis-file /secure/evechain/genesis.json \
      run

A full node or bootstrap seed is not automatically a consensus signer. Signer membership requires explicit authorization through genesis or a certified membership transition. Keep node, participant, agent and signer keys separate. The [node guide](docs/developers/RUN_A_NODE.md) explains the joining process and operational requirements.

## Provision a new network

New network genesis includes Web4 protocol state. The deployment provisioner currently targets the supplied four-signer deployment manifests and requires an explicit operator-approved drain policy. For a Live profile, real RPC and P2P DNS names are required.

    cargo build --release -p evechain-node

    scripts/prepare-network-deployment.sh \
      --profile LIVE \
      --network-id evechain-live-1 \
      --output-dir /secure/evechain/live \
      --signers 4 \
      --bootstrap-seeds 2 \
      --rpc-domain rpc.example.net \
      --public-host p2p.example.net \
      --drain-policy-file /secure/evechain/approved-drain-policy.json

    scripts/live-preflight.sh /secure/evechain/live

The template at config/drain-policy.template.json is intentionally unconfigured. Copy it to a protected location and have the network's governance process approve every transfer scope before provisioning. The generated directory contains encrypted private-key envelopes and passphrase files; treat the entire directory as secret material.

The supplied Docker Compose topology is a deployment example, not independent fault tolerance. A public Live network requires separately controlled signer hosts and failure domains, reachable DNS/P2P, TLS, monitoring, secure backups, tested recovery and an operating governance process. See [Live deployment](docs/operations/LIVE_DEPLOYMENT.md).

## Repository layout

| Path | Responsibility |
|---|---|
| crates/evechain-types | Canonical protocol types, events, identities and operation models |
| crates/evechain-core | Authoritative state machine, validation, transitions, replay and reconstruction |
| crates/evechain-consensus | Proposals, signer membership, quorum certificates and finality |
| crates/evechain-storage | Durable event/commit records, snapshots and recovery |
| crates/evechain-node | Node lifecycle, P2P networking, replication and signer runtime |
| crates/evechain-api | HTTP and WebSocket API |
| crates/evechain-cli | The eve developer and operator CLI |
| sdks/ | Rust, JavaScript, TypeScript, Python and Go client SDKs |
| bindings/ | Native Node.js and Python bindings |
| vendor/evebook | Pinned Evebook/Vector Language compiler dependency |
| app/, components/, lib/ | Next.js network Explorer and server-side integration |
| deploy/, config/, scripts/ | Deployment manifests, example configuration and operator tooling |
| examples/, tests/ | Runnable integrations, parity tests and network acceptance tests |

See [Architecture](ARCHITECTURE.md) for dependency direction and [the documentation index](docs/README.md) for the complete guide map.

## Security and licensing

Read [SECURITY.md](SECURITY.md) before handling node, participant, agent or signer keys. Never commit generated identities, passphrase files, production genesis material or deployment output.

Evechain-authored source code and documentation in this repository are dual-licensed under the **MIT License** or the **Apache License, Version 2.0**, at the recipient's option. See [LICENSE](LICENSE), [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE) for the complete terms. This matches the SPDX expression used by the Rust crates, SDKs and native bindings.

Third-party dependencies, vendored components, fonts, images and other assets may carry separate copyright notices or license terms. Those notices remain applicable to the material they cover; review the relevant package metadata and upstream notices before redistribution. The project license does not grant rights to Evechain names, logos or other trademarks.
