# HTTP and WebSocket API

The network API is served by the node runtime. Route registration is defined in crates/evechain-api/src/server.rs; handlers live under crates/evechain-api/src/routes/. Protocol request and response models are defined in crates/evechain-types and crates/evechain-core.

**Use the API embedded in evechain-node for network RPC.** The standalone evechain-api executable is a detached API/language service without an attached consensus backend; its ledger routes cannot commit network state and return NODE_UNATTACHED. Do not deploy the standalone API image as a replacement for a network node.

Replace BASE_URL with the HTTPS endpoint supplied by the network operator. The local sandbox node 1 listens at http://127.0.0.1:18081.

## Route inventory

| Method | Path | Purpose |
|---|---|---|
| GET | /health, /healthz | Liveness |
| GET | /readyz | Readiness |
| GET | /metrics | Prometheus metrics |
| GET | /v1/network/info | Network ID, profile and protocol compatibility |
| GET | /v1/network/status | Network height, state root, peers, consensus and storage state |
| GET | /v1/nodes | Local node, registered nodes and observed peers |
| GET | /v1/nodes/{node_id} | Read node record |
| GET | /v1/nodes/{node_id}/status | Node health/status |
| POST | /v1/nodes/connect | Ask the local node to dial a P2P multiaddress |
| POST | /v1/participants/challenge | Issue a time-limited participant join challenge |
| POST | /v1/participants/join | Submit the signed participant/node join proof |
| POST | /v1/participants/scope | Manage participant scope, revocation or reinstatement |
| GET | /v1/participants/{participant_id} | Read participant record |
| GET | /v1/participants/{participant_id}/scope | Read participant scope |
| POST | /v1/language/parse | Parse source |
| POST | /v1/language/compile | Compile source and supplied modules |
| POST | /v1/language/validate | Validate source |
| POST | /v1/programs/submit | Submit signed .vx/.vdx source |
| GET | /v1/programs/{program_id} | Read program submission/result |
| GET | /v1/programs/{program_id}/status | Read program lifecycle status |
| GET | /v1/spaces, /v1/spaces/{space_id} | List/read Spaces |
| GET | /v1/regions, /v1/regions/{region_id} | List/read Regions |
| GET | /v1/wallets, /v1/wallets/{wallet_id} | List/read Wallets |
| POST | /v1/wallets/keys | Authorize, revoke or rotate a Wallet key |
| POST | /v1/wallets/policy | Update Wallet receive policy |
| GET | /v1/tokens, /v1/tokens/{token_id} | List/read Tokens |
| GET | /v1/tokens/{token_id}/supply | Read/verify Token supply |
| POST | /v1/transactions | Submit a signed NetworkOperation |
| GET | /v1/transactions/{transaction_id} | Read transaction receipt/status |
| GET/POST | /v1/contracts | List contracts; create/execute through POST |
| GET | /v1/contracts/{contract_id} | Read contract |
| GET/POST | /v1/loans | List loans; create/execute through POST |
| GET | /v1/loans/{loan_id} | Read loan |
| GET | /v1/loans/borrowing-power/{wallet_id}/{token_id} | Calculate AuthRatio and remaining unsecured capacity for a wallet/token pair |
| GET | /v1/deeco | List DeEco economies |
| GET | /v1/deeco/{economy_id} | Read DeEco economy |
| GET | /v1/deeco/{economy_id}/report | Read economy report |
| POST | /v1/web4/operations | Submit signed Web4 operations |
| GET | /v1/web4/summary | Read the public Web4 summary |
| POST | /v1/web4/read/entities/{entity_id} | Signed Entity read |
| POST | /v1/web4/read/persons/{person_id} | Signed Person/personal-Entity read |
| GET | /v1/ledger/events | Read a bounded ledger event page |
| GET | /v1/ledger/proofs | Read ledger proof reports |
| GET/POST | /v1/ledger/replay | Verify replay equivalence |
| GET | /v1/consensus/status | Read consensus round, proposer and quorum state |
| GET | /v1/consensus/certificates | List quorum certificates |
| GET | /v1/consensus/equivocations | Read equivocation evidence |
| POST | /v1/reconstruction/verify | Verify deterministic entity reconstruction |
| GET | /v1/explorer/network | Explorer network summary |
| GET (WebSocket) | /v1/ws | Subscribe to live event notifications |

The route table reflects the current server router. Typed request schemas and operation field requirements remain defined in source; see the [protocol operation reference](OPERATIONS.md).

## Signed operations

The recommended write interface is the language SDK. It builds the signed request envelope containing:

- request_id — a unique replay-protected request identifier;
- network_id — the exact target network;
- actor_pubkey — the public key of the participant or enrolled Agent actor;
- nonce — the actor's monotonically increasing network nonce;
- timestamp_ms — signed request timestamp;
- signature — Ed25519 signature over the canonical request fields and operation; and
- operation — the typed NetworkOperation value.

Do not put the actor signature inside the operation payload. The SDK constructs canonical signing bytes; an implementation that signs a different serialization will be rejected. The participant join flow is a separate challenge-response request and must include the signed challenge material expected by the route.

A successful HTTP response is not necessarily finality. Query transaction/program status and verify the consensus certificate and state root when required by the application. If a write times out, query the original request/transaction status before attempting a new write.

## Borrowing-power assessment

```http
GET /v1/loans/borrowing-power/{wallet_id}/{token_id}
```

This read-only route calculates a `BorrowingPower` response from the node's current committed ledger snapshot. It includes:

- `available_balance`, `incoming_flow_90d` and `outgoing_flow_90d`;
- `auth_ratio_bps` and `auth_confidence_bps`;
- `maximum_unsecured_principal`, `existing_unsecured_exposure` and `available_unsecured_capacity`;
- `calculated_at_ms`.

The score is scoped to the wallet and token in the path. The response is a capacity calculation, not a loan offer or reservation of lender liquidity. Creating a loan still goes through the signed loan operation and normal authorization, collateral, balance and consensus checks. There is no separate public AuthRatio-profile route in this API version.

See [AuthRatio and credit](../economy/AUTHRATIO_AND_CREDIT.md) for the inputs and calculation.

## Program submissions

POST /v1/programs/submit accepts a SubmitProgramRequest containing source bytes, filename, module source map, actor key, network ID, request ID, nonce, signature and execution parameters. The signature binds the canonical hashes and compiler/protocol compatibility fields. The compiled result is staged by Core; signers independently recompile and re-execute the source bundle before supporting the proposal. See [Program submission](../language/PROGRAM_SUBMISSION.md).

## Web4 signed reads

The public Web4 summary is limited to public registry information; it does not grant access to private Entity or Person data. The signed-read routes require a signature over the network ID, actor key, exact resource scope and timestamp under the Web4 read signature domain. Core resolves the principal and checks effective READ authority. Current Web4 v1 resource scopes are exact Entity resources.

## Ledger pagination and WebSocket delivery

Use GET /v1/ledger/events with limit and offset, for example:

```sh
curl "BASE_URL/v1/ledger/events?limit=100&offset=0"
```

The default page size is 100 and the allowed limit is 1–1,000. Responses include count, total, offset, limit, has_more and next_offset. Continue while has_more is true; do not assume the full history fits in one response.

The /v1/ws endpoint streams notifications. A client may receive a STREAM_LAGGED notice when its subscriber falls behind. Treat the stream as a notification channel, not an authoritative state store. Reconnect and reconcile from the HTTP state/events endpoints after a lag notice.

## Proposer routing

The node-to-node peer protocol can advertise the api-forward-v1 capability. When the peer and network support it, a receiving RPC node can verify the signed request and forward a write to the scheduled proposer through authenticated P2P. The proposer rechecks the request and runs the ordinary validation and consensus path. Nodes without the advertised capability are not eligible for this forwarding path.

Applications should use the stable RPC endpoint and should not pin writes to a particular signer or try to schedule proposals themselves. If no eligible proposer is reachable, the request may fail with an availability error. Query the original transaction/program status before retrying with a new nonce.

## IPFS content storage

The node can use one or more Kubo IPFS daemons for off-chain content. Configure EVECHAIN_IPFS_API_URLS with comma-separated Kubo RPC base URLs and set EVECHAIN_IPFS_UPLOAD_TOKEN before enabling writes.

- GET /v1/storage/ipfs/status reports Kubo replica health and the required replica count.
- POST /v1/storage/ipfs accepts raw application/octet-stream bytes and requires Authorization: Bearer (EVECHAIN_IPFS_UPLOAD_TOKEN). A successful response returns a CIDv1 identifier and an ipfs:// URI.
- GET /v1/storage/ipfs/{cid} retrieves content by CIDv1.

BETA/LIVE default to requiring two pinned replicas; SANDBOX defaults to one. Set EVECHAIN_IPFS_REQUIRED_REPLICAS to override. The default upload limit is 32 MiB and EVECHAIN_IPFS_MAX_UPLOAD_BYTES may lower it. IPFS content is public to anyone who knows its CID; encrypt private content before upload. Never expose the Kubo RPC API (normally port 5001) to the public internet. See the [IPFS operator guide](../developers/IPFS_STORAGE.md) for setup and the security model.

A successful Kubo pin is not a cryptographic proof of future retention and does not yet create an on-chain storage reward. Storage-provider proofs and rewards require a separate consensus-reviewed extension.

## CORS, TLS and request limits

The API server defaults to a 2 MiB request body limit, 1,200 requests per minute and a loopback bind address. The IPFS upload route has its own 32 MiB cap; other endpoints keep the normal API limit. These are server defaults; the node runtime configuration may supply values for the API instance. Default CORS origins are local Explorer development origins. Set EVECHAIN_CORS_ALLOWED_ORIGINS to an explicit comma-separated list for deployed browser clients. Wildcard origin is rejected.

Expose public API and WebSocket traffic through verified HTTPS/WSS. TLS may terminate in the node listener or an audited reverse proxy configured to forward WebSocket upgrade headers. Forwarded client-IP headers are ignored by default. To enable them, set NETWORK_TRUST_PROXY_HEADERS=true and NETWORK_TRUSTED_PROXY_CIDRS to explicit immediate-proxy source CIDRs. The ingress proxy must overwrite X-Forwarded-For with one canonical client IP; direct clients and comma-separated chains are not trusted.

Do not expose administrative operations without their required controls. Keep API secrets out of URLs, query strings, source code and logs.
