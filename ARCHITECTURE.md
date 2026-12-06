# Architecture

This document describes the implementation boundaries in this repository. The [architecture reference](docs/architecture/overview.md) provides a component map; [Web4 protocol foundation](docs/web4/WEB4_PROTOCOL_FOUNDATION.md) describes the protocol's identity and capability model.

## Execution path

    Application / CLI / SDK / Explorer
                  |
                  v
           evechain-api
       HTTP, WebSocket, request
       decoding and API boundary
                  |
                  v
          evechain-node
       P2P, synchronization,
       proposal and signer runtime
                  |
                  v
        evechain-consensus
       proposal validation, signer
       support and quorum finality
                  |
                  v
           evechain-core
       authoritative validation,
       state transitions and replay
                  |
                  v
          evechain-storage
       durable events, commit records,
       snapshots and recovery

The diagram shows primary responsibility flow, not a deployment topology.

## Rust workspace

- **crates/evechain-types** defines canonical protocol types, identifiers, events, operation envelopes and shared serialization models.
- **crates/evechain-core** owns the authoritative network state machine, authorization, validation, transitions, ledger replay and deterministic reconstruction.
- **crates/evechain-consensus** validates proposals and signer support, maintains membership and verifies quorum certificates and finality.
- **crates/evechain-storage** persists event and consensus commit history, snapshots and recovery metadata.
- **crates/evechain-node** runs the network node, P2P transport, synchronization, signer lifecycle and runtime coordination.
- **crates/evechain-api** exposes the node backend through HTTP and WebSocket routes.
- **crates/evechain-cli** builds the eve command-line executable.
- **The root evechain package** retains the compatibility library interface and native C-facing artefacts.

The Cargo workspace includes the root package, the protocol crates and the Rust SDK. The vendored Evebook compiler and Python native binding are separate path dependencies/build targets; see Cargo.toml and the relevant package manifests for the exact workspace boundaries.

## Clients and presentation

- **SDKs** in sdks/{rust,javascript,typescript,python,go} provide client identity, canonical signing, request construction, API access and protocol helpers. They do not become consensus authorities.
- **Native bindings** in bindings/node and bindings/python expose Rust functionality to those runtimes. They are distinct from the higher-level network client SDKs.
- **Evebook / Vector Language** is supplied by the pinned vendor/evebook dependency. The compiler and language source remain versioned independently from the protocol crates.
- **Explorer** lives in app/, components/ and lib/. It reads network state through its server/API integration; it is not a ledger implementation.
- **Deployment** assets live in deploy/, with example configuration in config/ and provisioning/validation tools in scripts/.

## Authority and persistence

Network writes are signed and pass through node-side validation and the protocol state machine. Authorization, nonce/replay checks and operation semantics are not delegated to the frontend. Consensus determines whether a proposed state transition reaches finality. Durable commit records and event history support restart recovery, replay and state-root verification.

The separation between these components is intentional: changes to wire types, state transitions, consensus commitments, storage format or replay semantics need coordinated tests and compatibility review across the SDKs.

## Web4

Web4 is the Evechain network protocol, not a second network layered on top of it. It models Persons, Entities, Agents, Participants and Nodes alongside Spaces, Regions, Wallets, Tokens, Contracts and network events. Entity access is expressed through separate READ, WRITE, OWN and ACT capabilities, with deny-by-default authorization.

New genesis creation enables Web4. The historical web4_enabled field remains part of legacy genesis decoding and replay. Editing that field or changing an environment variable is not a network migration. A deployed legacy network needs a separately reviewed, quorum-authorized migration procedure.

The device-side V-SAA runtime is not implemented in this repository. Core implements the network-side entity, agent, assignment and capability primitives; model inference and device-side agent runtime behavior are external.

## Change boundaries

Changes should follow the existing ownership boundaries. Do not move state transition logic into SDKs or Explorer handlers. Do not bypass consensus or persistence to make an API response appear successful. For cross-layer changes, update the Rust implementation, protocol tests, SDK parity vectors, API/CLI integration and documentation together.
