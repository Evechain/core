# Security Policy

## Report vulnerabilities privately

Do not publish exploitable details, secret values, production credentials, signer keys, node passphrases or unredacted deployment logs in public issues. Use GitHub private vulnerability reporting for this repository. Include the affected commit, component, impact, prerequisites, reproduction steps and mitigations where safe.

## Key separation and custody

- Keep Person, Participant, Agent, Node and consensus signer keys distinct.
- Private keys and passphrases must never be submitted to Evechain Bots model providers, a hosted LLM, a browser extension, a chat transcript or any third-party service.
- Protect encrypted key envelopes and passphrase files separately. Use restrictive file permissions or hardware-backed/managed secret storage for server-side keys.
- Never commit .env files, credentials, generated deployment directories, genesis secrets or production signer material.
- Use independent operators and failure domains for Live signers. Multiple containers under one host or one administrator are not independent operators.
- Restrict signer administration endpoints; expose only the intended public API through TLS and an explicit CORS allowlist.

## Web4 and agent security

Evechain is Web4. An LLM response is untrusted input and is never protocol authorization. Every operation must be signed by a local identity and independently validated by the Rust state machine and network consensus.

Capabilities are scoped and deny-by-default. READ, WRITE, OWN and ACT are independent. Agent assignments, key enrollment, rotation, expiry and revocation must remain replay-verifiable. User approval is required for sensitive operations; an agent must not be able to grant itself new authority.

## Protocol invariants

Security-sensitive changes must preserve:
- canonical serialization and signature verification;
- durable nonce and replay resistance;
- deterministic validation and atomic state transitions;
- BFT signer eligibility, quorum certificates and finality;
- event hashes, commit ordering and startup recovery;
- deterministic replay and state-root equivalence;
- Web4 capability isolation, delegation, expiry and revocation;
- SDK parity across supported languages.

Do not weaken tests, Clippy, formatting, platform builds or acceptance workflows to produce a green badge. New operation types require validation, transition, replay, authorization and client conformance tests.

## Legacy networks

The historical web4_enabled genesis field is retained only to read and verify pre-Web4 ledgers. Do not change a deployed network's genesis or set an environment variable in an attempt to turn on Web4. An existing network requires a certified, quorum-approved migration with a recovery and rollback procedure.

## Production operations

Before accepting public Live traffic, require independent signer operators, a reviewed economic/drain policy, public P2P reachability, TLS, monitoring, protected backups, tested recovery, incident response and documented governance. Passing CI is not evidence that those external controls are in place.
