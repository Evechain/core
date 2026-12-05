# Evechain Python SDK (`evechain_sdk`)

## Overview

`evechain_sdk` (`sdks/python`) is a self-contained Python 3.10+ SDK implementing pure Python BLAKE3, RFC 8032 Ed25519 (with optional `evechain_native` PyO3 acceleration via `bindings/python`), canonical JSON serialization, `.vdx` import resolution, HTTP transport, and RFC 6455 WebSocket event streaming using Python standard library modules (`urllib`, `socket`, `hashlib`, `hmac`).

## Live Workflow (`examples/python/workflow.py`)

```bash
EVECHAIN_ENDPOINT=http://127.0.0.1:18081 \
EVECHAIN_EVECHAIN_ID=vector-devnet-1 \
python3 examples/python/workflow.py
```

```python
from evechain_sdk import ClientIdentity, EvechainClient

identity = ClientIdentity.generate("py-participant")
client = EvechainClient("http://127.0.0.1:18081", identity, expected_network_id="vector-devnet-1")
client.connect()
client.join(["NETWORK", "SPACE", "REGION", "WALLET", "TOKEN"])
sub = client.submit_vx_file("examples/vector-language/create-token.vx")
print(sub["status"], sub["final_state_root"])
```

## Durable request nonces

The Python client persists nonce reservations per network and participant under `~/.evechain/nonces` before sending signed writes. A custom file may be supplied with `nonce_store_path=...` when constructing `EvechainClient`. Reservation is persisted before the HTTP operation, so a lost response will not reset the counter on process restart.
