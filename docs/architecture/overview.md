# Architecture overview

Evechain Core is a Rust-led network implementation with a node runtime, BFT consensus, durable storage, a versioned API, client SDKs and a Next.js Explorer. This guide identifies the responsibilities and entry points for each subsystem.

## Request and commit path

1. An application, CLI or SDK constructs a request and signs it using the appropriate client identity.
2. The HTTP API validates and decodes the request and forwards it to the node backend.
3. The node coordinates peer synchronization, protocol execution, proposal handling and signer participation.
4. The protocol core validates authorization and operation semantics and produces the candidate state transition.
5. Consensus verifies proposal commitments, signer support and quorum-certificate/finality rules. Signers use the protocol implementation to validate the proposed result.
6. Storage records committed event and consensus data. Recovery and replay rebuild state from the durable history.

The node coordinates these components; this is not a strict call-order diagram. Exact execution and persistence ordering is defined by the node, core, consensus and storage implementations.

## Workspace components

| Component | Source | Responsibility |
|---|---|---|
| Protocol types | crates/evechain-types | Canonical identifiers, events, operation models and shared serialization |
| Protocol core | crates/evechain-core | Authoritative state, validation, authorization, transitions, replay and reconstruction |
| Consensus | crates/evechain-consensus | Proposals, signer membership, support, equivocation checks and quorum certificates |
| Storage | crates/evechain-storage | Durable event/commit history, snapshots, indexes and recovery |
| Node | crates/evechain-node | Lifecycle, P2P transport, peer synchronization and signer runtime |
| API | crates/evechain-api | HTTP/WebSocket server and route handlers |
| CLI | crates/evechain-cli | The eve command-line client |
| Root compatibility library | src/, include/ | Compatibility crate and native C interface |
| Compiler dependency | vendor/evebook | Pinned Evebook/Vector Language compiler |
| Client SDKs | sdks/ | Rust, JavaScript, TypeScript, Python and Go API clients |
| Native bindings | bindings/ | Node.js and Python bindings over Rust |
| Explorer | app/, components/, lib/ | Next.js network interface and server-side API integration |

## Authority boundaries

The Rust state machine owns protocol transitions. API handlers, SDKs, CLI tools and Explorer components are clients or presentation layers; they must not introduce alternative validation or authoritative ledger state. Network writes remain subject to signatures, membership, authorization, replay protection and consensus.

The consensus and storage layers have distinct responsibilities. A proposal is not a committed event merely because an HTTP request was accepted. Applications should inspect transaction state, finality and proofs as appropriate to the operation.

## Web4

Web4 is the Evechain network protocol as a whole. It models Persons, Entities, Agents, Participants and Nodes alongside Spaces, Regions, Wallets, Tokens, Contracts and network events. Entity access is expressed through separate READ, WRITE, OWN and ACT capabilities, with deny-by-default authorization.

New genesis creation enables Web4. The historical web4_enabled field remains part of legacy genesis decoding and replay. Editing that field or changing an environment variable is not a network migration. A deployed legacy network needs a separately reviewed, quorum-authorized migration procedure.

Agent execution is maintained separately in [Evechain Bots](https://github.com/Evechain/bots). Core implements the network-side Person, Entity, Agent, assignment and capability primitives; Bots provides device-side Agent execution, model adapters, local memory and host integration.

## Build and test boundaries

The Cargo workspace contains the root compatibility package, protocol crates and Rust SDK. The vendored Evebook compiler and Python native binding have their own manifests and are not ordinary Cargo workspace members.

CI validates Rust across Ubuntu, Windows and macOS; cross-language parity; the Explorer; four-node acceptance; and Beta/Live deployment readiness. See [Contributing](../../CONTRIBUTING.md) and [the CI workflow](../../.github/workflows/ci.yml) before changing a protocol boundary.
