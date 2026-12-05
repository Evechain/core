# evechain-types

Canonical Rust protocol types shared by Evechain nodes, SDKs and protocol tooling.

This crate exposes the typed models used by the network protocol, including identities and identifiers, authorization scopes, canonical serialization, events, hierarchy records, vector token data, commitments, consensus structures, operations, Web4 entities and capability records.

## Install

~~~toml
[dependencies]
evechain-types = "0.2.0"
~~~

The crate is a protocol model library; it does not connect to a node or independently submit transactions. Use evechain-sdk for a client transport.

- [Rust SDK guide](https://github.com/Evechain/core/blob/main/docs/sdk/RUST.md)
- [Protocol architecture](https://github.com/Evechain/core/blob/main/ARCHITECTURE.md)
- [Source](https://github.com/Evechain/core/tree/main/crates/evechain-types)

License: MIT OR Apache-2.0, as declared in package metadata.
