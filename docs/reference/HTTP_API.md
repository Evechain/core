# HTTP and WebSocket API

The API is implemented in crates/evechain-api. The canonical route registration is crates/evechain-api/src/server.rs; request and response models are defined by the route handlers and shared protocol types. SDK methods are the recommended starting point for signed operations.

Replace BASE_URL with the endpoint supplied by the network operator. Local sandbox node 1 uses http://127.0.0.1:18081.

## Health and network

| Method | Path | Purpose |
|---|---|---|
| GET | /health, /healthz | Health status |
| GET | /readyz | Readiness |
| GET | /metrics | Metrics |
| GET | /v1/network/info | Network ID and protocol information |
| GET | /v1/network/status | Network status |
| GET | /v1/nodes | Node listing |
| GET | /v1/nodes/{node_id} | Node details |
| GET | /v1/nodes/{node_id}/status | Node status |
| POST | /v1/nodes/connect | Request node connection/dial through the node backend |

## Participant and language

| Method | Path | Purpose |
|---|---|---|
| POST | /v1/participants/challenge | Start participant challenge |
| POST | /v1/participants/join | Submit signed participant join |
| POST | /v1/participants/scope | Manage participant scopes |
| GET | /v1/participants/{participant_id} | Read participant |
| GET | /v1/participants/{participant_id}/scope | Read participant scope |
| POST | /v1/language/parse | Parse language source |
| POST | /v1/language/compile | Compile language source |
| POST | /v1/language/validate | Validate language source |
| POST | /v1/programs/submit | Submit a program |
| GET | /v1/programs/{program_id} | Read program |
| GET | /v1/programs/{program_id}/status | Read program status |

## Network objects and transactions

| Method | Path | Purpose |
|---|---|---|
| GET | /v1/spaces, /v1/spaces/{space_id} | List or read Spaces |
| GET | /v1/regions, /v1/regions/{region_id} | List or read Regions |
| GET | /v1/wallets, /v1/wallets/{wallet_id} | List or read Wallets |
| POST | /v1/wallets/keys | Wallet key management |
| POST | /v1/wallets/policy | Update wallet receive policy |
| GET | /v1/tokens, /v1/tokens/{token_id} | List or read Tokens |
| GET | /v1/tokens/{token_id}/supply | Token supply |
| POST | /v1/transactions | Submit a transaction |
| GET | /v1/transactions/{transaction_id} | Read transaction status |
| GET/POST | /v1/contracts | List, create or execute a contract |
| GET | /v1/contracts/{contract_id} | Read a contract |
| GET/POST | /v1/loans | List, create or execute a loan |
| GET | /v1/loans/{loan_id} | Read a loan |
| GET | /v1/deeco, /v1/deeco/{economy_id} | Read DEECO economy data |
| GET | /v1/deeco/{economy_id}/report | Read an economy report |

## Web4, ledger and consensus

| Method | Path | Purpose |
|---|---|---|
| POST | /v1/web4/operations | Submit typed Web4 operations |
| GET | /v1/web4/summary | Read public Web4 summary |
| POST | /v1/web4/read/entities/{entity_id} | Signed Entity read |
| POST | /v1/web4/read/persons/{person_id} | Signed Person read |
| GET | /v1/ledger/events | Read event history |
| GET | /v1/ledger/proofs | Read ledger proofs |
| GET/POST | /v1/ledger/replay | Verify replay |
| GET | /v1/consensus/status | Consensus status |
| GET | /v1/consensus/certificates | Quorum certificates |
| GET | /v1/consensus/equivocations | Equivocation records |
| POST | /v1/reconstruction/verify | Verify reconstruction |
| GET | /v1/explorer/network | Explorer network view |
| GET (WebSocket) | /v1/ws | Event stream |

## Security and request handling

The server applies a bounded request body, CORS policy and rate-limiting middleware. The default CORS origins are local development origins; configure EVECHAIN_CORS_ALLOWED_ORIGINS explicitly for browser clients. Do not expose internal or administrative operations without the authentication and network controls required by their handlers.

Participant onboarding, writes and private Web4 reads are signed protocol operations. A public endpoint or readable summary does not grant access to private Entity data. Use SDK methods where available so canonical serialization, signature domains and durable nonce handling remain consistent.

This is a route inventory, not a complete schema definition. For exact request fields and validation, consult the route handler in crates/evechain-api/src/routes/ and the corresponding types in crates/evechain-types/.
