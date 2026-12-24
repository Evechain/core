# Go SDK

The official Go client is published as module github.com/evechain/core/sdks/go. The module targets Go 1.22 and uses the Go standard library for HTTP, Ed25519, canonical JSON and WebSocket transport.

## Install

```sh
go get github.com/evechain/core/sdks/go@v0.2.0
```

## Connect

The runnable workflow is under examples/go:

```sh
EVECHAIN_ENDPOINT=http://127.0.0.1:18081 \\
EVECHAIN_NETWORK_ID=vector-sandbox-1 \\
go -C examples/go run .
```

It demonstrates generating a client identity, checking the remote network/protocol, joining with challenge-response, signing and submitting operations/programs, and verifying reconstruction.

The endpoint and network ID above are local sandbox examples, not public network defaults. Use values provided by the operator.

## Identity and actor signing

The Go SDK derives separate participant and node Ed25519 identities. The participant key signs participant requests; the node key identifies the node side of the join flow. Consensus signer, Wallet and Agent keys have separate authority and enrollment rules.

Use the SDK's actor signer interface when submitting as an Agent or another actor. The actor public key must be enrolled and authorized by Core; do not embed the private key in a source file or build artifact.

## Durable nonce reservations

ReserveNonce and ReserveNonceFor persist a nonce before returning it. The default store is per network and actor under the user's home directory. Prefer the error-returning reservation methods. The legacy NextNonce convenience wrapper panics when a safe durable reservation cannot be made.

Do not delete or roll back nonce files while continuing to use the identity. Multiple writers need one shared concurrency-safe nonce allocator.

## Development

```sh
go -C sdks/go test ./...
go -C sdks/go build ./...
go -C examples/go build ./...
```

Source: sdks/go/. Runnable example: examples/go/. Cross-language tests: tests/cross_language/.
