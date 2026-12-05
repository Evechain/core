# SDK package releases

This repository publishes the official Evechain SDK packages when a reviewed SemVer tag is pushed. The workflow is .github/workflows/publish-sdks.yml; the existing release workflow continues to build native artifacts and publish GHCR images.

## Published packages

| Ecosystem | Package / module | Source |
| --- | --- | --- |
| npm | @evechain/sdk | sdks/javascript |
| npm | @evechain/ts-sdk | sdks/typescript |
| PyPI | evechain-sdk | sdks/python |
| PyPI | evechain-native (optional extra) | bindings/python |
| crates.io | evebook-language (compiler dependency) | vendor/evebook |
| crates.io | evechain-types | crates/evechain-types |
| crates.io | evechain-core | crates/evechain-core |
| crates.io | evechain-sdk | sdks/rust |
| Go modules | github.com/evechain/core/sdks/go | sdks/go |

The Rust client depends on the published protocol-types and Evebook compiler crates. The optional Python extension is built from tagged source on Linux, macOS and Windows and uploaded alongside the pure Python package.

## One-time registry setup

Create a GitHub Actions environment named release. Add required reviewers and restrict deployment branches/tags according to the organization's release policy. The publishing jobs use this environment and request OIDC only in the registry-publishing job.

### PyPI

Create projects evechain-sdk and evechain-native on PyPI, or complete the initial upload once. For each project, add a Trusted Publisher with:
- Owner: Evechain
- Repository: core
- Workflow: publish-sdks.yml
- Environment: release

No long-lived PyPI token is needed after Trusted Publishing is configured. The workflow publishes both distributions in a dedicated, low-permission job and requests PyPI attestations.

### npm

npm requires the package to exist before its Trusted Publisher can be configured. For each scoped package, perform a one-time bootstrap upload (for example, publish a minimal `0.0.0` placeholder under the approved `@evechain` scope), then configure a Trusted Publisher in that package's settings:
- GitHub owner: Evechain
- Repository: core
- Workflow filename: publish-sdks.yml
- Environment: release
- Allow direct publishing with `npm publish`

The workflow uses Node 24 and npm CLI 11.5.1 or later, builds TypeScript output before packing, and publishes scoped packages with public access. npm trusted publishing automatically generates provenance for supported public repositories/packages, so no long-lived npm automation token is stored in GitHub. The workflow does not overwrite an existing immutable version.

### crates.io

The release publishes crates in dependency order: evebook-language, evechain-types, evechain-core, then evechain-sdk.

crates.io Trusted Publishing requires the crate to exist before a publisher can be configured. For first-time bootstrap, create the crate or add a temporary repository secret named CARGO_REGISTRY_TOKEN with a crates.io API token allowed to publish these crates. After each crate is present, configure its Trusted Publisher with:
- GitHub owner: Evechain
- Repository: core
- Workflow: publish-sdks.yml
- Environment: release

The workflow prefers CARGO_REGISTRY_TOKEN if present; otherwise it obtains a short-lived token via the crates.io Trusted Publishing action. Remove the long-lived secret once all crate publishers are configured.

### Go modules

Go module versions for a module nested in a repository directory require a directory-prefixed tag. The Go job creates sdks/go/vX.Y.Z at the same commit as the main vX.Y.Z tag. Consumers install with:

~~~sh
go get github.com/evechain/core/sdks/go@vX.Y.Z
~~~

The workflow fails rather than moving an existing nested tag that points to a different commit.

## Cutting a release

1. Merge the reviewed package and workflow changes to main.
2. Confirm the version in the root Cargo manifest, Rust crates, Python projects and both npm manifests is the exact version you intend to release.
3. Confirm the GitHub release environment and all registry Trusted Publishers have been configured.
4. Create and push a tag from the reviewed main commit, for example v0.2.0.
5. Monitor both Release and Publish SDK packages workflows. The SDK workflow validates tagged manifests, runs cross-language checks and the four-node acceptance suite, builds all Python distributions, then publishes each ecosystem package.
6. Verify installability from each public registry before announcing the release.

The workflow does not create the primary release tag. A tag/package-version mismatch fails before any publish job runs. Published registry versions are immutable; reruns skip versions that are already present rather than attempting to overwrite them.

## SDK operation access

All five SDKs expose the node's HTTP read/write surface and a generic signed-operation method, in addition to language-specific convenience helpers. The JavaScript/TypeScript clients expose `getJson`/`postJson` and generic `submitOperation`; Python uses `get_json`/`post_json` and `submit_operation`; Go uses `GetJSON`/`PostJSON` and `SubmitOperation`; Rust uses `get_json`/`post_json` and typed `submit_operation`.

Each SDK supports submitting generic operations using the participant key or a separately enrolled agent signer. The public signer interfaces accept managed or external signing callbacks where supported. Per-actor durable nonce state is isolated so multiple agents do not consume the participant's sequence. The node remains authoritative for enrollment, permissions, scopes, capabilities, signatures and consensus.

## Release scope and compatibility

The published clients expose the API surface implemented by this repository at the tagged commit, including typed and generic signed operations. They remain clients of the network, not alternate authorities: the Rust core, node API, authorization model and BFT consensus determine whether an operation is valid and final. An SDK method cannot grant a participant or agent permissions it has not been given.

A release is not a declaration that every SDK has identical convenience methods. The common protocol operation model and cross-language canonicalization vectors are the interoperability contract; consult each language guide for methods exposed by that implementation.
