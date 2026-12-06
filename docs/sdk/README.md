# Evechain SDKs

Use a Core SDK to connect an application to an existing Evechain network. You do not need to clone this repository, build Core, run a local validator or download the network ledger. The client communicates with an API endpoint supplied by the network operator.

Obtain the network's HTTPS RPC endpoint and exact network ID, then install the SDK for your language.

| Language | Package / module | Install |
|---|---|---|
| Rust | evechain-sdk | `cargo add evechain-sdk@0.2.0` |
| JavaScript | @evechain/sdk | `npm install @evechain/sdk@0.2.0` |
| TypeScript | @evechain/ts-sdk | `npm install @evechain/ts-sdk@0.2.0` |
| Python | evechain-sdk | `python -m pip install evechain-sdk==0.2.0` |
| Go | github.com/evechain/core/sdks/go | `go get github.com/evechain/core/sdks/go@v0.2.0` |

## Connect

TypeScript example:

    import { ClientIdentity, EvechainClient } from "@evechain/ts-sdk";

    const identity = ClientIdentity.generate("my-application");
    const client = new EvechainClient(
      process.env.EVECHAIN_ENDPOINT!,
      identity,
      process.env.EVECHAIN_NETWORK_ID!,
    );

    const network = await client.connect();
    const participant = await client.join(["NETWORK"]);

    console.log({ network: network.network_id, participant });

Use the endpoint and network ID supplied by the operator. `ClientIdentity.generate()` creates a new identity in memory; it is not a persistent keystore. Store participant/node key material in an operating-system credential store, KMS or HSM, then reconstruct the identity with the SDK's `fromKeys` / `from_keys` / `IdentityFromKeys` method. Do not serialize raw identity objects to plaintext JSON. The Rust SDK additionally supports Core's Argon2id/AES-256-GCM encrypted key envelope. See [Identity and key custody](../developers/IDENTITY_AND_KEY_CUSTODY.md). Membership, scopes and operations are checked by Core. SDK installation does not confer network authority.

## Build Agent applications with Evechain Bots

[Evechain/bots](https://github.com/Evechain/bots) is the separately maintained Agent runtime and developer integration project. Its TypeScript workspace provides Agent runtime, model adapters, encrypted device-local state, device-tool integration, mobile host components and signed Web4 network integration.

Install the published Bots SDK:

    npm install @evechain/bots-sdk@0.0.2

Core owns network identity, Entity/Agent records, assignments, capabilities, transaction validation and ledger finality. Bots owns device-side Agent execution, model integration, local memory and host integration. Model output remains untrusted input and cannot grant network authority. Check the [Bots repository](https://github.com/Evechain/bots) for current package versions and language SDK feature coverage.

## Core SDK guides

- [Rust](RUST.md)
- [JavaScript](JAVASCRIPT.md)
- [TypeScript](TYPESCRIPT.md)
- [Python](PYTHON.md)
- [Go](GO.md)

Runnable Core integration examples are under `examples/{rust,javascript,typescript,python,go}/`. Node software is optional for application participation. See [Run a node](../developers/RUN_A_NODE.md) for infrastructure setup. Release publication details are in [SDK releases](RELEASING.md).
