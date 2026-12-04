# Evechain Go SDK (`github.com/evechain/core/sdks/go`)

## Overview

The Go SDK (`sdks/go`) uses pure Go standard library (`crypto/ed25519`, `net/http`, RFC 6455 `net` WebSocket client) paired with a byte-exact BLAKE3 implementation (`blake3.go`) and deterministic canonical JSON serializer (`canonical.go`) verified via `tests/cross_language/run_parity.sh`.

## Live Workflow (`examples/go/main.go`)

```bash
EVECHAIN_ENDPOINT=http://127.0.0.1:18082 \
EVECHAIN_EVECHAIN_ID=vector-devnet-1 \
go -C examples/go run .
```

## Core Methods
- `evechain.GenerateIdentity(label)` — creates separate Ed25519 `ParticipantKey` and `NodeKey`.
- `client.Connect()` — checks `/v1/network/info` compatibility.
- `client.Join(scopes)` — dual-signed challenge-response network participation join.
- `client.SubmitProgram(fileName, source, modules)` / `client.SubmitVxFile(path)` — resolves `.vdx` imports, computes BLAKE3 hashes, signs, and submits `.vx` program to BFT consensus.
- `client.VerifyReconstruction(kind, id)` — validates deterministic event-sourced entity reconstruction.

## Durable request nonces

Use `client.ReserveNonce()` when managing request envelopes directly; it returns an error if it cannot persist the reservation. `SubmitProgram` uses this path automatically. The default counter is stored per network and participant under `~/.evechain/nonces`. Set `client.NonceStorePath` to use a custom file. `NextNonce()` remains as a compatibility wrapper and panics on persistence failure; new code should use `ReserveNonce()`.
