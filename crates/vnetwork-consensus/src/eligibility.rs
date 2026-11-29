use crate::membership::SignerMembership;
use vnetwork_types::*;


/// Selects the sole authorized proposer for a consensus round. Active signers are
/// ordered by their canonical signer_id, so every node derives the same leader.
pub fn proposer_for_round(
    membership: &SignerMembership,
    round: u64,
) -> VResult<ConsensusSigner> {
    if round == 0 {
        return Err(VNetworkError::Consensus(
            "consensus round must be >= 1".to_string(),
        ));
    }
    let signers = membership.active_signers();
    if signers.is_empty() {
        return Err(VNetworkError::Consensus(
            "cannot select a proposer without active signers".to_string(),
        ));
    }
    let index = usize::try_from((round - 1) % signers.len() as u64)
        .map_err(|_| VNetworkError::Consensus("proposer index overflow".to_string()))?;
    Ok(signers[index].clone())
}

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
