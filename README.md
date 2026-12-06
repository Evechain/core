# Evechain Core

Evechain is a distributed Web4 network. This repository contains the authoritative Rust protocol implementation, consensus and storage engines, node runtime, HTTP/WebSocket API, command-line tools, five client SDKs, native bindings and the network Explorer.

**Joining an existing Evechain network does not require cloning this repository or building the Core source.** Application developers install an SDK, obtain an RPC endpoint and network ID from the operator, and connect using a persistent client identity. Node operators use the published node container. Source builds are for Core contributors and local protocol testing.

## Connect an application

Choose your language and install the client SDK:

| Language | Install |
|---|---|
| TypeScript | `npm install @evechain/ts-sdk@0.2.0` |
| JavaScript | `npm install @evechain/sdk@0.2.0` |
| Python | `python -m pip install evechain-sdk==0.2.0` |
| Go | `go get github.com/evechain/core/sdks/go@v0.2.0` |
| Rust | `cargo add evechain-sdk@0.2.0` |

Ask the network operator for its **HTTPS RPC endpoint** and exact **network ID**. Connect with the SDK:

    import { ClientIdentity, EvechainClient } from "@evechain/ts-sdk";

    const identity = ClientIdentity.generate("my-application");
    const client = new EvechainClient(
      process.env.EVECHAIN_ENDPOINT!,
      identity,
      process.env.EVECHAIN_NETWORK_ID!,
    );

    const network = await client.connect();
    const participant = await client.join(["NETWORK"]);

    console.log({ network: network.network_id, participant });

The example creates a new in-memory client identity for demonstration. A production application must retrieve an existing participant/node keypair from a credential manager and reconstruct it with the SDK's key-import method. Do not generate a new identity on each launch or serialize raw SDK key objects to plaintext JSON. See [Identity and key custody](docs/developers/IDENTITY_AND_KEY_CUSTODY.md). Membership, scopes and operations are validated by the network; installing an SDK does not bypass authorization.

The SDK connects to an existing network over its API. Your application does not need to run a validator, download the ledger or compile the node. This is the normal path for websites, backend services, desktop/mobile applications and integrations.

See the [SDK installation guides](docs/sdk/README.md) for language-specific instructions, the [network operations guide](docs/developers/NETWORK_OPERATIONS.md) for common protocol tasks, and the [operation reference](docs/reference/OPERATIONS.md) for every typed write operation.

## Build Agent applications with Evechain Bots

[Evechain/bots](https://github.com/Evechain/bots) is the separately maintained Agent runtime and developer integration project. It provides the TypeScript Agent runtime, model adapters, encrypted device-local state, device-tool host, mobile host and signed Web4 network integration.

Install the published Bots SDK:

    npm install @evechain/bots-sdk@0.0.2

Core remains authoritative for network identities, Entities, Agents, assignments, capabilities, operation validation and ledger finality. Bots handles local Agent execution, model integration, memory and host/device integration. A model response is never network authorization. See the [Evechain Bots repository](https://github.com/Evechain/bots) for current package versions, platform requirements and integration examples.

## Run a node (optional)

Application developers do not need a node to participate. Run one only when you intend to provide network infrastructure.

The released container image includes `evechain-node` and the `eve` CLI:

    docker pull ghcr.io/evechain/evechain-node:0.2.0

The GHCR package must be set to **Public** for anonymous pulls. If Docker reports an authorization error, the image package is private; an organization maintainer must change its visibility in [Evechain package settings](https://github.com/orgs/Evechain/packages) or the operator must authenticate with a token allowed to read the package.

To join an existing network as a node operator, obtain the exact shared genesis, compatible node configuration, bootstrap multiaddresses and enrollment/allowlist procedure from the network operator. Generate and protect your own private node identity on the host that will run it. Follow [Run a node](docs/developers/RUN_A_NODE.md).

A full node or bootstrap seed is not automatically a consensus signer. Signer membership requires explicit authorization through genesis or a certified membership transition. Keep node, participant, agent and signer keys separate.

## Develop Core or run a local sandbox

Cloning and building Core is for protocol contributors, maintainers and developers who specifically need a local multi-node test environment. It is not required to join an existing network.

Prerequisites: Rust stable, Python 3, Bash and curl.

    git clone https://github.com/Evechain/core.git
    cd core
    cargo build --workspace
    ./scripts/sandbox-up.sh
    ./scripts/health-check.sh

The sandbox starts four local signer nodes on loopback ports 18081–18084. Its network ID is `vector-sandbox-1`. This is a disposable development network, not public Beta or Live. Stop it with:

    ./scripts/sandbox-down.sh

## Provision a new network

New network genesis includes Web4 protocol state. The deployment provisioner currently targets the supplied four-signer deployment manifests and requires an explicit operator-approved drain policy. Live provisioning requires real RPC and P2P DNS names.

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

The drain-policy template is intentionally unconfigured. Generated private-key envelopes and passphrase files must remain outside Git. A public Live network also requires independent signer operators, TLS, monitoring, protected backups, tested recovery and governance.

## Project boundaries

| Project | Responsibility |
|---|---|
| [Evechain/core](https://github.com/Evechain/core) | Authoritative Web4 protocol, ledger, consensus, storage, node, API, CLI and Core SDKs |
| [Evechain/bots](https://github.com/Evechain/bots) | Agent runtime, model providers, local memory, device tools and Agent developer integration |
| [Evechain/evebook](https://github.com/Evechain/evebook) | Evebook and Vector Language compiler/tooling |
| [Evechain/docs](https://github.com/Evechain/docs) | Protocol, developer and operator documentation |

## Project metadata

The machine-readable [repository metadata](repository-metadata.yml) describes the project scope, component ownership, data classification, security-framework references and assurance boundaries. Frameworks are listed as reference material only; their inclusion does not claim certification, audit completion or regulatory compliance.

See [Architecture](ARCHITECTURE.md), the [documentation index](docs/README.md), and [Security](SECURITY.md).
