use crate::membership::SignerMembership;
use crate::support::verify_consensus_support;
use evechain_types::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

type VerifiedEquivocationDiskState = (
    BTreeMap<String, PersistedSupportRecord>,
    Vec<EquivocationEvidence>,
    Vec<SigningConflictIncident>,
);

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct SupportSlotKey {
    pub network_id: String,
    pub genesis_commitment: String,
    pub signer_id: String,
    pub pubkey_fingerprint: String,
    pub epoch: u64,
    pub height: u64,
    pub round: u64,
    pub support_phase: SupportPhase,
    pub protocol_version: String,
}

impl SupportSlotKey {
    pub fn from_support(support: &ConsensusSupport) -> EResult<Self> {
        let fp = pubkey_fingerprint(&support.signer_pubkey_hex)?;
        Ok(Self {
            network_id: support.network_id.clone(),
            genesis_commitment: support.genesis_commitment.clone(),
            signer_id: support.signer_id.clone(),
            pubkey_fingerprint: fp,
            epoch: support.epoch,
            height: support.height,
            round: support.round,
            support_phase: support.support_phase,
            protocol_version: support.protocol_version.clone(),
        })
    }

    pub fn from_proposal(
        proposal: &ConsensusProposal,
        signer: &ConsensusSigner,
        support_phase: SupportPhase,
    ) -> EResult<Self> {
        let fp = signer.pubkey_fingerprint()?;
        Ok(Self {
            network_id: proposal.network_id.clone(),
            genesis_commitment: proposal.genesis_commitment.clone(),
            signer_id: signer.signer_id.clone(),
            pubkey_fingerprint: fp,
            epoch: proposal.epoch,
            height: proposal.height,
            round: proposal.round,
            support_phase,
            protocol_version: proposal.protocol_version.clone(),
        })
    }

    pub fn slot_id(&self) -> EResult<String> {
        let bytes = canonical_json_bytes(self)?;
        Ok(blake3_hex(&bytes))
    }
}

#[allow(clippy::too_many_arguments)]
fn supports_conflict(
    a_prop_id: &str,
    a_prop_digest: &str,
    a_post_root: &str,
    a_vset_hash: &str,
    a_params_hash: &str,
    a_parent: &str,
    a_approve: bool,
    b_prop_id: &str,
    b_prop_digest: &str,
    b_post_root: &str,
    b_vset_hash: &str,
    b_params_hash: &str,
    b_parent: &str,
    b_approve: bool,
) -> bool {
    a_prop_id != b_prop_id
        || a_prop_digest != b_prop_digest
        || a_post_root != b_post_root
        || a_vset_hash != b_vset_hash
        || a_params_hash != b_params_hash
        || a_parent != b_parent
        || a_approve != b_approve
}

fn verify_standalone_support_signature_and_fields(
    support: &ConsensusSupport,
) -> EResult<SupportSlotKey> {
    if support.network_id.trim().is_empty()
        || support.genesis_commitment.trim().is_empty()
        || support.protocol_version.trim().is_empty()
        || support.signer_id.trim().is_empty()
        || support.proposal_id.trim().is_empty()
        || support.proposal_digest.trim().is_empty()
        || support.signer_set_hash.trim().is_empty()
        || support.consensus_parameters_hash.trim().is_empty()
        || support.parent_commitment.trim().is_empty()
        || support.pre_state_root.trim().is_empty()
        || support.post_state_root.trim().is_empty()
    {
        return Err(EvechainError::Consensus(
            "observed support missing required binding metadata".to_string(),
        ));
    }
    let slot = SupportSlotKey::from_support(support)?;
    let bytes = support.canonical_signing_bytes()?;
    verify_ed25519(&support.signer_pubkey_hex, &bytes, &support.signature)?;
    Ok(slot)
}

#[derive(Debug, Default, Clone)]
pub struct EquivocationDetector {
    seen_supports: BTreeMap<String, ConsensusSupport>,
    pub evidence: Vec<EquivocationEvidence>,
    pub incidents: Vec<SigningConflictIncident>,
}

impl EquivocationDetector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn check_and_record(
        &mut self,
        support: &ConsensusSupport,
        timestamp_ms: u64,
    ) -> EResult<()> {
        let slot = match verify_standalone_support_signature_and_fields(support) {
            Ok(s) => s,
            Err(err) => {
                let incident = SigningConflictIncident {
                    classification: SupportEvidenceClassification::InvalidObservedSupport,
                    network_id: support.network_id.clone(),
                    genesis_commitment: support.genesis_commitment.clone(),
                    protocol_version: support.protocol_version.clone(),
                    signer_id: support.signer_id.clone(),
                    pubkey_fingerprint: pubkey_fingerprint(&support.signer_pubkey_hex)
                        .unwrap_or_default(),
                    epoch: support.epoch,
                    height: support.height,
                    round: support.round,
                    support_phase: support.support_phase,
                    existing_proposal_id: String::new(),
                    existing_proposal_digest: String::new(),
                    conflicting_proposal_id: support.proposal_id.clone(),
                    conflicting_proposal_digest: support.proposal_digest.clone(),
                    observed_support: Some(support.clone()),
                    reason: format!(
                        "invalid observed support rejected without fabricating evidence: {err}"
                    ),
                    detected_at_ms: timestamp_ms,
                };
                self.incidents.push(incident);
                return Err(err);
            }
        };
        let slot_id = slot.slot_id()?;
        if let Some(prev) = self.seen_supports.get(&slot_id) {
            if supports_conflict(
                &prev.proposal_id,
                &prev.proposal_digest,
                &prev.post_state_root,
                &prev.signer_set_hash,
                &prev.consensus_parameters_hash,
                &prev.parent_commitment,
                prev.approve,
                &support.proposal_id,
                &support.proposal_digest,
                &support.post_state_root,
                &support.signer_set_hash,
                &support.consensus_parameters_hash,
                &support.parent_commitment,
                support.approve,
            ) {
                let ev = EquivocationEvidence {
                    network_id: support.network_id.clone(),
                    genesis_commitment: support.genesis_commitment.clone(),
                    protocol_version: support.protocol_version.clone(),
                    signer_id: support.signer_id.clone(),
                    pubkey_fingerprint: slot.pubkey_fingerprint,
                    epoch: support.epoch,
                    height: support.height,
                    round: support.round,
                    support_phase: support.support_phase,
                    reason: "conflicting signed support observed for same signer signing slot"
                        .to_string(),
                    support_a: prev.clone(),
                    support_b: support.clone(),
                    detected_at_ms: timestamp_ms,
                };
                ev.verify_cryptographic_conflict()?;
                self.evidence.push(ev);
                return Err(EvechainError::Consensus(format!(
                    "equivocation detected from signer `{}` at height {} round {}",
                    support.signer_id, support.height, support.round
                )));
            }
        } else {
            self.seen_supports.insert(slot_id, support.clone());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PersistedSupportStatus {
    IntentPending,
    Signed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistedSupportRecord {
    pub slot_id: String,
    pub slot: SupportSlotKey,
    pub status: PersistedSupportStatus,
    pub proposal_id: String,
    pub proposal_digest: String,
    pub signer_set_hash: String,
    #[serde(default)]
    pub consensus_parameters_hash: String,
    pub parent_commitment: String,
    pub pre_state_root: String,
    pub post_state_root: String,
    pub operation_scope: String,
    pub approve: bool,
    pub recorded_at_ms: u64,
    pub signed_support: Option<ConsensusSupport>,
    pub record_hash: String,
}

impl PersistedSupportRecord {
    fn compute_record_hash(&self) -> EResult<String> {
        let obj = serde_json::json!({
            "approve": self.approve,
            "consensus_parameters_hash": self.consensus_parameters_hash,
            "domain": DOM_EQUIVOCATION_RECORD_V1,
            "operation_scope": self.operation_scope,
            "parent_commitment": self.parent_commitment,
            "post_state_root": self.post_state_root,
            "pre_state_root": self.pre_state_root,
            "proposal_digest": self.proposal_digest,
            "proposal_id": self.proposal_id,
            "recorded_at_ms": self.recorded_at_ms,
            "signed_support": self.signed_support,
            "slot": self.slot,
            "slot_id": self.slot_id,
            "status": self.status,
            "signer_set_hash": self.signer_set_hash,
        });
        Ok(blake3_hex(&canonical_json_bytes(&obj)?))
    }

    fn verify_integrity(&self) -> EResult<()> {
        if self.slot.network_id.trim().is_empty()
            || self.slot.genesis_commitment.trim().is_empty()
            || self.slot.protocol_version.trim().is_empty()
            || self.slot.signer_id.trim().is_empty()
            || self.proposal_id.trim().is_empty()
            || self.proposal_digest.trim().is_empty()
            || self.signer_set_hash.trim().is_empty()
            || self.consensus_parameters_hash.trim().is_empty()
            || self.parent_commitment.trim().is_empty()
            || self.pre_state_root.trim().is_empty()
            || self.post_state_root.trim().is_empty()
        {
            return Err(EvechainError::Storage(
                "corrupt equivocation record: missing required binding metadata".to_string(),
            ));
        }
        let expected_slot_id = self.slot.slot_id()?;
        if self.slot_id != expected_slot_id {
            return Err(EvechainError::Storage(format!(
                "corrupt equivocation record slot_id `{}` != expected `{expected_slot_id}`",
                self.slot_id
            )));
        }
        let expected_hash = self.compute_record_hash()?;
        if self.record_hash != expected_hash {
            return Err(EvechainError::Storage(format!(
                "corrupt equivocation record checksum at slot `{}`",
                self.slot_id
            )));
        }
        if self.status == PersistedSupportStatus::Signed {
            let support = self.signed_support.as_ref().ok_or_else(|| {
                EvechainError::Storage(
                    "corrupt equivocation record: Signed status missing signed_support".to_string(),
                )
            })?;
            if support.proposal_id != self.proposal_id
                || support.proposal_digest != self.proposal_digest
                || support.network_id != self.slot.network_id
                || support.genesis_commitment != self.slot.genesis_commitment
                || support.protocol_version != self.slot.protocol_version
                || support.signer_id != self.slot.signer_id
                || support.height != self.slot.height
                || support.round != self.slot.round
                || support.epoch != self.slot.epoch
                || support.support_phase != self.slot.support_phase
                || support.signer_set_hash != self.signer_set_hash
                || support.consensus_parameters_hash != self.consensus_parameters_hash
                || support.parent_commitment != self.parent_commitment
                || support.pre_state_root != self.pre_state_root
                || support.post_state_root != self.post_state_root
                || support.operation_scope != self.operation_scope
                || support.approve != self.approve
            {
                return Err(EvechainError::Storage(
                    "corrupt equivocation record: embedded signed_support diverges from slot metadata"
                        .to_string(),
                ));
            }
            let fp = pubkey_fingerprint(&support.signer_pubkey_hex)?;
            if fp != self.slot.pubkey_fingerprint {
                return Err(EvechainError::Storage(
                    "corrupt equivocation record: embedded support pubkey fingerprint diverges from slot"
                        .to_string(),
                ));
            }
            let signing_bytes = support.canonical_signing_bytes()?;
            verify_ed25519(&support.signer_pubkey_hex, &signing_bytes, &support.signature).map_err(
                |e| {
                    EvechainError::Storage(format!(
                        "corrupt equivocation record: embedded support signature verification failed: {e}"
                    ))
                },
            )?;
        }
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize)]
struct StoreLockMetadata {
    pid: u32,
    created_at_ms: u64,
}

/// Exclusive cross-process and cross-instance OS lockfile (`O_CREAT | O_EXCL` via `create_new(true)`).
#[derive(Debug)]
struct EquivocationLockGuard {
    lock_path: PathBuf,
}

impl EquivocationLockGuard {
    fn acquire(dir: &Path) -> EResult<Self> {
        let lock_path = dir.join("equivocation_store.lock");
        let open_lock = || {
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .mode(0o600)
                    .open(&lock_path)
            }
            #[cfg(not(unix))]
            {
                OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&lock_path)
            }
        };

        // Only Linux can verify an orphaned process lock through /proc. Keep
        // this as a single explicit retry so non-Linux targets never compile
        // a loop that cannot repeat.
        #[cfg(target_os = "linux")]
        let open_res = {
            let mut open_res = open_lock();
            let is_orphaned_lock = matches!(
                &open_res,
                Err(error) if error.kind() == ErrorKind::AlreadyExists
            ) && fs::read_to_string(&lock_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<StoreLockMetadata>(&raw).ok())
                .is_some_and(|existing| {
                    existing.pid != std::process::id()
                        && Path::new("/proc").exists()
                        && !Path::new(&format!("/proc/{}", existing.pid)).exists()
                });

            if is_orphaned_lock && fs::remove_file(&lock_path).is_ok() {
                open_res = open_lock();
            }
            open_res
        };
        #[cfg(not(target_os = "linux"))]
        let open_res = open_lock();

        let mut file = match open_res {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                return Err(EvechainError::Storage(format!(
                    "equivocation store `{:?}` is already locked by an active writer",
                    lock_path
                )));
            }
            Err(error) => {
                return Err(EvechainError::Storage(format!(
                    "acquire equivocation store lock `{:?}` failed: {error}",
                    lock_path
                )));
            }
        };

        let meta = StoreLockMetadata {
            pid: std::process::id(),
            created_at_ms: now_ms(),
        };
        let bytes = serde_json::to_vec(&meta)
            .map_err(|error| EvechainError::Serialization(error.to_string()))?;
        file.write_all(&bytes).map_err(|error| {
            EvechainError::Storage(format!("write equivocation lock failed: {error}"))
        })?;
        file.sync_all().map_err(|error| {
            EvechainError::Storage(format!("fsync equivocation lock failed: {error}"))
        })?;

        Ok(Self { lock_path })
    }
}

impl Drop for EquivocationLockGuard {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.lock_path);
    }
}

/// Durable fail-closed anti-equivocation store backed by an OS exclusive writer lock and fsynced WAL files inside `storage_dir`.
#[derive(Debug, Clone)]
pub struct EquivocationStore {
    storage_dir: PathBuf,
    supports_wal_path: PathBuf,
    evidence_wal_path: PathBuf,
    incidents_wal_path: PathBuf,
    _lock: Arc<EquivocationLockGuard>,
    slots: BTreeMap<String, PersistedSupportRecord>,
    evidence: Vec<EquivocationEvidence>,
    incidents: Vec<SigningConflictIncident>,
}

impl EquivocationStore {
    fn is_locked_out_of_older_round(
        &self,
        network_id: &str,
        genesis_commitment: &str,
        signer_id: &str,
        height: u64,
        proposal_round: u64,
        support_phase: SupportPhase,
    ) -> bool {
        support_phase != SupportPhase::RoundChange
            && self.slots.values().any(|record| {
                record.slot.network_id == network_id
                    && record.slot.genesis_commitment == genesis_commitment
                    && record.slot.signer_id == signer_id
                    && record.slot.height == height
                    && record.slot.support_phase == SupportPhase::RoundChange
                    && record.slot.round > proposal_round
            })
    }

    pub fn open(storage_dir: impl AsRef<Path>) -> EResult<Self> {
        let dir = storage_dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir).map_err(|e| {
            EvechainError::Storage(format!(
                "failed creating durable equivocation store directory {:?}: {e}",
                dir
            ))
        })?;
        let lock = Arc::new(EquivocationLockGuard::acquire(&dir)?);
        let supports_wal_path = dir.join("equivocation_supports.wal");
        let evidence_wal_path = dir.join("equivocation_evidence.wal");
        let incidents_wal_path = dir.join("equivocation_incidents.wal");

        let mut store = Self {
            storage_dir: dir,
            supports_wal_path,
            evidence_wal_path,
            incidents_wal_path,
            _lock: lock,
            slots: BTreeMap::new(),
            evidence: Vec::new(),
            incidents: Vec::new(),
        };
        store.reload_strict()?;
        Ok(store)
    }

    fn read_and_verify_from_disk(
        supports_wal_path: &Path,
        evidence_wal_path: &Path,
        incidents_wal_path: &Path,
    ) -> EResult<VerifiedEquivocationDiskState> {
        let mut slots: BTreeMap<String, PersistedSupportRecord> = BTreeMap::new();
        if supports_wal_path.exists() {
            let file = File::open(supports_wal_path).map_err(|e| {
                EvechainError::Storage(format!("open equivocation_supports.wal failed: {e}"))
            })?;
            let reader = BufReader::new(file);
            for (idx, line) in reader.lines().enumerate() {
                let line = line.map_err(|e| EvechainError::Storage(e.to_string()))?;
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let rec: PersistedSupportRecord = serde_json::from_str(trimmed).map_err(|e| {
                    EvechainError::Storage(format!(
                        "corrupt equivocation_supports.wal line {}: {e}",
                        idx + 1
                    ))
                })?;
                rec.verify_integrity()?;
                if let Some(prev) = slots.get(&rec.slot_id) {
                    if supports_conflict(
                        &prev.proposal_id,
                        &prev.proposal_digest,
                        &prev.post_state_root,
                        &prev.signer_set_hash,
                        &prev.consensus_parameters_hash,
                        &prev.parent_commitment,
                        prev.approve,
                        &rec.proposal_id,
                        &rec.proposal_digest,
                        &rec.post_state_root,
                        &rec.signer_set_hash,
                        &rec.consensus_parameters_hash,
                        &rec.parent_commitment,
                        rec.approve,
                    ) {
                        return Err(EvechainError::Storage(format!(
                            "equivocation_supports.wal corruption: conflicting proposals in same slot {}",
                            rec.slot_id
                        )));
                    }
                    // Allow IntentPending -> Signed upgrade or idempotent Signed repeat
                    if prev.status == PersistedSupportStatus::Signed
                        && rec.status == PersistedSupportStatus::IntentPending
                    {
                        continue;
                    }
                }
                slots.insert(rec.slot_id.clone(), rec);
            }
        }

        let mut evidence = Vec::new();
        if evidence_wal_path.exists() {
            let file = File::open(evidence_wal_path).map_err(|e| {
                EvechainError::Storage(format!("open equivocation_evidence.wal failed: {e}"))
            })?;
            let reader = BufReader::new(file);
            for (idx, line) in reader.lines().enumerate() {
                let line = line.map_err(|e| EvechainError::Storage(e.to_string()))?;
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let ev: EquivocationEvidence = serde_json::from_str(trimmed).map_err(|e| {
                    EvechainError::Storage(format!(
                        "corrupt equivocation_evidence.wal line {}: {e}",
                        idx + 1
                    ))
                })?;
                ev.verify_cryptographic_conflict().map_err(|e| {
                    EvechainError::Storage(format!(
                        "corrupt equivocation_evidence.wal line {}: {e}",
                        idx + 1
                    ))
                })?;
                evidence.push(ev);
            }
        }

        let mut incidents = Vec::new();
        if incidents_wal_path.exists() {
            let file = File::open(incidents_wal_path).map_err(|e| {
                EvechainError::Storage(format!("open equivocation_incidents.wal failed: {e}"))
            })?;
            let reader = BufReader::new(file);
            for (idx, line) in reader.lines().enumerate() {
                let line = line.map_err(|e| EvechainError::Storage(e.to_string()))?;
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let inc: SigningConflictIncident = serde_json::from_str(trimmed).map_err(|e| {
                    EvechainError::Storage(format!(
                        "corrupt equivocation_incidents.wal line {}: {e}",
                        idx + 1
                    ))
                })?;
                incidents.push(inc);
            }
        }

        Ok((slots, evidence, incidents))
    }

    pub fn reload_strict(&mut self) -> EResult<()> {
        let (slots, evidence, incidents) = Self::read_and_verify_from_disk(
            &self.supports_wal_path,
            &self.evidence_wal_path,
            &self.incidents_wal_path,
        )?;
        self.slots = slots;
        self.evidence = evidence;
        self.incidents = incidents;
        Ok(())
    }

    /// Full content-and-cryptographic health comparison between in-memory state and on-disk WALs.
    pub fn check_health(&self) -> EResult<()> {
        let (disk_slots, disk_evidence, disk_incidents) = Self::read_and_verify_from_disk(
            &self.supports_wal_path,
            &self.evidence_wal_path,
            &self.incidents_wal_path,
        )?;
        if disk_slots != self.slots {
            return Err(EvechainError::Storage(
                "in-memory equivocation slot map diverged from disk WAL contents".to_string(),
            ));
        }
        if disk_evidence != self.evidence {
            return Err(EvechainError::Storage(
                "in-memory equivocation evidence log diverged from disk WAL contents".to_string(),
            ));
        }
        if disk_incidents != self.incidents {
            return Err(EvechainError::Storage(
                "in-memory signing conflict incidents diverged from disk WAL contents".to_string(),
            ));
        }
        Ok(())
    }

    pub fn storage_dir(&self) -> &Path {
        &self.storage_dir
    }

    pub fn evidence(&self) -> &[EquivocationEvidence] {
        &self.evidence
    }

    pub fn incidents(&self) -> &[SigningConflictIncident] {
        &self.incidents
    }

    pub fn recorded_slots_count(&self) -> usize {
        self.slots.len()
    }

    /// Returns durable round-change supports for one network height, allowing
    /// nodes to reconstruct their current view after restart or peer reconnect.
    pub fn round_change_supports(
        &self,
        network_id: &str,
        genesis_commitment: &str,
        height: u64,
    ) -> Vec<ConsensusSupport> {
        let mut supports: Vec<ConsensusSupport> = self
            .slots
            .values()
            .filter(|record| {
                record.status == PersistedSupportStatus::Signed
                    && record.slot.network_id == network_id
                    && record.slot.genesis_commitment == genesis_commitment
                    && record.slot.height == height
                    && record.slot.support_phase == SupportPhase::RoundChange
            })
            .filter_map(|record| record.signed_support.clone())
            .collect();
        supports.sort_by(|a, b| {
            a.round
                .cmp(&b.round)
                .then_with(|| a.signer_id.cmp(&b.signer_id))
        });
        supports
    }

    fn append_support_record_fsync(&self, record: &PersistedSupportRecord) -> EResult<()> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.supports_wal_path)
            .map_err(|e| {
                EvechainError::Storage(format!("open equivocation_supports.wal failed: {e}"))
            })?;
        let line = serde_json::to_string(record)
            .map_err(|e| EvechainError::Serialization(e.to_string()))?;
        writeln!(file, "{line}").map_err(|e| {
            EvechainError::Storage(format!("write equivocation_supports.wal failed: {e}"))
        })?;
        file.sync_all().map_err(|e| {
            EvechainError::Storage(format!("fsync equivocation_supports.wal failed: {e}"))
        })?;
        Ok(())
    }

    fn append_evidence_fsync(&mut self, ev: EquivocationEvidence) -> EResult<()> {
        ev.verify_cryptographic_conflict()?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.evidence_wal_path)
            .map_err(|e| {
                EvechainError::Storage(format!("open equivocation_evidence.wal failed: {e}"))
            })?;
        let line =
            serde_json::to_string(&ev).map_err(|e| EvechainError::Serialization(e.to_string()))?;
        writeln!(file, "{line}").map_err(|e| {
            EvechainError::Storage(format!("write equivocation_evidence.wal failed: {e}"))
        })?;
        file.sync_all().map_err(|e| {
            EvechainError::Storage(format!("fsync equivocation_evidence.wal failed: {e}"))
        })?;
        self.evidence.push(ev);
        Ok(())
    }

    fn append_incident_fsync(&mut self, inc: SigningConflictIncident) -> EResult<()> {
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.incidents_wal_path)
            .map_err(|e| {
                EvechainError::Storage(format!("open equivocation_incidents.wal failed: {e}"))
            })?;
        let line =
            serde_json::to_string(&inc).map_err(|e| EvechainError::Serialization(e.to_string()))?;
        writeln!(file, "{line}").map_err(|e| {
            EvechainError::Storage(format!("write equivocation_incidents.wal failed: {e}"))
        })?;
        file.sync_all().map_err(|e| {
            EvechainError::Storage(format!("fsync equivocation_incidents.wal failed: {e}"))
        })?;
        self.incidents.push(inc);
        Ok(())
    }

    /// Strict fail-closed durable anti-equivocation sequence:
    /// 1. Validate signer membership and signer key identity
    /// 2. Validate full proposal digest and metadata
    /// 3. Check durable store before signing:
    ///    - Reject any conflicting proposal at `(network_id, genesis_commitment, signer_id, pubkey_fingerprint, epoch, height, round, support_phase, protocol_version)`
    ///    - Return identical signed support if idempotent exact retry after already completing
    /// 4. Persist & fsync `IntentPending` record BEFORE calling `signer.sign(...)`
    /// 5. Invoke `signer.sign(...)` and verify produced signature
    /// 6. Persist & fsync `Signed` record BEFORE returning the support for broadcast
    pub fn sign_support_safely(
        &mut self,
        consensus_signer: &ConsensusSigner,
        signer: &dyn SigningProvider,
        proposal: &ConsensusProposal,
        approve: bool,
        support_phase: SupportPhase,
        timestamp_ms: u64,
    ) -> EResult<ConsensusSupport> {
        self.sign_support_safely_with_failpoint(
            consensus_signer,
            signer,
            proposal,
            approve,
            support_phase,
            timestamp_ms,
            false,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn sign_support_safely_with_failpoint(
        &mut self,
        consensus_signer: &ConsensusSigner,
        signer: &dyn SigningProvider,
        proposal: &ConsensusProposal,
        approve: bool,
        support_phase: SupportPhase,
        timestamp_ms: u64,
        fail_after_intent_before_sign: bool,
    ) -> EResult<ConsensusSupport> {
        if !consensus_signer.active || consensus_signer.weight == 0 {
            return Err(EvechainError::Consensus(format!(
                "signer `{}` is inactive or zero-weight",
                consensus_signer.signer_id
            )));
        }
        let val_pk = consensus_signer.canonical_pubkey_bytes()?;
        let signer_pk = canonical_ed25519_pubkey_bytes(signer.public_key_hex())?;
        if val_pk != signer_pk {
            return Err(EvechainError::Authorization(
                "signing provider public key does not match signer public key".to_string(),
            ));
        }

        proposal.verify_digest_and_metadata()?;

        if self.is_locked_out_of_older_round(
            &proposal.network_id,
            &proposal.genesis_commitment,
            &consensus_signer.signer_id,
            proposal.height,
            proposal.round,
            support_phase,
        ) {
            return Err(EvechainError::Consensus(format!(
                "signer `{}` is locked out of older round {} by a durable round-change Support",
                consensus_signer.signer_id, proposal.round
            )));
        }

        let slot = SupportSlotKey::from_proposal(proposal, consensus_signer, support_phase)?;
        let slot_id = slot.slot_id()?;

        let mut need_intent_write = true;
        if let Some(existing) = self.slots.get(&slot_id).cloned() {
            if supports_conflict(
                &existing.proposal_id,
                &existing.proposal_digest,
                &existing.post_state_root,
                &existing.signer_set_hash,
                &existing.consensus_parameters_hash,
                &existing.parent_commitment,
                existing.approve,
                &proposal.proposal_id,
                &proposal.proposal_digest,
                &proposal.post_state_root,
                &proposal.signer_set_hash,
                &proposal.consensus_parameters_hash,
                &proposal.parent_commitment,
                approve,
            ) {
                let incident = SigningConflictIncident {
                    classification: SupportEvidenceClassification::ConflictingSigningIntent,
                    network_id: proposal.network_id.clone(),
                    genesis_commitment: proposal.genesis_commitment.clone(),
                    protocol_version: proposal.protocol_version.clone(),
                    signer_id: consensus_signer.signer_id.clone(),
                    pubkey_fingerprint: slot.pubkey_fingerprint.clone(),
                    epoch: proposal.epoch,
                    height: proposal.height,
                    round: proposal.round,
                    support_phase,
                    existing_proposal_id: existing.proposal_id.clone(),
                    existing_proposal_digest: existing.proposal_digest.clone(),
                    conflicting_proposal_id: proposal.proposal_id.clone(),
                    conflicting_proposal_digest: proposal.proposal_digest.clone(),
                    observed_support: None,
                    reason: format!(
                        "local signing conflict refused against existing {:?} slot `{}`",
                        existing.status, existing.proposal_id
                    ),
                    detected_at_ms: timestamp_ms,
                };
                self.append_incident_fsync(incident)?;
                return Err(EvechainError::Consensus(format!(
                    "equivocation refused: signer `{}` already committed slot (epoch={}, height={}, round={}, phase={}) to proposal `{}` (digest {})",
                    consensus_signer.signer_id,
                    proposal.epoch,
                    proposal.height,
                    proposal.round,
                    support_phase.as_str(),
                    existing.proposal_id,
                    existing.proposal_digest
                )));
            }
            if existing.status == PersistedSupportStatus::Signed {
                if let Some(support) = &existing.signed_support {
                    return Ok(support.clone());
                }
            }
            // Resuming exact-same proposal intent after crash between intent & sign
            need_intent_write = false;
        }

        if need_intent_write {
            let mut intent = PersistedSupportRecord {
                slot_id: slot_id.clone(),
                slot: slot.clone(),
                status: PersistedSupportStatus::IntentPending,
                proposal_id: proposal.proposal_id.clone(),
                proposal_digest: proposal.proposal_digest.clone(),
                signer_set_hash: proposal.signer_set_hash.clone(),
                consensus_parameters_hash: proposal.consensus_parameters_hash.clone(),
                parent_commitment: proposal.parent_commitment.clone(),
                pre_state_root: proposal.pre_state_root.clone(),
                post_state_root: proposal.post_state_root.clone(),
                operation_scope: proposal.operation_scope.clone(),
                approve,
                recorded_at_ms: timestamp_ms,
                signed_support: None,
                record_hash: String::new(),
            };
            intent.record_hash = intent.compute_record_hash()?;
            self.append_support_record_fsync(&intent)?;
            self.slots.insert(slot_id.clone(), intent);
        }

        if fail_after_intent_before_sign {
            return Err(EvechainError::Storage(
                "simulated crash after persisting support signing intent".to_string(),
            ));
        }

        let mut support = ConsensusSupport {
            proposal_id: proposal.proposal_id.clone(),
            proposal_digest: proposal.proposal_digest.clone(),
            network_id: proposal.network_id.clone(),
            genesis_commitment: proposal.genesis_commitment.clone(),
            protocol_version: proposal.protocol_version.clone(),
            height: proposal.height,
            round: proposal.round,
            epoch: proposal.epoch,
            signer_set_hash: proposal.signer_set_hash.clone(),
            consensus_parameters_hash: proposal.consensus_parameters_hash.clone(),
            parent_commitment: proposal.parent_commitment.clone(),
            pre_state_root: proposal.pre_state_root.clone(),
            post_state_root: proposal.post_state_root.clone(),
            operation_scope: proposal.operation_scope.clone(),
            support_phase,
            signer_id: consensus_signer.signer_id.clone(),
            signer_pubkey_hex: consensus_signer.signer_pubkey_hex.clone(),
            approve,
            timestamp_ms,
            signature: String::new(),
        };
        let bytes = support.canonical_signing_bytes()?;
        support.signature = signer.sign(&bytes)?;
        support.verify(consensus_signer)?;

        let mut signed_rec = PersistedSupportRecord {
            slot_id: slot_id.clone(),
            slot,
            status: PersistedSupportStatus::Signed,
            proposal_id: proposal.proposal_id.clone(),
            proposal_digest: proposal.proposal_digest.clone(),
            signer_set_hash: proposal.signer_set_hash.clone(),
            consensus_parameters_hash: proposal.consensus_parameters_hash.clone(),
            parent_commitment: proposal.parent_commitment.clone(),
            pre_state_root: proposal.pre_state_root.clone(),
            post_state_root: proposal.post_state_root.clone(),
            operation_scope: proposal.operation_scope.clone(),
            approve,
            recorded_at_ms: timestamp_ms,
            signed_support: Some(support.clone()),
            record_hash: String::new(),
        };
        signed_rec.record_hash = signed_rec.compute_record_hash()?;
        self.append_support_record_fsync(&signed_rec)?;
        self.slots.insert(slot_id, signed_rec);

        Ok(support)
    }

    /// Record an observed support after verifying historical membership, consensus parameters,
    /// optional proposal binding, and Ed25519 signature before any conflict/evidence persistence.
    pub fn record_verified_observed_support(
        &mut self,
        membership: &SignerMembership,
        expected_proposal: Option<&ConsensusProposal>,
        support: &ConsensusSupport,
        timestamp_ms: u64,
    ) -> EResult<()> {
        if let Err(err) = (|| -> EResult<()> {
            let _val = verify_consensus_support(membership, support)?;
            let expected_vhash = membership.signer_set_hash()?;
            if support.signer_set_hash != expected_vhash {
                return Err(EvechainError::Consensus(format!(
                    "observed support signer_set_hash `{}` != historical `{expected_vhash}`",
                    support.signer_set_hash
                )));
            }
            let expected_params_hash = membership.consensus_parameters_hash()?;
            if self.is_locked_out_of_older_round(
                &support.network_id,
                &support.genesis_commitment,
                &support.signer_id,
                support.height,
                support.round,
                support.support_phase,
            ) {
                return Err(EvechainError::Consensus(format!(
                    "observed older-round Support from signer `{}` conflicts with its durable round-change lock",
                    support.signer_id
                )));
            }
            if support.consensus_parameters_hash != expected_params_hash {
                return Err(EvechainError::Consensus(format!(
                    "observed support consensus_parameters_hash `{}` != historical `{expected_params_hash}`",
                    support.consensus_parameters_hash
                )));
            }
            if let Some(prop) = expected_proposal {
                prop.verify_digest_and_metadata()?;
                if support.proposal_id == prop.proposal_id
                    && (support.proposal_digest != prop.proposal_digest
                        || support.network_id != prop.network_id
                        || support.genesis_commitment != prop.genesis_commitment
                        || support.protocol_version != prop.protocol_version
                        || support.height != prop.height
                        || support.round != prop.round
                        || support.epoch != prop.epoch)
                {
                    return Err(EvechainError::Consensus(
                        "observed support commitments diverge from expected proposal".to_string(),
                    ));
                }
            }
            Ok(())
        })() {
            let inc = SigningConflictIncident {
                classification: SupportEvidenceClassification::InvalidObservedSupport,
                network_id: support.network_id.clone(),
                genesis_commitment: support.genesis_commitment.clone(),
                protocol_version: support.protocol_version.clone(),
                signer_id: support.signer_id.clone(),
                pubkey_fingerprint: pubkey_fingerprint(&support.signer_pubkey_hex)
                    .unwrap_or_default(),
                epoch: support.epoch,
                height: support.height,
                round: support.round,
                support_phase: support.support_phase,
                existing_proposal_id: String::new(),
                existing_proposal_digest: String::new(),
                conflicting_proposal_id: support.proposal_id.clone(),
                conflicting_proposal_digest: support.proposal_digest.clone(),
                observed_support: Some(support.clone()),
                reason: format!(
                    "invalid observed support failed membership/signature check: {err}"
                ),
                detected_at_ms: timestamp_ms,
            };
            self.append_incident_fsync(inc)?;
            return Err(err);
        }
        self.record_observed_support(support, timestamp_ms)
    }

    pub fn record_observed_support(
        &mut self,
        support: &ConsensusSupport,
        timestamp_ms: u64,
    ) -> EResult<()> {
        let slot = match verify_standalone_support_signature_and_fields(support) {
            Ok(s) => s,
            Err(err) => {
                let inc = SigningConflictIncident {
                    classification: SupportEvidenceClassification::InvalidObservedSupport,
                    network_id: support.network_id.clone(),
                    genesis_commitment: support.genesis_commitment.clone(),
                    protocol_version: support.protocol_version.clone(),
                    signer_id: support.signer_id.clone(),
                    pubkey_fingerprint: pubkey_fingerprint(&support.signer_pubkey_hex)
                        .unwrap_or_default(),
                    epoch: support.epoch,
                    height: support.height,
                    round: support.round,
                    support_phase: support.support_phase,
                    existing_proposal_id: String::new(),
                    existing_proposal_digest: String::new(),
                    conflicting_proposal_id: support.proposal_id.clone(),
                    conflicting_proposal_digest: support.proposal_digest.clone(),
                    observed_support: Some(support.clone()),
                    reason: format!(
                        "invalid observed support rejected without creating evidence: {err}"
                    ),
                    detected_at_ms: timestamp_ms,
                };
                self.append_incident_fsync(inc)?;
                return Err(err);
            }
        };
        let slot_id = slot.slot_id()?;
        if let Some(prev) = self.slots.get(&slot_id).cloned() {
            if supports_conflict(
                &prev.proposal_id,
                &prev.proposal_digest,
                &prev.post_state_root,
                &prev.signer_set_hash,
                &prev.consensus_parameters_hash,
                &prev.parent_commitment,
                prev.approve,
                &support.proposal_id,
                &support.proposal_digest,
                &support.post_state_root,
                &support.signer_set_hash,
                &support.consensus_parameters_hash,
                &support.parent_commitment,
                support.approve,
            ) {
                match prev.signed_support {
                    Some(prev_support) if prev.status == PersistedSupportStatus::Signed => {
                        let ev = EquivocationEvidence {
                            network_id: support.network_id.clone(),
                            genesis_commitment: support.genesis_commitment.clone(),
                            protocol_version: support.protocol_version.clone(),
                            signer_id: support.signer_id.clone(),
                            pubkey_fingerprint: slot.pubkey_fingerprint,
                            epoch: support.epoch,
                            height: support.height,
                            round: support.round,
                            support_phase: support.support_phase,
                            reason: format!(
                                "equivocation detected against durable signed support `{}`",
                                prev.proposal_id
                            ),
                            support_a: prev_support,
                            support_b: support.clone(),
                            detected_at_ms: timestamp_ms,
                        };
                        self.append_evidence_fsync(ev)?;
                        return Err(EvechainError::Consensus(format!(
                            "equivocation detected from signer `{}` at height {} round {}",
                            support.signer_id, support.height, support.round
                        )));
                    }
                    _ => {
                        // Existing slot is an unsigned IntentPending reservation: preserve original intent
                        // and record a ConflictingSigningIntent incident WITHOUT fabricating an empty-sig support.
                        let inc = SigningConflictIncident {
                            classification: SupportEvidenceClassification::ConflictingSigningIntent,
                            network_id: support.network_id.clone(),
                            genesis_commitment: support.genesis_commitment.clone(),
                            protocol_version: support.protocol_version.clone(),
                            signer_id: support.signer_id.clone(),
                            pubkey_fingerprint: slot.pubkey_fingerprint,
                            epoch: support.epoch,
                            height: support.height,
                            round: support.round,
                            support_phase: support.support_phase,
                            existing_proposal_id: prev.proposal_id.clone(),
                            existing_proposal_digest: prev.proposal_digest.clone(),
                            conflicting_proposal_id: support.proposal_id.clone(),
                            conflicting_proposal_digest: support.proposal_digest.clone(),
                            observed_support: Some(support.clone()),
                            reason: format!(
                                "observed signed support `{}` conflicts with unsigned local IntentPending slot `{}`",
                                support.proposal_id, prev.proposal_id
                            ),
                            detected_at_ms: timestamp_ms,
                        };
                        self.append_incident_fsync(inc)?;
                        return Err(EvechainError::Consensus(format!(
                            "conflicting support for signer `{}` against durable IntentPending slot `{}` at height {} round {}",
                            support.signer_id, prev.proposal_id, support.height, support.round
                        )));
                    }
                }
            }
            return Ok(());
        }

        let mut rec = PersistedSupportRecord {
            slot_id: slot_id.clone(),
            slot,
            status: PersistedSupportStatus::Signed,
            proposal_id: support.proposal_id.clone(),
            proposal_digest: support.proposal_digest.clone(),
            signer_set_hash: support.signer_set_hash.clone(),
            consensus_parameters_hash: support.consensus_parameters_hash.clone(),
            parent_commitment: support.parent_commitment.clone(),
            pre_state_root: support.pre_state_root.clone(),
            post_state_root: support.post_state_root.clone(),
            operation_scope: support.operation_scope.clone(),
            approve: support.approve,
            recorded_at_ms: timestamp_ms,
            signed_support: Some(support.clone()),
            record_hash: String::new(),
        };
        rec.record_hash = rec.compute_record_hash()?;
        self.append_support_record_fsync(&rec)?;
        self.slots.insert(slot_id, rec);
        Ok(())
    }
}
