# Network operations for application developers

This guide describes how an application uses a running Evechain network. It does not replace the operator's deployment procedures or the typed schemas in the protocol crates.

## Read before writing

Connect to the operator-provided HTTPS endpoint and verify the network ID and protocol version. Read network status and the scopes currently assigned to the participant. Membership, scope and object-level permissions are separate checks: enrollment alone does not grant every operation.

The SDK should be the default interface. It builds the canonical request, reserves a durable actor nonce, signs the request envelope and sends it to the node. Avoid constructing signature payloads by hand.

## Signed write lifecycle

A signed operation is bound to a request_id, network_id, actor_pubkey, nonce, timestamp_ms, signature and canonical operation payload. The node checks the signature, network binding, replay guard and authorization. The operation is staged, proposed and subjected to signer validation and weighted consensus. The relevant transaction receipt/status identifies the resulting state, errors and finality data.

Do not treat an HTTP 2xx response as equivalent to a finalized write. Check the transaction or program lifecycle and verify the certificate/state root when required by your application. If the response is lost or times out, query by the known request/transaction identifier before submitting a replacement. Never reset the durable nonce file to work around a stale nonce error.

## Operation families

The exact wire model is the NetworkOperation enum in crates/evechain-types/src/operation.rs.

| Domain | Operations |
|---|---|
| Hierarchy | Spaces, Regions and Wallets |
| Wallet authority | Key authorization, revocation/rotation and receive policy |
| Participation | Scope grants/revocation, participant reinstatement and legacy participant migration |
| Tokens | Token creation, transfer, drain and non-transferable dimension adjustment |
| Contracts and loans | Contract creation/execution and loan creation/lifecycle operations |
| Web4 | Entity management, ownership transfer, Agent registration/key lifecycle, assignments and capability grants |
| DeEco | Economy creation, observations, production, trading, market actions/shocks and policy updates |

For exact fields and typed JSON examples, use the [protocol operation reference](../reference/OPERATIONS.md). A specialized API route does not bypass the standard signature, authorization and consensus path.

## Token and transfer constraints

Token balances use a three-dimensional vector [token, auth_ratio_au, energy]. A wallet-to-wallet transfer moves only the token component. AuthRatio and Energy do not follow the transferred quantity. Attempts to mutate them as transfer dimensions are rejected.

A network's explicit drain policy defines rates for four scopes: within the same wallet, between wallets in the same Region, between Regions in a Space, and between Spaces. The network must configure each scope. If a scope is unconfigured, the transfer fails closed; it does not silently fall back to zero.

## Web4 operations

Web4 is the network protocol, not a separate node-side AI runtime. It tracks Persons, Entities and Agents and enforces rights against exact Entity resource scopes. An Agent must have an independently enrolled key and active assignment; its capability grants determine what it may do. Explicit DENY overrides a matching ALLOW, and ACT is not implied by ownership or control.

Use [Web4 Protocol Foundation](../web4/WEB4_PROTOCOL_FOUNDATION.md) for authorization and lifecycle semantics. Use [Evechain Bots](https://github.com/Evechain/bots) for the device-side Agent runtime and model/tool integration.

## Evebook programs

A .vx file is an executable deterministic program. A .vdx file is a declarative module. Imports must be bundled with their expected content hashes; signers do not fetch arbitrary module URLs during consensus. Core stages program execution against cloned state; a failure leaves no partial program state committed. Every signer re-creates the compiled result and verifies the resulting state/event commitments.

See the [language guide](../language/README.md) and [module-import rules](../language/MODULE_IMPORTS.md).

## Event streams and proofs

GET /v1/ledger/events returns bounded pages of canonical ledger events. Continue using the returned offset/has_more fields; do not assume one response contains the full history. The /v1/ws endpoint emits `LEDGER_EVENTS_COMMITTED` after durable local finality and after a node applies certified commits received through peer synchronization. The message includes the canonical event payloads and commit context. Existing `CONSENSUS_FINALITY` notifications remain for compatibility.

Treat WebSocket messages as notifications, not an authoritative ledger or proof. Deduplicate by event hash, advance the cursor using the HTTP event page, and verify the corresponding ledger proofs/certificates before displaying VERIFIED. On STREAM_LAGGED or reconnect, resume from the last known sequence using the paginated HTTP API.

Use the ledger proofs and replay routes for integrity checks, and the reconstruction endpoint for deterministic entity reconstruction. See [HTTP API](../reference/HTTP_API.md).

## Retry and failure handling

For uncertain writes, query the original operation's status before retrying. A duplicate request ID or stale nonce is correctly rejected as replay. A semantic rejection, authorization failure, missing capability, insufficient balance, unconfigured drain scope, missing signer quorum or profile mismatch requires a different remedy; incrementing the nonce does not fix the underlying condition.
