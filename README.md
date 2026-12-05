# Evechain Core

Evechain Core is the reference implementation of **Vector Network**: a multi-node protocol whose shared state is governed by a deterministic Rust state machine, signer consensus and a verifiable event history.

**Vector Network is Web4.** Web4 is the network itself—not a second network, optional application layer or product deployed on top of it. The protocol brings together people, entities, agents, participants, nodes, spaces, regions, wallets, tokens, contracts and the operations that change their state.

This repository contains the protocol implementation, node runtime, API, command-line tools, language frontend integration, SDKs, native bindings, Explorer and deployment assets. It is software for building and operating a network; it is not, by itself, evidence that a public Live network has been launched.

## What the implementation does

At the centre of the system is a Rust protocol engine. Clients submit signed requests; the engine checks authority and protocol rules, stages deterministic state transitions and produces events. Signers independently verify proposals and support them. A weighted quorum certificate establishes finality, and storage persists the certified commit alongside the event history. Nodes exchange proposals, supports, certificates and missing commits over the peer network.

The implementation includes:

- **Protocol state and canonical types** — identities, signed operations, Spaces, Regions, Wallets, three-dimensional token values, contracts, loans and Web4 principals.
- **Authorization** — participant scopes, wallet key permissions, Entity ownership and controller rules, Agent assignments and scoped READ, WRITE, OWN and ACT capabilities.
- **Consensus** — signer membership and epochs, proposal validation, weighted quorum tracking, equivocation evidence, round changes and finality certificates.
- **Durability and verification** — append-only event and consensus logs, certified checkpoints, recovery checks, event replay, state-root comparison and entity reconstruction.
- **Node networking** — libp2p peer discovery, gossip, synchronization, relay support and an attached HTTP/WebSocket API.
- **Developer interfaces** — the vn CLI, Rust/JavaScript/TypeScript/Python/Go SDK source, .vx and .vdx language support, native bindings and a Next.js Explorer.

The Rust kernel is authoritative. SDKs, API handlers, the CLI and Explorer are clients or interfaces to that protocol; they do not define an alternative ledger or independently decide consensus.

## Start here

The fastest route to a working development environment is the four-node local Sandbox. It creates a disposable network on loopback interfaces and is intended for development and acceptance testing—not public traffic.

### Prerequisites

For the full repository workflow, use:

- Rust stable with rustfmt and clippy.
- Node.js 22 and Bun.
- Python 3.11.
- Go 1.22.
- Bash and the usual local development tools, including curl.

A Rust-only change does not require every language tool locally, but the cross-language CI job does.

### Run the local network

~~~bash
git clone https://github.com/Evechain/core.git
cd core

./scripts/sandbox-up.sh
./scripts/health-check.sh
~~~

The sandbox exposes four local node APIs on ports 18081–18084. Inspect the first node:

~~~bash
curl -fsS http://127.0.0.1:18081/healthz
curl -fsS http://127.0.0.1:18081/v1/network/info
~~~

Stop the sandbox with:

~~~bash
./scripts/sandbox-down.sh
~~~

The script owns its sandbox directory and deliberately refuses unsafe cleanup of unmanaged data. Do not point it at an existing node data directory.

### Run the Explorer

In a second terminal, from the repository root:

~~~bash
bun install --frozen-lockfile
export VNETWORK_API_URL=http://127.0.0.1:18081
bun run dev
~~~

Open http://localhost:3000. The Explorer reads network data through the server-side API proxy. It does not host consensus or replace a node.

For a first SDK integration, participant enrollment and object creation, use the [Developer Quickstart](docs/developers/QUICKSTART.md).

## Architecture at a glance

~~~text
.vx / .vdx source
        |
        v
Vector Language frontend (v-langx)
        |
        v
Signed client request -----> HTTP / WebSocket API
                                  |
                                  v
                         Rust protocol engine
                         validate -> stage -> events
                                  |
                                  v
                          Consensus proposal
                                  |
                                  v
                       Independent signer support
                                  |
                                  v
                          Quorum certificate
                                  |
                                  v
                    Certified storage and recovery
                                  |
                                  v
                       P2P replication / replay
~~~

The protocol's default BFT quorum threshold is 6,667 basis points (66.67%) of active signer weight. A certificate binds the proposal to the network, genesis, protocol version, signer set, epoch, parent commitment, state roots and ordered events. See the [Architecture Guide](ARCHITECTURE.md) for the component and trust-boundary model.

## Repository guide

| Path | Responsibility |
| --- | --- |
| **crates/vnetwork-types** | Canonical protocol types, identities, events, operations and commitments |
| **crates/vnetwork-core** | Authoritative state machine, authorization, validation, transitions, language execution, replay and reconstruction |
| **crates/vnetwork-consensus** | Signer membership, proposal support, quorum certificates, equivocation and finality |
| **crates/vnetwork-storage** | Event and consensus WALs, checkpoints, indexes and recovery |
| **crates/vnetwork-node** | Node lifecycle, P2P networking, replication, synchronization and signer runtime |
| **crates/vnetwork-api** | HTTP and WebSocket API |
| **crates/vnetwork-cli** | vn developer and operator CLI |
| **sdks/** | Rust, JavaScript, TypeScript, Python and Go client implementations |
| **vendor/vectorspace** | Pinned Vector Language frontend (v-langx 1.2.0) |
| **bindings/**, **include/** | Native Node/Python bindings and C header |
| **app/**, **components/**, **lib/** | Next.js Explorer and server-side API proxy |
| **deploy/**, **config/**, **scripts/** | Deployment manifests, examples and operational tooling |
| **tests/**, **examples/** | Unit, integration, parity, acceptance tests and working examples |

The root Rust package **vnetworkx** and its **v_kernelx** library are retained as a compatibility interface. The active network implementation is in the **crates/** workspace.

## Documentation

| Read this | When you need to... |
| --- | --- |
| [Documentation index](docs/README.md) | Find the right guide |
| [Architecture](ARCHITECTURE.md) | Understand component boundaries and state flow |
| [Developer Quickstart](docs/developers/QUICKSTART.md) | Start Sandbox, use an SDK and connect the Explorer |
| [Run a Node](docs/developers/RUN_A_NODE.md) | Join an existing network |
| [HTTP API reference](docs/reference/HTTP_API.md) | Integrate with the HTTP/WebSocket surface |
| [Configuration reference](docs/operations/CONFIGURATION.md) | Configure a node or service |
| [Live Deployment Runbook](docs/operations/LIVE_DEPLOYMENT.md) | Provision and operate a Beta or Live deployment |
| [Web4 protocol foundation](docs/web4/WEB4_PROTOCOL_FOUNDATION.md) | Understand Persons, Entities, Agents and capabilities |
| [Vector Language specification](docs/language/LANGUAGE_SPECIFICATION.md) | Work with .vx and .vdx |
| [SDK guides](docs/sdk/README.md) | Choose a language client |
| [Security policy](SECURITY.md) | Handle keys, deployment risks and vulnerability reports |
| [Contributing](CONTRIBUTING.md) | Run checks and submit changes |

The engineering records under **docs/engineering/** are retained as implementation and verification history. Their filenames—including documents containing “FINAL”—are not a live service guarantee or a substitute for the code and current CI configuration.

## Network profiles and operational boundaries

The node configuration recognises three profiles:

- **Sandbox** — local development and disposable acceptance environments.
- **Beta** — shared pre-release network environments.
- **Live** — permanent network operation with stricter configuration and custody requirements.

A node joining an existing network must use that network's exact shared genesis, network ID, protocol version and operator-issued configuration. A full node does not automatically become a signer. Signer membership is established by the network's committed genesis or a certified membership transition.

Live operation requires independent signer operators and failure domains, a reviewed drain policy, reachable P2P infrastructure, TLS, monitoring, protected backups, tested recovery and an incident process. The included single-host Compose topology is for staging and functional validation; it is not a decentralised production topology. Passing CI does not provision those external controls or declare a public network live.

## Validation

The required CI workflow checks Rust formatting and builds across Ubuntu, Windows and macOS; runs Rust tests and Clippy; verifies JavaScript, TypeScript, Python and Go SDK parity; validates the Explorer; checks shell scripts and configuration; runs four-node acceptance; and performs Beta/Live deployment-readiness checks.

For local commands and the full contribution checklist, see [CONTRIBUTING.md](CONTRIBUTING.md).

## Security

Do not commit private keys, passphrases, credentials, generated deployment directories or production data. Keep node, participant, wallet, Agent and signer identities separate. Every network write must pass signature, nonce, authorization, state-transition and consensus verification. An LLM response or local agent decision is not network authority.

Read [SECURITY.md](SECURITY.md) before operating a node or changing protocol-sensitive code.
