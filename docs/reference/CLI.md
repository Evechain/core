# Command-line reference

The workspace provides two executables:

- eve — developer and application CLI from crates/evechain-cli.
- evechain-node — node runtime and node-key management from crates/evechain-node.

Build them from the repository root:

    cargo build --release -p evechain-cli -p evechain-node

The binaries are written to target/release/. Run eve --help or evechain-node --help for the options supported by the exact build you are using.

## eve

| Command | Purpose |
|---|---|
| eve network info | Read network information |
| eve connect [--network ID] [--endpoint URL] | Save/connect using a network profile |
| eve identity create [--name NAME] | Create a local client identity |
| eve identity show | Show public identity information |
| eve join --scope SCOPE | Request participant membership; repeat --scope for multiple scopes |
| eve participation status | Read local participation status |
| eve node status | Read node status |
| eve language check FILE | Parse and validate a Vector Language source file |
| eve language compile FILE | Compile a Vector Language source file |
| eve program submit FILE | Submit a .vx program |
| eve transaction status ID | Read transaction status |
| eve ledger verify | Verify ledger data through the configured endpoint |
| eve ledger replay | Request ledger replay verification |
| eve web4 summary | Read the public Web4 registry summary |
| eve web4 submit FILE.json | Submit a typed Web4 operation from JSON |
| eve query PATH | Query an API path |
| eve reconstruct KIND ID | Request deterministic entity reconstruction |

Global options include passphrase handling. Prefer a protected passphrase file over shell-history-visible command arguments. Use eve <command> --help to inspect command-specific flags.

## evechain-node

The node executable supports:

- init-key — create an encrypted node identity and optional signer key material.
- migrate-key — migrate a legacy plaintext key file to an encrypted envelope.
- rotate-key — rotate an encrypted key envelope.
- run — start the node runtime and the API when enabled in configuration.

Typical node start:

    EVECHAIN_KEY_PASSPHRASE_FILE=/secure/evechain/node-passphrase \
      evechain-node --config /secure/evechain/node.toml \
      --genesis-file /secure/evechain/genesis.json run

See [Run a node](../developers/RUN_A_NODE.md) before operating a node and [Configuration](CONFIGURATION.md) for the supported node settings.
