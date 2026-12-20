# Signed program submission

The network accepts Evebook source through the program submission API and SDK/CLI methods. A .vx file is an executable program; .vdx is a declarative module format and is normally included through an import bundle.

## Request authentication

SubmitProgramRequest includes the file name, source bytes, resolved module source map, actor public key, network ID, request ID, nonce, signature and execution parameters. Its canonical signing object binds these twelve fields:

| Field | What is signed |
|---|---|
| actor_pubkey | The submitting participant key |
| compiler_version | Compiler compatibility identifier |
| execution_params | Deterministic execution parameter map |
| file_kind | Derived from the .vx/.vdx filename |
| file_name | Program/module filename |
| language_version | Language compatibility identifier |
| module_hashes | Ordered path-to-BLAKE3 map for submitted module sources |
| network_id | Exact target network |
| nonce | Actor's monotonic request nonce |
| protocol_version | Core protocol version |
| request_id | Unique replay-protected request identifier |
| source_hash | BLAKE3 digest of the exact source bytes |

The signature is an Ed25519 signature over the canonical request object. The module bytes are carried in the request, while their hashes are bound into the signing object. Do not substitute a hand-built signature payload.

## Processing stages

The externally serialized ProgramLifecycleStatus values are:

- RECEIVED
- PARSING
- COMPILED
- VALIDATING
- AWAITING_AUTHORIZATION
- AWAITING_CONSENSUS
- COMMITTED
- REJECTED
- FAILED

Core also stages execution internally against a clone of the current state. That staging step is an implementation phase, not a separate public lifecycle status. If an operation fails, the staged state is discarded and no partial program state is committed.

## Independent signer verification

The consensus proposal includes the signed source bundle, resolved module contents and nonce binding. Every signer checks the submitter's original signature, actor binding, source hash, module commitments and compiler/language versions. The signer then recompiles and re-executes the program and compares the compiled program hash, ordered event IDs/hashes and post-state root with the proposal.

A proposal version change that alters those fields may be wire-incompatible. All signers must run a compatible release and participate in a coordinated upgrade; do not mix proposal versions in one active quorum.

## Result handling

A committed program result includes its lifecycle status, resulting event IDs, final state root and consensus certificate when available. A rejected or failed result includes diagnostic information such as the failed operation index and error message where known.

A timeout or lost HTTP response does not prove that the program failed. Query program status with the known program/request identity before retrying. Preserve the same source, module set, execution parameters and identity when reconciling an uncertain result.

## Implementation references

- Request model and canonical signing: crates/evechain-core/src/language/submission.rs
- Staged execution: crates/evechain-core/src/language/program.rs
- Signer-side reconstruction: crates/evechain-core/src/language/verification.rs
- Compiler adapter: crates/evechain-core/src/language/adapter.rs
- Protocol lifecycle type: crates/evechain-types/src/commitments.rs
