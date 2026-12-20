# Network Security Controls

- **Key Isolation**: Node, Participant, Wallet, and Signer private keys are never reused across roles.
- **Replay Prevention**: Every signed submission/operation carries a unique `request_id` and monotonic actor `nonce` committed atomically.
- **API Protections**: `evechain-api` enforces 2 MiB body size limits, per-minute rate limiting, strict profile/network header enforcement, and TLS/reverse-proxy WebSocket upgrades.
- **Consensus Guards**: Signers independently recompile `.vx` programs, check `.vdx` BLAKE3 pins, detect signer equivocation, and reject below-quorum (`< 6667 bps`) proposals.


Forwarded source identity is ignored unless `NETWORK_TRUST_PROXY_HEADERS=true` and the immediate socket peer matches an explicit `NETWORK_TRUSTED_PROXY_CIDRS` entry. The ingress proxy must overwrite `X-Forwarded-For` with one canonical client IP. Multiple-address chains are rejected rather than trusting a caller-controlled first element.

See the [decentralisation and security threat model](../security/DECENTRALIZATION_THREAT_MODEL.md) for the current assurance boundaries, storage-proof requirements, governance gates and multi-operator acceptance matrix.
