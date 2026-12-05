# Architecture

This guide describes the implementation in this repository. It separates the protocol's authoritative state from the services and tools that submit requests to it.

## System model

Vector Network is the Web4 network. Web4 is not a sidecar service or application tier: its principal model, Entity registry, Agent assignments, capability grants and signed operations are part of the same protocol state machine as the rest of the network.

The system has one authoritative state-transition implementation in Rust. Other languages provide client libraries, tooling or presentation. They do not independently implement authoritative ledger transitions.

## Execution and trust flow

~~~mermaid
flowchart TD
    SRC[".vx / .vdx source"] --> LANG["v-langx frontend"]
    LANG --> COMPILED["Compiled program and module commitments"]
    CLIENT["SDK / vn CLI / application"] --> API["HTTP and WebSocket API"]
    COMPILED --> API
    API --> ENGINE["vnetwork-core"]
    ENGINE --> TYPES["vnetwork-types"]
    ENGINE --> PROP["Staged proposal and ordered events"]
    PROP --> CONS["vnetwork-consensus"]
    CONS --> SIGNERS["Eligible independent signers"]
    SIGNERS --> QC["Quorum certificate"]
    QC --> STORE["vnetwork-storage"]
    STORE --> WAL["Event WAL + consensus WAL + certified checkpoint"]
    WAL --> RECOVERY["Verification, replay and recovery"]
    NODE["vnetwork-node"] <--> PEERS["P2P peers"]
    NODE --> API
    NODE --> ENGINE
    NODE --> CONS
    NODE --> STORE
    API --> SDK["SDKs / CLI / Explorer clients"]
~~~

The principal request path is:

1. A client creates a canonical request and signs it with the key appropriate to the operation.
2. The API verifies the request envelope, payload binding and signature before passing the request to the node backend.
3. The core checks network identity, nonce/replay constraints, caller authority and operation preconditions.
4. The operation is applied to staged state. A failed operation does not publish a partially changed state.
5. The node creates and signs a proposal that binds the operation scope, ordered events and pre/post state roots.
6. Eligible signers validate the proposal and return phase-bound support. The consensus layer checks membership, weight, proposal commitments and equivocation rules.
7. Once the required weighted quorum is reached, a certificate is verified and the commit is persisted.
8. Nodes replicate committed records. Event replay and state-root verification allow a node to detect divergent history during recovery or explicit verification.

An HTTP success response is not, by itself, a proof of finality. Applications should inspect the resulting transaction/program status and the certificate-backed commit state before treating an operation as final.

## Workspace responsibilities

### Canonical protocol types — crates/vnetwork-types

This crate defines the shared representation used by the core, consensus, storage, API, node and SDKs: identifiers, key material and envelopes, identities, authorizations, canonical serialization, events, operations, commitments, consensus structures and Web4 records.

The canonical representation is a protocol boundary. Changes to serialized fields, signing payloads, enum variants or hash domains can affect compatibility and must be reviewed as protocol changes.

### Authoritative state machine — crates/vnetwork-core

This crate owns the state model and transition rules. Its modules cover:

- genesis configuration, state roots and transaction receipts;
- participant challenge and enrollment, identity and scope authorization;
- signed request validation, nonce reservation and replay protection;
- Spaces, Regions, Wallets, token supply, transfers and drain calculations;
- contracts and loans;
- Web4 Persons, Entities, Agents, assignments and capability grants;
- Vector Language compilation integration, program staging and verification;
- event application, replay equivalence, ledger proof checks, snapshots and reconstruction.

The transition path validates preconditions and applies an operation to a staged copy before replacing the caller-visible state. Do not add alternate state mutation paths in API handlers, SDKs or Explorer code.

### Consensus and finality — crates/vnetwork-consensus

The consensus crate manages signer membership and epochs, proposer selection, proposal support, phase tracking, round changes, equivocation evidence, quorum construction, certificate verification and synchronization helpers.

The configured quorum is expressed in basis points of active signer weight. The protocol's default is 6,667 basis points. The certificate is bound to the proposal's network ID, genesis commitment, protocol version, height, round, epoch, signer-set hash, consensus-parameter hash, parent commitment, state roots, operation scope and ordered event commitments.

A signer is not simply a node with an API endpoint. Signer authority comes from the committed signer set and its key. Node, participant and signer identities have different purposes and must not be conflated.

### Durable state — crates/vnetwork-storage

Storage keeps the information required to verify and recover committed state. The implementation includes:

- **events.wal** for the ordered event history;
- **consensus_commits.wal** for proposals and their quorum certificates;
- pending and committed transaction markers under **wal_tx/**;
- certified checkpoints, transaction/program records and entity indexes;
- migrations and recovery logic.

Recovery checks that the configured genesis matches the stored network, verifies the event chain, verifies proposal and certificate metadata, checks the parent/state-root chain, and requires the event WAL to align exactly with events committed by the consensus log.

A checkpoint is an acceleration and recovery artifact, not permission to ignore the certified commit history. Routine health probes use bounded checks; the full integrity audit is an explicit, more expensive operation.

### Node runtime — crates/vnetwork-node

The node crate assembles the engine, consensus, storage and API backend into a running network participant. It manages startup and shutdown, node identity, peer discovery, transport, gossipsub, request/response synchronization, replication, signer execution, health reporting and metrics.

The configured node kind and signer settings matter. A full node may store state and participate in P2P without being a signer. A bootstrap seed helps peers discover the network and is not automatically a signer.

The implementation uses libp2p transports and behaviours including TCP, Noise, Yamux, Identify, Kademlia, GossipSub, request/response, relay and AutoNAT. The exact supported behavior is defined by the node crate and its current dependency features.

### API service — crates/vnetwork-api

The API provides versioned HTTP routes and a WebSocket event stream. It is an interface to an attached node backend, with request-size limits, CORS handling, request tracing and rate limiting. TLS can terminate in the API server or at an explicitly configured, trusted reverse proxy.

The standalone vnetwork-api executable is deliberately different from a running network node. Without an attached node backend it operates in standalone-language-only mode and reports itself as not healthy/not ready for network operation. Ledger reads and writes that require a node return NODE_UNATTACHED. Run vnetwork-node for the full network service.

### Client and presentation surfaces

- **crates/vnetwork-cli** builds the vn command-line application.
- **sdks/rust**, **sdks/javascript**, **sdks/typescript**, **sdks/python** and **sdks/go** provide client implementations.
- **bindings/node** and **bindings/python** expose selected native helpers; **include/v_kernelx.h** is the C interface header for the root compatibility library.
- **app/**, **components/** and **lib/** provide the Next.js Explorer and its server-side API proxy.

These surfaces must use the same canonical request formats and authorization rules. They do not become alternate sources of ledger truth.

## Web4 principal and authority model

The protocol distinguishes five commonly encountered identities:

| Concept | Role |
| --- | --- |
| Person | Human principal associated with a participant |
| Entity | Owned or controlled subject, such as a personal workspace, organisation, DAO or project |
| Agent | Independently keyed machine principal |
| Participant | Membership/enrollment identity within a network |
| Node | Infrastructure identity for a running network process |

A Web4-enabled participant join atomically provisions a Person, a personal Entity and a personal Agent whose key is initially pending, along with the initial assignment record. An Agent cannot act until it has an enrolled Ed25519 key with proof-of-possession, a valid Entity assignment and effective capabilities.

The four rights are independent:

- **READ** permits inspection within the granted scope.
- **WRITE** permits specific state or metadata changes.
- **OWN** permits ownership and lifecycle actions within the authority held.
- **ACT** permits only explicitly allowed operations and constraints.

Authorization is deny-by-default. Ownership does not automatically imply ACT. An Agent cannot grant itself authority. Current Web4 resource scopes are exact Entity scopes; wildcard or inferred scopes are not part of the current implementation. Delegation is constrained by the parent grant's scope, rights, operation set, depth, expiry and amount limits.

See [Web4 Protocol Foundation](docs/web4/WEB4_PROTOCOL_FOUNDATION.md) for the detailed rules and migration boundary.

## Vector Language and deterministic execution

The pinned vendor/vectorspace package is v-langx 1.2.0. It provides the Vector Language frontend: source loading, lexing, parsing, semantic checks, import resolution and deterministic compilation of .vx programs and .vdx modules.

The language frontend is not a ledger, signer or authorization authority. The core validates and stages compiled operations. For program submission, the proposal carries the source bundle and relevant commitments so signers can independently verify the source, compiler/version metadata, imports and resulting execution before supporting the proposal.

.vx is the executable program format. .vdx is a reusable declarative module format with a more restricted set of allowed statements. The implementation's token value has three dimensions—token quantity, AuthRatio and Energy—but ordinary transfer operations move the token-quantity dimension only. The other dimensions are governed through protocol operations; do not describe the current implementation as allowing arbitrary three-dimensional transfers.

vendor/vectorspace is excluded from the main Cargo workspace and synchronized through the repository's vendor-maintenance script. Do not modify the pinned frontend as an incidental part of an unrelated protocol change.

## Events, commitments and recovery

The protocol uses several related commitments for different purposes:

- canonical serialization binds protocol objects to stable bytes;
- event hashes and parent references bind the ordered event history;
- proposal digests bind the proposed state transition and its metadata;
- quorum certificates bind signer support to a specific proposal;
- state roots commit the deterministic ledger state;
- replay verification checks that the event history reconstructs the expected state.

Storage coordinates a pending record, event WAL append, consensus WAL append, committed marker and certified checkpoint. Recovery verifies the exact alignment between the committed proposals and event WAL before accepting reconstructed state. A mismatch is a storage-integrity failure, not something to repair by editing the logs manually.

## Compatibility surfaces

The root Cargo package is vnetworkx; its library is v_kernelx and it preserves a legacy/FFI-facing interface in src/. The network protocol implementation is split into the crates/ workspace listed above. Do not mistake the root library name or the historical src/ module tree for a second authoritative network engine.

The vendor/vectorspace tree is separately versioned and pinned. The SDK directories are source implementations in this repository; their presence should not be read as a promise that every package has been published to every package registry.

## Design rules for changes

Changes that affect protocol state, canonical serialization, hashes, signatures, authorization, consensus, persistence or replay must be treated as protocol changes. They should include:

1. A short statement of the invariant being changed and why.
2. Core tests for allowed and rejected transitions.
3. Authorization, replay and state-root regression coverage where applicable.
4. Consensus, recovery and multi-node coverage when the change crosses those boundaries.
5. Cross-language parity tests for any shared wire format, signing payload or SDK behavior.
6. Documentation updates describing the implemented behavior and compatibility implications.

Keep service presentation and client convenience code outside the authoritative state machine. Never weaken a safety check or CI job to make a change pass.
