# Evechain Core

[![CI](https://github.com/Evechain/core/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Evechain/core/actions/workflows/ci.yml) [![SDK validation](https://github.com/Evechain/core/actions/workflows/publish-sdks.yml/badge.svg?branch=main)](https://github.com/Evechain/core/actions/workflows/publish-sdks.yml) [![License](https://img.shields.io/badge/License-MIT%20OR%20Apache--2.0-blue.svg)](LICENSE)

**Evechain Core is the reference implementation of the Evechain Web4 network protocol.** It brings identity, ownership, authority, economic state, deterministic execution and distributed coordination into one verifiable ledger. The implementation is led by Rust and is accompanied by language SDKs, the Evebook compiler, a command-line client, native bindings and a web Explorer.

Core is a protocol implementation, not a set of independent services. Shared types define the wire and state model; the state machine defines accepted operations; consensus establishes which proposed state becomes authoritative; and storage preserves certified history so nodes can recover and replay it. APIs and SDKs expose those rules but do not replace them.

> **Development status:** the vector-economy and dual-quorum transport work is being developed in [PR #23](https://github.com/Evechain/core/pull/23). The pull request is a draft, not a published release. Cross-network certificate verification is not a live token bridge. See the [implementation status](docs/engineering/IMPLEMENTATION_ROADMAP.md) before relying on a feature.

## Start here

| Goal | Documentation |
|---|---|
| Integrate an application with an existing network | [Developer quickstart](docs/developers/QUICKSTART.md) |
| Choose a client library | [SDK guide](docs/sdk/README.md) |
| Understand protocol boundaries | [Architecture](ARCHITECTURE.md) |
| Navigate the source tree | [Repository guide](docs/REPOSITORY_GUIDE.md) |
| Operate a node | [Run a node](docs/developers/RUN_A_NODE.md) |
| Understand economic state | [Economic model](docs/economy/README.md) |
| Integrate the HTTP/WebSocket API | [API reference](docs/reference/HTTP_API.md) |
| Submit signed operations | [Operation reference](docs/reference/OPERATIONS.md) |
| Write .vx programs and .vdx modules | [Evebook and Vector Language](docs/language/README.md) |
| Operate or recover a network | [Operations manual](docs/operations/README.md) |
| Review security assumptions | [Security policy](SECURITY.md) and [threat model](docs/security/DECENTRALIZATION_THREAT_MODEL.md) |
| Contribute | [Contributing](CONTRIBUTING.md) and [Code of Conduct](CODE_OF_CONDUCT.md) |

## Architecture at a glance

| Component | Location | Responsibility |
|---|---|---|
| Shared protocol types | `crates/evechain-types` | IDs, identities, signatures, canonical data, operations, events, consensus and domain schemas. |
| Authoritative state machine | `crates/evechain-core` | Genesis, authorization, validation, deterministic transitions, contracts, loans, Web4, replay and reconstruction. |
| Consensus | `crates/evechain-consensus` | Signer membership, proposal checks, weighted support, quorum certificates, epochs and equivocation evidence. |
| Durable storage | `crates/evechain-storage` | Event and consensus journals, commit metadata, indexes, snapshots and recovery checks. |
| Node runtime | `crates/evechain-node` | P2P networking, peer coordination, synchronization, signer lifecycle and embedded network API. |
| HTTP/WebSocket API | `crates/evechain-api` | Request authentication, middleware, route handlers and event streaming. |
| IPFS adapter | `crates/evechain-ipfs` | Kubo RPC integration, content addressing and replicated pinning. |
| CLI | `crates/evechain-cli` | `eve` developer and operator commands. |
| Evebook compiler | `vendor/evebook` | Pinned compiler and language frontend for .vx programs and .vdx modules. |
| SDKs | `sdks/` | Rust, JavaScript, TypeScript, Python and Go clients. |
| Explorer | `app/` | React-based network and ledger interface for Cloudflare deployment. |
| Native integration | `src/`, `include/`, `bindings/` | C-compatible library surface and language bindings. |

The complete directory and crate map is in the [Repository guide](docs/REPOSITORY_GUIDE.md).

## How a write becomes authoritative

An application submits a signed, network-bound operation through a language SDK or the node API. The node authenticates the request and stages the operation through Core. Core validates permissions and protocol invariants, applies the deterministic transition and produces events and candidate commitments. Active signers verify the proposal context and contribute weighted signatures. After the required quorum is reached, the certificate and event history are durably committed. Nodes reconstruct authoritative state from that certified history.

The default quorum threshold is 6,667 basis points of active signer weight. A successful HTTP response is not, by itself, proof of finality. Applications that require settlement assurance should inspect transaction status and the corresponding certificate/state root.

## Use an existing network

Application developers usually do not need to clone this repository, run a node or operate a validator. Obtain the HTTPS endpoint, network ID, compatible protocol release and membership requirements from the network operator. Use the SDK for the application's language so canonicalisation, signing and nonce handling match the protocol.

| Language | Package | Install |
|---|---|---|
| Rust | `evechain-sdk` | `cargo add evechain-sdk@0.2.0` |
| JavaScript | `@evechain/sdk` | `npm install @evechain/sdk@0.2.0` |
| TypeScript | `@evechain/ts-sdk` | `npm install @evechain/ts-sdk@0.2.0` |
| Python | `evechain-sdk` | `python -m pip install evechain-sdk==0.2.0` |
| Go | `github.com/evechain/core/sdks/go` | `go get github.com/evechain/core/sdks/go@v0.2.0` |

These examples reflect the currently versioned 0.2.0 SDK line. Check package registries and release notes before pinning dependencies. Installing a package does not enroll an identity or grant network permissions.

TypeScript connection example:

```ts
import { ClientIdentity, EvechainClient } from "@evechain/ts-sdk";

const endpoint = process.env.EVECHAIN_ENDPOINT;
const networkId = process.env.EVECHAIN_NETWORK_ID;

if (!endpoint || !networkId) {
  throw new Error("EVECHAIN_ENDPOINT and EVECHAIN_NETWORK_ID are required");
}

const identity = ClientIdentity.generate("example-service");
const client = new EvechainClient(endpoint, identity, networkId);

const network = await client.connect();
const participant = await client.join(["NETWORK"]);
console.log({ network: network.network_id, participant });
```

This example creates an in-memory identity and is only a starting point. Production applications must persist identity material securely and reconstruct the same identity after restart. Use an operating-system credential store, KMS, HSM or equivalent secret-management boundary. See [Identity and key custody](docs/developers/IDENTITY_AND_KEY_CUSTODY.md).

## Build and test Core

The root Cargo manifest defines the Rust workspace and `rust-toolchain.toml` pins the toolchain. From the repository root:

```sh
cargo check --workspace --all-targets --all-features
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

The vendored Evebook compiler and Python binding have separate manifests and are not root-workspace members. When changing them, run their checks explicitly:

```sh
cargo check --manifest-path vendor/evebook/Cargo.toml --all-targets
cargo test --manifest-path vendor/evebook/Cargo.toml
bash scripts/sync-evebook.sh --check
```

For a local multi-node development sandbox:

```sh
./scripts/sandbox-up.sh
./scripts/health-check.sh
./scripts/sandbox-down.sh
```

The sandbox is development infrastructure, not a public Beta or Live deployment. Do not reuse its generated keys or state in production. See [Testing strategy](docs/engineering/TESTING_STRATEGY.md) and [Run a node](docs/developers/RUN_A_NODE.md).

## Explorer development

The Explorer is a separate application under `app/`. From that directory:

```sh
bun install --frozen-lockfile
bun run dev
bun run lint
bun run typecheck
bun run build
```

Deployment commands and Cloudflare configuration are documented in [app/README.md](app/README.md). A successful local build does not prove that a remote Worker or production backend is deployed.

## Economic subsystems in this branch

Economic state is committed through the same protocol path as identity and governance state. Several distinct representations and maturity boundaries must remain visible:

| Area | Current implementation | Boundary |
|---|---|---|
| Token accounting | Fixed `TokenVector`: token, `auth_ratio_au`, energy. Ordinary transfers move token value only. | `auth_ratio_au` is not the calculated AuthRatio credit score. |
| Resource vectors | Registered dimensions, integer balances, issuance, transfers, drain accounting and supply checks. | `ResourceVector` is a parallel model, not a migration of legacy `TokenVector`. |
| Staking | Escrowed positions, risk classes, unbonding, funded rewards and signer-authorised slashing. | Funding is explicit; there is no automatic inflation or protocol-wide yield schedule. |
| Projections | Escrowed positions and deterministic, time-gated settlement with bounded loss. | An authorised signer commits the outcome; there is no independent oracle. |
| Insurance | Capital contributions, purchased cover, premiums, provider rewards and bounded claims. | Payouts depend on coverage rules, verified exposure and available pool assets. |
| AuthRatio and lending | Deterministic evidence profile, confidence-adjusted capacity, bounded drain discount and transfer-triggered repayment capture. | Underwriting and loan obligations still use the legacy token asset. |
| Loan obligations | Tags follow token transfers and drain-reward allocations; default recovery can target tagged holdings. | Tags are ledger accounting records, not arbitrary wallet seizure. |
| DeEco | On-ledger price observations, production, trades, policy and derived macro reports. | A committed observation proves submission/authorisation, not external market truth. |
| Cross-network transport | Canonical intents, strict dual-quorum certificate verification and P2P gossip envelopes. | Source locking, destination acceptance/mint, remote registry and complete replay/supply conservation are not implemented. It is not a bridge. |

See the [economic model guide](docs/economy/README.md) for operation semantics and source references.

## Compatibility and release status

The workspace manifests currently identify packages as version `0.2.0`; the v0.2.1 work in PR #23 remains under review. The protocol compatibility identifier is `vector-network/2.1.0`. Evebook compiler and language compatibility identifiers are maintained separately. Package versions, protocol versions, genesis commitments and compiler identifiers are different compatibility controls and must not be changed independently on a running network.

Do not infer end-to-end support from a type definition, route handler or P2P message alone. Use the [implementation status guide](docs/engineering/IMPLEMENTATION_ROADMAP.md) to distinguish executable operations from partial scaffolding and deferred integrations.

## Project policies and documentation

- [Documentation index](docs/README.md) · [Repository guide](docs/REPOSITORY_GUIDE.md) · [Architecture](ARCHITECTURE.md)
- [Contributing](CONTRIBUTING.md) · [Code of Conduct](CODE_OF_CONDUCT.md) · [Security](SECURITY.md) · [Support](SUPPORT.md)

## License

Evechain-authored code is offered under **MIT OR Apache-2.0**, at your option. See [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE). Vendored and third-party components retain their own notices and license terms.
