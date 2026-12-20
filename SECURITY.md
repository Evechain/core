# Security policy

Evechain handles network identities, signed operations, economic state and durable consensus history. Security is therefore a property of the complete deployment: protocol implementation, signer operation, key custody, node configuration, API exposure, storage, monitoring and recovery.

This file documents the security boundaries visible in this repository. It is not an independent audit, formal verification report, warranty or guarantee that a deployed network is secure.

## Reporting a vulnerability

Please do not disclose an exploitable vulnerability in a public issue, pull request or discussion.

Use [GitHub's private vulnerability reporting for Evechain Core](https://github.com/Evechain/core/security/advisories/new). Include the affected release or commit, component, impact, reproduction conditions and any relevant logs with secrets removed. If the private reporting endpoint is unavailable, contact the maintainers privately through a verified project channel and request a secure reporting route.

Do not attach private keys, key envelopes with their passphrases, production genesis secrets, personal data or credentials unless the maintainers explicitly provide a secure transfer method. Coordinated disclosure should be agreed with the maintainers before publishing technical details.

## Security boundaries and assets

The implementation separates several credentials and trust domains. They must not be treated as interchangeable.

| Asset / identity | Purpose | Security boundary |
|---|---|---|
| Participant key | Signs membership challenge responses and participant-authored operations | Identifies an enrolled participant actor |
| Node/transport key | Identifies a node to the P2P network | Establishes node transport identity; does not confer signer authority |
| Signer key | Signs consensus support and signer-bound messages | Must correspond to an active signer in committed membership |
| Wallet key | Authorizes operations under a Wallet's permissions and policy | Does not imply Person, Entity or network signer ownership |
| Agent key | Independently identifies an Agent actor | Requires enrollment proof-of-possession and active assignment/capabilities |
| API administrator token | Protects configured administrative endpoints | Does not replace protocol signatures, authorization or consensus |

A full node is not automatically a signer. A participant is not automatically an Agent. An Agent cannot own an Entity. Never reuse one private key across these roles merely to simplify deployment.

## Implemented protocol controls

### Request authentication and replay protection

A signed write binds its request ID, network ID, actor public key, nonce, timestamp and canonical operation payload. Core rejects a mismatched network, a duplicate request ID or a nonce that does not advance the actor's accepted sequence. SDKs reserve and persist durable nonce values before sending writes so a lost response does not cause a restart to re-use a committed nonce.

A client must still query transaction/program status before retrying an uncertain write. Do not create a new request with an arbitrary nonce simply because the HTTP response was lost.

### Cryptography and canonical data

The shared types implement Ed25519 request and signer signatures, canonical public-key parsing and BLAKE3 commitments. The code rejects malformed/non-canonical Ed25519 public keys and known weak identity encodings. Event payloads, proposal data and state/commitment structures use canonical serialization before hashing or signing.

The presence of cryptographic primitives does not make custom signing code safe by itself. Applications should use the version-matched SDK and must not reimplement canonical payload construction from prose.

### Consensus and finality

The default quorum threshold is 6,667 basis points of active signer weight. Proposals and quorum certificates bind the network ID, genesis commitment, protocol version, epoch, signer-set hash, consensus parameter hash, parent and state commitments, event ordering and signer supports. A signer verifies the proposed transition rather than trusting the proposer's claimed result.

Live genesis validation enforces at least four active signers, distinct node identities and a maximum one-third share of active weight per signer. The current supplied deployment manifests are built around exactly four signers. These code-level checks do not prove that signer operators, machines, cloud accounts, administrators, power or network routes are independent. That is an external deployment responsibility.

### Storage integrity and recovery

The storage layer maintains event and consensus WALs, commit metadata and certified checkpoints. It verifies event continuity and cross-checks persisted events against certified proposals before replay. An uncertified legacy snapshot by itself is not accepted as a trusted checkpoint. Recovery fails closed on inconsistent committed history; it only quarantines a final, incomplete WAL fragment under a narrow trailing-write rule.

Operators should use the supported startup/recovery and integrity-verification paths. Manual edits to WALs, event JSON, signer membership or genesis can invalidate the evidence needed to establish state.

### Web4 authorization

Web4 v1 separates Person, Entity and Agent principals. Capabilities identify an exact ENTITY resource scope and one or more of READ, WRITE, OWN and ACT. Grants can allow or deny, constrain allowed operations, time windows, per-operation amounts and delegation. Explicit DENY overrides matching ALLOW, including implicit owner/controller READ, WRITE and OWN. ACT is never implicit.

An Agent requires an independently enrolled key, an active assignment and relevant capability authority. A pending-key Agent cannot act. Revoked/expired parent grants invalidate delegated descendants. The current v1 resource-scope implementation does not support wildcards or arbitrary resource kinds.

## Key storage and custody

The Rust identity/key-envelope implementation supports Argon2id key derivation and AES-256-GCM authenticated encryption, with versioned envelopes and rotation metadata. Protected Rust key material is held in zeroizing containers. The default envelope KDF settings are parameters in the file format and are validated on load.

Do not infer that every language SDK writes the same encrypted identity file. The Rust SDK exposes the Core encrypted envelope. JavaScript, TypeScript, Python and Go clients have their own identity and durable-nonce implementations; use an operating-system credential store, KMS, HSM or application secret manager for their long-term private-key custody. Browser keys remain subject to browser-origin, page and device security boundaries.

For node operation, use encrypted node/signer key envelopes, restrict passphrase files and key-file permissions, mount secrets read-only where practical, and keep generated deployment directories out of source control. Plaintext legacy-key migration is a deliberate offline operation, not a supported production storage mode. allow_plaintext_key_fallback defaults to false and is forbidden in LIVE configuration.

## API and infrastructure controls

- Expose remote application traffic through HTTPS/WSS with verified certificates. TLS may terminate in the node or at a controlled reverse proxy configured for WebSocket upgrades.
- Set explicit allowed CORS origins. Wildcard CORS is rejected by the current server configuration.
- Keep API bind addresses, advertised URLs and P2P multiaddresses distinct. Do not expose signer node administration ports unnecessarily.
- Request body limits and rate limiting are implemented in the API server. Proxy-derived client IPs are trusted only when NETWORK_TRUST_PROXY_HEADERS is explicitly enabled; configure that only behind a proxy whose forwarding behavior you control.
- Configure EVECHAIN_ADMIN_TOKEN before exposing endpoints that require administrative access. Store it as a secret and send it only over TLS. The token is not a replacement for signed actor operations.
- The standalone evechain-api process has no attached consensus backend. Use the API embedded in evechain-node for network RPC.
- The node binary currently rejects unsupported relay-server and mDNS configuration paths; do not assume a configured feature is active merely because a sample TOML contains a related setting.

The node uses network/profile/genesis checks to reject incompatible peers and local/private P2P destinations in Beta/Live unless explicitly overridden. Do not enable local-address overrides on a public network without an understood operational reason.

## Economic and protocol invariants

- Token vectors are exactly three dimensions: [token, auth_ratio_au, energy]. Only the token component is transferable; the other two are non-transferable during a transfer.
- Drain rates are configured separately for each transfer scope. An unconfigured rate is a fail-closed validation error.
- Request IDs and actor nonces are replay-protected.
- Program submissions bind source, language/compiler versions, execution parameters and imported modules. Signers independently rebuild the compiled program and re-execute it before supporting the candidate state.
- Network genesis commits the network's profile and operating parameters. New networks enable Web4. The historical web4_enabled field exists for legacy decode/replay; changing it in a running network's config is not a migration.

## Additional economic-state controls

The generalized vector-economy actions are state-changing protocol operations and must be reviewed as such:

- Resource-dimension registration, valuation changes and issuance use the issuer wallet's `ManageKeys` permission. Resource transfers require a transferable dimension, sender `Send` authority and an allowed recipient receive policy.
- Issuance is capped by the dimension's committed `max_supply`; transfers and asset movements preserve the resource supply registry. Economic actions are staged and replayed against before/after commitments.
- Stake, projection and insurance assets are held in explicit escrow balances. Unstaking has a seven-day cooldown; early exits apply risk-class penalties and forfeit currently accrued unclaimed stake rewards.
- Stake slashing and projection settlement require an active network signer. Insurance claims are bounded by purchased coverage, verified exposure and available pool assets. These controls do not prove external outcomes.
- Loan-obligation recovery is available only after an explicit default and requires lender `LoanInteract` authority. Recovery is limited to currently tagged holdings and actual available token balances; it is not an unrestricted wallet seizure.
- Transport certificate verification does not lock origin assets or mint destination assets. Until the complete workflow and cross-network supply invariants exist, do not use the transport types or P2P envelopes to move production value.

## Deployment baseline

Before operating a public Beta or Live network, document and test:

1. Independent signer operators and failure domains, with a governance process for signer membership and upgrades.
2. Private key generation, encrypted storage, passphrase custody, access logging and key-rotation/revocation procedures.
3. Network DNS, P2P reachability, HTTPS certificates, CORS origins and firewall rules.
4. Persistent storage, monitored disk capacity, protected backups and restore/recovery drills.
5. Health/readiness monitoring, alert ownership, incident response, transaction status checks and a way to pause unsafe operations.
6. Coordinated binary, protocol, genesis and SDK upgrades, including recovery/rollback procedures.

The repository's preflight scripts and CI validate only the conditions they can observe. They cannot establish independent ownership of infrastructure, real-world key custody, actual public reachability, backup quality, governance legitimacy or incident readiness.

## Scope and maintenance

Security-sensitive changes include canonical serialization, signature domains, nonce/replay handling, identity derivation, Agent enrollment, capability delegation, signer membership, quorum calculation, event hashing, commit ordering and recovery logic. Such changes require focused tests, cross-language parity where applicable, a threat review and coordinated upgrade notes.

For ordinary support requests, use [SUPPORT.md](SUPPORT.md). Do not use public issue trackers to report security vulnerabilities.
