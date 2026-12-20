# Evechain economic model

Economic state is part of the Evechain ledger. Token balances, resource dimensions, loan records, stake positions, projection outcomes, insurance pools and DeEco records are validated by Core and committed through the same consensus and storage path as identity and governance changes.

The model contains several related but distinct representations. This guide identifies what is executable in the PR #23 branch and which wider integrations remain incomplete.

## Implementation status

| Subsystem | Status on this branch | Boundary |
|---|---|---|
| Legacy token balances and TokenVector | Implemented | Fixed three-component record; ordinary transfers move token value only. |
| Resource dimensions and ResourceVector | Implemented | Dimension registration/valuation, capped issuance, transfer with drain and supply-conservation checks are wired into Core transition and replay. |
| AuthRatio and borrowing power | Implemented | Deterministic evidence score/confidence, borrowing-capacity calculation and bounded token-drain discount. |
| Transfer-triggered repayment | Implemented | 10% of net incoming TransferToken value is applied to eligible active loans in deterministic maturity order. |
| Loan-obligation tags | Implemented | Tags follow token transfers and drain-reward allocations; repayment releases exposure; lender recovery is available after default. |
| Staking and funded rewards | Implemented | Escrow, risk classes, unbonding, penalties, explicit reward funding/claims and signer-authorised slashing. |
| Projection positions | Implemented | Escrow, settlement time, bounded loss, signer-authorised outcome and deterministic outcome hash. |
| Insurance | Implemented | Provider capital, cover against eligible loan/projection exposure, premium accounting and bounded claims. |
| DeEco | Implemented | Scoped price observations, production, trade, market policy and deterministic macro reports. |
| Cross-network token transport | Partial | Canonical intents, dual-quorum certificate verification and P2P message envelopes; no complete source-lock/destination-accept flow. |

These labels describe code paths, not a deployment, audit or guarantee of economic performance. PR #23 remains a draft development branch. Check the latest PR and workflow records before relying on it.

## Topic guides

- [Vectors and resource dimensions](VECTORS_AND_RESOURCES.md) — TokenVector and ResourceVector semantics, valuation, issuance, transfer and supply rules.
- [AuthRatio and credit](AUTHRATIO_AND_CREDIT.md) — evidence, score, confidence, borrowing capacity, flow capture and fee discount.
- [Loan obligations](LOAN_OBLIGATIONS.md) — tag lifecycle, proportional transfer propagation, repayment release and default recovery.
- [Staking, projections and insurance](STAKING_PROJECTIONS_AND_INSURANCE.md) — escrow, lock periods, reward funding, signer settlement and insurance claims.
- [DeEco economies](DECO_ECONOMIES.md) — policy, observations, production, trade and macro reporting.
- [Token transport](TOKEN_TRANSPORT.md) — dual-network intent/certificate model and missing bridge operations.

## How an economic operation becomes ledger state

State-changing economic requests are signed `NetworkOperation` values. The generalized economy uses the outer `VectorEconomy` operation with a nested `VectorEconomyAction`. Core validates and applies the action to staged state, performs permission and arithmetic checks, emits a domain event with pre/post economic-state commitments and commits only on success. Replay reconstructs the action, checks the event context and pre-state hash, re-executes the reducer and verifies the resulting hash.

A type defines a serializable shape; a state field provides storage; an operation variant defines a request; an executable transition, authorisation, event and replay path make it a supported protocol action. Do not infer feature maturity from a type or enum alone.

## Shared principles

- **Deterministic arithmetic:** quantities are integers; consensus-visible calculations must be reproducible on every validating node.
- **Explicit authority:** issuer, wallet and active-signer requirements are checked in Core, not only in a client or route.
- **Committed evidence:** a profile or report is reproducible from ledger records, but a submitted observation is not independent proof of an external fact.
- **No implied return or liquidity:** borrowing capacity does not reserve lender funds; funded rewards are not automatic yield; signer settlement is not an oracle; insurance depends on available assets.
- **Separate representations:** TokenVector, ResourceVector and DeEco records do not automatically convert between one another.

## Primary code locations

| Concern | Source |
|---|---|
| Token and resource schemas | `crates/evechain-types/src/token.rs`, `economy.rs` |
| Operation schema | `crates/evechain-types/src/operation.rs` |
| State registries/root | `crates/evechain-core/src/state.rs` |
| Resource, stake, projection and insurance reducers | `crates/evechain-core/src/economy.rs` |
| Operation dispatch and replay | `crates/evechain-core/src/transition.rs`, `replay.rs` |
| AuthRatio, loans and obligations | `crates/evechain-core/src/loans.rs` |
| DeEco | `crates/evechain-core/src/deeco.rs` |
| Transport model/verifier/P2P | `crates/evechain-types/src/transport.rs`, `crates/evechain-consensus/src/transport.rs`, `crates/evechain-node/src/transport.rs` |
| Read APIs | `crates/evechain-api/src/routes/economy.rs`, `loans.rs`, `server.rs` |
