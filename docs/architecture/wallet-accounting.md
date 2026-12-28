# Wallet and asset accounting

This document is the canonical description of the wallet-facing balance model in protocol v2.2.0.

## Address and asset identity

A wallet ID identifies one address. It is not a token ID and it is not a resource-dimension ID. One wallet can hold any number of fungible token assets and the shared network resources registered for that network.

A token asset is identified by its `TokenEntity.token_id`. Its holding is keyed by the pair `(token_id, wallet_id)`. A shared resource is identified by its `ResourceDimension.dimension_id`; its holding is keyed by `wallet_id`.

The native `token` resource dimension is the network numeraire used to quote resource markets. It is not an alias for all `TokenEntity` assets. Token-ID holdings and the native numeraire are therefore separate asset namespaces.

## Canonical wallet read model

`WalletAccountSnapshot` is the wallet-address projection exposed by:

- `GET /v1/wallets/:wallet_id/account`
- `GET /v1/wallets/:wallet_id` (the legacy response includes the same `account` projection)
- `GET /v1/wallets/:wallet_id/vector` (legacy vector-oriented response)

The snapshot contains:
- `token_balances`: map from TokenId to symbol and exact decimal-string amount;
- `native_token_balance`: the network numeraire held in the shared resource ledger;
- `shared_resources`: wallet-wide Compute, Energy and AuthRatio quantities;
- `locked_positions`: positions in stake, projection, loan-collateral, market-order and insurance-provider escrows;
- `loan_obligations`: tagged obligations carried by assets held by the wallet; and
- source versions and valuation time.

All u128 amounts in the public snapshot are decimal strings so JavaScript clients do not lose integer precision.

The snapshot is a read model, not a second mutable balance store. Reducers continue to write the ledger's asset-specific maps, and the snapshot combines those namespaces without adding them together. In particular, the old non-token coordinates of a per-token `TokenVector` are exposed only as `legacy_token_components`; they are not included in `shared_resources`.

## Public and private wallet reads

Unauthenticated wallet discovery and balance reads are public only when the
wallet belongs to a region whose committed visibility is explicitly
`public`. A missing region or visibility record is private by default.
`GET /v1/wallets` lists only these public-region wallets; wallet detail,
account, reputation and vector GET routes reject private wallets.

Private wallet, loan and reputation reads use POST on the corresponding route with a
`SignedWalletViewRequest`. Its Ed25519 signature binds the network ID, wallet
ID, resource name (`DETAILS`, `ACCOUNT`, `REPUTATION`, `VECTOR`,
`LOAN_DETAILS`, `AUTH_RATIO` or `BORROWING_POWER`), actor
public key, request ID, nonce and timestamp under the
`evechain/wallet-view/v1` domain. Requests older than five minutes, future
dated requests, wrong-resource signatures, and signatures for another network
or wallet are rejected. The signer must hold an active wallet `View`
permission at read time; owner authority is checked by the same wallet
permission model. Revocation and key expiry therefore take effect on the next
read. These read requests are non-mutating; replaying a valid request does not
create ledger state or extend its five-minute validity.

## Free, locked, reserved and consumed value

Free token/resource balances are the values in the applicable asset balance record. Value moved to an escrow wallet is no longer free in the source wallet. The wallet snapshot identifies the corresponding committed position where the owning position record provides an unambiguous owner:

| Accounting bucket | Account family / source record | Meaning |
|---|---|---|
| Free | Wallet account | Spendable amount in the asset's authoritative balance record |
| Loan collateral | `escrow::loan_…` / `VLoanEntity` | Collateral held for the borrower's loan |
| Locked position | `stake_escrow::…` / `StakePosition` | Principal committed to a stake while Active or Unstaking |
| Locked position | `projection_escrow::…` / `ProjectionPosition` | Principal held for an active projection |
| Reserved | `resource_market_escrow::…` / `ResourceMarketOrder` | Sell quantity or buy-side quote held for an open order |
| Escrow | `escrow::…`, `insurance_escrow::…` | Contract value or insurance capital/claim backing |
| Reserve | `reserve::…`, `stake_rewards::…` | Network/resource reserve and funded reward accounts |
| Ghost custody | `ghost_custody::…` | Value held by the explicit ghost-custody mechanism |
| Consumed | `ResourceDimension.total_consumed` | Permanently retired Compute/Energy; not an outstanding balance |
| Burned | Token supply events | Token quantity permanently removed from outstanding supply |

Loan-obligation tags are returned separately. They annotate assets as encumbered by a loan obligation but do not create a second balance or debit. A client must not subtract tagged holdings twice from the liquid amount; recovery uses the committed tag and actual balance together.

Insurance coverages, claims and reward accruals are policy liabilities, not wallet balances. Contract escrow is reported by the contract API and is not attributed to a wallet unless the contract state records an unambiguous wallet owner.

Consumed resource units are tracked in `ResourceDimension.total_consumed`. They are not spendable balances. Lifetime resource issuance is derived exactly as `total_supply + total_consumed`: `total_supply` is outstanding supply, while `total_consumed` is permanently retired Compute/Energy. The `max_supply` ceiling applies to this lifetime amount, so consuming units does not reopen issuance capacity. Transfers and escrow/reserve movements do not change either total. Token burns, reserve allocations and escrow balances remain in token supply accounting and must not be counted as wallet free balance.

## Supply invariants

`verify_all_economic_supply_conservation` checks every registered token and resource dimension. The verifier is called at the staged network-operation boundary and during event replay.

For a token asset, the supply report separates free wallet balances, loan collateral, locked stake/projection positions, market-order reservations, contract/insurance escrow, reserves and ghost custody. For a shared resource, the same non-overlapping account classes are reported separately. All classes sum exactly once to outstanding supply; permanently consumed resources are accounted for separately and outstanding plus consumed units cannot exceed the lifetime issuance ceiling. Unknown accounts, arithmetic overflow, inconsistent embedded account IDs or a bucket mismatch fail the staged transition or replay.

The account snapshot does not replace these invariants. It is an explanation/read interface over the ledger, and its locked-position annotations must never mint, debit or alter supply.

## Legacy token-vector coordinates

The token-vector wire type retains its historical Compute, Energy and AuthRatio coordinates because old token events and persisted records must remain replayable. They remain scoped to that TokenId and are never silently reinterpreted as shared wallet resources.

The mutable accounting source is keyed by the asset namespace, not just by the displayed dimension name:
- `TokenBalanceRecord` at `(TokenId, WalletId)` is authoritative for that token's four legacy vector coordinates. Its Token coordinate is reconciled with `TokenEntity.total_supply`; its legacy Compute, Energy and AuthRatio coordinates are reconciled with that token's recorded initial vector.
- `ResourceVectorBalance` at `WalletId` is authoritative for wallet-wide registered resource dimensions. Each dimension is reconciled with its own `ResourceDimension.total_supply` and consumed-supply record.

Consequently, an Energy coordinate in a token-scoped legacy vector and the wallet's shared Energy resource are distinct balances with distinct issuance records. The same applies to Compute and AuthRatio. Supply verification checks both namespaces independently and the network-wide verifier requires both to pass; a wallet snapshot exposes the legacy coordinates separately rather than summing them into shared resources.

Protocol v2.2.0 does not merge those legacy per-token coordinates into the shared resource registry. Such a merge would need an explicit, supply-preserving migration policy for issuance authority, unit valuation, max supply, transferability, existing escrows and historical event replay. Until such a migration is scheduled and tested, the compatibility coordinates must be displayed separately and must not be double-counted with wallet-shared resources.

## Loan obligations and recoverable backing

A loan obligation is partitioned into two distinct amounts. `holdings` are
transferable token units currently carrying that loan's obligation and may be
eligible for deterministic recovery. `unbacked_amount` is debt that is not
represented by transferable units, including accrued interest and tagged
units lost to transfer fees. The invariant is:

`sum(holdings) + unbacked_amount = outstanding_amount`.

Across all active loans for the same token and wallet, total tagged holdings
must never exceed the wallet's current token balance. Repayment releases
backed holdings first (borrower first, then deterministic wallet ordering)
and then reduces unbacked debt. Recovery can only seize backed token holdings;
it cannot claim that interest or burned units exist as tokens.

During v2.1 historical replay, reducers retain the original tag semantics so
legacy event state roots remain reproducible. The v2.2 activation migration
normalizes old tags in deterministic due-date/loan-ID order against actual
wallet balances, assigns each token unit to at most one obligation, and moves
excess exposure into unbacked debt. The exact normalization report is included
in the activation event.

## Program and transaction projections

Public program lookup exposes source and compiled hashes plus lifecycle
metadata, not source bytes, imported module source, execution parameters,
outputs or certificates. The original submitter can retrieve the complete
program record using a short-lived signature over the network and exact
program ID. Public transaction lookup similarly returns receipt metadata
only; operation JSON, event references and validation errors require a
short-lived signature from the transaction's original actor. This keeps
private operation details out of public indexes without preventing the
submitter from retrieving their own complete record.
