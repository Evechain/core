# Protocol operation reference

Every ledger mutation is a signed `NetworkOperation`. The authoritative Rust definition is `crates/evechain-types/src/operation.rs`; nested Web4 and DeEco models are in `crates/evechain-types/src/web4.rs` and `crates/evechain-types/src/deeco.rs`.

The SDK's generic `submitOperation(operation)`, `submit_operation(operation)`, `SubmitOperation(operation)` or Rust equivalent signs the operation and submits it to `POST /v1/transactions`. The wire format is a tagged object:

```json
{
  "op": "CreateSpace",
  "payload": {
    "name": "Research",
    "visibility": "PUBLIC",
    "ghost": false
  }
}
```

The `op` value is the exact Rust enum variant name. Field names are snake_case. Do not put the actor signature inside `payload`; the SDK builds the signed request envelope around the operation. Optional fields may be omitted or sent as `null` only where the operation model marks them optional.

## Spaces, Regions and Wallets

| Operation | Required payload fields | Optional/defaulted fields |
|---|---|---|
| `CreateSpace` | `name`, `visibility`, `ghost` | — |
| `CreateRegion` | `space_id`, `name`, `visibility`, `section`, `ghost` | `prefix`, `title` |
| `CreateWallet` | `region_id`, `name`, `ghost` | `approval_threshold` |
| `AuthorizeWalletKey` | `wallet_id`, `authorized_pubkey`, `role` | `permissions`, `allowed_token_ids`, `max_amount_per_op`, `expires_at_ms`, `pop_nonce`, `pop_signature`, `participant_identity` |
| `RevokeWalletKey` | `wallet_id`, `target_pubkey` | — |
| `RotateWalletKey` | `wallet_id`, `old_pubkey`, `new_pubkey` | `role`, `pop_nonce`, `pop_signature`, `participant_identity` |
| `UpdateWalletReceivePolicy` | `wallet_id`, `mode` | `allowed_senders` |

Example: create a Wallet in an existing Region:

```ts
await client.submitOperation({
  op: "CreateWallet",
  payload: {
    region_id: "region-id",
    name: "Treasury",
    ghost: false,
    approval_threshold: 2
  }
});
```

Wallet-key authorization is proof-of-possession based when the selected authorization path requires it. The public key alone does not prove control of the private key. Generate the canonical wallet PoP with the SDK and protect the key used to sign it.

## Participant scopes and membership

| Operation | Required payload fields | Optional/defaulted fields |
|---|---|---|
| `GrantParticipantScope` | `target_participant_id`, `level` | `target_id`, `expires_at_ms` |
| `RevokeParticipantScope` | `target_participant_id`, `level` | `target_id` |
| `ReinstateParticipant` | `target_participant_id` | — |
| `MigrateLegacyParticipant` | `participant_id` | — |

`level` is one of `NETWORK`, `SPACE`, `REGION`, `WALLET` or `TOKEN`. Use the canonical values rather than display labels. A participant can only perform actions covered by its active scope and any additional object-specific authorization.

## Tokens and balances

| Operation | Required payload fields | Optional/defaulted fields |
|---|---|---|
| `CreateToken` | `wallet_id`, `name`, `symbol`, `initial_supply`, `max_supply`, `auth_ratio_au`, `energy`, `drain_bps`, `purpose`, `external_monetary_value`, `ghost` | `unlimited_supply` (defaults false) |
| `TransferToken` | `token_id`, `from_wallet_id`, `to_wallet_id`, `amount` | `cosignatures` |
| `DrainToken` | `token_id`, `wallet_id`, `amount` | — |
| `AdjustNonTransferableDimensions` | `token_id`, `wallet_id`, `reason` | `new_auth_ratio_au`, `new_energy` |

Amounts, supplies and vector dimensions are unsigned protocol integers. Respect the limits and authorization rules enforced by the target operation. The language paths differ:

- Rust represents these values as the protocol's `u128` type.
- Python's integer type and canonical JSON encoder preserve the full unsigned 128-bit range.
- Go callers can supply a `json.Number` containing the full decimal integer in the generic operation payload; `CanonicalJSONBytes` preserves it as an unquoted JSON number.
- JavaScript, TypeScript and browser SDKs currently accept JSON numeric values only. Their canonicalization now rejects unsafe integer numbers rather than signing a rounded value. For amounts above `Number.MAX_SAFE_INTEGER`, use the Rust, Python or Go SDK until the JS/TS SDK gains a lossless raw-integer JSON transport. Do not send a decimal string unless the corresponding protocol field explicitly defines a string.

## Contracts and loans

| Operation | Required payload fields | Optional/defaulted fields |
|---|---|---|
| `CreateContract` | `name`, `rules`, `actions` | `region_id` |
| `ExecuteContract` | `contract_id`, `action`, `args` | — |
| `CreateLoan` | `name`, `token_id`, `lender_wallet_id`, `borrower_wallet_id`, `principal`, `collateral`, `interest_bps` | `maturity_at_ms` |
| `ExecuteLoan` | `loan_id`, `action`, `amount` | — |

Contract `rules`, `actions` and execution `args` are JSON values interpreted under the contract validation rules. A loan is a protocol state machine; allowed actions, repayment behavior, collateral handling and maturity rules are validated by Core. Do not treat a loan as an unrestricted transfer.

### Borrowing-power assessment

Credit capacity can be inspected without submitting a state-changing operation:

```http
GET /v1/loans/borrowing-power/{wallet_id}/{token_id}
```

The response is the `BorrowingPower` model: current available balance, 90-day external token flows, AuthRatio score and confidence, maximum unsecured principal, existing unsecured exposure and remaining capacity. It is a read against the current committed ledger snapshot. It does not reserve funds or guarantee that a lender has liquidity.

For the exact score, confidence, collateral and flow-capture rules, see [AuthRatio and credit](../economy/AUTHRATIO_AND_CREDIT.md).

## Web4 Entities, Agents and capabilities

| Operation | Required payload fields | Optional/defaulted fields |
|---|---|---|
| `CreateEntity` | `entity_id`, `entity_type`, `name`, `metadata` | `parent_entity_id` |
| `UpdateEntityMetadata` | `entity_id`, `metadata` | — |
| `ExecuteEntityAction` | `entity_id`, `action`, `args` | — |
| `TransferEntityOwnership` | `entity_id`, `new_owner`, `new_controller` | — |
| `RegisterAgent` | `agent_id`, `controller`, `metadata` | — |
| `EnrollAgentKey` | `agent_id`, `public_key_hex`, `pop_nonce`, `pop_signature` | — |
| `RotateAgentKey` | `agent_id`, `new_public_key_hex`, `pop_nonce`, `pop_signature` | — |
| `RevokeAgent` | `agent_id` | — |
| `AssignAgent` | `assignment_id`, `entity_id`, `agent_id`, `capability_grant_ids` | `expires_at_ms` |
| `UpdateAgentAssignment` | `assignment_id`, `capability_grant_ids` | `expires_at_ms` |
| `RevokeAgentAssignment` | `assignment_id` | — |
| `GrantCapability` | `grant` | — |
| `RevokeCapability` | `grant_id` | — |

`entity_type` is one of `PERSONAL`, `ORGANIZATION`, `BUSINESS`, `DAO`, `PROJECT`, `GROUP`, `INSTITUTION` or `OTHER`. A `PrincipalRef` is `{ "kind": "PERSON" | "ENTITY" | "AGENT", "id": "..." }`.

A `CapabilityGrant` contains:
- `grant_id`, `issuer`, `subject`, `scope`;
- `rights` (a non-empty set of `READ`, `WRITE`, `OWN`, `ACT`);
- `effect`, `constraints`, `parent_grant_id`, `delegation_depth`, `created_at_ms`, `revoked_at_ms`.

Capability constraints include time bounds, allowed operations and optional per-operation amount limits. A grant cannot be used outside its resource scope or its constraints. See `crates/evechain-types/src/web4.rs` for the complete nested schema and validation rules.

Example: create an Organization Entity:

```ts
await client.createEntity(
  "entity_acme",
  "ORGANIZATION",
  "Acme",
  null,
  { website: "https://example.org" }
);
```

The Entity/Agent protocol creates identity and authority records; it does not run an AI model. Use [Evechain Bots](https://github.com/Evechain/bots) for Agent runtime and model/device integration. Core remains authoritative for ownership, assignments, capabilities and finality.

## DeEco economies

| Operation | Required payload fields | Optional/defaulted fields |
|---|---|---|
| `CreateDeEcoEconomy` | `economy_id`, `name`, `space_id`, `base_token_id`, `treasury_wallet_id`, `reserve_wallet_id`, `policy`, `cpi_basket`, `ppi_basket` | `region_id` |
| `RecordDeEcoPriceObservation` | `economy_id`, `token_id`, `consumer_price`, `producer_price`, `observer_wallet_id` | — |
| `RecordDeEcoProduction` | `economy_id`, `activity_id`, `sector`, `output_token_id`, `output_quantity`, `gross_output_value`, `intermediate_input_value`, `producer_wallet_id` | — |
| `DeEcoTrade` | `economy_id`, `trade_id`, `commodity_token_id`, `seller_wallet_id`, `buyer_wallet_id`, `quantity`, `unit_price` | `counterparty_economy_id`, `cosignatures` |
| `DeEcoOpenMarket` | `economy_id`, `action`, `wallet_id`, `amount` | — |
| `DeEcoMarketShock` | `economy_id`, `market_id`, `shock_type`, `magnitude_bps` | — |
| `UpdateDeEcoPolicy` | `economy_id`, `policy` | — |

A `DeEcoBasketItem` contains `token_id`, `weight_bps` and `base_price`. A `DeEcoPolicy` contains the import/export flags and tariff/levy parameters, minimum reserve ratio, target inflation, maximum price shock, maximum credit-to-GDP ratio, minimum price reporters, optional maximum trade value, and blocked token/counterparty sets. The exact nested model and validation are in `crates/evechain-types/src/deeco.rs`.

## Storage audits and network governance operations

These are ordinary signed `NetworkOperation` variants submitted through the existing transaction endpoint and finalized by the proposal's normal quorum certificate.

| Operation | Payload | Purpose |
|---|---|---|
| `RegisterStorageAgreement` | `agreement` | Anchor CID, 64 KiB BLAKE3 chunk-Merkle root, byte size, expiry, owner participant key and provider node key. |
| `IssueStorageChallenge` | `challenge` | Commit a nonce, signer epoch, future finalized height for sample derivation, bounded sample count and deadline. |
| `SubmitStorageProof` | `response` | Return the exact sampled chunks and Merkle paths, future QC and provider node-key signature. |
| `ExpireStorageChallenge` | `challenge_id` | Clear an unanswered challenge only after its committed deadline. |
| `RotateSignerSet` | `new_epoch`, `new_signers`, `new_signer_acceptances` | Propose the next signer epoch. New or key/node-rotated signers need Ed25519 proof-of-possession signatures. |
| `ScheduleProtocolUpgrade` | `schedule` | Commit target version, release-manifest digest, migration digest and delayed activation height. |
| `CancelProtocolUpgrade` | `upgrade_id` | Cancel the exact pending upgrade before activation height via a separately finalized event. |
| `ActivateProtocolUpgrade` | `upgrade_id`, `release_manifest_hash` | Activate only at the scheduled height on a matching runtime binary. |

A `StorageAgreement` has separate owner and provider role keys. The owner participant key signs the agreement; the registered full node's identity key signs and submits its storage audit response. The node must remain healthy and bound to the active participant. The storage Merkle root is a separate BLAKE3 commitment over content chunks, not the UnixFS/IPFS DAG root.

Storage challenges derive sample indices from the certificate ID of a designated future finalized height and the challenge nonce. The provider returns sampled content chunks and Merkle paths. A successful proof receipt becomes part of Evechain state and the immutable event journal. This is sampled-chunk evidence; it is not Filecoin-equivalent proof-of-replication or proof-of-spacetime, and it does not prove continuous retention of every byte. Storage rewards are not yet gated on these receipts.

For signer rotation, the outgoing signer set's normal commit QC for the proposal that contains the rotation event is the on-ledger governance approval. The exact event ID/hash and that QC are retained in the membership history. This avoids a second certificate in the same height/phase. Beta and Live require at least four active signers, unique node IDs and no signer above one-third of active weight.

Protocol upgrades have a minimum two-height delay. The runtime embeds `crates/evechain-types/protocol-release-manifest.json`; activation requires its exact BLAKE3 digest and an explicitly supported migration digest. The current manifest lists no future migration digests, so this build fails closed for migrations it does not implement. A compatible future binary must retain old protocol versions for historical replay and ship the deterministic migration before the network approves activation.

## Vector-economy model status

`crates/evechain-types/src/economy.rs` defines resource dimensions, resource vectors, stake positions, risk classes, reward-source labels, projections, insurance pools, loan-obligation tags and a `VectorEconomyAction` enum. `NetworkLedgerState` reserves registries for these records. In this branch, those definitions are not yet connected to the authoritative Core transition pipeline. They are not supported transaction actions and should not be presented as live staking, projection, insurance or transferable-obligation workflows.

Cross-network token transport is similarly not a `NetworkOperation` or public API endpoint yet. The branch contains canonical transport intent/certificate types, strict dual-network quorum verification and P2P gossip envelopes; source escrow, destination mint/accept, remote-network registry, replay reducers and supply proofs remain outstanding. See [Token transport](../economy/TOKEN_TRANSPORT.md).

The implemented DeEco operations are listed in the previous section and remain distinct from these generalized resource-economy models. See [DeEco economies](../economy/DECO_ECONOMIES.md).

## Which endpoint should receive the operation?

For ordinary application code, use the SDK generic transaction method. The general `POST /v1/transactions` route accepts the signed `NetworkOperation` envelope. Some specialized routes accept only a restricted subset:
- `POST /v1/participants/scope`: participant scope grant, revocation or reinstatement.
- `POST /v1/wallets/keys`: wallet key authorization, revocation or rotation.
- `POST /v1/wallets/policy`: wallet receive policy update.
- `POST /v1/contracts`: CreateContract or ExecuteContract.
- `POST /v1/loans`: CreateLoan or ExecuteLoan.
- `POST /v1/web4/operations`: Web4 Entity/Agent/assignment/migration/capability operations.

These routes all require the same signed operation request model. A specialized route does not bypass the protocol's signer, membership, authorization or consensus validation.
