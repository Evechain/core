# Contributing

Evechain Core is a deterministic protocol implementation. A change is complete only when the code, serialized model, reducer, replay path, tests, API behavior and client-facing documentation agree.

## Before changing code

1. Identify the owning issue and acceptance criteria.
2. Trace the operation from its wire type through request validation, authorization, reducer, ledger event, state root and replay.
3. Identify every consumer: API, node gossip, SDKs, examples, storage, migration and operational tooling.
4. Decide whether the change affects serialized data, signature bytes, economic supply or consensus behavior. If it does, define an explicit compatibility and activation plan before editing.

Prefer shared helpers and named types over duplicated validation. Keep authorization near the debit or state transition it protects. Avoid implicit wallet selection, unchecked arithmetic, hidden fallback behavior and ambiguous field names.

## Required tests

For economic changes, test both successful and rejected operations. Include unauthorized actors, missing or revoked approvals, approval thresholds, amount limits, frozen/restricted receive policies, insufficient balance, overflow/underflow, duplicate IDs, expiry, replay and full state rollback on failure.

For resource or token changes, assert all relevant supply invariants. Include user balances, reserve accounts, market escrows, stake/projection/loan/insurance escrows and consumed units. An API presentation change must not be mistaken for a change to the authoritative accounting model.

For protocol changes, test:
- old and new wire decoding;
- unsupported version rejection;
- pre-activation and post-activation behavior;
- deterministic migration and migration failure atomicity;
- replay across the activation boundary;
- stale snapshots and mixed-version consensus behavior;
- SDK signing-byte and serialization parity.

For networking changes, test invalid signatures, wrong network/genesis identity, oversize messages, duplicate storms, backpressure, reconnect/retry, restart and peer isolation.

## Formatting and checks

Before pushing, run:

```sh
cargo fmt --all -- --check
cargo check --workspace --all-targets --all-features
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
scripts/test-all-sdks.sh
```

Run the focused package/test first while iterating, then the full workspace and multi-node workflows. Do not silence a lint or relax an invariant merely to obtain a green build; explain and test any intentional exception.

## Protocol and release discipline

Do not change a wire struct or canonical signing payload without checking every Rust, JavaScript, TypeScript, Python and Go representation. Domain-separate new signatures. Preserve old replay semantics until an explicitly scheduled migration takes effect. Update the embedded protocol release manifest and migration tests together. The migration digest must be the BLAKE3-256 digest of the exact reviewed migration descriptor.

A pull request should state the behavior changed, compatibility impact, tests run, risks and remaining limitations. Do not mark an issue complete or describe a feature as production-ready while its acceptance tests are missing or failing.
