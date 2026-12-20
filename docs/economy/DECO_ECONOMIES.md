# DeEco economies

DeEco is Evechain's on-ledger model for recording and evaluating economic activity within a defined network scope. It combines price observations, production records, trade activity, market state and configurable policy limits in a single versioned economy record.

It is distinct from the fixed TokenVector balance model and from the broader ResourceVector, staking and insurance structures.

## Economy structure

A `DeEcoEconomy` is anchored to:

- a Space and, optionally, a Region;
- a base token;
- a treasury wallet and a reserve wallet;
- an owner public key;
- a policy object;
- consumer-price and producer-price baskets.

The economy record also carries price observations, production records, trade records, market state, timestamps and a version.

## Recorded economic activity

| Record | What it represents |
|---|---|
| Price observation | A submitted consumer and producer price for a token, associated with an observer wallet and reporting public key. |
| Production record | Reported output quantity and value, intermediate-input value, sector, producer wallet and calculated value added. |
| Trade record | Commodity and currency tokens, seller and buyer wallets, quantity, unit price, gross value, trade direction and any applicable tariff or levy. |
| Market state | Demand, supply and indicative price indices, plus the most recently recorded shock. |

A price observation is a signed, ledger-recorded report from an authorized actor. Consensus can establish who submitted the record and that it was committed; it cannot independently establish that the reported market price or production event is true in the external world.

## Policy controls

The DeEco policy model includes:

- import and export permissions;
- import tariff and export levy rates;
- a minimum reserve ratio;
- a target inflation rate;
- a maximum price-shock threshold;
- a maximum credit-to-GDP ratio;
- a minimum number of price reporters;
- an optional maximum trade value;
- blocked token and counterparty-economy sets.

Rates are represented in basis points and validated against their permitted range. Basket entries identify a token, a weight and a base price. CPI and PPI are derived from the corresponding configured baskets and submitted observations.

These fields are policy inputs and protocol constraints. They do not create an external central bank, autonomous monetary authority or independent oracle.

## Operations

DeEco state is changed through signed network operations:

| Operation | Purpose |
|---|---|
| `CreateDeEcoEconomy` | Create the economy, bind its scope and wallets, and set its policy and price baskets. |
| `RecordDeEcoPriceObservation` | Record a consumer/producer price observation. |
| `RecordDeEcoProduction` | Record output, inputs and value-added activity. |
| `DeEcoTrade` | Record a domestic, import or export trade. |
| `DeEcoOpenMarket` | Apply the configured market open/close action. |
| `DeEcoMarketShock` | Record a demand or supply shock within policy limits. |
| `UpdateDeEcoPolicy` | Replace the policy for an existing economy under normal authorization and consensus. |

These operations use the same signed request, validation and consensus path as other Core state transitions. They are not a separate off-chain ledger.

## Macro report

Core derives a `DeEcoMacroReport` from the committed economy and network state. The report includes, where the available data supports calculation:

- CPI and PPI indices and their changes;
- nominal and real GDP;
- exports, imports and trade balance;
- tariff and levy revenue;
- global and local circulating money supply;
- reserve balance and reserve ratio;
- outstanding and overdue credit;
- defaulted-loan count and credit-to-GDP ratio;
- market count and data-quality notes.

Some values may be absent when the required input data is not available. Consumers should preserve the report's data-quality indicators and avoid presenting a missing value as zero.

The report is a deterministic calculation over ledger records. It does not independently verify reported output, external prices or the real-world identity of a counterparty beyond the protocol's authorization records.

## API

The node API exposes read routes:

```http
GET /v1/deeco
GET /v1/deeco/{economy_id}
GET /v1/deeco/{economy_id}/report
```

Create and update operations are submitted through the signed transaction interface using the relevant `NetworkOperation` variants.

## Scope boundary

DeEco accounting is an implemented Core state-machine subsystem. It remains distinct from the ResourceVector registry and its `VectorEconomy` operations, from escrowed staking/projection/insurance positions, and from token-based loan-obligation tracking. These systems share the ledger, event, consensus and replay boundaries but do not automatically convert assets or economic records between models. See [Vectors and resources](VECTORS_AND_RESOURCES.md), [Staking, projections and insurance](STAKING_PROJECTIONS_AND_INSURANCE.md) and [Loan obligations](LOAN_OBLIGATIONS.md).

## Code references

- `crates/evechain-types/src/deeco.rs` — policy, baskets, records, economy and macro-report types.
- `crates/evechain-core/src/deeco.rs` — state transitions and report calculation.
- `crates/evechain-api/src/routes/deeco.rs` — read API handlers.
- `crates/evechain-types/src/operation.rs` — DeEco operation definitions.
- `docs/reference/OPERATIONS.md` — signed operation payloads.
