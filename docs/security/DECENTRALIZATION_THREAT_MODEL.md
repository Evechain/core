# Decentralisation and security threat model

**Status:** engineering baseline, not an independent security audit  
**Scope:** Core protocol, signer/peer network, RPC/Explorer, IPFS storage, scoped rewards, operator lifecycle

## 1. Security objective

Evechain should minimise trusted operators and trusted infrastructure, make every state transition independently verifiable, preserve user control of keys and data, and continue safely when individual providers fail or behave maliciously.

“Absolute decentralisation” and “unbreakable security” are not achievable engineering guarantees. The actual security claim must be bounded by explicit assumptions: the number and weight of Byzantine signers, the independence of operators and networks, the security of participant keys, the availability of enough peers, the behavior of storage providers, and the correctness of the software running on each node.

A distributed ledger is one layer of a network, not a substitute for secure applications, storage, governance, operations or infrastructure. NIST describes blockchains as distributed, cryptographically linked ledgers maintained under validation and consensus rules: https://csrc.nist.gov/pubs/ir/8202/final

## 2. Assets and trust boundaries

| Asset | Threats | Required protection |
|---|---|---|
| Genesis and signer membership | forged genesis, signer capture, key duplication, unilateral rotation | independently verified genesis commitment; quorum-approved membership changes; public signer/operator evidence |
| Consensus safety | equivocation, replay, conflicting proposals, stale or forged supports | domain-separated signatures, strict QC verification, durable anti-equivocation, bounded queues and replay tests |
| User keys and wallets | theft, phishing, weak backups, unauthorized delegation | local custody, encrypted key files, proof-of-possession, scoped rights, recovery and rotation procedures |
| Ledger and application state | malformed transitions, replay divergence, supply inflation, corrupt recovery | deterministic execution, state-root comparison, event replay, supply invariants, certified checkpoints |
| IPFS content | silent garbage collection, pin loss, false storage claims, public-data leakage | independent replica operators, explicit pin policy, encrypted private payloads, durable ownership and retention records |
| P2P network | Sybil peers, eclipse attacks, resource exhaustion, fake identities, network partitions | authenticated peer identity, application-level authorization, peer diversity, quotas, bounded messages and failover |
| RPC and Explorer | spoofed proxy headers, API abuse, BOLA, SSRF, oversized requests | strict authorization, trusted-proxy allowlists, bounded input, rate limiting and audit logs |
| Governance and upgrades | founder-controlled changes, mixed binary versions, rushed protocol activation | on-ledger approval, timelocks, published upgrade artifacts, reproducible builds and rollback/recovery plans |

## 3. Threats and controls

### 3.1 Signer capture, Sybil operators and founder dependence

The default weighted quorum is a supermajority, but a quorum number alone does not establish decentralisation. If several signer identities are controlled by one organisation, the effective failure domain is that organisation. Cloud accounts, regions, DNS, build pipelines, seed nodes, RPC providers and key custodians must also be diversified.

Required launch evidence:
- distinct legal/operational operators, not merely distinct signer IDs;
- separate signer keys, machines, accounts, network paths and administrative control;
- independent RPC and bootstrap providers that are not all hosted with one operator;
- a signed, reproducible Beta genesis and manifest that each operator verifies independently;
- a founder-exit exercise in which founder-controlled signer, seed, RPC, DNS and deployment services are withdrawn and the remaining network continues to finalise blocks;
- public evidence of signer weights, ownership, regions, infrastructure dependencies and upgrade approvals.

Core's decentralisation stage gates explicitly treat independent operation and founder-exit as acceptance evidence, not as something a checked-in template proves.

### 3.2 Consensus and governance

BFT safety depends on the protocol's fault assumptions and on the operational independence of the voting weight. Signatures must bind the full network, genesis, protocol, epoch, signer set, proposal, parent, pre-state, post-state and event commitments. Anti-equivocation data must be durably recorded before a signer releases a signature.

Outstanding protocol gate: the repository has a genesis-rooted verifier for historical signer transitions, but live on-ledger proposal, quorum certification, commit, epoch activation and protocol-upgrade workflow must be implemented and independently tested before signer rotation can be considered decentralised. Editing a manifest or local signer file is not governance.

Upgrade activation must be scheduled at a committed height/epoch, include a protocol compatibility policy, and reject mixed old/new signer execution. Beta and Live must have separate genesis identities and ceremonies.

### 3.3 P2P identity, discovery and network partitions

A transport-authenticated PeerID proves possession of a peer key; it does not prove that the peer is authorised to propose, sign, relay privileged operations or serve private application data. Application authorization must remain explicit and network/genesis-bound.

The network must not rely on a single bootstrap node or one DNS/RPC operator. Operators should test:
- eclipse/partition scenarios where one peer sees only attacker-controlled peers;
- Kademlia/bootstrap poisoning and forged peer metadata;
- relay overload, connection churn and reconnect storms;
- delayed, duplicate, reordered and replayed proposal/support messages;
- sync from several peers that disagree about height or state root;
- bounded memory, disk, CPU and message size under malicious traffic.

Peer-to-peer NAT traversal and relay services improve reachability but are not themselves proof of independent ownership or authority. See the libp2p networking and relay guidance: https://docs.libp2p.io/concepts/hole-punching/

### 3.4 IPFS availability, integrity and privacy

A CID is a content address: successful retrieval can verify that bytes match the address. A CID does not promise that anyone will keep those bytes available. IPFS pinning protects content from local garbage collection on the node that holds the pin; it does not guarantee replication, provider honesty or indefinite retention. See:
- https://docs.ipfs.tech/concepts/persistence/
- https://docs.ipfs.tech/how-to/pin-files/

Evechain's replicated Kubo adapter is an availability foundation, not a proof-of-storage protocol. A future storage market should require:
1. an on-ledger storage agreement that binds provider identity, CID/root, byte size, encoding profile, price, collateral, start and end epochs;
2. unpredictable challenges derived from public, consensus-bound randomness;
3. proof responses that demonstrate access to challenged data, with a construction resistant to simply fetching data after a challenge;
4. repeated time-window proofs, public verification and missed-deadline fault handling;
5. independent replication across providers and failure domains;
6. collateral/slashing rules, dispute windows and recoverable client data;
7. anti-Sybil and self-dealing controls, including ownership concentration and provider diversity;
8. a pin ownership/reference-count manager before garbage collection or unpin is automated.

Filecoin's specification illustrates the distinction: Proof-of-Spacetime is a collection of repeated proofs over time, and challenges target random data at intervals designed to make discard-and-refetch uneconomic. This is a design reference, not an instruction to copy Filecoin's parameters: https://spec.filecoin.io/systems/filecoin_mining/storage_mining/

IPFS content is public to anyone who can obtain its CID and retrieve the blocks. Encrypt confidential content before upload; keep keys and access grants outside the public content-addressed data plane.

### 3.5 Reward manipulation and economic attacks

The current transfer-drain policy redistributes value without minting supply and deterministically records allocations for replay. Its node-host recipient discovery scans eligible node records on each rewarded transfer, so the operation cost and event allocation list grow with the eligible node population. At larger scale, move to bounded epoch-based reward claims or indexed eligibility snapshots rather than making each transfer O(total nodes). Node heartbeat is a dual-key liveness signal, not proof of stored bytes or served requests.

Before paying for storage, bandwidth or availability, define measurable work and resistance to:
- wash transfers and circular activity that harvests rewards;
- multiple identities controlled by one operator;
- heartbeat farms that do not provide useful service;
- colluding replica operators;
- repeated challenge responses from cached or borrowed data;
- provider concentration and cartel pricing;
- reward event growth and high per-transaction computation as node counts increase.

Reward calculations, reserve rules, rounding and replay semantics are consensus-critical. Any change requires a policy version and coordinated protocol activation.

### 3.6 RPC and application security

OWASP API4 recommends limits on memory, CPU, payload sizes, collection sizes and request frequency, with endpoint-specific limits: https://api-security.owasp.org/editions/2023/en/0xa4-unrestricted-resource-consumption/

Apply:
- object-level authorization on every private resource read/write;
- per-participant, per-IP and per-operation quotas;
- allowlisted outbound hosts and DNS/IP validation for any server-side fetch;
- strict body, page-size, nesting, string and collection limits;
- timeouts and concurrency limits on Kubo, sync and RPC calls;
- separate public read access from privileged uploads and administrative methods;
- explicit trusted proxy CIDRs before honoring forwarded client IP headers;
- redacted logs, secret rotation and no credentials in URLs.

The in-process IP limiter is a local guard, not a network-wide quota. Every public RPC edge should also use infrastructure-level protections and, where possible, authenticated actor quotas.

### 3.7 Keys, software supply chain and recovery

Keys should be unique per participant/node/signer role, encrypted at rest, permission-restricted, rotatable and backed up by the owner. Production signing keys should not be held in the same account or process that builds and deploys public web services. Use reproducible build provenance, dependency review, pinned CI actions, signed release artifacts, SBOMs, vulnerability scans and independent code review.

Run disaster-recovery drills: restore from encrypted backups, replay event logs from genesis/checkpoint, verify state roots and certificates, rotate compromised keys, and resume without a founder-operated service.

## 4. Acceptance matrix

| Gate | Test evidence required before Beta/Live |
|---|---|
| Independent operators | Public operator and infrastructure independence evidence; no single administrative domain controls quorum |
| Consensus | Four-node and larger fault-injection tests, Byzantine/partition simulation, equivocation/restart recovery, state-root agreement |
| Governance | On-ledger signer rotation and upgrade vote; timelock; epoch rollover; founder cannot unilaterally change signer set |
| Networking | Peer diversity/eclipsing tests, hostile message fuzzing, quotas and failover under NAT/relay/seed outage |
| Storage | At least three independent storage operators for meaningful failure tolerance; continuous random challenge tests; retention and retrieval tests; verified recovery from a lost replica |
| Rewards | Wash-trade/self-dealing simulations, Sybil economics, deterministic replay and supply conservation under maximum network size |
| APIs | OWASP-style authorization, SSRF, rate-limit, proxy spoof, fuzzing and resource-exhaustion tests |
| Recovery | Rebuild from clean machine, independent genesis verification, checkpoint/event replay and key-rotation drill |
| Release | Independent cryptographic/protocol audit, SBOM, reproducible build attestation and published upgrade procedure |

## 5. Research references

- NIST, *Blockchain Technology Overview*, NIST IR 8202: https://csrc.nist.gov/pubs/ir/8202/final
- OWASP, *API4:2023 Unrestricted Resource Consumption*: https://api-security.owasp.org/editions/2023/en/0xa4-unrestricted-resource-consumption/
- IPFS, *Persistence*: https://docs.ipfs.tech/concepts/persistence/
- IPFS, *Pin files*: https://docs.ipfs.tech/how-to/pin-files/
- Filecoin Spec, *Proof-of-Spacetime*: https://spec.filecoin.io/systems/filecoin_mining/storage_mining/
- Filecoin Spec, *Proof-of-Storage*: https://spec.filecoin.io/algorithms/pos/
- libp2p, *Hole punching and relay*: https://docs.libp2p.io/concepts/hole-punching/

## 6. Release position

This threat model does not certify the software. It establishes the assurance work that must be demonstrated. A green CI run cannot establish operator independence, cryptographic proof-of-storage, governance legitimacy, or freedom from undiscovered bugs. Beta readiness requires code tests and real multi-operator acceptance evidence; Live requires a separate independent ceremony and review.
