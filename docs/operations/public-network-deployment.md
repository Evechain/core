# Public Network Deployment Checklist

The network has two deployment profiles: TESTNET and PRODUCTION. Both require a
single, shared genesis and an explicitly configured transfer `DrainPolicy`.
The protocol rejects transfers for any scope left `UNCONFIGURED`.

## Provisioning

Copy `config/drain-policy.template.json` to a secure operator-controlled file,
replace each `UNCONFIGURED` scope with an approved `CONFIGURED_BPS` value, then
generate node identities and genesis:

```bash
cargo build --release -p vnetwork-node
scripts/prepare-network-deployment.sh \
  --profile TESTNET \
  --network-id vector-testnet-1 \
  --output-dir deploy/testnet \
  --validators 4 \
  --bootstrap-seeds 0 \
  --drain-policy-file /secure/path/testnet-drain-policy.json
```

For production, use the full procedure in
[PRODUCTION_DEPLOYMENT.md](PRODUCTION_DEPLOYMENT.md), with four independent
validators, bootstrap seeds, real DNS names, a reviewed policy file and the
production preflight.

## Docker Compose

```bash
docker compose --env-file deploy/testnet/compose.env \
  -f deploy/docker-compose.testnet.yml config --quiet
docker compose --env-file deploy/testnet/compose.env \
  -f deploy/docker-compose.testnet.yml up -d
```

The testnet manifest starts four validators. Each node uses the same genesis but
its own encrypted node identity, validator key, passphrase and persistent data
volume. Do not copy a single validator key into multiple nodes.

## Kubernetes

The Kustomize base is `deploy/kubernetes`; the production overlay is
`deploy/kubernetes/production`. Generate four validator identities and two
bootstrap identities for the supplied StatefulSets, create the
`vnetwork-genesis` ConfigMap and the per-pod identity Secrets, then apply the
appropriate Kustomize overlay. The exact `kubectl create secret` commands are
in [PRODUCTION_DEPLOYMENT.md](PRODUCTION_DEPLOYMENT.md).

## Acceptance and operational gates

The CI workflow includes:
- A live four-node acceptance job that starts libp2p validator nodes, tests SDK
  operations, checks identical state roots, verifies 3-of-4 quorum and 2-of-4
  rejection, and restarts peers to exercise durable recovery.
- A deployment-readiness job that generates throwaway genesis/key sets, runs the
  production preflight, renders Docker Compose files, validates Kubernetes
  manifests and builds both Kustomize overlays.

CI validation cannot establish real DNS/TLS reachability, validator operator
independence, HSM/KMS key custody, infrastructure redundancy or production
backup/restore. These must be tested in the target environment before launch.
