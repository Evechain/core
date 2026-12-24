# Python SDK

The official Python client is published as evechain-sdk from sdks/python. It supports Python 3.10 and newer. The SDK implements canonical JSON, BLAKE3, Ed25519 signing, HTTP transport, participant onboarding, protocol operations, Evebook submission and event streaming using its Python implementation.

## Install

```sh
python -m pip install evechain-sdk==0.2.0
```

The optional native extra installs the evechain-native binding when that package is available:

```sh
python -m pip install "evechain-sdk[native]==0.2.0"
```

## Connect

```python
import os
from evechain_sdk import ClientIdentity, EvechainClient

endpoint = os.environ["EVECHAIN_ENDPOINT"]
network_id = os.environ["EVECHAIN_NETWORK_ID"]

identity = ClientIdentity.generate("python-service")
client = EvechainClient(endpoint, identity, expected_network_id=network_id)

network = client.connect()
participant = client.join(["NETWORK"])

print(network["network_id"], participant)
```

Use the operator's endpoint and network ID. Persist the same participant/node identity securely and restore it after restart; do not generate a fresh identity for each process.

## Signed operations

The default submit_operation path signs with the participant key. For another enrolled actor, use the actor-specific submission method with a NetworkOperationSigner implementation that exposes the actor public key and performs Ed25519 signing. This can be backed by a managed key service. Core verifies the enrolled key and the full operation authorization; the SDK does not grant capabilities.

The exact payload shapes are defined by crates/evechain-types and the [operation reference](../reference/OPERATIONS.md).

## Durable nonce reservations

The client stores reservations per network and actor under the user's Evechain directory by default. A custom nonce_store_path can be supplied when constructing EvechainClient. Reservation is persisted before the HTTP operation, so a lost response does not reset the counter on process restart. Back up and protect nonce state, and avoid using one identity concurrently with independent stores.

## Development

The Python package source is sdks/python. The runnable example is examples/python/workflow.py. The CI suite runs Python SDK tests and cross-language parity checks; run both when changing signing, numeric conversion or canonical serialization.
