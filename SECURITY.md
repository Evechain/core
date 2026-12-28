# Security Policy

Evechain Core handles signed operations, wallet authorization, economic balances and consensus messages. Treat changes to these paths as security-sensitive even when the code change appears local.

## Reporting a vulnerability

Do not publish an exploit, private key, seed phrase, wallet proof, production endpoint credential or other sensitive material in a public issue.

Use the repository's private GitHub Security Advisory reporting flow (Security → Advisories → Report a vulnerability) so maintainers can coordinate triage and a fix without exposing details. Include the affected commit or release, the affected component, the preconditions needed to reproduce the behavior, and a minimal non-destructive reproduction. Do not include real user secrets or production funds.

If private advisory reporting is unavailable, contact a repository maintainer through an existing trusted channel and request a private reporting route. Do not invent or assume a security contact address.

## Security invariants

- An operation signature authenticates the actor and payload; it does not automatically authorize every wallet named by the operation.
- Wallet permission, expiry, amount limits, receive policies and approval thresholds are checked by deterministic reducers.
- A multisig wallet must fail closed when the operation type cannot carry and verify the required approvals. It must never silently downgrade to one key.
- Contract and Web4 Compute charges name the payer in the signed operation. The reducer must not choose a wallet based on iteration order.
- Economic transitions are staged and must preserve token and resource supply. Replay must apply the same authorization and conservation rules.
- Projection payouts require a mandate from the payout wallet and a bounded destination/asset/amount/time window.
- Stake slashing requires a reason and an evidence reference with a committed digest.
- Gossip delivery is not authorization and must not itself trigger an economic state change.
- The public wallet endpoints expose public on-ledger data. Private wallet-scoped application data needs a separate signed read path checked against View permission.

## Production configuration

Do not expose administrative or signing credentials through public routes, logs, metrics or example configuration. Keep validator and wallet signing material outside the repository and deployment images. Use a TLS-terminating, access-controlled production ingress; bind node administration to a private network; restrict upload and diagnostic endpoints; rotate credentials; and apply rate limits at both ingress and application layers.

A deployment must explicitly configure its network identity, genesis commitment, protocol version, signer set, peer allowlist or discovery policy, persistent storage and backup/recovery process. Do not reuse sandbox keys or genesis data in a live network.

## Verification

Security-sensitive changes require regression tests for unauthorized actors, revoked/expired keys, duplicate requests, replay, threshold failure, boundary amounts, malformed payloads, event tampering and conservation. Multi-node changes additionally require restart, retry, peer-isolation and malicious-message tests.

A passing static-analysis or CI run is useful evidence, not a claim that the whole protocol has been independently audited. No audit or certification is implied by this policy.

## Wallet read privacy

Wallet list and balance endpoints are not a global private-ledger export.
Unauthenticated GET reads are limited to wallets under explicitly public
regions. Private wallet detail, account, reputation and vector projections
require a signed `SignedWalletViewRequest` and an active `View` permission
for that wallet. The signature is scoped to the network, wallet and exact
read resource; stale, future-dated or cross-resource requests fail closed.


## Validator stake slashing evidence

Under protocol `vector-network/2.2.0`, a `SlashStake` action must carry the
complete typed `EquivocationEvidence`, not only a caller-supplied URI and
digest. Every support in the proof is checked as an Ed25519 signature in the
same network, genesis, protocol, signer epoch, height, round and support
phase; the supports must conflict. The signer is resolved against the
committed signer set for that historical epoch and both support signatures are
verified against that member's key. Only Validator-class stake owned by the
equivocating signer can be slashed. The evidence reference must be
`equivocation://<blake3(canonical evidence)>`, and the digest is checked by
the reducer. A malformed, altered, cross-network or wrong-owner proof rejects
the staged action without changing balances or stake state.

Legacy v2.1 events without a typed evidence field remain decodable and replay
under their historical protocol rules; typed v2.2 evidence is not accepted
before protocol activation. New v2.2 slash requests fail closed when the
cryptographic proof is absent.

## Program and transaction read privacy

Anonymous program and transaction lookup routes return metadata/commitment
summaries only. Submitted source bytes, resolved imports, execution parameters,
outputs, validation errors, event IDs, quorum certificates and the serialized
operation are not exposed by a public identifier lookup. Full program or
transaction records require a fresh Ed25519 request signed by the original
submitter/actor and bound to the current network and exact record ID.


## Administrative and upload token boundaries

The administrative token is read from `EVECHAIN_ADMIN_TOKEN` and must contain at least 32 bytes after trimming. It currently protects the node-connect administrative route; it is not a general substitute for participant, Wallet or Agent signatures. IPFS upload uses a separate `EVECHAIN_IPFS_UPLOAD_TOKEN` with the same minimum length and constant-time comparison. Do not reuse either credential for another purpose.

There is no in-API token-management or overlapping-key rotation endpoint. Rotate a token through the deployment secret manager: generate a new random value, update the secret, restart/redeploy the API with the new value, and verify the protected route before removing the old secret from the secret manager. The process accepts one configured value at a time, so plan a coordinated restart rather than assuming dual-token overlap.

The node's LIVE configuration rejects plaintext public API binds unless TLS is enabled or an explicit TLS-terminating reverse proxy is declared. The standalone API executable rejects a public plaintext bind in LIVE profile. Keep the default API bind loopback, allowlist CORS origins, trust forwarded client IPs only from configured proxy CIDRs, and retain application plus ingress rate limiting. IPFS uploads require the bearer token, `application/octet-stream`, a non-empty body and the configured content-size cap; non-local Kubo RPC endpoints require HTTPS.
