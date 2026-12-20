# Documentation

This is the documentation entry point for Evechain Core. The guides describe the implementation and operational interfaces in this repository. When a statement conflicts with code, tests, the current API router or a current workflow, the implementation is authoritative and the discrepancy should be corrected.

## Start by role

| Role | Read first |
|---|---|
| Application developer | [Developer quickstart](developers/QUICKSTART.md), then [SDK overview](sdk/README.md) |
| Protocol contributor | [Architecture](../ARCHITECTURE.md), [Contributing](../CONTRIBUTING.md) and [engineering references](engineering/README.md) |
| Node operator | [Run a node](developers/RUN_A_NODE.md), [node configuration](operations/NODE_CONFIGURATION.md) and [live deployment](operations/LIVE_DEPLOYMENT.md) |
| Application/Agent integrator | [Web4 protocol foundation](web4/WEB4_PROTOCOL_FOUNDATION.md) and [protocol operation reference](reference/OPERATIONS.md) |
| Evebook author | [Language guide](language/README.md) |
| API integrator | [HTTP API](reference/HTTP_API.md) |
| Release/registry maintainer | [SDK release procedure](sdk/RELEASING.md) and .github/workflows/ |

## Documentation map

- [Architecture](../ARCHITECTURE.md) — implementation boundaries and request-to-commit flow.
- [Developers](developers/README.md) — application onboarding, identity custody, node operation and network use.
- [SDKs](sdk/README.md) — published packages and language-specific clients.
- [Language](language/README.md) — Evebook compiler, .vx programs and .vdx modules.
- [Web4](web4/WEB4_PROTOCOL_FOUNDATION.md) — Person, Entity, Agent and capability semantics.
- [Economy](economy/README.md) — token vectors, AuthRatio, lending, DeEco accounting and cross-network transport maturity.
- [Operations](operations/README.md) — network provisioning, configuration, monitoring and recovery.
- [Reference](reference/README.md) — API, CLI, typed operations and node configuration.
- [Engineering](engineering/README.md) — consensus/storage invariants and verification strategy.
- [Maintainers](maintainers/README.md) — repository maintenance and historical engineering records.

## Source of truth

The current protocol implementation lives in crates/evechain-types, crates/evechain-core, crates/evechain-consensus and crates/evechain-storage. Node orchestration is in crates/evechain-node; route registration is in crates/evechain-api/src/server.rs; CLI commands are declared in crates/evechain-cli/src/main.rs; SDK surfaces are under sdks/; Evebook compiler source is under vendor/evebook.

Deployment behavior is implemented by config/, deploy/, scripts/ and .github/workflows/. Actual release and CI results are on GitHub Actions; documentation alone is not a deployment or release attestation.

The documents under [maintainer history](maintainers/history/README.md) are archived snapshots. They are retained for traceability and are not statements of the present release state, open defects or deployment health.
