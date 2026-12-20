# Developer quickstart

This guide is for application developers who want to use an existing Evechain network. **You do not need to clone Core, install Rust, run a node or download the ledger to use an SDK.**

## 1. Obtain network access details

Ask the network operator for the HTTPS API endpoint, exact network ID and profile, supported protocol release, membership scopes required by your application, and the procedure for obtaining any additional Wallet or Entity authority.

Never guess the network ID or substitute a local sandbox endpoint for a production endpoint.

## 2. Install an SDK

The currently versioned package examples are for 0.2.0.

| Language | Package | Install |
|---|---|---|
| TypeScript | @evechain/ts-sdk | npm install @evechain/ts-sdk@0.2.0 |
| JavaScript | @evechain/sdk | npm install @evechain/sdk@0.2.0 |
| Python | evechain-sdk | python -m pip install evechain-sdk==0.2.0 |
| Go | github.com/evechain/core/sdks/go | go get github.com/evechain/core/sdks/go@v0.2.0 |
| Rust | evechain-sdk | cargo add evechain-sdk@0.2.0 |

The SDK uses the network's API. Installing a package does not create a node, enroll a participant or grant a capability.

## 3. Connect and request membership

TypeScript example:

```ts
import { ClientIdentity, EvechainClient } from "@evechain/ts-sdk";

const endpoint = process.env.EVECHAIN_ENDPOINT;
const networkId = process.env.EVECHAIN_NETWORK_ID;

if (!endpoint || !networkId) {
  throw new Error("EVECHAIN_ENDPOINT and EVECHAIN_NETWORK_ID are required");
}

const identity = ClientIdentity.generate("example-service");
const client = new EvechainClient(endpoint, identity, networkId);

const network = await client.connect();
const participant = await client.join(["NETWORK"]);

console.log(network.network_id, participant);
```

connect() checks the remote protocol version and expected network ID. join() performs the participant challenge-response flow. The operator may need to approve or grant scopes before the participant can perform scoped operations.

This example creates keys in memory and is suitable only as a starting point. Persist the participant and node identity material securely and reconstruct the same identity after restart. Do not create a different identity every time the application starts. See [Identity and key custody](IDENTITY_AND_KEY_CUSTODY.md).

## 4. Submit operations and programs

Use the SDK's typed methods or generic signed operation method for protocol writes. Hierarchy creation, wallet-key management, token operations, contracts, loans, Web4 operations and DeEco actions are represented by the NetworkOperation enum. Its exact variants and payloads are documented in the [operation reference](../reference/OPERATIONS.md).

For multi-step deterministic source programs, use .vx files and the pinned Evebook compiler. Reusable declarative modules use .vdx; imports are content-pinned and bundled with the submission. See [Evebook and Vector Language](../language/README.md).

For token-vector semantics, DeEco operations, borrowing-power reads and the current maturity of the wider resource economy, see the [economic model guide](../economy/README.md). The guide distinguishes transaction paths supported by Core from type definitions and transport scaffolding that are not yet executable.

A successful HTTP response can mean the request has been admitted or staged; it does not by itself establish finality. Read the transaction/program status and verify the returned certificate and state root where the application requires independent confirmation. Do not blindly retry an uncertain write with a new nonce.

## 5. Build an Agent application

Core implements network-side Person, Entity and Agent records, Agent key enrollment, Entity assignments and capability enforcement. The separate [Evechain Bots](https://github.com/Evechain/bots) project provides the device-side Agent runtime, model adapters, local memory and host/tool integration.

A model response is untrusted application input. The network authorizes an Agent by its enrolled key, assignment and capability grants, not by the model's intention or the tool it claims to have called.

## 6. Run a node only when you need to

An application participant does not need to operate a node. To provide network infrastructure, obtain the exact shared genesis and operator-approved configuration and run the release evechain-node image/binary. Generate your own node identity locally; do not ask for another operator's private identity. A full node or bootstrap seed is not automatically a consensus signer.

See [Run a node](RUN_A_NODE.md) and the [node configuration reference](../operations/NODE_CONFIGURATION.md).

## 7. Develop Core or run the local sandbox

A source checkout is for contributors and protocol integration testing:

```sh
git clone https://github.com/Evechain/core.git
cd core

cargo build --workspace
./scripts/sandbox-up.sh
./scripts/health-check.sh
```

The sandbox creates four local signer nodes on vector-sandbox-1 and uses loopback API endpoints http://127.0.0.1:18081 through http://127.0.0.1:18084. It is local development infrastructure, not Beta or Live. Stop it with:

```sh
./scripts/sandbox-down.sh
```

## 8. Validate a Core change

The required matrix is defined by .github/workflows/ci.yml. At minimum, run the Rust workspace checks and relevant language/compiler or cross-SDK checks for the area you changed. See [Contributing](../../CONTRIBUTING.md); do not treat an incomplete local run as a passing CI result.
