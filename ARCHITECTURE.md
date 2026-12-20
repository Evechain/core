# Architecture

Evechain Core is the reference implementation of the Evechain Web4 protocol. Its Rust crates define canonical types, state transitions, validation, consensus and durable history. The node coordinates peers and signers. APIs, SDKs, the CLI and Explorer provide interfaces to applications and operators.

This document describes the implementation on the current development branch. It is an engineering guide, not a deployment attestation or a claim that every modeled subsystem is production-complete.

## Architectural rules

1. **Core is authoritative.** Client libraries, APIs and interfaces may submit or display data; they do not grant protocol authority.
2. **Consensus-visible execution is deterministic.** State transitions use canonical inputs and integer arithmetic. A local AI inference or uncommitted external response must not change the result.
3. **A proposal is not committed state.** A valid quorum certificate is required before a candidate transition becomes authoritative.
4. **Committed history must be replayable.** Recovery cross-checks certified proposals and events; an uncertified tail must not be promoted to committed state.
5. **Compatibility is explicit.** Network ID, genesis, protocol version, signer epoch, consensus parameters and compiler compatibility are distinct controls.

## Request-to-commit path

```text
Application / SDK / eve CLI
          | signed request, network ID, request ID and actor nonce
          v
Node HTTP API: authentication, validation and middleware
          v
Node runtime: command handling and proposer coordination
          v
Core transition engine: staged state, authorization and deterministic events
          v
Consensus: proposal verification and weighted signer support
          v
Quorum certificate
          v
Storage: certified event journal, consensus record and checkpoint metadata
          v
Committed state, transaction status, proofs and WebSocket notifications
```

The diagram describes responsibility boundaries rather than a single synchronous call stack. The node lifecycle coordinates admission, staging, proposal publication, support collection and persistence.

### Request admission

Signed operations bind a unique request ID, exact network ID, actor public key, monotonically advancing actor nonce, timestamp and canonical operation payload. SDKs construct canonical signing bytes; the API authenticates and routes the envelope. Specialised endpoints may restrict operation variants; `POST /v1/transactions` is the generic signed-operation route.

### State transition

`crates/evechain-core/src/transition.rs` dispatches `NetworkOperation` variants to domain reducers. The engine stages updates and only commits a successful candidate to the in-memory ledger. A domain reducer may stage a narrower update, emit a domain event and validate its own before/after commitments. This avoids partial state from a multi-step failure.

### Consensus and finality

Proposals bind network/genesis identity, protocol version, epoch, signer-set and consensus-parameter hashes, parent and state commitments, event ordering and signer support. Signers verify the proposed transition and support it with weighted signatures. The default quorum threshold is 6,667 basis points of active signer weight. A certificate records the commit decision and verification context.

For Evebook program submissions, signers independently rebuild compilation from the source and pinned module bundle and re-execute before support. A proposer-supplied execution result is not a substitute.

### Persistence and recovery

`crates/evechain-storage` maintains event and consensus journals, commit metadata, indexes and certified checkpoints. Recovery checks event continuity and cross-references persisted events with certified proposals before replay. Inconsistent committed history fails closed; only a narrowly defined final incomplete WAL fragment may be quarantined. Core replay reducers and reconstruction logic verify that persisted history produces the committed state.

## Crate boundaries

| Package | Responsibility | Key source areas |
|---|---|---|
| `evechain-types` | Shared identifiers, identity, canonical encodings, operations, events, commitments, consensus and domain schemas. | `ids`, `identity`, `canonical`, `operation`, `event`, `commitments`, `consensus`, `token`, `economy`, `transport`, `web4`, `deeco`. |
| `evechain-core` | Authoritative state, authorization, deterministic reducers, program execution, replay and reconstruction. | `state`, `transition`, `validation`, `authorization`, `wallet`, `token`, `loans`, `economy`, `deeco`, `contracts`, `web4`, `governance`, `replay`, `snapshot`, `storage`, `language`. |
| `evechain-consensus` | Proposal validation, signer membership, weighted support and certificates. | `proposal`, `membership`, `eligibility`, `support`, `quorum`, `certificate`, `equivocation`, `round_change`, `transport`. |
| `evechain-storage` | Event and consensus persistence, transaction metadata, checkpoints and recovery. | Database, event, index, snapshot, migration and recovery modules. |
| `evechain-node` | Runtime lifecycle, P2P network, synchronization and signer orchestration. | `lifecycle`, `config`, `peer`, `networking`, `synchronization`, `genesis_assembly`, `transport`, metrics and health. |
| `evechain-api` | HTTP/WebSocket server, request authentication and route handling. | `server`, `authentication`, middleware, rate limits, `routes`, `websocket`. |
| `evechain-ipfs` | Kubo-backed content storage adapter. | Kubo configuration, uploads, retrieval and pin status. |
| `evechain-cli` | `eve` command-line client. | Command parser and developer/operator command modules. |

The root Cargo package additionally exports native library artifacts (`staticlib`, `cdylib` and `rlib`) with C headers and language bindings. The authoritative state machine is implemented in `crates/evechain-core`, not in the native wrapper.

## Economic state

### Legacy token balances

`TokenVector` remains a fixed three-component record: `[token, auth_ratio_au, energy]`. A normal token transfer moves the token component only. The other two components remain with each wallet during that transfer. Token supply and hierarchy-based drain rules are enforced by Core.

### General resource economy

PR #23 adds a parallel `ResourceVector` registry. A `ResourceDimension` has a kind, issuer wallet, maximum and current supply, transferability and integer base-unit valuation. Wallet resource balances are sparse maps of dimension IDs to `u128` values.

`NetworkOperation::VectorEconomy` is dispatched by the Core transition engine to `crates/evechain-core/src/economy.rs`. The reducer supports dimension registration and valuation updates, capped issuance, resource transfer with drain, staking, projections and insurance. It stages changes, emits an economic event containing before/after state hashes, and has a deterministic replay reducer. Resource dimensions have not replaced TokenVector and are not supported by the existing token lending engine.

### Staking, projections and insurance

Stakes escrow either a token or a registered resource asset. Five risk classes define early-exit penalties; unstaking has a seven-day cooldown; rewards are explicitly funded; slashing requires an active signer. Projection positions escrow assets and can be settled after their committed time by an active signer, subject to a maximum-loss bound. Insurance pools accept provider capital, sell exposure-bound coverage and pay claims only within coverage, verified exposure and available reserve.

These reducers do not create automatic inflation, a shared lending liquidity book, an independent oracle or guaranteed investment returns.

### AuthRatio and loan obligations

AuthRatio is a deterministic wallet/token evidence profile. Its score and confidence influence unsecured borrowing capacity and the ordinary token-drain discount. It is not the TokenVector `auth_ratio_au` balance field.

Loan-obligation tags track funded/drawn loan exposure by wallet. Principal and accrued-interest increments update the tag; transfers propagate a proportional tag to the recipient and drain-reward recipients; repayment releases tag holdings; and a lender-authorised `recover` action can recover currently held tagged value after default. Event replay checks the tag movements.

### DeEco

DeEco records price observations, production, trade, market state and policy under a scoped economy record. Macro reports are deterministic calculations over committed records. Consensus can prove which authorised actor submitted a report; it cannot independently prove the external price or production claim.

### Cross-network transport

Transport intent data binds source/destination network IDs and genesis commitments, token and wallet references, amount, nonce and expiry. The consensus transport module verifies an origin commit certificate and destination acceptance certificate against the respective network signer contexts. The node includes P2P gossip variants.

The complete value-movement path is not implemented: there is no source escrow/lock transition, destination acceptance/mint transition, trusted remote-network registry, replay-safe settlement reducer or cross-network supply-conservation proof. The current transport layer must not be used as a live bridge.

## API and client boundary

The network API is hosted by `evechain-node`, using the router and handlers in `evechain-api`. The standalone API executable does not attach a live consensus backend. SDKs, CLI and Explorer are clients; they cannot override Core authorisation or consensus. See [HTTP API](docs/reference/HTTP_API.md) and [Repository guide](docs/REPOSITORY_GUIDE.md).

## Version and migration discipline

Package versions, protocol identifiers, compiler compatibility identifiers and genesis commitments are separate. Changes to canonical serialisation, signature domains, operation schemas, state roots, signer rules, storage formats or replay logic require explicit compatibility review and tests. Do not silently reinterpret old state or change TokenVector dimensions in a running network. Introduce versioned migrations and deterministic replay coverage before activation.
