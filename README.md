# Evechain Core

[![CI](https://github.com/Evechain/core/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Evechain/core/actions/workflows/ci.yml)  
[![SDK package validation](https://github.com/Evechain/core/actions/workflows/publish-sdks.yml/badge.svg?branch=main)](https://github.com/Evechain/core/actions/workflows/publish-sdks.yml)  
[![Release](https://github.com/Evechain/core/actions/workflows/release.yml/badge.svg?branch=main)](https://github.com/Evechain/core/actions/workflows/release.yml)  
[![License: MIT OR Apache-2.0](https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)

Evechain is a Web4 network: a shared protocol for identity, ownership, authority, economic state and network coordination. **Evechain Core is the reference implementation of that protocol.** It contains the Rust state machine, weighted BFT consensus, durable ledger storage, P2P node runtime, HTTP/WebSocket API and developer CLI, together with the SDKs and Explorer used to interact with a running network.

The codebase is intended to be read as a working network implementation, not as a collection of independent product demos. Protocol types, state transitions, signer verification and recovery logic define what the network accepts. Client libraries and interfaces provide access to that implementation; they do not create a separate source of truth.

The economic layer is part of the protocol rather than a separate balance service. It combines token-vector accounting, hierarchy-aware transfer costs, lending and repayment, and DeEco economic records. The v0.2.1 work in [PR #23](https://github.com/Evechain/core/pull/23) extends that foundation with deterministic AuthRatio assessment and dual-quorum transport verification. The broader resource, staking, projection and insurance model is still being integrated; its type definitions should not be mistaken for completed ledger workflows.

## Start with the task

| I need to… | Start here |
|---|---|
| Connect an application to an existing network | [Developer quickstart](docs/developers/QUICKSTART.md) |
| Choose an SDK | [SDK overview](docs/sdk/README.md) |
| Understand protocol and crate boundaries | [Architecture](ARCHITECTURE.md) |
| Understand vectors, lending and the economic model | [Economic model](docs/economy/README.md) |
| Read the security model and operator requirements | [Security](SECURITY.md) |
| Run a node | [Node operator guide](docs/developers/RUN_A_NODE.md) |
| Configure IPFS storage | [IPFS storage guide](docs/developers/IPFS_STORAGE.md) |
| Submit signed operations or Evebook programs | [Network operations](docs/developers/NETWORK_OPERATIONS.md) |
| Understand .vx and .vdx | [Evebook and Vector Language](docs/language/README.md) |
| Inspect API routes | [HTTP API reference](docs/reference/HTTP_API.md) |
| Use the eve CLI | [CLI reference](docs/reference/CLI.md) |
| Contribute to Core | [Contributing](CONTRIBUTING.md) |

## What is in this repository

| Area | Location | Responsibility |
|---|---|---|
| Canonical protocol models | crates/evechain-types | IDs, identities, operations, events, commitments and shared wire types |
| Protocol engine | crates/evechain-core | Genesis, authoritative state, validation, authorization, transitions, event replay and reconstruction |
| Consensus | crates/evechain-consensus | Signer membership, proposal validation, weighted support, equivocation evidence and quorum certificates |
| Durable storage | crates/evechain-storage | Event and consensus WALs, certified checkpoints, indexes and crash recovery |
| IPFS storage adapter | crates/evechain-ipfs | Kubo RPC uploads, CIDv1 addressing, replicated pinning and bounded retrieval |
| Node runtime | crates/evechain-node | P2P transport, peer discovery, synchronization, signer coordination and lifecycle |
| Network API | crates/evechain-api | HTTP routes, signed request handling, WebSocket event delivery and middleware |
| CLI | crates/evechain-cli | The eve application client |
| Rust SDK | sdks/rust | Async protocol client and protected identity helpers |
| JavaScript / TypeScript SDKs | sdks/javascript, sdks/typescript | Node and browser client libraries |
| Python / Go SDKs | sdks/python, sdks/go | Application clients and signing/serialization helpers |
| Evebook compiler | vendor/evebook | Pinned .vx/.vdx language frontend |
| Native bindings | bindings/, root src/ | Native integration and compatibility-facing APIs |
| Explorer | app/ | Self-contained Next.js network interface and deployment root |
| Network tooling | config/, deploy/, scripts/ | Configuration examples, deployment assets and operational scripts |

The separate [Evechain Bots](https://github.com/Evechain/bots) project provides device-side Agent execution, model adapters and host/tool integration. Core owns the network-side Person, Entity and Agent records, assignments, capability grants, operation authorization and ledger finality. A model response or local Agent runtime is not network authority.

## Use an existing network

Most application developers should **not** clone this repository or run a validator. Obtain the HTTPS API endpoint, network ID, compatible protocol release and required membership scopes from the network operator. Then install the SDK for your language.

The package examples below reflect the currently versioned SDK packages at **0.2.0**. Check the package manifests and release notes when selecting a later version.

| Language | Package | Install |
|---|---|---|
| Rust | evechain-sdk | cargo add evechain-sdk@0.2.0 |
| JavaScript | @evechain/sdk | npm install @evechain/sdk@0.2.0 |
| TypeScript | @evechain/ts-sdk | npm install @evechain/ts-sdk@0.2.0 |
| Python | evechain-sdk | python -m pip install evechain-sdk==0.2.0 |
| Go | github.com/evechain/core/sdks/go | go get github.com/evechain/core/sdks/go@v0.2.0 |

TypeScript example:

```ts
import { ClientIdentity, EvechainClient } from "@evechain/ts-sdk";

const endpoint = process.env.EVECHAIN_ENDPOINT;
const networkId = process.env.EVECHAIN_NETWORK_ID;

if (!endpoint || !networkId) {
  throw new Error("Set EVECHAIN_ENDPOINT and EVECHAIN_NETWORK_ID");
}

const identity = ClientIdentity.generate("my-application");
const client = new EvechainClient(endpoint, identity, networkId);

const network = await client.connect();
const participant = await client.join(["NETWORK"]);

console.log({ network: network.network_id, participant });
```

This example creates an identity in memory. A real application must persist and protect its identity using an operating-system credential store, KMS, HSM or another controlled secret store, then reconstruct it on restart. Do not generate a new identity on every process start. An SDK identity does not grant network membership: the node verifies the challenge response, signature, scope and network policy.

See the [SDK guide](docs/sdk/README.md) for language-specific installation, browser constraints and key-handling notes.

## Run a node or develop Core

Running a network node is an operator task, not a prerequisite for using an SDK. Operators should use the published [Evechain Node container package](https://github.com/orgs/Evechain/packages/container/package/evechain-node) or the matching tagged release, together with the network's exact shared genesis and configuration. Anonymous pulls work only when the package is public; otherwise authenticate to GHCR with package-read access. Never obtain signer or node private keys from another operator.

For contributors, the local four-signer sandbox is available from a source checkout:

```sh
git clone https://github.com/Evechain/core.git
cd core

cargo build --workspace
./scripts/sandbox-up.sh
./scripts/health-check.sh

# When finished:
./scripts/sandbox-down.sh
```

The sandbox is disposable local infrastructure. It does not represent the public Beta or Live network. Its generated identities and state belong to the local development environment. Start with the [contributor quickstart](docs/developers/QUICKSTART.md) and [node operations guide](docs/developers/RUN_A_NODE.md) before attempting to provision a shared network.

## The economic model

Evechain currently has two distinct vector representations. A wallet's **TokenVector** has three fixed components: transferable token value, non-transferable AuthRatio units, and non-transferable energy. A separate **ResourceVector** schema describes extensible, named resource dimensions such as compute, reputation and access. Those models are not interchangeable, and the generalized resource actions are not yet executable through the Core transition pipeline.

The active lending path derives a deterministic AuthRatio profile from ledger evidence, uses recent external flow and evidence confidence to calculate unsecured capacity, and captures a portion of incoming transfer value for repayment of active loans. Transfer drain fees are reduced by a bounded AuthRatio discount and redistributed under the current resource-reward policy. DeEco economies provide a separate, implemented model for price observations, production, trade, market state and macroeconomic reporting.

Cross-network transport has reached the signed-intent, dual-certificate verification and P2P envelope stage. It is not yet an end-to-end bridge: source escrow, destination acceptance/minting, remote-network configuration and replay-safe supply accounting remain outstanding.

The [economic documentation](docs/economy/README.md) separates these implemented paths from the models and workflows still under development.

## Protocol facts worth knowing

- A network is bound to a shared genesis commitment, network ID, protocol version, signer set and consensus parameters. Nodes must not invent their own genesis when joining an existing network.
- Writes are signed, network-bound operations with unique request IDs and monotonically increasing actor nonces. An accepted HTTP request is not, by itself, proof of finality.
- The default consensus quorum is 6,667 basis points of active signer weight. A quorum certificate binds the proposal, epoch, signer set, state roots and ordered event commitments.
- Ledger history is event-based. Recovery verifies event and consensus WALs against one another and replays certified commits; an unverified tail is not promoted to committed state.
- A TokenVector has three dimensions: [token, auth_ratio_au, energy]. Ordinary transfers move only the token component. The separately modelled ResourceVector is an extensible dimension map, not the current wallet-token transfer representation.
- Transfer drain rates are explicit network policy. An unconfigured scope fails closed instead of silently assuming a fee.
- Web4 is the network protocol as a whole. It models Persons, Entities and independently keyed Agents, with scoped READ, WRITE, OWN and ACT capabilities.

These are descriptions of implemented behavior, not a claim that a production network is already deployed, independently operated or externally audited. Production safety also depends on signer independence, secure key custody, public network configuration, monitoring, backup and tested incident/recovery procedures. See the [decentralisation and security threat model](docs/security/DECENTRALIZATION_THREAT_MODEL.md) for explicit assumptions, outstanding governance/storage work and launch acceptance gates.

## Project status and compatibility

The workspace manifests currently identify the package as 0.2.0; PR #23 is a draft for the next vector-economy increment. The protocol identifier in this branch is `vector-network/2.1.0`. Evebook's compatibility identifiers are `v-langx/1.2.0` and `vectorspace-compiler/1.2.0`. Package versions, protocol versions and compiler compatibility identifiers serve different purposes and must not be changed independently on a running network. Treat the PR as unreleased until it is merged, tagged and passes the repository's release checks.

## License

Evechain-authored code in this repository is licensed under **MIT OR Apache-2.0**, at your option, as described by the repository license files. Vendored and third-party dependencies retain their own copyright notices and license terms. See [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE).
