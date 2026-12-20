# IPFS storage

Evechain exposes Kubo-backed IPFS storage through the node API. Uploads are content-addressed and pinned on the configured Kubo replicas. The API returns both the CID and an ipfs:// URI; applications can retain that URI in Web4 entity metadata or application records.

This is an off-chain data plane. Evechain's ledger continues to decide identity, authorization, ownership and finality. Uploading a file does not itself create an on-chain ownership claim, a storage-reward claim or a proof receipt. The Kubo receipt now also includes a deterministic Evechain BLAKE3 Merkle commitment over 64 KiB chunks. To make it auditable, an enrolled participant must separately register a storage agreement as a signed network operation. Content uploaded to IPFS is public to anyone who knows its CID and can retrieve it; encrypt private files before upload and manage decryption keys outside IPFS.

## How it works

- The node API sends the same bytes to each configured Kubo RPC endpoint.
- Kubo imports use CIDv1, SHA-256, raw leaves and a fixed chunker configuration.
- The node verifies that successful replicas return the same CID and explicitly pins that CID.
- An upload succeeds only when the configured required replica count is met. If it is not met, the API reports failure but does not automatically unpin successful replicas. Kubo pins are node-global, so blind rollback could remove content that another application is relying on. A future ownership-aware pin manager must track references and retention before performing garbage collection.
- Reads try the configured replicas in order and enforce the same maximum object size.
- The Kubo RPC endpoints are never exposed by the Evechain API. Only the restricted Evechain upload endpoint is exposed.

A replica count is not proof that replicas are controlled by different operators. Deploy Kubo on separate hosts, regions and administrative domains to improve failure isolation. IPFS addressing alone does not guarantee persistence: nodes must remain online and keep content pinned.

## Configure Kubo

Run Kubo on every storage host. For a single-host setup, this container keeps the RPC interface bound to loopback while exposing the IPFS swarm ports:

```sh
docker volume create evechain-ipfs
docker run -d --name evechain-ipfs --restart unless-stopped \
  -v evechain-ipfs:/data/ipfs \
  -p 127.0.0.1:5001:5001 \
  -p 4001:4001 \
  -p 4001:4001/udp \
  ipfs/kubo:latest
```

Do not publish Kubo's RPC port (5001) to the public internet. It grants administrative control over the IPFS node. Keep it on loopback or a private service network. For a remote Kubo service, use HTTPS and a protected reverse proxy; do not use public plaintext HTTP.

Configure the Evechain node process:

```sh
export EVECHAIN_IPFS_API_URLS="http://127.0.0.1:5001"
export EVECHAIN_IPFS_UPLOAD_TOKEN="replace-with-a-long-random-secret"
export EVECHAIN_IPFS_MAX_UPLOAD_BYTES="33554432"
```

For BETA and LIVE, the default required replica count is two. Configure at least two Kubo endpoints on separate hosts:

```sh
export EVECHAIN_IPFS_API_URLS="https://ipfs-a.example.org,https://ipfs-b.example.org"
export EVECHAIN_IPFS_REQUIRED_REPLICAS="2"
export EVECHAIN_IPFS_API_USERNAME="service-user"
export EVECHAIN_IPFS_API_PASSWORD="service-password"
```

Use environment secrets or a secret manager for credentials. Do not commit upload tokens, Kubo credentials or RPC URLs containing credentials into source control. The API username and password must be set together.

The endpoint list accepts at most 16 comma-separated base URLs (scheme, host and optional port). Non-local endpoints must use HTTPS. Local HTTP endpoints such as http://127.0.0.1:5001 and private service DNS names such as http://ipfs:5001 are accepted. The Kubo RPC API itself should remain private.

## API

### Check storage readiness

GET /v1/storage/ipfs/status

Reports whether IPFS is configured, the configured/healthy replica counts, the required replica count and the upload size limit. The endpoint does not disclose provider URLs or credentials. It returns HTTP 503 when the configured replica pool is not ready.

### Upload

POST /v1/storage/ipfs

Headers:
- Authorization: Bearer (EVECHAIN_IPFS_UPLOAD_TOKEN)
- Content-Type: application/octet-stream

The request body is the raw file bytes. The API returns HTTP 201 with:

```json
{
  "cid": "bafy...",
  "uri": "ipfs://bafy...",
  "size": 1234,
  "pinned_replicas": 2,
  "configured_replicas": 2,
  "required_replicas": 2,
  "storage_commitment": {
    "cid": "bafy...",
    "content_size": 1234,
    "chunk_size": 65536,
    "chunk_count": 1,
    "merkle_root": "<64-hex-blake3-root>"
  }
}
```

### Retrieve

GET /v1/storage/ipfs/{cid}

Returns the bytes as application/octet-stream. Only CIDv1 base32 identifiers are accepted.


## On-ledger storage audits

After upload, construct a `StorageAgreement` using the returned `storage_commitment`, the enrolled participant's `owner_pubkey_hex`, the registered full node's `provider_pubkey_hex`, the provider node ID, the current next height and an expiry height. Submit it as `RegisterStorageAgreement` through the signed transaction API. The owner key authorizes the agreement; the node key signs future audit responses.

An authorized challenger submits `IssueStorageChallenge` with a unique nonce, current signer epoch, a designated future consensus height, up to 16 samples and a deadline within the agreement. Once that height is finalized, the provider derives the sample indices from that certificate ID, returns the sampled chunk bytes plus Merkle paths, and signs the canonical response with its node key. Submit this as `SubmitStorageProof`. A successful response stores a proof receipt in Evechain state. An unanswered challenge can be cleared only by `ExpireStorageChallenge` after its deadline.

The proof checks content commitment, sampled chunk inclusion, response signature, exact agreement/challenge and the committed future QC. It is not an independent public randomness beacon. Never pay storage rewards or claim continuous storage based on one sampled response alone. For storage operations, see the [protocol operation reference](../reference/OPERATIONS.md#storage-commitments-audits-and-network-governance).

## TypeScript SDK

The TypeScript SDK exposes getIpfsStorageStatus(), uploadIpfsContent(bytes, uploadToken) and getIpfsContent(cid). Call uploads from a trusted server-side environment. Do not place the upload token in a browser bundle or public application configuration.

## Limits and security boundaries

- The default maximum object size is 32 MiB; configure EVECHAIN_IPFS_MAX_UPLOAD_BYTES to change it (maximum 32 MiB).
- BETA/LIVE default to two required replicas. SANDBOX defaults to one. Configure EVECHAIN_IPFS_REQUIRED_REPLICAS explicitly when needed.
- The API does not expose Kubo's admin RPC interface.
- Core now has signed on-ledger storage agreements, future-consensus-certificate-seeded sampled-chunk Merkle challenges, node-key-signed responses, proof receipts and challenge-expiry events. This is cryptographic sampled-chunk evidence, not a full proof-of-replication or proof-of-spacetime, and does not prove continuous custody of every byte. The transfer-drain node-host allocation remains a liveness incentive; storage rewards are not yet conditional on these proofs.
- Failed replicated writes can leave successful pins behind. This is intentional until a persistent ownership/reference-count pin manager can distinguish Evechain-owned pins from pins shared by other local applications. Operators should monitor Kubo storage and avoid uncoordinated manual unpin operations.
