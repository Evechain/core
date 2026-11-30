# Web4 Protocol Foundation

Status: **merged into `main`; production activation remains genesis-gated and requires a coordinated, certified network upgrade**

This document records the Web4 principal, entity, agent and capability layer currently being added to v-kernelx. The Rust kernel remains authoritative. SDKs, API handlers, CLI commands and Explorer views submit or inspect protocol data; they do not own consensus state transitions.

## 1. Protocol model

Web4 v1 distinguishes:

| Concept | Meaning |
|---|---|
| Person | Human principal associated with a participant |
| Entity | Personal workspace, organisation, business, DAO, project, group or institution |
| Agent | Independently keyed machine actor |
| Participant | Network membership and enrollment; not automatically an agent |
| Node | Network infrastructure identity; not automatically a person or agent |

Person IDs are derived from participant IDs with a dedicated domain. Personal Entity and Agent IDs use separate domain-separated derivation. Display names and public keys are not permanent primary keys.

A Web4-enabled participant join atomically creates a Person, one personal Entity owned and controlled by that Person, one Personal Agent in PENDING_KEY, and one initial empty Agent assignment. The existing PARTICIPANT_JOIN event carries the bootstrap data. Replay validates relationships and rejects duplicates. Legacy join events without a Web4 payload remain readable.

A pending-key Agent cannot act. It requires an independent Ed25519 public key and proof-of-possession. Key rotation requires a proof signed by the new key, increments key version, records the prior and new keys, and is verified again during replay. Revocation also revokes active assignments.

## 2. Entities and assignments

An EntityRecord has a canonical ID, type, name, creator, owner, controller, optional parent, lifecycle status, deterministic metadata, timestamps and version.

An Entity may have multiple Agents. An Agent may serve multiple Entities only through separate assignments. Each assignment is scoped to one Entity and may reference only capability grants issued for that same Agent and Entity.

An Agent cannot own an Entity, control its own controller, self-assign, or grant itself authority. Pending-key Agents may be recorded as assigned but cannot resolve as active actors or execute actions.

## 3. READ, WRITE, OWN and ACT

Web4 v1 defines four independent rights:

- **READ**: inspect data within an exact resource scope.
- **WRITE**: change permitted non-financial metadata or state.
- **OWN**: manage ownership, lifecycle and delegation within the authority actually held.
- **ACT**: invoke an explicitly allowed operation within its constraints.

Rights are not implied by one another. OWN does not imply ACT. ACT does not imply ownership. Grants can constrain operation names, not-before and expiry times, amount per operation and delegation.

Authorization is deny-by-default. Explicit DENY overrides ALLOW, including implicit owner/controller READ, WRITE and OWN. ACT is never implicit for an Entity owner or controller.

Delegation requires an active parent ALLOW grant with delegation enabled. A child must retain the parent's exact scope, use a subset of rights and operations, have a lower delegation depth, and cannot outlive or exceed the parent's amount limit. Parent revocation or expiry invalidates descendants.

Current v1 resource scope supports exact ENTITY resources only. Wildcards, inferred scopes and other resource kinds are rejected until separately specified.

## 4. Signed operations and replay

Web4 writes use the existing signed operation envelope, request ID, nonce, canonical payload hash and normal transaction/consensus path. Current typed operations cover Entity creation/update/ownership transfer; Agent registration, key enrollment, key rotation and revocation; Agent assignment creation/update/revocation; Capability grant/revocation; and signer-authorized migration of an existing participant.

Agent enrollment and rotation proofs use the domain vnetwork/agent-key-enrollment/v1 and bind the network ID, Agent ID, key version, nonce and public key. The proof is stored in the event and verified again during replay.

The authoritative state stores Persons, Entities, Agents, Agent assignments and Capability grants. When Web4 is active, these registries and the activation flag are included in the canonical state root. Every mutation emits a ledger event with before/after commitments. Replay applies and validates event transitions; it does not trust frontend or external agent state.

## 5. Feature gate and network profiles

Web4 is disabled by default.

For a new disposable test network, scripts/prepare-network-deployment.sh accepts the option --web4-enabled true. The flag is serialized into shared genesis and passed to nodes through NETWORK_WEB4_ENABLED. Nodes reject a configured value that conflicts with shared genesis. Beta and Live Compose manifests pass the setting and default to false.

Do not turn this flag on for an existing Sandbox, Beta or Live network as an informal environment-only change. This implementation does **not** yet provide a complete certified in-place activation for an existing v2 network. A safe upgrade still requires coordinated versioning and signer software rollout, explicit activation, snapshot/replay compatibility tests and operator approval. MigrateLegacyParticipant is available only after Web4 has already been enabled; it does not activate Web4 on a disabled network.

No production genesis, keys, network IDs, secrets or live signers are changed by this feature branch.

## 6. API, SDKs, CLI and Explorer

When Web4 is enabled, the Rust API exposes:
- GET /v1/web4/summary for minimal public registry counts and public identifiers/status.
- POST /v1/web4/operations for typed Web4 operations through the standard signed-operation backend.
- POST /v1/web4/read/entities/{entity_id} for an entity-scoped signed READ.
- POST /v1/web4/read/persons/{person_id} for a signed READ of a person's personal Entity.

Signed READ requests use domain vnetwork/web4/read/v1 and bind network ID, actor public key, exact resource scope and timestamp. The API verifies the Ed25519 signature, bounded timestamp, active principal and effective READ authorization.

Rust, JavaScript, TypeScript, Python and Go SDKs expose operation helpers and signed-read methods. The vn CLI exposes Web4 summary and JSON operation submission. The Explorer panel displays the live registry summary and requires a signed READ request before showing detailed Entity information. It does not store or request private keys.

## 7. Validation expectations

Regression coverage includes atomic personal provisioning; duplicate identity rejection; legacy join compatibility while disabled; agent key enrollment/rotation/revocation; independent rights and DENY precedence; assignment isolation; expiry and amount limits; delegation constraints; signer-authorized migration; event replay/state-root equality; and cross-language canonical operation/proof vectors.

The existing required CI jobs remain required: Rust formatting, Ubuntu/Windows/macOS checks/tests/Clippy, SDK parity, Explorer checks, four-node live acceptance, and Beta/Live deployment readiness. PASS means an actual GitHub Actions check completed successfully.

## 8. Deliberate non-goals and outstanding integration

This milestone does not change the existing token vector dimensions, Energy semantics, supply accounting, loans, staking, projection, insurance or transport. It does not include the VSAA reasoning runtime, private memory, planning or LLM execution.

The repository's vendored VectorSpace compiler is pinned at v-langx 1.2.0 and verified by scripts/sync-vectorspace.sh --check. This branch does not silently modify that pinned source. Full .vx/.vdx syntax for Web4 needs a separately versioned VectorSpace grammar release and coordinated compiler/SDK synchronization. CLI JSON operations are not a substitute for claiming that language integration is complete.

This is an implementation record for a feature branch, not an assertion that all milestone acceptance gates or production upgrade steps have passed.


The Explorer also proxies personal reads through POST `/api/web4/read/persons/{personId}`; the proxy forwards the signed request to the Rust `/v1/web4/read/persons/{personId}` endpoint without storing signing keys.
