# Vectors and resource dimensions

Evechain uses vector-shaped data to represent economic state, but the current implementation has two different vector models. They solve different problems and should not be conflated.

## TokenVector: the current wallet balance

The canonical token balance is a fixed three-component structure:

```text
[token, auth_ratio_au, energy]
```

In Rust, this is the `TokenVector` type in `crates/evechain-types/src/token.rs`. The components are unsigned 128-bit integers.

| Component | Meaning | Transfer behaviour |
|---|---|---|
| `token` | The spendable amount of the token | Moves between wallets during an ordinary transfer. |
| `auth_ratio_au` | AuthRatio units recorded as a non-transferable vector component | Remains with each wallet during a token transfer. |
| `energy` | Non-transferable protocol energy capacity | Remains with each wallet during a token transfer. |

A transfer changes only the first component. The transfer invariant rejects changes to either wallet's AuthRatio units or energy as a side effect of moving tokens. Separate protocol operations govern changes to the non-transferable dimensions.

The AuthRatio units stored in the vector are not the same thing as the calculated AuthRatio profile used by lending. The profile exposes a score in basis points, plus a separate confidence measure. See [AuthRatio and credit](AUTHRATIO_AND_CREDIT.md).

## ResourceVector: the extensible model

The type layer also defines a more general resource model:

- `ResourceDimension` identifies a resource, its kind, issuing wallet, supply ceiling, current supply and transferability flag.
- `ResourceVector` stores integer quantities in a map keyed by resource-dimension ID.
- `ResourceVectorBalance` associates a resource vector with a wallet.
- `ResourceDimensionKind` includes Currency, Compute, Energy, Reputation, Access and Custom.

A resource vector is therefore a sparse collection of named quantities, not a floating-point coordinate system. Its dimensions can be extended without changing the fixed TokenVector schema.

The wider type model also defines stake positions and risk classes, projection positions, insurance pools, reward-source labels and loan-obligation records. The corresponding registries are present in `NetworkLedgerState`.

## What the current code executes

The fixed TokenVector is part of the active token ledger. Ordinary transfers, token supply checks, hierarchy-derived drain and transfer-fee allocation operate on it.

The extensible ResourceVector and related structures are not yet an end-to-end economic execution layer in this branch. The resource types, state fields and `VectorEconomyAction` request schema exist, but the action set is not connected to the authoritative Core transition pipeline. In practical terms, the current branch does not yet provide an executable resource-issuance and resource-transfer lifecycle, stake accounting, projection settlement, insurance claims or cross-wallet loan-obligation propagation.

Treat the generic resource model as protocol groundwork until the relevant transition, validation, replay and API paths are implemented and tested. The presence of a serializable action variant is not sufficient evidence that a network will accept and commit it.

## What “vector” means here

The current ledger representation is structural: a TokenVector has named integer components, while a ResourceVector maps dimension IDs to integer quantities. Core does not currently interpret these values as Euclidean coordinates with a computed magnitude or direction. Nor does it infer economic value across resource kinds without an explicit protocol rule.

This is an important design boundary. A compute unit, an energy unit and a reputation unit are not interchangeable merely because they can be stored in one resource map. Valuation, conversion, transferability and supply rules must be explicit.

## Invariants to preserve

1. TokenVector remains exactly three dimensions under the current token schema.
2. An ordinary token transfer changes only the transferable token amount.
3. AuthRatio units and energy are not transferred between wallets.
4. Resource quantities use integer arithmetic; floating-point amounts are not part of the protocol representation.
5. ResourceDimension transferability metadata must not be treated as enforced policy until its state-transition path is implemented.
6. Generic resource operations must preserve supply invariants and be replay-deterministic before they are exposed as supported network functionality.

## Source references

- `crates/evechain-types/src/token.rs` — TokenVector and transfer-scope/drain-policy types.
- `crates/evechain-types/src/economy.rs` — ResourceDimension, ResourceVector, stake, projection, insurance and obligation models.
- `crates/evechain-types/src/entity.rs` — wallet/token balance and AuthRatio/borrowing-power response types.
- `crates/evechain-core/src/token.rs` — token transfer and non-transferable-dimension invariants.
