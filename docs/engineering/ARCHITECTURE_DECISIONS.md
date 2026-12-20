# Architecture Decisions — Evechain (`Evechain Core`)

## ADR-001: Single Authoritative Rust State Machine
All state transitions, token conservation checks, multi-key wallet authorizations, `.vx`/`.vdx` compilation, consensus proposal validation, and replay verification execute exclusively inside Rust (`crates/evechain-core`, `crates/evechain-consensus`, `vendor/vectorspace`). JavaScript, TypeScript, Python, Go SDKs, and the Next.js Explorer are strictly thin cryptographic clients or read-only API/HTTP proxies.

## ADR-002: Transactional Commit Journal Before Finality Emission
Nodes never mutate externally visible `shared_state`, emit `CONSENSUS_FINALITY` WebSocket events, return `COMMITTED` HTTP responses, or broadcast `QuorumCertificate`s before durable journal commit succeeds (`sync_all` across WALs and commit marker). Recovery reconstructs exclusively from verified `ConsensusProposal + QuorumCertificate` records matched against genesis commitment and signer sets; uncertified tail events are never promoted to committed state.

## ADR-003: Canonical 3-Dimensional Token Model & Fixed-Point Determinism
Tokens use `TokenVector { token: u128, auth_ratio_au: u128, energy: u128 }`. Transfers mutate only dimension 0 (`token`). Recipient wallets without an existing balance record start at `[0, 0, 0]`; `auth_ratio_au` and `energy` changes require dedicated authorized operations. No floating-point (`f32`/`f64`) types are permitted anywhere in canonical state, compiler ratio evaluation, transfers, drains, contracts, or loans. Explicit `max_supply == 0` denotes uncapped/unlimited supply when declared; any positive `max_supply > 0` rejects `initial_supply > max_supply` or mints exceeding `max_supply` without silent clamping.

## ADR-004: Complete Request & Proposal Canonical Signing Bindings
- `SubmitProgramRequest` canonical signing binds `{actor_pubkey, compiler_version, execution_params, file_kind, file_name, language_version, modules (path -> blake3 hash), network_id, nonce, protocol_version, request_id, source_hash}`.
- `ConsensusProposal` canonical signing binds `program_source_bundle` (hashes) and `nonce_binding` alongside block header fields and event hashes.
- Wallet key authorization supports challenge-response proof of possession signed by the newly added `authorized_pubkey` over `{network_id, wallet_id, participant_identity, authorized_pubkey, purpose, nonce, expires_at_ms, protocol_version}`.

## ADR-005: Protocol Version Consistency (`vector-network/2.1.0`)
All Rust crates, configuration schemas, Docker/Compose manifests, and all 5 SDKs standardize on `PROTOCOL_VERSION = "vector-network/2.1.0"`.


## ADR-006: Scoped Resource Rewards and IPFS Storage (Protocol 2.1.0)

Protocol 2.1.0 replaces transfer-drain burning with deterministic, event-committed
resource redistribution to in-scope node hosts and entity creators. Node-host
eligibility requires an active participant, an eligible node, a current
dual-signed heartbeat, and a payout wallet in the transfer's resource scope.
The transfer fee is fully accounted for across beneficiary allocations and a
network reserve; no new token supply is minted.

The node IPFS adapter uses the existing operator-managed Kubo replica pool for
CIDv1 uploads, pinning and retrieval. Local pinning is not proof of independent
replication or durable availability. Storage-specific rewards remain deferred
until the network has a ledger storage registry and verifiable replica and
retention proofs.
