# Protocol change checklist

Use this checklist for changes that affect consensus-visible state, operation schemas, canonical serialisation, identity/signatures, ledger replay, genesis or persistent storage. It is stricter than the process for a UI-only or documentation-only change.

## Before implementation

- [ ] Identify the canonical type, operation, state field and reducer that own the behavior.
- [ ] Record network/protocol compatibility impact and whether a versioned migration is needed.
- [ ] Identify the principal and permission required for every state-changing action.
- [ ] State the invariant in a form that independent validators can test.
- [ ] Consider replay of historical events, previous snapshots and mixed-version nodes.
- [ ] Identify affected SDKs, API routes, CLI commands, Explorer views, scripts, manifests and operator procedures.

## Implementation

- [ ] Keep consensus-visible calculations deterministic and use explicit integer units.
- [ ] Preserve canonical field names, ordering, signature domains and cross-language serialisation.
- [ ] Make multi-step operations atomic; failure must not leave partial state.
- [ ] Include consensus-relevant fields in the canonical state root.
- [ ] Emit replayable events with before/after commitments where required.
- [ ] Add replay reducers and verify reconstruction against committed state.
- [ ] Enforce authorisation in Core rather than only in an API handler or SDK.
- [ ] Preserve supply, escrow, balance, counter and lifecycle invariants.
- [ ] Do not present partial message handling as a complete end-to-end feature.

## Verification

- [ ] Add success, negative, boundary, overflow/underflow and rollback tests.
- [ ] Add replay-equivalence coverage for the event and all side effects.
- [ ] Add wrong-network, wrong-genesis, invalid-signature, stale-epoch and duplicate/replay cases where relevant.
- [ ] Run Rust workspace check, tests and Clippy.
- [ ] Run separate vendor compiler, SDK, parity and Explorer checks where affected.
- [ ] Run multi-node acceptance when consensus, P2P, proposer routing, sync or recovery changes.
- [ ] Confirm the exact CI result for the reviewed commit; queued/partial jobs are not passes.

## Documentation and rollout

- [ ] Update protocol operation, HTTP API and configuration references.
- [ ] Update architecture and implementation-status pages.
- [ ] Add migration/rollback instructions when persisted state, genesis or runtime compatibility changes.
- [ ] Update SDK examples and executable examples.
- [ ] State incomplete integrations and external dependencies explicitly.
- [ ] Include compatibility, test evidence and operator consequences in the pull request.
