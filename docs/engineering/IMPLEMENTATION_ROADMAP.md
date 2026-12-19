# Evechain Implementation Roadmap

| Stage | Scope | Target Crates / Files | Status |
|---|---|---|---|
| **1** | Baseline Audit Docs, CI/Release `--workspace`, Safe Scripts, Error-Handling Audit | `docs/engineering/*`, `.github/workflows/*`, `scripts/*`, workspace `crates/*/src/*` | Implemented |
| **2** | 3D Token Model Invariants, Checked Math, Canonical State Root & Genesis Commitment | `crates/evechain-types`, `crates/evechain-core` | Implemented (awaiting `cargo test` in CI/toolchain env) |
| **3** | Participant Identity, Scoped Grants & Multi-Key Wallet PoP + Permissions | `crates/evechain-types`, `crates/evechain-core` | Implemented (awaiting `cargo test` in CI/toolchain env) |
| **4** | Transactional Journal Storage, Post-Persistence Finality, Consensus-Verified Recovery | `crates/evechain-storage`, `crates/evechain-node` | Implemented (awaiting `cargo test` in CI/toolchain env) |
| **5** | Vector Language Signed Bundle Binding, Fixed-Point Integer Compiler, Complete `.vx`/`.vdx` Execution & ATLAS Fixture | `vendor/vectorspace`, `crates/evechain-core`, `examples/vector-language/*` | Implemented (hashes verified locally; compiler awaiting `cargo`) |
| **6** | Distributed Consensus Epochs, Signer-Set Commitments, Support/QC Strictness | `crates/evechain-consensus`, `crates/evechain-core`, `crates/evechain-node` | Implemented (awaiting `cargo test` in CI/toolchain env) |
| **7** | Real Storage/Consensus Health Checks, API Middleware Hardening, `evechain-api` Binary | `crates/evechain-node`, `crates/evechain-api` | Implemented (awaiting `cargo test` in CI/toolchain env) |
| **8** | Synchronize All 5 SDKs (`vector-network/2.1.0`, full signing schema), CLI, Next.js Explorer & Deploy Configs | `sdks/*`, `crates/evechain-cli`, `lib/*`, `app/*`, `config/*`, `deploy/*` | Implemented (JS & Python parity verified locally; Rust/Go/TS/Next awaiting toolchain) |
| **9** | Hardened `vContract` Rules & `vLoan` Escrow/Collateral/Interest Settlement | `crates/evechain-core` | Implemented (awaiting `cargo test` in CI/toolchain env) |
| **10** | Engineering, Security & Testing Documentation + Local Validation Suite | `README.md`, `ARCHITECTURE.md`, `SECURITY.md`, `docs/*`, `tests/*` | Implemented |


| **11** | IPFS Kubo replica pool and scoped resource reward settlement | `crates/evechain-ipfs`, `crates/evechain-core`, `crates/evechain-api` | Implemented in protocol 2.1.0 source; on-chain storage registry and storage-specific proofs/rewards remain future work |
