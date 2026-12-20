# Architecture

Evechain Core is the reference implementation of the Evechain Web4 protocol. The Rust protocol crates define the canonical data model and accepted state transitions; the node coordinates peers, signers and durable state; the API, SDKs, CLI and Explorer expose network functionality to applications and operators.

This document describes the implementation in this repository. It is not a proposal for future components and does not imply that every configured network is deployed or independently operated.

## The commit path

A write moves through several distinct trust boundaries:

1. **Client construction.** An SDK, CLI or application creates a typed operation or a signed Evebook program submission. It binds the request to a network ID, actor public key, unique request ID and actor nonce.
2. **API admission.** The node's HTTP API parses the request, verifies its signature envelope and forwards the command to the node runtime. The API is an interface, not the authority that commits state.
3. **Proposal staging.** The node/runtime arranges execution through the current proposal path. The core applies the operation against a staged copy of the pre-state and derives candidate events and a post-state root.
4. **Independent signer checks.** Signers check the proposal's network, genesis, protocol version, epoch, signer-set and consensus-parameter commitments, proposer eligibility, parent commitment and pre-state root. For source programs, each signer independently recompiles the submitted source and module bundle, re-executes it and checks the resulting event commitments and post-state root.
5. **Quorum and finality.** The consensus layer verifies signed supports from active members and accumulates their configured weights. A quorum certificate is created only when the proposal has the required approving weight. The certificate is checked against the active membership and the proposal's committed context.
6. **Durable commit and publication.** The storage layer writes the event and consensus history and the associated commit metadata/checkpoint. The node then exposes the committed result through transaction/program status and event delivery.

This is a responsibility map, not a promise that every handler follows a single synchronous call stack. Exact ordering, retry behavior and error handling are implemented in the node runtime, engine, consensus gate and storage code.

## Crate boundaries

| Crate / area | What it owns |
|---|---|
| evechain-types | Shared identifiers, canonical encoding, Ed25519 helpers, protocol operations, state/event/consensus types, Web4 and DeEco models |
| evechain-core | Genesis and ledger state, authorization, semantic validation, state transitions, Evebook program execution, events, proofs, replay and reconstruction |
| evechain-consensus | Signer membership and epochs, proposer eligibility, proposal/support checks, equivocation detection, round changes and quorum certificates |
| evechain-storage | Persistent metadata, event WAL, consensus commit WAL, certified checkpoints, indexes, commit markers and recovery |
| evechain-ipfs | Kubo-backed off-chain content storage, CIDv1 addressing, replicated pinning and bounded retrieval |
| evechain-node | Node identity, P2P transport/discovery, peer registry, bootstrap, replication, signer coordination, metrics, health and lifecycle |
| evechain-api | Axum HTTP/WebSocket server, route handlers, signed-request extraction, CORS, TLS, request-size and rate-limit middleware |
| evechain-cli | The eve command-line application for local identity, connection, onboarding, language, submission, ledger and Web4 operations |
| evechain-sdk | Async Rust API client, protected client keys, signing, nonce reservation and stream consumption |

The root package (src/) remains a compatibility/native-facing Rust library with FFI and optional Python exposure. It is not the module path to use when reasoning about the newer split protocol engine: the current protocol boundaries are the crates listed above. The separately vendored evebook-language package is built from vendor/evebook; it is a compiler dependency, not another ledger engine.

## Data model

### Network hierarchy and value

The core state contains Spaces, Regions, Wallets and Tokens, together with participant/node membership and additional protocol entities such as contracts, loans and DeEco economies. A wallet's Token balance is represented by the fixed three-component `TokenVector`:

```text
[token, auth_ratio_au, energy]
```

Only the token component moves during an ordinary wallet-to-wallet transfer. `auth_ratio_au` and `energy` remain attached to their respective wallet balances and are changed only through their dedicated protocol paths. Transfer validation checks that neither non-transferable component changes as a side effect of moving token value. Token supply conservation is checked independently.

This fixed TokenVector is distinct from the extensible `ResourceVector` model. A ResourceVector is a sparse map from resource-dimension IDs to integer amounts; its associated dimension metadata describes types such as currency, compute, energy, reputation, access and custom resources. The generic resource types and state registries are present in this branch, but their actions are not yet wired into the authoritative Core transition pipeline. Do not infer executable resource issuance, resource transfer or stake behavior from the presence of those schemas.

`AuthRatioProfile.score_bps` is also distinct from the TokenVector's `auth_ratio_au` component. The former is a deterministic, history-derived score used by lending and fee policy; it is not a transferable vector coordinate.

Transfers also depend on the relative hierarchy of sender and recipient. The network's drain policy defines four transfer scopes: same wallet, different wallets in one Region, different Regions in one Space, and different Spaces. Each scope must be explicitly configured in genesis. An unconfigured rate is a validation failure.

### Web4 principals and authority

Web4 distinguishes a Person, Entity or Agent principal from the network's Participant and Node records. Participants are enrolled into network scopes; Nodes provide infrastructure; Persons, Entities and Agents participate in application-level identity and authority.

A Person is linked to a participant and receives a personal Entity and a personal Agent record during the canonical join bootstrap. That Agent begins in PENDING_KEY and cannot act until an independent Agent public key is enrolled with proof-of-possession. Entities track creator, owner, controller, parent and lifecycle metadata. An Agent may be assigned to an Entity under a versioned assignment; it does not become its owner.

Capabilities are scoped to exact Entity resources in Web4 v1 and separate READ, WRITE, OWN and ACT rights. Grants can ALLOW or DENY and can impose operation, time, amount and delegation constraints. Explicit DENY takes precedence; OWN does not automatically confer ACT.

The network-side model is in crates/evechain-types/src/web4.rs and the authoritative rules are in crates/evechain-core/src/web4.rs. Device-side Agent execution and model integration live in the separate [Evechain Bots repository](https://github.com/Evechain/bots).

## Consensus model

Consensus is weighted, signature-based BFT with explicit network and signer context. A proposal binds at least the network ID, genesis commitment, protocol version, height, round, epoch, signer-set hash, consensus-parameter hash, parent commitment, pre/post state roots, operation scope and ordered events. Signers verify the proposal and its state transition before publishing support.

The default quorum threshold is 6,667 basis points (66.67%) of active signer weight. The threshold is committed through the network consensus parameters and cannot be treated as a local node preference. The implementation also tracks signer epochs, round changes and equivocation evidence. A round-change support is not interchangeable with an approval for the proposal itself.

Live genesis validation requires at least four active signers, unique node identities and a weight distribution in which no one active signer holds more than one third of total active weight. The current provisioning script and supplied deployment manifests are narrower: they are built for exactly four initial signers. Operational independence still has to be provided by network operators.

## Economic state and execution

### Lending and AuthRatio

The loan engine derives an `AuthRatioProfile` for a wallet/token pair from committed ledger history and loan records. The profile includes a 90-day activity and transfer-flow window, distinct operation types, independent wallet counterparties, repayment evidence and defaults. It exposes both a score and an evidence-confidence value in basis points.

Borrowing power is calculated from the token balance available after reserved collateral, one quarter of qualifying incoming 90-day flow, the AuthRatio score and evidence confidence. Existing unsecured exposure for active or newly created loans is deducted from the resulting limit. A loan's collateral offsets its secured portion; it is not treated as additional free liquidity.

When a normal `TransferToken` operation credits a wallet that has active loans in the same token, the transition captures 10% of the net received amount and applies it to eligible loans in maturity order through the ordinary repayment settlement path. This is transfer-triggered repayment, not a general interception of every kind of wallet credit.

The AuthRatio fee policy discounts the sender's configured transfer drain by a score-and-confidence-weighted amount, capped at 5,000 basis points. The remaining fee is allocated under the versioned resource-reward policy to eligible node hosts and resource creators, with absent allocations and rounding remainder retained by the network reserve. These are transfer-fee allocations; they are not the proposed staking reward streams.

### DeEco accounting

DeEco is a separate on-ledger economic-accounting model. A DeEco economy is anchored to a Space, base token, treasury and reserve wallets, and contains policy parameters, CPI/PPI baskets, submitted price observations, production records, trades and market state. Core derives macro reports from these ledger records. The reports are deterministic calculations over submitted inputs, not independent attestations that an external economic event occurred.

### Cross-network token transport

The transport types bind a movement intent to source and destination network IDs, genesis commitments, token/wallet mappings, amount, nonce and expiry. A transport certificate contains an origin commit certificate and a destination commit certificate. The destination acceptance digest includes the origin certificate ID, and the consensus verifier checks each certificate against that network's own signer set and verification context.

The node currently defines P2P gossip envelopes for transport intents and certificates. This is verification and message scaffolding, not a complete bridge workflow. Source escrow operations, destination mint/accept operations, trusted remote-network configuration, durable replay reducers, supply-conservation proofs and end-to-end coordination remain outstanding. There is no public transport endpoint or accepted transport operation in this branch.

### Resource, staking and insurance models

The type layer defines generalized resource dimensions, stake risk classes, stake positions, reward sources, projection positions, insurance pools and loan-obligation tags. `NetworkLedgerState` also has corresponding registries. These are groundwork for the wider DeEco model; their presence does not mean the Core transition engine currently supports the associated issuance, staking, projection, insurance or cross-wallet obligation workflows. The implementation status is tracked in the [economic model guide](docs/economy/README.md).

## Content storage

The evechain-ipfs crate is an off-chain data plane backed by Kubo RPC. It does not replace the authoritative ledger, consensus or the node's durable event WAL. Uploads return CIDv1 content identifiers and are pinned on the configured Kubo replicas. BETA/LIVE default to requiring at least two configured replicas; operators must deploy those replicas across independent hosts and administrative domains to reduce correlated failure. Replica count alone does not prove operator independence or future retention.

Kubo's administrative RPC interface must remain private. Evechain exposes only bounded content upload/retrieval routes; writes require a separately configured upload token. Applications can anchor returned ipfs:// references in existing Web4 metadata or application records. A Kubo pin is not a trustless proof-of-storage and does not itself create an on-chain reward entitlement.

## Event history and recovery

A LedgerEvent binds its sequence and parent hashes, network/entity/operation metadata, actor key, logical clock, timestamp, payload hash, before/after hashes and event hash. Canonical serialization and BLAKE3 are used to derive and verify the commitments.

Committed writes are represented in both event and consensus history. The storage implementation uses an event WAL, a consensus-commit WAL, pending/committed transaction markers and certified checkpoints. Recovery verifies genesis and consensus context, checks the event chain and exact event/commit alignment, verifies certificates, and replays committed proposals to reconstruct state. A trailing incomplete final WAL write can be quarantined under the narrowly defined recovery rule; corruption in a committed prefix is not silently repaired.

Do not edit WAL files or replace a node's genesis as a routine repair procedure. Follow the [recovery guide](docs/operations/NODE_RECOVERY.md).

## Interfaces and non-authoritative components

- **HTTP/WebSocket API:** the API embedded in evechain-node is the network-facing API. The standalone evechain-api executable has no attached consensus backend; it must not be presented as a full network RPC.
- **SDKs:** Rust, JavaScript, TypeScript, Python and Go clients handle transport, canonical request construction and signing. They do not bypass node validation, membership or consensus.
- **CLI:** eve is an API client and local language/identity utility. evechain-node is the separate infrastructure executable.
- **Explorer:** the Next.js application presents network and ledger information through APIs. It is not a validator and does not own authoritative state.
- **Native bindings:** the bindings/ area and root compatibility crate expose integration surfaces; they do not replace the split protocol crates.
- **Bots:** the separate project runs device-side Agents and connects their actions to Core through the network API. Model output remains untrusted input.

## Version and change boundaries

The current protocol version is vector-network/2.1.0; proposal version 2 requires the submitter-authenticated source-program bundle and nonce binding. Evebook identifies its current language/compiler compatibility as v-langx/1.2.0 and vectorspace-compiler/1.2.0. A mixed-version signer quorum is not a safe upgrade strategy. Any change to canonical encoding, operation schemas, consensus commitments, genesis fields, execution semantics or recovery formats requires a compatibility review and coordinated network-upgrade plan.

For contributor workflows and required CI, see [CONTRIBUTING.md](CONTRIBUTING.md) and [the engineering references](docs/engineering/README.md).
