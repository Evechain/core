# JavaScript SDK

The official JavaScript client is published as @evechain/sdk from sdks/javascript. It provides a Node.js ESM client and an explicit browser build, with canonical JSON, BLAKE3, Ed25519 signing, HTTP requests, operation submission and event subscriptions.

## Install

```sh
npm install @evechain/sdk@0.2.0
```

Node.js 20 or newer is required by the package manifest.

## Node.js example

```js
import { ClientIdentity, EvechainClient } from "@evechain/sdk";

const endpoint = process.env.EVECHAIN_ENDPOINT;
const networkId = process.env.EVECHAIN_NETWORK_ID;

if (!endpoint || !networkId) {
  throw new Error("EVECHAIN_ENDPOINT and EVECHAIN_NETWORK_ID are required");
}

const identity = ClientIdentity.generate("javascript-service");
const client = new EvechainClient(endpoint, identity, networkId);

const network = await client.connect();
const participant = await client.join(["NETWORK"]);

console.log(network.network_id, participant);
```

This example generates an in-memory identity. Persist the identity securely and reconstruct the same keys after restart. The SDK's local nonce store is not a private-key keystore.

## Browser entry point

Import the explicit browser subpath to avoid Node built-ins:

```js
import {
  BrowserEvechainClient,
  generateBrowserKeypair,
} from "@evechain/sdk/browser";
```

The browser client uses Web Crypto Ed25519 and the browser WebSocket API. Durable browser nonce reservation depends on origin-local storage and the Web Locks API; writes fail closed when required platform facilities are unavailable. Browser nonce data is isolated to the origin and profile. It is not shared with Node processes or other devices.

## Sign as an Agent

The participant identity is used by default. For an enrolled Agent or another authorized actor, provide its public key and a signing callback using the SDK's NetworkOperationSigner interface. The callback may delegate to a managed key service or HSM; it should return the signature without exposing the private seed.

Core verifies that the key is enrolled and that the actor has permission for the operation. Possessing a key does not grant an Entity capability or Wallet permission.

## Durable nonces

The Node.js client persists nonce reservations per network and actor under the user's home directory by default. A custom store path can be supplied to the client. The file is protected with locking and atomic replacement so a lost HTTP response does not lead to nonce reuse after restart.

Do not put nonce files in a shared source repository or delete them while continuing to use the same identity. Browser storage is origin-scoped and has separate lifecycle/backup concerns.

## Numeric limits

JavaScript numbers cannot represent every unsigned 128-bit protocol amount exactly. The current client rejects unsafe integer values rather than signing a rounded value. Use Rust, Python or Go for protocol amounts above Number.MAX_SAFE_INTEGER until a lossless transport is provided. Avoid converting such values to floating point or strings unless the field's schema explicitly requires a string.

## Development

The package source is under sdks/javascript. Browser entry is browser.js. The runnable example is examples/javascript/workflow.mjs. Use the cross-language parity tests under tests/cross_language when modifying canonical serialization or signatures.
