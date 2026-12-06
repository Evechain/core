# Evechain naming and compatibility

Evechain is the public identity of the complete Web4 network. Web4 is the entire Evechain system: protocol, identities, entities, agents, spaces, regions, wallets, tokens, contracts, consensus, durable history, P2P transport, Vector Language, APIs, SDKs and Explorer.

## Canonical public repository map

| Repository | Responsibility |
|---|---|
| [Evechain/core](https://github.com/Evechain/core) | Authoritative Rust protocol, consensus, storage, node, API, CLI, five SDKs, native bindings and Explorer |
| [Evechain/docs](https://github.com/Evechain/docs) | Protocol specifications and developer/operator documentation |
| [Evechain/evebook](https://github.com/Evechain/evebook) | Vector Language compiler, runtime and tooling |
| [Evechain/Security](https://github.com/Evechain/Security) | Standalone supplemental security-boundary crate; not wired into core consensus/API at this point |
| [Evechain/bots](https://github.com/Evechain/bots) | Device-resident Agent runtime, model providers, local memory, device tools, mobile host and Agent integration SDKs |

## Current Evechain identifiers

New public and package identifiers use Evechain:

- Rust workspace crates: `evechain-types`, `evechain-core`, `evechain-consensus`, `evechain-storage`, `evechain-node`, `evechain-api`, `evechain-cli`, and `evechain-sdk`.
- Root compatibility/library package: `evechain` / `evechain_core`; C header: `include/evechain_core.h`.
- CLI executable and command: `eve`.
- Node and API binaries: `evechain-node` and `evechain-api`.
- JavaScript package: `@evechain/sdk`; TypeScript package: `@evechain/ts-sdk`.
- Python distribution/import package: `evechain-sdk` / `evechain_sdk`.
- Optional Python native distribution/module: `evechain-native` / `evechain_native`.
- Go module/package: `github.com/evechain/core/sdks/go` / `evechainsdk`.
- Optional Node binding: `@evechain/native-binding`.
- Node environment variables: `EVECHAIN_*`.
- Container images: `ghcr.io/evechain/evechain-node` and `ghcr.io/evechain/evechain-api`.
- Runtime storage and configuration roots use `/var/lib/evechain`, `/etc/evechain`, and `~/.evechain`.

New docs, examples, release artifacts, service names, Kubernetes resources and scripts should use Evechain names. Generic words such as “network”, “node”, “ledger”, and “protocol” remain when they describe concepts rather than the old product name.

## Identifiers deliberately retained for protocol compatibility

The following values are not branding labels; they are part of wire compatibility, canonical serialization, signatures, ID derivation, event hashing, replay or genesis commitments:

- Protocol version `vector-network/2.0.0`.
- Existing signing and derivation domains that begin with `vnetwork/`, including participant/node ID derivation, transfer approval, Agent key enrollment, Web4 reads, proposal binding and related test vectors.
- Existing network IDs such as `vector-main`, `vector-beta-1`, and `vector-sandbox-1`, which identify specific genesis ledgers.
- Historical ledger event fields and previously committed identifiers.

Renaming these values in place would cause signatures to fail verification, derive different IDs, change event/state commitments, or prevent old nodes from replaying their ledger. A future migration must introduce a new protocol version and domain set, define dual-read/replay rules, update all five SDKs, publish test vectors, and require coordinated signer/governance activation. Do not mass-replace these protocol constants as part of a cosmetic rebrand.

## Historical material

Dated audit reports, previously recorded logs and archival prompt files may still refer to former repository/package names when recording what existed at the time. Active developer instructions, examples, deployment manifests and public package identifiers should use the current Evechain names.

Agent execution is maintained in [Evechain Bots](https://github.com/Evechain/bots), not in this Core repository. Core owns the authoritative Person, Entity, Agent, assignment and capability protocol primitives. Bots provides the Agent runtime, model integration, local memory, device tools and host integration.
