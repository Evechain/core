# Evechain ledger structure

## The ledger is not a block-per-transaction chain

Evechain records immutable transactions and state changes as ordered ledger events. A committed proposal can contain multiple events (for example, a signed-request intent, the operation's domain event, and a nonce-commit event). Each event carries its own event ID, sequence, logical clock, actor, entity, payload hash, event hash, and before/after state commitments.

Events retain ancestry through their parent event hashes. This is a hash-linked event journal; it is not a design in which every transaction is wrapped in a conventional block with a previous-block hash. A consensus height is a finality boundary for a proposal containing an ordered event set and a deterministic state transition.

## The layers of the ledger

~~~mermaid
flowchart TB
  A["Signed operation / program / Ghost descriptor"] --> B["Immutable LedgerEvent records"]
  B --> C["Ordered proposal at consensus height H"]
  C --> D["Outgoing active signer set verifies a quorum certificate"]
  D --> E["Deterministic event replay"]
  E --> F["Materialized NetworkLedgerState"]
  F --> G["State root"]
  B --> H["Event-history root and replay hash"]
  F --> I["Hierarchy commitments"]
  I --> I1["Network"]
  I1 --> I2["Space"]
  I2 --> I3["Region"]
  I3 --> I4["Wallet"]
  I4 --> I5["Token"]
  B --> J["Ghost descriptor and Ghost commitment"]
  J --> K["Off-chain resource bytes / IPFS CID / external provider"]
~~~

### 1. Immutable event journal

Each event is independently hash-verifiable. parent_hashes retain event ancestry and the event-history root commits to the ordered event IDs and event hashes. The event payload may describe a resource creation, transfer, authorization, node operation, storage proof, governance action, or another state transition.

### 2. Consensus finality

A proposal groups the ordered events for one consensus height and binds the network, genesis commitment, protocol version, signer epoch, parent commitment, pre-state root, post-state root, event IDs and event hashes. The quorum certificate is the signer set's finality proof for that proposal. It certifies the state transition; it is not a separate transaction block.

For signer rotation, the same outgoing-set commit certificate that finalizes the proposal is the governance approval. The transition history records the exact immutable event ID/hash and that certificate. New or rotated signer keys must also sign a domain-separated proof-of-possession statement. This avoids requiring honest signers to sign a second certificate in the same height/phase.

### 3. Deterministic state and independent roots

Nodes replay immutable events into the same deterministic state maps. Evechain keeps separate commitments for distinct verification jobs:

- state_root: the materialized protocol state.
- event_history_root: ordered event IDs and hashes.
- replay_hash: the ordered event-hash replay commitment.
- hierarchy commitments: the network and its Space, Region, Wallet and Token scopes.
- Ghost commitments: the anchored descriptors for Ghost/off-chain resources.

A root is not a substitute for the other roots. Replay equivalence checks that a node can reconstruct the same state from the event history.

### 4. Hierarchy and Ghost resources

A Ghost is not a conventional ledger block. Its descriptor and the protocol metadata needed to address and verify it are committed in Evechain's event/state and Ghost commitment. The full resource payload may live off-chain, such as in IPFS or another provider. A Ghost can therefore be discoverable and integrity-anchored by Evechain without requiring every referenced byte to be replicated in every ledger node.

The on-ledger anchor does not prove that the off-chain payload remains available. A client that retrieves content by CID should also verify the retrieved bytes against the CID and the associated Evechain storage commitment.

## Vector balances and economic state

The ledger has two vector concepts, and documentation or client code should keep them separate.

### Token balances

Each Token balance uses the fixed `TokenVector` representation:

```text
[token, auth_ratio_au, energy]
```

Token transfers debit and credit only the first component. The sender's and recipient's `auth_ratio_au` and energy values are preserved by the transfer invariant. The `auth_ratio_au` component is not the AuthRatio score used by the lending engine: the score is calculated from history and returned as basis points in `AuthRatioProfile` and `BorrowingPower`.

### General resource vectors

`ResourceVector` is a separate sparse map of resource-dimension IDs to integer quantities. `ResourceDimension` records the kind, issuer, supply ceiling and transferability metadata. The schema supports currency, compute, energy, reputation, access and custom resource kinds.

The current branch includes these type definitions and optional state registries, alongside stake, projection, insurance and loan-obligation records. Those registries are not by themselves evidence of an executable feature. The generic `VectorEconomy` operation actions are not yet connected to the authoritative Core transition path, so resource issuance/transfers, staking, projection settlement, insurance claims and token-following obligation recovery must be treated as unfinished.

### AuthRatio and loan transitions

AuthRatio is derived from committed events and loan history. Its score and confidence feed the borrowing-power calculation and the sender's transfer-drain discount. When a `TransferToken` operation credits a wallet with active loans in the same token, Core can capture 10% of the net received amount and settle it against the eligible loans in maturity order. The repayment creates ordinary ledger events in the same staged transition.

See [AuthRatio and credit](../economy/AUTHRATIO_AND_CREDIT.md) for the calculation and its limitations.

## Cryptographic storage audits

The storage commitment divides content into fixed 64 KiB chunks and builds a domain-separated BLAKE3 Merkle tree. A storage agreement binds the CID, content size, Merkle root, expiry height, enrolled participant and full-node identity key. Each challenge commits a nonce, signer epoch, a future consensus height for randomness, a sample count and a response deadline.

A provider must return the exact sampled chunks and Merkle paths, signed by its enrolled node identity key. The sampled indices derive deterministically from the challenge and the certificate ID of the designated future finalized consensus height. The verified proof receipt is committed into ledger state and event history. Pending audits cannot be silently bypassed by a signer-set transition; a challenge must be answered or explicitly expired by a later finalized event.

**Security boundary:** this is a cryptographic sampled-chunk audit protocol, not a full proof-of-replication or proof-of-spacetime construction. Repeated unpredictable challenges improve evidence that a provider retains the committed data, but one successful sample does not mathematically prove custody of every byte or guarantee long-term availability. A consensus QC is also not an independent public randomness beacon. Storage rewards and slashing must not treat a single response as conclusive proof of continuous storage.

IPFS CIDs are content addresses, not persistence guarantees. A CID alone does not keep data available; providers must pin and replicate content, and the network must independently verify those providers and their failure domains.

## On-ledger signer and upgrade governance

### Signer-set transition

A RotateSignerSet operation proposes the next epoch and full signer set. It is replay-validated against the current epoch, signer-set hash and consensus parameters. New or rotated keys must produce Ed25519 proof-of-possession signatures bound to the network, genesis commitment, signer identity, weight, next epoch and activation height.

The operation becomes authoritative only when the outgoing signer set's normal quorum certificate commits the exact transition event. The certificate's ordered event IDs and event hashes are linked to the transition record and retained for historical membership verification. Beta and Live transitions require at least four active signers, distinct node identities, and no signer above one-third of active weight. Separate-operator and infrastructure independence still requires external operational evidence.

### Protocol upgrade schedule and activation

A ScheduleProtocolUpgrade event commits the current and target protocol versions, release-manifest digest, migration digest, schedule height and a delayed activation height. The schedule must advance the protocol version and provide at least two full heights after its scheduling height before activation.

At the exact activation height, ActivateProtocolUpgrade succeeds only on a runtime whose compiled protocol version and release-manifest digest match the on-ledger schedule. Nodes running an incompatible binary fail closed rather than silently rewriting the protocol version. When publishing a later protocol version, maintainers must explicitly add compatible historic protocol versions to SUPPORTED_PROTOCOL_VERSIONS so new nodes can replay the old ledger up to the activation event.

## What this model does not claim

- It does not claim that all off-chain Ghost bytes are stored on-ledger.
- It does not claim that IPFS pinning or a CID alone guarantees persistence.
- It does not claim that sampled Merkle proofs are equivalent to Filecoin PoRep/PoSt or a proof of continuous storage.
- It does not prove distinct legal owners, cloud accounts, regions, or physical operators merely because signer IDs or storage endpoints differ.
- It does not make an upgrade safe without a reviewed release manifest, migration implementation, rollback/compatibility plan, and independent validation.

See also: Decentralisation stage gates, IPFS storage, and Network security.
