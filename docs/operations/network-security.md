# Network Security Controls

- **Key Isolation**: Node, Participant, Wallet, and Signer private keys are never reused across roles.
- **Replay Prevention**: Every signed submission/operation carries a unique `request_id` and monotonic actor `nonce` committed atomically.
- **API Protections**: `evechain-api` enforces 2 MiB body size limits, per-minute rate limiting, strict profile/network header enforcement, and TLS/reverse-proxy WebSocket upgrades.
- **Consensus Guards**: Signers independently recompile `.vx` programs, check `.vdx` BLAKE3 pins, detect signer equivocation, and reject below-quorum (`< 6667 bps`) proposals.
