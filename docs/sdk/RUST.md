# Rust SDK

The official Rust client is published as evechain-sdk from sdks/rust. It is an asynchronous client for connecting to Evechain, creating protected client identities, joining a network, submitting signed operations/programs, reading receipts and proofs, and subscribing to WebSocket events.

## Install

```toml
[dependencies]
evechain-sdk = "0.2.0"
evechain-types = "0.2.0"
```

Use evechain-types directly when your application needs the canonical protocol types without the HTTP client.

## Identity separation

ClientIdentity::generate(label) creates separate Ed25519 participant and node keys. The participant key is used for participant-authored operations and join authentication; the node key identifies the client node during onboarding. Neither is a consensus signer key or a Wallet/Agent key.

The Rust SDK supports Core's versioned encrypted key envelopes. Encrypt the identity before persistence and keep the passphrase outside the identity file. The protected key implementation uses zeroizing containers for sensitive in-memory material. See [Identity and key custody](../developers/IDENTITY_AND_KEY_CUSTODY.md).

## Connect and join

The example application under examples/rust demonstrates the complete flow. Its configuration uses EVECHAIN_ENDPOINT and EVECHAIN_NETWORK_ID; use the operator's actual values:

```sh
EVECHAIN_ENDPOINT=http://127.0.0.1:18081 \\
EVECHAIN_NETWORK_ID=vector-sandbox-1 \\
cargo run --manifest-path examples/rust/Cargo.toml
```

The client connects through GET /v1/network/info and checks protocol compatibility. Participant join uses the challenge and join routes under /v1/participants; it is not a separate /v1/participation endpoint.

## Client capabilities

The Rust SDK exposes asynchronous methods for:
- network information and status;
- participant challenge-response onboarding and scope reads;
- signed NetworkOperation submission;
- Evebook source compilation/import resolution and .vx/.vdx submission;
- Wallet/transfer approval helpers;
- Web4 Entity, Agent and signed-read operations;
- transaction/program status, ledger proof and entity reconstruction checks; and
- WebSocket event subscriptions.

Use the published Rust API as the exact interface contract; examples and helper method names evolve with the package version.

## Sign as an Agent or external actor

The default participant operation path signs with the participant key in ClientIdentity. For another actor, implement the public NetworkOperationSigner interface and submit with the actor-specific method. This permits an HSM or remote signing service to perform the Ed25519 operation without handing the SDK the private seed.

The actor key must already be enrolled and authorized by Core. The SDK does not bypass capability grants, Wallet permissions or consensus validation.

## Durable nonce reservation

The Rust client stores nonce reservations per network and actor under the user's Evechain data directory by default. Reserve a nonce before constructing a custom signed request. Prefer the fallible durable reservation method; the legacy convenience wrapper may panic if it cannot reserve safely. Do not roll back or clone one identity's nonce state across independent writers.

## Source and validation

```sh
cargo test --manifest-path sdks/rust/Cargo.toml
cargo check --workspace --all-targets --all-features
```

Source: sdks/rust/. Runnable example: examples/rust/. Shared protocol types: crates/evechain-types/.
