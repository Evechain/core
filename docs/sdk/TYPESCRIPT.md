# TypeScript SDK

The TypeScript SDK is published as @evechain/ts-sdk from sdks/typescript. It provides typed protocol models, canonical serialization/signing helpers, a Node.js client and a browser-specific entry point.

## Install

    npm install @evechain/ts-sdk

## Connect to a network

    import { ClientIdentity, EvechainClient } from "@evechain/ts-sdk";

    const client = new EvechainClient(
      process.env.EVECHAIN_ENDPOINT ?? "http://127.0.0.1:18081",
      ClientIdentity.generate("typescript-application"),
      process.env.EVECHAIN_NETWORK_ID ?? "vector-sandbox-1",
    );

    const network = await client.connect();
    const participant = await client.join(["NETWORK"]);
    console.log(network.network_id, participant);

Persist identity material securely between application restarts. The endpoint and EVECHAIN_NETWORK_ID must identify the same network. Do not use the local sandbox defaults for a remote network.

## Browser

Import the browser subpath to avoid bundling Node transports:

    import { BrowserEvechainClient, generateBrowserKeypair } from "@evechain/ts-sdk/browser";

Browser writes require the platform capabilities supported by the browser SDK, including Web Crypto Ed25519 and Web Locks. Review the SDK source and browser-specific documentation for the exact support requirements.

## Development

From the repository root:

    bun install --frozen-lockfile
    bun tests/cross_language/verify_parity.ts
    ./node_modules/.bin/tsc -p sdks/typescript/tsconfig.json --noEmit

The runnable workflow is examples/typescript/workflow.ts; the full parity and Explorer checks are defined in .github/workflows/ci.yml.
