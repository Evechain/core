# Evebook and Vector Language

Evechain includes a pinned Evebook compiler for Vector Language. Applications submit deterministic source programs as .vx files and reusable declarative modules as .vdx files. Core compiles and stages the program; consensus signers independently reconstruct the compilation and execution result before supporting the proposed state.

The compiler package is named evebook-language and its source is vendored under vendor/evebook. It is a separate package from the ledger state machine, with its own language/compiler compatibility identifiers.

## Guides

- [Language specification](LANGUAGE_SPECIFICATION.md) — file kinds and protocol-level language constraints.
- [Compiler pipeline](COMPILER_PIPELINE.md) — parse, resolve, compile, stage and signer verification.
- [Module imports](MODULE_IMPORTS.md) — content pinning and deterministic dependency bundles.
- [Examples](EXAMPLES.md) — repository sample programs and modules.
- [Program submission](PROGRAM_SUBMISSION.md) — signed submission fields, lifecycle and failure behavior.

## Tooling

The eve CLI exposes:

```sh
eve language check path/to/program.vx
eve language compile path/to/program.vx
eve program submit path/to/program.vx
```

Applications can submit through the SDKs. Local compilation is useful for fast feedback, but it does not replace authoritative signer recompilation and execution.

## Version compatibility

The protocol compatibility strings currently identify the language as v-langx/1.2.0 and the compiler as vectorspace-compiler/1.2.0. The compiler implementation is the vendored evebook-language crate in vendor/evebook. These strings are committed into program submissions and checked by signers. Update the compiler, SDKs, examples and protocol compatibility together; do not independently relabel a running network's language version.
