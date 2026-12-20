# Node configuration

Node configuration is defined by `NodeConfig` in `crates/evechain-node/src/config.rs`. Start from the checked-in examples and validate them against the release that will run:

- `config/node.example.toml` — baseline node settings.
- `config/network.example.toml` — public network settings.
- `config/bootstrap.example.toml` — bootstrap node settings.
- `config/drain-policy.template.json` — policy schema/template; values must be explicitly chosen for a network.

The parser uses strict TOML deserialization and rejects unknown fields. This guide describes supported settings and intentional limits; it is not a substitute for validating the actual file.

## Supported configuration fields

| TOML field | Purpose |
|---|---|
| `network_id`, `network_name` | Stable network identifier and display name |
| `profile` | `SANDBOX`, `BETA` or `LIVE` |
| `protocol_version` | Must match the binary and shared genesis |
| `node_name`, `node_kind` | Local node identity/name and role |
| `enable_p2p`, `enable_public_api`, `enable_signer` | Runtime service and signer switches |
| `p2p_listen_addresses` | Local libp2p listen multiaddresses |
| `advertised_addresses` | External multiaddresses registered with the libp2p swarm |
| `bootstrap_peers` | Initial peers to dial |
| `discovery_mode` | `hybrid`, `kademlia`, `bootstrap` or `none` |
| `public_api_bind` | HTTP API socket bind address |
| `public_api_url` | Public URL reported in network information |
| `storage_path` | Durable node database directory |
| `node_identity_path` | Encrypted node identity/transport key file |
| `signer_key_path`, `signer_id` | Authorized consensus signer material and signer ID |
| `genesis_signers`, `genesis_file` | Genesis signer set or the shared genesis file |
| `quorum_threshold_bps` | Must match genesis consensus parameters |
| `allow_bootstrap_atlas`, `web4_enabled` | Must agree with the authoritative genesis |
| `key_passphrase_env`, `key_passphrase_file` | How the encrypted identity passphrase is supplied |
| `allow_plaintext_key_fallback` | Legacy key fallback; forbidden in LIVE |
| `allow_local_p2p` | Explicit opt-in to private/local P2P targets in non-sandbox profiles |
| `drain_policy` | Local declaration that must match the genesis policy |
| `EVECHAIN_IPFS_API_URLS` | Comma-separated Kubo RPC origins; private HTTP or remote HTTPS |
| `EVECHAIN_IPFS_REQUIRED_REPLICAS` | Minimum matching Kubo replicas required for upload |
| `EVECHAIN_IPFS_MAX_UPLOAD_BYTES` | Maximum upload/retrieval bytes per object |
| `EVECHAIN_IPFS_TIMEOUT_SECONDS` | Kubo RPC request timeout |
| `EVECHAIN_IPFS_UPLOAD_TOKEN` | At least 32 characters; required to authorize API uploads |
| `EVECHAIN_IPFS_API_USERNAME` / `EVECHAIN_IPFS_API_PASSWORD` | Optional Kubo HTTP basic authentication pair |
| `tls` | API TLS settings or explicit reverse-proxy termination declaration |

The environment override names are implemented by `NodeConfig::apply_env_overrides` in `crates/evechain-node/src/config.rs`. Common names are `EVECHAIN_ID`, `EVECHAIN_NAME`, `EVECHAIN_PROFILE`, `EVECHAIN_PROTOCOL_VERSION`, `EVECHAIN_GENESIS_FILE`, `EVECHAIN_STORAGE_PATH`, `EVECHAIN_NODE_IDENTITY`, `EVECHAIN_SIGNER_KEY_PATH`, `EVECHAIN_SIGNER_ID`, `EVECHAIN_P2P_LISTEN_ADDRS`, `EVECHAIN_ADVERTISED_ADDRS`, `EVECHAIN_BOOTSTRAP_PEERS`, `EVECHAIN_DISCOVERY_MODE`, `EVECHAIN_API_LISTEN_ADDR`, `EVECHAIN_PUBLIC_API`, `EVECHAIN_ENABLE_PUBLIC_API`, `EVECHAIN_ENABLE_P2P`, `EVECHAIN_ENABLE_SIGNER`, `EVECHAIN_NODE_KIND`, `EVECHAIN_QUORUM_THRESHOLD_BPS`, `EVECHAIN_KEY_PASSPHRASE_FILE`, `EVECHAIN_ALLOW_LOCAL_P2P`, `EVECHAIN_ALLOW_BOOTSTRAP_ATLAS`, `EVECHAIN_WEB4_ENABLED`, `EVECHAIN_DRAIN_POLICY` and `EVECHAIN_TLS_CONFIGURATION`.

The API bind setting and advertised public URL are distinct. `EVECHAIN_API_LISTEN_ADDR` / `EVECHAIN_PUBLIC_API_BIND` controls the socket; `EVECHAIN_PUBLIC_API` / `EVECHAIN_PUBLIC_API_URL` is the endpoint reported to clients and operators.

## Profiles and genesis

- **SANDBOX** is for local development and the four-node local sandbox.
- **BETA** and **LIVE** require a shared genesis or an explicit genesis signer set; per-node key-derived genesis is sandbox-only.
- Every node joining an existing network must load the same genesis commitment, network ID, profile and protocol version.
- LIVE genesis requires at least four active signers with distinct node identities. The supplied Compose/Kubernetes topology currently provisions four signers; deploying additional independent signers requires extending and validating the manifests and operational procedures.
- The node-local `quorum_threshold_bps`, drain policy, Web4 flag and bootstrap-Atlas authorization must not contradict the shared genesis.
- A LIVE genesis must not authorize the sandbox ATLAS bootstrap fixture.

Network provisioning uses `scripts/prepare-network-deployment.sh` and the deployment manifests. The drain policy template is not a ready-made economic policy: set deliberate values and include the chosen policy in the shared genesis before starting nodes.

## P2P and discovery

- Set `p2p_listen_addresses` to the actual local interfaces/ports.
- Set `advertised_addresses` to reachable public addresses (including the correct mapped port and peer ID where required). These are registered with the libp2p swarm.
- Supply `bootstrap_peers` as multiaddresses. Public Beta/Live nodes reject private, loopback, link-local, CGNAT and local/internal DNS targets unless `allow_local_p2p` is explicitly enabled.
- `hybrid` and `kademlia` use Kademlia bootstrap; `bootstrap` directly dials configured bootstrap addresses; `none` disables discovery and cannot be combined with bootstrap peers.
- mDNS discovery is not compiled into this release and is rejected at configuration validation.
- `enable_relay_server=true` is rejected by configuration validation because this node binary does not host a libp2p relay server. Bootstrap nodes can still dial peers and provide configured discovery/bootstrap endpoints. Deploy a separately operated libp2p relay service if the topology requires relaying.

A full node or bootstrap seed is not automatically a signer. Signer activation requires the configured signer key to match an authorized member of the shared genesis/current membership.

## API and TLS

For public Beta/Live access, expose the node API through verified HTTPS/WSS. You can enable node TLS with certificate and private-key paths or configure the node to sit behind the documented TLS-terminating reverse proxy. The proxy must forward the correct WebSocket upgrade headers to `/v1/ws`. The node validates TLS key-file permissions.

Forwarded client IPs are ignored by default. Only enable `NETWORK_TRUST_PROXY_HEADERS=true` when the immediate TCP peer is a controlled reverse proxy, and then set `NETWORK_TRUSTED_PROXY_CIDRS` to the exact proxy source IPs/CIDRs (for example `10.20.0.0/24,2001:db8:10::/48`). The edge proxy must overwrite `X-Forwarded-For` with one canonical client IP; this API intentionally ignores comma-separated chains. A broad or public CIDR defeats this protection.

CORS origins are configured separately using `EVECHAIN_CORS_ALLOWED_ORIGINS`. Wildcards are rejected. Do not expose the standalone `evechain-api` binary as a full public RPC: it has no attached consensus node.

## Key custody and storage

- Generate a unique node identity on the host that will run it. Do not send private keys to the network operator or reuse another node's key.
- Store the key passphrase in a protected file with strict permissions using `EVECHAIN_KEY_PASSPHRASE_FILE`; do not put it in command history or checked-in TOML.
- Keep node identity, signer keys and P2P transport identity distinct. Use HSM/KMS-backed signing when supported by your environment and the configured external signer provider.
- Mount key files read-only where practical and restrict data-directory ownership to the runtime user.
- Keep the genesis file and storage backups together as a recovery set. Do not manually modify WAL files.

See [Run a node](../developers/RUN_A_NODE.md), [live deployment](LIVE_DEPLOYMENT.md), [monitoring](NODE_MONITORING.md) and [recovery](NODE_RECOVERY.md) for operational procedures.


## IPFS replica configuration

Set `EVECHAIN_IPFS_API_URLS` to comma-separated, origin-only Kubo RPC
endpoints. Beta/Live default to two required replicas; Sandbox defaults to one.
Use separate hosts or failure domains for meaningful redundancy. Set
`EVECHAIN_IPFS_REQUIRED_REPLICAS` to override the threshold and
`EVECHAIN_IPFS_MAX_UPLOAD_BYTES` (32 MiB default) to bound object size.
`EVECHAIN_IPFS_TIMEOUT_SECONDS` defaults to 30. Uploads require
`EVECHAIN_IPFS_UPLOAD_TOKEN` with at least 32 characters. If Kubo uses basic
authentication, set both `EVECHAIN_IPFS_API_USERNAME` and
`EVECHAIN_IPFS_API_PASSWORD`.

Kubo RPC is an administrative API. Keep port 5001 private; do not expose it to
the public Internet. Non-private remote RPC endpoints must use HTTPS. Only the
Evechain API upload endpoint should be exposed. See
`docs/developers/IPFS_STORAGE.md` for the setup and endpoint guide.
