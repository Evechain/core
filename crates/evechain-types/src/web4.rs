use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

use crate::error::{VNetworkError, VResult};
use crate::identity::{canonical_ed25519_pubkey_bytes, ParticipantRecord};
use crate::ids::derive_prefixed_id;

/// A Web4 principal is distinct from a network participant or node.
/// Participants prove network membership; principals own and exercise authority.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum PrincipalKind {
    Person,
    Entity,
    Agent,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct PrincipalRef {
    pub kind: PrincipalKind,
    pub id: String,
}

impl PrincipalRef {
    pub fn new(kind: PrincipalKind, id: impl Into<String>) -> Self {
        Self {
            kind,
            id: id.into(),
        }
    }

    pub fn validate(&self) -> VResult<()> {
        if self.id.trim().is_empty() {
            return Err(VNetworkError::Validation(
                "principal reference id cannot be empty".to_string(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntityType {
    Personal,
    Organization,
    Business,
    Dao,
    Project,
    Group,
    Institution,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntityStatus {
    Active,
    Suspended,
    Revoked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EntityRecord {
    pub entity_id: String,
    pub entity_type: EntityType,
    pub name: String,
    pub creator: PrincipalRef,
    pub owner: PrincipalRef,
    pub controller: PrincipalRef,
    pub parent_entity_id: Option<String>,
    pub status: EntityStatus,
    pub metadata: BTreeMap<String, String>,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
    pub version: u64,
}

impl EntityRecord {
    pub fn validate(&self) -> VResult<()> {
        if self.entity_id.trim().is_empty() || self.name.trim().is_empty() || self.version == 0 {
            return Err(VNetworkError::Validation(
                "entity id, name and positive version are required".to_string(),
            ));
        }
        self.creator.validate()?;
        self.owner.validate()?;
        self.controller.validate()?;
        if self.owner.kind == PrincipalKind::Agent {
            return Err(VNetworkError::Authorization(
                "an agent cannot be the direct owner of an entity".to_string(),
            ));
        }
        if self.updated_at_ms < self.created_at_ms {
            return Err(VNetworkError::Validation(
                "entity updated_at_ms cannot precede created_at_ms".to_string(),
            ));
        }
        if self
            .parent_entity_id
            .as_deref()
            .is_some_and(|value| value.trim().is_empty())
        {
            return Err(VNetworkError::Validation(
                "parent_entity_id cannot be empty when supplied".to_string(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AgentStatus {
    PendingKey,
    Active,
    Suspended,
    Revoked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentKeyRotationRecord {
    pub key_version: u32,
    pub previous_public_key_hex: String,
    pub new_public_key_hex: String,
    pub rotated_at_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentIdentity {
    pub agent_id: String,
    pub controller: PrincipalRef,
    pub public_key_hex: Option<String>,
    pub status: AgentStatus,
    pub key_version: u32,
    #[serde(default)]
    pub key_rotation_history: Vec<AgentKeyRotationRecord>,
    pub created_at_ms: u64,
    pub activated_at_ms: Option<u64>,
    pub revoked_at_ms: Option<u64>,
    pub metadata: BTreeMap<String, String>,
}

impl AgentIdentity {
    pub fn validate(&self) -> VResult<()> {
        if self.agent_id.trim().is_empty() || self.key_version == 0 {
            return Err(VNetworkError::Validation(
                "agent id and positive key_version are required".to_string(),
            ));
        }
        self.controller.validate()?;
        let mut previous_version = 1u32;
        let mut previous_rotated_key: Option<&str> = None;
        for record in &self.key_rotation_history {
            if record.key_version != previous_version.saturating_add(1)
                || record.previous_public_key_hex.trim().is_empty()
                || record.new_public_key_hex.trim().is_empty()
                || record.previous_public_key_hex == record.new_public_key_hex
                || record.rotated_at_ms < self.created_at_ms
                || previous_rotated_key.is_some_and(|key| record.previous_public_key_hex != key)
            {
                return Err(VNetworkError::Validation(
                    "agent key rotation history is invalid, disconnected or out of order"
                        .to_string(),
                ));
            }
            validate_public_key_hex(&record.previous_public_key_hex)?;
            validate_public_key_hex(&record.new_public_key_hex)?;
            previous_version = record.key_version;
            previous_rotated_key = Some(&record.new_public_key_hex);
        }
        if previous_version != self.key_version {
            return Err(VNetworkError::Validation(
                "agent key_version does not match its rotation history".to_string(),
            ));
        }
        if let Some(latest_key) = previous_rotated_key {
            if self.public_key_hex.as_deref() != Some(latest_key) {
                return Err(VNetworkError::Validation(
                    "current agent public key does not match the latest rotation record"
                        .to_string(),
                ));
            }
        }
        match self.status {
            AgentStatus::PendingKey => {
                if self.public_key_hex.is_some()
                    || self.activated_at_ms.is_some()
                    || !self.key_rotation_history.is_empty()
                    || self.key_version != 1
                {
                    return Err(VNetworkError::Validation(
                        "PENDING_KEY agent cannot have an enrolled key or activation time"
                            .to_string(),
                    ));
                }
            }
            AgentStatus::Active => {
                let key = self.public_key_hex.as_deref().ok_or_else(|| {
                    VNetworkError::Authorization(
                        "active agent requires an independently enrolled public key".to_string(),
                    )
                })?;
                validate_public_key_hex(key)?;
                if self.activated_at_ms.is_none() {
                    return Err(VNetworkError::Validation(
                        "active agent requires activated_at_ms".to_string(),
                    ));
                }
                if self.revoked_at_ms.is_some() {
                    return Err(VNetworkError::Validation(
                        "active agent cannot have revoked_at_ms".to_string(),
                    ));
                }
            }
            AgentStatus::Suspended => {
                if let Some(key) = self.public_key_hex.as_deref() {
                    validate_public_key_hex(key)?;
                }
                if self.revoked_at_ms.is_some() {
                    return Err(VNetworkError::Validation(
                        "suspended agent cannot have revoked_at_ms".to_string(),
                    ));
                }
            }
            AgentStatus::Revoked => {
                if self.revoked_at_ms.is_none() {
                    return Err(VNetworkError::Validation(
                        "revoked agent requires revoked_at_ms".to_string(),
                    ));
                }
                if let Some(key) = self.public_key_hex.as_deref() {
                    validate_public_key_hex(key)?;
                }
            }
        }
        Ok(())
    }

    pub fn is_active_at(&self, now_ms: u64) -> bool {
        self.status == AgentStatus::Active
            && self
                .activated_at_ms
                .is_some_and(|activated| activated <= now_ms)
            && self.revoked_at_ms.is_none_or(|revoked| now_ms < revoked)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ResourceScope {
    pub resource_kind: String,
    pub resource_id: String,
}

impl ResourceScope {
    pub fn exact(resource_kind: impl Into<String>, resource_id: impl Into<String>) -> Self {
        Self {
            resource_kind: resource_kind.into(),
            resource_id: resource_id.into(),
        }
    }

    pub fn validate(&self) -> VResult<()> {
        if self.resource_kind.trim().is_empty() || self.resource_id.trim().is_empty() {
            return Err(VNetworkError::Validation(
                "capability resource scope must identify an exact resource".to_string(),
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Web4Right {
    Read,
    Write,
    Own,
    Act,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CapabilityEffect {
    Allow,
    Deny,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct CapabilityConstraints {
    #[serde(default)]
    pub allowed_operations: BTreeSet<String>,
    #[serde(default)]
    pub not_before_ms: Option<u64>,
    #[serde(default)]
    pub expires_at_ms: Option<u64>,
    #[serde(default)]
    pub max_amount_per_operation: Option<u128>,
    #[serde(default)]
    pub allow_delegation: bool,
}

impl CapabilityConstraints {
    pub fn validate(&self) -> VResult<()> {
        if let (Some(start), Some(end)) = (self.not_before_ms, self.expires_at_ms) {
            if start >= end {
                return Err(VNetworkError::Validation(
                    "capability not_before_ms must precede expires_at_ms".to_string(),
                ));
            }
        }
        if self
            .allowed_operations
            .iter()
            .any(|operation| operation.trim().is_empty())
        {
            return Err(VNetworkError::Validation(
                "capability allowed_operations cannot contain empty values".to_string(),
            ));
        }
        Ok(())
    }

    fn permits(&self, operation: &str, amount: Option<u128>, now_ms: u64) -> bool {
        if self.not_before_ms.is_some_and(|start| now_ms < start)
            || self.expires_at_ms.is_some_and(|end| now_ms >= end)
        {
            return false;
        }
        if !self.allowed_operations.is_empty() && !self.allowed_operations.contains(operation) {
            return false;
        }
        match (amount, self.max_amount_per_operation) {
            (Some(value), Some(limit)) => value <= limit,
            (Some(_), None) | (None, _) => true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CapabilityGrant {
    pub grant_id: String,
    pub issuer: PrincipalRef,
    pub subject: PrincipalRef,
    pub scope: ResourceScope,
    pub rights: BTreeSet<Web4Right>,
    pub effect: CapabilityEffect,
    pub constraints: CapabilityConstraints,
    pub parent_grant_id: Option<String>,
    /// Remaining delegation depth. Zero means this grant cannot be delegated.
    pub delegation_depth: u8,
    pub created_at_ms: u64,
    pub revoked_at_ms: Option<u64>,
}

impl CapabilityGrant {
    pub fn validate(&self) -> VResult<()> {
        if self.grant_id.trim().is_empty() || self.rights.is_empty() {
            return Err(VNetworkError::Validation(
                "capability grant id and at least one right are required".to_string(),
            ));
        }
        self.issuer.validate()?;
        self.subject.validate()?;
        self.scope.validate()?;
        self.constraints.validate()?;
        if self.issuer == self.subject {
            return Err(VNetworkError::Authorization(
                "a principal cannot issue a capability grant to itself".to_string(),
            ));
        }
        if self.delegation_depth > 8 {
            return Err(VNetworkError::Validation(
                "capability delegation depth cannot exceed 8".to_string(),
            ));
        }
        if self.parent_grant_id.is_some() && self.delegation_depth == 0 {
            return Err(VNetworkError::Validation(
                "delegated capability must record a positive parent delegation depth".to_string(),
            ));
        }
        if self
            .parent_grant_id
            .as_deref()
            .is_some_and(|parent| parent.trim().is_empty())
        {
            return Err(VNetworkError::Validation(
                "parent_grant_id cannot be empty when supplied".to_string(),
            ));
        }
        if self
            .revoked_at_ms
            .is_some_and(|revoked| revoked < self.created_at_ms)
        {
            return Err(VNetworkError::Validation(
                "capability revoked_at_ms cannot precede created_at_ms".to_string(),
            ));
        }
        Ok(())
    }

    pub fn is_active_at(&self, now_ms: u64) -> bool {
        self.revoked_at_ms.is_none_or(|revoked| now_ms < revoked)
            && self
                .constraints
                .not_before_ms
                .is_none_or(|start| now_ms >= start)
            && self
                .constraints
                .expires_at_ms
                .is_none_or(|end| now_ms < end)
    }

    pub fn permits(
        &self,
        subject: &PrincipalRef,
        scope: &ResourceScope,
        right: Web4Right,
        operation: &str,
        amount: Option<u128>,
        now_ms: u64,
    ) -> bool {
        self.subject == *subject
            && self.scope == *scope
            && self.rights.contains(&right)
            && self.revoked_at_ms.is_none_or(|revoked| now_ms < revoked)
            && !(right == Web4Right::Act
                && self.constraints.max_amount_per_operation.is_some()
                && amount.is_none())
            && self.constraints.permits(operation, amount, now_ms)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AssignmentStatus {
    Active,
    Suspended,
    Revoked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentAssignment {
    pub assignment_id: String,
    pub entity_id: String,
    pub agent_id: String,
    pub grantor: PrincipalRef,
    pub capability_grant_ids: BTreeSet<String>,
    pub status: AssignmentStatus,
    pub created_at_ms: u64,
    pub expires_at_ms: Option<u64>,
    pub revoked_at_ms: Option<u64>,
    pub version: u64,
}

impl AgentAssignment {
    pub fn validate(&self) -> VResult<()> {
        if self.assignment_id.trim().is_empty()
            || self.entity_id.trim().is_empty()
            || self.agent_id.trim().is_empty()
            || self.version == 0
        {
            return Err(VNetworkError::Validation(
                "assignment, entity, agent ids and positive version are required".to_string(),
            ));
        }
        self.grantor.validate()?;
        if self
            .expires_at_ms
            .is_some_and(|end| end <= self.created_at_ms)
        {
            return Err(VNetworkError::Validation(
                "assignment expires_at_ms must be after created_at_ms".to_string(),
            ));
        }
        if self
            .revoked_at_ms
            .is_some_and(|revoked| revoked < self.created_at_ms)
        {
            return Err(VNetworkError::Validation(
                "assignment revoked_at_ms cannot precede created_at_ms".to_string(),
            ));
        }
        if self.status == AssignmentStatus::Revoked && self.revoked_at_ms.is_none() {
            return Err(VNetworkError::Validation(
                "revoked assignment requires revoked_at_ms".to_string(),
            ));
        }
        Ok(())
    }

    pub fn is_active_at(&self, now_ms: u64) -> bool {
        self.status == AssignmentStatus::Active
            && self.expires_at_ms.is_none_or(|end| now_ms < end)
            && self.revoked_at_ms.is_none_or(|revoked| now_ms < revoked)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonIdentity {
    pub person_id: String,
    pub participant_id: String,
    pub public_key_hex: String,
    pub display_name: String,
    pub personal_entity_id: String,
    pub personal_agent_id: String,
    pub created_at_ms: u64,
    pub version: u64,
}

impl PersonIdentity {
    pub fn validate(&self) -> VResult<()> {
        if self.person_id.trim().is_empty()
            || self.participant_id.trim().is_empty()
            || self.personal_entity_id.trim().is_empty()
            || self.personal_agent_id.trim().is_empty()
            || self.version == 0
        {
            return Err(VNetworkError::Validation(
                "person identity references and positive version are required".to_string(),
            ));
        }
        validate_public_key_hex(&self.public_key_hex)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonalWeb4Bootstrap {
    pub person: PersonIdentity,
    pub entity: EntityRecord,
    pub agent: AgentIdentity,
    pub assignment: AgentAssignment,
}

impl PersonalWeb4Bootstrap {
    pub fn validate(&self) -> VResult<()> {
        self.person.validate()?;
        self.entity.validate()?;
        self.agent.validate()?;
        self.assignment.validate()?;
        let expected_person =
            PrincipalRef::new(PrincipalKind::Person, self.person.person_id.clone());
        if self.entity.entity_id != self.person.personal_entity_id
            || self.entity.owner != expected_person
            || self.entity.controller != expected_person
            || self.agent.agent_id != self.person.personal_agent_id
            || self.agent.controller != expected_person
            || self.assignment.entity_id != self.entity.entity_id
            || self.assignment.agent_id != self.agent.agent_id
            || self.assignment.grantor != expected_person
        {
            return Err(VNetworkError::Validation(
                "personal Web4 bootstrap records contain inconsistent principal references"
                    .to_string(),
            ));
        }
        if self.agent.status == AgentStatus::PendingKey
            && !self.assignment.capability_grant_ids.is_empty()
        {
            return Err(VNetworkError::Authorization(
                "pending-key personal agent cannot receive capability grants".to_string(),
            ));
        }
        Ok(())
    }

    pub fn for_participant(participant: &ParticipantRecord) -> VResult<Self> {
        let person_id = derive_person_id(&participant.participant_id);
        let personal_entity_id = derive_personal_entity_id(&person_id);
        let personal_agent_id = derive_personal_agent_id(&person_id);

        let person_ref = PrincipalRef::new(PrincipalKind::Person, person_id.clone());
        let person = PersonIdentity {
            person_id: person_id.clone(),
            participant_id: participant.participant_id.clone(),
            public_key_hex: participant.public_key_hex.clone(),
            display_name: participant.display_name.clone(),
            personal_entity_id: personal_entity_id.clone(),
            personal_agent_id: personal_agent_id.clone(),
            created_at_ms: participant.joined_at_ms,
            version: 1,
        };

        let entity = EntityRecord {
            entity_id: personal_entity_id.clone(),
            entity_type: EntityType::Personal,
            name: format!("{}'s Personal Space", participant.display_name),
            creator: person_ref.clone(),
            owner: person_ref.clone(),
            controller: person_ref.clone(),
            parent_entity_id: None,
            status: EntityStatus::Active,
            metadata: BTreeMap::new(),
            created_at_ms: participant.joined_at_ms,
            updated_at_ms: participant.joined_at_ms,
            version: 1,
        };

        let agent = AgentIdentity {
            agent_id: personal_agent_id.clone(),
            controller: person_ref.clone(),
            public_key_hex: None,
            status: AgentStatus::PendingKey,
            key_version: 1,
            key_rotation_history: Vec::new(),
            created_at_ms: participant.joined_at_ms,
            activated_at_ms: None,
            revoked_at_ms: None,
            metadata: BTreeMap::from([("purpose".to_string(), "personal-agent".to_string())]),
        };

        let assignment = AgentAssignment {
            assignment_id: derive_agent_assignment_id(
                &personal_entity_id,
                &personal_agent_id,
                "personal-bootstrap",
            ),
            entity_id: personal_entity_id,
            agent_id: personal_agent_id,
            grantor: person_ref,
            capability_grant_ids: BTreeSet::new(),
            status: AssignmentStatus::Active,
            created_at_ms: participant.joined_at_ms,
            expires_at_ms: None,
            revoked_at_ms: None,
            version: 1,
        };

        let bootstrap = Self {
            person,
            entity,
            agent,
            assignment,
        };
        bootstrap.validate()?;
        Ok(bootstrap)
    }
}

/// Evaluate grants for one exact resource. Explicit DENY grants always override
/// matching ALLOW grants, independent of map iteration or insertion order.
pub fn authorize_capability(
    grants: &BTreeMap<String, CapabilityGrant>,
    subject: &PrincipalRef,
    scope: &ResourceScope,
    right: Web4Right,
    operation: &str,
    amount: Option<u128>,
    now_ms: u64,
) -> bool {
    let mut allowed = false;
    for grant in grants.values() {
        if grant.permits(subject, scope, right, operation, amount, now_ms) {
            match grant.effect {
                CapabilityEffect::Deny => return false,
                CapabilityEffect::Allow => allowed = true,
            }
        }
    }
    allowed
}

/// A child grant cannot exceed its active parent's scope, rights, expiry,
/// per-operation amount limit or remaining delegation depth.
pub fn validate_capability_delegation(
    parent: &CapabilityGrant,
    child: &CapabilityGrant,
    now_ms: u64,
) -> VResult<()> {
    parent.validate()?;
    child.validate()?;
    if parent.effect != CapabilityEffect::Allow
        || child.effect != CapabilityEffect::Allow
        || child.created_at_ms > now_ms
        || child.grant_id == parent.grant_id
        || !parent.constraints.allow_delegation
        || parent.delegation_depth == 0
        || parent
            .revoked_at_ms
            .is_some_and(|revoked| now_ms >= revoked)
        || parent
            .constraints
            .not_before_ms
            .is_some_and(|start| now_ms < start)
        || parent
            .constraints
            .expires_at_ms
            .is_some_and(|end| now_ms >= end)
    {
        return Err(VNetworkError::Authorization(
            "parent capability is inactive or cannot be delegated".to_string(),
        ));
    }
    if child.parent_grant_id.as_deref() != Some(parent.grant_id.as_str())
        || child.issuer != parent.subject
        || child.scope != parent.scope
        || !child.rights.is_subset(&parent.rights)
        || child.delegation_depth >= parent.delegation_depth
    {
        return Err(VNetworkError::Authorization(
            "child capability exceeds or is detached from its parent grant".to_string(),
        ));
    }
    if let Some(parent_start) = parent.constraints.not_before_ms {
        if child
            .constraints
            .not_before_ms
            .is_none_or(|child_start| child_start < parent_start)
        {
            return Err(VNetworkError::Authorization(
                "child capability cannot activate before its parent".to_string(),
            ));
        }
    }
    if let (Some(parent_end), Some(child_end)) = (
        parent.constraints.expires_at_ms,
        child.constraints.expires_at_ms,
    ) {
        if child_end > parent_end {
            return Err(VNetworkError::Authorization(
                "child capability cannot outlive its parent".to_string(),
            ));
        }
    }
    if parent.constraints.expires_at_ms.is_some() && child.constraints.expires_at_ms.is_none() {
        return Err(VNetworkError::Authorization(
            "child capability must retain its parent's expiry bound".to_string(),
        ));
    }
    if let (Some(parent_limit), Some(child_limit)) = (
        parent.constraints.max_amount_per_operation,
        child.constraints.max_amount_per_operation,
    ) {
        if child_limit > parent_limit {
            return Err(VNetworkError::Authorization(
                "child capability amount limit exceeds its parent".to_string(),
            ));
        }
    }
    if parent.constraints.max_amount_per_operation.is_some()
        && child.constraints.max_amount_per_operation.is_none()
    {
        return Err(VNetworkError::Authorization(
            "child capability cannot remove its parent's amount limit".to_string(),
        ));
    }
    if !parent.constraints.allowed_operations.is_empty()
        && (child.constraints.allowed_operations.is_empty()
            || !child
                .constraints
                .allowed_operations
                .is_subset(&parent.constraints.allowed_operations))
    {
        return Err(VNetworkError::Authorization(
            "child capability operations exceed its parent's operation scope".to_string(),
        ));
    }
    Ok(())
}

pub fn derive_person_id(participant_id: &str) -> String {
    derive_prefixed_id("per", "vnetwork/person-id/v1", participant_id.as_bytes())
}

pub fn derive_personal_entity_id(person_id: &str) -> String {
    derive_prefixed_id(
        "ent",
        "vnetwork/personal-entity-id/v1",
        person_id.as_bytes(),
    )
}

pub fn derive_personal_agent_id(person_id: &str) -> String {
    derive_prefixed_id("agt", "vnetwork/personal-agent-id/v1", person_id.as_bytes())
}

pub fn derive_entity_id(owner: &PrincipalRef, request_id: &str) -> String {
    derive_prefixed_id(
        "ent",
        "vnetwork/entity-id/v1",
        format!(
            "{}:{}:{}",
            principal_kind_name(owner.kind),
            owner.id,
            request_id
        )
        .as_bytes(),
    )
}

pub fn derive_agent_id(controller: &PrincipalRef, request_id: &str) -> String {
    derive_prefixed_id(
        "agt",
        "vnetwork/agent-id/v1",
        format!(
            "{}:{}:{}",
            principal_kind_name(controller.kind),
            controller.id,
            request_id
        )
        .as_bytes(),
    )
}

pub fn derive_agent_assignment_id(entity_id: &str, agent_id: &str, request_id: &str) -> String {
    derive_prefixed_id(
        "asg",
        "vnetwork/agent-assignment-id/v1",
        format!("{entity_id}:{agent_id}:{request_id}").as_bytes(),
    )
}

pub fn derive_capability_grant_id(issuer: &PrincipalRef, request_id: &str) -> String {
    derive_prefixed_id(
        "cap",
        "vnetwork/capability-grant-id/v1",
        format!(
            "{}:{}:{}",
            principal_kind_name(issuer.kind),
            issuer.id,
            request_id
        )
        .as_bytes(),
    )
}

fn principal_kind_name(kind: PrincipalKind) -> &'static str {
    match kind {
        PrincipalKind::Person => "PERSON",
        PrincipalKind::Entity => "ENTITY",
        PrincipalKind::Agent => "AGENT",
    }
}

fn validate_public_key_hex(value: &str) -> VResult<()> {
    canonical_ed25519_pubkey_bytes(value).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person_ref(id: &str) -> PrincipalRef {
        PrincipalRef::new(PrincipalKind::Person, id)
    }

    fn base_grant(
        grant_id: &str,
        issuer: PrincipalRef,
        subject: PrincipalRef,
        effect: CapabilityEffect,
    ) -> CapabilityGrant {
        CapabilityGrant {
            grant_id: grant_id.to_string(),
            issuer,
            subject,
            scope: ResourceScope::exact("ENTITY", "ent_resource"),
            rights: BTreeSet::from([Web4Right::Read]),
            effect,
            constraints: CapabilityConstraints::default(),
            parent_grant_id: None,
            delegation_depth: 0,
            created_at_ms: 10,
            revoked_at_ms: None,
        }
    }

    #[test]
    fn personal_ids_are_stable_and_domain_separated() {
        let person = derive_person_id("prt_example");
        assert_eq!(person, derive_person_id("prt_example"));
        assert_ne!(person, derive_personal_entity_id("prt_example"));
        assert_ne!(
            derive_personal_entity_id(&person),
            derive_personal_agent_id(&person)
        );
    }

    #[test]
    fn explicit_deny_overrides_allow() {
        let subject = person_ref("per_subject");
        let scope = ResourceScope::exact("ENTITY", "ent_resource");
        let mut grants = BTreeMap::new();
        let allow = base_grant(
            "cap_allow",
            person_ref("per_issuer"),
            subject.clone(),
            CapabilityEffect::Allow,
        );
        let deny = base_grant(
            "cap_deny",
            person_ref("per_controller"),
            subject.clone(),
            CapabilityEffect::Deny,
        );
        grants.insert(allow.grant_id.clone(), allow);
        grants.insert(deny.grant_id.clone(), deny);

        assert!(!authorize_capability(
            &grants,
            &subject,
            &scope,
            Web4Right::Read,
            "inspect",
            None,
            20
        ));
    }

    #[test]
    fn rights_are_not_implied_by_each_other() {
        let subject = person_ref("per_subject");
        let scope = ResourceScope::exact("ENTITY", "ent_resource");
        let mut grants = BTreeMap::new();
        let grant = base_grant(
            "cap_read",
            person_ref("per_issuer"),
            subject.clone(),
            CapabilityEffect::Allow,
        );
        grants.insert(grant.grant_id.clone(), grant);

        assert!(authorize_capability(
            &grants,
            &subject,
            &scope,
            Web4Right::Read,
            "inspect",
            None,
            20
        ));
        for right in [Web4Right::Write, Web4Right::Own, Web4Right::Act] {
            assert!(!authorize_capability(
                &grants, &subject, &scope, right, "inspect", None, 20
            ));
        }
    }

    #[test]
    fn capability_expiry_and_amount_limits_are_enforced() {
        let subject = person_ref("per_subject");
        let scope = ResourceScope::exact("ENTITY", "ent_resource");
        let mut grants = BTreeMap::new();
        let mut grant = base_grant(
            "cap_limited",
            person_ref("per_issuer"),
            subject.clone(),
            CapabilityEffect::Allow,
        );
        grant.constraints.expires_at_ms = Some(30);
        grant.constraints.max_amount_per_operation = Some(100);
        grants.insert(grant.grant_id.clone(), grant);

        assert!(authorize_capability(
            &grants,
            &subject,
            &scope,
            Web4Right::Read,
            "inspect",
            Some(100),
            29
        ));
        assert!(!authorize_capability(
            &grants,
            &subject,
            &scope,
            Web4Right::Read,
            "inspect",
            Some(101),
            29
        ));
        assert!(!authorize_capability(
            &grants,
            &subject,
            &scope,
            Web4Right::Read,
            "inspect",
            Some(1),
            30
        ));
    }

    #[test]
    fn active_agent_requires_a_valid_independent_public_key() {
        let active = AgentIdentity {
            agent_id: "agt_test".to_string(),
            controller: person_ref("per_test"),
            public_key_hex: None,
            status: AgentStatus::Active,
            key_version: 1,
            key_rotation_history: Vec::new(),
            created_at_ms: 1,
            activated_at_ms: Some(2),
            revoked_at_ms: None,
            metadata: BTreeMap::new(),
        };
        assert!(active.validate().is_err());
    }
}
