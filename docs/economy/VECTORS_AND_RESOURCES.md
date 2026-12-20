# Token vectors and resource dimensions

Evechain currently has two vector representations. They share an integer-oriented design but have different schemas and execution paths. They must not be treated as interchangeable.

## TokenVector: established token balances

`TokenVector` is the fixed three-component record `[token, auth_ratio_au, energy]`.

| Component | Meaning | Ordinary transfer behavior |
|---|---|---|
| `token` | Spendable token amount. | Debited from sender and credited to recipient, less configured drain. |
| `auth_ratio_au` | Non-transferable AuthRatio-unit balance component. | Remains with the wallet. |
| `energy` | Non-transferable protocol energy component. | Remains with the wallet. |

All components are unsigned protocol integers. The fixed shape is part of the existing token schema and must not be changed without a versioned protocol migration.

The `auth_ratio_au` balance component is not the calculated AuthRatio profile used by lending and drain policy. That profile exposes a score and evidence confidence in basis points; see [AuthRatio and credit](AUTHRATIO_AND_CREDIT.md).

## ResourceVector: extensible named dimensions

`ResourceVector` is a parallel registry-backed representation. A wallet stores a sparse map of dimension IDs to unsigned integer quantities.

A `ResourceDimension` records its ID, kind (`CURRENCY`, `COMPUTE`, `ENERGY`, `REPUTATION`, `ACCESS` or `CUSTOM`), issuer wallet, maximum and current supply, transferability, integer `unit_value_base`, creation metadata and version. `ResourceVectorBalance` binds a vector to a wallet with an update timestamp and version.

Amounts use integer arithmetic. The vector is not a floating-point coordinate system and Core does not infer convertibility between different resource kinds.

## Magnitude and direction

`ResourceVector::magnitude_base_units` computes the sum of `amount × unit_value_base` for all registered dimensions. Multiplication and summation are checked; an unknown dimension or unusable valuation prevents a valid magnitude.

`direction_bps` expresses each dimension's share of total base-unit value in basis points. Dimensions are processed in canonical key order, and the final lexical dimension receives the rounding remainder so the output totals 10,000 bps. A zero-value vector has no directional share.

The valuation is a committed issuer-controlled protocol input. It is not a market quote or oracle and does not prove that a resource can be exchanged at that value.

## Executable actions

Resource changes are nested inside a signed `NetworkOperation::VectorEconomy` request:

```json
{
  "op": "VectorEconomy",
  "payload": {
    "action": {
      "action": "REGISTER_DIMENSION",
      "payload": {
        "dimension_id": "compute",
        "kind": "COMPUTE",
        "issuer_wallet_id": "wallet_issuer",
        "max_supply": 1000000,
        "unit_value_base": 2,
        "transferable": true
      }
    }
  }
}
```

The SDK supplies the signed request envelope; the actor signature does not belong inside the operation payload.

| Action | Effect | Principal checks |
|---|---|---|
| `REGISTER_DIMENSION` | Registers kind, issuer, supply cap, transferability and positive valuation. | Issuer wallet exists; actor has issuer `ManageKeys`; ID is new. |
| `UPDATE_DIMENSION_VALUATION` | Updates the dimension's integer base-unit valuation. | Dimension exists; actor has issuer `ManageKeys`; value remains valid. |
| `ISSUE_RESOURCE` | Issues units to an existing wallet. | Actor has issuer `ManageKeys`; positive amount; supply cap not exceeded. |
| `TRANSFER_RESOURCE` | Moves a transferable resource between wallets. | Sender `Send`, allowed recipient receive policy, configured drain and supply checks. |

## Transfer accounting

A resource transfer validates the dimension and wallets, checks transferability, sender `Send` permission and recipient receive policy, then derives the hierarchy scope and configured drain. The sender is debited by the gross amount; the destination receives the net amount and the resource reserve receives the fee. The dimension's total supply is unchanged and checked against the aggregate resource balances.

This path uses the configured drain policy directly. Do not assume the token-transfer AuthRatio discount or every TokenVector reward-allocation rule is also applied to ResourceVector transfers.

## Atomicity and replay

`NetworkLedgerState` stores resource dimensions and balances alongside stakes, projections, insurance pools/coverages and loan-obligation tags. Populated economic registries are part of the canonical state root.

`apply_vector_economy_action` validates the request, applies the reducer to staged state, calculates an economic pre-state hash and emits a `vector_economy` event with the resulting commitment. The state is replaced only if the reducer succeeds. Replay reconstructs the action, validates network/event binding, checks the pre-state hash, re-executes the same reducer and verifies the post-state hash.

vContracts can invoke the same inner reducer through a declared `vector_economy` contract action. The operation is part of the enclosing staged contract transition and rolls back if the enclosing transition fails.

## Wallet vector API

```http
GET /v1/wallets/{wallet_id}/vector
```

The response separates legacy token balances from resource amounts. It includes `currency`, `resources`, `token_components`, `resource_magnitude_base_units`, `resource_direction_bps` and an update timestamp when one exists. Large integer quantities are represented as decimal strings to preserve the full unsigned range. A missing magnitude should remain `null`, not be displayed as zero.

## Invariants and boundaries

1. TokenVector remains exactly three dimensions for this protocol version.
2. Ordinary token transfer moves only the token component.
3. Resource quantities are integer amounts keyed by registered dimension IDs.
4. Issuance respects `max_supply`; transfers preserve resource total supply.
5. Only an authorised issuer wallet key may manage dimension metadata or issue resource units.
6. Non-transferable resource dimensions cannot be moved through `TRANSFER_RESOURCE`.
7. Issuer valuation is a protocol input, not an independently verified market price.
8. ResourceVector has not replaced TokenVector; unification requires a versioned migration.
9. Resource dimensions are not eligible for the existing loan underwriting/loan-obligation path.
10. The transport verifier does not implement resource escrow or destination minting.

## Code references

- `crates/evechain-types/src/token.rs` — TokenVector and token transfer policy.
- `crates/evechain-types/src/economy.rs` — resource, asset and VectorEconomy action schemas.
- `crates/evechain-core/src/state.rs` — economic registries and canonical state root.
- `crates/evechain-core/src/economy.rs` — resource issuance/transfer, stake, projection and insurance reducers.
- `crates/evechain-core/src/transition.rs` and `replay.rs` — dispatch and event replay.
- `crates/evechain-api/src/routes/economy.rs` — wallet-vector and economic read APIs.
