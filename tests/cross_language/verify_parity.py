import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "sdks" / "python"))

from evechain_sdk import (  # noqa: E402
    ClientIdentity,
    blake3_hex,
    canonical_json_bytes,
    canonical_program_submit_object,
    canonical_transfer_approval_object,
    canonical_wallet_pop_object,
    canonical_agent_key_enrollment_object,
    canonical_web4_read_object,
)

SEED_HEX = "1111111111111111111111111111111111111111111111111111111111111111"
NODE_SEED_HEX = "2222222222222222222222222222222222222222222222222222222222222222"
identity = ClientIdentity.from_keys("parity", SEED_HEX, NODE_SEED_HEX)
multi_chunk = "vector-network-" * 200
canon = canonical_json_bytes({"b": 2, "nil": None, "html": "<a>&", "a": {"z": True, "m": [3, 1, 2]}})
sig = identity.participant_key.sign(canon)

submit_canon = canonical_json_bytes(canonical_program_submit_object(
    actor_pubkey=identity.participant_key.public_key_hex,
    file_name="bootstrap-atlas.vx",
    source_bytes="Wallet Main;",
    modules={"policies.vdx": "Space ATLAS;"},
    network_id="vector-devnet-1",
    request_id="req_0001",
    nonce=7,
    execution_params={"dry": False},
))
submit_sig = identity.participant_key.sign(submit_canon)

pop_canon = canonical_json_bytes(canonical_wallet_pop_object(
    network_id="vector-devnet-1",
    wallet_id="wal_demo",
    participant_identity=identity.participant_id,
    authorized_pubkey=identity.node_key.public_key_hex,
    purpose="wallet_key_authorization",
    nonce="pop_1",
    expires_at_ms=None,
))
pop_sig = identity.node_key.sign(pop_canon)

xfer_canon = canonical_json_bytes(canonical_transfer_approval_object(
    network_id="vector-devnet-1",
    token_id="tok_atlas",
    from_wallet_id="wal_a",
    to_wallet_id="wal_b",
    amount=250,
))
xfer_sig = identity.participant_key.sign(xfer_canon)

web4_operation = {
    "op": "CreateEntity",
    "payload": {
        "entity_id": "ent_parity",
        "entity_type": "ORGANIZATION",
        "name": "Parity Entity",
        "parent_entity_id": None,
        "metadata": {"department": "protocol", "purpose": "parity"},
    },
}
web4_canon = canonical_json_bytes(web4_operation)
web4_sig = identity.participant_key.sign(web4_canon)

agent_pop_canon = canonical_json_bytes(canonical_agent_key_enrollment_object(
    network_id="vector-devnet-1",
    agent_id="agt_parity",
    public_key_hex=identity.node_key.public_key_hex,
    key_version=1,
    pop_nonce="agent-pop-1",
))
agent_pop_sig = identity.node_key.sign(agent_pop_canon)

web4_read_canon = canonical_json_bytes(canonical_web4_read_object(
    network_id="vector-devnet-1",
    actor_pubkey=identity.participant_key.public_key_hex,
    resource_scope={"resource_kind": "ENTITY", "resource_id": "ent_parity"},
    timestamp_ms=123456,
))
web4_read_sig = identity.participant_key.sign(web4_read_canon)

print(json.dumps({
    "lang": "python",
    "empty_b3": blake3_hex(""),
    "hello_b3": blake3_hex("hello world"),
    "multi_b3": blake3_hex(multi_chunk),
    "canon_str": canon.decode("utf-8"),
    "participant_pubkey": identity.participant_key.public_key_hex,
    "participant_id": identity.participant_id,
    "node_id": identity.node_id,
    "sig": sig,
    "submit_str": submit_canon.decode("utf-8"),
    "submit_sig": submit_sig,
    "pop_str": pop_canon.decode("utf-8"),
    "pop_sig": pop_sig,
    "xfer_str": xfer_canon.decode("utf-8"),
    "xfer_sig": xfer_sig,
    "web4_str": web4_canon.decode("utf-8"),
    "web4_sig": web4_sig,
    "agent_pop_str": agent_pop_canon.decode("utf-8"),
    "agent_pop_sig": agent_pop_sig,
    "web4_read_str": web4_read_canon.decode("utf-8"),
    "web4_read_sig": web4_read_sig,
}))
