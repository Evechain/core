# Implementation status — v0.2.1 working branch

This document records the implementation boundary visible in [PR #23](https://github.com/Evechain/core/pull/23), branch `feat/v0.2.1-vector-economy-upgrade`. It is a status snapshot for reviewers and contributors, not a release plan or an assertion that every modelled protocol feature is production-ready.

The PR is still a draft. Package manifests currently identify the workspace as `0.2.0`; the protocol identifier in this branch is `vector-network/2.1.0`. Package version, protocol version and compiler compatibility identifiers are separate compatibility controls.

## Status vocabulary

| Status | Meaning |
|---|---|
| **Implemented** | Core has an executable state transition or read path in this branch. |
| **Partial** | Types, verification or message handling exist, but the complete end-to-end workflow is not present. |
| **Modelled only** | Protocol data structures and/or state registries exist; the corresponding transition and replay path is not wired into Core. |
| **Pending validation** | The code is present, but the relevant CI or local toolchain result has not been confirmed. |

## Implemented protocol areas

| Area | Current implementation | Primary code |
|---|---|---|
| Token accounting | Fixed three-component TokenVector; ordinary transfer moves only token value; non-transferable dimensions are checked; supply conservation is enforced. | `crates/evechain-types/src/token.rs`, `crates/evechain-core/src/token.rs` |
| Transfer costs and allocation | Hierarchy-scoped drain policy; fee recorded in transfer events; versioned resource-reward policy redistributes fees to eligible resource participants and the network reserve. | `crates/evechain-core/src/drain.rs`, `token.rs`, `rewards.rs` |
| Contracts and loans | Contract execution and loan lifecycle/escrow settlement through signed protocol operations. | `crates/evechain-core/src/contracts.rs`, `loans.rs` |
| DeEco | Economy creation, policy, price observations, production, trade, market updates and deterministic macro reporting. | `crates/evechain-core/src/deeco.rs` |
| Ledger and consensus | Event-based state transitions, weighted signer support, quorum certificates, durable event/consensus records and replay/recovery checks. | `crates/evechain-core`, `crates/evechain-consensus`, `crates/evechain-storage` |

## Added or extended in PR #23

| Area | Status | Implementation details |
|---|---|---|
| AuthRatio profile | **Implemented** | Deterministic wallet/token assessment from a rolling 90-day activity and external-flow window, distinct operation types, independent counterparties, repayment history, defaults and evidence confidence. |
| Borrowing power | **Implemented** | Balance- and flow-based unsecured capacity adjusted by AuthRatio and confidence, with existing unsecured exposure deducted. The calculation is available through a read-only API route. |
| AuthRatio drain discount | **Implemented** | Evidence-weighted discount on ordinary transfer drain, capped at 5,000 basis points; score inputs and fee results are replay-visible. |
| Flow capture | **Implemented** | A 10% capture of net incoming value for a normal TransferToken credit, applied to the receiving wallet's active loans in the same token through the existing repayment path. |
| Dual-quorum transport verification | **Implemented as a verifier** | Canonical intent bindings and strict verification of origin and destination commit certificates against their own network contexts. |
| P2P transport envelopes | **Partial** | Gossip message variants exist for intents and certificates. Receiving an envelope does not accept value or execute settlement. |

### AuthRatio policy boundary

AuthRatio is a deterministic consensus-visible calculation. It must not be replaced by an opaque AI inference in the state-transition or consensus path. An AI model may be used off-chain for advisory analysis or to help propose policy changes, but the network must validate explicit, deterministic rules and inputs.

The score and confidence are separate values. The score is not the same field as the non-transferable `auth_ratio_au` component stored in TokenVector. Deterministic calculation improves auditability; it does not make the signal infallible or eliminate incomplete data, strategic behaviour or future defaults.

## Modelled, but not yet executable end to end

The following types and state registries are present in the branch. Their presence does not mean the corresponding user-facing workflows are supported by Core.

| Model | Existing groundwork | Work required before describing it as implemented |
|---|---|---|
| General ResourceVector economy | ResourceDimension, ResourceVector, resource balances and VectorEconomyAction schema. | Wire actions through authorization, state transitions, supply validation, events, replay, API and SDKs. |
| Staking | Stake positions, risk classes, statuses and reward-source labels. | Stake/unstake lifecycle, pool accounting, reward accrual/claim, lock rules, slashing and replay invariants. |
| Projection | Projection position and settlement data types. | Creation, outcome verification, settlement/reconstruction and deterministic gain/loss accounting. |
| Insurance | Insurance pool and claim records. | Funding, premium accounting, eligibility, claim validation, payout limits and loss allocation. |
| Loan-obligation tags | Tag structure with wallet holdings and outstanding amount. | Propagate obligations as affected token units move; define repayment/recovery precedence and prevent duplicate collection. |
| Staker reward streams | Reward-source enum includes lending, drain, projection, inflation, governance, AuthRatio and insurance labels. | Connect each source to a funded, auditable distribution path. Existing transfer-drain allocations are not a staking reward engine. |

The generalized `ResourceVector` is also distinct from the currently active fixed `TokenVector`. The current branch does not yet interpret vector values as Euclidean magnitude/direction or infer exchange value between compute, energy, access and reputation dimensions.

## Cross-network transport: remaining protocol work

The current verifier is a necessary safety component, not a complete bridge. Before token transport can be enabled for value movement, the protocol still needs:

1. source escrow/lock operations that make the origin amount unavailable for further spending;
2. destination acceptance/mint operations tied to the verified origin certificate;
3. a trusted remote-network registry and asset-mapping policy;
4. durable replay reducers, idempotency and retry/recovery rules on both networks;
5. supply-conservation proofs across the two ledgers; and
6. end-to-end P2P coordination and adversarial integration tests.

There is no completed transport NetworkOperation or public transport API route in this branch.

## Validation and release gates

PR #23 is currently a draft. At the time this status was prepared, repository CI had not produced a completed validation result for the branch. Do not interpret this documentation update as evidence that `cargo test`, `cargo clippy`, SDK conformance or deployment checks have passed.

Before merge or release:

- run the repository CI matrix against the final PR head;
- add targeted tests for AuthRatio edge cases, low-confidence profiles, self-controlled counterparties, repayment ordering, fee-rounding and replay parity;
- verify flow-capture rollback and failure atomicity in the complete transfer transition;
- add dual-network integration tests covering wrong signer sets, wrong genesis, expired intents, altered certificate IDs, duplicate/replayed transport and interrupted settlement;
- keep API references, SDK types and examples in sync with the final route and response schemas;
- review all protocol-version, genesis and migration compatibility changes as a coordinated network upgrade.

The authoritative result is the completed CI and release record for the merged commit, not this roadmap or the presence of source files.

## Maintenance rule

Update this page when a feature crosses a real implementation boundary: from schema to transition, from transition to replay validation, and from isolated tests to end-to-end protocol coverage. Keep planned work in a separate section until each layer exists. This prevents roadmap language from being read as an operational guarantee.
