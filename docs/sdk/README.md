# SDK Guides

The repository contains client implementations for five languages. They share the same network API, canonical request formats and protocol signing rules. They are clients of the Rust protocol implementation; they do not maintain an independent authoritative ledger.

| Language | Source | Guide |
| --- | --- | --- |
| Rust | sdks/rust/ | [Rust SDK](RUST.md) |
| JavaScript | sdks/javascript/ | [JavaScript SDK](JAVASCRIPT.md) |
| TypeScript | sdks/typescript/ | [TypeScript SDK](TYPESCRIPT.md) |
| Python | sdks/python/ | [Python SDK](PYTHON.md) |
| Go | sdks/go/ | [Go SDK](GO.md) |

The SDKs provide client-side identity/key helpers, canonical payload construction, signed requests and network operations appropriate to each implementation. They also include durable nonce handling so client restarts do not automatically reset request sequencing.

## Common client flow

The conceptual flow is the same across languages:

1. Load an existing identity from protected storage or create one for first-time enrollment.
2. Connect to an endpoint and verify the remote protocol version and expected network ID.
3. Complete the participant challenge-response enrollment flow where required.
4. Reserve the next durable nonce for the actor and network.
5. Sign a canonical request and submit it to the API.
6. Check the transaction/program status and final commit before relying on the resulting state.

Do not generate a fresh production identity on every process start. Protect private keys and passphrases. Use a separate identity for each required role; a node key, participant key, Agent key, wallet key and signer key are not interchangeable.

## Package and publication status

These directories are source implementations in the repository. Their presence does not, by itself, guarantee that a package has been published to a public package registry or that a particular version is available through a package manager. Use the package metadata in each SDK directory and the release workflow to verify current publication artifacts.

For cross-language changes, update the canonical behavior and tests together. Run the parity suite described in [Contributing](../../CONTRIBUTING.md).
