# Public Beta Deployment (`BETA` Profile)

Use `deploy/docker-compose.beta.yml` or Kubernetes manifests (`deploy/kubernetes/`) with `NETWORK_PROFILE=BETA` and a shared `genesis.json`:

```bash
docker compose -f deploy/docker-compose.beta.yml up --build -d
```

- Nodes refuse startup if persisted `genesis.json` mismatches `NETWORK_ID` or `NETWORK_PROFILE`.
- Set `NETWORK_ADVERTISED_ADDRESSES` to each host's public IP/DNS multiaddr (`/dns4/<host>/tcp/7001`).
