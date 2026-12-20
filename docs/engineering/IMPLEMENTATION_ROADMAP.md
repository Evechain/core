# Implementation status — v0.2.1 development branch

This document records the implementation boundary visible in [PR #23](https://github.com/Evechain/core/pull/23), branch `feat/v0.2.1-vector-economy-upgrade`. It is a code-status guide for reviewers and integrators, not a release attestation, audit report or deployment guarantee.

The PR is a draft. Workspace package manifests currently identify the package line as `0.2.0`; the protocol compatibility identifier is `vector-network/2.1.0`. Package versions and protocol/compiler identifiers are distinct compatibility controls.

## Status vocabulary

| Status | Meaning |
|---|---|
| **Implemented** | An executable transition or read path is connected to Core dispatch and replay in this branch. This does not imply deployment or full external integration. |
| **Partial** | A necessary subset exists, but the end-to-end workflow is incomplete. |
| **Deferred integration** | The core operation exists, but a wider marketplace, liquidity, oracle, governance or infrastructure integration does not. |
| **Pending validation** | The code is present; the relevant CI or adversarial integration result must be confirmed on the exact reviewed commit. |

## Implemented areas

| Area | Current behavior | Main code |
|---|---|---|
| Token accounting | Fixed TokenVector, transfer-scope drain, supply checks and non-transferable dimension invariants. | `types/src/token.rs`, `core/src/token.rs` |
| ResourceVector economy | Dimension registration/valuation, capped issuance, transferable-resource movement, drain and supply conservation. | `types/src/economy.rs`, `core/src/economy.rs` |
| Economic event replay | Atomic state changes, before/after economic hashes and deterministic re-execution. | `core/src/economy.rs`, `core/src/replay.rs` |
| Staking | Escrow, five risk classes, seven-day cooldown, early-exit penalties, funded rewards and signer-authorised slashing. | `core/src/economy.rs` |
| Projections | Escrow, time gate, bounded loss, signer-authorised result and outcome hash. | `core/src/economy.rs` |
| Insurance | Provider contributions, coverage, premium accounting, provider reward claims and bounded payouts. | `core/src/economy.rs` |
| Loan obligations | Tags created from funded/drawn amounts and interest, transferred proportionally, released on repayment and recoverable after default. | `core/src/loans.rs`, `core/src/replay.rs` |
| AuthRatio/credit | 90-day event evidence, independent flow, loan outcome, stake/projection history, heartbeat participation, confidence and capacity. | `core/src/loans.rs` |
| DeEco | Scoped economy state, price observations, production, trade, policy and macro report. | `core/src/deeco.rs` |
| vContract integration | A declared `vector_economy` action invokes the same deterministic reducer inside the contract transition. | `core/src/contracts.rs` |
| Economic read APIs | Wallet vectors, dimensions, stakes, projections, pools, coverages, obligations and AuthRatio profiles. | `api/src/routes/economy.rs`, `loans.rs` |

## Incomplete or deferred

### Cross-network token transport

The branch has canonical transport intents and digests, strict verification of source and destination commit certificates against each network's own signer context, and P2P gossip variants. It does **not** yet implement:

1. Source escrow/lock that prevents the origin amount from being spent again.
2. Destination acceptance/mint bound to a verified source lock.
3. A trusted remote-network registry and governed asset mapping.
4. Durable replay reducers, idempotency and interrupted-transfer recovery on both networks.
5. Cross-network supply-conservation proofs and end-to-end adversarial tests.

There is no completed transport NetworkOperation or public settlement API route. Do not use this implementation as a bridge or transfer production assets on the basis of certificate verification.

### Other boundaries

- Resource dimensions are not eligible for the existing loan underwriting or obligation-tag engine; lending remains on the legacy token asset.
- Stakes are escrowed and can earn explicitly funded rewards, but stake assets are not deployed through a shared lending liquidity book and stake amounts are not consensus validator weight.
- `StakeRewardSource` labels do not activate automatic inflation, interest, projection-profit or protocol-wide funding.
- Projection outcomes are committed by an active signer; no built-in oracle, computation marketplace or independent external outcome verifier is present.
- TokenVector and ResourceVector remain parallel schemas pending a versioned migration.
- DeEco observations and production records are authorised submissions, not independent proof of real-world prices or output.
- AuthRatio is deterministic and auditable but remains a heuristic; AI is advisory and off-chain.

## Validation gates

Before merge or release, verify completed checks on the exact final commit:

- Rust workspace formatting, check, tests and Clippy.
- Separate Evebook compiler tests and vendor sync check.
- Cross-language canonical/signature parity for all supported SDKs.
- Vector-economy tests for issuer permissions, supply cap, drain, arithmetic boundaries, escrow, early exit, reward rounding, signer-only actions, insurance coverage/claims and replay.
- Loan-obligation tests for tag creation, fee/reward propagation, repayment release, borrower-first recovery, insufficient holder balance and replay parity.
- Dual-network adversarial cases for wrong network/genesis/signers, phases, expiry, digest tampering, duplicates and interrupted settlement.
- Multi-node acceptance, restart/recovery, SDK compatibility and Explorer checks.
- Compatibility review for protocol version, genesis, persisted state, SDK packages and operator configuration.

See [Testing strategy](TESTING_STRATEGY.md) and `.github/workflows/`. Queued, skipped or partial jobs are not a successful validation. The authoritative record is the completed workflow and release status for the target commit.

## Maintenance rule

Mark a feature Implemented only when its type, transition, authorisation, state commitment, event, replay and relevant API/client behavior agree. Mark it Partial when a critical end-to-end step is missing. Keep external markets, oracle systems and deployment integrations separate from reducer-level implementation status.
