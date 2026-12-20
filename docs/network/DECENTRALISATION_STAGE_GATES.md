# Evechain decentralisation stage gates

## What the code now provides

| Stage | Required capability | Code status | Acceptance evidence still required |
|---|---|---|---|
| 1. Shared Beta connection | One canonical Beta network identity and a real connection to it | Ceremony assembler, genesis verification, authenticated manifest bootstrap, and independent node deployment templates are present | Four real independently generated operator records, agreed permanent network ID, published genesis commitment, live peers and synced nodes |
| 2. Cryptographic network identity | Genesis-bound peer identity, manifest signatures, quorum and anti-twinning | Implemented in Core and manifest v2; quorum threshold is bound to genesis and checked by the node and clients | Successful Rust tests/CI and live handshake between independently hosted nodes |
| 3. Multi-provider discovery | Manifest discovery, provider allow-list, identity checks and state-root consistency across clients | Implemented in Explorer and Rust, JavaScript, TypeScript, Python and Go SDK source; discovery returns a verified pool | SDK tests, live endpoint probes, provider failover tests and full QC-history verification |
| 4. Independent infrastructure | Independent signer, seed and RPC roles with HTTPS endpoints | Per-operator signer and non-signing RPC provisioning, role-specific deployment Compose files, and Caddy HTTPS template are present; old shared multi-signer script is retired | Independent operators must deploy and publish real P2P, RPC and HTTPS endpoints; test synchronization and failure domains |
| 5. Collective governance | Quorum-approved signer rotation, membership transition commits, upgrade policy and replayable history | Branch implementation adds a RotateSignerSet operation committed by the outgoing set's ordinary proposal QC, new-key proof-of-possession, persisted transition certificate/event anchors, signer epoch rollover, and delayed on-ledger protocol-upgrade schedule/activation | Rust CI and adversarial replay tests; Beta multi-node rotation/upgrade exercises; independent signer confirmation that all nodes select the same next set and runtime version |
| 6. Founder-independent operation | Network continues without founder-controlled signer, seed, RPC, DNS or hosting services | Founder-exit acceptance harness is present | Deploy independent infrastructure, manually withdraw founder services, run test and retain signed evidence showing ledger advancement and matching roots |
| 7. Live production launch | Separate permanent Live identity and production ceremony | Not undertaken, as explicitly out of scope | Future, separate Live program with independent approval; no Live credentials or services are configured by this branch |

## Gate rules

Code readiness and operational acceptance are separate. A checked-in deployment template is not a public node; a generated test genesis is not the canonical shared Beta genesis; a green local lab does not prove independent control. Stages 1, 4 and 6 cannot pass until actual independent operators and their infrastructure participate.

Stage 5 now has an implementation path in the feature branch, but it is not an operational acceptance pass or merge-ready claim until CI and multi-node Beta tests verify the full lifecycle. Governance must be committed as an immutable event and approved by the active outgoing signer set. Operators must not simulate a rotation by editing a manifest or replacing a node's local signer list. Protocol activation additionally requires the runtime's exact release-manifest digest and target protocol version to match the previously committed schedule.

Stage 7 is intentionally excluded. The branch prepares Beta only and keeps Live production launch separate.

## Additional operational hardening gates

- API rate limiting must be applied at each independently operated RPC edge and should also account for authenticated participant identity; the in-process limiter is deliberately not a cross-replica global quota.
- Proxy identity is trusted only from explicitly allow-listed immediate peers. Operators must test spoofed `X-Forwarded-For` headers from direct clients and through each reverse-proxy path.
- Consensus support and proposal queues have bounded in-memory capacity and TTLs. Operators must exercise burst traffic, stale/orphan supports, round changes, node restarts and queue saturation in a multi-node test.
- IPFS garbage collection requires a pin-ownership/reference manager. A failed upload may leave a partial pin; operators must not attempt blind automatic unpin compensation.
- No node-storage reward is considered proof-of-storage until independent providers answer unpredictable challenges over committed CIDs and prove retention over a committed window. Heartbeat possession-of-key is only a liveness signal.


## Cryptographic storage audit gate

The feature branch adds CID-bound storage agreements, BLAKE3 Merkle chunk commitments, future-consensus-certificate-seeded sample challenges, node-key-signed responses, on-ledger proof receipts, and explicit challenge expiry. This is sampled-chunk audit evidence, not Filecoin-equivalent proof-of-replication or proof-of-spacetime. It does not yet establish continuous custody, independent physical failure domains, or proof-gated storage rewards. Before storage rewards or slashing depend on this evidence, run repeated challenge windows against independently operated nodes and test missing, late, malformed, replayed, and deliberately withheld responses.
