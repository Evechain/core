# Evechain Rust SDK

The official asynchronous Rust client for connecting services and agents to Evechain.

## Install

~~~toml
[dependencies]
evechain-sdk = "0.2.0"
~~~

The SDK depends on the published evechain-types protocol crate and evebook-language compiler crate. Cargo resolves those registry dependencies for applications outside this repository.

## Capabilities

Typed protocol models, protected Ed25519 identities, encrypted identity envelopes, network and protocol compatibility checks, challenge-response participant onboarding, local Evebook compilation and .vx/.vdx submission, signed operation submission, wallet and transfer approvals, Web4 entity/agent/capability methods, ledger proof and reconstruction verification, durable request nonces, and WebSocket event streaming.

Use evechain-types directly when an application needs canonical wire types without the transport client:

~~~toml
[dependencies]
evechain-types = "0.2.0"
~~~

## Security model

Participant and node identities are distinct. The SDK protects signing-key material in memory and supports encrypted key envelopes for persisted identity data. Durable write nonces are committed to local storage before requests are sent to avoid nonce reuse after a lost response.

Keep key material in an application secret store, use TLS for remote endpoints, and verify proofs/finality where required. The SDK does not bypass node policy, scope checks, capability grants or consensus.

- [Rust SDK guide](https://github.com/Evechain/core/blob/main/docs/sdk/RUST.md)
- [Developer quickstart](https://github.com/Evechain/core/blob/main/docs/DEVELOPER_QUICKSTART.md)
- [HTTP API reference](https://github.com/Evechain/core/blob/main/docs/API.md)
- [Source and examples](https://github.com/Evechain/core/tree/main/sdks/rust)

License: MIT OR Apache-2.0, as declared in package metadata.
