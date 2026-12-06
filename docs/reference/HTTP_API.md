# HTTP and WebSocket API

The network API is served by `evechain-node`. The standalone `evechain-api` executable is a detached language/health service without an attached consensus backend; its ledger routes return `503 NODE_UNATTACHED`. Do not deploy `evechain-api` or `Dockerfile.api` as a public network RPC. The production API is the API server embedded in the node runtime.

The canonical route registration is `crates/evechain-api/src/server.rs`; handlers are under `crates/evechain-api/src/routes/`. Exact request and protocol types live in `crates/evechain-core` and `crates/evechain-types`.

Replace `BASE_URL` with the HTTPS RPC endpoint supplied by the network operator. Local sandbox node 1 uses `http://127.0.0.1:18081`.

## Routes

| Method | Path | Purpose |
|---|---|---|
| GET | `/health`, `/healthz` | Liveness/health |
| GET | `/readyz` | Readiness |
| GET | `/metrics` | Prometheus metrics |
| GET | `/v1/network/info` | Network ID, profile and protocol information |
| GET | `/v1/network/status` | Network height, state root, peers, consensus and storage state |
| GET | `/v1/nodes` | Local node, registered nodes and observed peers |
| GET | `/v1/nodes/{node_id}` | Node record or local node health |
| GET | `/v1/nodes/{node_id}/status` | Node health/status |
| POST | `/v1/nodes/connect` | Ask the node to dial a P2P multiaddress |
| POST | `/v1/participants/challenge` | Issue a time-limited participant join challenge |
| POST | `/v1/participants/join` | Submit a participant-and-node signed join request |
| POST | `/v1/participants/scope` | Grant/revoke scope or reinstate participant |
| GET | `/v1/participants/{participant_id}` | Read participant record |
| GET | `/v1/participants/{participant_id}/scope` | Read participant scope |
| POST | `/v1/language/parse` | Parse source |
| POST | `/v1/language/compile` | Compile source and supplied modules |
| POST | `/v1/language/validate` | Validate source |
| POST | `/v1/programs/submit` | Submit signed `.vx` or `.vdx` program |
| GET | `/v1/programs/{program_id}` | Read program and execution result |
| GET | `/v1/programs/{program_id}/status` | Read program lifecycle |
| GET | `/v1/spaces`, `/v1/spaces/{space_id}` | List or read Spaces |
| GET | `/v1/regions`, `/v1/regions/{region_id}` | List or read Regions |
| GET | `/v1/wallets`, `/v1/wallets/{wallet_id}` | List or read Wallets |
| POST | `/v1/wallets/keys` | Authorize/revoke/rotate wallet key |
| POST | `/v1/wallets/policy` | Update wallet receive policy |
| GET | `/v1/tokens`, `/v1/tokens/{token_id}` | List or read Tokens |
| GET | `/v1/tokens/{token_id}/supply` | Verify token supply |
| POST | `/v1/transactions` | Submit any signed protocol operation |
| GET | `/v1/transactions/{transaction_id}` | Read transaction receipt/status |
| GET/POST | `/v1/contracts` | List; POST accepts CreateContract/ExecuteContract |
| GET | `/v1/contracts/{contract_id}` | Read contract |
| GET/POST | `/v1/loans` | List; POST accepts CreateLoan/ExecuteLoan |
| GET | `/v1/loans/{loan_id}` | Read loan |
| GET | `/v1/deeco`, `/v1/deeco/{economy_id}` | List/read DeEco economies |
| GET | `/v1/deeco/{economy_id}/report` | Read macro report |
| POST | `/v1/web4/operations` | Submit Web4 Entity/Agent/capability operations |
| GET | `/v1/web4/summary` | Public Web4 summary |
| POST | `/v1/web4/read/entities/{entity_id}` | Signed Entity read |
| POST | `/v1/web4/read/persons/{person_id}` | Signed Person read |
| GET | `/v1/ledger/events` | Read bounded event page |
| GET | `/v1/ledger/proofs` | Verify/report ledger proofs |
| GET/POST | `/v1/ledger/replay` | Verify replay equivalence |
| GET | `/v1/consensus/status` | Consensus round, proposer and quorum |
| GET | `/v1/consensus/certificates` | Quorum certificates |
| GET | `/v1/consensus/equivocations` | Equivocation evidence |
| POST | `/v1/reconstruction/verify` | Verify entity reconstruction |
| GET | `/v1/explorer/network` | Explorer network summary |
| GET (WebSocket) | `/v1/ws` | Live event stream |

## Signed writes

The SDK is the recommended interface for writes. It constructs the signed envelope containing `request_id`, `network_id`, `actor_pubkey`, `nonce`, `timestamp_ms`, `signature` and `operation`. The signature binds the canonical operation hash and request metadata. Use a unique monotonically increasing nonce for each actor/network pair; SDK clients maintain a durable nonce counter.

The `POST /v1/participants/join` request includes the original `challenge` object as well as its ID. The SDK fetches the challenge, signs the canonical challenge data with the participant and node keys, then submits the complete challenge envelope. Do not construct this request manually unless you implement the same canonicalization and proof checks.

A successful HTTP response is not necessarily finality. A committed program/transaction should provide a final state root and consensus certificate. Check its lifecycle result and verify ledger proofs when independent verification is required. See [Protocol operations](OPERATIONS.md) for every operation name and payload schema.

## Ledger history pagination

Use `GET /v1/ledger/events?limit=100&offset=0`. The default page size is 100; allowed limits are 1–1,000. The response includes:

```json
{
  "network_id": "your-network-id",
  "height": 42,
  "count": 100,
  "total": 253,
  "offset": 0,
  "limit": 100,
  "has_more": true,
  "next_offset": 100,
  "event_history_root": "…",
  "events": []
}
```

Continue from `next_offset` while `has_more` is true. SDK methods expose this pagination directly; do not assume all ledger events fit in one response.

## Web4 private reads

The Web4 read endpoints require a signed request with a timestamp, network ID, actor public key and signature over the exact resource scope. Core checks whether that actor resolves to an authorized principal and has the active READ right. A public Web4 summary does not grant access to private Entity or Person data.

## RPC load balancing and proposer routing

Applications should connect to the stable RPC hostname; they should not pin writes to a signer URL or try to determine which signer is scheduled. On a forwarding-capable network, the receiving node verifies the request proof and routes writes to the current scheduled proposer over authenticated P2P. The proposer rechecks state, membership and authorization and runs the normal consensus path. The result is returned to the original HTTP caller.

Every participating signer/RPC node must run a compatible version and advertise `api-forward-v1`. A peer that does not advertise the capability is not eligible for forwarding. If no proposer is reachable, the write returns an availability error rather than being accepted by an arbitrary node. Do not blindly retry with a new nonce; query transaction/program status first.

## CORS, TLS and rate limits

The API applies a bounded request body and rate limiting. Configure `EVECHAIN_CORS_ALLOWED_ORIGINS` for trusted browser origins. Wildcard CORS is not accepted. Serve public endpoints through verified HTTPS/WSS using the node TLS listener or the documented reverse proxy. Never expose an administrative endpoint without its required controls.

This route inventory does not replace typed protocol schemas. The handler source in `crates/evechain-api/src/routes/` and the operation models in `crates/evechain-types` remain authoritative.
