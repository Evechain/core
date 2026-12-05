# Evechain JavaScript SDK

Official JavaScript client for connecting applications and agents to an Evechain node.

The package ships a Node.js client and a browser-native client. It uses native Node crypto in Node.js and Web Crypto in browsers.

## Install

~~~sh
npm install @evechain/sdk
~~~

## Node.js

~~~js
import { ClientIdentity, EvechainClient } from "@evechain/sdk";

const endpoint = process.env.EVECHAIN_ENDPOINT ?? "http://127.0.0.1:8080";
const networkId = process.env.EVECHAIN_NETWORK_ID ?? "your-network-id";

const identity = ClientIdentity.generate("application");
const client = new EvechainClient(endpoint, identity, networkId);

const network = await client.connect();
console.log(network.network_id, network.protocol_version);

await client.join(["NETWORK", "SPACE", "REGION", "WALLET", "TOKEN"]);
const submission = await client.submitVxFile("./program.vx");
console.log(submission);
~~~

## Browser

Import the explicit browser entry point. It uses Web Crypto and browser WebSocket APIs rather than Node built-ins.

~~~ts
import {
  BrowserEvechainClient,
  generateBrowserKeypair,
} from "@evechain/sdk/browser";
~~~

The browser client uses origin-local storage and the Web Locks API for durable nonce reservations. Browser storage is not shared with server-side Node processes, other browser profiles or other devices.

## What the client exposes

Canonical JSON and BLAKE3 helpers, Ed25519 identity and request signing, protocol-version/network checks, challenge-response participant onboarding, .vx/.vdx import bundling and submission, signed operation submission, wallet and transfer approvals, Web4 entity/agent operations, read/query helpers, ledger proofs and reconstruction verification, and WebSocket event subscriptions.

The SDK does not override network policy. The node validates signatures, scopes, capabilities, nonces, operation semantics and consensus before accepting a write. A successful HTTP response is not a substitute for checking finality or the relevant proof.

## Runtime and documentation

- Node.js 20 or newer.
- Modern browsers with Web Crypto Ed25519 and Web Locks support for browser writes.
- [SDK guide](https://github.com/Evechain/core/blob/main/docs/sdk/JAVASCRIPT.md)
- [Developer quickstart](https://github.com/Evechain/core/blob/main/docs/DEVELOPER_QUICKSTART.md)
- [HTTP API reference](https://github.com/Evechain/core/blob/main/docs/API.md)
- [Source and examples](https://github.com/Evechain/core/tree/main/sdks/javascript)

License: MIT OR Apache-2.0, as declared in package metadata.
