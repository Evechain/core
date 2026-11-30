# Global Deployment Architecture

The deployment tree contains:
- `deploy/Dockerfile.node` and `deploy/Dockerfile.api`: container builds.
- `deploy/docker-compose.beta.yml`: four-node beta with one shared genesis
  and separate encrypted signer identities.
- `deploy/docker-compose.public.yml`: single-host live topology example
  with four signers, a non-signer bootstrap seed and TLS RPC gateway. This
  is **not** a high-availability failure-domain design.
- `deploy/reverse-proxy/Caddyfile`: HTTPS RPC routing to healthy signer API
  backends.
- `deploy/systemd/vnetwork-node.service`: systemd service example.
- `deploy/kubernetes`: two bootstrap seed pods, four signer pods, stable
  StatefulSet DNS, headless P2P services, persistent volumes and ingress.
- `deploy/kubernetes/live`: LIVE profile, network ID and TLS
  ingress overlay.
- The tag-triggered release workflow builds and publishes version-matched
  `ghcr.io/vnetworkx/vnetwork-node` and `ghcr.io/vnetworkx/vnetwork-api`
  images. The Kubernetes node image tag is checked against the root Cargo
  package version by deployment CI.

## Shared genesis and identity provisioning

Use `scripts/prepare-network-deployment.sh` to generate one genesis and separate
Argon2id/AES-256-GCM encrypted node and signer keys. The tool refuses to
overwrite an existing generated key directory. All nodes in one network must
load the exact same genesis file. Each signer must have a distinct node ID,
signer public key, operator, key store and persistent data directory.

Both BETA and LIVE require an explicit, operator-approved
`DrainPolicy`; the kernel deliberately refuses transfers where a scope is
unconfigured. Copy and edit `config/drain-policy.template.json` first. Do not
commit generated key envelopes, passphrase files, or environment-specific
genesis data. The generated `deploy/beta/` and `deploy/live/`
directories are ignored by Git.

## Live readiness

Four active signers with unique node identities and no signer holding
more than one-third of total active supporting weight are required by the node's
live genesis safety check. Use separate infrastructure fault domains and
independent operators; four processes on one machine are not independent BFT
participants. Configure DNS, TLS, P2P reachability, KMS/HSM custody, backups,
recovery, monitoring and a coordinated proposal-version upgrade before launch.

CI validates the live four-node scenario and deployment manifests, but those
checks do not replace real-world DNS/TLS verification, independent signer
ownership, external key custody or disaster-recovery drills. See
[LIVE_DEPLOYMENT.md](../operations/LIVE_DEPLOYMENT.md) for the
operator runbook.
