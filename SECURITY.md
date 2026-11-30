# Security Policy

## Supported code

Security fixes are accepted for the current §main§ branch. Release tags are immutable protocol artifacts; operators should use a reviewed, pinned release rather than an unreviewed branch head.

## Report a vulnerability privately

Please use GitHub's **Private vulnerability reporting** for this repository. Do not publish exploit details, private keys, production endpoints, unredacted logs or proof-of-concept payloads in public issues or discussions.

Include the affected commit/tag, component, impact, prerequisites, reproduction steps and any mitigations. Redact network IDs, participant identifiers and operational details when disclosure could expose a deployment.

## Key and signer safety

- Never commit node keys, signer keys, seed phrases, passphrases, API credentials, database URLs with credentials, private endpoint tokens or generated Live deployment directories.
- Keep participant, node and consensus signer identities separate. An ordinary full node is not a signer.
- Protect encrypted key envelopes and passphrase files independently. Use strict file permissions and a managed secret store or hardware-backed custody in production.
- A Live signer set must consist of independently operated signers in separate failure domains. Four processes or containers under one administrator are not four independent operators.
- Never expose signer administration endpoints directly to the public Internet. Restrict management APIs, use TLS at the public edge, and monitor signer health and equivocation evidence.
- Back up genesis, committed event WALs, consensus commit WALs and snapshots. Regularly rehearse recovery before a production incident.

## Protocol invariants

Security-sensitive changes must preserve signed request verification, nonce/replay resistance, deterministic validation, deny-by-default Web4 capabilities, BFT quorum/finality, event hash integrity, replay equivalence, signer membership proofs and atomic state transitions.

Web4 enablement is a genesis-committed protocol choice. Do not activate it on an existing Sandbox, Beta or Live network by changing an environment variable. A coordinated, certified upgrade and recovery/replay validation are required.

## CI and review requirements

Do not skip, mask, conditionally bypass or relax security checks, platform builds, tests, formatting or Clippy warnings. New operation types must be covered by validation, state transition, event replay, authorization and cross-language parity tests. Changes to a deployed protocol require an explicit upgrade/migration plan and operator review.
