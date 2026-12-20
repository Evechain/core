# Evechain Python SDK

Official Python client for Evechain nodes. The base distribution uses the Python standard library for HTTP, WebSocket transport, hashing, canonical JSON and Ed25519 support.

## Install

~~~sh
python -m pip install evechain-sdk
~~~

For optional native Rust acceleration:

~~~sh
python -m pip install "evechain-sdk[native]"
~~~

The native extra installs evechain-native where a compatible wheel is available. The pure Python implementation remains the fallback.

## Connect and submit a program

~~~python
import os
from evechain_sdk import ClientIdentity, EvechainClient

endpoint = os.environ.get("EVECHAIN_ENDPOINT", "http://127.0.0.1:8080")
network_id = os.environ["EVECHAIN_NETWORK_ID"]

identity = ClientIdentity.generate("python-application")
client = EvechainClient(endpoint, identity, expected_network_id=network_id)

network = client.connect()
print(network["network_id"], network["protocol_version"])

client.join(["NETWORK", "SPACE", "REGION", "WALLET", "TOKEN"])
receipt = client.submit_vx_file("./program.vx")
print(receipt)
~~~

## Sign operations as an entity agent

The default `submit_operation` signs as the participant in `ClientIdentity`. Supply an enrolled agent's key material to sign as that agent:

~~~python
import os
from evechain_sdk import KeypairMaterial

# The actor must already be enrolled and authorized on the network.
agent_key = KeypairMaterial.from_private_hex(
    "agent",
    os.environ["EVECHAIN_AGENT_PRIVATE_SEED"],
)
receipt = client.submit_operation_as(
    {"op": "UpdateEntityMetadata", "payload": {
        "entity_id": "ent_example",
        "metadata": {"status": "active"},
    }},
    agent_key,
)
~~~

The SDK stores a separate durable nonce sequence for each actor. Use a signer object implementing `public_key_hex` and `sign(message_bytes)` to integrate a managed or remote signing service. The node remains authoritative for agent enrollment, authority, scopes, capability grants and consensus.

The public `get_json` and `post_json` methods expose the node's HTTP API directly, and `submit_operation` accepts generic operation payloads so applications can use newly added protocol operations without waiting for dedicated helper methods.

## Capabilities

Identity/key helpers, canonical JSON and BLAKE3 functions, signed HTTP operations, challenge-response participant onboarding, .vx/.vdx import resolution and submission, wallet and transfer approvals, Web4 entity/agent/capability methods, network and ledger reads, proof/reconstruction verification, and WebSocket event subscriptions. Consult the package exports and matching SDK guide for concrete method signatures available in this release.

The SDK never bypasses node-side authorization. A participant or agent must hold the scopes and capabilities required by each operation; the node and consensus layer remain authoritative.

## Nonces and key handling

Write nonces are persisted per network and participant under ~/.evechain/nonces before a signed request is sent. Set nonce_store_path on EvechainClient to override the default path. Protect identity material and the nonce directory as application secrets. Do not log private key material.

## Runtime and documentation

Python 3.10 or newer. The core package does not require third-party runtime dependencies.

- [SDK guide](https://github.com/Evechain/core/blob/main/docs/sdk/PYTHON.md)
- [Developer quickstart](https://github.com/Evechain/core/blob/main/docs/developers/QUICKSTART.md)
- [HTTP API reference](https://github.com/Evechain/core/blob/main/docs/reference/HTTP_API.md)
- [Source and examples](https://github.com/Evechain/core/tree/main/sdks/python)

License: MIT OR Apache-2.0, as declared in package metadata.
