# Contributing

Contributions should improve the implementation without weakening the protocol's guarantees or making the documentation promise behavior that the code does not provide.

## Before opening a pull request

1. Read [Architecture](ARCHITECTURE.md) and [Security](SECURITY.md).
2. Find the owner of the behavior you are changing. Protocol state belongs in crates/vnetwork-core; shared wire types belong in crates/vnetwork-types; consensus, persistence, node runtime and API concerns belong in their respective crates.
3. Check whether the change alters canonical bytes, a signature payload, serialized fields, a hash domain, protocol version, genesis commitment or SDK wire format. Treat any such change as a protocol-compatibility change.
4. Add tests for both accepted and rejected behavior. Update the relevant documentation and examples in the same change.

Keep pull requests focused. Explain the invariant or user-facing behavior being changed, the risks, how it was tested and any compatibility or migration requirements.

## Development environment

The repository's CI uses Rust stable with rustfmt and clippy, Node.js 22 and Bun, Python 3.11, and Go 1.22.

Install only the toolchains needed for the area you are changing during local development. The full CI matrix and cross-language checks require all of them.

~~~bash
git clone https://github.com/Evechain/core.git
cd core
cargo metadata --no-deps --format-version 1
~~~

Build the Rust workspace:

~~~bash
cargo check --workspace --all-targets --all-features
cargo build --workspace
~~~

## Required local checks

The following commands reflect the repository CI workflow. Run the checks relevant to your change before submitting; the pull request must still pass the complete required workflow.

### Rust formatting

CI formats first-party workspace packages individually so the separately pinned VectorSpace vendor tree is not accidentally reformatted:

~~~bash
for package in \
  vnetworkx \
  vnetwork-types \
  vnetwork-core \
  vnetwork-storage \
  vnetwork-consensus \
  vnetwork-api \
  vnetwork-node \
  vnetwork-cli \
  vnetwork-sdk; do
  cargo fmt --check --package "$package"
done
~~~

### Rust compile, test, lint and vendor validation

~~~bash
cargo check --workspace --all-targets --all-features
cargo test --workspace --all-features
cargo build --workspace --release
cargo clippy --workspace --all-targets --all-features -- -D warnings

cargo check --manifest-path vendor/vectorspace/Cargo.toml --all-targets
cargo test --manifest-path vendor/vectorspace/Cargo.toml
./scripts/sync-vectorspace.sh --check
~~~

The root workspace deliberately excludes vendor/vectorspace. The vendor package is pinned separately and its source should only change through a reviewed synchronization process.

### SDK and Explorer checks

Install the locked JavaScript dependencies:

~~~bash
bun install --frozen-lockfile
~~~

The CI cross-language job runs JavaScript, TypeScript, Python and Go parity checks, Go tests/builds, TypeScript type-checking, Python unit tests and Node test suites. Its principal commands include:

~~~bash
node tests/cross_language/verify_parity.mjs
bun tests/cross_language/verify_parity.ts
python3 tests/cross_language/verify_parity.py
go -C tests/cross_language run .
go -C sdks/go test ./...
go -C sdks/go build ./...
go -C examples/go build ./...
./node_modules/.bin/tsc -p sdks/typescript/tsconfig.json --noEmit
node --test tests/cross_language/sdk_parity.test.mjs tests/explorer/integrity_and_crypto.test.mjs
python3 -m unittest discover -s tests/cross_language -p "test_*.py"
~~~

For the Next.js application:

~~~bash
./node_modules/.bin/tsc --noEmit
npm run lint
npm run build
~~~

For shell scripts and configuration:

~~~bash
for script in scripts/*.sh tests/cross_language/*.sh tests/e2e/*.sh tests/multi_node/*.sh; do
  bash -n "$script"
done

bash tests/e2e/script_safety.test.sh

python3 -c 'import glob, tomllib; [tomllib.load(open(p, "rb")) for p in glob.glob("config/*.toml")]'
~~~

### Multi-node and deployment acceptance

The CI workflow also exercises a disposable four-node network and Beta/Live deployment readiness. These checks cover more than a compile or unit-test pass:

~~~bash
bash tests/multi_node/run_multi_node_acceptance.sh
~~~

For deployment work, use the provisioning and validation scripts documented in [Live Deployment](docs/operations/LIVE_DEPLOYMENT.md). Do not use production credentials or real signer keys in local or CI fixtures.

## Where changes belong

| Change | Primary location | Expected coverage |
| --- | --- | --- |
| Shared IDs, payloads, serialization, events or operations | crates/vnetwork-types | Canonical vectors and compatibility tests |
| State, authorization, token rules, Web4 or language execution | crates/vnetwork-core | Positive/negative transition, replay and state-root tests |
| Signer membership, support, quorum or finality | crates/vnetwork-consensus | Signature, quorum, epoch and equivocation tests |
| WAL, checkpoint or recovery behavior | crates/vnetwork-storage | Crash-boundary, integrity and recovery tests |
| Peer transport, replication or node lifecycle | crates/vnetwork-node | Configuration, security and multi-node tests |
| HTTP route, middleware or WebSocket behavior | crates/vnetwork-api | Handler/authentication tests and API documentation |
| Client signing or SDK behavior | sdks/ | Cross-language parity and examples |
| Language grammar or compiler | vendor/vectorspace | Vendor sync, compiler and conformance tests |
| Explorer presentation or proxy | app/, components/, lib/ | TypeScript, lint, build and integrity tests |

Avoid copying protocol logic into clients. SDKs should construct and sign requests; the Rust engine remains responsible for authoritative validation and state transitions.

## Protocol-change checklist

For a change that can affect ledger history or signer agreement, answer these questions in the pull request:

- Does every honest node derive the same result from the same committed input?
- Are the operation's actor, scope, nonce and authorization checked by the core?
- Does the transition fail atomically when validation fails?
- Are emitted events sufficient to validate and replay the transition?
- Are state roots and proposal/certificate bindings still correct?
- Can recovery detect partial writes or mismatched logs?
- Do all language clients produce the same canonical signing bytes?
- Does the change require a protocol version bump, coordinated signer upgrade or certified migration?

Do not silently change a deployed network's genesis or reinterpret historical events.

## Security and repository hygiene

Never commit real credentials, keys, passphrases, production genesis secrets, generated deployment folders, personal data or node storage. Use clearly disposable test identities and fixtures.

Do not weaken tests, remove platform coverage, bypass Clippy, skip parity checks or change CI requirements just to obtain a green result. When a check exposes a defect, fix the underlying issue or explain a genuine platform constraint with evidence.

## Documentation standard

Documentation is part of the implementation contract. Describe what the code does today, distinguish verified behavior from operator responsibilities, state important limitations and link to the source of truth. Do not present a planned feature, old audit result or local demo as a production guarantee.

When a command, environment variable, API route, wire format or deployment manifest changes, update the relevant reference page and example in the same pull request.
