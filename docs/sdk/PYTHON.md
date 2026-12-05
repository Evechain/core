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

## Actor-scoped signed operations

The default `submit_operation` signs as the participant in `ClientIdentity`. Use `submit_operation_as` for a separately enrolled agent or another authorized actor. The exported `NetworkOperationSigner` protocol accepts a public-key property and a synchronous Ed25519 signing method, so it can be implemented by a local key wrapper, HSM adapter or remote signing client.

```python
from evechain_sdk import NetworkOperationSigner

class ManagedAgentSigner:
    public_key_hex = "64-character-ed25519-public-key-hex"

    def sign(self, message: bytes) -> str:
        return key_service.sign_ed25519(self.public_key_hex, message)

receipt = client.submit_operation_as(
    {"op": "UpdateEntityMetadata", "payload": {
        "entity_id": "ent_example",
        "metadata": {"status": "active"},
    }},
    ManagedAgentSigner(),
)
```

Each actor uses its own durable nonce sequence. The node verifies that the actor is enrolled and authorized, and applies the same operation validation and consensus rules as participant-signed writes.

## Durable request nonces

The Python client persists nonce reservations per network and participant under `~/.evechain/nonces` before sending signed writes. A custom file may be supplied with `nonce_store_path=...` when constructing `EvechainClient`. Reservation is persisted before the HTTP operation, so a lost response will not reset the counter on process restart.
