## Summary

Describe the change and the user, operator or protocol problem it addresses.

## Scope

- [ ] Core protocol/state machine
- [ ] Consensus, storage, replay or recovery
- [ ] Node runtime, API or P2P
- [ ] SDK, CLI or bindings
- [ ] Explorer
- [ ] Configuration, deployment or scripts
- [ ] Documentation or examples

## Protocol and compatibility

- [ ] I identified affected types, operations, reducers and tests.
- [ ] I considered network/protocol versioning, persisted-state compatibility and migrations.
- [ ] State-changing behavior is authorised in Core, not only in an API or client.
- [ ] Consensus-visible values and ordering are deterministic.
- [ ] Changed state is committed, evented and replayable.
- [ ] Partial integrations and external dependencies are stated explicitly.

## Security

- [ ] I reviewed signing, authorisation, replay and secret-handling implications.
- [ ] I did not commit private keys, credentials, passphrases, production genesis material or generated deployment data.
- [ ] I considered rollback and recovery behavior.

## Validation

List the exact commands and results. Do not mark queued or skipped CI as passing.

- [ ] Focused tests
- [ ] Rust workspace check/tests/Clippy, when applicable
- [ ] SDK and cross-language parity, when applicable
- [ ] Multi-node/recovery tests, when applicable
- [ ] Explorer lint/typecheck/build, when applicable
- [ ] Required CI completed on the final commit

## Documentation

- [ ] README/documentation index updated where relevant
- [ ] API/operation/configuration reference updated where relevant
- [ ] Security, compatibility and operator impact documented where relevant

## Reviewer notes

List known limitations, rollout considerations and follow-up work. Link related issues or discussions.
