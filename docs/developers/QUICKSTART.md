# Developer quickstart

**To join an existing Evechain network, install a client SDK and connect to the operator's API. You do not need to clone Core, install Rust, build the node or run a local validator.**

Cloning this repository is only needed when contributing to Core, changing protocol implementation or running the local multi-node development sandbox.

## 1. Get network details

Ask the network operator for the RPC/API endpoint (preferably HTTPS), the exact network ID, any required membership scope authorizations and the supported protocol release.

## 2. Install the SDK

| Language | Install |
|---|---|
| TypeScript | `npm install @evechain/ts-sdk@0.2.0` |
| JavaScript | `npm install @evechain/sdk@0.2.0` |
| Python | `python -m pip install evechain-sdk==0.2.0` |
| Go | `go get github.com/evechain/core/sdks/go@v0.2.0` |
| Rust | `cargo add evechain-sdk@0.2.0` |

The SDKs are published packages. Installing one does not download the Core source or create a local network.

## 3. Connect and join

Set the endpoint and network ID supplied by the operator:

    export EVECHAIN_ENDPOINT="https://rpc.example.net"
    export EVECHAIN_NETWORK_ID="your-network-id"

TypeScript example:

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

A production application must persist its identity securely and reuse it across restarts. Never store private keys in source control, logs, browser telemetry, model prompts or untrusted services.

The SDK performs network/protocol checks, challenge-response onboarding and request signing. Core validates membership, scopes and operation authority. An accepted HTTP request is not necessarily a finalized network transaction. See the [SDK overview](../sdk/README.md) and [identity/key custody](IDENTITY_AND_KEY_CUSTODY.md).

## 4. Learn to operate the network

The [Network operations guide](NETWORK_OPERATIONS.md) covers reading state, submitting all typed operation variants, running Evebook programs, subscribing to events, operating nodes, deploying networks, and recovery.

## 5. Build an Agent application

Use [Evechain Bots](https://github.com/Evechain/bots) for Agent runtime, model-provider integration, encrypted local state, device tools and mobile host integration.

    npm install @evechain/bots-sdk@0.0.2

The Core SDK handles signed network operations; Bots supplies Agent execution and host integration. Core remains authoritative for Entity/Agent records, assignments, capabilities and finality. Consult the Bots repository for current package versions and feature coverage.

## 6. Run a node (optional)

An application participant does not need to run a node. To provide network infrastructure, use the released container image and obtain the exact shared genesis, compatible node configuration and bootstrap multiaddresses from the network operator. Generate your own private node identity locally.

    docker pull ghcr.io/evechain/evechain-node:0.2.0

Follow [Run a node](RUN_A_NODE.md). A full node is not automatically a consensus signer.

## 7. Develop Core or run the local sandbox

Use a source checkout only when developing Core itself or when a local four-node test network is required.

    git clone https://github.com/Evechain/core.git
    cd core
    cargo build --workspace
    ./scripts/sandbox-up.sh
    ./scripts/health-check.sh

The sandbox creates four local signer nodes, uses network ID `vector-sandbox-1` and listens on loopback ports 18081–18084. It is not the public Beta or Live network. Stop it with:

    ./scripts/sandbox-down.sh

## 8. Validate Core changes

    bun install --frozen-lockfile
    cargo check --workspace --all-targets --all-features
    cargo test --workspace --all-features
    cargo clippy --workspace --all-targets --all-features -- -D warnings
    cargo check --manifest-path vendor/evebook/Cargo.toml --all-targets
    cargo test --manifest-path vendor/evebook/Cargo.toml

These commands and the full CI workflow validate Core source changes. They are not prerequisites for installing an SDK or connecting to an existing network.
