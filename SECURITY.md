# Security Policy

Security issues in a distributed state machine can affect signer authority, user identities, ledger integrity and the availability of every node that follows the affected protocol. Treat suspected vulnerabilities as private until the maintainers have assessed them.

## Reporting a vulnerability

Do not publish exploit details, working attack code, private keys, passphrases, production credentials, unredacted key envelopes or sensitive deployment logs in a public issue or discussion.

Use GitHub's **Report a vulnerability** workflow from the repository's Security tab when private vulnerability reporting is enabled. If that option is unavailable, contact the repository maintainers through a private channel and ask for a secure disclosure path. Do not include secrets in the first message.

A useful report includes, where safe:

- affected component and commit or release;
- security impact and realistic prerequisites;
- a minimal reproduction or proof of concept that does not expose real credentials or user data;
- relevant configuration and environment assumptions;
- any known mitigation or indication that the issue may be actively exploited.

This repository does not publish a response-time commitment in this policy. Avoid public disclosure until a coordinated disclosure plan has been agreed with the maintainers.

## Security boundaries

| Boundary | What it is responsible for | What it does not replace |
| --- | --- | --- |
| SDK / application | Creating canonical requests and protecting client-held identities | Protocol authorization or finality |
| HTTP API | Parsing requests, verifying request envelopes, applying service middleware and forwarding to the node backend | The core state machine or consensus |
| vnetwork-core | Operation validation, authorization, replay protection and deterministic state transitions | Independent signer agreement |
| vnetwork-consensus | Signer eligibility, proposal verification, support aggregation and certificates | Secure key custody or operator independence |
| vnetwork-storage | Durable commit records, event history, checkpoints and recovery verification | External backups and tested disaster recovery |
| vnetwork-node | P2P transport, replication, synchronization and signer runtime | A trusted network perimeter or safe infrastructure by itself |
| Vector Language frontend | Parsing, semantic checks and compilation | Actor authentication, ledger authority or cryptographic signatures |

The language frontend contains local/demo facilities that are not the production ledger. Do not use frontend-local checksums or placeholder signature fields as proof of identity, authorization or consensus. Production operations must pass through the core, consensus and storage path.

## Identity and key custody

The protocol uses distinct key roles. Keep these credentials separate:

- **Node key** — identifies the network process to peers.
- **Participant key** — authenticates a participant's enrollment and signed requests.
- **Wallet key** — authorizes actions under wallet policy.
- **Agent key** — identifies an Agent and proves possession during enrollment or rotation.
- **Signer key** — authorizes consensus proposals and support messages.

A node is not a signer merely because it is running. A participant key is not a node key. Never copy one operator's signer private key to another signer or reuse keys across unrelated roles.

Node and signer key envelopes are encrypted by the current implementation using Argon2id key derivation and AES-256-GCM authenticated encryption. Encryption does not protect a key if the passphrase is exposed. Store passphrases separately from encrypted envelopes, restrict file permissions, and use an appropriate managed or hardware-backed custody system where the deployment supports it.

Operational requirements:

- Prefer NETWORK_KEY_PASSPHRASE_FILE or another protected secret-delivery mechanism over putting passphrases in command history or process arguments.
- Keep secret files outside the repository and deployment manifests. Do not commit .env files, private keys, passphrases, seed material or generated identity directories.
- Keep encrypted key files and passphrase files under restrictive permissions. Live preflight expects private files to be inaccessible to group and other users.
- Keep backups of node and signer keys separately from ledger-data backups, using encrypted offline or managed custody.
- Do not send private keys, passphrases or seed material to an LLM, hosted model, browser tool, issue, chat transcript or third-party support service.
- Live profile configuration rejects plaintext-key fallback. Do not weaken that restriction.

Key rotation is an operational event. Use the node's supported encrypted-key rotation path, retain the required protected recovery material, and coordinate signer rotation with the network's membership and upgrade process.

## Request authentication and replay resistance

Network writes are not trusted because they arrive over HTTPS or from a known SDK. Signed operations bind a canonical payload to the network ID, actor public key, request ID, timestamp and nonce. The server verifies the request envelope; the core checks authorization and replay constraints before staging the transition.

Clients must preserve durable nonce state for the relevant network and actor. Do not clone a client's nonce file between independently active processes or reset it casually. A retry must not silently reuse a request nonce that may already have been accepted.

For Web4:

- READ, WRITE, OWN and ACT are separate rights.
- Grants are scoped, time-bounded where configured and deny-by-default.
- ACT must be limited to explicitly permitted operations.
- Agent keys require proof-of-possession; pending-key Agents cannot act.
- An Agent cannot grant itself new authority.
- Revocation, expiry and delegation constraints must remain verifiable during replay.

An LLM output or device-agent plan is untrusted input. It does not authorize an operation. A valid local signing key and the network's capability checks are still required.

## API and network exposure

The API includes request-size limits, CORS handling, tracing and an in-process per-IP rate limiter. Those controls are useful safeguards, not a complete edge-security system or a substitute for network-level denial-of-service protection.

For a public deployment:

- Use TLS at the API server or at an explicitly trusted TLS-terminating reverse proxy.
- Use HTTPS for public API URLs. Do not expose an unencrypted public management interface.
- Configure NETWORK_CORS_ALLOWED_ORIGINS with the exact application origins. Wildcard origins are not accepted by the current CORS configuration.
- Leave NETWORK_TRUST_PROXY_HEADERS disabled unless the service is behind a trusted proxy that sanitizes forwarded headers. Do not trust client-supplied X-Forwarded-For.
- Protect administrative operations with a strong, separately stored NETWORK_ADMIN_TOKEN. ATLAS_ADMIN_TOKEN remains a legacy alias. Do not expose administrative routes to the public Internet unnecessarily.
- Do not expose signer or node-management endpoints directly when they can be kept on a private network.
- Restrict inbound P2P and API ports to the intended network role and deployment topology.

A reverse proxy must be configured as a security boundary, not merely placed in front of the service. Ensure direct access to the upstream port cannot bypass TLS, origin restrictions or network policy.

## Consensus and operator independence

The consensus implementation validates signer membership, signer-key uniqueness, proposal commitments, support signatures, signer epochs and equivocation evidence. Its default quorum threshold is 6,667 basis points of active signer weight.

The code cannot make operators independent. Four signer processes under one administrator, one host, one storage system or one failure domain do not create four independent operators. A Live deployment needs separate custody, hosts and failure domains, reviewed signer access, coordinated upgrades and a recovery process.

Never:

- change a deployed network's genesis to force a protocol feature on;
- add an unauthorized signer or replace a signer's key outside the committed membership procedure;
- run a mixed protocol-version signer set during an incompatible upgrade;
- suppress equivocation evidence or lower a protocol safety threshold to get a deployment running.

The legacy web4_enabled genesis field exists for compatibility with pre-Web4 ledgers. It is not a runtime feature toggle. An existing network requires a separately reviewed, quorum-authorized migration before changing its committed protocol behavior.

## Storage, backups and recovery

The storage layer verifies the event chain and its exact relationship to certified consensus commits during recovery. It also validates the expected genesis, proposal metadata, state-root continuity and checkpoint commitments.

Treat these artifacts as security-sensitive:

- genesis.json;
- events.wal and consensus_commits.wal;
- pending and committed markers under wal_tx/;
- certified checkpoints and equivocation records;
- transaction/program records and entity indexes;
- node, participant, wallet, Agent and signer key material.

Do not edit WAL records or checkpoints by hand. A mismatch should be investigated and preserved for forensic review.

The repository's scripts/backup.sh collects known ledger files into an archive. It does not itself prove that a backup was captured from a quiescent, mutually consistent storage state, and it does not include private keys. Coordinate a supported backup window or storage snapshot with the node operator, protect the archive, back up keys separately and test restoration before relying on a backup. The Explorer's backup API route currently returns HTTP 501 and directs operators to the host-side script; it is not a working remote backup service.

## Security-sensitive changes

Changes to canonical serialization, signature payloads, identity derivation, nonce handling, authorization, operation validation, consensus, WAL ordering, checkpoints, recovery or replay require focused regression tests.

At minimum, consider:

- malformed, duplicate, expired and revoked credentials;
- replayed requests, duplicate nonces and request-ID collisions;
- unauthorized and cross-scope Entity or Agent actions;
- invalid signer membership, duplicate signer public keys and equivocation;
- mismatched proposal, certificate, event or state-root commitments;
- crashes at each persistence boundary and replay after recovery;
- cross-language signing and canonical-serialization parity.

Keep formatting, lint, platform builds, protocol tests and acceptance workflows enabled. A skipped test or weakened threshold is not a security fix.

## Deployment readiness is an operator responsibility

CI validates the code paths and disposable deployment material exercised by its workflows. It cannot verify real signer independence, physical key custody, external DNS and routing, certificate renewal, host hardening, cloud IAM, backup isolation, monitoring coverage, governance or incident response.

Before accepting public Live traffic, document the operators and responsibilities, approve the drain policy, verify external reachability and TLS, establish secure key custody, test backups and recovery, and agree on an incident and upgrade process.

For the operational checklist, see [Live Deployment](docs/operations/LIVE_DEPLOYMENT.md) and [Configuration](docs/operations/CONFIGURATION.md).
