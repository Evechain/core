# Identity and key custody

Evechain uses different cryptographic identities for different trust boundaries. Keep them separate.

| Identity/key | What it proves | Who should hold it |
|---|---|---|
| Participant key | Participant enrollment and participant-authorized operations | Person, application backend or approved signing service |
| Node key | Node identity and P2P transport identity | The host/operator running that node |
| Signer key | Consensus support/votes for an authorized signer identity | Authorized signer operator, preferably an HSM/KMS-backed signer |
| Agent key | An enrolled Agent's ability to act under assigned capabilities | Agent runtime or its protected signing service |

Possession of an SDK or node binary does not grant membership, scopes, Entity ownership, Agent authority or signer status. Signer membership is defined by the shared genesis and certified membership transitions. Do not reuse a participant key as a node or signer key.

## Create and reuse an application identity

The SDKs can generate distinct participant and node keypairs and can reconstruct an identity from existing private seeds. Use the import methods to connect an identity retrieved from an operating-system credential store, a managed secret store or an HSM/KMS integration:

| SDK | Generate | Import existing keys |
|---|---|---|
| TypeScript / JavaScript | `ClientIdentity.generate(name)` | `ClientIdentity.fromKeys(name, participantSeedHex, nodeSeedHex)` |
| Python | `ClientIdentity.generate(name)` | `ClientIdentity.from_keys(name, participant_seed_hex, node_seed_hex)` |
| Go | `GenerateIdentity(name)` | `IdentityFromKeys(name, participantSeedHex, nodeSeedHex)` |
| Rust | `ClientIdentity::generate(name)` | `ClientIdentity::from_keys(name, participantSeedHex, nodeSeedHex)` |

The JavaScript, TypeScript, Python and Go identity import methods expect 32-byte Ed25519 private seeds encoded as 64 hexadecimal characters. Store those seeds in a credential manager and retrieve them only when the application starts. Do not serialize the SDK identity struct to JSON as a shortcut: those structs contain raw private seed material. The SDKs reserve request nonces separately in a local durable store; do not delete or copy that nonce state between active processes using the same identity.

**Important current limitation:** the published JavaScript, TypeScript, Python and Go SDKs do not yet provide a common encrypted identity-file format. They provide key generation and import so applications can use their platform's secret manager. The Rust SDK additionally supports Core's encrypted key envelope: call `encrypt_envelopes(passphrase, kdf_params)` and store the resulting `EncryptedClientIdentity` JSON, then restore it with `ClientIdentity::from_envelopes`. It uses Argon2id and AES-256-GCM. Keep the passphrase outside the encrypted file.

## Browser applications

Browser code has a different threat model from a backend SDK. Any key exported into JavaScript memory is exposed to code running in that page, including injected scripts. Prefer a backend signing service or a non-extractable WebCrypto key held by a browser-specific secure storage integration. Never embed a long-lived participant or Agent private key in a public web bundle. Restrict Content Security Policy, protect against XSS, use HTTPS/WSS, and require explicit user authorization before signing a write.

The browser SDK exposes `submitOperationAs(operation, signer)` so an application can supply its own signing adapter. A signing adapter should return a 64-byte Ed25519 signature for the exact canonical message bytes and must not disclose the private key to the SDK caller.

## Recovery and rotation

Keep at least one tested recovery path for each identity. Back up encrypted key material and recovery secrets separately. Rotate compromised participant/Agent keys using the protocol's authorized enrollment/rotation operation; coordinate node transport identity changes with peer discovery and operator allowlists. Signer-key rotation is a governance and consensus operation, not a local file replacement.

Never:
- commit private seeds, keystore JSON, passphrases or recovery codes;
- log signed payloads that include secret material;
- copy a signer's private key to another operator to increase signer count;
- generate a fresh identity on every restart and expect it to retain the same participant ID;
- place a private key in an Agent's prompt, model context or untrusted tool output.
