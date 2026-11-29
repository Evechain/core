# Production Deployment Runbook

This runbook describes the supported four-validator production topology. It is an
operator runbook, not a claim that a public network is already live. Container
images are built and published by the tag-triggered release workflow; Kubernetes
manifests reference the version matching the root Cargo package. The Docker
Compose deployment is useful for staging and functional validation on one host;
it is **not** a highly available production fault-domain layout. Run production
validators under separate operators and independent hosts / zones / regions,
preferably with HSM/KMS-backed validator signing.

## 1. Preconditions

Before creating the production genesis:

- Select a permanent, unique network ID (for example `vector-main`). It must
  not contain `devnet` or `testnet`.
- Provision four independent validator operators. Each needs its own node
  identity, validator key, data volume, encrypted-key passphrase and backup.
  Four keys held by one operator or in one failure domain do not provide four
  independent fault domains.
- Choose and approve the transfer `DrainPolicy` economics. This is an explicit,
  genesis-committed protocol policy. The repository does not choose rates for
  operators.
- Provision real public DNS records, public P2P reachability, TLS termination,
  monitoring, secure backups, restore drills, incident response and coordinated
  validator-upgrade procedures.
- Keep generated private key envelopes and passphrase files outside Git and
  outside source-control artifacts.

## 2. Approve a drain policy

Start from `config/drain-policy.template.json`. It deliberately contains
`UNCONFIGURED` entries. Make an operator-approved copy and set every transfer
scope to `CONFIGURED_BPS` with an integer `bps` value from 0 through 10000.
Do not use the template unchanged: unconfigured scopes cause transfers to fail
closed.

Example shape only (the numbers are intentionally not supplied):

```json
{
  "policy_version": 1,
  "same_wallet": {"status": "CONFIGURED_BPS", "bps": 0},
  "different_wallets_same_region": {"status": "CONFIGURED_BPS", "bps": 0},
  "different_regions_same_space": {"status": "CONFIGURED_BPS", "bps": 0},
  "different_spaces": {"status": "CONFIGURED_BPS", "bps": 0}
}
```

Replace each `0` with the value approved by the network's governance process.
The sample is a JSON schema illustration, not a recommended economic policy.

## 3. Generate encrypted identities and shared genesis

Build or obtain the release node binary, then provision four validator identities
and at least one separate non-validator bootstrap identity:

```bash
cargo build --release -p vnetwork-node

scripts/prepare-network-deployment.sh \
  --profile PRODUCTION \
  --network-id vector-main \
  --output-dir deploy/production \
  --validators 4 \
  --bootstrap-seeds 1 \
  --rpc-domain rpc.your-domain.tld \
  --public-host p2p.your-domain.tld \
  --drain-policy-file /secure/path/approved-drain-policy.json
```

The script creates one shared `genesis.json`, four distinct encrypted
node/validator key pairs, one bootstrap identity, and per-identity passphrase
files. Key envelopes use Argon2id and AES-256-GCM. Private key and passphrase
files are restricted to the creating operator. The generated identity directory
is ignored by Git.

Run the fail-closed preflight:

```bash
scripts/production-preflight.sh deploy/production
```

It verifies the shared genesis, validator count and identity uniqueness,
voting-weight distribution, configured drain-policy scopes, encrypted key
envelopes, file permissions and DNS-name configuration. It cannot verify
operator independence, actual DNS records, reachability, certificate issuance,
HSM/KMS custody, external backups or live consensus.

## 4. Docker Compose staging topology

The supplied Compose topology includes four validators, one bootstrap seed and
a Caddy TLS/RPC gateway. Validate configuration before starting it:

```bash
docker compose --env-file deploy/production/compose.env \
  -f deploy/docker-compose.public.yml config --quiet

docker compose --env-file deploy/production/compose.env \
  -f deploy/docker-compose.public.yml up -d
```

Open TCP 80/443 only for the RPC gateway and the configured public P2P ports for
bootstrap/validator peers. Do not publish validator API ports directly. Ensure
`RPC_DOMAIN` resolves to the gateway and `PUBLIC_HOST` resolves to the P2P host.
Caddy obtains and renews HTTPS certificates automatically when DNS and inbound
ports are correct.

This is still a single-host topology example. It must not be treated as
fault-tolerant production when all validator containers share one machine,
power supply, storage system, network uplink or administrator.

## 5. Kubernetes production topology

Create a Git tag matching the Cargo release (for example `v0.2.0`) after the
release workflow has passed. It publishes `ghcr.io/vnetworkx/vnetwork-node:0.2.0`
and `ghcr.io/vnetworkx/vnetwork-api:0.2.0`. The production StatefulSets use
the node image. Keep the deployed tag or digest pinned during operation; do not
deploy an unreviewed `latest` tag.

The Kustomize production overlay is under `deploy/kubernetes/production`.
Provision two bootstrap seed identities when preparing this overlay:

```bash
scripts/prepare-network-deployment.sh \
  --profile PRODUCTION \
  --network-id vector-main \
  --output-dir deploy/production \
  --validators 4 \
  --bootstrap-seeds 2 \
  --rpc-domain rpc.your-domain.tld \
  --public-host p2p.your-domain.tld \
  --drain-policy-file /secure/path/approved-drain-policy.json
scripts/production-preflight.sh deploy/production
```

Create the shared genesis ConfigMap:

```bash
kubectl create namespace vnetwork
kubectl create configmap vnetwork-genesis -n vnetwork \
  --from-file=genesis.json=deploy/production/genesis.json
```

The StatefulSets use the versioned node images published by the release workflow.
Create a namespace-scoped read-only GHCR pull secret (use a machine account or
fine-grained credential with package read access; do not use an account password):

```bash
read -rsp "GHCR read:packages token: " GHCR_READ_TOKEN
echo
kubectl create secret docker-registry ghcr-pull -n vnetwork \
  --docker-server=ghcr.io \
  --docker-username="$GHCR_USERNAME" \
  --docker-password="$GHCR_READ_TOKEN"
unset GHCR_READ_TOKEN
```

Alternatively, make both GHCR packages public and remove the `imagePullSecrets`
references from the StatefulSets.

Create the validator secret. The StatefulSet selects one secret key per pod
using its stable name (`vnetwork-validator-0` through `vnetwork-validator-3`):

```bash
kubectl create secret generic vnetwork-validator-identities -n vnetwork \
  --from-file=vnetwork-validator-0-node-identity.json=deploy/production/validator-1/node-identity.json \
  --from-file=vnetwork-validator-0-validator-key.json=deploy/production/validator-1/validator-key.json \
  --from-file=vnetwork-validator-0-passphrase=deploy/production/validator-1/key-passphrase \
  --from-file=vnetwork-validator-1-node-identity.json=deploy/production/validator-2/node-identity.json \
  --from-file=vnetwork-validator-1-validator-key.json=deploy/production/validator-2/validator-key.json \
  --from-file=vnetwork-validator-1-passphrase=deploy/production/validator-2/key-passphrase \
  --from-file=vnetwork-validator-2-node-identity.json=deploy/production/validator-3/node-identity.json \
  --from-file=vnetwork-validator-2-validator-key.json=deploy/production/validator-3/validator-key.json \
  --from-file=vnetwork-validator-2-passphrase=deploy/production/validator-3/key-passphrase \
  --from-file=vnetwork-validator-3-node-identity.json=deploy/production/validator-4/node-identity.json \
  --from-file=vnetwork-validator-3-validator-key.json=deploy/production/validator-4/validator-key.json \
  --from-file=vnetwork-validator-3-passphrase=deploy/production/validator-4/key-passphrase
```

Create the two bootstrap pod secret entries from the two generated seed folders:

```bash
kubectl create secret generic vnetwork-bootstrap-identities -n vnetwork \
  --from-file=vnetwork-bootstrap-0-node-identity.json=deploy/production/bootstrap-seed-1/node-identity.json \
  --from-file=vnetwork-bootstrap-0-passphrase=deploy/production/bootstrap-seed-1/key-passphrase \
  --from-file=vnetwork-bootstrap-1-node-identity.json=deploy/production/bootstrap-seed-2/node-identity.json \
  --from-file=vnetwork-bootstrap-1-passphrase=deploy/production/bootstrap-seed-2/key-passphrase
```

Issue the TLS secret from your real certificate and private key, then render/apply:

```bash
kubectl create secret tls vnetwork-rpc-tls -n vnetwork \
  --cert=/secure/path/fullchain.pem --key=/secure/path/privkey.pem

kubectl apply -k deploy/kubernetes/production
kubectl rollout status statefulset/vnetwork-bootstrap -n vnetwork
kubectl rollout status statefulset/vnetwork-validator -n vnetwork
```

Replace `rpc.your-domain.tld` in `deploy/kubernetes/production/ingress.yaml`,
`bootstrap-statefulset.yaml`, and `validator-statefulset.yaml` with your real
RPC DNS name before applying. The production directory is self-contained so
Kustomize can build it with the default path restrictions. Protect Kubernetes Secrets with
encryption at rest, least-privilege RBAC, audit logging and an external secrets
manager. The manifest uses per-pod secrets and persistent volumes, but does not
configure your cloud provider's KMS. The production validator StatefulSet uses
hard topology-spread constraints across zones and Kubernetes hosts, so schedule
four validators on at least four distinct worker hosts across independent
failure zones. The production bootstrap StatefulSet similarly places its two
seed pods on separate hosts. The PodDisruptionBudgets require at least three
validators and one bootstrap seed to remain available during voluntary
disruptions; they do not protect against simultaneous machine, zone, network or
operator failures.

## 6. Release, monitoring and recovery gates

Before announcing the network:

1. Verify all four validator identities in genesis match the running nodes and
   that each validator operator controls only its intended key.
2. Check `/healthz`, `/readyz`, `/v1/network/status`, `/v1/consensus/status`,
   `/v1/ledger/proofs` and `/v1/ledger/replay` on each validator.
3. Run the live four-node acceptance workflow, including 3-of-4 finality,
   2-of-4 rejection, restart/WAL recovery and state-root convergence.
4. Test backup restore on a separate host, power loss, network partition,
   stale-peer rejoin, validator key rotation and coordinated protocol upgrade.
5. Confirm alerting for peer count, validator availability, consensus lag,
   failed proposals, WAL/equivocation-store health, disk capacity, RPC latency
   and certificate expiry.

The consensus upgrade to proposal version 2 is coordinated: every validator
must run a compatible release before consensus resumes. Do not operate a mixed
version 1/version 2 quorum.

Production launch remains blocked until independent operators, real DNS/TLS,
secure key custody, tested backup/restore and the live multi-node acceptance
are demonstrated in the target infrastructure.

## 7. systemd installation

For a separately managed Linux host, create the dedicated service account and
copy the validated node binary, configuration, encrypted key envelope and
passphrase into root-owned directories. Grant only the service account the
minimum access needed to read its own key and write its own data:

```bash
sudo useradd --system --home /var/lib/vnetwork --shell /usr/sbin/nologin vnetwork
sudo install -d -o root -g vnetwork -m 0750 /etc/vnetwork
sudo install -d -o vnetwork -g vnetwork -m 0700 /etc/vnetwork/keys
sudo install -d -o vnetwork -g vnetwork -m 0700 /var/lib/vnetwork
sudo install -o root -g vnetwork -m 0440 node.env /etc/vnetwork/node.env
sudo install -o root -g vnetwork -m 0440 node.toml /etc/vnetwork/node.toml
sudo install -o vnetwork -g vnetwork -m 0600 node-identity.json /etc/vnetwork/keys/node-identity.json
sudo install -o vnetwork -g vnetwork -m 0600 validator-key.json /etc/vnetwork/keys/validator-key.json
sudo install -o vnetwork -g vnetwork -m 0600 key-passphrase /etc/vnetwork/key-passphrase
sudo systemctl enable --now vnetwork-node
```

The `node.env` and `node.toml` files must reference the matching genesis,
network ID/profile/name, `/etc/vnetwork/keys/node-identity.json`,
`/etc/vnetwork/keys/validator-key.json`, `/etc/vnetwork/key-passphrase` and
data directory. The key envelopes and passphrase are intentionally owned by the
service account with mode `0600`: the node enforces strict owner-only
permissions for both. Keep the source identity directory and backups encrypted
and access controlled. Validate the actual resulting file modes and ownership
before starting the service.

