# Evechain — Web4 Network

**Evechain is Web4.** Web4 is the entire Evechain network: identities, entities, agents, spaces, regions, wallets, tokens, contracts, consensus, durable event history, P2P transport, Vector Language, APIs, SDKs and Explorer. It is not a separate application, optional add-on or second network layered on top of Evechain.

This repository is Evechain’s protocol core and reference implementation. The Rust state machine is authoritative; nodes replicate it, independent signers finalize it, immutable events make it replayable, and SDKs let developers participate.

## Protocol capabilities

- Person, Entity, Agent, Participant and Node identities with distinct roles.
- Persistent agent principals assigned to Entities through explicit READ, WRITE, OWN and ACT capabilities.
- Spaces, Regions, Wallets, Tokens, Contracts and network operations validated by one state machine.
- Vector Language (.vx programs and .vdx modules).
- BFT quorum certificates and finality.
- Append-only event storage, durable commit records, snapshots, proofs and deterministic replay.
- libp2p discovery, gossip, synchronization and public HTTP/WebSocket APIs.
- Rust, TypeScript, JavaScript, Python and Go SDKs.

See [Architecture](ARCHITECTURE.md) and [Web4 protocol details](docs/web4/WEB4_PROTOCOL_FOUNDATION.md). For current public naming and the compatibility identifiers intentionally retained in code, see [Evechain naming and compatibility](docs/BRANDING_AND_COMPATIBILITY.md).

New developers: follow the [Developer Quickstart](docs/developers/QUICKSTART.md), then the [Run a Node guide](docs/developers/RUN_A_NODE.md).

## Start a local network

Install Rust stable with rustfmt and clippy, Node.js 22, Python 3 and Go 1.22 for the full cross-language suite.

```bash
git clone https://github.com/Evechain/core.git
cd core
cargo build --workspace
./scripts/sandbox-up.sh
./scripts/health-check.sh
```

The sandbox starts a disposable four-node development network on local loopback ports. It is for development, not a public Live network. Stop it with:

```bash
./scripts/sandbox-down.sh
```

Run automated checks before relying on a change:

```bash
cargo fmt --check --package vnetworkx
cargo check --workspace --all-targets --all-features
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
node --test tests/cross_language/sdk_parity.test.mjs
```

## Build and run a node

```bash
cargo build --release -p vnetwork-node -p vnetwork-cli
```

Create a node identity using a passphrase file outside the repository. Never put a key, passphrase, secret or generated deployment directory in Git.

```bash
umask 077
printf '%s' "$NODE_KEY_PASSPHRASE" > /secure/path/node-passphrase
chmod 600 /secure/path/node-passphrase
NETWORK_KEY_PASSPHRASE_FILE=/secure/path/node-passphrase \
  target/release/vnetwork-node init-key \
  --node-key /secure/path/node-identity.json \
  --profile live
```

To join an existing network, obtain its exact network ID, shared genesis, protocol-compatible node configuration and bootstrap multiaddresses from its operators. Start the node with that authenticated configuration and shared genesis:

```bash
NETWORK_KEY_PASSPHRASE_FILE=/secure/path/node-passphrase \
  target/release/vnetwork-node \
  --config /secure/path/node.toml \
  --genesis-file /secure/path/genesis.json \
  run
```

A node key, participant key and consensus signer key are different identities. A full node does not automatically become a signer. Signer membership must be authorized and committed through the network's approved genesis or signer-epoch process.

## Use the SDK

The TypeScript SDK lives in `sdks/typescript`. Example source-level usage:

```ts
import { ClientIdentity, VectorNetworkClient } from "./sdks/typescript/src/index.js";

const identity = ClientIdentity.generate("my-app");
const client = new VectorNetworkClient(
  process.env.VNETWORK_ENDPOINT!,
  identity,
  process.env.VNETWORK_NETWORK_ID!,
);

const network = await client.connect();
const participant = await client.join(["NETWORK"]);
console.log({ network: network.network_id, participant });
```

Persist encrypted identity material instead of regenerating keys on every restart. Never send private keys or seed material to an LLM.

## Create network objects

All writes are signed operations. The Rust kernel validates authority, applies the state transition and routes the request through consensus. A successful HTTP response is not a substitute for checking the final receipt and quorum certificate.

```ts
// Network governance authority is required to create a Space.
const space = await client.createSpace("Research Space", "PUBLIC");

// A Region must reference a committed Space; the caller needs
// the appropriate parent-Space or delegated Region authority.
const region = await client.createRegion(
  "<space-id-from-committed-receipt>",
  "Builders",
  { prefix: "BLD", visibility: "PUBLIC", section: 1 },
);

// Entity creation uses the same signed client and consensus path.
const entity = await client.createEntity(
  "ent_" + crypto.randomUUID().replaceAll("-", ""),
  "PROJECT",
  "Open Research",
  null,
  { purpose: "developer workspace" },
);
```

A participant join on a newly created Web4 network atomically provisions the participant's Person, personal Entity and pending-key personal Agent. An Agent requires an independently held key enrolled with proof-of-possession, an Entity assignment and explicit capabilities before it can act. READ, WRITE, OWN and ACT are separate rights.

## Web4 agents and V-SAA

V-SAA is a separately maintained device-side agent runtime; it is not implemented inside this core repository. Its model adapter connects a DeepSeek 9B checkpoint through a separately hosted OpenAI-compatible inference endpoint. Participant and agent keys remain under device control. Local agent memory is encrypted on the user's device. Committed actions can be rebuilt from immutable event history; private thoughts, unsent chat and local files that never became events cannot be reconstructed from the ledger.

The model is an inference provider, not a signer or network authority. Device policy and network capability checks determine which actions are permitted. Users must approve sensitive actions, and the appropriate local key signs each network operation.

## Create a new Beta or Live network

New genesis always includes Web4. The provisioner creates encrypted keys and shared genesis:

```bash
cargo build --release -p vnetwork-node
scripts/prepare-network-deployment.sh \
  --profile LIVE \
  --network-id vector-main \
  --output-dir deploy/live \
  --signers 4 \
  --bootstrap-seeds 1 \
  --rpc-domain rpc.example.net \
  --public-host p2p.example.net \
  --drain-policy-file /secure/path/approved-drain-policy.json

scripts/live-preflight.sh deploy/live
```

Replace example domains and use an operator-approved drain policy. Keep generated output out of Git. The supplied manifests require four signers; they must be operated independently across separate hosts and failure domains. The single-host Docker Compose file is a staging example, not proof of production decentralization.

A public Live network also needs reachable DNS and P2P ports, TLS, monitoring, independent signer custody, backup and restore drills, incident response, governance, funding and named operators. CI can validate disposable deployments; CI cannot supply those external services or declare a public network live.

## Repository map

| Path | Responsibility |
|---|---|
| `crates/vnetwork-types` | Canonical protocol types, events and signed operations |
| `crates/vnetwork-core` | State machine, validation, transitions, replay and reconstruction |
| `crates/vnetwork-consensus` | Proposals, quorum certificates and signer membership |
| `crates/vnetwork-storage` | Event/commit WALs, snapshots and recovery |
| `crates/vnetwork-node` | Node lifecycle, libp2p, synchronization and signer runtime |
| `crates/vnetwork-api` | HTTP and WebSocket API |
| `crates/vnetwork-cli` | vn developer/operator CLI |
| `sdks/` | Rust, TypeScript, JavaScript, Python and Go SDKs |
| `vendor/vectorspace` | Pinned Vector Language frontend |
| `app/`, `components/` | Network Explorer |

## Contributing

Read [Security](SECURITY.md), [Architecture](ARCHITECTURE.md) and [the Web4 protocol document](docs/web4/WEB4_PROTOCOL_FOUNDATION.md) before changing consensus or protocol behavior. Add tests for validation, state transitions, replay, authorization and SDK parity. Never weaken CI gates to make a change appear successful.
