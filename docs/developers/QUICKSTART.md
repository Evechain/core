# Developer Quickstart

**Evechain is Web4.** This is the one network protocol, node runtime, API, SDK set and Explorer. There is no separate Web4 network to connect to.

## Start a local four-node network

Install Rust stable (including rustfmt and clippy), Node.js 22, Python 3 and Go 1.22. From the repository root:

```bash
cargo build --workspace
./scripts/sandbox-up.sh
./scripts/health-check.sh
```

Confirm the local API:

```bash
curl -fsS http://127.0.0.1:18081/healthz
curl -fsS http://127.0.0.1:18081/v1/network/info
```

Stop the development network with `./scripts/sandbox-down.sh`. This is a disposable local sandbox, not a public Live network.

## Connect and join

```ts
import { ClientIdentity, VectorNetworkClient } from "./sdks/typescript/src/index.js";

const client = new VectorNetworkClient(
  process.env.VNETWORK_ENDPOINT ?? "http://127.0.0.1:18081",
  ClientIdentity.generate("developer-example"),
  process.env.VNETWORK_NETWORK_ID ?? "vector-sandbox-1",
);
await client.connect();
const membership = await client.join(["NETWORK"]);
console.log(membership);
```

Persist the identity securely; creating a new identity on every restart creates a new participant. Never send private keys or seed material to an LLM.

## Create network objects

All writes use signed operations, the Rust state machine, authorization and consensus.

```ts
const spaceReceipt = await client.createSpace("Developer Space", "PUBLIC", false);
console.log(spaceReceipt);

// Use the actual committed Space ID returned by the network receipt.
const regionReceipt = await client.createRegion(
  "<committed-space-id>",
  "Builders",
  { prefix: "BLD", title: "Builder Region", visibility: "PUBLIC", section: 1 },
);
console.log(regionReceipt);

const entityId = "ent_" + crypto.randomUUID().replaceAll("-", "");
const entityReceipt = await client.createEntity(
  entityId,
  "PROJECT",
  "Open Research",
  null,
  { purpose: "developer workspace" },
);
console.log(entityReceipt);
```

Space creation requires network-governance authority. Region creation requires an existing parent Space and the corresponding Space/Region authority. Ghost creation is a special higher-risk operation, not a permission bypass. Verify finality before relying on a transaction receipt.

## Web4 Entities and Agents

A Web4-enabled network provisions a Person, personal Entity and personal Agent as part of participant join. Additional Agents are first-class protocol principals: register the Agent, enroll its own Ed25519 public key with proof-of-possession, assign it to an Entity, and grant exact-scope capabilities.

READ, WRITE, OWN and ACT are independent rights. ACT should be restricted to an explicit list of permitted operations. A pending/un-enrolled Agent key cannot act. The device-side V-SAA runtime is maintained separately; verify its current repository location before integrating it. Its implementation is not part of this core repository.

## API overview

| Purpose | Endpoint |
|---|---|
| Health/readiness | `GET /healthz`, `GET /readyz` |
| Network info/status | `GET /v1/network/info`, `GET /v1/network/status` |
| Participant challenge/join | `POST /v1/participants/challenge`, `POST /v1/participants/join` |
| Signed writes | `POST /v1/transactions` |
| List Spaces/Regions | `GET /v1/spaces`, `GET /v1/regions` |
| Web4 operation/summary | `POST /v1/web4/operations`, `GET /v1/web4/summary` |
| Signed Entity/Person reads | `POST /v1/web4/read/entities/{id}`, `POST /v1/web4/read/persons/{id}` |
| Ledger | `GET /v1/ledger/events?limit=100&offset=0` |
| Live event stream | `GET /v1/ws` (WebSocket) |

Public event delivery does not grant permission to private Entity data. Private reads still require signed READ authorization.

## Run a node or deploy Live

To join an existing network, obtain its exact network ID, shared genesis, compatible node configuration and bootstrap addresses from an operator. Follow [Run a Node](RUN_A_NODE.md) and [Live Deployment](../operations/LIVE_DEPLOYMENT.md).

Production Live requires independent signer operators/failure domains, reachable DNS and P2P, TLS, durable storage, monitoring, backups, restore drills, incident response and approved economic policy. A one-host Compose topology is staging only.

## Validate changes

```bash
cargo fmt --check --package vnetworkx
cargo check --workspace --all-targets --all-features
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
node --test tests/cross_language/sdk_parity.test.mjs
```

Never weaken CI or bypass state-transition, authorization, replay, consensus or SDK parity tests.
