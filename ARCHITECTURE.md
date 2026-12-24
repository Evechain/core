# Evechain Core architecture

Evechain Core is the reference implementation of the Evechain network protocol. The repository contains canonical protocol types, deterministic state transitions, weighted BFT consensus, durable event/commit storage, node networking, HTTP/WebSocket APIs, SDKs and the Explorer.

This document describes implemented boundaries at the current branch. It distinguishes a wire type or read model from an end-to-end production capability.

## Authority and request path

A state-changing request is signed by its actor and bound to the target network, request identity and nonce. The node validates the envelope, and the core validates the operation and authorization against staged state. The deterministic reducer produces events and a candidate state; consensus signers independently verify the proposal and its commitments; durable commit storage records the accepted history. API routes, SDKs and the Explorer are interfaces to this path, not independent authorities.

The principal Rust boundaries are:

| Component | Responsibility |
|---|---|
| `crates/evechain-types` | Canonical protocol, identity, operation, event, authorization, consensus and transport types |
| `crates/evechain-core` | State validation, authorization, reducers, economic operations, replay and migration |
| `crates/evechain-consensus` | Signer membership, proposal/support verification, equivocation evidence and quorum certificates |
| `crates/evechain-storage` | Event and consensus commit logs, checkpoints, indexes and recovery |
| `crates/evechain-node` | Peer networking, gossip, synchronization, signer coordination and lifecycle |
| `crates/evechain-api` | HTTP/WebSocket routes and request middleware |
| `sdks/` and `bindings/` | Rust, JavaScript, TypeScript, Python and Go client integrations |

## Economic state and balances

A wallet address may hold multiple token IDs and shared network resources. Token-specific holdings and shared resource balances are currently represented by separate state stores. The wallet account endpoint combines them into a convenient snapshot; that snapshot is a read model, not a canonical single-ledger record. Locked positions, escrows, consumed resources and loan-obligation tags are distinct accounting concepts and must not be double-counted as liquid balances.

The economic action reducer stages changes before committing them. Debit paths must enforce actor authority, wallet permissions, asset policy, amount limits and supply invariants at the point of mutation. A helper or API snapshot does not replace these transition-time checks.

## Protocol compatibility

The current development branch targets `vector-network/2.2.0` and retains `vector-network/2.1.0` for historical replay. The release manifest and migration descriptor are in `crates/evechain-types`. Upgrade scheduling, activation and migration validation are explicit protocol operations. Peers currently fail closed when their protocol/network identity is incompatible; this is not a complete mixed-version negotiation scheme.

Protocol version changes, canonical encodings, signature domains, amount semantics, replay formats and persisted-state migrations require coordinated compatibility review and tests across activation boundaries.

## Web4 authority

Person, Entity and Agent identities, assignments and capability grants are protocol state. Possession of a key, local Agent runtime or model response does not itself confer authority. The node validates enrolled actors, scoped permissions and relevant capability grants. Device-side Agent execution is maintained separately from this repository.

## Cross-network transport status

This branch includes signed transport-intent/certificate types and a verifier for origin and destination quorum certificates. The node validates and observes transport gossip, but the complete source-lock, destination-credit, replay protection, timeout/refund and cross-network supply state machine is not implemented. These message envelopes are not a live bridge and must not be used to move production value.

## Verification boundaries

A successful compile or isolated unit test is not a production-readiness claim. Economic changes need failure-atomic authorization tests, replay and supply invariants. Networking changes need hostile-input, duplicate, backpressure, retry and restart tests. Protocol upgrades need old/new decode coverage, deterministic migration and mixed-version/replay tests. See [the economic lifecycle reference](docs/engineering/economic-action-lifecycle.md), [wallet accounting reference](docs/architecture/wallet-accounting.md), [contributing guide](CONTRIBUTING.md) and [security policy](SECURITY.md).
