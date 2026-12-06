# Command-line reference

The repository provides two executables with different responsibilities:

- eve — the application/developer CLI from crates/evechain-cli.
- evechain-node — the node runtime and node-key management executable from crates/evechain-node.

They are not interchangeable. Application developers normally use an SDK; operators use evechain-node to run and maintain infrastructure.

## Obtain the binaries

The versioned evechain-node container includes both executables:

```sh
docker pull ghcr.io/evechain/evechain-node:0.2.0
docker run --rm --entrypoint /usr/local/bin/eve ghcr.io/evechain/evechain-node:0.2.0 --help
```

An anonymous pull works only when the GHCR package is public. Otherwise authenticate with a credential that has package-read access.

Build from a Core source checkout:

```sh
cargo build --locked --release -p evechain-cli -p evechain-node
```

The binaries are written to target/release/. Run eve --help or evechain-node --help for flags supported by the exact release you built.

## eve commands

| Command | Purpose |
|---|---|
| eve network info | Read configured network information |
| eve connect | Save/connect using a network profile and endpoint |
| eve identity create | Generate a local client identity |
| eve identity show | Display public identity information |
| eve join | Request participant membership; use --scope for requested scopes |
| eve participation status | Read local participation status |
| eve node status | Read node status |
| eve language check FILE | Parse and validate a Vector Language source file |
| eve language compile FILE | Compile a Vector Language source file |
| eve program submit FILE | Submit a .vx program |
| eve transaction status ID | Read transaction status |
| eve ledger verify | Verify ledger data through the configured endpoint |
| eve ledger replay | Request replay verification |
| eve web4 summary | Read public Web4 registry summary |
| eve web4 submit FILE.json | Submit a typed Web4 operation from JSON |
| eve query PATH | Query an API path |
| eve reconstruct KIND ID | Request deterministic entity reconstruction |

Use eve COMMAND --help to inspect options and defaults for the exact binary. The CLI uses the API/client path; it does not run consensus as a signer.

## evechain-node commands

The node executable supports:
- init-key — create encrypted local node identity material and optional signer key material;
- migrate-key — migrate a legacy key through the explicit offline conversion path;
- rotate-key — rotate an encrypted identity/key envelope; and
- run — start the configured node runtime.

Use evechain-node --help and evechain-node COMMAND --help before running key-management commands. Store passphrases in a protected file or secret-injection mechanism. Creating a signer key does not admit it to a network; the public key must match the authorized signer membership in genesis/current state.

## Configuration

The node reads its strict TOML configuration through --config or EVECHAIN_CONFIG_FILE. See [Node configuration](CONFIGURATION.md) and [Run a node](../developers/RUN_A_NODE.md). Keep local identity material, signer keys, passphrases and generated deployment files out of source control.
