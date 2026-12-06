# .vdx module imports and content pinning

A .vx program that imports a .vdx module must bind the exact expected module content. The import declaration includes the module path and BLAKE3 digest:

```vx
import "policies.vdx" blake3 "966291d89c2ee18ea047ea983f4c8fb18f53bf856b2bed9391224772a985e0d1";
```

Use the digest of the exact UTF-8 source bytes. Any whitespace or content change produces a different digest and requires the import pin and signed submission to be updated.

## Resolution and submission

The SDK/CLI resolves imports from the local program directory or supplied modules map and adds the exact source to the submission bundle. The signed request binds a deterministic map of module paths to BLAKE3 hashes. The proposal carries the resolved sources so every signer can compile the same inputs.

The module resolver rejects absolute paths, parent-directory traversal and unsafe path separators. Filesystem resolution also verifies that symlinks do not escape the allowed base directory. The JavaScript and TypeScript clients bound the number of imported modules; see the corresponding SDK version for its limit.

## Consensus boundary

Signers do not fetch module URLs or resolve mutable remote content while executing a proposal. The module bytes are part of the authenticated program bundle and are verified against the expected digest before compilation. A missing or mismatched module is a compilation/verification failure.

## Declarative purity

A .vdx file may define reusable declarations but cannot contain runtime operations such as transfer, drain, contract execution, loan execution, connect or participant join. This is checked by the compiler, not merely by a convention in the SDK.

Keep module files version-controlled with the source that imports them. Review their digest changes as protocol inputs because they can alter the program's compiled operations and resulting state.
