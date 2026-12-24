# Evechain TypeScript SDK

Official strongly typed TypeScript client for Evechain. The package publishes compiled ESM JavaScript and declaration files; consumers do not need a TypeScript runtime or a build step.

## Install

~~~sh
npm install @evechain/ts-sdk
~~~

## Node.js

~~~ts
import { ClientIdentity, EvechainClient } from "@evechain/ts-sdk";

const endpoint = process.env.EVECHAIN_ENDPOINT ?? "http://127.0.0.1:8080";
const networkId = process.env.EVECHAIN_NETWORK_ID ?? "your-network-id";

const identity = ClientIdentity.generate("typescript-app");
const client = new EvechainClient(endpoint, identity, networkId);

const network = await client.connect();
console.log(network.network_id, network.protocol_version);

await client.join(["NETWORK", "SPACE", "REGION", "WALLET", "TOKEN"]);
const receipt = await client.submitVxFile("./program.vx");
console.log(receipt);
~~~

## Browser

Use the explicit browser subpath to avoid importing the Node transport into a browser bundle.

~~~ts
import {
  BrowserEvechainClient,
  generateBrowserKeypair,
} from "@evechain/ts-sdk/browser";
~~~

## Sign operations as an entity agent

The default `submitOperation` signs as the participant in `ClientIdentity`. Use `submitOperationAs` for a separately enrolled agent or external signer:

~~~ts
import type { NetworkOperationSigner } from "@evechain/ts-sdk";

const agentSigner: NetworkOperationSigner = {
  public_key_hex: process.env.EVECHAIN_AGENT_PUBLIC_KEY!,
  sign: (messageBytes) => agentKeyService.sign(messageBytes),
};

await client.submitOperationAs(
  { op: "UpdateEntityMetadata", payload: { entity_id: "ent_example", metadata: { status: "active" } } },
  agentSigner,
);
~~~

The signer callback can be backed by a managed key, HSM or remote signer. Each actor has its own durable nonce sequence. Node-side membership, authority, scopes, capability grants, signatures and consensus remain authoritative. The browser entry point exposes the same signer interface.

The public `getJson` and `postJson` methods also allow applications to access any node HTTP endpoint, while generic signed operations support protocol operations that do not yet have a dedicated convenience method.

## SDK capabilities

The package exports typed protocol models and canonical signing helpers alongside Node and browser clients. The clients cover network discovery and status, participant onboarding, signed operations, .vx/.vdx submission and module bundling, wallet and transfer approvals, Web4 entity/agent/capability operations, ledger and reconstruction proofs, and WebSocket event subscriptions. Consult the exported types and client methods for the exact interfaces included in the tagged release.

Every write remains subject to node-side protocol validation, authorization and consensus. Use an operator-provided endpoint and network ID; the SDK does not grant network permissions by itself.

## Build from source

~~~sh
npm install
npm run build
~~~

The published dist directory contains ESM output, source maps and .d.ts declaration files.

## Documentation

- [SDK guide](https://github.com/Evechain/core/blob/main/docs/sdk/TYPESCRIPT.md)
- [Developer quickstart](https://github.com/Evechain/core/blob/main/docs/developers/QUICKSTART.md)
- [HTTP API reference](https://github.com/Evechain/core/blob/main/docs/reference/HTTP_API.md)
- [Source and examples](https://github.com/Evechain/core/tree/main/sdks/typescript)

License: MIT OR Apache-2.0, as declared in package metadata.
