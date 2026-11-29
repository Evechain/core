use crate::membership::SignerMembership;
use vnetwork_types::*;

pub fn verify_proposer_eligibility(
    membership: &SignerMembership,
    signer_id: &str,
) -> VResult<ConsensusSigner> {
    let v = membership.get(signer_id).ok_or_else(|| {
        VNetworkError::Consensus(format!("proposer `{signer_id}` is not in signer set"))
    })?;
    if !v.active || v.weight == 0 {
        return Err(VNetworkError::Consensus(format!(
            "signer `{signer_id}` is not active or has zero weight"
        )));
    }
    let _ = v.canonical_pubkey_bytes()?;
    Ok(v.clone())
}

pub fn verify_node_cannot_self_promote_signer(node: &NodeRecord) -> VResult<()> {
    if node.signer_eligible && node.node_kind != NodeKind::SignerNode {
        return Err(VNetworkError::Authorization(
            "non-signer node cannot claim signer eligibility".to_string(),
        ));
    }
    Ok(())
}
