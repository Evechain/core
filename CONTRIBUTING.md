# Contributing

Thank you for contributing to Evechain Core. Changes are reviewed against the behavior of the implementation, the protocol's compatibility requirements and the repository's automated checks.

## Licensing contributions

Evechain-authored project code is offered under the MIT License or Apache License, Version 2.0, at the recipient's option. By intentionally submitting a contribution for inclusion, you confirm that you have the right to submit it and agree that the contribution is made available under those same dual-license terms, unless a different written agreement is approved by the maintainers before submission. Do not submit code, documentation, fonts, images or other material whose licensing or ownership you cannot verify. Existing third-party components remain subject to their own notices and license terms.

## Before opening a change

1. Read [Architecture](ARCHITECTURE.md), [Security](SECURITY.md) and the relevant protocol or SDK guide.
2. Search the existing code and tests before introducing a new abstraction or changing a public interface.
3. Open an issue or discussion for changes that affect protocol semantics, wire formats, consensus, storage compatibility or network operations.
4. Create a feature branch from the latest main. Do not commit directly to main.

Use a focused branch name, for example fix/replay-boundary, feat/web4-read-scope or docs/sdk-onboarding.

## Development environment

The Rust workspace uses the toolchain declared in rust-toolchain.toml. The full CI suite also uses Node.js, Bun, Python and Go. Install Docker when working on container images or the multi-node deployment topology.

From the repository root:

    bun install --frozen-lockfile
    cargo check --workspace --all-targets --all-features
    cargo test --workspace --all-features
    cargo clippy --workspace --all-targets --all-features -- -D warnings

The vendored Evebook compiler is checked separately:

    cargo check --manifest-path vendor/evebook/Cargo.toml --all-targets
    cargo test --manifest-path vendor/evebook/Cargo.toml

Rust formatting is checked per first-party workspace package so that pinned vendored source is not reformatted as part of the workspace:

    for package in evechain evechain-types evechain-core evechain-storage \
      evechain-consensus evechain-api evechain-node evechain-cli evechain-sdk; do
      cargo fmt --check --package "$package"
    done

Run the relevant SDK, Explorer and script checks for the files you change. The authoritative full check list is in [CI](.github/workflows/ci.yml). For protocol, consensus or storage changes, run the [four-node acceptance suite](tests/multi_node/run_multi_node_acceptance.sh) where the required local services are available.

## Engineering expectations

- Keep Rust as the source of truth for protocol state transitions and authorization.
- Preserve canonical serialization, signatures, durable nonces, replay protection and deterministic state roots.
- Treat storage and consensus failures as errors. Do not swallow failures or report finality before durable commit.
- Keep participant, node, agent and signer identities distinct.
- Keep Web4 rights independent: READ, WRITE, OWN and ACT are not interchangeable.
- Keep SDK behavior aligned across Rust, JavaScript, TypeScript, Python and Go.
- Add regression tests for behavior changes. Prefer tests at the layer that owns the invariant, plus cross-layer tests when the public contract changes.
- Update documentation and runnable examples when commands, configuration or public interfaces change.
- Do not add credentials, private keys, passphrase files, generated genesis material or local deployment directories to commits.

## Pull requests

A pull request should explain the problem, the selected approach, compatibility impact and verification performed. Keep it small enough to review. Separate refactoring from behavior changes where practical.

Before requesting review:

- [ ] The change is scoped and based on current main.
- [ ] Tests cover the changed behavior and relevant regression cases.
- [ ] Formatting, linting and type checks pass for affected components.
- [ ] SDK/API/CLI examples and documentation match the implementation.
- [ ] Security and operational implications are described.
- [ ] No secrets or generated deployment material are included.
- [ ] No required CI check was weakened, disabled or bypassed.

Do not mark a check as passed unless it actually ran and completed successfully.
