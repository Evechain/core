# Configuration Reference

Node configuration is loaded from a TOML file, then supported environment overrides are applied, and explicit command-line arguments can override selected values. The authoritative schema and validation rules are in crates/vnetwork-node/src/config.rs.

The repository includes examples under config/ and a root .env.example. Examples are templates, not ready-to-use production secrets or network identities.

## Configuration files

| File | Intended use |
| --- | --- |
| config/node.example.toml | Node runtime configuration |
| config/network.example.toml | Public network metadata and bootstrap endpoints |
| config/bootstrap.example.toml | Bootstrap-seed configuration |
| config/drain-policy.template.json | Starting point for an explicitly approved drain policy |
| .env.example | Explorer, API and node environment variables |

Start with a copy outside the repository. Replace every example ID, address, path and key reference with values issued or approved for the target network.

## Network identity and profile

| Environment setting | Purpose |
| --- | --- |
| NETWORK_ID | Exact network identifier |
| NETWORK_NAME | Human-readable network name |
| NETWORK_PROFILE | SANDBOX, BETA or LIVE |
| NETWORK_PROTOCOL_VERSION | Protocol version expected by the binary |
| NETWORK_GENESIS_FILE or NETWORK_GENESIS_PATH | Shared genesis file path |
| NETWORK_WEB4_ENABLED | Consistency input for the committed genesis setting; not a migration switch |
| NETWORK_ALLOW_BOOTSTRAP_ATLAS | Whether the bootstrap-Atlas fixture is allowed by the local configuration |

Network ID, profile, protocol version and genesis must agree. A node joining an existing network must use the operator's shared genesis. Do not generate a new genesis for a peer of an existing network.

New genesis created by the current implementation enables Web4. The historical web4_enabled field remains for decoding older ledgers. A missing field in a legacy genesis is not equivalent to permission to turn Web4 on at runtime. Existing networks require a certified, quorum-authorized migration to change committed protocol behavior.

## Node and network transport

| Environment setting | Purpose |
| --- | --- |
| NETWORK_NODE_KIND | Node role: FULL_NODE, SIGNER_NODE, BOOTSTRAP_SEED or LIGHT_PARTICIPANT |
| NETWORK_ENABLE_P2P | Enable peer networking |
| NETWORK_ENABLE_PUBLIC_API | Enable the node's API service |
| NETWORK_ENABLE_SIGNER | Enable signer behavior when the node is authorized |
| NETWORK_BOOTSTRAP_PEERS | Bootstrap peer multiaddresses |
| NETWORK_LISTEN_ADDRESSES or NETWORK_P2P_LISTEN_ADDRS | Local P2P listen multiaddresses |
| NETWORK_ADVERTISED_ADDRESSES or NETWORK_ADVERTISED_ADDRS | Addresses advertised to peers |
| NETWORK_DISCOVERY_MODE | Peer discovery mode |
| NETWORK_ALLOW_LOCAL_P2P | Explicit local peer-networking policy |

The node also accepts the following values through TOML configuration: enable_relay_server, p2p_listen_addresses, advertised_addresses, bootstrap_peers and discovery_mode. There is no separate NETWORK_ENABLE_RELAY_SERVER override in the current config loader.

A node's advertised address must be reachable from the peers expected to dial it. Use the multiaddress syntax expected by libp2p. Keep bootstrap identities separate from signer identities unless the network's topology explicitly authorizes another arrangement.

A full node is not automatically a signer. A signer node must be configured with the correct signer identity and key, and that public key must be in the shared genesis signer set or become active through a certified membership transition.

## API and Explorer

| Environment setting | Purpose |
| --- | --- |
| NETWORK_PUBLIC_API or NETWORK_PUBLIC_API_URL | Public API URL advertised or used by clients |
| NETWORK_PUBLIC_API_BIND or NETWORK_API_LISTEN_ADDR | Address/interface on which the node API listens |
| NETWORK_CORS_ALLOWED_ORIGINS | Comma-separated allowed web origins |
| NETWORK_ADMIN_TOKEN | Administrative API token |
| ATLAS_ADMIN_TOKEN | Legacy alias for the admin token |
| NETWORK_TRUST_PROXY_HEADERS | Whether trusted forwarded client-address headers are used |
| VNETWORK_API_URL | Next.js Explorer server-side API destination |
| ATLAS_DATA_DIR | Explorer/admin data directory setting |

The Explorer's default server-side API destination is http://127.0.0.1:8080. Set VNETWORK_API_URL to the node API URL for the intended network. It is read on the server and should not be exposed as a browser-side secret.

The API's default CORS origins are the two local development origins. Set explicit origins in a deployed environment. Wildcard origins are rejected by the current configuration.

The admin token is required only by routes that invoke the admin guard; it is not the authentication mechanism for every network operation. Signed operations and Web4 capabilities remain separate controls.

## Storage and identity paths

| Environment setting | Purpose |
| --- | --- |
| NETWORK_STORAGE_PATH | Durable node storage directory |
| NETWORK_NODE_IDENTITY or NETWORK_IDENTITY_PATH | Node identity path |
| NETWORK_SIGNER_KEY_PATH | Signer key path |
| NETWORK_SIGNER_ID | Signer identifier |
| NETWORK_KEY_PASSPHRASE | Passphrase value (avoid where possible) |
| NETWORK_KEY_PASSPHRASE_FILE | Protected file containing the passphrase |
| NETWORK_QUORUM_THRESHOLD_BPS | Quorum threshold in basis points |

Use persistent storage for a long-running node. Keep data, encrypted identity envelopes and passphrase files in separately controlled locations. Do not use the same key for node and signer roles.

The protocol default quorum threshold is 6,667 basis points. Genesis commits consensus parameters; changing a local configuration value cannot unilaterally change an existing network's quorum.

The node TOML schema has an allow_plaintext_key_fallback setting for compatibility workflows. It is not an environment override in the current config loader, and Live profile validation forbids enabling it. Keep it disabled.

## TLS

The node configuration supports a TLS block:

~~~toml
[tls]
enabled = true
cert_path = "/secure/tls/fullchain.pem"
key_path = "/secure/tls/private-key.pem"
terminated_by_reverse_proxy = false
~~~

When TLS is enabled directly, the certificate and private-key files must exist and be valid PEM inputs, and the private key must satisfy strict file-permission checks.

When TLS terminates at a reverse proxy, set terminated_by_reverse_proxy = true only when that proxy is the actual trusted ingress and direct plaintext access to the upstream is controlled. A public non-loopback Live API must use direct TLS or an explicitly declared trusted reverse-proxy TLS termination. Its public URL must use HTTPS.

NETWORK_TLS_CONFIGURATION is an environment override parsed as a TLS configuration JSON object. Prefer a reviewed TOML file for deployment configuration unless the environment-based representation is deliberately managed.

## Drain policy

NETWORK_DRAIN_POLICY accepts a JSON drain-policy configuration. The policy defines transfer deductions for the supported relationship scopes. It is a genesis-committed economic policy, not a client preference.

Use config/drain-policy.template.json as a shape reference only. Each scope must have an explicitly configured basis-point rate before it can be used. For a Live genesis, operators must review and approve the values through their governance process. Do not copy placeholder values into a real network without approval.

## Other operational settings

| Setting | Purpose |
| --- | --- |
| NETWORK_CONSENSUS_TIMEOUT_MS | Consensus wait/round-change timeout |

The standalone API executable also accepts NETWORK_API_LISTEN_ADDR for its bind address. This is distinct from the node's public API configuration but is also accepted as a compatibility alias by the node config loader.

The exact set of application variables can evolve with the node, API and Explorer source. For a full list, use .env.example and check apply_env_overrides in crates/vnetwork-node/src/config.rs.

## Live profile constraints

The node configuration applies stricter rules to Live. Among other checks, Live disallows plaintext key fallback and bootstrap-Atlas privileges, rejects sandbox-style network IDs, and requires a secure public API configuration. The deployment preflight additionally checks the shared genesis, signer identities and weights, drain policy, encrypted key envelopes and file permissions.

A passing preflight confirms only the conditions it can inspect from the provisioned files. It cannot prove independent signer ownership, external DNS resolution, inbound reachability, certificate renewal, operator competence, HSM custody, backup restoration or incident readiness.

Use the [Live Deployment Runbook](LIVE_DEPLOYMENT.md) for the full operational sequence. Never place actual keys or passphrases in this repository's example files.
