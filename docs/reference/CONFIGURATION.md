# Configuration reference

Node configuration is defined by NodeConfig in crates/evechain-node/src/config.rs. Start from the checked-in examples rather than copying an old environment-variable list:

- config/node.example.toml
- config/network.example.toml
- config/bootstrap.example.toml
- config/drain-policy.template.json

The configuration covers network identity and profile, node name and kind, signer settings, P2P listen and advertised addresses, bootstrap peers, API bind address, storage path, node identity path, genesis path, key passphrase file, drain policy and TLS settings.

The node loads a TOML file using --config or EVECHAIN_CONFIG_FILE. A genesis file can be supplied through --genesis-file or EVECHAIN_GENESIS_FILE. The CLI also accepts explicit overrides for network ID, storage path and public API bind address. Key passphrases should be supplied through a protected EVECHAIN_KEY_PASSPHRASE_FILE, not embedded in a checked-in file.

The parser rejects unknown TOML fields. Validate configuration against the same release that will run it. Keep the node configuration, shared genesis, network ID and profile consistent; do not edit genesis locally to make a node join.

## Network profiles and genesis

The supported operational profiles are SANDBOX, BETA and LIVE. A node must load the exact genesis committed by its network. The profile and network ID in the node's settings must agree with that genesis.

New network provisioning is performed by scripts/prepare-network-deployment.sh. It currently supports exactly four signers because the supplied Compose and Kubernetes deployment manifests are built around that topology. It requires an explicit drain policy; the repository template is deliberately unconfigured and must not be used unchanged. LIVE provisioning also requires RPC and P2P DNS names.

## TLS and public API

The node API can be bound to a local or private interface and placed behind a TLS-terminating reverse proxy. When TLS is enabled directly in the node configuration, certificate and private-key paths are required and validated. For reverse-proxy termination, configure the node and proxy together and expose only the intended public routes.

Use the current examples and implementation as the authority for all fields. The relevant source is crates/evechain-node/src/config.rs; the API CORS policy is implemented in crates/evechain-api/src/server.rs.
