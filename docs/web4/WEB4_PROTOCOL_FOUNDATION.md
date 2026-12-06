# Web4 protocol foundation

Web4 is the canonical Evechain network protocol. It is not a feature layered on top of a different network, and it is not a claim that a network-side Agent is conscious. Core implements the identity, ownership, assignment, capability and event rules; device-side Agent execution and model integration are handled separately.

## 1. Principal and infrastructure model

Web4 v1 distinguishes three application principals from network infrastructure records:

| Record | Meaning |
|---|---|
| Person | Human principal linked to a network participant |
| Entity | Owned and controlled resource/organization identity |
| Agent | Independently keyed machine principal |
| Participant | Network enrollment and scope record |
| Node | Network infrastructure and P2P identity |

These records are related but not interchangeable. A participant is not itself an Agent; a node is not automatically a Person; a signer is a consensus role rather than an Entity type.

Person, Entity and Agent identifiers are domain-separated protocol identifiers. Display names and mutable public keys are not permanent identity keys.

## 2. Participant join and personal bootstrap

On a new Web4 network, the canonical participant-join path bootstraps a Person, one personal Entity owned/controlled by that Person, a Personal Agent and an initial assignment record. The Personal Agent starts in PENDING_KEY. It cannot act until the participant completes independent Agent-key enrollment with an Ed25519 proof-of-possession.

The bootstrap is represented in the join event and checked during replay. Legacy participant-join events without Web4 bootstrap data remain readable for backward compatibility. A participant's later migration to Web4 records is not the same operation as activating Web4 on an old network.

## 3. Entities and ownership

An Entity record carries its identifier, type, name, creator, owner, controller, optional parent, lifecycle status, deterministic metadata, timestamps and version. Supported Entity types are PERSONAL, ORGANIZATION, BUSINESS, DAO, PROJECT, GROUP, INSTITUTION and OTHER.

An Entity may have multiple assigned Agents. An Agent may serve more than one Entity only through distinct assignments. Each assignment is scoped to one Entity and can reference only capability grants issued for that Agent and Entity.

An Agent cannot own an Entity, control its own controller, self-assign or grant itself authority. A PENDING_KEY Agent may be recorded before key enrollment, but it does not resolve as an active actor and cannot execute Entity actions.

## 4. Agent key lifecycle

Agent registration creates the protocol record; registration by itself does not authorize the Agent to act. Key enrollment requires an independent Ed25519 public key and a proof-of-possession signed by the corresponding private key.

Key rotation requires a proof signed by the new key, increments the key version and records the old/new key history. Signer validation and replay verify the enrollment/rotation evidence. Agent revocation also invalidates active assignments. Keep an Agent's runtime keys separate from participant, node, Wallet and consensus signer keys.

Core stores and enforces Agent identity and authority. It does not host the model, execute arbitrary local tools or provide device memory. Those runtime responsibilities belong to [Evechain Bots](https://github.com/Evechain/bots).

## 5. Rights and capability grants

Web4 v1 defines four independent rights:

| Right | Meaning |
|---|---|
| READ | Read permitted data within the resource scope |
| WRITE | Modify permitted non-financial metadata/state |
| OWN | Manage ownership/lifecycle and delegate within the authority held |
| ACT | Invoke an explicitly permitted operation under its constraints |

Rights are not interchangeable. OWN does not imply ACT; ACT does not imply ownership. The current v1 resource-scope implementation supports exact ENTITY resources. Wildcards and arbitrary resource kinds are rejected.

A capability grant records issuer, subject, resource scope, rights, effect, constraints, creation/revocation data and optional parent/delegation information. Constraints can include not-before/expiry, permitted operation names, per-operation amount limits and delegation.

Authorization is deny-by-default. An explicit DENY overrides a matching ALLOW, including implicit owner/controller READ, WRITE and OWN. Ownership/controller status does not provide implicit ACT. A capability cannot be used outside its scope or after its effective expiry/revocation.

Delegation requires an active parent ALLOW grant that permits delegation. The child grant must preserve the parent's exact scope, use a subset of its rights and allowed operations, have a lower delegation depth, and cannot outlive or exceed the parent's amount constraint. Revoking or expiring a parent invalidates dependent descendants.

An Agent's effective authority is the intersection of its active assignment and applicable capability grants. An assignment does not create permissions by itself; it references the grants that can be exercised in that Entity context.

## 6. Signed operations and private reads

Web4 writes use the ordinary signed NetworkOperation path. The operation variants include Entity creation/metadata/action/ownership, Agent registration/enrollment/rotation/revocation, Agent assignment lifecycle, legacy participant migration and capability grant/revocation.

The API exposes a minimal public summary and dedicated signed-read routes for Entity and Person resources. Signed READ requests bind the network ID, actor public key, exact resource scope and timestamp under a Web4 read signature domain. Core resolves the principal and checks effective READ authority; public summary visibility does not grant access to private Entity or Person data.

## 7. Genesis and upgrade compatibility

Every newly provisioned network enables Web4 in its shared genesis. All nodes must load the same genesis commitment and reject contradictory local configuration.

The historical web4_enabled field remains for decoding and replaying networks created before Web4 became canonical. For those networks, a missing/false value is part of the original genesis context. The environment variable that declares the local Web4 setting is a consistency check, not a switch that activates or migrates a network.

This repository does not describe a certified in-place activation procedure for an old pre-Web4 Sandbox, Beta or Live network. Such a change would require a separately reviewed, quorum-authorized protocol migration, coordinated signer rollout, state/event replay compatibility, state-root reconciliation and rollback plan. MigrateLegacyParticipant applies to participant records after the relevant network protocol is active; it is not a network activation procedure.

## 8. SDKs, CLI and Explorer

The Rust, JavaScript, TypeScript, Python and Go SDKs expose Web4 operation and signed-read helpers. The eve CLI provides Web4 summary and typed JSON operation submission. The Explorer can display public registry data and request authorized detail through signed reads; it does not store a user's private keys.

A model, tool or local Agent runtime is an untrusted client of the network. Core authorizes the enrolled Agent key and the capability/assignment state, not the model's prompt, planning output or claimed identity.

## 9. Implementation map

| Concern | Source |
|---|---|
| Shared Person/Entity/Agent/capability types | crates/evechain-types/src/web4.rs |
| Operation variants | crates/evechain-types/src/operation.rs |
| Authorization and state rules | crates/evechain-core/src/web4.rs |
| Join/bootstrap and participant migration | crates/evechain-core/src/identity.rs |
| Signed read request validation | crates/evechain-api/src/routes/web4.rs and SDK crypto helpers |
| Route registration | crates/evechain-api/src/server.rs |
| Device-side execution | Separate Evechain Bots repository |

Tests covering enrollment, authority, delegation, replay and cross-language signing are the executable specifications for edge cases. When changing a rule, update the Rust tests, SDK parity vectors and this guide together.
