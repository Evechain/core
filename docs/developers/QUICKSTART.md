# Developer Quickstart

This guide uses the repository's TypeScript SDK directly from source. It does not assume that the SDK has already been published to npm. Other language SDKs live under `sdks/`; see the language-specific guides in `docs/sdk/`.

## 1. Start a local four-node network

Install Rust stable, Node.js 22, Python 3 and Go 1.22. From the repository root:

~~~bash
cargo build --workspace
./scripts/sandbox-up.sh
~~~

Confirm the local nodes:

~~~bash
curl -fsS http://127.0.0.1:18081/healthz
curl -fsS http://127.0.0.1:18081/v1/network/info
~~~

Use `./scripts/sandbox-down.sh` to stop the local sandbox. Do not use the sandbox genesis or keys on Beta/Live.

## 2. Connect and join

Create a client identity on the device or server that will sign requests. Do not send private key material to an LLM or a third-party service.

~~~ts
import { ClientIdentity, VectorNetworkClient } from "./sdks/typescript/src/index.js";

const client = new VectorNetworkClient(
  process.env.VNETWORK_ENDPOINT ?? "http://127.0.0.1:18081",
  ClientIdentity.generate("developer-example"),
  process.env.VNETWORK_NETWORK_ID ?? "vector-sandbox-1",
);

const info = await client.connect();
console.log(info.network_id, info.height);

const membership = await client.join(["NETWORK"]);
console.log(membership);
~~~

The example generates a new local identity. Persist the encrypted private identity safely in your application; generating it on every restart creates a new participant identity. The official SDK reserves request nonces durably on disk in Node environments.

## 3. Create Spaces and Regions

Space and Region creation are signed `NetworkOperation` requests submitted to the API's `POST /v1/transactions` endpoint by the SDK. The convenience methods use that same signed transaction/consensus path:

~~~ts
const createdSpace = await client.createSpace("Developer Space", "PUBLIC", false);
console.log(createdSpace);

const createdRegion = await client.createRegion(
  "<space-id-from-the-committed-receipt>",
  "Builders",
  { prefix: "BLD", title: "Builder Region", visibility: "PUBLIC", section: 1 },
);
console.log(createdRegion);
~~~

Authority is intentional:
- A participant must hold network-governance authority to create a Space.
- A Region must reference an existing Space. The Space owner with the corresponding Space scope or a participant with the delegated Region scope can create it.
- Private parent Spaces cannot be modified by unrelated participants.
- Ghost objects are explicit, higher-risk protocol operations and should not be used in ordinary applications.

A successful HTTP response is a transaction receipt, not permission to skip finality checks. Confirm the operation reaches `COMMITTED` with a quorum certificate, event IDs and a final state root before depending on it.

## 4. Use Web4 entities and agents

On a Web4-enabled network, participant join creates the participant's Person, one personal Entity and one Personal Agent in `PENDING_KEY` state as part of the same committed join. This is not a separate off-chain account or an LLM identity.

For additional entities, the TypeScript SDK submits a signed operation:

~~~ts
const entityId = "ent_" + crypto.randomUUID().replaceAll("-", "");
const entityReceipt = await client.createEntity(
  entityId,
  "PROJECT",
  "Open Research",
  null,
  { purpose: "developer workspace" },
);
~~~

Additional agents are explicit protocol principals. The controller must be authorized; the agent key must be enrolled using the agent key's proof-of-possession; an assignment must bind it to the Entity; and capabilities must be granted for the exact `ENTITY` scope. A `PENDING_KEY` agent cannot perform operations. Use the methods `registerAgent`, `enrollAgentKey`, `assignAgent`, `grantCapability`, `revokeCapability` and `revokeAgent` in the SDK.

READ, WRITE, OWN and ACT are independent. Do not assume that a READ grant allows writes, that OWN implies ACT, or that an Entity owner has implicit ACT authority. Explicit DENY, expiry and revocation take effect during protocol validation.

## 5. Useful API endpoints

| Purpose | Endpoint |
|---|---|
| Health/readiness | `GET /healthz`, `GET /readyz` |
| Network identity/status | `GET /v1/network/info`, `GET /v1/network/status` |
| Join challenge and enrollment | `POST /v1/participants/challenge`, `POST /v1/participants/join` |
| Submit signed protocol operations | `POST /v1/transactions` |
| List/read Spaces and Regions | `GET /v1/spaces`, `GET /v1/regions` |
| Web4 operations and summary | `POST /v1/web4/operations`, `GET /v1/web4/summary` |
| Read an Entity/Person | `POST /v1/web4/read/entities/{id}`, `POST /v1/web4/read/persons/{id}` (signed READ request) |
| Ledger page and replay | `GET /v1/ledger/events?limit=100&offset=0`, `GET /v1/ledger/replay` |
| Event stream | `GET /v1/ws` (WebSocket) |

The `/v1/spaces` and `/v1/regions` routes are read endpoints. Writes go through a signed `NetworkOperation` on `POST /v1/transactions`; Web4 operations can also be submitted to the Web4-specific operation endpoint. No unsigned write endpoint is exposed.

## 6. Move from local development to a public network

Do not point a development identity at a Live network. Obtain the target network's official network ID, shared genesis, protocol-compatible node configuration, bootstrap multiaddresses and joining instructions from its operators. For a new deployment, follow [Run a Node](RUN_A_NODE.md) and the [Live Deployment Runbook](../operations/LIVE_DEPLOYMENT.md).

A public Live network requires four distinct active signers with independent operators/failure domains, a configured and approved drain policy, public DNS and P2P reachability, TLS, monitoring, secure backup/restore and incident response. The repository's one-host Compose topology is staging only.

## 7. Test before proposing a change

~~~bash
cargo fmt --check --package vnetworkx
cargo check --workspace --all-targets --all-features
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
node --test tests/cross_language/sdk_parity.test.mjs
~~~

Do not weaken CI to get a green build. Add transition, validation, replay, security and SDK parity tests for new protocol operations.
