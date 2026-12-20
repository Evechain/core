## Independent signer operator procedure

Each operator must run this on infrastructure they administer, using a current compatible evechain-node binary and a locally stored passphrase file with mode 0600:

```sh
umask 077
chmod 0600 ./signer-passphrase
EVECHAIN_KEY_PASSPHRASE_FILE=./signer-passphrase \
  scripts/provision-independent-signer.sh operator-a ./operator-a 100
```

The script creates a node identity, signer key envelope and operator-signed public metadata. It validates the public output and protects the private files. Run it separately for each operator with a unique, independently verified operator ID. Do not copy the private files to the genesis assembler. Only collect the `operator-metadata.json` file from each operator.

An operator ID is a signed claim, not proof of real-world independence. The launch coordinator must verify each organisation, key custody, infrastructure account and control channel out of band. Do not accept multiple identities controlled by one administrator as independent signers.

# Shared Beta network bootstrap and operator procedure

This document defines the launch ceremony for the single canonical Evechain Beta network. The Codespaces four-node laboratory is a disposable test fixture and must never be advertised as the public/shared Beta network.

## Network identity is immutable

The canonical Beta identity is the tuple:

- profile: `BETA`
- network ID: selected once by the launch operators and published here
- protocol version: the version committed in the genesis
- genesis commitment: the BLAKE3 commitment calculated by the Core implementation
- genesis signer set and consensus parameters

A node MUST load the published shared genesis file. A node that has a different commitment is on a different network and MUST NOT be connected to the canonical peer set or published as a Beta provider. Never "fix" a mismatch by changing the node's network ID or regenerating genesis.

The public network ID and genesis commitment are intentionally not invented in this source change. They become canonical only after the independent signer operators complete the ceremony below and verify the resulting artifact.

## Independent signer ceremony

1. Select at least four independent operators. Each operator controls a separate infrastructure account, node host, and signer key. The operators should not share one administrator or secret store.
2. Each operator generates a node identity and signer identity on their own host using the official `evechain-node init-key --signer --operator-id <unique-operator-id> --weight 100 --profile beta` command. The node identity signs the canonical public operator metadata, binding the operator ID, node ID, peer ID, signer ID and both public keys. The assembler rejects unsigned or altered metadata. The operator retains both encrypted key envelopes and the passphrase. Never send private keys, encrypted key envelopes, passphrases, or backups to the genesis assembler.
3. Each operator sends only the redacted JSON metadata emitted by `init-key`: operator ID, signer ID, node ID, peer ID, node and signer public keys, the node-key signature, and intended weight. The assembler requires at least four different operator IDs and verifies that every operator signature is valid under the advertised node key and that each Peer ID is derived from that same Ed25519 transport key. Distinct IDs and signatures provide tamper evidence; they do not by themselves prove that four different humans or organisations control the keys, which must be checked out of band.
4. Before assembly, copy `config/drain-policy.template.json` to a separate operator-approved JSON file and set all four scopes to `CONFIGURED_BPS` with integer `bps` values from 0 through 10000. The template is intentionally unconfigured; the assembler rejects it until every scope has an approved value. The genesis assembler validates unique signer IDs, node IDs, peer IDs and signer public keys; active weights; the protocol's one-third maximum per signer; the minimum four active signers; and the complete drain policy. Use `evechain-node assemble-genesis --profile BETA --network-id <permanent-id> --network-name 'Evechain Beta' --operator-metadata-dir ./operator-public-metadata --drain-policy-file ./approved-drain-policy.json --output ./genesis.json`. The create-new outputs are `genesis.json` and `genesis.operators.json`; neither overwrites an existing network identity. Publish both files, their digests, the approved drain policy and the Core BLAKE3 genesis commitment.
5. Every operator independently downloads the genesis, computes the commitment with the same Core release, checks the signer metadata and parameters, and confirms the artifact digest out of band before starting.
6. The operators start their own node using that exact genesis. Only after P2P connectivity and state-root convergence are demonstrated may the public Beta identity and provider manifest be published.

`scripts/prepare-network-deployment.sh` is now a hard-fail deprecation guard and never creates keys or genesis. The old local multi-signer role has been moved to `scripts/labs/prepare-local-multisigner-network.sh`; it emits only `evechain-beta-local-*` fixture identities and is not a path to canonical Beta. Use `scripts/assemble-shared-beta-genesis.sh` to run the independent operator ceremony. Live production provisioning is intentionally out of scope.

## Seeds and RPC providers

Start with two independently operated non-signing seed nodes. Publish their real libp2p peer IDs and reachable TCP multiaddresses after verifying them from an outside network. Start independent full/RPC nodes with their own node identity and storage. Signers may also expose RPC, but RPC availability does not confer consensus authority.

Each host must:
- load the same shared genesis;
- use a unique node identity and storage path;
- join through at least two published bootstrap addresses;
- expose the embedded API from `evechain-node`, not the standalone API executable;
- expose HTTPS through a reverse proxy or managed TLS edge;
- pass health, readiness, network identity, status and consensus checks;
- report the same committed state root at common finalized heights.

The node's P2P listener must be reachable directly or through a separately operated relay. Do not enable the currently unsupported built-in relay option.

## Signed discovery manifest

First collect the independently verified public endpoint metadata in `rpc-endpoints.json`:

```json
[
  {
    "url": "https://rpc-a.example.org",
    "operator_id": "operator-a",
    "node_id": "THE_VERIFIED_NODE_ID_A",
    "peer_id": "THE_VERIFIED_PEER_ID_A"
  },
  {
    "url": "https://rpc-b.example.org",
    "operator_id": "operator-b",
    "node_id": "THE_VERIFIED_NODE_ID_B",
    "peer_id": "THE_VERIFIED_PEER_ID_B"
  }
]
```

Use actual values returned by live nodes; the example domains and IDs are placeholders, not working endpoints. Save the actual seed multiaddresses one-per-entry in `bootstrap-peers.json`.

Create an unsigned manifest from the canonical genesis:

```sh
evechain-node create-manifest \
  --genesis-file ./genesis.json \
  --rpc-endpoints-file ./rpc-endpoints.json \
  --bootstrap-peers-file ./bootstrap-peers.json \
  --sequence 1 \
  --validity-seconds 86400 \
  --output ./network-manifest.json
```

The command verifies the genesis, its signer-set hash, the manifest validity window, at least two distinct RPC operators, unique node and peer identities, HTTPS-only public endpoints, and the bootstrap metadata. It refuses to overwrite an existing manifest. For a later manifest, pass the previous signed manifest hash printed by the previous signing operation and increment the sequence exactly once.

Each authorised signer then signs the same public manifest file offline using:

```sh
evechain-node --key-passphrase-file ./signer-passphrase \
  sign-manifest \
  --manifest-file ./network-manifest.json \
  --genesis-file ./genesis.json \
  --signer-key ./signer-key.json \
  --signer-id <signer-id>
```

Each operator must take the latest file from the previous operator and add only their own signature. Keep this process serial so one operator does not overwrite another operator's signature. The file's signature list must reach the protocol quorum before it is installed on any public node.

For every BETA runtime, mount the public manifest in a dedicated read-only directory (separate from private key directories) and set `EVECHAIN_NETWORK_MANIFEST_FILE=/etc/evechain/discovery/network-manifest.json`. Core refuses to start a BETA runtime unless both the explicit canonical genesis and a quorum-signed NetworkManifest v2 are supplied. It verifies the manifest against that genesis before networking starts and uses only the manifest's signed `bootstrap_peers`. A separate `bootstrap_peers` value is accepted only when it exactly matches the signed list; conflicting or additional unsigned peers are rejected. The API also re-verifies the manifest against the live node identity before each response. A missing, expired or invalid manifest makes `/v1/network/manifest` unavailable and prevents the BETA runtime from starting; it does not silently serve a weak identity response.

`NetworkManifest` v2 is signed by active consensus signers. Its canonical payload is domain-separated, contains the exact genesis commitment, protocol, signer epoch, signer-set hash and the genesis `quorum_threshold_bps`, and is accepted only with that exact threshold weight. The node rejects a threshold that differs from the loaded genesis before serving the manifest or using its bootstrap peers. The document requires at least two independent HTTPS RPC operators and two distinct bootstrap peers. Verify the signed manifest offline with `evechain-node verify-manifest --genesis-file ./genesis.json --manifest-file ./network-manifest.json`. It has a bounded validity period, monotonic sequence, previous-manifest hash, unique HTTPS RPC URLs, operator IDs, node IDs and peer IDs.

Each authorized signer signs the same manifest file offline with `evechain-node --key-passphrase-file <passphrase-file> sign-manifest --manifest-file ./network-manifest.json --genesis-file ./genesis.json --signer-key <signer-key-envelope> --signer-id <signer-id>`. The CLI decrypts the local signer envelope, checks that its public key belongs to the genesis signer set, and adds one signature. Pass the file between operators as public data; do not pass signer envelopes or passphrases. Collect enough signatures to reach the BFT threshold. The node serves `GET /v1/network/manifest` only when `EVECHAIN_NETWORK_MANIFEST_FILE` points to a manifest that verifies against its loaded network identity and current active signer set. Publish identical signed bytes to independent mirrors. A mirror is a distribution channel, not a trust root.

Clients must pin the expected genesis commitment, initial signer set, signer epoch and current manifest sequence out of band. For sequence greater than one, pin the previous manifest hash independently as well. After a collectively approved update, update these pins through an authenticated release/configuration process; the Explorer intentionally fails closed instead of silently trusting a newer sequence. A manifest, endpoint, DNS name or website cannot establish its own trust root. Never accept a manifest merely because it is returned by the endpoint being checked. The Explorer's host allow-list reduces SSRF exposure, but a hostname allow-list alone cannot prove that DNS never resolves to a private address; use dedicated public RPC hostnames, controlled DNS and network-level egress protections.

## Profile switching

The node reads `EVECHAIN_PROFILE` at startup and validates the selected profile against the loaded genesis. Beta and Live are separate identities, not an in-place chain toggle. Use a separate genesis file, storage path, node identity, signer key, bootstrap set and API URL for each profile. For example, start Beta with `EVECHAIN_PROFILE=BETA EVECHAIN_GENESIS_FILE=/etc/evechain/beta/genesis.json EVECHAIN_STORAGE_PATH=/var/lib/evechain/beta`; stop it fully before starting Live with the Live-specific paths. Reusing a Beta data directory or identity under Live is not supported. The process must restart to switch; there is no hot-switching of an already-running consensus node.


## Explorer Preview configuration

Configure these as Cloudflare Worker Preview build variables, not production values. Manifest URLs and RPC URL lists are discovery locations; the expected identity and signer set are the trust pins.

| Variable | Required Beta value |
|---|---|
| `EVECHAIN_BETA_MANIFEST_URLS` | At least two independent HTTPS manifest mirrors, separated by semicolons |
| `EVECHAIN_BETA_EXPECTED_NETWORK_ID` | Network ID from the final shared genesis |
| `EVECHAIN_BETA_EXPECTED_GENESIS_COMMITMENT` | Exact 64-character BLAKE3 commitment, obtained independently |
| `EVECHAIN_BETA_EXPECTED_PROTOCOL_VERSION` | Protocol version in genesis |
| `EVECHAIN_BETA_EXPECTED_QUORUM_THRESHOLD_BPS` | Exact quorum threshold in genesis (normally `6667`) |
| `EVECHAIN_BETA_EXPECTED_SIGNER_EPOCH` | Current signer epoch, initially 1 |
| `EVECHAIN_BETA_EXPECTED_MANIFEST_SEQUENCE` | Independently approved Preview sequence, initially 1 |
| `EVECHAIN_BETA_TRUSTED_SIGNERS_JSON` | Public signer records from trusted genesis/approved membership history |
| `EVECHAIN_BETA_RPC_ALLOWED_HOSTS` | Exact public DNS hostnames for approved RPC nodes |

Use real values only after the independent operators publish the genesis and manifest. Do not point Preview at the disposable Codespaces URL. Keep every `EVECHAIN_LIVE_*` value unset. Verify that the Worker build environment actually receives these bindings, then use Preview for API and failover checks. Updating a manifest sequence or signer epoch requires independently reviewing and changing the corresponding trust pins.

## Acceptance evidence required before calling Beta established

Record the real public URLs, operator identities, peer IDs, genesis commitment, manifest hash and CI/deployment run links. Verify all six endpoints on each RPC provider:

```sh
curl -fsS https://<beta-rpc>/healthz
curl -fsS https://<beta-rpc>/readyz
curl -fsS https://<beta-rpc>/v1/network/info
curl -fsS https://<beta-rpc>/v1/network/status
curl -fsS https://<beta-rpc>/v1/consensus/status
curl -fsS https://<beta-rpc>/v1/network/manifest
curl -fsS https://<beta-rpc>/v1/explorer/network
```

Stop each RPC provider in turn and confirm the Explorer uses another verified provider. Stop one founder-controlled signer and demonstrate that the independently controlled signers still achieve quorum. Then stop all founder-controlled seed and RPC infrastructure and verify that independent seeds, RPCs and signers continue operating. A four-node cluster on one host is not founder independence.

Until actual independent operators, genesis, peers, HTTPS endpoints and deployment evidence exist, Beta is not production-ready and Live must remain unconfigured.


## Independent per-host deployment

The single-host Compose file above is now explicitly lab-only. Canonical Beta operators use one host and one deployment per role:

- `deploy/docker-compose.beta-signer.yml` runs exactly one independently controlled signer node.
- `deploy/docker-compose.beta-seed.yml` runs one non-signing bootstrap seed.
- `deploy/docker-compose.beta-rpc.yml` runs one non-signing RPC/full node.
- `deploy/beta/rpc/Caddyfile` exposes that host's embedded API over automatic HTTPS while keeping the node API bound to loopback on the host.

Each deployment consumes the same verified `genesis.json`, but uses its own node identity, signer key where applicable, passphrase file, persistent storage, P2P advertise address, and operator-owned host. Do not share storage or private key material between operators. The seed/RPC/signer templates are deployment blueprints; they become public only after each operator installs its real host values, firewall rules and TLS domain.

Provision a non-signing peer/RPC identity with `scripts/provision-independent-rpc-node.sh <operator-id> <output-directory>`. This produces only a node key (no consensus signer key). Its public node ID and Peer ID can then be approved by the signer quorum in the signed manifest.

## Founder-exit acceptance

After the independent signers, seeds and RPC providers are deployed, manually stop all founder-controlled signer, seed, API, DNS and hosting services. Then run `scripts/accept-beta-founder-exit.sh` with the canonical genesis, quorum-signed manifest, the founder endpoint list, at least three independent signer API endpoints and the independent RPC endpoint set. The test requires founder endpoints to be unreachable, all independent endpoints to remain ready and identity-matched, signer quorum to remain available, and the common ledger height to advance while state roots agree. This script cannot stop founder hosts itself; the shutdown is an explicit operator action that must be recorded in the ceremony evidence.


See [`DECENTRALISATION_STAGE_GATES.md`](./DECENTRALISATION_STAGE_GATES.md) for the implementation and external acceptance evidence required by each stage.
