# Evebook and Vector Language

Evebook is the pinned compiler dependency used by Evechain Core for Vector Language source. The language uses .vx program files and .vdx declarative module files. The compiler source is vendored under vendor/evebook and synchronized by scripts/sync-evebook.sh.

## Learn and inspect

- [Language specification](LANGUAGE_SPECIFICATION.md)
- [Compiler pipeline](COMPILER_PIPELINE.md)
- [Examples](EXAMPLES.md)
- [Module imports](MODULE_IMPORTS.md)
- [Program submission](PROGRAM_SUBMISSION.md)

Runnable programs and modules are in examples/vector-language/. The CLI provides eve language check <file.vx> and eve language compile <file.vx>; submission is handled through the CLI or one of the SDKs.

The pinned compiler is a separate dependency from the core state machine because grammar, module resolution and compiled-program compatibility have their own versioned surface. See [engineering references](../engineering/README.md) before changing protocol execution behavior.
