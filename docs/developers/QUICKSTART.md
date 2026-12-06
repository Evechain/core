# Developer quickstart

This guide gets a developer from a clean checkout to a local Evechain network and a connected application. Use the operator guide when joining a separately operated network.

## Requirements

The sandbox helper scripts target Bash and Unix-like tooling. On Windows, use WSL2 for the local sandbox or follow the node build/start instructions for your target environment.

For the local Rust network:

- Rust stable, installed through rustup. The repository toolchain includes rustfmt and clippy.
- Python 3, Bash and curl.

For the full SDK and Explorer checks:

- Node.js 22 and Bun.
- Python 3.11 for the CI parity environment.
- Go 1.22.
- Docker for container and deployment validation.

## 1. Build and start the sandbox

    git clone https://github.com/Evechain/core.git
    cd core

    cargo build --workspace
    ./scripts/sandbox-up.sh
    ./scripts/health-check.sh

The sandbox creates four local signer nodes from a shared genesis and uses network ID vector-sandbox-1. Its APIs listen on 127.0.0.1:18081 through 127.0.0.1:18084.

    curl -fsS http://127.0.0.1:18081/healthz
    curl -fsS http://127.0.0.1:18081/readyz
    curl -fsS http://127.0.0.1:18081/v1/network/info
    curl -fsS http://127.0.0.1:18081/v1/network/status

Stop the network with ./scripts/sandbox-down.sh. The sandbox stores generated state under .sandbox/; do not place unrelated files there. Use SANDBOX_DIR to select a separate path.

## 2. Connect an application

The SDKs connect to an operator-provided HTTP endpoint and verify the expected network and protocol version. For TypeScript:

    npm install @evechain/ts-sdk

    import { ClientIdentity, EvechainClient } from "@evechain/ts-sdk";

    const endpoint = process.env.EVECHAIN_ENDPOINT ?? "http://127.0.0.1:18081";
    const networkId = process.env.EVECHAIN_NETWORK_ID ?? "vector-sandbox-1";

    const identity = ClientIdentity.generate("local-developer-app");
    const client = new EvechainClient(endpoint, identity, networkId);

    const network = await client.connect();
    const participant = await client.join(["NETWORK"]);

    console.log({ network: network.network_id, participant });

Set EVECHAIN_ENDPOINT and EVECHAIN_NETWORK_ID for the network being used. Keep identity material private and persist it securely; do not generate a new identity on every application start. The SDK performs challenge-response onboarding and signs requests, while the node decides whether the requested scopes and operations are authorized.

For the other client libraries, see the [SDK overview](../sdk/README.md) and the language-specific README files under sdks/.

## 3. Work with protocol objects

The SDKs expose helpers for signed operations and common protocol requests. Space creation is a network-governance operation; creating a Region requires an existing committed Space and appropriate authority. A successful HTTP response is not by itself proof of finality.

For .vx programs, inspect the examples under examples/vector-language/ and use the CLI or SDK program-submission helpers. Use eve language check <file.vx> before submitting a program through the CLI.

## 4. Run the CLI

Build the CLI binary:

    cargo build --release -p evechain-cli

The executable is target/release/eve. Start with:

    target/release/eve --help
    target/release/eve identity --help
    target/release/eve connect --help

See the [CLI reference](../reference/CLI.md) for the implemented command tree. The CLI stores local client configuration and protected identity material; keep its state directory private.

## 5. Join a network as a node

An application participant and a node operator are different roles. To run a node on an existing network, request the exact shared genesis, node configuration, network ID, protocol version and bootstrap multiaddresses from that network's operators. Follow [Run a node](RUN_A_NODE.md).

Do not substitute a locally generated genesis when joining an existing network. A node is not automatically a signer; signer membership must be explicitly authorized.

## 6. Validate a change

    bun install --frozen-lockfile
    cargo check --workspace --all-targets --all-features
    cargo test --workspace --all-features
    cargo clippy --workspace --all-targets --all-features -- -D warnings
    cargo check --manifest-path vendor/evebook/Cargo.toml --all-targets
    cargo test --manifest-path vendor/evebook/Cargo.toml

The full CI workflow also runs cross-language parity, Go builds/tests, Explorer TypeScript/lint/build, four-node acceptance and deployment readiness. Do not treat the commands above as a replacement for the complete workflow.
