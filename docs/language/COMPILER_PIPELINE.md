# Compiler and execution pipeline

The compiler and state machine have distinct responsibilities. Evebook turns source into a deterministic compiled program; Evechain Core stages the resulting operations against a candidate ledger state; consensus signers independently verify the source bundle and execution result.

## Compilation

1. **Lexing and parsing.** The vendored evebook-language frontend tokenizes the source and constructs its typed program representation with source diagnostics.
2. **Module resolution.** The Core adapter resolves declared imports from the supplied inline module map or an explicitly provided filesystem base directory. Imported source is checked against its BLAKE3 commitment.
3. **Semantic validation.** The compiler enforces file-kind rules, supported operation forms, the three-dimensional Token invariant, alias rules and deterministic expression constraints.
4. **Compilation.** The compiler emits an ordered CompiledProgram containing the operations and a deterministic program hash. The bundle records language and compiler compatibility versions.
5. **Staged execution.** Core clones the pre-state and applies compiled operations in order to that candidate. If an operation fails, the staged result is discarded; the response identifies the failed operation index and error.
6. **Proposal construction.** The candidate events, pre-state root, post-state root, program source bundle and authenticated submitter/nonce binding are committed into the consensus proposal.
7. **Signer verification.** Each signer reconstructs the signed SubmitProgramRequest, checks the submitter signature and source/module hashes, recompiles the source with the same compiler compatibility, re-executes it against its local pre-state and compares the post-state root and ordered event IDs/hashes before supporting the proposal.

The source implementation is in vendor/evebook and crates/evechain-core/src/language/. The Core adapter is the integration boundary between compiler output and protocol execution.

## Why signers compile again

The proposer is not trusted to tell other nodes what a program means. Signers receive the authenticated source and resolved module bundle, independently compile and execute it, and reject a proposal when the compiler version, program hash, event commitments or resulting state root diverges. An application-side compile is useful feedback, but it is not consensus verification.

## Deterministic import boundary

All module content needed for execution is included in the program bundle. Signers do not resolve arbitrary HTTP URLs during consensus. This prevents module content from changing between the client, proposer and signers and makes the source/module set auditable.

## Failure behavior

Program operations execute against a staged state copy. A failed operation does not leave a partially applied program in committed state. The returned failure includes the operation index and error. Externally visible lifecycle statuses are defined by ProgramLifecycleStatus in crates/evechain-types; internal staging is an execution phase, not a separate public lifecycle status.

When debugging, separate parser/compiler errors from authorization rejection, semantic validation, signer divergence, quorum failure and persistence/recovery errors. They occur at different boundaries and require different fixes.
