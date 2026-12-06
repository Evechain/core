# Run an Evechain node

This guide is for operators who provide P2P and API infrastructure. It is not required for an application developer using an SDK.

A node that joins an existing network must use the network's exact shared genesis, network ID, protocol version and compatible signer configuration. Never generate a private genesis for an existing network. Generate the node's own private identity on the host or secure environment where it will run.

## 1. Obtain the network's public configuration

From the network operator, obtain through a trusted channel:
- the shared genesis.json and its published checksum/commitment;
- profile, network ID and protocol version;
- bootstrap peer multiaddresses and expected public P2P reachability;
- API/TLS and monitoring configuration; and
- the documented procedure for applying for signer membership, if relevant.

Do not accept private keys or passphrases from the network operator. A bootstrap seed or full node does not become a signer merely by joining the network.

## 2. Choose a release artifact

The preferred deployment artifact is the versioned evechain-node container published in the [Evechain GHCR package](https://github.com/orgs/Evechain/packages/container/package/evechain-node). The corresponding tagged release may also provide platform binaries. Pin a specific release tag or image digest; do not deploy an unreviewed latest tag.

Anonymous docker pull requires the GHCR package to be public. If the package is private, authenticate with a GitHub credential that has package-read access. Do not use a personal account password in deployment automation.

For a source build, use the exact release tag and:

```sh
cargo build --locked --release -p evechain-node
```

The node executable is evechain-node. The application CLI is a separate executable named eve.

## 3. Create a node identity

The node CLI can create an encrypted node key and, when specifically requested, an associated signer key. For example, on the host that will own this identity:

```sh
install -d -m 700 /var/lib/evechain/keys
export EVECHAIN_KEY_PASSPHRASE_FILE=/secure/path/node-passphrase

evechain-node init-key \\
  --node-key /var/lib/evechain/keys/node-identity.json \\
  --profile LIVE
```

If this machine is an approved signer, use the network's documented signer provisioning process and signer identifier; do not create a signer key and assume it is admitted. Keep the node identity and signer key distinct. The node's configured signer public key must match an active member of the shared genesis/current membership.

The passphrase file must have restrictive permissions. Store the key envelope and passphrase separately where possible, restrict access to the runtime identity, and keep backups encrypted and access-controlled.

## 4. Configure the node

Start from the matching example under config/ and validate it against the exact release:
- config/node.example.toml for a node;
- config/bootstrap.example.toml for a bootstrap seed;
- config/network.example.toml as a network configuration example.

A node configuration has a strict schema; unknown TOML fields are rejected. The most important settings are the shared network identity, P2P listen/advertised addresses, bootstrap peers, API bind and public URL, persistent data directory, node identity path, signer settings and TLS.

Do not copy the example network ID or public URLs into a real deployment. Use reachable public multiaddresses and peer IDs supplied by actual seed identities. Keep the local API bind address distinct from the public API URL. See [Node configuration](../operations/NODE_CONFIGURATION.md) for the full field and environment list.

## 5. Start the node

With a validated configuration and the shared genesis available at the configured path:

```sh
evechain-node --config /etc/evechain/node.toml run
```

For the container, mount the configuration, exact genesis, encrypted key files and passphrase as read-only inputs, and provide a persistent writable volume for the node data directory. Run as a non-root user. Do not mount private material into an image layer or bake it into a container.

The public API should be reachable only through the intended HTTPS/WSS endpoint. Use node TLS or a carefully configured TLS-terminating reverse proxy. Do not expose signer API ports directly to the public Internet unless the deployment design explicitly requires it.

## 6. Verify operation

Use the node health and readiness endpoints:

```sh
curl -fsS https://rpc.example.net/healthz
curl -fsS https://rpc.example.net/readyz
curl -fsS https://rpc.example.net/v1/network/status
curl -fsS https://rpc.example.net/v1/consensus/status
```

Check that the node reports the expected network/profile/protocol, storage readiness, peer connections, height and signer status. For a signer, verify that its public key is active in the current signer membership and that it is producing/verifying consensus supports as intended. Liveness alone is not proof of network synchronization or consensus participation.

## 7. Understand the deployment constraints

The supplied prepare-network-deployment.sh script and Compose/Kubernetes manifests currently provision exactly four signers. The LIVE genesis validator requires at least four active signers, unique node identities and no signer with more than one third of active weight. These checks do not establish genuine operator or infrastructure independence.

The single-host Compose deployment is a staging/deployment example, not a fault-domain design for a public Live network. Production signers should be operated across independent hosts, zones/regions, administrative accounts and network paths. The supplied runtime currently rejects enable_relay_server=true; mDNS discovery is not compiled into this release. Do not assume those features are available.

See [Live deployment](../operations/LIVE_DEPLOYMENT.md), [monitoring](../operations/NODE_MONITORING.md), [recovery](../operations/NODE_RECOVERY.md) and [Security](../../SECURITY.md) before exposing a public node.
