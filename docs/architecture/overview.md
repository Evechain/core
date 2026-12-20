# Architecture overview

This page is a concise map of the running implementation. For the protocol rationale and fuller responsibility boundaries, see the repository [Architecture](../../ARCHITECTURE.md) document.

## Components

| Component | Source | Responsibility |
|---|---|---|
| Shared protocol types | crates/evechain-types | IDs, signatures, canonical data, event/operation and consensus models |
| State machine | crates/evechain-core | State validation, authorization, deterministic transition, execution, replay and reconstruction |
| Consensus engine | crates/evechain-consensus | Membership, proposal checks, signed support, quorum, epochs and equivocation |
| Storage | crates/evechain-storage | Event/consensus WALs, certified checkpoints, transaction metadata, indexes and recovery |
| Node runtime | crates/evechain-node | P2P transport, discovery, lifecycle, signer coordination and synchronization |
| API server | crates/evechain-api | HTTP/WebSocket transport and request middleware |
| CLI | crates/evechain-cli | eve application/developer client |
| Compiler | vendor/evebook | Pinned .vx/.vdx compiler |
| SDKs | sdks/ | Rust, JavaScript, TypeScript, Python and Go API clients |
| Explorer | app/, components/, lib/ | Next.js network and ledger interface |
| Native compatibility | root src/, include/, bindings/ | FFI and native-facing integration surface |

## Authority boundaries

The core state machine is authoritative for accepted operations and resulting state. API handlers parse and route requests; SDKs sign and transport them; the CLI is a client; the Explorer displays network data. None of those interfaces can authorize an operation by itself.

The consensus layer does not merely count arbitrary peer messages. It verifies signer membership and signatures against the proposal's committed network, epoch, signer-set and state context. The storage layer records certified history and verifies that the event stream matches committed proposals.

The standalone evechain-api executable has no attached consensus backend. The API intended for actual network RPC is the server embedded in evechain-node.

## Commit outline

```text
SDK / eve / application
        |
        v
Node HTTP API -> node command and peer coordination
        |
        v
ProtocolEngine stages a deterministic candidate transition
        |
        v
Active signers validate proposal and independently verify execution
        |
        v
Weighted signed support -> quorum certificate
        |
        v
Certified event/consensus persistence -> replayable state
        |
        v
Transaction status, proofs and WebSocket notifications
```

The outline describes responsibilities, not a single synchronous call stack. Exact behavior is in the node lifecycle, protocol engine, consensus validation and storage commit code.

## Important protocol constraints

- The network is bound to genesis, network ID, protocol version, signer membership and consensus parameters.
- The default quorum threshold is 6,667 bps of active signer weight.
- New networks enable Web4; the historical genesis field remains for legacy decoding/replay and is not a casual runtime toggle.
- `TokenVector` is fixed at three dimensions: token, `auth_ratio_au` and energy. Ordinary transfers move only token value. The separate `ResourceVector` schema is extensible but its action set is not yet wired into the Core transition engine.
- AuthRatio score and evidence confidence are deterministic loan/fee inputs; neither is the same field as `auth_ratio_au`.
- `TransferToken` can trigger a 10% net-flow capture for the receiving wallet's active loans. This does not apply to every possible wallet credit.
- Cross-network transport currently has canonical intent/certificate types, strict dual-network verification and P2P envelopes. Escrow, mint/accept transitions and end-to-end replay-safe supply accounting remain future work.
- Drain policy must explicitly define every supported hierarchy scope. Unconfigured scopes fail closed.
- Web4 v1 capability resource scopes are exact Entity resources; rights are distinct, and DENY overrides matching ALLOW.

## Economic subsystems

The core currently combines three distinct economic surfaces:

- **Token and lending state:** fixed TokenVectors, supply checks, hierarchy-based drain, deterministic AuthRatio, unsecured borrowing capacity and transfer-triggered repayment.
- **DeEco:** an implemented economic record model for price observations, production, trades, market changes and derived macro reports.
- **Cross-network transport:** intent binding and dual-quorum certificate verification, with the complete value-movement workflow still outstanding.

The generalized ResourceVector, staking, projection, insurance and loan-obligation structures are protocol groundwork, not currently executable state transitions. See the [economic model guide](../economy/README.md) for the feature boundary and code references.

## External Agent runtime

Core stores and enforces network-side Agent identity, enrollment, assignment and capabilities. Device-side model execution, memory and tool integration are handled by the separate [Evechain Bots project](https://github.com/Evechain/bots). An Agent's local model does not grant network permission.
