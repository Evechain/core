# HTTP and WebSocket API

The network API is served by the node runtime. Route registration is in `crates/evechain-api/src/server.rs`; handlers are under `crates/evechain-api/src/routes/`. Shared request/response types are defined in `crates/evechain-types` and `crates/evechain-core`.

**Use the API embedded in `evechain-node` for network RPC.** The standalone `evechain-api` executable has no attached consensus backend and cannot commit network state.

Replace `BASE_URL` with the HTTPS endpoint provided by the operator. Local sandbox node 1 listens at `http://127.0.0.1:18081`.

## Important routes

| Method | Path | Purpose |
|---|---|---|
| GET | `/health`, `/healthz` | Liveness. |
| GET | `/readyz` | Readiness. |
| GET | `/metrics` | Prometheus metrics. |
| GET | `/v1/network/info` | Network ID, profile and protocol compatibility. |
| GET | `/v1/network/manifest` | Public network manifest. |
| GET | `/v1/network/status` | Height, state root, peers, consensus and storage status. |
| GET | `/v1/nodes` | Local node, registered nodes and observed peers. |
| GET | `/v1/nodes/{node_id}` | Read node record. |
| GET | `/v1/nodes/{node_id}/status` | Read node status. |
| POST | `/v1/nodes/connect` | Ask local node to dial a P2P multiaddress. |
| POST | `/v1/participants/challenge` | Issue a join challenge. |
| POST | `/v1/participants/join` | Submit signed membership proof. |
| POST | `/v1/participants/scope` | Grant, revoke or reinstate participant scope. |
| GET | `/v1/participants/{participant_id}` | Read participant record. |
| GET | `/v1/participants/{participant_id}/scope` | Read participant scope. |
| POST | `/v1/language/parse` | Parse Vector Language source. |
| POST | `/v1/language/compile` | Compile source/modules. |
| POST | `/v1/language/validate` | Validate source. |
| POST | `/v1/programs/submit` | Submit signed .vx/.vdx source. |
| GET | `/v1/programs/{program_id}` | Read program result. |
| GET | `/v1/programs/{program_id}/status` | Read program lifecycle status. |
| GET | `/v1/spaces`, `/v1/spaces/{space_id}` | List/read Spaces. |
| GET | `/v1/regions`, `/v1/regions/{region_id}` | List/read Regions. |
| GET | `/v1/wallets`, `/v1/wallets/{wallet_id}` | List/read Wallets. |
| GET | `/v1/wallets/{wallet_id}/vector` | Read token components and ResourceVector holdings. |
| POST | `/v1/wallets/keys` | Authorise, revoke or rotate wallet key. |
| POST | `/v1/wallets/policy` | Update wallet receive policy. |
| GET | `/v1/tokens`, `/v1/tokens/{token_id}` | List/read Tokens. |
| GET | `/v1/tokens/{token_id}/supply` | Read/verify token supply. |
| GET | `/v1/economy/dimensions` | List resource dimensions. |
| GET | `/v1/economy/stakes` | List stake positions. |
| GET | `/v1/economy/projections` | List projection positions. |
| GET | `/v1/economy/insurance-pools` | List insurance pools. |
| GET | `/v1/economy/insurance-coverages` | List insurance coverages. |
| GET | `/v1/economy/loan-obligations` | List loan-obligation tags. |
| POST | `/v1/transactions` | Submit signed `NetworkOperation`. |
| GET | `/v1/transactions/{transaction_id}` | Read transaction receipt/status. |
| GET/POST | `/v1/contracts` | List, create or execute contracts. |
| GET | `/v1/contracts/{contract_id}` | Read contract. |
| GET/POST | `/v1/loans` | List, create or execute loans. |
| GET | `/v1/loans/{loan_id}` | Read loan. |
| GET | `/v1/loans/auth-ratio/{wallet_id}/{token_id}` | Read AuthRatio profile. |
| GET | `/v1/loans/borrowing-power/{wallet_id}/{token_id}` | Read score/confidence-adjusted unsecured capacity. |
| GET | `/v1/deeco` | List DeEco economies. |
| GET | `/v1/deeco/{economy_id}` | Read DeEco economy. |
| GET | `/v1/deeco/{economy_id}/report` | Read derived macro report. |
| POST | `/v1/web4/operations` | Submit signed Web4 operations. |
| GET | `/v1/web4/summary` | Read public Web4 summary. |
| POST | `/v1/web4/read/entities/{entity_id}` | Signed Entity read. |
| POST | `/v1/web4/read/persons/{person_id}` | Signed Person/personal-Entity read. |
| GET | `/v1/ledger/events` | Read bounded event page. |
| GET | `/v1/ledger/proofs` | Read proof reports. |
| GET/POST | `/v1/ledger/replay` | Verify replay equivalence. |
| GET | `/v1/consensus/status` | Read consensus round/quorum status. |
| GET | `/v1/consensus/certificates` | List quorum certificates. |
| GET | `/v1/consensus/membership-history` | Read signer membership history. |
| GET | `/v1/consensus/equivocations` | Read equivocation evidence. |
| POST | `/v1/reconstruction/verify` | Verify deterministic reconstruction. |
| GET | `/v1/explorer/network` | Explorer network summary. |
| GET | `/v1/storage/ipfs/status` | Read Kubo replica health. |
| POST | `/v1/storage/ipfs` | Upload `application/octet-stream` content. |
| GET | `/v1/storage/ipfs/{cid}` | Retrieve CIDv1 content. |
| GET (WebSocket) | `/v1/ws` | Subscribe to event notifications. |

This table describes the node router, not every payload field. See [Protocol operations](OPERATIONS.md) and the relevant `evechain-types` definitions for exact schemas.

## Signed operations and finality

The SDK constructs a signed envelope with unique `request_id`, exact `network_id`, actor public key, monotonically advancing actor nonce, timestamp, signature and typed operation. The signature covers canonical request fields and the operation payload. Do not put the signature inside the operation payload or reimplement canonical bytes from a JSON library's defaults.

`POST /v1/transactions` is the general signed-operation route. Vector-economy mutations use the `VectorEconomy` operation and nested `VectorEconomyAction`. The specialised `POST /v1/loans` route accepts only `CreateLoan` and `ExecuteLoan`.

A successful HTTP response is not necessarily finality. Query the original transaction/program status and verify certificate/state-root data when required. If a write times out, check the original request before retrying with a new nonce.

## Economic read models

`GET /v1/wallets/{wallet_id}/vector` separates legacy token data from resources. It returns `currency`, `resources`, `token_components`, `resource_magnitude_base_units`, `resource_direction_bps` and an update timestamp when available. Large unsigned amounts are decimal strings to preserve precision. A missing magnitude is `null`, not zero.

`/v1/economy/dimensions`, `/stakes`, `/projections`, `/insurance-pools`, `/insurance-coverages` and `/loan-obligations` return named collections and counts. These are snapshot reads; they do not mutate state.

`GET /v1/loans/auth-ratio/{wallet_id}/{token_id}` returns score, confidence, evidence counts and flow totals. `GET /v1/loans/borrowing-power/{wallet_id}/{token_id}` returns available balance, flows, maximum unsecured principal, existing exposure and remaining capacity. Neither route reserves funds or guarantees lender liquidity.

## Programs and Web4 signed reads

`POST /v1/programs/submit` accepts a `SubmitProgramRequest` containing source, filename, module map, actor key, network ID, request ID, nonce, signature and execution parameters. Signers independently rebuild and re-execute the submitted source bundle before support. See [Program submission](../language/PROGRAM_SUBMISSION.md).

The public Web4 summary contains only public registry data. Signed Entity/Person read routes bind network ID, actor key, exact resource scope and timestamp under the Web4 read-signature domain. Core resolves the principal and checks effective READ authority.

## Pagination and WebSockets

Use `limit` and `offset` with `/v1/ledger/events`:

```sh
curl "BASE_URL/v1/ledger/events?limit=100&offset=0"
```

The default page size is 100 and the maximum is 1,000. Responses include `count`, `total`, `offset`, `limit`, `has_more` and `next_offset`.

`/v1/ws` is a notification stream, not an authoritative state store. If a subscriber receives `STREAM_LAGGED`, reconnect and reconcile from HTTP state/event routes.

## Proposer routing

Peers may advertise the `api-forward-v1` capability. When supported, a receiving RPC node can authenticate a signed request and forward it to the scheduled proposer over P2P. The proposer revalidates the request and runs the ordinary consensus path. Applications should use a stable RPC endpoint rather than choosing a signer or scheduling proposals themselves.

## IPFS, TLS and limits

IPFS integration uses Kubo RPC URLs from `EVECHAIN_IPFS_API_URLS` and an upload token from `EVECHAIN_IPFS_UPLOAD_TOKEN`. Uploads require bearer authentication and accept raw octet-stream bytes. Beta/Live default to two pinned replicas; Sandbox defaults to one. The default upload cap is 32 MiB. IPFS content is public to anyone who knows its CID; encrypt private material before upload and never expose Kubo RPC publicly.

The API defaults to a 2 MiB request-body limit, 1,200 requests per minute and loopback binding. IPFS uploads have a separate cap. Configure CORS with explicit origins; wildcard origins are rejected. Expose public traffic through verified HTTPS/WSS and trust forwarded headers only from explicit immediate-proxy CIDRs.

## Transport boundary

The current router has no completed token-transport settlement endpoint. Canonical intent/certificate types and P2P gossip do not lock source assets or credit destination balances. Do not present transport verification as a functioning bridge.
