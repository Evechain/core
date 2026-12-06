# Consensus Verification — Evechain

**Status**: `IMPLEMENTED` in Rust (`crates/evechain-consensus/`, `crates/evechain-node/`); `cargo test` execution `BLOCKED BY ENVIRONMENT` (no `cargo`/`rustc` toolchain in container); Explorer proof & certificate consumption `TESTED` (`tests/explorer/integrity_and_crypto.test.mjs`, 17/17 passed).

---

## 1. BFT Safety Invariants Implemented

| Invariant | Implementation Location | Verification Logic |
|---|---|---|
| Supermajority Quorum (`>= 6667` bps) | `crates/evechain-consensus/src/quorum.rs`, `crates/evechain-node/src/config.rs` | Rejects configured or certificate-embedded thresholds `< 6667` bps; never silently clamps down to `5001`. Computes `(signed_weight * 10000) >= (total_weight * threshold_bps)` using checked `u128` arithmetic. |
| Canonical Unique Signer Keys | `crates/evechain-consensus/src/eligibility.rs`, `membership.rs` | Decodes exact 32-byte canonical compressed Ed25519 keys; rejects identity point, all-zero keys, small-order torsion keys, and duplicate pubkeys across distinct `signer_id`s. |
| Full `ProposalDigest` Binding | `crates/evechain-consensus/src/proposal.rs` | Binds `network_id`, `protocol_version`, `genesis_commitment`, `epoch`, `height`, `round`, ordered `event_ids` & event hashes, `pre_state_root`, `post_state_root`, `signer_set_hash`, `program_source_bundle`, `execution_params`, and `nonce_binding` via BLAKE3 (`vnetwork/proposal-digest/v1`). |
| 22-Check `QuorumCertificate` | `crates/evechain-consensus/src/certificate.rs` | Verifies certificate ID derivation, non-empty `signer_set_hash`, `network_id`, `genesis_commitment`, `protocol_version`, matching `proposal_digest`, epoch bounds, unique supportr IDs, unique canonical pubkeys, valid signatures over support domain, `SupportPhase` match, and threshold achievement. |
| Genesis-Rooted Membership History | `crates/evechain-consensus/src/membership.rs`, `epochs.rs` | `verify_membership_chain_from_genesis` verifies every signer set transition continuously from `genesis.initial_signers` through committed epoch certificates. |
| Durable Equivocation Fence | `crates/evechain-consensus/src/equivocation.rs` | 9-tuple slot lock with `IntentPending` -> `fsync` -> `sign()` -> `Signed` -> `fsync`; durable `EquivocationEvidence` generation on conflicting supports; fail-closed on store tampering/corruption. |

---

## 2. Consensus & Config Test Matrix Implemented (Rust `cargo test`)

All negative and positive cases are implemented in:
- `crates/evechain-consensus/tests/quorum_bft.rs`
- `crates/evechain-consensus/tests/strict_bft_security.rs`
- `crates/evechain-node/tests/security_keys_and_equivocation.rs`
- `crates/evechain-node/tests/config_validation.rs`

Coverage matrix includes:
1. Valid supermajority quorum & QC verification (`test` — `BLOCKED BY ENVIRONMENT` to run here).
2. Insufficient quorum rejection & modified certificate threshold rejection.
3. Sub-`6667` bps configured threshold rejection.
4. Wrong `network_id`, wrong `genesis_commitment`, wrong signer `epoch`, wrong signer set, empty `signer_set_hash`.
5. Duplicate canonical Ed25519 pubkey across signer IDs & small-order/identity key rejection.
6. Invalid support signature, duplicate supportr, conflicting double support (`SupportPhase`-scoped), and cross-height/network replay rejection.
7. Membership transition substitution rejection (`verify_membership_chain_from_genesis`).
8. Anti-equivocation persistence across simulated signer restarts & fail-closed recovery.

---

## 3. Explorer Proof & Consensus Truthfulness (`TESTED`)

Verified directly via `node --test tests/explorer/integrity_and_crypto.test.mjs` (17/17 passed):
- Missing certificate proofs stay `UNVERIFIED` (never fabricated `VERIFIED`).
- Invalid signatures in `certificate_verifications` or mismatched `network_id` mark node status `INVALID`.
- Insufficient quorum is rejected even when non-empty support arrays are present.
- `app/src/app/api/consensus/route.ts` and `app/lib/server/snapshot-mapper.ts` surface real QC state without optimistic fallbacks.
