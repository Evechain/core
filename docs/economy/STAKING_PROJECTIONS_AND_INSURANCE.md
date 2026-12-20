# Staking, projections and insurance

The vector-economy implementation adds deterministic state transitions for escrowed stake positions, time-gated projection positions and reserve-backed insurance coverage. These operations are committed through Core. They do not create automatic yield, external investment markets or guaranteed capital protection.

## Asset and escrow model

Stake, projection and insurance positions use `EconomicAsset`, which can identify either a legacy token or a registered ResourceVector dimension. The selected asset must exist and wallet permissions must allow each movement.

| Escrow purpose | Deterministic wallet identifier |
|---|---|
| Stake principal | `stake_escrow::{stake_id}` |
| Projection principal | `projection_escrow::{projection_id}` |
| Insurance pool assets | `insurance_escrow::{pool_id}` |

These are protocol accounting destinations, not ordinary user-controlled wallets.

## Staking lifecycle

`CREATE_STAKE` moves a positive asset amount from the owner's wallet into stake escrow and records the owner, asset, risk class, lock duration, unlock time, status and version. The actor needs the wallet's `Send` authority for that asset.

Five risk classes define early-exit penalties:

| Risk class | Penalty |
|---|---:|
| `SAFE` | 1% |
| `LENDING` | 2% |
| `PROJECTION` | 5% |
| `VALIDATOR` | 10% |
| `INSURANCE` | 2.5% |

`REQUEST_UNSTAKE` requires an Active position and owner `Send` authority. An early request calculates the pending penalty, forfeits currently accrued unclaimed rewards and increments the early-exit counter. The position moves to `UNSTAKING`.

All requests have a seven-day cooldown. `COMPLETE_UNSTAKE` is rejected until the recorded `withdrawable_at_ms` has arrived. When it succeeds, the remaining principal is returned and the penalty is moved to the reserve. The final status is `UNSTAKED` or `SLASHED` when a penalty was applied.

## Funded rewards

`FUND_STAKE_REWARDS` moves an explicit funding amount from a wallet into the reward escrow for eligible active positions of the same asset and risk class. Rewards are not minted by this operation.

The allocation weight is:

```text
months = min(floor(lock_duration_ms / 30 days), 12)
weight = stake_amount * (10,000 + months * 2,500)
```

Positions are allocated in stable stake-ID order. Integer shares use the relative weight and the final eligible position receives the rounding remainder so the funded amount is fully allocated. Each allocation carries a `StakeRewardSource` label such as `LENDING_INTEREST`, `DRAIN_FEES`, `PROJECTION_PROFIT`, `INFLATION_ALLOCATION`, `GOVERNANCE`, `AUTH_RATIO_INCENTIVE`, `INSURANCE_PREMIUM` or `OTHER`. The label is attribution metadata; it does not prove that the named external revenue stream is active.

`CLAIM_STAKE_REWARDS` requires a positive accrued amount and the owner's `Receive` permission. It transfers rewards from the matching escrow, updates claimed totals and clears the accrued-by-source entries. Early unstaking forfeits currently unclaimed accrued rewards.

`SLASH_STAKE` is restricted to an active network signer and an active position. The amount cannot exceed the stake remaining in escrow. The slashed amount is moved to the validator-slashing reserve and the position's slashed total is advanced. This operation does not yet make stake amount a source of consensus voting weight.

## Projection positions

`CREATE_PROJECTION` requires a unique ID, existing asset and payout wallet, positive principal and future settlement time. The actor needs `Send` permission. Principal is moved into projection escrow, and the position records its maximum loss in basis points.

`SETTLE_PROJECTION` requires an active network signer and a still-active position whose committed settlement time has arrived. Loss cannot exceed principal or the configured maximum-loss percentage. Core returns principal minus loss from escrow to the owner. Any declared gain is transferred from the named payout wallet to the owner. The position records gain, loss, outcome tag and deterministic outcome hash.

The outcome hash commits the signer's submitted settlement result. It does not independently verify an external event, market price or computation. There is no native oracle or marketplace that automatically attests projection outcomes in this branch; a gain also requires sufficient assets in the payout wallet.

## Insurance pools and coverage

`CREATE_INSURANCE_POOL` creates a pool for a token or resource asset and fixes coverage and premium rates in basis points. The owner requires `ManageKeys` permission for the relevant asset. The pool must be funded before it can pay claims.

`CONTRIBUTE_INSURANCE` moves the provider's asset into pool escrow and records the contribution; the provider needs `Send` permission.

`PURCHASE_INSURANCE_COVERAGE` supports two reference types:

| Reference | Eligible exposure | Insured wallet |
|---|---|---|
| `LOAN_DEFAULT` | Active, non-defaulted loan in the pool's token; exposure is calculated from disbursed principal, accrued interest, repayments and previously recovered obligations. | Loan lender. |
| `PROJECTION_LOSS` | Active projection in the same asset. | Projection owner. |

Coverage is bounded by the configured percentage of eligible exposure. Duplicate cover for the same risk reference in one pool is rejected. The pool must have sufficient unencumbered capital after active coverage and provider-reward liabilities are accounted for.

The premium is calculated with upward integer rounding from `coverage_amount * premium_bps / 10,000`. Half is accrued pro rata to capital providers using their contribution weights; the other half remains in the pool as loss reserve.

`CLAIM_INSURANCE` requires an active matching cover. A loan-default claim requires the loan to be defaulted and the insured wallet to be the lender. A projection claim requires a settled projection with a non-zero loss and the insured wallet to be the projection owner. Payout cannot exceed remaining purchased cover, verified remaining exposure or available pool escrow. Claim IDs are unique within the pool.

`CLAIM_INSURANCE_PROVIDER_REWARDS` lets a provider withdraw no more than its accrued reward amount, subject to the provider's `Receive` permission and available pool escrow.

## Read APIs

| Method | Path | Data |
|---|---|---|
| GET | `/v1/economy/stakes` | Stake positions. |
| GET | `/v1/economy/projections` | Projection positions. |
| GET | `/v1/economy/insurance-pools` | Pool records. |
| GET | `/v1/economy/insurance-coverages` | Purchased cover. |
| GET | `/v1/economy/dimensions` | Resource dimensions. |
| GET | `/v1/economy/loan-obligations` | Loan-obligation tags. |

These routes are snapshot reads. State changes are signed `VectorEconomy` actions submitted through `POST /v1/transactions`; see the [operation reference](../reference/OPERATIONS.md).

## Boundaries

- Reward funding is explicit. A source label does not activate automatic inflation, lending-interest or protocol-wide distribution.
- Stakes are escrowed but are not deployed through a shared lending liquidity book or integrated into consensus signer weight.
- Projection settlement is signer-authorised and deterministic, not independently oracle-verified.
- Insurance claim limits protect the state machine against claims beyond recorded cover/exposure/reserves; they do not guarantee future pool solvency.
- The stake/projection/insurance asset model can handle resource dimensions, but the current loan underwriting and loan-obligation engine is token-only.

## Source

`crates/evechain-types/src/economy.rs` defines the schemas; `crates/evechain-core/src/economy.rs` contains the reducers; `crates/evechain-core/src/state.rs` commits registries; `crates/evechain-api/src/routes/economy.rs` and `server.rs` expose the read routes.
