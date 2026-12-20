# Operations

This section is for network operators and infrastructure maintainers.

## Deploy and operate

- [Live deployment](LIVE_DEPLOYMENT.md) — provision keys and genesis, run preflight, and deploy a Live topology.
- [Public network deployment](public-network-deployment.md) — deployment model and external requirements.
- [Node configuration](NODE_CONFIGURATION.md) — supported TOML fields, profiles, P2P, TLS and key custody.
- [Monitoring](NODE_MONITORING.md) — node and network monitoring.
- [Recovery](NODE_RECOVERY.md) — node restart and recovery procedures.
- [Network security](network-security.md) — key custody and network controls.
- [Participant onboarding](participant-onboarding.md) — onboarding operations.

## Important operational distinction

The local sandbox and the supplied Compose deployment are development/staging tools. A public network needs independently controlled signer operators and failure domains, reachable P2P infrastructure, TLS, monitored durable storage, backups, tested recovery, incident response and governance. A passing CI run validates the tested code and deployment manifests; it does not supply or verify those external controls.

Never publish private key envelopes, passphrases, signer material or generated deployment directories.
