# TypeScript SDK

The official TypeScript client is published as @evechain/ts-sdk from sdks/typescript. The package publishes compiled ESM JavaScript and TypeScript declaration files; application consumers do not need a TypeScript runtime.

## Install

```sh
npm install @evechain/ts-sdk@0.2.0
```

Node.js 20 or newer is required by the package manifest.

## Connect

```ts
import { ClientIdentity, EvechainClient } from "@evechain/ts-sdk";

const endpoint = process.env.EVECHAIN_ENDPOINT;
const networkId = process.env.EVECHAIN_NETWORK_ID;

if (!endpoint || !networkId) {
  throw new Error("EVECHAIN_ENDPOINT and EVECHAIN_NETWORK_ID are required");
}

const identity = ClientIdentity.generate("typescript-service");
const client = new EvechainClient(endpoint, identity, networkId);

const network = await client.connect();
const participant = await client.join(["NETWORK"]);

console.log(network.network_id, participant);
```

connect() verifies the remote protocol version and expected network ID. join() performs the participant challenge-response handshake. Persist the identity securely and reconstruct it after restart; generating a new one creates a different identity.

## Browser entry point

Use the browser subpath to avoid Node transports:

```ts
import {
  BrowserEvechainClient,
  generateBrowserKeypair,
} from "@evechain/ts-sdk/browser";
```

Browser writes rely on Web Crypto Ed25519 and Web Locks. Durable browser nonce state is local to the origin and browser profile. It is not a shared store for server-side workers or multiple devices.

## Typed operations and Agent signers

The client exports protocol types and generic signed operation methods. Use the generic operation interface for supported NetworkOperation variants even when a convenience method has not been added. For a separately enrolled Agent, provide its public key and a NetworkOperationSigner signing callback. Core still validates key enrollment, actor authority, scope, capabilities, operation rules and consensus.

## Nonce and numeric handling

Node-side nonce reservations are persisted per network and actor. Keep the nonce store with the same identity and do not roll it back. Multiple writers sharing one identity need a shared concurrency-safe allocator.

The current JavaScript/TypeScript JSON paths reject unsafe integers. Use Rust, Python or Go for values greater than Number.MAX_SAFE_INTEGER until the JS/TS SDK has a lossless integer transport.

## Build and parity checks

```sh
bun install --frozen-lockfile
./node_modules/.bin/tsc -p sdks/typescript/tsconfig.json --noEmit
bun tests/cross_language/verify_parity.ts
```

Source: sdks/typescript/. Runnable example: examples/typescript/workflow.ts. Browser entry: sdks/typescript/src/browser.ts.
