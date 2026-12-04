# Evechain Network Architecture Guide

See `docs/final-product/FINAL_ARCHITECTURE.md` for the complete system specification.

## Layer Responsibilities

1. **Language Frontend (`vendor/vectorspace`, `v-langx` v1.2.0)**: Parses `.vx` programs and `.vdx` declarative modules, enforces `.vdx` hash pinning and 3D scalar transfer rules, and produces deterministic `CompiledProgram` artifacts (`compiled_program_hash`).
2. **Protocol Authority (`crates/evechain-core`)**: Validates participant scopes, nonces, and replay resistance; executes `.vx` operations on cloned state for atomic zero-partial-state rollback; and provides deterministic event-sourced entity reconstruction and ledger proof checks.
3. **BFT Consensus (`crates/evechain-consensus`)**: Enforces signer eligibility, independent signer recompilation & re-execution of `ProgramSourceBundle`, equivocation checks, and `>= 2/3` (`6667` bps) Quorum Certificate finality.
4. **Durable Storage (`crates/evechain-storage`)**: Maintains append-only `events.wal`, `consensus_commits.wal`, atomic state snapshots, and startup profile/network identity verification.
5. **Multi-Node Networking (`crates/evechain-node`)**: Runs `libp2p` discovery/gossip/sync, consensus loops, and public/private API services.
6. **SDKs & Explorer (`sdks/*`, `crates/evechain-cli`, `app/*`)**: Thin cryptographic clients with distinct Node, Participant, Wallet, and Signer keys; zero authoritative ledger re-implementation outside Rust.
7. **Legacy Facade (`src/*`, `include/evechain_core.h`)**: Preserved top-level compatibility crate (`evechain`).


## Web4 Is the Network Protocol

Web4 is not a separate product, optional application layer or parallel network. **Evechain is the Web4 network.** Its authoritative state machine treats Persons, Entities, Agents, Participants, Nodes, Spaces, Regions, Wallets, Tokens, Contracts and network events as parts of one shared protocol. The Rust kernel, BFT consensus, durable event history, P2P replication, APIs, SDKs, Vector Language and Explorer all implement or expose that same network.

New network genesis enables Web4 and commits that choice into its genesis hash and state root. A participant join provisions the participant's Person, personal Entity and pending-key Personal Agent atomically. Entity-scoped READ, WRITE, OWN and ACT capabilities, separate agent keys, assignment, revocation, operation validation and deterministic replay are enforced by the same protocol and consensus path.

The historical `web4_enabled` genesis field exists only for backward compatibility with pre-Web4 ledgers. A node loading an old genesis must preserve its committed protocol history; changing an environment variable cannot turn that historical ledger into Web4. New genesis creation, including local, Beta and Live provisioning, defaults to Web4 and has no opt-out. Existing networks need a separately certified, quorum-approved migration before they can become Web4 networks.

See [Web4 Protocol Foundation](docs/web4/WEB4_PROTOCOL_FOUNDATION.md). The device-side V-SAA reasoning runtime is separate from this repository; core supplies the Person, Entity, Agent, assignment and capability protocol primitives it can use.
