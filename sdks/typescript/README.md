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
- [Developer quickstart](https://github.com/Evechain/core/blob/main/docs/DEVELOPER_QUICKSTART.md)
- [HTTP API reference](https://github.com/Evechain/core/blob/main/docs/API.md)
- [Source and examples](https://github.com/Evechain/core/tree/main/sdks/typescript)

License: MIT OR Apache-2.0, as declared in package metadata.
