# Vector Network (`v-kernelx`)

Vector Network is an event-sourced, multi-node network with a Rust protocol authority, BFT finality, durable WAL/snapshot recovery, libp2p networking, a signed HTTP/WebSocket API, Vector Language (`.vx` / `.vdx`), and first-party Rust, TypeScript, JavaScript, Python and Go SDKs.

This repository is the protocol and reference implementation. A green CI run validates the code and disposable acceptance networks; it does **not** mean a public Live network has already been provisioned. Live operation requires independent signer operators, infrastructure, approved economic policy, secure key custody and a coordinated genesis.

## Start locally

Requirements: Rust stable (with `rustfmt` and `clippy`), Cargo, Node.js 22, Python 3, and Go 1.22 for the full cross-language suite.

~~~bash
git clone https://github.com/vnetworkx/v-kernelx.git
cd v-kernelx
cargo build --workspace
cargo test --workspace
~~~

Run the repository's four-signer local sandbox:

~~~bash
./scripts/sandbox-up.sh
./scripts/health-check.sh
~~~

The script creates four local encrypted signer identities, a local genesis and four isolated data directories. It binds the local APIs to loopback ports 18081–18084. Stop it with `./scripts/sandbox-down.sh`. The sandbox is disposable development infrastructure, not a public network. See [Local Beta Operations](docs/operations/LOCAL_BETA.md).

## Build and run a node

~~~bash
cargo build --release -p vnetwork-node -p vnetwork-cli
~~~

Create a non-signer node identity. Keep the passphrase in a protected file outside Git:

~~~bash
umask 077
printf '%s' "$NODE_KEY_PASSPHRASE" > /secure/path/node-passphrase
chmod 600 /secure/path/node-passphrase

NETWORK_KEY_PASSPHRASE_FILE=/secure/path/node-passphrase \
  target/release/vnetwork-node init-key \
  --node-key /secure/path/node-identity.json \
  --profile live
~~~

Use the network operator's authenticated configuration and shared genesis to join a real network:

~~~bash
NETWORK_KEY_PASSPHRASE_FILE=/secure/path/node-passphrase \
  target/release/vnetwork-node \
  --config /secure/path/node.toml \
  --genesis-file /secure/path/genesis.json \
  run
~~~

A node identity is not automatically a participant key or a signer key. Signer nodes require their separately provisioned signer key and membership in the shared genesis signer set. Read [Run a Node](docs/developers/RUN_A_NODE.md) before connecting to Beta or Live.

## Join as a participant and use the network

The TypeScript SDK is maintained in `sdks/typescript`. The source-level example below is run from this repository (the package is not assumed to be published to a registry):

~~~ts
import { ClientIdentity, VectorNetworkClient } from "./sdks/typescript/src/index.js";

const identity = ClientIdentity.generate("my-app-participant");
const client = new VectorNetworkClient(
  process.env.VNETWORK_ENDPOINT!,
  identity,
  process.env.VNETWORK_NETWORK_ID!,
);

await client.connect();
const joined = await client.join(["NETWORK"]);
console.log(joined);
~~~

Use the signed operation helpers on the client. Each write is authenticated by the participant identity and committed only through the network's normal validation and consensus path:

~~~ts
// Creating a Space requires network-governance authority.
const space = await client.createSpace("My Space", "PUBLIC");

// Creating a Region requires the appropriate membership/authority
// for the parent Space (for example, its owner with Space scope).
const region = await client.createRegion(
  "<space-id-returned-by-the-network>",
  "Research",
  { prefix: "RS", visibility: "PUBLIC" },
);
~~~

Space creation is intentionally not permissionless. A participant must already hold the required authority; membership is not an implicit administrator grant.

## Web4

Web4 distinguishes Person, Entity and Agent principals from Participants and Nodes. A join on a Web4-enabled network provisions one personal Entity and one personal Agent in `PENDING_KEY` state atomically. Agents cannot act until an independently controlled key is enrolled with proof-of-possession. Entity access is based on exact-scope READ, WRITE, OWN and ACT capabilities, including explicit DENY, expiry, revocation and constrained delegation.

Web4 activation is committed into genesis. For a **new** disposable Beta/Live network, the provisioning script supports `--web4-enabled true`. Do not set `NETWORK_WEB4_ENABLED=true` on an existing network as an environment-only change: this repository does not yet provide a certified in-place migration/activation procedure for an already-running v2 network.

Read [Web4 Protocol Foundation](docs/web4/WEB4_PROTOCOL_FOUNDATION.md) and the [Developer Quickstart](docs/developers/QUICKSTART.md).

## Create a new Beta or Live network

The Live provisioner requires exactly four signers for the supplied topology, at least one bootstrap seed, an operator-approved drain policy and public RPC/P2P host names. It generates a shared genesis and encrypted identities:

~~~bash
cargo build --release -p vnetwork-node
scripts/prepare-network-deployment.sh \
  --profile LIVE \
  --network-id vector-main \
  --output-dir deploy/live \
  --signers 4 \
  --bootstrap-seeds 1 \
  --rpc-domain rpc.example.net \
  --public-host p2p.example.net \
  --drain-policy-file /secure/path/approved-drain-policy.json \
  --web4-enabled true

scripts/live-preflight.sh deploy/live
~~~

Replace the example domains and use a real, approved drain policy. Keep the generated directory, encrypted key envelopes and passphrase files out of Git. Distribute each signer's own identity/key material to its independent operator and failure domain. Do not run all four signers on one host and call it fault-tolerant Live.

The Compose file is explicitly a single-host staging example. For a genuine Live network, use independent hosts/operators or appropriately isolated Kubernetes failure domains, plus real DNS, P2P reachability, TLS, monitoring, backups, restore drills, incident response and signer key custody. See [Live Deployment](docs/operations/LIVE_DEPLOYMENT.md) and [Global Deployment](docs/final-product/GLOBAL_DEPLOYMENT.md).

## Repository map

- `crates/vnetwork-types`: protocol types, signed operations and canonical data.
- `crates/vnetwork-core`: authoritative transitions, validation, state, event log, replay and reconstruction.
- `crates/vnetwork-consensus`: BFT proposal, quorum, finality and signer membership.
- `crates/vnetwork-storage`: durable event WAL, commit WAL, snapshots and recovery.
- `crates/vnetwork-node`: libp2p node lifecycle, discovery, synchronization and signer runtime.
- `crates/vnetwork-api`: HTTP/WebSocket interface.
- `crates/vnetwork-cli`: `vn` developer/operator CLI.
- `sdks/`: first-party language SDKs.
- `vendor/vectorspace`: pinned Vector Language implementation.
- `app/` and `components/`: network Explorer.

## Contributing and security

Read [Developer Quickstart](docs/developers/QUICKSTART.md), [Architecture](ARCHITECTURE.md), and [SECURITY.md](SECURITY.md) before making protocol changes. Never weaken consensus, replay, authorization, recovery or CI gates to make a feature appear to work. Report vulnerabilities through GitHub's private vulnerability reporting rather than opening a public issue.
