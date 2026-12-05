# Developer Quickstart

This guide starts a disposable local network, connects a client and runs the Explorer. It does not create a public network or authorize a production signer.

## 1. Prepare the tools

For this workflow, install Rust stable with rustfmt and clippy, Node.js 22 and Bun. Python 3 and Go are needed when running the full cross-language checks.

Clone the repository:

~~~bash
git clone https://github.com/Evechain/core.git
cd core
~~~

## 2. Start the four-node Sandbox

~~~bash
./scripts/sandbox-up.sh
./scripts/health-check.sh
~~~

The script builds the node and CLI binaries, creates four local node identities, creates one shared Sandbox genesis and starts four signer nodes on loopback interfaces. It writes runtime files into its managed sandbox directory, .sandbox by default.

Check the first node:

~~~bash
curl -fsS http://127.0.0.1:18081/healthz
curl -fsS http://127.0.0.1:18081/v1/network/info
curl -fsS http://127.0.0.1:18081/v1/network/status
~~~

The four local API ports are 18081 through 18084. The exact network ID can be changed with the NETWORK_ID environment variable before starting the script.

To stop the network:

~~~bash
./scripts/sandbox-down.sh
~~~

Do not set SANDBOX_CLEAN=1 or change SANDBOX_DIR unless you understand which directory the script owns. It intentionally refuses to remove unmanaged data.

## 3. Connect with the TypeScript SDK

The SDK source is in sdks/typescript. The following example creates an in-memory identity, connects to the first local node and enrolls a participant:

~~~ts
import { ClientIdentity, VectorNetworkClient } from "./sdks/typescript/src/index.js";

const identity = ClientIdentity.generate("developer-example");
const client = new VectorNetworkClient(
  process.env.VNETWORK_ENDPOINT || "http://127.0.0.1:18081",
  identity,
  process.env.VNETWORK_NETWORK_ID || "vector-sandbox-1",
);

const network = await client.connect();
const membership = await client.join(["NETWORK"]);

console.log({
  network: network.network_id,
  membership,
});
~~~

This example intentionally generates a new identity in memory. A real application must persist and recover its identity securely rather than generating a new participant on every restart. The SDK provides encrypted identity envelopes and durable nonce handling; see the [TypeScript SDK guide](../sdk/TYPESCRIPT.md).

Enrollment uses a challenge-response flow. The participant and node identities are separate and both sign the join payload. The network may require specific scope authorizations; do not assume a join request can grant itself governance privileges.

## 4. Create network objects

SDK helpers submit signed operations through the regular API and consensus path. They do not bypass protocol authorization.

A Space is a network-governed object. Creating one requires the appropriate network governance authority. A Region must refer to an already committed parent Space and requires the relevant parent-Space or delegated Region authority. Wallets, tokens, contracts and Web4 objects have their own operation preconditions.

Use an actual committed identifier returned by a successful receipt; do not copy placeholder IDs from an example. Check transaction or program status and finality before building further operations on the result.

The [Vector Language examples](../../examples/vector-language/) demonstrate source workflows. The [Web4 Protocol Foundation](../web4/WEB4_PROTOCOL_FOUNDATION.md) explains the Entity/Agent capability model.

## 5. Run the Explorer

Keep the Sandbox running. In another terminal, from the repository root:

~~~bash
bun install --frozen-lockfile
export VNETWORK_API_URL=http://127.0.0.1:18081
bun run dev
~~~

Open http://localhost:3000. The app runs as a Next.js Explorer and uses a server-only proxy to query the Rust API. It is not a node, signer or independent state store.

## 6. Inspect the API and ledger

Useful endpoints include:

~~~bash
curl -fsS http://127.0.0.1:18081/v1/consensus/status
curl -fsS 'http://127.0.0.1:18081/v1/ledger/events?limit=20&offset=0'
curl -fsS http://127.0.0.1:18081/v1/web4/summary
~~~

The API route inventory and security model are in the [HTTP API reference](../reference/HTTP_API.md).

## 7. Run checks before changing code

Start with the focused package tests, then run the broader checks relevant to the change. The full commands used by CI are in [Contributing](../../CONTRIBUTING.md). The multi-node acceptance test is:

~~~bash
bash tests/multi_node/run_multi_node_acceptance.sh
~~~

## Where to go next

- [Architecture](../../ARCHITECTURE.md) for source ownership and state flow.
- [Run a Node](RUN_A_NODE.md) to join an operator-provisioned network.
- [SDK guides](../sdk/README.md) for the other supported client languages.
- [Configuration](../operations/CONFIGURATION.md) for node and service settings.
- [Security](../../SECURITY.md) before handling keys or exposing services.

A local Sandbox is not a public Beta or Live network. Do not reuse its keys, genesis, drain policy or storage directory for production.
