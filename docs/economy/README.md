# Evechain's economic model

Evechain treats economic activity as part of the network state. Token balances, transfer costs, lending decisions and economic records are validated by Core and preserved in the same event history as identity, authority and governance changes.

The model is evolving in layers. Some paths are already state-machine operations; others are represented in protocol types but are not yet executable. This guide keeps that boundary visible.

## At a glance

| Area | Current state in this branch |
|---|---|
| Token vectors and transfers | Implemented. Token balances use a fixed three-component vector; only the token component moves in ordinary transfers. |
| Drain and fee allocation | Implemented. Transfer costs are derived from hierarchy scope, can receive an AuthRatio discount and are redistributed under a versioned policy. |
| Loans and AuthRatio | Implemented. The loan engine calculates deterministic, evidence-weighted borrowing capacity and supports transfer-triggered repayment capture. |
| DeEco accounting | Implemented. Economies record price observations, production, trades and market changes, and expose derived macro reports. |
| Cross-network token transport | Partial. Canonical intents, dual-quorum certificate verification and P2P message envelopes exist; the escrow-to-mint workflow is incomplete. |
| General resource vectors, staking, projection and insurance | Model layer only. Types and state registries exist, but the corresponding actions are not connected to the Core transition pipeline. |
| Token-following loan obligations | Model layer only. The obligation record exists; cross-wallet propagation and recovery are not implemented. |

These statuses describe the code on [PR #23](https://github.com/Evechain/core/pull/23), which is a draft branch. They are not a release or deployment guarantee.

## Read by topic

- [Vectors and resource dimensions](VECTORS_AND_RESOURCES.md) — the fixed TokenVector, the extensible ResourceVector schema and the distinction between them.
- [AuthRatio and credit](AUTHRATIO_AND_CREDIT.md) — evidence inputs, score and confidence calculations, borrowing capacity, flow capture and drain discounts.
- [Token transport](TOKEN_TRANSPORT.md) — intent binding, origin/destination certificates, strict verification and the remaining bridge work.
- [DeEco economies](DECO_ECONOMIES.md) — local economic records, policy controls, market state and macro reporting.

## How the economic state is enforced

Economic operations do not form a separate ledger. A supported operation is validated by the Core state machine, staged against the current state, included in a proposal, checked by signers, and made authoritative only when the proposal reaches consensus finality and is durably committed.

This distinction matters when reading the code:

- A type definition describes a possible shape of data.
- A field in `NetworkLedgerState` provides a place to store that data.
- A `NetworkOperation` variant describes a possible request shape.
- An implemented transition, validation and replay path is what makes the request an executable protocol operation.

For the current branch, use `crates/evechain-core/src/transition.rs` and the relevant domain modules to determine what Core actually executes. Do not infer feature completeness from a type or enum alone.

## Shared economic principles

**Deterministic execution.** Values use integer arithmetic and checked operations. Consensus-critical decisions must produce the same result on every validating node.

**Evidence before privilege.** AuthRatio uses ledger history and loan records, with confidence kept separate from the score. It does not rely on an opaque model to decide consensus outcomes.

**Explicit costs.** Transfer drain is based on the sender/recipient hierarchy and network policy. Its treatment is committed with the transfer rather than hidden in an application layer.

**No implied guarantees.** A borrowing-power calculation is not a promise that lender liquidity exists. A price observation is not independent proof of an external price. A transport certificate verifier is not, by itself, a complete bridge. A schema for staking or insurance is not a live pool.

## Primary code locations

| Concern | Code |
|---|---|
| Fixed token vector and drain policy | `crates/evechain-types/src/token.rs` |
| Generic resource and stake-related models | `crates/evechain-types/src/economy.rs` |
| AuthRatio, borrowing power, repayment capture and loan settlement | `crates/evechain-core/src/loans.rs` |
| Token transfer, fee discount and fee distribution | `crates/evechain-core/src/token.rs`, `crates/evechain-core/src/rewards.rs` |
| Economic operation dispatch | `crates/evechain-core/src/transition.rs` |
| DeEco state transitions and macro report | `crates/evechain-core/src/deeco.rs` |
| Transport intent and certificate schema | `crates/evechain-types/src/transport.rs` |
| Dual-network certificate verification | `crates/evechain-consensus/src/transport.rs` |
| P2P transport envelopes | `crates/evechain-node/src/transport.rs` |
| Borrowing-power HTTP route | `crates/evechain-api/src/routes/loans.rs` |
