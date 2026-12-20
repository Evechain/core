# Cross-network token transport

Token transport is the protocol workstream for moving token value between two Evechain networks. The current branch establishes the canonical intent, the two-certificate verification model and P2P message envelopes. It does not yet provide a complete, production-ready bridge.

## Transport intent

A `TokenTransportIntent` binds the movement request to both sides of the transfer:

| Field | Purpose |
|---|---|
| `source_network_id`, `source_genesis_commitment` | Identify the origin trust domain. |
| `source_token_id`, `source_wallet_id` | Identify the source asset and wallet. |
| `destination_network_id`, `destination_genesis_commitment` | Identify the destination trust domain. |
| `destination_token_id`, `destination_wallet_id` | Identify the mapped destination asset and recipient. |
| `amount` | Integer quantity to be transported. |
| `nonce` | Unique request binding. |
| `expires_at_ms` | Upper bound for committing the destination acceptance. |

The two networks must be distinct. The amount must be positive, the intent must be live when created, and both genesis commitments must be 64-character hexadecimal hashes.

The intent digest is derived from canonical JSON using BLAKE3. A domain-separated transport ID is derived from that digest. These identifiers bind the requested asset mapping and amount to the exact source and destination network identities.

## Dual-quorum certificate model

A completed transport certificate contains two commit-phase quorum certificates:

1. **Origin lock certificate.** The source network's signer set certifies the intent digest under the `TOKEN_TRANSPORT_LOCK` operation scope.
2. **Destination acceptance certificate.** The destination network's signer set certifies an acceptance digest under the `TOKEN_TRANSPORT_ACCEPT` operation scope.

The acceptance digest is domain-separated and includes both the intent digest and the origin certificate ID. The destination certificate therefore commits to the exact origin certificate, rather than relying on timestamp comparisons between independent networks.

Each certificate is checked against the context of its own network: network ID, genesis commitment, protocol version, signer epoch, active signer set and consensus parameters. The origin and destination must belong to different network trust domains. Both certificates must represent committed, non-genesis heights.

The strict verifier is `verify_token_transport_certificate` in `crates/evechain-consensus/src/transport.rs`. It validates the intent bindings and verifies each quorum certificate against the corresponding network's signer set and verification context.

### Binding validation is not quorum verification

`TokenTransportCertificate::validate_bindings` checks canonical intent/certificate relationships, expected scopes, phases, network bindings, certificate identifiers and timestamp constraints. It does not independently verify the signatures and signer weights in both certificates.

A caller that is deciding whether to accept transported value must use the strict consensus verifier with the two networks' actual signer sets and verification contexts. Structural validation alone is not sufficient.

## P2P representation

The node transport layer defines gossip message variants for:

- `TokenTransportIntent`
- `TokenTransportCertificate`

These messages provide a wire envelope for peers. Receiving an envelope does not make the transport accepted value. The complete dual-network verification and ledger acceptance path must exist before a node can treat the message as a state transition.

## What remains to be built

The current PR description identifies the following missing pieces:

- source-side escrow or lock operations that prevent the origin value from remaining spendable;
- destination-side acceptance and mint operations tied to the verified origin lock;
- a trusted remote-network registry and configuration for network identity and asset mapping;
- durable replay reducers and idempotency handling for both sides;
- supply-conservation proofs across the origin and destination ledgers;
- end-to-end P2P coordination, retry and recovery behaviour.

The current server router does not expose a transport endpoint, and `NetworkOperation` does not yet provide a completed token-transport operation. The presence of intent and certificate types must not be described as a live bridge or a general cross-chain withdrawal facility.

## Operational boundary

Do not use the current transport scaffolding to move production assets or promise settlement between networks. The source lock, destination credit, replay protection and cross-network supply invariants must be implemented and tested as one protocol workflow before the feature is enabled.

## Code references

- `crates/evechain-types/src/transport.rs` — intent, digest, transport ID and certificate bindings.
- `crates/evechain-consensus/src/transport.rs` — strict dual-network quorum verification.
- `crates/evechain-node/src/transport.rs` — P2P gossip envelope definitions.
- `crates/evechain-consensus/src/certificate.rs` and consensus verification context — certificate and signer validation.
