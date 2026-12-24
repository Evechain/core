# Evechain Rust SDK

The official asynchronous Rust client for connecting services and agents to Evechain.

## Install

~~~toml
[dependencies]
evechain-sdk = "0.2.0"
# Required when constructing typed protocol operations or signer key material.
evechain-types = "0.2.0"
~~~

The SDK depends on the published evechain-types protocol crate and evebook-language compiler crate. Cargo resolves those registry dependencies for applications outside this repository.

## Capabilities

Typed protocol models, protected Ed25519 identities, encrypted identity envelopes, network and protocol compatibility checks, challenge-response participant onboarding, local Evebook compilation and .vx/.vdx submission, signed operation submission, wallet and transfer approvals, Web4 entity/agent/capability methods, ledger proof and reconstruction verification, durable request nonces, and WebSocket event streaming.

Use evechain-types directly when an application needs canonical wire types without the transport client:

~~~toml
[dependencies]
evechain-types = "0.2.0"
~~~

## Sign operations as an entity agent

The default `submit_operation` uses the participant key in `ClientIdentity`. For an agent or external key provider, implement `NetworkOperationSigner` and call `submit_operation_as`. The trait accepts a public key and a signing callback, so an HSM or remote signer does not need to expose its private key.

~~~rust
use evechain_sdk::EvechainClient;
use evechain_types::{NetworkOperation, ProtectedSigningKey};
use std::collections::BTreeMap;

// Load the seed from a secret manager; never hard-code it.
let agent_signer = ProtectedSigningKey::from_private_hex("agent", &agent_private_seed)?;

let operation = NetworkOperation::UpdateEntityMetadata {
    entity_id: "ent_example".to_string(),
    metadata: BTreeMap::from([("status".to_string(), "active".to_string())]),
};
let receipt = client.submit_operation_as(operation, &agent_signer).await?;
~~~

The signer key must match an agent key enrolled for the actor and authorized on the target network. Applications using an HSM can implement the public `NetworkOperationSigner` trait instead. The SDK persists an independent nonce sequence for each actor. The node validates all permissions, signatures and consensus rules.

The client also exposes generic JSON GET/POST methods and typed `NetworkOperation` submission, so applications can call the full node API and use protocol operations without relying on a dedicated convenience method.

## Security model

Participant and node identities are distinct. The SDK protects signing-key material in memory and supports encrypted key envelopes for persisted identity data. Durable write nonces are committed to local storage before requests are sent to avoid nonce reuse after a lost response.

Keep key material in an application secret store, use TLS for remote endpoints, and verify proofs/finality where required. The SDK does not bypass node policy, scope checks, capability grants or consensus.

- [Rust SDK guide](https://github.com/Evechain/core/blob/main/docs/sdk/RUST.md)
- [Developer quickstart](https://github.com/Evechain/core/blob/main/docs/developers/QUICKSTART.md)
- [HTTP API reference](https://github.com/Evechain/core/blob/main/docs/reference/HTTP_API.md)
- [Source and examples](https://github.com/Evechain/core/tree/main/sdks/rust)

License: MIT OR Apache-2.0, as declared in package metadata.
