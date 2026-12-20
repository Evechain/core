# IPFS storage and scoped resource rewards

## Decentralized IPFS storage

Evechain's existing `evechain-ipfs` workspace crate integrates with real IPFS
Kubo RPC endpoints. It uploads the same bytes to configured replicas, uses
CIDv1/SHA-256 with a deterministic chunking profile, checks that replicas
return the same CID, explicitly pins that CID on each successful replica, and
requires the configured replica threshold before returning an upload receipt.
Reads can retrieve content from a configured replica. The receipt exposes the
CID, `ipfs://` URI, byte size and successful/configured/required replica
counts.

This is not a local-only fake storage adapter. For Beta/Live the default
required replica count is two; Sandbox defaults to one. For meaningful
decentralization, configure replicas on separate machines, regions and
administrative domains. A replica count alone cannot prove that operators are
independent. The feature branch adds on-ledger storage agreements and sampled
chunk Merkle audit receipts. These are committed in Evechain state and event
history, but do not constitute full proof-of-replication/proof-of-spacetime or
continuous-custody proof. Kubo pins are node-global; a failed replicated
write can therefore leave a successful pin behind. This version
deliberately does not issue compensating `pin/rm` calls, because removing a CID
could also remove content another application has pinned on the same Kubo
node. A future pin manager must track durable ownership/reference counts before
garbage collection or unpin is automated.

### Kubo configuration

Configure up to 16 private Kubo RPC origins on each Evechain API node:

```sh
EVECHAIN_IPFS_API_URLS="http://127.0.0.1:5001,http://10.0.0.12:5001"
EVECHAIN_IPFS_REQUIRED_REPLICAS=2
EVECHAIN_IPFS_MAX_UPLOAD_BYTES=33554432
EVECHAIN_IPFS_TIMEOUT_SECONDS=30
EVECHAIN_IPFS_UPLOAD_TOKEN="<at-least-32-character-random-secret>"
```

For authenticated Kubo endpoints set both `EVECHAIN_IPFS_API_USERNAME` and
`EVECHAIN_IPFS_API_PASSWORD`. Remote Kubo endpoints must use HTTPS; plain HTTP
is permitted only for localhost/private-network endpoints. Never expose the
Kubo RPC port (5001) to the public Internet. The Evechain API authenticates
uploads with `EVECHAIN_IPFS_UPLOAD_TOKEN` and does not expose Kubo credentials.

### Evechain API

- `GET /v1/storage/ipfs/status` reports whether the pool is ready and the
  configured, healthy and required replica counts.
- `POST /v1/storage/ipfs` accepts raw bytes with
  `Content-Type: application/octet-stream` and
  `Authorization: Bearer <EVECHAIN_IPFS_UPLOAD_TOKEN>`.
- `GET /v1/storage/ipfs/{cid}` retrieves content by CIDv1.

The maximum upload and retrieval size is controlled by
`EVECHAIN_IPFS_MAX_UPLOAD_BYTES` (32 MiB default). A successful upload means
the configured number of Kubo replicas returned the same CID and pinned it.
It does not by itself prove long-term retention; operators must keep the
replicas online and content pinned. See
`docs/developers/IPFS_STORAGE.md` for the Kubo deployment guide and detailed
API behavior.

## On-ledger cryptographic storage audits

The Kubo upload receipt now includes a deterministic storage commitment:
CIDv1, content size, 64 KiB chunk size, chunk count and a domain-separated
BLAKE3 Merkle root. The participant registers that exact commitment with
`RegisterStorageAgreement`. The agreement binds an enrolled participant
owner key separately from the full node's provider identity key.

A challenger issues `IssueStorageChallenge` with a nonce, current signer
epoch, future finalized consensus height, sample count and deadline. After the
future height is finalized, sample indices derive from its certificate ID,
the challenge ID and nonce. The provider returns the sampled chunks and Merkle
paths in `SubmitStorageProof`, signed and submitted by the registered node
identity key. Core checks the provider remains healthy and enrolled, validates
the committed QC, paths, response signature and deadline, then records a proof
receipt in state and event history. An unanswered audit can be cleared only
through `ExpireStorageChallenge` after the deadline.

This is sampled-chunk Merkle evidence, not proof-of-replication,
proof-of-spacetime or proof that every byte was continuously available. The
future QC is a consensus-committed sampling input, not an independent public
randomness beacon. The existing node-host transfer-drain reward is still a
liveness incentive and is not paid as a consequence of storage proof receipts.


## Scoped drain rewards

The transfer drain is now treated as a resource distribution, not a burn.
The fee is removed from the sender's transfer amount and deterministically
credited to eligible wallets using the same token's transferable `token`
dimension. No new token supply is minted. Every transfer event records the
policy version, gross drain, burned amount (zero for this policy), rewarded
amount, and exact beneficiary allocations. Supply verification reconciles the
historical burn format and the new reward format.

Policy v1 splits a drain as follows:

| Recipient class | Share |
|---|---:|
| Active node hosts | 20% |
| Token creator | 15% |
| Source/destination wallet creators | 25% |
| Relevant region creators | 25% |
| Relevant space creators | 5% |
| Network reserve | 10% |

A missing, inactive, expired, or out-of-scope creator allocation is redirected
to the network reserve. Integer division is deterministic; all rounding dust
is retained by the reserve. A node host must be an active enrolled participant,
must have an active scope matching the transfer's Region, Space, or Network
scope, must have a non-light node within 64 committed blocks, and must have
submitted a fresh dual-signed heartbeat within five minutes. Payouts go only to
a non-ghost wallet owned by that participant inside the same economic scope.

### Node heartbeat signing

Each heartbeat is submitted as a normal signed `NodeHeartbeat` network
operation. The operation envelope is signed by the participant key. The
`node_signature` is a second Ed25519 signature from the registered node key
over canonical JSON with these fields:

```json
{
  "domain": "evechain/node-heartbeat/v1",
  "network_id": "<network id>",
  "protocol_version": "<protocol version>",
  "node_id": "<registered node id>",
  "sync_height": 123,
  "timestamp_ms": 1700000000000
}
```

The timestamp must increase beyond the last accepted heartbeat, and the
reported height cannot exceed the committed network height. Heartbeats do not
grant participation scopes or signer authority.

Only the transferable token component is paid by the transfer drain. The
`auth_ratio_au` and `energy` dimensions remain non-transferable and retain
their existing authorization rules; they are not minted or moved as a side
effect of token transfers.

## Activation and compatibility

This is protocol `vector-network/2.1.0`, a consensus-affecting upgrade. All
four Beta signers must run the same 2.1.0 binary and load the exact same
2.1.0 genesis before reconnecting. The checked-in Beta genesis example retains
the current four signer identities and public keys, but its protocol field
changes the genesis commitment. Recompute and verify that commitment, then
distribute one identical genesis file to every signer. A 2.0.0 genesis is
rejected by a 2.1.0 node.

This is a pre-launch Beta genesis upgrade, not an in-place migration for a
network that already has committed history. Do not replace the genesis of an
active network or mix 2.0.0 and 2.1.0 binaries. An already-running network
needs a separately specified and approved state-migration/fork procedure.
Historical 2.0.0 transfer events remain interpretable as burns by the 2.1.0
replay and supply-accounting code once a valid migration supplies that history.
## Reward evidence boundary

A v1 node heartbeat proves possession of the enrolled participant and node keys
and freshness of a reported sync height. It does not independently prove that
the node served data, maintained peer availability, or stored a particular
CID for a period of time. Node-host drain rewards in this first implementation
are therefore a modest liveness incentive, not a full proof-of-storage or
proof-of-service market. IPFS pinning itself does not yet create a ledger reward
claim. A later storage-reward protocol should require independent replica
attestations, challenge/response proofs, retention windows and anti-sybil
limits before paying for stored bytes.

Because transfer drains now change from burning to redistribution, this is a
consensus-affecting protocol change. All signers must coordinate activation on
one agreed protocol upgrade boundary; do not run mixed old/new binaries on the
same active network height.
