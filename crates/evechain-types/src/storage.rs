use crate::canonical::{blake3_hex, canonical_json_bytes};
use crate::consensus::QuorumCertificate;
use crate::error::{VNetworkError, VResult};
use crate::identity::{canonical_ed25519_pubkey_bytes, verify_ed25519};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const STORAGE_AUDIT_CHUNK_SIZE: usize = 64 * 1024;
pub const MAX_STORAGE_AUDIT_SAMPLES: usize = 16;
pub const MAX_STORAGE_CHALLENGE_WINDOW: u64 = 64;
const STORAGE_LEAF_DOMAIN: &[u8] = b"evechain/storage/merkle-leaf/v1";
const STORAGE_NODE_DOMAIN: &[u8] = b"evechain/storage/merkle-node/v1";
const STORAGE_AGREEMENT_DOMAIN: &str = "evechain/storage/agreement/v1";
const STORAGE_CHALLENGE_DOMAIN: &str = "evechain/storage/challenge/v1";
const STORAGE_RESPONSE_DOMAIN: &str = "evechain/storage/audit-response/v1";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageCommitment {
    pub cid: String,
    pub content_size: u64,
    pub chunk_size: u32,
    pub chunk_count: u32,
    pub merkle_root: String,
}

impl StorageCommitment {
    pub fn from_content(cid: &str, content: &[u8]) -> VResult<Self> {
        if !is_cidv1(cid) {
            return Err(VNetworkError::Validation(
                "storage commitment requires a CIDv1".to_string(),
            ));
        }
        let chunk_count = content.len().div_ceil(STORAGE_AUDIT_CHUNK_SIZE).max(1);
        let chunk_count = u32::try_from(chunk_count).map_err(|_| {
            VNetworkError::Validation("storage content exceeds the audit chunk limit".to_string())
        })?;
        let mut level = Vec::with_capacity(chunk_count as usize);
        if content.is_empty() {
            level.push(storage_leaf_hash(0, &[]));
        } else {
            for (index, chunk) in content.chunks(STORAGE_AUDIT_CHUNK_SIZE).enumerate() {
                level.push(storage_leaf_hash(index as u32, chunk));
            }
        }
        let merkle_root = merkle_root_from_leaves(level)?;
        Ok(Self {
            cid: cid.to_string(),
            content_size: content.len() as u64,
            chunk_size: STORAGE_AUDIT_CHUNK_SIZE as u32,
            chunk_count,
            merkle_root,
        })
    }

    pub fn validate(&self) -> VResult<()> {
        if !is_cidv1(&self.cid)
            || self.chunk_size as usize != STORAGE_AUDIT_CHUNK_SIZE
            || self.chunk_count == 0
            || self.merkle_root.len() != 64
            || !self
                .merkle_root
                .bytes()
                .all(|byte| byte.is_ascii_hexdigit())
        {
            return Err(VNetworkError::Validation(
                "invalid storage commitment metadata".to_string(),
            ));
        }
        let expected_chunks = self.content_size.div_ceil(self.chunk_size as u64).max(1);
        if expected_chunks != self.chunk_count as u64 {
            return Err(VNetworkError::Validation(
                "storage commitment chunk_count does not match content_size".to_string(),
            ));
        }
        Ok(())
    }

    pub fn build_proof(&self, content: &[u8], index: u32) -> VResult<StorageMerkleProof> {
        self.validate()?;
        if content.len() as u64 != self.content_size {
            return Err(VNetworkError::Validation(
                "content size does not match the storage commitment".to_string(),
            ));
        }
        let rebuilt = Self::from_content(&self.cid, content)?;
        if rebuilt.merkle_root != self.merkle_root || rebuilt.chunk_count != self.chunk_count {
            return Err(VNetworkError::Validation(
                "content bytes do not match the committed Merkle root".to_string(),
            ));
        }
        if index >= self.chunk_count {
            return Err(VNetworkError::Validation(
                "storage proof chunk index is out of range".to_string(),
            ));
        }

        let chunks: Vec<&[u8]> = if content.is_empty() {
            vec![&[]]
        } else {
            content.chunks(self.chunk_size as usize).collect()
        };
        let mut level: Vec<String> = chunks
            .iter()
            .enumerate()
            .map(|(position, chunk)| storage_leaf_hash(position as u32, chunk))
            .collect();
        let mut position = index as usize;
        let mut siblings = Vec::new();
        while level.len() > 1 {
            let sibling_index = if position.is_multiple_of(2) {
                position + 1
            } else {
                position - 1
            };
            let sibling = level.get(sibling_index).unwrap_or(&level[position]).clone();
            siblings.push(sibling);
            let mut next = Vec::with_capacity(level.len().div_ceil(2));
            for pair in level.chunks(2) {
                let right = pair.get(1).unwrap_or(&pair[0]);
                next.push(storage_parent_hash(&pair[0], right));
            }
            position /= 2;
            level = next;
        }

        Ok(StorageMerkleProof {
            index,
            chunk_hex: hex::encode(chunks[index as usize]),
            siblings,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageMerkleProof {
    pub index: u32,
    pub chunk_hex: String,
    pub siblings: Vec<String>,
}

impl StorageMerkleProof {
    pub fn verify(&self, commitment: &StorageCommitment) -> VResult<()> {
        commitment.validate()?;
        if self.index >= commitment.chunk_count {
            return Err(VNetworkError::Validation(
                "storage proof index is outside the committed content".to_string(),
            ));
        }
        let chunk = hex::decode(&self.chunk_hex).map_err(|_| {
            VNetworkError::Validation("storage proof chunk is not valid hex".to_string())
        })?;
        let start = (self.index as u64)
            .checked_mul(commitment.chunk_size as u64)
            .ok_or_else(|| {
                VNetworkError::Validation("storage chunk offset overflow".to_string())
            })?;
        let expected_len = commitment
            .content_size
            .saturating_sub(start)
            .min(commitment.chunk_size as u64) as usize;
        if chunk.len() != expected_len {
            return Err(VNetworkError::Validation(
                "storage proof chunk has an invalid byte length".to_string(),
            ));
        }

        let mut current = storage_leaf_hash(self.index, &chunk);
        let mut position = self.index as usize;
        let mut width = commitment.chunk_count as usize;
        let expected_depth = merkle_depth(width);
        if self.siblings.len() != expected_depth {
            return Err(VNetworkError::Validation(
                "storage proof has an invalid Merkle path length".to_string(),
            ));
        }
        for sibling_hex in &self.siblings {
            if sibling_hex.len() != 64 || !sibling_hex.bytes().all(|byte| byte.is_ascii_hexdigit())
            {
                return Err(VNetworkError::Validation(
                    "storage proof contains a malformed sibling hash".to_string(),
                ));
            }
            let sibling = sibling_hex.to_ascii_lowercase();
            if position.is_multiple_of(2) {
                if position + 1 >= width && sibling != current {
                    return Err(VNetworkError::Validation(
                        "storage proof does not duplicate the final odd Merkle node".to_string(),
                    ));
                }
                current = storage_parent_hash(&current, &sibling);
            } else {
                current = storage_parent_hash(&sibling, &current);
            }
            position /= 2;
            width = width.div_ceil(2);
        }
        if current != commitment.merkle_root.to_ascii_lowercase() {
            return Err(VNetworkError::Validation(
                "storage Merkle proof does not match the committed root".to_string(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageAgreement {
    pub agreement_id: String,
    pub network_id: String,
    pub provider_node_id: String,
    /// Enrolled participant authorizing the storage agreement.
    pub owner_pubkey_hex: String,
    /// Node identity key that must sign every audit response.
    pub provider_pubkey_hex: String,
    pub commitment: StorageCommitment,
    pub created_height: u64,
    pub expires_height: u64,
}

impl StorageAgreement {
    pub fn compute_id(&self) -> VResult<String> {
        let payload = serde_json::json!({
            "commitment": self.commitment,
            "created_height": self.created_height,
            "domain": STORAGE_AGREEMENT_DOMAIN,
            "expires_height": self.expires_height,
            "network_id": self.network_id,
            "provider_node_id": self.provider_node_id,
            "owner_pubkey_hex": self.owner_pubkey_hex.to_ascii_lowercase(),
            "provider_pubkey_hex": self.provider_pubkey_hex.to_ascii_lowercase(),
        });
        Ok(format!(
            "storage_{}",
            &blake3_hex(&canonical_json_bytes(&payload)?)[..32]
        ))
    }

    pub fn validate(&self) -> VResult<()> {
        self.commitment.validate()?;
        let owner_key = canonical_ed25519_pubkey_bytes(&self.owner_pubkey_hex)?;
        let provider_key = canonical_ed25519_pubkey_bytes(&self.provider_pubkey_hex)?;
        if owner_key == provider_key {
            return Err(VNetworkError::Validation(
                "storage agreement owner and provider must use separate role keys".to_string(),
            ));
        }
        if self.network_id.trim().is_empty()
            || self.provider_node_id.trim().is_empty()
            || self.created_height == 0
            || self.expires_height <= self.created_height
            || self.agreement_id != self.compute_id()?
        {
            return Err(VNetworkError::Validation(
                "invalid or non-canonical storage agreement".to_string(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageChallenge {
    pub challenge_id: String,
    pub agreement_id: String,
    pub nonce: String,
    pub issued_height: u64,
    pub randomness_height: u64,
    pub deadline_height: u64,
    pub signer_epoch: u64,
    pub sample_count: u8,
}

impl StorageChallenge {
    pub fn compute_id(&self) -> VResult<String> {
        let payload = serde_json::json!({
            "agreement_id": self.agreement_id,
            "deadline_height": self.deadline_height,
            "domain": STORAGE_CHALLENGE_DOMAIN,
            "issued_height": self.issued_height,
            "nonce": self.nonce,
            "randomness_height": self.randomness_height,
            "sample_count": self.sample_count,
            "signer_epoch": self.signer_epoch,
        });
        Ok(format!(
            "audit_{}",
            &blake3_hex(&canonical_json_bytes(&payload)?)[..32]
        ))
    }

    pub fn validate(&self) -> VResult<()> {
        if self.agreement_id.trim().is_empty()
            || self.nonce.trim().is_empty()
            || self.issued_height == 0
            || self.randomness_height <= self.issued_height
            || self.deadline_height < self.randomness_height
            || self.deadline_height.saturating_sub(self.randomness_height)
                > MAX_STORAGE_CHALLENGE_WINDOW
            || self.signer_epoch == 0
            || self.sample_count == 0
            || self.sample_count as usize > MAX_STORAGE_AUDIT_SAMPLES
            || self.challenge_id != self.compute_id()?
        {
            return Err(VNetworkError::Validation(
                "invalid or non-canonical storage challenge".to_string(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageProofResponse {
    pub challenge_id: String,
    pub agreement_id: String,
    pub randomness_certificate: QuorumCertificate,
    pub proofs: Vec<StorageMerkleProof>,
    pub response_height: u64,
    pub response_timestamp_ms: u64,
    pub provider_signature: String,
}

impl StorageProofResponse {
    pub fn canonical_signing_bytes(&self, network_id: &str) -> VResult<Vec<u8>> {
        let payload = serde_json::json!({
            "agreement_id": self.agreement_id,
            "challenge_id": self.challenge_id,
            "domain": STORAGE_RESPONSE_DOMAIN,
            "network_id": network_id,
            "proofs": self.proofs,
            "randomness_certificate_id": self.randomness_certificate.certificate_id,
            "response_height": self.response_height,
            "response_timestamp_ms": self.response_timestamp_ms,
        });
        canonical_json_bytes(&payload)
    }

    pub fn verify_provider_signature(
        &self,
        network_id: &str,
        provider_pubkey_hex: &str,
    ) -> VResult<()> {
        verify_ed25519(
            provider_pubkey_hex,
            &self.canonical_signing_bytes(network_id)?,
            &self.provider_signature,
        )
    }

    pub fn verify_samples(
        &self,
        agreement: &StorageAgreement,
        challenge: &StorageChallenge,
    ) -> VResult<Vec<u32>> {
        if self.agreement_id != agreement.agreement_id
            || self.challenge_id != challenge.challenge_id
            || self.randomness_certificate.certificate_id.trim().is_empty()
        {
            return Err(VNetworkError::Validation(
                "storage proof does not match its agreement and challenge".to_string(),
            ));
        }
        let expected = derive_storage_sample_indices(
            challenge,
            &self.randomness_certificate.certificate_id,
            agreement.commitment.chunk_count,
        )?;
        if self.proofs.len() != expected.len() {
            return Err(VNetworkError::Validation(
                "storage proof response does not contain the required sample count".to_string(),
            ));
        }
        for (proof, expected_index) in self.proofs.iter().zip(expected.iter()) {
            if proof.index != *expected_index {
                return Err(VNetworkError::Validation(
                    "storage proof samples do not match the derived challenge indices".to_string(),
                ));
            }
            proof.verify(&agreement.commitment)?;
        }
        Ok(expected)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageProofReceipt {
    pub proof_id: String,
    pub agreement_id: String,
    pub challenge_id: String,
    pub randomness_certificate_id: String,
    pub sampled_indices: Vec<u32>,
    pub proof_digest: String,
    pub verified_height: u64,
    pub submitted_at_ms: u64,
}

pub fn derive_storage_sample_indices(
    challenge: &StorageChallenge,
    randomness_certificate_id: &str,
    chunk_count: u32,
) -> VResult<Vec<u32>> {
    if chunk_count == 0
        || challenge.sample_count == 0
        || challenge.sample_count as u32 > chunk_count
        || randomness_certificate_id.trim().is_empty()
    {
        return Err(VNetworkError::Validation(
            "cannot derive storage samples from empty or invalid challenge inputs".to_string(),
        ));
    }
    let mut selected = BTreeSet::new();
    let mut counter = 0u64;
    while selected.len() < challenge.sample_count as usize {
        let digest = blake3::hash(
            &[
                b"evechain/storage/audit-randomness/v1:".as_slice(),
                randomness_certificate_id.as_bytes(),
                b":",
                challenge.challenge_id.as_bytes(),
                b":",
                challenge.nonce.as_bytes(),
                &counter.to_le_bytes(),
            ]
            .concat(),
        );
        let bytes = digest.as_bytes();
        let value = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        selected.insert(value % chunk_count);
        counter = counter.checked_add(1).ok_or_else(|| {
            VNetworkError::Validation("storage sample derivation counter overflow".to_string())
        })?;
    }
    Ok(selected.into_iter().collect())
}

fn storage_leaf_hash(index: u32, chunk: &[u8]) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(STORAGE_LEAF_DOMAIN);
    hasher.update(&index.to_le_bytes());
    hasher.update(&(chunk.len() as u64).to_le_bytes());
    hasher.update(chunk);
    hasher.finalize().to_hex().to_string()
}

fn storage_parent_hash(left: &str, right: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(STORAGE_NODE_DOMAIN);
    hasher.update(left.as_bytes());
    hasher.update(right.as_bytes());
    hasher.finalize().to_hex().to_string()
}

fn merkle_root_from_leaves(mut level: Vec<String>) -> VResult<String> {
    if level.is_empty() {
        return Err(VNetworkError::Validation(
            "cannot build a storage Merkle root for empty content".to_string(),
        ));
    }
    while level.len() > 1 {
        let mut next = Vec::with_capacity(level.len().div_ceil(2));
        for pair in level.chunks(2) {
            let right = pair.get(1).unwrap_or(&pair[0]);
            next.push(storage_parent_hash(&pair[0], right));
        }
        level = next;
    }
    Ok(level.remove(0))
}

fn merkle_depth(mut width: usize) -> usize {
    let mut depth = 0;
    while width > 1 {
        width = width.div_ceil(2);
        depth += 1;
    }
    depth
}

fn is_cidv1(value: &str) -> bool {
    (32..=128).contains(&value.len())
        && value.starts_with('b')
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || (b'2'..=b'7').contains(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cid() -> &'static str {
        "bafybeigdyrzt5sfp7udm7hu76uhy26nf3j6x3o5v4x3w3q5w6l4p6y7q3a"
    }

    #[test]
    fn merkle_audit_proves_sampled_chunks_and_rejects_tampering() -> VResult<()> {
        let content: Vec<u8> = (0..(STORAGE_AUDIT_CHUNK_SIZE * 2 + 19))
            .map(|index| (index % 251) as u8)
            .collect();
        let commitment = StorageCommitment::from_content(cid(), &content)?;
        assert_eq!(commitment.chunk_count, 3);
        for index in 0..commitment.chunk_count {
            commitment
                .build_proof(&content, index)?
                .verify(&commitment)?;
        }
        let mut tampered = commitment.build_proof(&content, 1)?;
        tampered.chunk_hex.replace_range(0..2, "ff");
        assert!(tampered.verify(&commitment).is_err());
        Ok(())
    }

    #[test]
    fn empty_content_has_a_verifiable_single_leaf_commitment() -> VResult<()> {
        let commitment = StorageCommitment::from_content(cid(), &[])?;
        assert_eq!(commitment.content_size, 0);
        assert_eq!(commitment.chunk_count, 1);
        commitment.build_proof(&[], 0)?.verify(&commitment)?;
        Ok(())
    }

    #[test]
    fn challenge_indices_are_deterministic_unique_and_bounded() -> VResult<()> {
        let mut challenge = StorageChallenge {
            challenge_id: String::new(),
            agreement_id: "storage_test".to_string(),
            nonce: "beacon-seeded-nonce".to_string(),
            issued_height: 5,
            randomness_height: 6,
            deadline_height: 10,
            signer_epoch: 1,
            sample_count: 3,
        };
        challenge.challenge_id = challenge.compute_id()?;
        challenge.validate()?;
        let a = derive_storage_sample_indices(&challenge, "qc_6_a", 20)?;
        let b = derive_storage_sample_indices(&challenge, "qc_6_a", 20)?;
        assert_eq!(a, b);
        assert_eq!(a.len(), 3);
        assert_eq!(a.iter().copied().collect::<BTreeSet<_>>().len(), 3);
        assert!(a.iter().all(|index| *index < 20));
        Ok(())
    }
}
