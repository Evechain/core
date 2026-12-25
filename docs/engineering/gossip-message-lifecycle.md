# Gossip message lifecycle

This note describes the node's current consensus-gossip boundary. Gossip transports signed protocol messages; it never grants wallet permission or independently commits an economic action.

## Ingress and admission

The libp2p Gossipsub behaviour uses signed messages, strict validation, a 1 MiB transmit ceiling and a consensus topic scoped to profile plus genesis commitment. Before deserialization or consensus validation, the receive loop applies:

- a rolling per-peer limit of 256 messages per second;
- a hard cap of 4,096 tracked peer-rate windows; inactive windows expire after one second, while active windows are not evicted to reset an existing peer's budget;
- bounded downstream admission: at most 256 in-flight consensus proposals, 256 client waiters and 256 proposer-forwarded API requests per node. Local API calls receive HTTP 429 at capacity; inbound gossip is ignored and direct proposal relays receive a negative acknowledgement until capacity is available.
- an aggregate cap of 8,192 messages per second across the node;
- rejection of oversized frames and malformed or wrong-domain messages;
- peer-level abuse isolation: eight objectively rejected payloads from one authenticated transport peer inside a rolling 60-second window disconnect that peer. The abuse bucket is cardinality-bounded and expires independently; it does not touch wallet reputation.

The event loop processes accepted gossip serially. This is deliberate backpressure: a message is not copied into an unbounded application work queue. When the global admission ceiling is reached, further messages are ignored for the remainder of the rolling window. Downstream maps have independent hard limits, so traffic already admitted by the wire-level limiter cannot grow proposal, waiter or forwarded-request state without bound.

## Validation and duplicate handling

The receiver records the Gossipsub validation result before dispatch. A message whose validation result cannot be recorded is not handled locally. Proposals are bound to the local network ID, genesis commitment, protocol version, height, signer epoch, active signer set, proposal digest and signature. Supports and certificates are independently checked against the current membership, height, round and quorum rules. Invalid messages are rejected before propagation; valid consensus messages use libp2p's message-ID duplicate suppression and the consensus trackers' proposal/support identity checks.

Transport intents and certificates are validated for signature/binding and network scope before relay/observation. The transport state machine remains a separate incomplete capability tracked by issue #34; gossip receipt is not bridge acceptance.

## Delivery, acknowledgement and recovery

The direct request/response path keeps a bounded outbox of at most 256 in-flight deliveries and 16 MiB of serialized pending payloads per node. A single relay larger than the 1 MiB gossip frame limit is not queued for direct retry. A request is retried only after a transport timeout/failure or an explicit temporary queue-full acknowledgement. Retry backoff is 500 ms, 1 s, then 2 s, with at most three retries and a 15-second total message TTL. A positive ACK means the remote node passed protocol/signature validation and admitted the message for normal consensus handling; it does not mean the operation is finalized. A queue-full ACK is retryable, a stale ACK is treated as already superseded, and invalid/rejected messages are dead-lettered and not retried. Retry exhaustion, TTL expiry and outbox overflow increment the dead-letter counter.


Consensus proposals and supports are broadcast through Gossipsub and also sent through the direct request/response sync protocol to connected peers. The quorum tracker deduplicates signer supports and the durable equivocation store prevents conflicting signing across restart. Finalized commits are persisted before state publication; peers request missing commits by height and replay the committed event history after restart. The four-node acceptance workflow exercises fanout, state convergence, quorum rejection, process restart/WAL recovery and proposer failover.

Gossip delivery itself is not persisted as an authority-bearing action. Only validated consensus commits survive restart. A transport intent or heartbeat that has not reached its own committed state machine is not treated as a durable economic transition.

## Metrics

Prometheus exposes `evechain_gossip_messages_received`, `evechain_gossip_messages_rate_limited`, `evechain_gossip_messages_rejected`, `evechain_gossip_messages_retried` and `evechain_gossip_messages_dead_lettered`, labelled by network and node. These counters distinguish inbound volume, ingress throttling and malformed/oversized/wrong-domain rejections. Structured logs include the authenticated peer and Gossipsub message ID where available; no wallet secrets or private authorization payloads are logged.


Repeated objectively invalid messages are counted against the authenticated libp2p peer, not any wallet. Eight malformed, oversized or wrong-domain rejections inside 60 seconds disconnect that peer; rate-limited messages are ignored and do not count as invalid-message evidence.
