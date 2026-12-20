# Contributing to Evechain Core

All contributors are expected to follow the [Code of Conduct](CODE_OF_CONDUCT.md). Keep reviews technically rigorous and respectful; use the private reporting route in that policy for conduct concerns.

Contributions should preserve the distinction between protocol authority, node coordination and client interfaces. The Rust protocol crates define accepted state transitions; SDKs, API routes, CLI commands and Explorer components must stay aligned with those rules.

## Before changing code

Read [Architecture](ARCHITECTURE.md), [Security](SECURITY.md) and the relevant guide under [docs/](docs/README.md). Find the implementation and tests that own the behavior before changing a public interface.

Protocol-sensitive work includes changes to canonical encoding, IDs, signing domains, request nonces, genesis, operation schemas, state roots, signer membership, quorum certificates, storage/WAL formats, replay or reconstruction. Treat these as compatibility changes, not ordinary refactors.

## Development environment

The repository uses Rust 2021 for the core workspace, with Node.js/Bun, Python and Go tooling for SDKs, parity tests and the Explorer. Consult .github/workflows/ci.yml for the exact versions and complete validation matrix.

A typical local setup is:

```sh
bun install --frozen-lockfile

cargo check --workspace --all-targets --all-features
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
```

The pinned compiler dependency is a separate Cargo package:

```sh
cargo check --manifest-path vendor/evebook/Cargo.toml --all-targets
cargo test --manifest-path vendor/evebook/Cargo.toml
bash scripts/sync-evebook.sh --check
```

The root Cargo workspace also contains the Rust SDK. vendor/evebook and bindings/python are separate manifests and should be checked using their own manifest paths when relevant. Avoid cargo fmt --all if it changes the pinned vendored compiler; CI checks first-party workspace packages explicitly.

## Tests expected by change

| Change | Minimum relevant validation |
|---|---|
| Rust protocol or node behavior | cargo check, focused tests, workspace tests and Clippy |
| Canonical types/signatures | Rust tests plus cross-language parity vectors |
| SDK behavior | Language-specific tests/build and shared parity tests |
| Evebook grammar/compiler | Vendor compiler tests, compiler sync check, examples and signer re-execution tests |
| Storage/recovery | WAL alignment, crash/failpoint, checkpoint and replay tests |
| API changes | Route/handler tests, auth and middleware tests, SDK compatibility |
| Explorer | TypeScript check, lint and production build |
| Configuration/scripts | TOML parsing, shell syntax, safety tests and relevant deployment preflight |

Before opening a pull request, run the checks that cover the affected surface. For broad changes, reproduce CI jobs locally as far as practical. A passing focused test is not a substitute for the full required workflow.

## Protocol and cross-language rules

- Keep canonical JSON, field names, signature domains and numeric semantics byte-compatible across Rust, JavaScript, TypeScript, Python and Go.
- Do not convert protocol u128 values to imprecise JavaScript numbers. Current JavaScript/TypeScript clients reject unsafe numeric values; use Rust, Python or Go for amounts outside the safe integer range until a lossless JS/TS transport is implemented.
- Do not add SDK-only authorization shortcuts. The node must remain authoritative for signature, membership, scope, capability and consensus checks.
- Do not silently migrate old state, genesis or Token-vector dimensions. Introduce explicit, versioned migrations and replay coverage.
- Keep .vdx imports content-pinned and available to every signer; do not add arbitrary network fetching to consensus execution.
- Keep Web4 network primitives in Core. Device-side Agent runtime and model/tool integration belong in [Evechain Bots](https://github.com/Evechain/bots).

## Pull requests

A good pull request explains the behavior being changed, why the current implementation is insufficient, compatibility impact, tests run and operational consequences. Include a focused test for the regression or new invariant. Update the API, protocol, CLI, SDK and operator documentation affected by the change.

Do not mix unrelated formatting, release, generated-file or dependency changes into a protocol fix. Do not claim a CI job passed until the run has completed successfully. If a check cannot be run locally, say so and identify the corresponding required workflow.

Use the repository pull-request template. Keep secrets, node identities, signer material, passphrases, generated deployment directories, production genesis data and personal information out of commits and logs.

## Documentation standards

Documentation is part of the change. Update the README, documentation index, operation/API reference, SDK guide or operator runbook affected by the code. Distinguish schema definitions from executable transitions and partial transport scaffolding from end-to-end features. Add source references for non-obvious protocol claims and never report queued or unobserved checks as passed.

For consensus-visible changes, follow the [Protocol change checklist](docs/engineering/PROTOCOL_CHANGE_CHECKLIST.md).

## Generated and vendored material

vendor/evebook is pinned source. Update it only through the documented synchronization procedure and review the resulting compiler/version changes. Generated artifacts should be reproducible from tracked source and workflow configuration. Do not commit private deployment output or local node data.

## License

By contributing, you agree that your contributions to Evechain-authored material are offered under the repository's dual MIT OR Apache-2.0 licensing. Third-party and vendored components retain their own license notices.
