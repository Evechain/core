# Local Beta Operations

Start a 4-signer persistent local `libp2p` cluster:

```bash
SANDBOX_CLEAN=1 ./scripts/sandbox-up.sh
./scripts/health-check.sh
./scripts/test-all-sdks.sh
./scripts/sandbox-down.sh
```

To run the complete end-to-end acceptance suite (including BFT fault injection & WAL restart catch-up sync):

```bash
./scripts/test-network.sh
```
