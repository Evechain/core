# HTTP and WebSocket API

This page inventories the HTTP and WebSocket routes registered by crates/vnetwork-api. It is a route reference, not a promise that every endpoint is available from every API process. Most network operations require a running vnetwork-node backend.

## Service modes

The API crate can be started as part of a node runtime or as a standalone executable.

- **Node-attached mode** — the API is attached to vnetwork-node and forwards network reads and writes to the node backend.
- **Standalone language-only mode** — the separate vnetwork-api binary has no attached consensus node. It reports healthy: false and ready: false and returns NODE_UNATTACHED for operations that require the ledger, peer set, storage or consensus.

For a usable network endpoint, run vnetwork-node with its API enabled. A standalone API process is not a network node and cannot commit transactions.

## Route inventory

### Service and network

| Method | Route | Purpose |
| --- | --- | --- |
| GET | /health, /healthz | Liveness/health report |
| GET | /readyz | Readiness report |
| GET | /metrics | Prometheus-formatted metrics |
| GET | /v1/network/info | Network identity and protocol information |
| GET | /v1/network/status | Current network status |

### Nodes and participants

| Method | Route | Purpose |
| --- | --- | --- |
| GET | /v1/nodes | List known nodes and peers |
| GET | /v1/nodes/{node_id} | Node details |
| GET | /v1/nodes/{node_id}/status | Node status |
| POST | /v1/nodes/connect | Request a peer connection |
| POST | /v1/participants/challenge | Issue a participant enrollment challenge |
| POST | /v1/participants/join | Submit challenge-bound participant enrollment |
| POST | /v1/participants/scope | Manage participant scope |
| GET | /v1/participants/{participant_id} | Read participant information |
| GET | /v1/participants/{participant_id}/scope | Read participant scope |

### Vector Language and programs

| Method | Route | Purpose |
| --- | --- | --- |
| POST | /v1/language/parse | Parse language source |
| POST | /v1/language/compile | Compile source |
| POST | /v1/language/validate | Validate source |
| POST | /v1/programs/submit | Submit a signed program request |
| GET | /v1/programs/{program_id} | Read program submission details |
| GET | /v1/programs/{program_id}/status | Read program lifecycle status |

### Network objects and Web4

| Method | Route | Purpose |
| --- | --- | --- |
| GET | /v1/spaces | List Spaces |
| GET | /v1/spaces/{space_id} | Read a Space |
| GET | /v1/regions | List Regions |
| GET | /v1/regions/{region_id} | Read a Region |
| GET | /v1/wallets | List Wallets |
| GET | /v1/wallets/{wallet_id} | Read a Wallet |
| POST | /v1/wallets/keys | Manage wallet key authorization |
| POST | /v1/wallets/policy | Update wallet receive policy |
| GET | /v1/tokens | List Tokens |
| GET | /v1/tokens/{token_id} | Read a Token |
| GET | /v1/tokens/{token_id}/supply | Read token supply information |
| POST | /v1/web4/operations | Submit a typed Web4 operation |
| GET | /v1/web4/summary | Read the public Web4 registry summary |
| POST | /v1/web4/read/entities/{entity_id} | Perform a signed, scoped Entity read |
| POST | /v1/web4/read/persons/{person_id} | Perform a signed read of a Person's personal Entity |

### Transactions, contracts and loans

| Method | Route | Purpose |
| --- | --- | --- |
| POST | /v1/transactions | Submit a signed network operation |
| GET | /v1/transactions/{transaction_id} | Read transaction status/receipt |
| GET, POST | /v1/contracts | List contracts; create or execute a contract |
| GET | /v1/contracts/{contract_id} | Read a contract |
| GET, POST | /v1/loans | List loans; create or execute a loan |
| GET | /v1/loans/{loan_id} | Read a loan |

### Ledger, consensus and reconstruction

| Method | Route | Purpose |
| --- | --- | --- |
| GET | /v1/ledger/events | Read a paginated event history |
| GET | /v1/ledger/proofs | Verify/build ledger proof report |
| GET, POST | /v1/ledger/replay | Verify replay equivalence |
| GET | /v1/consensus/status | Read consensus status |
| GET | /v1/consensus/certificates | List quorum certificates |
| GET | /v1/consensus/equivocations | Read recorded equivocation evidence |
| POST | /v1/reconstruction/verify | Verify deterministic entity reconstruction |
| GET | /v1/explorer/network | Read the Explorer network snapshot |

### Streaming

| Method | Route | Purpose |
| --- | --- | --- |
| GET (WebSocket upgrade) | /v1/ws | Subscribe to network events |

The route definitions are maintained in crates/vnetwork-api/src/server.rs. Keep this page aligned with that router when adding, removing or changing endpoints.

## Write authentication

A network write is not trusted simply because it was sent over TLS or by an official SDK. The signed-operation request carries a request ID, the network ID, the actor public key, a monotonically increasing nonce, a timestamp, a signature and the typed NetworkOperation.

The API builds the canonical payload hash and verifies the signed request envelope. The core then enforces replay protection, actor identity, operation preconditions and authorization before a proposal can be formed. The SDKs persist nonce state to reduce accidental nonce reuse across restarts.

Do not construct signatures by serializing arbitrary JSON in an application-specific way. Use a protocol-conformant SDK or reproduce the exact canonical signing format defined by vnetwork-types and the relevant SDK implementation.

Web4 reads are separately signed and are scoped to a resource. An Entity or Person identifier is not a bearer credential. Public summary information does not grant access to private Entity data.

## Administrative access

Some administrative routes require an admin token configured through NETWORK_ADMIN_TOKEN; ATLAS_ADMIN_TOKEN is retained as a legacy alias. The token may be supplied with the X-Admin-Token header or a Bearer authorization header where the route uses the admin guard.

The admin token is not a replacement for participant request signatures or Web4 capabilities. Keep it out of frontend bundles, browser storage, public logs and source control. Limit the routes that can use it and expose them only through an appropriately protected network boundary.

## Transport and middleware

The API server applies a maximum request-body size, CORS configuration, request tracing and an in-process per-IP rate limiter. The default CORS origins are the local development Explorer origins. Configure NETWORK_CORS_ALLOWED_ORIGINS to the exact allowed origins for a deployment; wildcard origins are rejected.

TLS can be enabled in the API server or terminated by a trusted reverse proxy. If proxy headers are used to determine client addresses, enable NETWORK_TRUST_PROXY_HEADERS only when the upstream proxy is trusted and strips untrusted forwarded headers.

The in-process rate limiter is not a distributed quota system or an edge DDoS control. Public deployments should also use appropriate reverse-proxy, firewall and network-level protections.

## Operational examples

Read network identity:

~~~bash
curl -fsS https://rpc.example.net/v1/network/info
~~~

Read health and readiness:

~~~bash
curl -fsS https://rpc.example.net/healthz
curl -fsS https://rpc.example.net/readyz
~~~

Read the public Web4 summary:

~~~bash
curl -fsS https://rpc.example.net/v1/web4/summary
~~~

Read a page of events:

~~~bash
curl -fsS 'https://rpc.example.net/v1/ledger/events?limit=100&offset=0'
~~~

These examples use placeholder hostnames. Replace them with the API URL provided by the network operator.
