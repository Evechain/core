# Evechain SDKs

The Core SDKs connect applications to an existing Evechain network through the node's HTTP/WebSocket API. They provide identity helpers, canonical serialization, Ed25519 request signing, durable nonce reservation and typed or generic operation methods. They do not run consensus or create network authority locally.

You need an API endpoint and network ID from the operator. You do not need to clone Core, install Rust, run a node or download the ledger merely to use an SDK.

## Packages

These are the package names and versions currently declared by the repository. Use a version matching the network's protocol release; check the manifests and release notes before upgrading.

| Language | Package | Current repository version | Runtime |
|---|---|---:|---|
| Rust | evechain-sdk | 0.2.0 | Rust 2021 |
| JavaScript | @evechain/sdk | 0.2.0 | Node.js 20+; explicit browser entry |
| TypeScript | @evechain/ts-sdk | 0.2.0 | Node.js 20+; explicit browser entry |
| Python | evechain-sdk | 0.2.0 | Python 3.10+ |
| Go | github.com/evechain/core/sdks/go | 0.2.0 | Go 1.22+ |

Install the package you need:

```sh
# Rust
cargo add evechain-sdk@0.2.0

# JavaScript
npm install @evechain/sdk@0.2.0

# TypeScript
npm install @evechain/ts-sdk@0.2.0

# Python
python -m pip install evechain-sdk==0.2.0

# Go
go get github.com/evechain/core/sdks/go@v0.2.0
```

## Connect

TypeScript:

```ts
import { ClientIdentity, EvechainClient } from "@evechain/ts-sdk";

const endpoint = process.env.EVECHAIN_ENDPOINT;
const networkId = process.env.EVECHAIN_NETWORK_ID;

if (!endpoint || !networkId) {
  throw new Error("EVECHAIN_ENDPOINT and EVECHAIN_NETWORK_ID are required");
}

const identity = ClientIdentity.generate("service-name");
const client = new EvechainClient(endpoint, identity, networkId);

const network = await client.connect();
const participant = await client.join(["NETWORK"]);
```

Connection checks the remote protocol version and expected network ID. Joining uses a signed challenge-response handshake with participant and node identity material. The operator may require approval or additional scopes before writes are accepted.

The example generates an identity in process memory. Persist the same identity securely and reconstruct it after restart; a new identity is a new participant candidate. Do not serialize private keys to a public JSON file, source repository, log or model prompt.

## What the SDKs share

The clients implement the signed network request model, canonical payload construction, BLAKE3 hashing, Ed25519 signatures, network/protocol checks, membership challenge-response, signed operation submission and event/receipt reads. The published packages also expose language-specific helpers for Evebook programs, Web4 operations, wallet/transfer approvals, ledger proofs and reconstruction. Consult the language guide and exact package exports for the surface available in your chosen version.

Each write actor has its own nonce sequence on a given network. SDKs persist nonce reservations before sending a write so process restart or a lost response does not cause nonce reuse. Do not delete or roll back nonce state while using the same key. If multiple processes share an identity, provide a shared concurrency-safe nonce allocator rather than giving each process an independent local counter.

## Browser support

JavaScript and TypeScript publish explicit browser entry points. Browser writes rely on platform Web Crypto Ed25519 and Web Locks support; the browser client uses origin-local storage for durable nonce state. Browser nonce state is not shared with Node processes, other browser profiles or other devices. Browser storage does not replace a production key-management system.

## Numeric precision

Protocol amounts and vector dimensions include unsigned 128-bit values. Rust, Python and Go can represent the full integer range through their SDK data paths. The current JavaScript and TypeScript clients accept JSON numeric values and reject unsafe integers rather than silently signing a rounded value. For values above JavaScript's Number.MAX_SAFE_INTEGER, use Rust, Python or Go until a lossless JS/TS integer transport is available. Do not send a decimal string unless that exact protocol field is defined as a string.

## Generic writes and authorization

Use the SDK's generic signed operation method when a typed convenience method is not available. The node remains authoritative: it verifies the actor key, request signature, nonce, participant scope, Wallet policy, Entity capability grants and operation semantics. An SDK method is not an authorization bypass.

For an Agent actor, use the language SDK's signer-provider interface where available. The supplied public key must be enrolled as the Agent key, and the Agent must have an active assignment and relevant capability grant. The signing callback must not expose the private key.

## Language guides and examples

- [Rust](RUST.md)
- [JavaScript](JAVASCRIPT.md)
- [TypeScript](TYPESCRIPT.md)
- [Python](PYTHON.md)
- [Go](GO.md)

Runnable examples live under examples/{rust,javascript,typescript,python,go}/. Core-side request and route contracts are documented in the [HTTP API reference](../reference/HTTP_API.md) and [operation reference](../reference/OPERATIONS.md). Release automation and package publishing are described in [SDK releases](RELEASING.md).
