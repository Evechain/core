# Documentation

This index is the entry point for the Evechain Core documentation. The guides describe the implementation in this repository; where a guide conflicts with source code, tests or the current workflow, report the discrepancy and update the documentation with the implementation.

## Start with a task

| Task | Guide |
|---|---|
| Build the workspace and run a local four-node network | [Developer quickstart](developers/QUICKSTART.md) |
| Join an existing network as a node operator | [Run a node](developers/RUN_A_NODE.md) |
| Join as an application participant | [SDK overview](sdk/README.md) and [network operations](developers/NETWORK_OPERATIONS.md) |
| Understand every protocol write operation | [Operation reference](reference/OPERATIONS.md) |
| Manage participant/node/Agent keys safely | [Identity and key custody](developers/IDENTITY_AND_KEY_CUSTODY.md) |
| Provision a new Beta or Live network | [Live deployment](operations/LIVE_DEPLOYMENT.md) |
| Understand protocol responsibilities and crate boundaries | [Architecture overview](architecture/overview.md) |
| Inspect HTTP and WebSocket endpoints | [HTTP API reference](reference/HTTP_API.md) |
| Use the eve CLI | [CLI reference](reference/CLI.md) |
| Configure a node | [Configuration reference](reference/CONFIGURATION.md) |

## Documentation areas

- **[Architecture](architecture/overview.md)** — runtime components, authority boundaries and data flow.
- **[Developers](developers/README.md)** — application onboarding, identity lifecycle, network operations and node participation.
- **[SDKs](sdk/README.md)** — package names, installation and language-specific guides.
- **[Language](language/README.md)** — Evebook/Vector Language syntax, compilation, modules and submission.
- **[Operations](operations/README.md)** — deployment, configuration, monitoring and recovery.
- **[Reference](reference/README.md)** — CLI, HTTP API, protocol operation payloads and configuration details.
- **[Web4](web4/WEB4_PROTOCOL_FOUNDATION.md)** — identities, entities, agents and capabilities.
- **[Engineering](engineering/README.md)** — consensus and storage invariants, verification and testing strategy.
- **[Maintainers](maintainers/README.md)** — repository maintenance and historical engineering records.

## Project metadata and data classification

The root [repository metadata manifest](../repository-metadata.yml) is the machine-readable record of this project's purpose, component boundaries, data sensitivity classifications, security-framework references and assurance status. It distinguishes public source material from credentials and production operational data that must never be committed.

Framework references in the manifest are not certifications or compliance attestations. Control mappings and independent assessments are marked explicitly rather than implied.

## Source of truth

Protocol behavior is implemented in crates/; API routes are registered in crates/evechain-api/src/server.rs; CLI commands are defined in crates/evechain-cli/src/main.rs; deployment behavior is implemented by scripts/ and deploy/; CI requirements are defined in .github/workflows/.

The documents under [maintainer history](maintainers/history/README.md) are archived audit and planning snapshots. They are retained for context and are not statements of the current release status or an alternative to current CI results.
