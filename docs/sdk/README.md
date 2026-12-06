# Evechain SDKs

The repository maintains five client SDKs. They connect applications and agents to an operator-provided Evechain endpoint; authorization and state transitions remain enforced by the node and network consensus.

| Language | Package / module | Source | Guide |
|---|---|---|---|
| Rust | evechain-sdk | sdks/rust | [Rust](RUST.md) |
| JavaScript | @evechain/sdk | sdks/javascript | [JavaScript](JAVASCRIPT.md) |
| TypeScript | @evechain/ts-sdk | sdks/typescript | [TypeScript](TYPESCRIPT.md) |
| Python | evechain-sdk | sdks/python | [Python](PYTHON.md) |
| Go | github.com/evechain/core/sdks/go | sdks/go | [Go](GO.md) |

Install the package for your language, then construct a client with the endpoint and exact network ID supplied by the network operator. Call the SDK's connection check before writes. Keep identity material and durable nonce state private and persistent across restarts.

The SDKs share canonical signing and protocol behavior, but their method names and runtime requirements are language-specific. Use each language guide and the corresponding package README rather than copying code across languages.

Release publication details are in [SDK releases](RELEASING.md). Runnable integration examples are under examples/{rust,javascript,typescript,python,go}/.
