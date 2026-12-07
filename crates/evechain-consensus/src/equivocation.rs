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
    #[serde(default, skip_serializing_if = "Option::is_none")]
    process_start_time_ticks: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    boot_id: Option<String>,
}

#[cfg(target_os = "linux")]
#[derive(Debug, PartialEq, Eq)]
enum LockOwnerStatus {
    Active,
    Stale,
}

#[cfg(target_os = "linux")]
struct LinuxProcessStat {
    state: char,
    start_time_ticks: u64,
}

#[cfg(target_os = "linux")]
fn read_linux_process_stat(pid: u32) -> std::io::Result<LinuxProcessStat> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    let (_, fields) = stat.rsplit_once(')').ok_or_else(|| {
        std::io::Error::new(std::io::ErrorKind::InvalidData, "malformed proc stat")
    })?;
    let fields: Vec<_> = fields.split_whitespace().collect();
    let state = fields
        .first()
        .and_then(|state| state.chars().next())
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "missing state"))?;
    let start_time_ticks = fields
        .get(19)
        .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::InvalidData, "missing start time"))?
        .parse()
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidData, error))?;
    Ok(LinuxProcessStat {
        state,
        start_time_ticks,
    })
}

#[cfg(target_os = "linux")]
fn process_start_time_ticks(pid: u32) -> std::io::Result<u64> {
    read_linux_process_stat(pid).map(|stat| stat.start_time_ticks)
}

#[cfg(target_os = "linux")]
fn linux_boot_id() -> std::io::Result<String> {
    let boot_id = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    let boot_id = boot_id.trim();
    if !is_valid_boot_id(boot_id) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "malformed Linux boot ID",
        ));
    }
    Ok(boot_id.to_owned())
}

#[cfg(target_os = "linux")]
fn is_valid_boot_id(boot_id: &str) -> bool {
    boot_id.len() == 36
        && boot_id
            .bytes()
            .enumerate()
            .all(|(index, byte)| match index {
                8 | 13 | 18 | 23 => byte == b'-',
                _ => byte.is_ascii_hexdigit(),
            })
}

#[cfg(target_os = "linux")]
fn classify_existing_lock(metadata: &StoreLockMetadata) -> Result<LockOwnerStatus, String> {
    if metadata.pid == 0 || metadata.created_at_ms == 0 {
        return Err("lock metadata is missing valid PID or creation timestamp".to_string());
    }
    let recorded_start_time = metadata
        .process_start_time_ticks
        .ok_or_else(|| "lock metadata has no process start-time identity".to_string())?;
    let recorded_boot_id = metadata
        .boot_id
        .as_deref()
        .filter(|boot_id| is_valid_boot_id(boot_id))
        .ok_or_else(|| "lock metadata has no Linux boot identity".to_string())?;
    let current_boot_id =
        linux_boot_id().map_err(|error| format!("read Linux boot ID failed: {error}"))?;

    if recorded_boot_id != current_boot_id {
        return Ok(LockOwnerStatus::Stale);
    }

    match read_linux_process_stat(metadata.pid) {
        Ok(stat)
            if !matches!(stat.state, 'Z' | 'X') && stat.start_time_ticks == recorded_start_time =>
        {
            Ok(LockOwnerStatus::Active)
        }
        Ok(_) => Ok(LockOwnerStatus::Stale),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(LockOwnerStatus::Stale),
        Err(error) => Err(format!(
            "cannot verify lock owner process identity: {error}"
        )),
    }
}

#[cfg(target_os = "linux")]
fn current_lock_metadata() -> Result<StoreLockMetadata, String> {
    let pid = std::process::id();
    let process_start_time_ticks = process_start_time_ticks(pid)
        .map_err(|error| format!("read current process start time failed: {error}"))?;
    let boot_id = linux_boot_id().map_err(|error| format!("read Linux boot ID failed: {error}"))?;
    Ok(StoreLockMetadata {
        pid,
        created_at_ms: now_ms(),
        process_start_time_ticks: Some(process_start_time_ticks),
        boot_id: Some(boot_id),
    })
}

#[cfg(not(target_os = "linux"))]
fn current_lock_metadata() -> Result<StoreLockMetadata, String> {
    Ok(StoreLockMetadata {
        pid: std::process::id(),
        created_at_ms: now_ms(),
        process_start_time_ticks: None,
        boot_id: None,
    })
}

#[cfg(target_os = "linux")]
struct LockRecoveryGuard {
    _file: std::fs::File,
}

#[cfg(target_os = "linux")]
impl LockRecoveryGuard {
    fn acquire(path: &Path) -> std::io::Result<Self> {
        use std::os::fd::AsRawFd;
        use std::os::unix::fs::OpenOptionsExt;

        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(path)?;
        // SAFETY: `file` owns a valid descriptor for the duration of this call.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) } == -1 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self { _file: file })
    }
}

#[cfg(not(target_os = "linux"))]
struct LockRecoveryGuard;

#[cfg(not(target_os = "linux"))]
impl LockRecoveryGuard {
    fn acquire(_path: &Path) -> std::io::Result<Self> {
        Ok(Self)
    }
}

#[cfg(target_os = "linux")]
fn recover_existing_lock(
    lock_path: &Path,
    open_lock: impl Fn() -> std::io::Result<std::fs::File>,
) -> EResult<std::fs::File> {
    let raw = match fs::read_to_string(lock_path) {
        Ok(raw) => raw,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return open_lock().map_err(|retry_error| {
                EvechainError::Storage(format!(
                    "retry equivocation store lock `{:?}` failed: {retry_error}",
                    lock_path
                ))
            });
        }
        Err(error) => {
            return Err(EvechainError::Storage(format!(
                "read equivocation store lock `{:?}` failed: {error}",
                lock_path
            )));
        }
    };
    let existing: StoreLockMetadata = serde_json::from_str(&raw).map_err(|error| {
        EvechainError::Storage(format!(
            "equivocation store lock `{:?}` has malformed or legacy metadata; explicit operator recovery is required: {error}",
            lock_path
        ))
    })?;
    match classify_existing_lock(&existing) {
        Ok(LockOwnerStatus::Active) => {
            return Err(EvechainError::Storage(format!(
                "equivocation store `{:?}` is already locked by an active writer",
                lock_path
            )));
        }
        Ok(LockOwnerStatus::Stale) => {}
        Err(reason) => {
            return Err(EvechainError::Storage(format!(
                "cannot safely recover equivocation store lock `{:?}`; explicit operator recovery is required: {reason}",
                lock_path
            )));
        }
    }
    match fs::remove_file(lock_path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(EvechainError::Storage(format!(
                "remove verified stale equivocation lock `{:?}` failed: {error}",
                lock_path
            )));
        }
    }
    open_lock().map_err(|error| {
        EvechainError::Storage(format!(
            "recreate equivocation store lock `{:?}` failed: {error}",
            lock_path
        ))
    })
}

/// Exclusive cross-process and cross-instance OS lockfile (`O_CREAT | O_EXCL` via `create_new(true)`).
#[derive(Debug)]
struct EquivocationLockGuard {
    lock_path: PathBuf,
    recovery_lock_path: PathBuf,
}

impl EquivocationLockGuard {
    fn acquire(dir: &Path) -> EResult<Self> {
        let lock_path = dir.join("equivocation_store.lock");
        let recovery_lock_path = dir.join("equivocation_store.lock.recovery");
        let _recovery_lock = LockRecoveryGuard::acquire(&recovery_lock_path).map_err(|error| {
            EvechainError::Storage(format!(
                "acquire equivocation lock recovery guard `{:?}` failed: {error}",
                recovery_lock_path
            ))
        })?;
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

        let meta = current_lock_metadata().map_err(|error| {
            EvechainError::Storage(format!(
                "identify equivocation lock owner for `{:?}` failed: {error}",
                lock_path
            ))
        })?;

        let mut file = match open_lock() {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                #[cfg(target_os = "linux")]
                {
                    recover_existing_lock(&lock_path, open_lock)?
                }
                #[cfg(not(target_os = "linux"))]
                {
                    return Err(EvechainError::Storage(format!(
                        "equivocation store `{:?}` already has a lock; automatic stale-lock recovery is unsupported on this platform",
                        lock_path
                    )));
                }
            }
            Err(error) => {
                return Err(EvechainError::Storage(format!(
                    "acquire equivocation store lock `{:?}` failed: {error}",
                    lock_path
                )));
            }
        };

        let bytes = serde_json::to_vec(&meta).map_err(|error| {
            let _ = fs::remove_file(&lock_path);
            EvechainError::Serialization(error.to_string())
        })?;
        if let Err(error) = file.write_all(&bytes) {
            drop(file);
            let _ = fs::remove_file(&lock_path);
            return Err(EvechainError::Storage(format!(
                "write equivocation lock failed: {error}"
            )));
        }
        if let Err(error) = file.sync_all() {
            drop(file);
            let _ = fs::remove_file(&lock_path);
            return Err(EvechainError::Storage(format!(
                "fsync equivocation lock failed: {error}"
            )));
        }

        Ok(Self {
            lock_path,
            recovery_lock_path,
        })
    }
}

impl Drop for EquivocationLockGuard {
    fn drop(&mut self) {
        if let Ok(_recovery_lock) = LockRecoveryGuard::acquire(&self.recovery_lock_path) {
            let _ = fs::remove_file(&self.lock_path);
        }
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

#[cfg(all(test, target_os = "linux"))]
mod lock_tests {
    use super::*;
    use std::process::{Child, Command};
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::{Arc, Barrier};

    static NEXT_TEMP_DIR: AtomicU64 = AtomicU64::new(0);

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let id = NEXT_TEMP_DIR.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "evechain-equivocation-lock-{}-{id}",
                std::process::id()
            ));
            fs::create_dir(&path).expect("create test directory");
            Self(path)
        }

        fn lock_path(&self) -> PathBuf {
            self.0.join("equivocation_store.lock")
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn metadata(pid: u32, start_time_ticks: u64, boot_id: String) -> StoreLockMetadata {
        StoreLockMetadata {
            pid,
            created_at_ms: now_ms(),
            process_start_time_ticks: Some(start_time_ticks),
            boot_id: Some(boot_id),
        }
    }

    fn write_metadata(path: &Path, metadata: &StoreLockMetadata) {
        fs::write(
            path,
            serde_json::to_vec(metadata).expect("serialize lock metadata"),
        )
        .expect("write lock metadata");
    }

    struct ChildGuard(Child);

    impl ChildGuard {
        fn spawn() -> Self {
            Self(
                Command::new("sleep")
                    .arg("30")
                    .spawn()
                    .expect("spawn lock owner process"),
            )
        }

        fn pid(&self) -> u32 {
            self.0.id()
        }
    }

    impl Drop for ChildGuard {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    #[test]
    fn rejects_lock_owned_by_another_live_process() {
        let directory = TestDir::new();
        let owner = ChildGuard::spawn();
        let owner_pid = owner.pid();
        let start_time = process_start_time_ticks(owner_pid).expect("read child process start");
        write_metadata(
            &directory.lock_path(),
            &metadata(
                owner_pid,
                start_time,
                linux_boot_id().expect("read boot ID"),
            ),
        );

        assert_ne!(owner_pid, std::process::id());
        assert!(EquivocationLockGuard::acquire(&directory.0).is_err());
        assert!(directory.lock_path().exists());
    }

    #[test]
    fn rejects_lock_with_matching_same_pid_identity() {
        let directory = TestDir::new();
        let guard = EquivocationLockGuard::acquire(&directory.0).expect("acquire lock");
        let metadata: StoreLockMetadata = serde_json::from_slice(
            &fs::read(directory.lock_path()).expect("read active lock metadata"),
        )
        .expect("parse active lock metadata");

        assert_eq!(metadata.pid, std::process::id());
        assert_eq!(
            classify_existing_lock(&metadata),
            Ok(LockOwnerStatus::Active)
        );
        assert!(EquivocationLockGuard::acquire(&directory.0).is_err());
        assert!(directory.lock_path().exists());
        drop(guard);
    }

    #[test]
    fn reclaims_same_pid_with_different_start_time() {
        let directory = TestDir::new();
        let pid = std::process::id();
        let current_start_time = process_start_time_ticks(pid).expect("read current process start");
        let old_start_time = current_start_time ^ 1;
        write_metadata(
            &directory.lock_path(),
            &metadata(pid, old_start_time, linux_boot_id().expect("read boot ID")),
        );

        let guard = EquivocationLockGuard::acquire(&directory.0).expect("recover reused PID lock");
        let stored: StoreLockMetadata = serde_json::from_slice(
            &fs::read(directory.lock_path()).expect("read replacement lock"),
        )
        .expect("parse replacement lock");
        assert_eq!(stored.pid, pid);
        assert_eq!(stored.process_start_time_ticks, Some(current_start_time));
        drop(guard);
    }

    #[test]
    fn reclaims_lock_for_process_that_no_longer_exists() {
        let directory = TestDir::new();
        let missing_pid = u32::MAX;
        assert!(process_start_time_ticks(missing_pid).is_err());
        write_metadata(
            &directory.lock_path(),
            &metadata(missing_pid, 1, linux_boot_id().expect("read boot ID")),
        );

        let guard = EquivocationLockGuard::acquire(&directory.0).expect("recover orphaned lock");
        drop(guard);
    }

    #[test]
    fn reclaims_lock_from_a_different_boot() {
        let directory = TestDir::new();
        let pid = std::process::id();
        let start_time = process_start_time_ticks(pid).expect("read current process start");
        write_metadata(
            &directory.lock_path(),
            &metadata(
                pid,
                start_time,
                "00000000-0000-0000-0000-000000000000".to_string(),
            ),
        );

        let guard =
            EquivocationLockGuard::acquire(&directory.0).expect("recover previous boot lock");
        drop(guard);
    }

    #[test]
    fn preserves_legacy_and_malformed_lock_metadata_for_operator_recovery() {
        let directory = TestDir::new();
        let cases = [
            format!(
                r#"{{"pid":{},"created_at_ms":{}}}"#,
                std::process::id(),
                now_ms()
            ),
            r#"{"pid":"not-a-pid","created_at_ms":1,"process_start_time_ticks":1,"boot_id":"boot"}"#
                .to_string(),
            format!(
                r#"{{"pid":{},"created_at_ms":{},"process_start_time_ticks":1,"boot_id":"not-a-boot-id"}}"#,
                std::process::id(),
                now_ms()
            ),
        ];

        for contents in cases {
            fs::write(directory.lock_path(), &contents).expect("write ambiguous lock");
            let error = EquivocationLockGuard::acquire(&directory.0)
                .expect_err("ambiguous lock must fail closed");
            assert!(error.to_string().contains("explicit operator recovery"));
            assert_eq!(
                fs::read_to_string(directory.lock_path()).expect("read preserved lock"),
                contents
            );
            fs::remove_file(directory.lock_path()).expect("remove test fixture");
        }
    }

    #[test]
    fn concurrent_lock_acquisition_has_exactly_one_winner() {
        const CONTENDERS: usize = 8;
        let directory = Arc::new(TestDir::new());
        let barrier = Arc::new(Barrier::new(CONTENDERS));
        let mut threads = Vec::new();

        for _ in 0..CONTENDERS {
            let path = Arc::clone(&directory);
            let barrier = Arc::clone(&barrier);
            threads.push(std::thread::spawn(move || {
                barrier.wait();
                EquivocationLockGuard::acquire(&path.0)
            }));
        }

        let guards: Vec<_> = threads
            .into_iter()
            .map(|thread| thread.join().expect("join contender"))
            .collect();
        assert_eq!(guards.iter().filter(|guard| guard.is_ok()).count(), 1);
        drop(guards);
        assert!(!directory.lock_path().exists());
    }

    #[test]
    fn dropping_guard_releases_lock_for_next_writer() {
        let directory = TestDir::new();
        let guard = EquivocationLockGuard::acquire(&directory.0).expect("acquire lock");
        assert!(directory.lock_path().exists());
        drop(guard);
        assert!(!directory.lock_path().exists());

        let next_guard =
            EquivocationLockGuard::acquire(&directory.0).expect("acquire released lock");
        drop(next_guard);
    }
}
