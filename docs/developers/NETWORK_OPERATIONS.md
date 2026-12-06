# Operate and build on Evechain

This guide covers the working network paths exposed by Core. Application developers normally install a published SDK and connect to an operator's RPC endpoint. They do not need to clone Core or download the ledger.

## 1. Connect an application

Obtain from the network operator:
- the HTTPS RPC endpoint;
- the exact network ID and supported protocol version;
- the required membership scopes and any signed scope authorizations;
- the operator's status/support channel.

Install the SDK for the language you use. Examples and exact package versions are in [SDK installation](../sdk/README.md). Persist the participant and node identities between runs as described in [Identity and key custody](IDENTITY_AND_KEY_CUSTODY.md).

The normal application sequence is:

1. Load the existing identity from the application's credential manager.
2. Call `connect()` and verify network ID, profile and protocol version.
3. Call `join(scopes)` when the participant is not already enrolled; the SDK fetches the challenge, signs it with both identity keys and submits it.
4. Read `participantStatus()` and verify the expected scope grants are active.
5. Query network state, submit signed operations/programs and check their final receipts.

The endpoint is an RPC service, not a wallet custodian. It should never receive the participant's private key.

## 2. Read network state

Use the SDK's read methods or the HTTP routes in [HTTP API](../reference/HTTP_API.md). Core exposes network/node status, participants and scopes, Spaces, Regions, Wallets, Tokens, contracts, loans, DeEco economies, Web4 summaries, ledger events/proofs, consensus status and reconstruction checks.

Ledger events are paginated. Start with `getLedgerEvents(100, 0)` (or the equivalent language method), then continue from the response's `next_offset` while `has_more` is true. Do not assume one response contains the full event history.

For private Entity and Person reads, generate the signed Web4 read request for the exact resource scope. Core checks the actor identity and active READ capability. A public summary is not authorization to read private Entity data.

## 3. Submit a network operation

All ledger mutations are committed protocol operations. The higher-level SDK methods sign requests and reserve a durable nonce. Common helpers include creating Spaces and Regions, managing Entities and Agents, assigning Agents, granting/revoking capabilities, creating/executing contracts, creating/executing loans and updating wallet receive policy.

For any operation without a convenience wrapper, use the SDK's generic `submitOperation` / `submit_operation` / `SubmitOperation` method with the typed `NetworkOperation` payload. The definitive operation names and payload fields are in `crates/evechain-types/src/operation.rs`. Do not invent fields or send unsigned JSON to the transaction endpoint.

A committed receipt should carry a quorum certificate, final state root and committed event identifiers. A request accepted by the HTTP server is not finality. Check the returned lifecycle status; then verify ledger proofs or replay when the application needs independent evidence.

## 4. Execute Evebook programs

Use `submitProgram` for in-memory source and `submitVxFile` for local `.vx` / `.vdx` files in runtimes that support filesystem access. The SDK discovers permitted imported modules below the source directory and commits their hashes. Browser SDKs do not read local files; compile/submit source and module contents supplied by the application instead.

A program submission is signed and subject to the same proposer, authorization and BFT finality rules as a normal transaction. Inspect the program status and receipt after submission. Use `compileSource` for preflight compilation; a successful compile does not itself commit or execute the program.

## 5. WebSocket event stream

Subscribe to `/v1/ws` through the same operator-provided RPC hostname. For an HTTPS endpoint, the transport must be WSS with certificate verification enabled. The JavaScript/TypeScript SDKs return a WebSocket object; Python returns a reader thread and supports an error callback; Go provides `SubscribeEventsContext`; Rust returns an async channel receiver. Treat WebSocket events as notifications. Re-query authoritative state and verify the receipt/certificate before taking irreversible application actions.

## 6. Operate a node

A node operator needs the shared genesis, network ID/profile/protocol version, bootstrap peer multiaddresses, the approved node enrollment process and the allowed API/P2P addresses. Generate a unique node identity on that host and protect its passphrase. Do not request another operator's private node key.

The node binary supports full, bootstrap-seed, light-participant and authorized signer roles. A bootstrap seed assists discovery but does not host a libp2p relay server. Running a node does not make it a signer. A signer needs a corresponding authorized key and network governance approval.

Start from the examples in `config/` and the [node configuration guide](../operations/NODE_CONFIGURATION.md). P2P uses the configured multiaddresses; public NAT/firewall mappings must match the advertised addresses. For BETA/LIVE, peer dialing rejects private/local addresses unless the explicit local-P2P override is set. The compiled discovery modes are `bootstrap`, `kademlia`, `hybrid` and `none`; mDNS discovery and hosting a relay server are not implemented by this release and are rejected by configuration validation.

## 7. Deploy a network

New-network provisioning is a coordinated operator task, not an SDK action. The current supplied deployment scripts/manifests provision exactly four signers. A LIVE genesis requires at least four active signers with distinct node identities and an explicit validated consensus policy. It also needs an explicit drain policy, public RPC/P2P DNS, TLS, protected signer custody, independent failure domains, storage/backup plans and monitoring.

Use `scripts/prepare-network-deployment.sh`, `scripts/live-preflight.sh` and the deployment manifests as a coordinated set. Do not create a different genesis for each node. Every node joining an existing network must use the same genesis commitment and compatible protocol version.

The public RPC gateway can load-balance across forwarding-capable nodes. A node forwards signed write requests to the scheduled proposer over P2P and returns the proposer result; applications should not pin themselves to a signer endpoint. All participating signers/RPC nodes must advertise the `api-forward-v1` capability. A peer that does not advertise it is not eligible for the forwarding route.

## 8. Recover and monitor

Use `/healthz` for liveness, `/readyz` for readiness, `/metrics` for Prometheus metrics, and `/v1/network/status` / `/v1/consensus/status` for network and consensus state. Readiness does not replace consensus health checks.

Back up the node's durable storage and genesis together using the documented backup procedure. Test restoration into an isolated environment before relying on it. Startup replays the certified commit WAL and verifies history; never manually edit WAL files or copy a live data directory while it is being written. See [recovery](../operations/NODE_RECOVERY.md), [monitoring](../operations/NODE_MONITORING.md), and [live deployment](../operations/LIVE_DEPLOYMENT.md).

## 9. Agent applications

Use [Evechain/bots](https://github.com/Evechain/bots) for Agent execution, model adapters, local encrypted memory and host/device tools. Core remains authoritative for network Person/Entity/Agent records, assignments, capabilities, signed operations and finality. The Bots runtime does not bypass Core authorization. Model output is untrusted input and does not constitute network authority.
