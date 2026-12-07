# Network identity discovery for SDK developers

`NetworkManifest` v2 makes the network identity the stable connection target. A manifest URL is only a distribution mirror; it is **not** a trust root. A client must pin the established network identity out of band (or obtain those pins from an independently authenticated release/installation record), then verify the manifest and providers against that identity.

## Trust inputs

Every SDK discovery options object requires:

- Profile (`BETA`), permanent network ID, genesis commitment and protocol version.
- Genesis signer records including signer IDs, public keys, weights and active status.
- Signer epoch, signer-set hash and the exact genesis `quorum_threshold_bps`.
- Manifest sequence and predecessor hash for updates.
- One or more manifest mirror URLs and the explicit RPC hostname allow-list.

The SDK verifies canonical JSON and the `evechain/network-manifest/v2` Ed25519 quorum signatures. It rejects stale or conflicting manifest mirrors, duplicate signers/providers, unapproved hosts, mismatched network identity, unhealthy nodes, and common-height state-root disagreement. It requires at least two distinct RPC operators and two bootstrap peer addresses. Network provider URLs are read from the signed manifest, not from a permanently fixed RPC URL.

## Connection methods

Go:
```go
network, err := evechainsdk.DiscoverNetwork(ctx, options)
client, network, err := evechainsdk.NewClientFromDiscovery(ctx, options, identity)
```

Python:
```python
client, network = EvechainClient.from_discovery(identity, options)
```

JavaScript:
```js
const { client, network } = await EvechainClient.fromDiscovery(identity, options);
```

TypeScript:
```ts
const { client, network } = await EvechainClient.fromDiscovery(identity, options);
```

Rust:
```rust
let (client, network) = EvechainClient::from_discovery(identity, &options).await?;
```

The exact options type is `NetworkDiscoveryOptions` in each SDK. The returned `network.providers` list contains every provider that passed live checks; `network.base_url` is the currently highest-height provider among those checks. This SDK-level return value is a verified provider pool, not an automatic per-request failover router. The Explorer server independently rotates verified providers and retries read requests. Writes are never automatically retried after an ambiguous response.

## Runtime security notes

All discovery and RPC origins must be public HTTPS URLs; redirects are disabled. Hostnames must be explicitly allow-listed by the caller. Do not accept an untrusted RPC allow-list or trust a manifest just because it is served from an official-looking domain. DNS resolution/pinning and DNS-rebinding protection remain the responsibility of the HTTP runtime/egress policy and must be completed before deploying SDK discovery in hostile multi-tenant environments. The current SDK-level hostname check is not a substitute for network-level DNS/IP enforcement.

## Manifest updates

Sequence 1 has no predecessor. Every later manifest must pin the hash of the previous approved manifest. Update the trusted sequence and predecessor only after independently reviewing the new manifest and signer approvals. A new signer set or signer epoch must be established from the on-ledger transition history, not copied from an arbitrary RPC's current status.

## Finality

Successful discovery establishes that the manifest matches the pinned network identity and that the providers report consistent health and state roots. It does not yet independently prove every ledger commit's quorum-certificate history. The Explorer therefore continues to surface `finality_verified: false` until full QC-history verification is implemented.
