# Vector Language Specification

The repository integrates the pinned Rust frontend v-langx 1.2.0 from vendor/vectorspace. It parses and compiles Vector Language source for the network protocol. The frontend is not itself the ledger or a security authority.

## Source file types

| Extension | Purpose | Execution model |
| --- | --- | --- |
| .vx | Executable Vector Language program | Can be compiled and submitted through the program path |
| .vdx | Reusable declarative module | Supplies reusable declarations and policy/module content; runtime-only statements are rejected |

The distinction is semantic, not merely a filename convention. The compiler checks the file kind and rejects statements that are not permitted in a declarative module.

## Compilation boundary

The integrated frontend performs source loading, lexing, parsing, semantic validation, module resolution and deterministic compilation. Imports are resolved to source content and may be bound by declared content hashes. The compiled result carries version and hash information used by the program-submission path.

Compilation does not authorize a network actor or commit state. The Rust core verifies the signed program request, checks replay and nonce constraints, recompiles/verifies the committed source bundle as required, stages execution on cloned state and creates a proposal. Signers independently verify the proposal and program source bundle before supporting it.

Do not treat a successful local parse or compile as evidence that a program is authorized, accepted by signers or committed.

## Declarative-module restrictions

.vdx is intended for reusable declarations. Runtime operations such as transfer, drain, contract execution, loan execution, connection, joining or other state-mutating workflow steps are not accepted as normal declarative declarations where the compiler marks them as runtime-only.

The implemented grammar and semantic rules are authoritative. Use the examples in examples/vector-language/ and the pinned frontend under vendor/vectorspace/ when checking exact statement syntax. This page intentionally describes the supported boundary rather than promising syntax not represented by the compiler.

## Token dimensions

The protocol token value has three dimensions:

1. token quantity;
2. AuthRatio, represented in AuthRatio units;
3. Energy.

Three-dimensional representation does not mean that every component is freely transferable. The current ordinary token transfer operation moves the token-quantity component only. AuthRatio and Energy are governed by protocol operations and validation; attempts to transfer or directly mutate those dimensions through unsupported language forms are rejected.

Do not reinterpret Energy as a new resource type or claim arbitrary vector-component transfers unless the protocol implementation and conformance tests have changed.

## Compiler and protocol versions

The vendored frontend is v-langx 1.2.0. Program submissions bind the language and compiler versions into the signed request and proposal source bundle. The network protocol version is defined separately in vnetwork-types.

A compiler or language behavior change can affect deterministic execution. Coordinate a frontend upgrade with core validation, signer recompilation, protocol compatibility, SDK behavior and the vendor synchronization process.

## Examples and implementation

- [Vector Language examples](../../examples/vector-language/)
- [Compiler pipeline](COMPILER_PIPELINE.md)
- [Program submission lifecycle](PROGRAM_SUBMISSION.md)
- [Vendored frontend origin and synchronization](../../vendor/vectorspace/VENDOR_ORIGIN.md)

The vendored VectorSpace crate is excluded from the main Cargo workspace and is checked separately by CI. Use scripts/sync-vectorspace.sh --check to verify that the checked-in vendor snapshot matches the recorded upstream baseline.
