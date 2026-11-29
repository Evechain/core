import os
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "sdks" / "python"))

from vnetwork_sdk import ClientIdentity, VectorNetworkClient  # noqa: E402


def main() -> None:
    endpoint = os.environ.get("VNETWORK_ENDPOINT", "http://127.0.0.1:8080")
    network_id = os.environ.get("VNETWORK_NETWORK_ID", "vector-devnet-1")
    vx_file = sys.argv[1] if len(sys.argv) > 1 else None

    identity = ClientIdentity.generate("python-sdk-participant")
    assert identity.participant_key.public_key_hex != identity.node_key.public_key_hex

    client = VectorNetworkClient(endpoint, identity, expected_network_id=network_id)
    info = client.connect()
    print(f"Connected via Python SDK to {info['network_id']} (height={info['height']})")

    join_res = client.join(["NETWORK"])
    print("Joined NETWORK-only participant:", join_res["participant"]["participant_id"])

    if vx_file:
        submission = client.submit_vx_file(vx_file)
    else:
        source = "query network;\nverify proof network;\n"
        submission = client.submit_program("python_read_only_acceptance.vx", source)

    assert submission["status"] == "COMMITTED", f"Unexpected status: {submission}"
    assert submission.get("consensus_certificate"), "Committed program must carry a quorum certificate"
    assert submission.get("final_state_root"), "Committed program must expose its final state root"
    assert submission.get("resulting_event_ids"), "Committed program must expose committed event IDs"
    print(f"Committed Python program {submission['program_id']} root={submission['final_state_root']}")

    proofs = client.get_ledger_proofs()
    assert proofs["chain_valid"] is True, f"Ledger proof check failed: {proofs}"
    print(f"Python SDK workflow succeeded (proofs={proofs['event_count']} events)")


if __name__ == "__main__":
    main()
