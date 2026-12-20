# Vector Language specification

This page documents the language constraints exposed by the current Evechain integration. The vendored compiler is the executable grammar reference; this guide should be updated with any compiler release that changes accepted syntax or semantics.

## File kinds

| File | Role | Execution rules |
|---|---|---|
| .vx | Executable program | May contain supported setup, validation and execution operations |
| .vdx | Declarative module | May define reusable declarations; runtime execution operations are rejected during compilation |

A .vdx module is not an alternate executable entry point. It is resolved as a dependency of a program and becomes part of the submitted, hash-committed source bundle.

## Compiler compatibility

The current wire compatibility identifiers are:
- Language: v-langx/1.2.0
- Compiler: vectorspace-compiler/1.2.0
- Rust package: evebook-language
- Source: vendor/evebook

The package name and the compatibility strings serve different purposes. Signers compare the compatibility strings carried in the program bundle with the compiler built into the node. A source file compiled with incompatible language/compiler versions is not accepted as equivalent merely because its syntax looks similar.

## Token vector constraints

A Token balance has three dimensions:

```text
[token, auth_ratio_au, energy]
```

The dimension count is three. Dimension 0, token, is the transferable quantity. AuthRatio and Energy are protocol-governed and do not move as part of wallet-to-wallet transfer. Array-form transfers that attempt to move all three dimensions are rejected. Dedicated operations control permitted changes to the non-transferable dimensions.

## Declarative module rules

A .vdx module may contribute reusable declarations and certification-style definitions supported by the compiler. Runtime operations such as transfer, drain, contract execution, loan execution, connect and participant join are not permitted as module instructions. Compiler semantic checks also enforce typed aliases and deterministic expression handling.

The exact set of grammar productions, keywords, argument forms and diagnostics is defined by vendor/evebook/src. Do not use this page as a substitute for the compiler when authoring a new construct.

## ATLAS bootstrap

The ATLAS bootstrap fixture is permitted by the development profiles where genesis authorizes it. A Live network rejects it unless the shared genesis explicitly enables the bootstrap flag. A local environment setting cannot override the genesis commitment.

## Determinism

A program's output depends on its source, resolved module contents, compiler/language version, execution parameters and pre-state. Do not introduce wall-clock reads, arbitrary network fetches, unpinned module content or host-dependent execution into the consensus path.
