use vnetwork_sdk::{canonical_agent_key_enrollment_bytes, canonical_web4_read_bytes};
use vnetwork_types::ResourceScope;

#[test]
fn web4_agent_key_enrollment_payload_is_canonical() {
    let bytes = canonical_agent_key_enrollment_bytes(
        "vector-devnet-1",
        "agt_parity",
        &"a".repeat(64),
        1,
        "agent-pop-1",
    )
    .expect("canonical agent key enrollment bytes");
    let expected = format!(
        "{{\"agent_id\":\"agt_parity\",\"domain\":\"vnetwork/agent-key-enrollment/v1\",\"key_version\":1,\"network_id\":\"vector-devnet-1\",\"pop_nonce\":\"agent-pop-1\",\"public_key_hex\":\"{}\"}}",
        "a".repeat(64)
    );
    assert_eq!(
        String::from_utf8(bytes).expect("UTF-8 canonical payload"),
        expected
    );
}

#[test]
fn web4_read_payload_is_canonical_and_entity_scoped() {
    let scope = ResourceScope::exact("ENTITY", "ent_read");
    let bytes = canonical_web4_read_bytes("vector-devnet-1", &"b".repeat(64), &scope, 123_456)
        .expect("canonical Web4 READ bytes");
    let expected = format!(
        "{{\"actor_pubkey\":\"{}\",\"domain\":\"vnetwork/web4/read/v1\",\"network_id\":\"vector-devnet-1\",\"resource_scope\":{{\"resource_id\":\"ent_read\",\"resource_kind\":\"ENTITY\"}},\"timestamp_ms\":123456}}",
        "b".repeat(64)
    );
    assert_eq!(
        String::from_utf8(bytes).expect("UTF-8 canonical payload"),
        expected
    );
}
