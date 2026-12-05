# Documentation

This index is the entry point for documentation maintained with Evechain Core. Choose a guide by the task you are trying to complete.

## Start with the system

- [Repository overview](../README.md) — what is in this repository and how to start the local Sandbox.
- [Architecture](../ARCHITECTURE.md) — the Rust protocol engine, consensus, storage, node runtime, API and client boundaries.
- [Security policy](../SECURITY.md) — private vulnerability reporting, key custody, protocol security and operational safeguards.
- [Contributing](../CONTRIBUTING.md) — development setup, checks, code ownership and protocol-change expectations.

## Build an application

- [Developer Quickstart](developers/QUICKSTART.md) — launch the local four-node Sandbox, connect an SDK and run the Explorer.
- [Run a Node](developers/RUN_A_NODE.md) — configure a node to join an existing network.
- [HTTP API reference](reference/HTTP_API.md) — route inventory, authentication model and WebSocket entry point.
- [SDK guide index](sdk/README.md) — Rust, JavaScript, TypeScript, Python and Go client guides.
- [Vector Language specification](language/LANGUAGE_SPECIFICATION.md) — .vx programs, .vdx modules and compiler boundary.
- [Compiler pipeline](language/COMPILER_PIPELINE.md) and [program submission](language/PROGRAM_SUBMISSION.md) — source compilation and submission lifecycle.

## Understand the protocol

- [Web4 Protocol Foundation](web4/WEB4_PROTOCOL_FOUNDATION.md) — Person, Entity, Agent, Participant and Node; capability rights and migration constraints.
- [Canonical terminology](TERMINOLOGY.md) — profile names, signer terminology, Web4 principals and rights.
- [Architecture decisions](engineering/ARCHITECTURE_DECISIONS.md) — selected design decisions recorded by the project.

## Operate a network

- [Configuration reference](operations/CONFIGURATION.md) — profiles, configuration files, environment variables and secret handling.
- [Live Deployment Runbook](operations/LIVE_DEPLOYMENT.md) — provisioned signer topology, key material, preflight and deployment procedures.
- [Run a Node](developers/RUN_A_NODE.md) — joining an existing network.
- [Node monitoring](operations/NODE_MONITORING.md) and [node recovery](operations/NODE_RECOVERY.md) — operational checks and recovery procedures.
- [Testing strategy](engineering/TESTING_STRATEGY.md) — current test categories and validation intent.

## Reference directories

| Directory | Contents |
| --- | --- |
| developers/ | Application development, onboarding and node setup |
| reference/ | API and implementation reference |
| sdk/ | Per-language SDK guides |
| language/ | Vector Language syntax, compiler and submission |
| web4/ | Web4 protocol model and authority rules |
| operations/ | Node configuration, deployment, monitoring and recovery |
| engineering/ | Design notes, audit records, verification reports and repair history |
| final-product/ | Product and network acceptance reference documents |

## How to read engineering records

The files in engineering/ include point-in-time audits, defect registers, remediation notes, test records and implementation plans. They are retained because they document engineering history. A filename containing “FINAL”, “COMPLETE” or “ACCEPTANCE” does not establish that the result describes the current commit or that an external production deployment is operating.

For current behavior, use the source code and the CI workflow at the commit you are reviewing. For current operational procedures, use the focused guides in operations/ and the repository's deployment manifests and scripts. If a historical report conflicts with the implementation, the implementation and its current tests are authoritative.
