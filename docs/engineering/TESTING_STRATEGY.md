# Testing and verification strategy

Testing should follow the protocol trust boundaries. A unit test proves a local rule; a replay test proves deterministic reconstruction of an event; a multi-node test proves separate processes can converge on the same result. None alone proves that a public deployment is secure or operationally independent.

## Rust workspace

Run from the repository root using the toolchain pinned in `rust-toolchain.toml`:

```sh
cargo check --workspace --all-targets --all-features
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

The Evebook compiler and Python binding have separate manifests and are excluded from the root workspace. When changing them, run their checks separately:

```sh
cargo check --manifest-path vendor/evebook/Cargo.toml --all-targets
cargo test --manifest-path vendor/evebook/Cargo.toml
bash scripts/sync-evebook.sh --check
```

## Protocol and consensus tests

Prioritise canonical JSON bytes, BLAKE3 digests, Ed25519 key parsing/signature domains, request IDs/nonces, network binding, state-transition authorisation, rollback, proposal context, signer eligibility, weighted quorum, certificate verification, epochs and equivocation handling. Storage changes require event continuity, WAL crash-point, checkpoint/state-root and replay tests.

## Vector economy and credit

Changes to `crates/evechain-core/src/economy.rs` and `loans.rs` should exercise:

- Dimension issuer permissions, positive valuation, issuance caps and resource supply conservation.
- Transferability, sender Send authority, recipient receive policy, drain fee and reserve credit.
- Resource magnitude/direction checked arithmetic and deterministic rounding.
- Stake escrow, each risk-class penalty, seven-day cooldown, reward forfeiture and reward claims.
- Reward eligibility, amount/lock weighting, stable ordering and final rounding remainder.
- Active-signer restrictions for slashing/projection settlement and their amount/time bounds.
- Projection maturity, maximum-loss limit, payout-wallet balance and outcome-hash replay.
- Insurance capital availability, exposure/coverage calculation, premium rounding, provider reward liabilities, duplicate claim IDs and reserve sufficiency.
- Loan-tag creation on funding/draw/accrual, transfer and fee-recipient propagation, repayment release, default recovery, missing balance and replay parity.
- AuthRatio evidence-window rules, self-owned counterparties, score/confidence caps, flow capture order and drain-discount limit.

Include negative paths, edge values, overflow/underflow and whole-transition rollback. A new state-changing operation should be replayed from its event and checked against the final state root.

## Cross-language parity

Rust, JavaScript, TypeScript, Python and Go SDKs implement canonicalisation and signing. Run the shared parity harness:

```sh
bash tests/cross_language/run_parity.sh
```

Vectors should cover field ordering, null handling, integer preservation, BLAKE3, Ed25519 request payloads, wallet proof-of-possession and operation signatures. JavaScript/TypeScript clients must reject unsafe integer numbers instead of signing a rounded value. Full-range `u128` values require a lossless transport before client signing.

## SDKs and node integration

Run the language-specific suites documented under `sdks/` and `docs/sdk/`. Use `scripts/test-all-sdks.sh` when changing shared client behavior. Use `scripts/test-network.sh` for P2P, proposer coordination, signer support, sync, restart and recovery changes. Multi-node acceptance should verify commit convergence, invalid/minority support rejection, restart recovery and state-root agreement.

The local sandbox scripts are useful for developer feedback but do not replace the multi-node acceptance suite.

## Explorer

From `app/`:

```sh
bun install --frozen-lockfile
bun run lint
bun run typecheck
bun run build
```

Run compatibility and Cloudflare preview/deployment checks only when the required environment and credentials are configured. A successful static build is not evidence that a remote Worker or production backend is deployed.

## CI discipline

`.github/workflows/` defines the automated checks. Confirm the exact commit SHA and final status of each required job before describing a change as passing. Queued, skipped, cancelled or partially completed jobs are not a successful validation. If a local toolchain/service is unavailable, report that limitation and use the corresponding CI result rather than implying the test ran.

See [Contributing](../../CONTRIBUTING.md) for the minimum validation expected in a pull request.
