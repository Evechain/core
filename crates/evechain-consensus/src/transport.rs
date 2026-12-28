use evechain_core::consensus_gate::verify_quorum_certificate_strict;
use evechain_types::{
    ConsensusSigner, ConsensusVerificationContext, EvechainError, SupportPhase,
    TokenTransportCertificate, VResult,
};

/// Verifies both sides of a cross-network token movement. Each network uses
/// its own signer set, genesis commitment, epoch and consensus parameters.
pub fn verify_token_transport_certificate(
    certificate: &TokenTransportCertificate,
    origin_signers: &[ConsensusSigner],
    origin_context: &ConsensusVerificationContext,
    destination_signers: &[ConsensusSigner],
    destination_context: &ConsensusVerificationContext,
    now_ms: u64,
) -> VResult<()> {
    certificate.validate_bindings(now_ms)?;

    let intent = &certificate.intent;
    let digest = &certificate.intent_digest;
    let acceptance_digest = certificate.acceptance_digest()?;
    if origin_context.network_id != intent.source_network_id
        || origin_context.protocol_version != intent.source_protocol_version
        || origin_context.genesis_commitment != intent.source_genesis_commitment
        || destination_context.network_id != intent.destination_network_id
        || destination_context.protocol_version != intent.destination_protocol_version
        || destination_context.genesis_commitment != intent.destination_genesis_commitment
        || certificate.origin_lock_certificate.protocol_version != intent.source_protocol_version
        || certificate
            .destination_acceptance_certificate
            .protocol_version
            != intent.destination_protocol_version
    {
        return Err(EvechainError::ProfileMismatch(
            "transport verification contexts do not match both intent network identities"
                .to_string(),
        ));
    }

    let origin = &certificate.origin_lock_certificate;
    if origin.proposal_digest != *digest
        || origin.operation_scope != format!("TOKEN_TRANSPORT_LOCK:{digest}")
        || origin.support_phase != SupportPhase::Commit
    {
        return Err(EvechainError::Consensus(
            "origin certificate does not commit the source-side transport lock".to_string(),
        ));
    }
    verify_quorum_certificate_strict(origin, origin_signers, origin_context)?;

    let destination = &certificate.destination_acceptance_certificate;
    if destination.proposal_digest != acceptance_digest
        || destination.operation_scope != format!("TOKEN_TRANSPORT_ACCEPT:{acceptance_digest}")
        || destination.support_phase != SupportPhase::Commit
    {
        return Err(EvechainError::Consensus(
            "destination certificate does not commit destination-side transport acceptance"
                .to_string(),
        ));
    }
    verify_quorum_certificate_strict(destination, destination_signers, destination_context)?;

    if origin.network_id == destination.network_id {
        return Err(EvechainError::Consensus(
            "origin and destination certificates must belong to distinct network trust domains"
                .to_string(),
        ));
    }
    Ok(())
}
