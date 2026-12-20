# Evechain Go SDK

The Go module provides a standard-library client for Evechain nodes. It uses Go Ed25519, deterministic canonical JSON and the SDK's byte-compatible BLAKE3 implementation.

## Install

~~~sh
go get github.com/evechain/core/sdks/go@v0.2.0
~~~

Replace the version with the release you are using. The release workflow creates the required submodule tag sdks/go/vX.Y.Z at the same commit as the main release tag.

## Connect and join

~~~go
package main

import (
    "fmt"
    "log"
    "os"

    evechain "github.com/evechain/core/sdks/go"
)

func main() {
    endpoint := os.Getenv("EVECHAIN_ENDPOINT")
    networkID := os.Getenv("EVECHAIN_NETWORK_ID")

    identity, err := evechain.GenerateIdentity("go-application")
    if err != nil {
        log.Fatal(err)
    }

    client := evechain.NewClient(endpoint, identity, networkID)
    info, err := client.Connect()
    if err != nil {
        log.Fatal(err)
    }
    fmt.Println(info.NetworkID, info.ProtocolVersion)

    if _, err := client.Join([]string{"NETWORK", "SPACE", "REGION", "WALLET", "TOKEN"}); err != nil {
        log.Fatal(err)
    }

    receipt, err := client.SubmitVxFile("./program.vx")
    if err != nil {
        log.Fatal(err)
    }
    fmt.Println(receipt)
}
~~~

## Sign operations as an entity agent

The default `SubmitOperation` signs as the participant in `ClientIdentity`. Use `SubmitOperationAs` to select an enrolled agent key or connect an HSM/remote signer:

~~~go
agentKey, err := evechain.KeypairFromPrivateHex("agent", os.Getenv("EVECHAIN_AGENT_PRIVATE_SEED"))
if err != nil {
    log.Fatal(err)
}
receipt, err := client.SubmitOperationAs(
    map[string]any{"op": "UpdateEntityMetadata", "payload": map[string]any{
        "entity_id": "ent_example",
        "metadata": map[string]any{"status": "active"},
    }},
    agentKey.PublicKeyHex,
    agentKey.Sign,
)
if err != nil {
    log.Fatal(err)
}
fmt.Println(receipt)
~~~

The signer callback can be replaced with a hardware or remote signing function. Each actor uses an independent durable nonce sequence. The node validates the actor's enrollment, authority, scopes, capability grants, signature and consensus result.

Use the public `GetJSON` and `PostJSON` methods for any node HTTP endpoint, and `SubmitOperation` / `SubmitOperationAs` for generic protocol operations.

## Capabilities

Identity derivation and Ed25519 signing, canonical payload helpers, network compatibility checks, dual-signed challenge-response participant onboarding, signed operation submission, .vx/.vdx module loading and submission, Web4 entity/agent and capability methods, wallet/transfer approvals, network and ledger queries, proof/reconstruction helpers, and WebSocket event streaming. The exact public method set is documented by the exported Go API.

The client remains subject to protocol rules. The server validates the actor, signature, nonce, capabilities and operation before consensus.

## Durable nonces

Use ReserveNonce() for code that constructs signed requests directly. It persists the reservation under ~/.evechain/nonces and reports persistence errors. Standard client writes use durable reservations automatically.

- [SDK guide](https://github.com/Evechain/core/blob/main/docs/sdk/GO.md)
- [Developer quickstart](https://github.com/Evechain/core/blob/main/docs/developers/QUICKSTART.md)
- [Source and examples](https://github.com/Evechain/core/tree/main/sdks/go)

License: MIT OR Apache-2.0, as declared in package metadata.
