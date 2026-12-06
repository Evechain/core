# Command-line reference

The workspace provides two executables:

- `eve` — developer and application CLI from `crates/evechain-cli`.
- `evechain-node` — node runtime and node-key management from `crates/evechain-node`.

The released node container includes both executables. A no-login pull requires the GHCR package to be Public; otherwise authenticate with a token allowed to read it. Application developers normally do not need the CLI: install a [Core SDK](../sdk/README.md) and connect to an operator-provided endpoint.

## Use the CLI from the node container

    docker pull ghcr.io/evechain/evechain-node:0.2.0
    docker run --rm --entrypoint /usr/local/bin/eve ghcr.io/evechain/evechain-node:0.2.0 --help

## Build from source

For Core contributors and unreleased builds:

    cargo build --release -p evechain-cli -p evechain-node

The binaries are written to `target/release/`. Run `eve --help` or `evechain-node --help` for the options supported by the exact build you are using.

## eve commands

| Command | Purpose |
|---|---|
| `eve network info` | Read network information |
| `eve connect [--network ID] [--endpoint URL]` | Save/connect using a network profile |
| `eve identity create [--name NAME]` | Create a local client identity |
| `eve identity show` | Show public identity information |
| `eve join --scope SCOPE` | Request participant membership; repeat `--scope` for multiple scopes |
| `eve participation status` | Read local participation status |
| `eve node status` | Read node status |
| `eve language check FILE` | Parse and validate a Vector Language source file |
| `eve language compile FILE` | Compile a Vector Language source file |
| `eve program submit FILE` | Submit a `.vx` program |
| `eve transaction status ID` | Read transaction status |
| `eve ledger verify` | Verify ledger data through the configured endpoint |
| `eve ledger replay` | Request ledger replay verification |
| `eve web4 summary` | Read the public Web4 registry summary |
| `eve web4 submit FILE.json` | Submit a typed Web4 operation from JSON |
| `eve query PATH` | Query an API path |
| `eve reconstruct KIND ID` | Request deterministic entity reconstruction |

Use `eve <command> --help` to inspect the flags supported by the exact build. Keep local identity and passphrase material in protected storage.

## evechain-node commands

The node executable supports `init-key`, `migrate-key`, `rotate-key` and `run`. See [Run a node](../developers/RUN_A_NODE.md) and [Configuration](CONFIGURATION.md).
