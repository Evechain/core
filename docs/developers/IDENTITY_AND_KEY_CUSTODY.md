# Identity and key custody

Evechain uses distinct cryptographic identities for different trust boundaries. A key proves control of one principal or infrastructure role; it is not a universal account credential.

## Identity roles

| Key / record | What it proves | What it does not grant |
|---|---|---|
| Participant key | Participant enrollment and participant-authored operations | Node transport identity, Wallet rights or signer authority |
| Node key | Node identity and P2P transport identity | Participant ownership, Wallet authority or consensus signer status |
| Signer key | Consensus support for an authorized signer identity | Ordinary participant rights or Entity control |
| Wallet key | Wallet-scoped permissions and key authorization | Person, Entity or consensus signer ownership |
| Agent key | An enrolled Agent's ability to act under assigned capabilities | Permission beyond the Agent's active assignment and capability grants |

A Person is a Web4 principal associated with a participant. An Entity has owner and controller relationships. An Agent is an independently keyed machine principal. A participant is not automatically an Agent, and a full node or bootstrap seed is not automatically a consensus signer.

## Participant onboarding

Participant join uses a challenge issued by the network API. The client obtains the challenge from POST /v1/participants/challenge; it must not invent a challenge locally or submit a self-issued substitute. The challenge is bound to the network and expires after five minutes.

The join request includes the challenge, participant public key, node public key, requested scopes and two Ed25519 signatures over the same canonical join message: one from the participant key and one from the node key. Those keys must be distinct. The original signed join intent is recorded in the proposal event stream so signers can verify the enrollment evidence rather than relying only on the proposer's resulting participant record.

When an RPC node forwards a join request to the scheduled proposer, the request carries the challenge envelope so the receiving path can validate the same proof. That envelope does not let a caller mint its own challenge or bypass the network-issued challenge requirement. A challenge that is expired, mismatched, already used or not issued by the network is rejected.

Network membership and governance authority are different. An ordinary NETWORK membership grant does not authorize a participant to grant NETWORK membership to others or create the first Space. Those operations require an explicit active Network-governance grant, apart from the one-time signed genesis bootstrap delegation rule.

## Generate and import an application identity

The SDKs can generate distinct participant and node keypairs and reconstruct an identity from existing private seeds. This allows an application to retrieve its key material from an operating-system credential store, managed secret store or HSM/KMS integration:

| SDK | Generate | Import existing keys |
|---|---|---|
| TypeScript / JavaScript | `ClientIdentity.generate(name)` | `ClientIdentity.fromKeys(name, participantSeedHex, nodeSeedHex)` |
| Python | `ClientIdentity.generate(name)` | `ClientIdentity.from_keys(name, participant_seed_hex, node_seed_hex)` |
| Go | `GenerateIdentity(name)` | `IdentityFromKeys(name, participantSeedHex, nodeSeedHex)` |
| Rust | `ClientIdentity::generate(name)` | `ClientIdentity::from_keys(name, participantSeedHex, nodeSeedHex)` |

The JavaScript, TypeScript, Python and Go identity import methods expect 32-byte Ed25519 private seeds encoded as 64 hexadecimal characters. Keep those seeds in a credential manager and retrieve them only when the application starts. Do not serialize an SDK identity struct to JSON as a shortcut: those structs contain raw private seed material.

## At-rest protection

The JavaScript, TypeScript, Python and Go SDKs do not currently share a common encrypted identity-file format. They provide generation/import APIs so the application can use its platform secret manager.

The Rust SDK additionally supports Core's encrypted key-envelope format:

~~~rust
let encrypted = identity.encrypt_envelopes(passphrase, None)?;
let restored = ClientIdentity::from_envelopes(&encrypted, passphrase)?;
~~~

The envelope uses Argon2id to derive a wrapping key and AES-256-GCM to encrypt/authenticate the private seed. It carries versioned KDF/envelope metadata and rotation information. The default Argon2id parameters are 64 MiB memory, three iterations and one lane. Keep the passphrase separate from the encrypted identity file.

For node operation, evechain-node stores encrypted node and optional signer key material. Supply the passphrase through a protected file or secret-injection mechanism. The legacy plaintext fallback is disabled by default and forbidden in LIVE. The key file and passphrase should have separate access controls and protected backups.

## Browser applications

Browser code has a different threat model from a backend SDK. Any extractable key passed into JavaScript memory is accessible to code running in that page, including injected scripts. Never embed a long-lived participant or Agent private key in a public web bundle. Prefer a backend signing service or a browser-specific non-extractable WebCrypto key integration; protect the application with HTTPS, a strict Content Security Policy and XSS controls.

The browser SDK exposes `submitOperationAs(operation, signer)` so an application can supply a signing adapter. It must return an Ed25519 signature for the exact canonical message bytes without disclosing the private key to the SDK caller. Browser durable nonce storage is origin/profile-local and is not shared with backend processes or other devices.

## Durable nonces

SDKs persist a separate monotonically increasing request nonce for each network and actor public key before sending a signed write. This prevents a process restart or lost HTTP response from causing a committed nonce to be reused.

Do not delete, clone or roll back nonce state while continuing to use that identity. Multiple application instances sharing one identity need a shared concurrency-safe nonce allocator; separate independent nonce stores can produce conflicting requests. When a response is lost, check the original request/transaction status before creating a replacement write.

## Recovery and rotation

Keep a tested recovery path for every identity whose continuity matters. Protect encrypted key material and recovery secrets separately. Rotate compromised participant/Agent keys through the relevant protocol authorization and enrollment operations; coordinate node transport identity changes with peer discovery and operator allowlists. Signer-key rotation is a governance and consensus operation, not merely a local file replacement.

Never:
- commit private seeds, key-envelope JSON, passphrases or recovery codes;
- log secret material or paste it into an Agent prompt/model context;
- copy a signer's private key to another operator to increase signer count;
- generate a new identity on every restart and expect the same participant ID; or
- restore nonce state from an older backup while continuing to use the same identity.
