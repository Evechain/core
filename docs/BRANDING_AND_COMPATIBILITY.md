# Evechain naming and compatibility

Evechain is the public identity of the complete Web4 network. Web4 is the network itself, not a separate application layered on top of a different network.

## Public repository map

| Repository | Responsibility |
|---|---|
| [Evechain/core](https://github.com/Evechain/core) | Authoritative Rust protocol implementation, consensus, storage, node, API, CLI, SDKs, bindings and Explorer |
| [Evechain/docs](https://github.com/Evechain/docs) | Specifications, architecture references and developer/operator documentation |
| [Evechain/evebook](https://github.com/Evechain/evebook) | Vector Language compiler, runtime and language tooling |
| [Evechain/Security](https://github.com/Evechain/Security) | Standalone supplemental security-boundary crate; not currently wired into the core workspace |
| [Evechain/bots](https://github.com/Evechain/bots) | Entity-creation and automation project; currently a minimal scaffold |

## Names that remain in the implementation

The following names are intentionally retained in the current compatibility line:

- Rust crate/package identifiers such as `vnetwork-types`, `vnetwork-core`, `vnetwork-node`, `vnetwork-api`, and `vnetwork-sdk`.
- The legacy root facade package `vnetworkx`, library name `v_kernelx`, and C header `v_kernelx.h`.
- Existing CLI command `vn`, data-directory names, and established configuration environment variables such as `VNETWORK_*` or `NETWORK_*`.
- Existing protocol, signing, hashing, event, and commitment domains containing `vnetwork/`, `v-kernelx/`, or `vector-network`.
- Historical audit documents and archived prompts that describe the former repository and project naming.

These are implementation and compatibility identifiers, not the current public brand. New user-facing documentation, website copy, package namespaces, links and release publishing references should use Evechain.

## Why cryptographic identifiers are not mass-renamed

Some legacy-looking strings are inputs to canonical serialization, signatures, BLAKE3 commitments, event identifiers, wallet IDs, replay verification, or existing state roots. Changing one can make old signatures invalid, change derived IDs, or cause peers running different software versions to disagree about the same ledger state.

Do not replace these values as a cosmetic rename. A protocol-domain migration requires a new protocol version, compatibility rules for historical data, explicit replay/state-root test vectors, a reviewed upgrade path, and the required signer/governance authorization.

## Canonical public paths

- Core source: `https://github.com/Evechain/core`
- Vector Language source: `https://github.com/Evechain/evebook`
- Go SDK module: `github.com/evechain/core/sdks/go`
- JavaScript SDK package: `@evechain/sdk`
- Optional Node native binding package: `@evechain/native-binding`
- TypeScript SDK package: `@evechain/ts-sdk`
- Python SDK distribution: `evechain-sdk`
- Optional Python native distribution: `evechain-native` (native import module remains `vnetwork_native`)
- Container images: `ghcr.io/evechain/evechain-node` and `ghcr.io/evechain/evechain-api`

The Python import package remains `vnetwork_sdk` for now; the distribution name and import-module name are separate compatibility surfaces.

## Historical references

References to the former `vnetworkx/v-kernelx` source location in dated engineering audit records or archived prompt files are retained as historical evidence. Operational clone commands, current documentation links, SDK source imports and release publishing paths should point to the Evechain locations above.

The V-SAA project is mentioned in core architecture documentation, but a corresponding repository was not visible in the connected Evechain organization during this audit. No replacement URL is guessed here.
