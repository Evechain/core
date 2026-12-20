# Repository guide

This guide maps the source tree and explains where protocol behavior lives. Use it to trace a feature from its public operation shape through authorization, state transition, replay, persistence, interfaces and tests.

## Top-level layout

| Path | Contents |
|---|---|
| `.github/` | CI, SDK publication, release and deployment workflows; pull-request and issue templates. |
| `.devcontainer/` | Development-container configuration. |
| `Cargo.toml`, `Cargo.lock`, `rust-toolchain.toml` | Rust workspace membership, dependency lock and pinned compiler toolchain. |
| `crates/` | First-party Rust protocol crates and node components. |
| `sdks/` | Rust, JavaScript, TypeScript, Python and Go SDK implementations. |
| `app/` | React Explorer and Vite/Vinext Cloudflare application. |
| `vendor/evebook/` | Pinned Evebook compiler and Vector Language frontend. |
| `src/`, `include/`, `bindings/` | Native library implementation, C headers and language bindings. |
| `examples/` | SDK integration and Vector Language example programs/modules. |
| `tests/` | Cross-language, end-to-end, Explorer and multi-node verification. |
| `config/`, `networks/` | Configuration templates, network definitions and genesis-related manifests. |
| `deploy/`, `release-recovery/` | Container/deployment assets and release/recovery tooling. |
| `scripts/` | Sandbox, preflight, health, parity, network test and release helper scripts. |
| `docs/` | Architecture, developer, economic, language, network, operator, reference and engineering guides. |

## Rust crate map

| Crate | What belongs here | Typical entry points |
|---|---|---|
| `evechain-types` | Canonical identifiers, identities, signatures, serialization, operations, events, commitments, consensus and domain schemas. | `src/lib.rs`, `src/operation.rs`, `src/consensus.rs`, `src/economy.rs` |
| `evechain-core` | Network state, authorization, operation validation/dispatch, deterministic reducers, contracts, loans, Web4, economic logic, replay and reconstruction. | `src/state.rs`, `src/transition.rs`, `src/replay.rs` |
| `evechain-consensus` | Proposal validation, membership, signer eligibility, weighted quorum and certificates. | Proposal, quorum, certificate and transport modules. |
| `evechain-storage` | Event/consensus WALs, indexes, snapshots, migrations and recovery. | Database, events, indexes, snapshots and recovery modules. |
| `evechain-node` | Startup, node config, P2P peer management, synchronization, signer lifecycle and embedded API. | `src/main.rs`, `src/lifecycle.rs`, `src/config.rs` |
| `evechain-api` | HTTP/WebSocket registration, authentication, middleware and route handlers. | `src/server.rs`, `src/authentication.rs`, `src/routes/` |
| `evechain-ipfs` | Kubo RPC integration for off-chain content. | `src/lib.rs` |
| `evechain-cli` | `eve` command-line interface. | `src/main.rs` and command modules. |

The root Cargo package also exports `staticlib`, `cdylib` and `rlib` artifacts. `vendor/evebook` and `bindings/python` have separate Cargo manifests and are excluded from the root workspace; run their checks explicitly when changing them.

## Trace a feature through the implementation

1. **Schema:** find the type and `NetworkOperation` variant in `crates/evechain-types`.
2. **Admission:** find signed request handling in `crates/evechain-api` and operation validation in Core.
3. **Transition:** find the dispatch arm in `crates/evechain-core/src/transition.rs` and the domain reducer it invokes.
4. **State commitment:** confirm changed fields are in `NetworkLedgerState` and included in canonical state-root construction.
5. **Events and replay:** confirm the event payload is sufficient to reconstruct the change and the replay reducer verifies the same invariants/commitments.
6. **Consensus:** confirm proposals and certificates bind the correct network, genesis, signer epoch and state commitments.
7. **Persistence/recovery:** trace the journal write, checkpoint metadata and restart path in storage/node.
8. **Interfaces:** update API routes, SDKs, CLI and Explorer only where the capability is exposed.
9. **Tests and docs:** add failure, boundary, rollback and replay tests; update the corresponding reference and operator documentation.

For example, the vector-economy operation shape is in `evechain-types/src/economy.rs` and `operation.rs`; state is stored in `core/src/state.rs`; the reducer is in `core/src/economy.rs`; dispatch is in `core/src/transition.rs`; replay is in `core/src/replay.rs`; and read APIs are in `api/src/routes/economy.rs`.

## Test map

| Change | Relevant validation |
|---|---|
| Rust protocol/state transition | Workspace check, focused tests, workspace tests and Clippy. |
| Canonical data/signatures | Rust tests plus cross-language parity vectors. |
| Consensus | Proposal, signer eligibility, quorum, certificate and equivocation tests. |
| Storage/recovery | WAL alignment, crash/failpoint tests, checkpoint roots and replay equivalence. |
| Vector economy/loans | Permissions, supply conservation, rollback, arithmetic boundaries, reward rounding and transfer/recovery replay. |
| Evebook compiler | Separate vendor tests, sync check, examples and signer re-execution coverage. |
| SDKs | Language-specific tests/builds plus `tests/cross_language/run_parity.sh`. |
| Node/P2P | Multi-node acceptance, synchronization convergence, restart and recovery. |
| Explorer | From `app/`: `bun run lint`, `bun run typecheck`, `bun run build`. |
| Scripts/configuration | Shell syntax, TOML/config parsing, deployment preflight and negative safety tests. |

See [Testing strategy](engineering/TESTING_STRATEGY.md) and [Contributing](../CONTRIBUTING.md). Confirm the exact CI status for the commit under review; queued, skipped or partial jobs are not a pass.

## Source-of-truth rule

Types define shapes; transitions define accepted behavior; tests define verified cases; CI defines automated checks; and operator manifests define deployment configuration. A serializable enum or an API route alone does not prove an end-to-end workflow. Keep planned integrations separate from executable features.

## Repository hygiene

Do not commit generated node data, private genesis material, credentials, private keys, passphrases, production deployment directories or personal data. Keep vendored code pinned and reproducible. Treat protocol schema changes as compatibility work and include migration/rollout notes where required.
