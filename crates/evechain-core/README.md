# evechain-core

The authoritative Evechain protocol engine and deterministic state transition library.

This crate implements protocol validation and execution logic used by the node runtime. Its responsibilities include participant and entity state, signed operation validation, language compilation and verification integration, event generation, deterministic state reconstruction and replay-related protocol behavior.

## Install

~~~toml
[dependencies]
evechain-core = "0.2.0"
~~~

Most application developers should start with evechain-sdk. This crate is primarily intended for node/runtime integrations, protocol tooling and developers working directly with the authoritative state machine.

The core crate is not a remote-node client and does not replace the node's consensus or persistence layers. Production writes still pass through the network's authorization, consensus and durable commit path.

- [Architecture](https://github.com/Evechain/core/blob/main/ARCHITECTURE.md)
- [Protocol documentation](https://github.com/Evechain/core/tree/main/docs)
- [Source](https://github.com/Evechain/core/tree/main/crates/evechain-core)

License: MIT OR Apache-2.0, as declared in package metadata.
