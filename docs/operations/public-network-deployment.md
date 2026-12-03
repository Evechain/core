# Evechain Public Network Deployment Checklist

The network has two deployment profiles: BETA and LIVE. Both require a
single, shared genesis and an explicitly configured transfer `DrainPolicy`.
The protocol rejects transfers for any scope left `UNCONFIGURED`.

## Provisioning

Copy `config/drain-policy.template.json` to a secure operator-controlled file,
replace each `UNCONFIGURED` scope with an approved `CONFIGURED_BPS` value, then
generate node identities and genesis:

```bash
cargo build --release -p vnetwork-node
scripts/prepare-network-deployment.sh \
  --profile BETA \
  --network-id vector-beta-1 \
  --output-dir deploy/beta \
  --signers 4 \
  --bootstrap-seeds 0 \
  --drain-policy-file /secure/path/beta-drain-policy.json
```

For live, use the full procedure in
[LIVE_DEPLOYMENT.md](LIVE_DEPLOYMENT.md), with four independent
signers, bootstrap seeds, real DNS names, a reviewed policy file and the
live preflight.

## Docker Compose

```bash
docker compose --env-file deploy/beta/compose.env \
  -f deploy/docker-compose.beta.yml config --quiet
docker compose --env-file deploy/beta/compose.env \
  -f deploy/docker-compose.beta.yml up -d
```

The beta manifest starts four signers. Each node uses the same genesis but
its own encrypted node identity, signer key, passphrase and persistent data
volume. Do not copy a single signer key into multiple nodes.

## Kubernetes

The Kustomize base is `deploy/kubernetes`; the live overlay is
`deploy/kubernetes/live`. Generate four signer identities and two
bootstrap identities for the supplied StatefulSets, create the
`vnetwork-genesis` ConfigMap and the per-pod identity Secrets, then apply the
appropriate Kustomize overlay. The exact `kubectl create secret` commands are
in [LIVE_DEPLOYMENT.md](LIVE_DEPLOYMENT.md).

## Acceptance and operational gates

The CI workflow includes:
- A live four-node acceptance job that starts libp2p signer nodes, tests SDK
  operations, checks identical state roots, verifies 3-of-4 quorum and 2-of-4
  rejection, and restarts peers to exercise durable recovery.
- A deployment-readiness job that generates throwaway genesis/key sets, runs the
  live preflight, renders Docker Compose files, validates Kubernetes
  manifests and builds both Kustomize overlays.

CI validation cannot establish real DNS/TLS reachability, signer operator
independence, HSM/KMS key custody, infrastructure redundancy or live
backup/restore. These must be tested in the target environment before launch.
