# Evechain Core

Evechain Core is the Rust implementation of the Evechain deterministic network state machine. It contains the ledger, consensus verification, wallet and identity authorization, token and shared-resource accounting, contracts, loans, Web4 capabilities, node networking, APIs and language bindings.

This repository is an implementation workspace. A successful local build or a passing unit test is not, by itself, a production-network readiness claim. Protocol upgrades, economic changes and network transport must be validated against the compatibility, replay and multi-node checks described below.

## Architecture

| Component | Responsibility |
|---|---|
| `crates/evechain-types` | Canonical wire types, operations, events, protocol versions and serialized state models |
| `crates/evechain-core` | Deterministic reducers, authorization, ledger accounting, replay and state migration |
| `crates/evechain-consensus` | Proposal, support and quorum-certificate verification |
| `crates/evechain-node` | Node lifecycle, peer networking, synchronization and gossip |
| `crates/evechain-api` | HTTP/WebSocket routes and request middleware |
| `sdks/` and `bindings/` | Go, JavaScript, TypeScript, Python and Rust client surfaces |

Consensus-facing state changes must be deterministic. Authorization and economic preconditions are checked in the reducer, and event replay must produce the same state. A peer message or capability grant is not, on its own, permission to debit a wallet.

## Wallet and asset model

A wallet is an address that can hold many token IDs and shared network resources.

- A `TokenBalanceRecord` is keyed by `TokenId + WalletId`. Its `token` coordinate is the holding of that token ID.
- `ResourceVectorBalance` is keyed by WalletId and records shared resources: Compute, Energy and AuthRatio.
- The resource dimension named `token` is the network numeraire used to quote resource markets. It is distinct from the set of `TokenEntity` token IDs.
- The historical non-token coordinates in a token-specific `TokenVector` are retained as legacy compatibility state. They are exposed separately as `legacy_token_components`; they are not added to shared resource totals.
- `GET /v1/wallets/:wallet_id/account` returns a wallet-address snapshot containing token holdings, shared resources, locked positions and tagged loan obligations. The snapshot is a read model over the ledger; it is not a second balance store.
- `GET /v1/wallets/:wallet_id/reputation` returns a versioned, evidence-derived trust snapshot. Reputation and AuthRatio issuance are distinct calculations.

Balances, locked positions and obligation tags are different concepts. A market-order escrow or loan collateral is not liquid wallet balance. A loan-obligation tag follows assets but does not create another debit.

## Protocol version

The branch currently targets `vector-network/2.2.0` and retains `vector-network/2.1.0` for historical replay. The v2.2.0 migration is identified by the descriptor and digest in `crates/evechain-types/src/protocol_version.rs` and the embedded `protocol-release-manifest.json`.

The v2.2.0 migration cancels active legacy projections that have no payout-wallet mandate, refunds their exact escrowed principal, deactivates linked projection-loss coverages, and commits a deterministic migration report. Activation fails closed if a legacy projection escrow does not equal its recorded principal.

## Cross-network transport status

The repository contains transport intent/certificate wire types and a verifier for origin and destination quorum certificates. The node currently validates and observes transport gossip; that is not a complete source-lock/destination-credit bridge. Do not treat this code as a live bridge or move production value based on the envelope types alone. See the transport implementation and issue #34 for the remaining end-to-end requirements.

## Build and test

Use the workspace toolchain pinned by the repository. The primary checks are:

```sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

The CI workflows also check the pinned Evebook source, cross-language vectors, SDKs, package metadata, shell scripts, Explorer assets and disposable multi-node acceptance scenarios. Run the relevant SDK test scripts when changing a client-visible wire type or signing payload:

```sh
scripts/test-all-sdks.sh
```

## Security and contributions

Read [SECURITY.md](SECURITY.md) before reporting a vulnerability, [SUPPORT.md](SUPPORT.md) for help, and [CONTRIBUTING.md](CONTRIBUTING.md) before changing protocol or economic behavior. The [documentation index](docs/README.md) links to the current engineering, SDK and operator references. Protocol-affecting changes need: a canonical type, a deterministic reducer, replay handling, explicit authorization, failure-atomic tests, state/supply invariants, API/SDK parity and an upgrade note where serialized data changes.
