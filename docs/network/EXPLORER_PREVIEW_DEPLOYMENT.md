# Evechain Beta Explorer Preview

This is a Preview-only deployment path for `lab/free-codespaces-beta`. It
does not deploy a production Worker and does not configure the Live profile.

## GitHub environment

Create the repository environment `beta-preview`.

Add these environment variables:

- `CLOUDFLARE_ACCOUNT_ID`
- `EVECHAIN_BETA_MANIFEST_URLS`: two or more independent HTTPS manifest mirrors
- `EVECHAIN_BETA_EXPECTED_NETWORK_ID`
- `EVECHAIN_BETA_EXPECTED_GENESIS_COMMITMENT`: independently verified BLAKE3 commitment
- `EVECHAIN_BETA_EXPECTED_PROTOCOL_VERSION`
- `EVECHAIN_BETA_EXPECTED_QUORUM_THRESHOLD_BPS`: exact threshold committed in genesis
- `EVECHAIN_BETA_EXPECTED_SIGNER_EPOCH`
- `EVECHAIN_BETA_EXPECTED_MANIFEST_SEQUENCE`
- `EVECHAIN_BETA_EXPECTED_PREVIOUS_MANIFEST_HASH`: empty only for sequence 1
- `EVECHAIN_BETA_RPC_ALLOWED_HOSTS`: exact public DNS hostnames for manifest-approved RPCs

Add these environment secrets:

- `CLOUDFLARE_API_TOKEN`: scoped to deploy the Explorer Worker Preview
- `EVECHAIN_BETA_TRUSTED_SIGNERS_JSON`: public genesis signer records, independently checked against the ceremony artifact

## Deploy

Once the independent operators have published the canonical genesis, live seed
addresses, at least two RPC providers and the quorum-signed NetworkManifest v2:

1. Verify the genesis and manifest locally with `evechain-node verify-genesis`
   and `evechain-node verify-manifest`.
2. Independently verify the pinned values against the operator ceremony record.
3. Populate the `beta-preview` environment values and secrets.
4. Open Actions → **Evechain Beta Explorer Preview** → Run workflow on
   `lab/free-codespaces-beta`.

The workflow fails closed when the Beta trust anchor is incomplete. It never
falls back to a static RPC URL. The manifest mirrors are distribution
locations; the pinned genesis and signer set are the trust root.

The connected environment did not provide a Cloudflare deployment credential
or an existing Cloudflare project, so this workflow has not been executed by
this code change. A successful Worker Preview also does not prove ledger
finality: the Explorer intentionally continues to report
`finality_verified: false` until QC-chain and signer-membership history
verification is independently implemented and exercised.
