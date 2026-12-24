# Protocol v2.2.0 upgrade runbook

## Release identity

- From: `vector-network/2.1.0`
- To: `vector-network/2.2.0`
- Migration descriptor: `evechain/protocol-migration/vector-network/2.1.0-to-2.2.0/cancel-legacy-active-projections-without-payout-mandate/v1`
- Migration digest: `db541350580bf11c6269d532539f4e41378ea48fd4a86b83058e1d9ae9d5e969`
- Digest: BLAKE3-256 of the exact UTF-8 descriptor.
- Manifest: `crates/evechain-types/protocol-release-manifest.json`

The release manifest is embedded in the types crate. The activation reducer requires the scheduled digest to match the compiled manifest exactly. Unsupported migration digests and unsupported protocol versions fail closed.

## What the migration does

Protocol v2.2.0 requires a payout-wallet-signed mandate for every new projection. Before switching the protocol version, the migration finds every active v2.1.0 projection whose mandate is the legacy empty representation.

For each such projection it:
1. derives the deterministic projection escrow wallet;
2. verifies that escrow contains exactly the recorded principal;
3. returns that principal to the projection's recorded owner using the shared asset mover;
4. marks the projection Cancelled and commits a deterministic migration evidence reference and digest;
5. deactivates any active projection-loss insurance coverage for that projection; and
6. records the projection and exact refund in the migration report.

The migration runs on a clone. If escrow is missing, excessive, or inconsistent, or if supply conservation fails, the entire migration fails without changing the original state.

## Activation and replay

The scheduled upgrade binds the source version, destination version, network identity, activation height, release manifest hash and migration digest. The validator quorum must certify the schedule and the activation proposal under the repository's strict consensus verification rules.

At activation, the reducer stages the migration, switches the version, records the upgrade history and writes the activation event containing the migration report. The full activation is atomic. Replay re-runs the same deterministic migration and compares its report byte-for-byte (via canonical serialized values) with the committed event payload before applying the protocol switch.

Nodes must retain v2.1.0 replay support while they can encounter pre-activation history. They must not accept v2.2-only projection mandates or settlement evidence before the new version is active, and v2.2 reducers reject legacy projection creation/settlement payloads.

## Operator checks

Before scheduling:
- confirm every validator binary embeds the expected release manifest hash;
- confirm all validators recognize both the legacy replay version and the target activation version;
- run a full ledger replay and all token/resource supply checks;
- inspect active projections and their escrow balances;
- verify the scheduled height gives the validator set time to upgrade; and
- test the exact migration against a copy of the current state.

During activation:
- observe the scheduled height and quorum certificate;
- verify the migration report is present and identical on every validator;
- verify each legacy projection is Cancelled and its principal was returned exactly once;
- verify linked projection-loss coverage is inactive; and
- verify replay equivalence and all economic supply invariants.

After activation:
- reject legacy projection creation or settlement;
- require payout-wallet signatures for new projection mandates;
- monitor state-root agreement, replay errors and resource/token conservation;
- keep the prior binary and ledger snapshot available for forensic recovery, but do not rejoin an old-version validator to the upgraded quorum.

## Forward recovery and rollback

A failed activation is not partially committed. Correct the inconsistent source state or release artifact, produce a reviewed release manifest/migration digest if the migration implementation changes, and schedule a new activation through the normal governance path.

Do not manually edit ledger state or delete an activation event. Once the protocol version has activated on a network, rollback is a new, explicitly versioned forward migration; it is not a binary downgrade. Old nodes must not participate in a v2.2.0 quorum.

## Migration scope and compatibility notes

This migration handles active legacy projections without payout mandates. It does not merge the historical non-token coordinates stored inside per-token TokenVectors into the wallet-wide ResourceVector registry. Those coordinates remain scoped to their TokenId and are returned separately as legacy compatibility fields. A future consolidation requires its own descriptor, supply-preserving migration, unit/issuer policy and replay tests.

## Validator slashing compatibility

Protocol v2.2.0 requires a complete cryptographically verified equivocation
proof for validator stake slashing. The proof is bound to the network,
genesis, protocol, historical signer epoch and stake owner. A legacy v2.1
slash event without a typed proof remains replayable with its historical wire
shape; a typed v2.2 proof is only accepted after the protocol upgrade.
