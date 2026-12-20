import type {
  CanonicalEventDto,
  CertificateSupportDto,
  ConnectedPeerDto,
  ConsensusRoundDto,
  ConsensusSummaryDto,
  ContractDto,
  DrainPolicyDto,
  DrainRewardDto,
  EquivocationEvidenceDto,
  GhostAssessmentDto,
  GhostEntitiesDto,
  HierarchyCommitmentsDto,
  LoanDto,
  LocalNodePeerDto,
  NodeDto,
  NodeStatusDto,
  ParticipantDto,
  ParticipantScopeDto,
  ProgramDto,
  RegionDto,
  SnapshotDto,
  SpaceDto,
  TokenBalanceDto,
  TokenDto,
  SignerNodeDto,
  VectorRecordDto,
  VectorStateDto,
  VerificationStatus,
  WalletDto,
  WalletKeyBindingDto,
  WalletReceivePolicyDto,
} from "@/lib/types";

export interface WorkbenchInitialProps {
  initialStatus: NodeStatusDto;
  initialSpaces: SpaceDto[];
  initialRegions: RegionDto[];
  initialWallets: WalletDto[];
  initialTokens: TokenDto[];
  initialVectors: VectorStateDto[];
  initialRewards: DrainRewardDto[];
  initialSigners: SignerNodeDto[];
  initialParticipants: ParticipantDto[];
  initialNodes: NodeDto[];
  initialPeers?: ConnectedPeerDto[];
  localNodePeer?: LocalNodePeerDto | null;
  consensusSummary?: ConsensusSummaryDto | null;
  equivocations?: EquivocationEvidenceDto[];
  initialContracts: ContractDto[];
  initialLoans: LoanDto[];
  initialPrograms: ProgramDto[];
  ghostEntities: GhostEntitiesDto | null;
  ghostAssessment: GhostAssessmentDto | null;
  hierarchyCommitments: HierarchyCommitmentsDto | null;
  initialRounds: ConsensusRoundDto[];
  initialEvents: CanonicalEventDto[];
  initialRecords: VectorRecordDto[];
  initialSnapshots: SnapshotDto[];
  drainPolicy?: DrainPolicyDto | null;
  coreEventHash: string;
}

export function disconnectedStatusDto(endpoint: string): NodeStatusDto {
  return {
    kernel_version: "unknown",
    protocol_version: "unknown",
    network_name: `unreachable (${endpoint})`,
    network_mode: "disconnected",
    node_id: "offline",
    node_pubkey: "",
    storage_engine: "unknown",
    db_path: endpoint,
    db_integrity_ok: false,
    wal_consistency_ok: false,
    equivocation_store_ok: false,
    equivocation_count: 0,
    verification_status: "UNAVAILABLE",
    replay_status: "UNAVAILABLE",
    key_storage_mode: "unknown",
    vector_count: 0,
    record_count: 0,
    event_count: 0,
    region_count: 0,
    wallet_count: 0,
    token_count: 0,
    signer_count: 0,
    certificate_count: 0,
    finalized_event_count: 0,
    total_drain_rewards_count: 0,
    state_root: {
      root_hash: "0".repeat(64),
      event_count: 0,
      logical_clock: 0,
    },
    replay_hash: "0".repeat(64),
    replay_verified: false,
  };
}

function parseReceivePolicy(raw: unknown): WalletReceivePolicyDto | undefined {
  if (!raw || typeof raw !== "object") return undefined;
  const r = raw as Record<string, unknown>;
  const mode = String(r.mode ?? "").toUpperCase();
  if (mode === "FROZEN" || mode === "RESTRICTED" || mode === "OPEN") {
    return {
      mode,
      allowed_senders: Array.isArray(r.allowed_senders)
        ? r.allowed_senders.map((s) => String(s))
        : undefined,
    };
  }
  return undefined;
}

export function parseVerificationStatus(raw: unknown): VerificationStatus | null {
  const upper = typeof raw === "string" ? raw.trim().toUpperCase() : "";
  if (
    upper === "VERIFIED" ||
    upper === "UNVERIFIED" ||
    upper === "INVALID" ||
    upper === "UNAVAILABLE"
  ) {
    return upper;
  }
  return null;
}

function parseOptionalNumber(value: unknown): number | null {
  if (value === null || value === undefined || value === "") return null;
  const n = Number(value);
  return Number.isFinite(n) ? n : null;
}

function parseOptionalString(value: unknown): string | null {
  if (typeof value !== "string") return null;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : null;
}

function parseBigIntSafe(value: unknown): bigint | null {
  try {
    if (typeof value === "bigint") return value;
    if (typeof value === "number" && Number.isInteger(value) && value >= 0) {
      return BigInt(value);
    }
    if (typeof value === "string" && /^\d+$/.test(value.trim())) {
      return BigInt(value.trim());
    }
    return null;
  } catch {
    return null;
  }
}

export function mapNetworkSnapshotToWorkbenchProps(snapshot: {
  reachable: boolean;
  endpoint: string;
  data: Record<string, unknown> | null;
}): WorkbenchInitialProps {
  if (!snapshot.reachable || !snapshot.data) {
    return {
      initialStatus: disconnectedStatusDto(snapshot.endpoint),
      initialSpaces: [],
      initialRegions: [],
      initialWallets: [],
      initialTokens: [],
      initialVectors: [],
      initialRewards: [],
      initialSigners: [],
      initialParticipants: [],
      initialNodes: [],
      initialPeers: [],
      localNodePeer: null,
      consensusSummary: null,
      equivocations: [],
      initialContracts: [],
      initialLoans: [],
      initialPrograms: [],
      ghostEntities: null,
      ghostAssessment: null,
      hierarchyCommitments: null,
      initialRounds: [],
      initialEvents: [],
      initialRecords: [],
      initialSnapshots: [],
      drainPolicy: null,
      coreEventHash: "",
    };
  }

  const d = snapshot.data;
  const rawStatus = (d.status ?? {}) as Record<string, unknown>;
  const rawHealth = (d.health ?? {}) as Record<string, unknown>;
  const rawInfo = (d.network_info ?? {}) as Record<string, unknown>;
  const rawProofs = (d.proofs ?? null) as Record<string, unknown> | null;
  const rawReplay = (d.replay ?? null) as Record<string, unknown> | null;
  const rawPeersObj = (d.peers ?? {}) as Record<string, unknown>;
  const rawSupplyBreakdowns = (d.supply_breakdowns ?? {}) as Record<
    string,
    Record<string, unknown>
  >;
  const rawEquivocations = Array.isArray(d.equivocations)
    ? (d.equivocations as Array<Record<string, unknown>>)
    : [];
  const rawDrainPolicy = (d.drain_policy as DrainPolicyDto | null | undefined) ?? null;

  const rawSpaces = Array.isArray(d.spaces) ? (d.spaces as Array<Record<string, unknown>>) : [];
  const rawRegions = Array.isArray(d.regions) ? (d.regions as Array<Record<string, unknown>>) : [];
  const rawWallets = Array.isArray(d.wallets) ? (d.wallets as Array<Record<string, unknown>>) : [];
  const rawTokens = Array.isArray(d.tokens) ? (d.tokens as Array<Record<string, unknown>>) : [];
  const rawBalances = Array.isArray(d.balances) ? (d.balances as Array<Record<string, unknown>>) : null;
  const rawEvents = Array.isArray(d.events) ? (d.events as Array<Record<string, unknown>>) : [];
  const rawCerts = Array.isArray(d.certificates) ? (d.certificates as Array<Record<string, unknown>>) : [];
  const rawParticipants = Array.isArray(d.participants) ? (d.participants as Array<Record<string, unknown>>) : [];
  const rawNodes = Array.isArray(d.nodes) ? (d.nodes as Array<Record<string, unknown>>) : [];
  const rawConnectedP2pPeers = Array.isArray(rawPeersObj.connected_p2p_peers)
    ? (rawPeersObj.connected_p2p_peers as Array<Record<string, unknown>>)
    : [];
  const rawContracts = Array.isArray(d.contracts) ? (d.contracts as Array<Record<string, unknown>>) : [];
  const rawLoans = Array.isArray(d.loans) ? (d.loans as Array<Record<string, unknown>>) : [];
  const rawPrograms = Array.isArray(d.programs) ? (d.programs as Array<Record<string, unknown>>) : [];
  const rawConsensus = (d.consensus ?? {}) as Record<string, unknown>;
  const rawSigners = Array.isArray(rawConsensus.signers)
    ? (rawConsensus.signers as Array<Record<string, unknown>>)
    : [];

  const kernelVersion =
    parseOptionalString(d.kernel_version) ??
    parseOptionalString(rawHealth.kernel_version) ??
    parseOptionalString(rawStatus.kernel_version) ??
    parseOptionalString(rawInfo.kernel_version) ??
    "unknown";

  const protocolVersion =
    parseOptionalString(d.protocol_version) ??
    parseOptionalString(rawProofs?.protocol_version) ??
    parseOptionalString(rawHealth.protocol_version) ??
    parseOptionalString(rawStatus.protocol_version) ??
    parseOptionalString(rawInfo.protocol_version) ??
    "unknown";

  const stateRoot = String(d.state_root ?? rawStatus.state_root ?? "");
  const replayHash = String(d.replay_hash ?? rawStatus.replay_hash ?? "");
  const eventHistoryRoot =
    parseOptionalString(d.event_history_root) ??
    parseOptionalString(rawStatus.event_history_root) ??
    parseOptionalString(rawProofs?.event_history_root);
  const eventCount = Number(rawStatus.committed_events ?? rawEvents.length ?? 0);
  const logicalClock = Number(rawStatus.logical_clock ?? 0);

  const storageEngine =
    parseOptionalString(d.storage_engine) ??
    parseOptionalString(rawStatus.storage_engine) ??
    "unknown";

  const storageOk =
    typeof rawHealth.storage_ok === "boolean"
      ? rawHealth.storage_ok
      : typeof rawStatus.storage_ok === "boolean"
        ? rawStatus.storage_ok
        : false;
  const walConsistencyOk =
    typeof rawHealth.wal_consistency_ok === "boolean"
      ? rawHealth.wal_consistency_ok
      : typeof rawStatus.wal_consistency_ok === "boolean"
        ? rawStatus.wal_consistency_ok
        : false;
  const equivocationStoreOk =
    typeof rawHealth.equivocation_store_ok === "boolean"
      ? rawHealth.equivocation_store_ok
      : typeof rawStatus.equivocation_store_ok === "boolean"
        ? rawStatus.equivocation_store_ok
        : false;
  const equivocationCount =
    typeof rawHealth.equivocation_count === "number"
      ? rawHealth.equivocation_count
      : typeof rawConsensus.equivocation_count === "number"
        ? rawConsensus.equivocation_count
        : rawEquivocations.length;

  const dbIntegrityOk = storageOk && walConsistencyOk && equivocationStoreOk;

  const rawCertVerifications = Array.isArray(rawProofs?.certificate_verifications)
    ? (rawProofs!.certificate_verifications as Array<Record<string, unknown>>)
    : null;
  const certStatusById = new Map<string, VerificationStatus>();
  const certReasonById = new Map<string, string | null>();
  const verifiedCertForEventHash = new Map<string, string>();
  const verifiedCertForEventId = new Map<string, string>();
  let anyInvalidCert = false;
  let anyUnverifiedCert = rawCerts.length > 0 && rawCertVerifications === null;

  if (rawCertVerifications) {
    for (const cv of rawCertVerifications) {
      const cid = String(cv.certificate_id ?? "");
      const st = parseVerificationStatus(cv.verification_status) ?? "UNVERIFIED";
      if (cid) {
        certStatusById.set(cid, st);
        certReasonById.set(cid, parseOptionalString(cv.verification_reason));
      }
      if (st === "INVALID") {
        anyInvalidCert = true;
      } else if (st === "VERIFIED") {
        if (Array.isArray(cv.event_hashes)) {
          for (const h of cv.event_hashes) {
            if (typeof h === "string" && h) verifiedCertForEventHash.set(h, cid);
          }
        }
        if (Array.isArray(cv.ordered_event_ids)) {
          for (const eid of cv.ordered_event_ids) {
            if (typeof eid === "string" && eid) verifiedCertForEventId.set(eid, cid);
          }
        }
      } else {
        anyUnverifiedCert = true;
      }
    }
    for (const cert of rawCerts) {
      const cid = String(cert.certificate_id ?? "");
      if (!cid || !certStatusById.has(cid)) {
        anyUnverifiedCert = true;
      }
    }
  }

  const proofsChainValid = rawProofs ? rawProofs.chain_valid === true : null;
  const proofsNetworkMismatch =
    rawProofs?.network_id != null &&
    rawStatus.network_id != null &&
    String(rawProofs.network_id) !== String(rawStatus.network_id);
  const proofsProtocolMismatch =
    rawProofs?.protocol_version != null &&
    protocolVersion !== "unknown" &&
    String(rawProofs.protocol_version) !== protocolVersion;

  let replayVerified = false;
  let replayStatus: VerificationStatus = "UNVERIFIED";
  if (rawReplay && typeof rawReplay.valid === "boolean") {
    const stateMatch =
      Boolean(rawReplay.replayed_state_root) &&
      rawReplay.replayed_state_root === rawReplay.live_state_root &&
      (!stateRoot || rawReplay.live_state_root === stateRoot) &&
      Boolean(rawReplay.replayed_replay_hash) &&
      rawReplay.replayed_replay_hash === rawReplay.live_replay_hash;
    const replayValidFlag = rawReplay.valid === true;
    if (!replayValidFlag || !stateMatch || proofsChainValid === false || proofsNetworkMismatch || proofsProtocolMismatch) {
      replayStatus = "INVALID";
      replayVerified = false;
    } else if (proofsChainValid === true) {
      replayStatus = "VERIFIED";
      replayVerified = true;
    } else {
      replayStatus = "UNVERIFIED";
      replayVerified = false;
    }
  } else if (proofsChainValid === false || d.replay_error != null) {
    replayStatus = "INVALID";
  } else {
    replayStatus = "UNVERIFIED";
  }

  const initialEvents: CanonicalEventDto[] = rawEvents.map((e) => {
    const eventHash = String(e.event_hash ?? "");
    const eventId = String(e.event_id ?? "");
    const payloadObj =
      e.payload && typeof e.payload === "object" ? (e.payload as Record<string, unknown>) : null;
    const entityKind = parseOptionalString(e.entity_kind);
    const entityId = String(e.entity_id ?? "");
    const resolvedRegionId =
      parseOptionalString(e.region_id) ??
      parseOptionalString(payloadObj?.region_id) ??
      (entityKind === "region" ? entityId : "");
    const coveringVerifiedCert =
      verifiedCertForEventHash.get(eventHash) ?? verifiedCertForEventId.get(eventId) ?? null;
    const eventVerified = proofsChainValid === true && coveringVerifiedCert !== null;
    const evStatus: VerificationStatus =
      proofsChainValid === false || anyInvalidCert
        ? "INVALID"
        : eventVerified
          ? "VERIFIED"
          : "UNVERIFIED";
    return {
      sequence: parseOptionalNumber(e.sequence) ?? undefined,
      event_id: eventId,
      parent_hashes: Array.isArray(e.parent_hashes) ? (e.parent_hashes as string[]) : [],
      entity_kind: entityKind ?? undefined,
      region_id: resolvedRegionId,
      entity_id: entityId,
      operation: { type: String(e.operation ?? e.operation_name ?? "EVENT") },
      vector_before: { components: [], owner_public_key: "", type_tag: "vector3", metadata: {} },
      vector_after: { components: [], owner_public_key: "", type_tag: "vector3", metadata: {} },
      auth_ratio:
        parseOptionalNumber(e.auth_ratio) ??
        parseOptionalNumber(payloadObj?.auth_ratio) ??
        null,
      certified: eventVerified,
      verification_status: evStatus,
      actor_public_key: String(e.actor_pubkey ?? ""),
      logical_clock: Number(e.logical_clock ?? 0),
      timestamp: Number(e.timestamp_ms ?? 0),
      before_hash: parseOptionalString(e.before_hash) ?? undefined,
      after_hash: parseOptionalString(e.after_hash) ?? undefined,
      payload_hash: String(e.payload_hash ?? e.after_state_hash ?? ""),
      event_hash: eventHash,
      signature:
        parseOptionalString(e.signature) ?? parseOptionalString(payloadObj?.signature) ?? null,
      payload: payloadObj,
    };
  });

  const initialSpaces: SpaceDto[] = rawSpaces.map((s) => ({
    space_id: String(s.space_id ?? ""),
    name: String(s.name ?? ""),
    visibility: String(s.visibility ?? "PUBLIC").toLowerCase() === "private" ? "private" : "public",
    ghost: s.ghost === true,
    owner_pubkey: String(s.owner_pubkey ?? ""),
    created_at_ms: Number(s.created_at_ms ?? 0),
    version: Number(s.version ?? 1),
    metadata:
      s.metadata && typeof s.metadata === "object"
        ? (s.metadata as Record<string, string>)
        : {},
  }));

  const initialRegions: RegionDto[] = rawRegions.map((r) => {
    const regionId = String(r.region_id ?? "");
    const matchingCreateEvent = rawEvents.find((e) => {
      const eid = String(e.entity_id ?? "");
      const op = String(e.operation ?? e.operation_name ?? "").toUpperCase();
      return (
        eid === regionId &&
        (op === "REGION_CREATE" || op === "GHOST_REGION_CREATE" || String(e.entity_kind ?? "") === "region")
      );
    });
    const matchedHash = matchingCreateEvent ? parseOptionalString(matchingCreateEvent.event_hash) : null;
    const matchedId = matchingCreateEvent ? parseOptionalString(matchingCreateEvent.event_id) : null;
    const creationProofCertId =
      (matchedHash && verifiedCertForEventHash.get(matchedHash)) ??
      (matchedId && verifiedCertForEventId.get(matchedId)) ??
      null;
    return {
      region_id: regionId,
      space_id: parseOptionalString(r.space_id),
      region_root: String(r.space_id ?? ""),
      region_name: String(r.name ?? ""),
      normalized_name: String(r.name ?? "").toLowerCase(),
      region_prefix: (r.prefix as string | null) ?? null,
      suggested_title: (r.title as string | null) ?? null,
      visibility: String(r.visibility ?? "PUBLIC").toLowerCase() === "private" ? "private" : "public",
      section: parseOptionalNumber(r.section),
      ghost: r.ghost === true,
      auth_ratio_bps: parseOptionalNumber(r.auth_ratio_bps),
      creator_public_key: String(r.creator_pubkey ?? ""),
      trigger_event_hash: matchedHash,
      creation_proof_hash: creationProofCertId,
      access_key_hash: null,
      created_at_ms: Number(r.created_at_ms ?? 0),
      updated_at_ms: Number(r.created_at_ms ?? 0),
      version: Number(r.version ?? 1),
      metadata: { space_id: String(r.space_id ?? "") },
    };
  });

  const initialWallets: WalletDto[] = rawWallets.map((w) => {
    const wid = String(w.wallet_id ?? "");
    const wBals = (rawBalances ?? [])
      .filter((b) => String(b.wallet_id ?? "") === wid)
      .map((b) => {
        const vec = (b.vector as Record<string, unknown> | undefined) ?? undefined;
        return {
          token_id: String(b.token_id ?? ""),
          wallet_id: wid,
          owner_pubkey: String(w.owner_pubkey ?? ""),
          balance: String(vec?.token ?? "0"),
          vector: vec
            ? {
                token: String(vec.token ?? "0"),
                auth_ratio_au: parseOptionalNumber(vec.auth_ratio_au),
                energy: String(vec.energy ?? "0"),
              }
            : undefined,
          updated_at_ms: Number(b.updated_at_ms ?? 0),
          version: Number(b.version ?? 1),
        };
      });
    const firstVectorBalance = (rawBalances ?? []).find((b) => String(b.wallet_id ?? "") === wid);
    const derivedAuthRatio =
      parseOptionalNumber(w.auth_ratio) ??
      parseOptionalNumber((firstVectorBalance?.vector as Record<string, unknown> | undefined)?.auth_ratio_au) ??
      null;
    const rawAuthKeys = w.authorized_keys && typeof w.authorized_keys === "object"
      ? (w.authorized_keys as Record<string, Record<string, unknown>>)
      : {};
    const authorizedKeys: WalletKeyBindingDto[] = Object.entries(rawAuthKeys).map(([pk, binding]) => ({
      public_key_hex: String(binding.public_key_hex ?? pk),
      role: String(binding.role ?? "signer"),
      permissions: Array.isArray(binding.permissions)
        ? binding.permissions.map((p) => String(p))
        : [],
      allowed_token_ids: Array.isArray(binding.allowed_token_ids)
        ? binding.allowed_token_ids.map((t) => String(t))
        : [],
      max_amount_per_op:
        binding.max_amount_per_op != null ? String(binding.max_amount_per_op) : null,
      expires_at_ms: parseOptionalNumber(binding.expires_at_ms),
      revoked: binding.revoked === true,
      revoked_at_ms: parseOptionalNumber(binding.revoked_at_ms),
      added_by: String(binding.added_by ?? ""),
      added_at_ms: Number(binding.added_at_ms ?? 0),
    }));
    return {
      wallet_id: wid,
      public_key_hex: String(w.owner_pubkey ?? ""),
      label: String(w.name ?? wid),
      region_id: parseOptionalString(w.region_id),
      space_id: parseOptionalString(w.space_id),
      ghost: w.ghost === true,
      creator_wallet_id: null,
      receive_policy: parseReceivePolicy(w.receive_policy),
      authorized_keys: authorizedKeys,
      approval_threshold: parseOptionalNumber(w.approval_threshold) ?? 1,
      created_at_ms: Number(w.created_at_ms ?? 0),
      auth_ratio: derivedAuthRatio,
      balances: wBals,
      rewards: [],
    };
  });

  const walletIdSet = new Set(initialWallets.map((w) => w.wallet_id));
  let anyTokenInvalid = false;
  let anyTokenUnverified = false;

  const initialTokens: TokenDto[] = rawTokens.map((t) => {
    const tid = String(t.token_id ?? "");
    const tBals: TokenBalanceDto[] = (rawBalances ?? [])
      .filter((b) => String(b.token_id ?? "") === tid)
      .map((b) => {
        const vec = (b.vector as Record<string, unknown> | undefined) ?? undefined;
        return {
          token_id: tid,
          wallet_id: String(b.wallet_id ?? ""),
          owner_pubkey: "",
          balance: String(vec?.token ?? "0"),
          vector: vec
            ? {
                token: String(vec.token ?? "0"),
                auth_ratio_au: parseOptionalNumber(vec.auth_ratio_au),
                energy: String(vec.energy ?? "0"),
              }
            : undefined,
          updated_at_ms: Number(b.updated_at_ms ?? 0),
          version: Number(b.version ?? 1),
        };
      });

    const totalSupplyStr = String(t.total_supply ?? "0");
    const initVec = (t.initial_vector as Record<string, unknown> | undefined) ?? undefined;
    const initialTokenVal = initVec?.token;
    const mintedSupplyStr = String(t.minted_supply ?? initialTokenVal ?? totalSupplyStr);

    let walletSum = 0n;
    let escrowSum = 0n;
    let lockedCollateralSum = 0n;
    let reserveSum = 0n;
    let ghostCustodySum = 0n;
    let unknownSum = 0n;
    let balanceParseFailed = false;
    for (const b of tBals) {
      const parsed = parseBigIntSafe(b.balance);
      if (parsed === null) {
        balanceParseFailed = true;
        continue;
      }
      if (b.wallet_id.startsWith("escrow::loan_")) {
        lockedCollateralSum += parsed;
      } else if (b.wallet_id.startsWith("escrow::")) {
        escrowSum += parsed;
      } else if (b.wallet_id.startsWith("reserve::")) {
        reserveSum += parsed;
      } else if (b.wallet_id.startsWith("ghost_custody::")) {
        ghostCustodySum += parsed;
      } else if (walletIdSet.has(b.wallet_id)) {
        walletSum += parsed;
      } else {
        unknownSum += parsed;
      }
    }
    const localSumAll =
      walletSum + escrowSum + lockedCollateralSum + reserveSum + ghostCustodySum + unknownSum;
    const totalSupplyBig = parseBigIntSafe(totalSupplyStr);
    const maxSupplyBig = parseBigIntSafe(t.max_supply);
    const initialBig = parseBigIntSafe(initialTokenVal ?? mintedSupplyStr);
    const capOk =
      t.unlimited_supply === true ||
      (totalSupplyBig !== null && maxSupplyBig !== null && totalSupplyBig <= maxSupplyBig);

    const breakdown = rawSupplyBreakdowns[tid];
    let conserved = false;
    let conservationStatus: VerificationStatus = "UNVERIFIED";
    let verificationReason: string | null = null;
    let sumOfBalancesStr = localSumAll.toString();
    let walletBalancesStr = walletSum.toString();
    let escrowBalancesStr = escrowSum.toString();
    let lockedCollateralStr = lockedCollateralSum.toString();
    let reserveBalancesStr = reserveSum.toString();
    let ghostCustodyStr = ghostCustodySum.toString();
    let unknownBalancesStr = unknownSum.toString();
    let burnedSupplyStr: string | null = null;
    let drainedFeesStr: string | null = null;
    let rewardedFeesStr: string | null = null;

    if (breakdown) {
      sumOfBalancesStr = String(
        breakdown.circulating_and_escrow_total ?? localSumAll.toString(),
      );
      walletBalancesStr = String(breakdown.wallet_balances_total ?? walletSum.toString());
      escrowBalancesStr = String(breakdown.escrow_balances_total ?? escrowSum.toString());
      lockedCollateralStr = String(breakdown.locked_collateral_total ?? lockedCollateralSum.toString());
      reserveBalancesStr = String(breakdown.reserve_balances_total ?? reserveSum.toString());
      ghostCustodyStr = String(breakdown.ghost_custody_balances_total ?? ghostCustodySum.toString());
      unknownBalancesStr = String(breakdown.unknown_account_balances_total ?? unknownSum.toString());
      burnedSupplyStr =
        breakdown.burned_supply != null ? String(breakdown.burned_supply) : null;
      drainedFeesStr =
        breakdown.drained_fees_total != null ? String(breakdown.drained_fees_total) : null;
      rewardedFeesStr =
        breakdown.rewarded_fees_total != null ? String(breakdown.rewarded_fees_total) : null;
      verificationReason =
        typeof breakdown.verification_reason === "string" ? breakdown.verification_reason : null;

      const upstreamStatus = parseVerificationStatus(breakdown.verification_status);
      const upstreamSumBig = parseBigIntSafe(sumOfBalancesStr);
      const upstreamUnknownBig = parseBigIntSafe(unknownBalancesStr) ?? unknownSum;

      if (
        upstreamStatus === "INVALID" ||
        !capOk ||
        totalSupplyBig === null ||
        upstreamSumBig === null ||
        upstreamSumBig !== totalSupplyBig ||
        (rawBalances !== null && !balanceParseFailed && upstreamSumBig !== localSumAll)
      ) {
        conservationStatus = "INVALID";
        conserved = false;
        anyTokenInvalid = true;
      } else if (
        rawBalances === null ||
        balanceParseFailed ||
        unknownSum > 0n ||
        upstreamUnknownBig > 0n ||
        upstreamStatus === "UNVERIFIED" ||
        upstreamStatus === "UNAVAILABLE"
      ) {
        conservationStatus = upstreamStatus === "UNAVAILABLE" ? "UNAVAILABLE" : "UNVERIFIED";
        conserved = false;
        anyTokenUnverified = true;
      } else if (breakdown.conserved === true && upstreamStatus === "VERIFIED") {
        conservationStatus = "VERIFIED";
        conserved = true;
      } else {
        conservationStatus = "UNVERIFIED";
        conserved = false;
        anyTokenUnverified = true;
      }
    } else {
      if (rawBalances !== null && !balanceParseFailed && totalSupplyBig !== null) {
        if (!capOk || (unknownSum === 0n && localSumAll > totalSupplyBig)) {
          conservationStatus = "INVALID";
          anyTokenInvalid = true;
          verificationReason = "Balances or total supply violate token bounds";
        } else {
          conservationStatus = "UNVERIFIED";
          anyTokenUnverified = true;
          verificationReason = "Authoritative Rust kernel supply breakdown missing";
        }
      } else {
        conservationStatus = "UNVERIFIED";
        anyTokenUnverified = true;
        verificationReason = "Partial or unavailable balance dataset";
      }
    }

    const burnedNum = burnedSupplyStr ? parseBigIntSafe(burnedSupplyStr) : null;
    return {
      token_id: tid,
      name: String(t.name ?? ""),
      symbol: String(t.symbol ?? ""),
      wallet_id: parseOptionalString(t.wallet_id),
      region_id: String(t.region_id ?? ""),
      space_id: parseOptionalString(t.space_id),
      ghost: t.ghost === true,
      decimals: Number(t.decimals ?? 0),
      dimensions: parseOptionalNumber(t.dimensions) ?? 3,
      unlimited_supply: t.unlimited_supply === true,
      initial_vector: initVec
        ? {
            token: String(initVec.token ?? "0"),
            auth_ratio_au: parseOptionalNumber(initVec.auth_ratio_au),
            energy: String(initVec.energy ?? "0"),
          }
        : undefined,
      external_monetary_value: parseOptionalString(t.external_monetary_value),
      max_supply: String(t.max_supply ?? "0"),
      total_supply: totalSupplyStr,
      minted_supply: mintedSupplyStr,
      burned_supply: burnedSupplyStr,
      drained_fees_collected: drainedFeesStr,
      drain_bps:
        t.drain_bps != null && Number.isFinite(Number(t.drain_bps)) ? Number(t.drain_bps) : null,
      drain_policy: rawDrainPolicy,
      authority_pubkey: String(t.creator_pubkey ?? t.authority_pubkey ?? ""),
      supply_policy: String(t.purpose ?? "Bounded vector token"),
      token_type: "3D Vector [token, authratio(au), energy]",
      created_at_ms: Number(t.created_at_ms ?? 0),
      updated_at_ms: Number(t.created_at_ms ?? 0),
      version: Number(t.version ?? 1),
      balances: tBals,
      conservation: {
        conserved,
        verification_status: conservationStatus,
        verification_reason: verificationReason,
        total_supply: totalSupplyStr,
        sum_of_balances: sumOfBalancesStr,
        wallet_balances_total: walletBalancesStr,
        escrow_balances_total: escrowBalancesStr,
        locked_collateral_total: lockedCollateralStr,
        reserve_balances_total: reserveBalancesStr,
        ghost_custody_balances_total: ghostCustodyStr,
        unknown_account_balances_total: unknownBalancesStr,
        burned_supply: burnedSupplyStr,
        drained_fees_total: drainedFeesStr,
        rewarded_fees_total: rewardedFeesStr,
        minted_minus_burned:
          initialBig !== null && burnedNum !== null
            ? (initialBig - burnedNum).toString()
            : totalSupplyStr,
      },
    };
  });

  const initialSigners: SignerNodeDto[] = rawSigners.map((v) => ({
    node_id: String(v.signer_id ?? v.node_id ?? ""),
    public_key_hex: String(v.signer_pubkey_hex ?? v.pubkey_hex ?? v.public_key_hex ?? ""),
    label: String(v.signer_id ?? "signer"),
    weight: Number(v.weight ?? 1),
    active: v.active !== false,
    joined_at_ms: Number(v.joined_epoch ?? v.joined_at_ms ?? 0),
  }));

  const initialParticipants: ParticipantDto[] = rawParticipants.map((p) => {
    const rawScope = p.scope && typeof p.scope === "object"
      ? (p.scope as Record<string, unknown>)
      : null;
    const grants: ParticipantScopeDto[] = Array.isArray(rawScope?.grants)
      ? (rawScope!.grants as Array<Record<string, unknown>>).map((g) => ({
          level: String(g.level ?? ""),
          target_id: parseOptionalString(g.target_id),
          granted_by: parseOptionalString(g.grantor_pubkey) ?? undefined,
          granted_at_ms: parseOptionalNumber(g.granted_at_ms) ?? undefined,
          expires_at_ms: parseOptionalNumber(g.expires_at_ms),
          revoked: g.revoked === true,
          authorization_basis: parseOptionalString(g.authorization_basis) ?? undefined,
        }))
      : Array.isArray(rawScope?.levels)
        ? (rawScope!.levels as unknown[]).map((lvl) => ({ level: String(lvl) }))
        : Array.isArray(p.scopes)
          ? (p.scopes as ParticipantScopeDto[])
          : [];
    const pStatus = parseOptionalString(p.status);
    return {
      participant_id: String(p.participant_id ?? ""),
      identity_pubkey: String(p.public_key_hex ?? p.identity_pubkey ?? ""),
      display_name: String(p.display_name ?? p.participant_id ?? ""),
      node_id: parseOptionalString(p.node_id) ?? undefined,
      node_pubkey_hex: parseOptionalString(p.node_pubkey_hex) ?? undefined,
      node_kind: parseOptionalString(p.node_kind) ?? undefined,
      status: pStatus ?? undefined,
      signer_eligible: rawScope?.signer_eligible === true,
      created_at_ms: Number(p.joined_at_ms ?? p.created_at_ms ?? 0),
      last_seen_ms: parseOptionalNumber(p.last_seen_ms) ?? undefined,
      scopes: grants,
      active: pStatus ? pStatus.toUpperCase() !== "REVOKED" : p.active !== false,
    };
  });

  const initialNodes: NodeDto[] = rawNodes.map((n) => {
    const adv = Array.isArray(n.advertised_addresses)
      ? n.advertised_addresses.map((a) => String(a))
      : [];
    const scopes = Array.isArray(n.scopes)
      ? n.scopes.map((s) => String(s))
      : Array.isArray(n.roles)
        ? n.roles.map((r) => String(r))
        : [];
    const kind = parseOptionalString(n.node_kind);
    const roles = kind && !scopes.includes(kind) ? [kind, ...scopes] : scopes;
    return {
      node_id: String(n.node_id ?? ""),
      operator_pubkey: String(n.node_pubkey_hex ?? n.operator_pubkey ?? ""),
      node_pubkey_hex: parseOptionalString(n.node_pubkey_hex) ?? undefined,
      participant_id: parseOptionalString(n.participant_id),
      node_kind: kind ?? undefined,
      listen_addr: adv[0] ?? String(n.listen_addr ?? ""),
      advertised_addresses: adv,
      protocol_version: parseOptionalString(n.protocol_version) ?? undefined,
      sync_height: parseOptionalNumber(n.sync_height) ?? undefined,
      healthy: typeof n.healthy === "boolean" ? n.healthy : undefined,
      signer_eligible: typeof n.signer_eligible === "boolean" ? n.signer_eligible : undefined,
      roles,
      region_id: parseOptionalString(n.region_id),
      active: typeof n.healthy === "boolean" ? n.healthy : n.active !== false,
      joined_at_ms: Number(n.last_seen_ms ?? n.joined_at_ms ?? 0),
      last_seen_ms: parseOptionalNumber(n.last_seen_ms) ?? undefined,
    };
  });

  const initialPeers: ConnectedPeerDto[] = rawConnectedP2pPeers.map((p) => ({
    peer_id: String(p.peer_id ?? ""),
    node_id: parseOptionalString(p.node_id),
    addresses: Array.isArray(p.addresses) ? p.addresses.map((a) => String(a)) : [],
    sync_height: Number(p.sync_height ?? 0),
    agent_version: String(p.agent_version ?? ""),
    connected: p.connected === true,
    last_seen_ms: Number(p.last_seen_ms ?? 0),
  }));

  const rawLocalPeer =
    rawPeersObj.local_node && typeof rawPeersObj.local_node === "object"
      ? (rawPeersObj.local_node as Record<string, unknown>)
      : null;
  const localNodePeer: LocalNodePeerDto | null = rawLocalPeer
    ? {
        node_id: String(rawLocalPeer.node_id ?? ""),
        peer_id: String(rawLocalPeer.peer_id ?? ""),
        node_kind: String(rawLocalPeer.node_kind ?? "Unknown"),
        listen_addresses: Array.isArray(rawLocalPeer.listen_addresses)
          ? rawLocalPeer.listen_addresses.map((a) => String(a))
          : [],
        height: Number(rawLocalPeer.height ?? 0),
      }
    : null;

  const initialContracts: ContractDto[] = rawContracts.map((c) => ({
    contract_id: String(c.contract_id ?? ""),
    name: String(c.name ?? ""),
    space_id: parseOptionalString(c.space_id),
    region_id: parseOptionalString(c.region_id),
    creator_pubkey: String(c.creator_pubkey ?? ""),
    rules: c.rules && typeof c.rules === "object" ? (c.rules as Record<string, unknown>) : {},
    actions: Array.isArray(c.actions) ? c.actions : [],
    authorized_actors: Array.isArray(c.authorized_actors)
      ? c.authorized_actors.map((a) => String(a))
      : [],
    max_executions: parseOptionalNumber(c.max_executions),
    expires_at_ms: parseOptionalNumber(c.expires_at_ms),
    min_auth_ratio_bps: parseOptionalNumber(c.min_auth_ratio_bps) ?? 0,
    execution_history: Array.isArray(c.execution_history)
      ? c.execution_history.map((h) => String(h))
      : [],
    execution_count: Number(c.execution_count ?? 0),
    active: c.active !== false,
    state_data:
      c.state_data && typeof c.state_data === "object"
        ? (c.state_data as Record<string, unknown>)
        : {},
    escrow_balances:
      c.escrow_balances && typeof c.escrow_balances === "object"
        ? (c.escrow_balances as Record<string, string | number>)
        : {},
    created_at_ms: Number(c.created_at_ms ?? 0),
    version: Number(c.version ?? 1),
  }));

  const initialLoans: LoanDto[] = rawLoans.map((l) => ({
    loan_id: String(l.loan_id ?? ""),
    name: String(l.name ?? ""),
    token_id: String(l.token_id ?? ""),
    collateral_token_id: parseOptionalString(l.collateral_token_id) ?? undefined,
    lender_wallet_id: String(l.lender_wallet_id ?? ""),
    borrower_wallet_id: String(l.borrower_wallet_id ?? ""),
    lender_pubkey: parseOptionalString(l.lender_pubkey) ?? undefined,
    borrower_pubkey: parseOptionalString(l.borrower_pubkey) ?? undefined,
    creator_pubkey: parseOptionalString(l.creator_pubkey) ?? undefined,
    principal: String(l.principal ?? "0"),
    disbursed_amount: l.disbursed_amount != null ? String(l.disbursed_amount) : undefined,
    collateral_locked: String(l.collateral_locked ?? "0"),
    repaid_amount: String(l.repaid_amount ?? "0"),
    accrued_interest: l.accrued_interest != null ? String(l.accrued_interest) : undefined,
    interest_bps: Number(l.interest_bps ?? 0),
    maturity_at_ms: parseOptionalNumber(l.maturity_at_ms),
    defaulted: l.defaulted === true,
    repayment_history: Array.isArray(l.repayment_history)
      ? (l.repayment_history as Array<Record<string, unknown>>).map((r) => ({
          amount: String(r.amount ?? "0"),
          actor_pubkey: String(r.actor_pubkey ?? ""),
          timestamp_ms: Number(r.timestamp_ms ?? 0),
        }))
      : [],
    status: String(l.status ?? "CREATED"),
    created_at_ms: Number(l.created_at_ms ?? 0),
    version: Number(l.version ?? 1),
  }));

  const initialPrograms: ProgramDto[] = rawPrograms.map((p) => ({
    program_id: String(p.program_id ?? ""),
    file_name: String(p.file_name ?? ""),
    actor_pubkey: String(p.actor_pubkey ?? ""),
    status: String(p.status ?? ""),
    source_hash: String(p.source_hash ?? ""),
    compiled_program_hash: parseOptionalString(p.compiled_program_hash),
    resulting_event_ids: Array.isArray(p.resulting_event_ids)
      ? p.resulting_event_ids.map((x) => String(x))
      : [],
    created_entities: Array.isArray(p.created_entities)
      ? p.created_entities.map((x) => String(x))
      : [],
    outputs: Array.isArray(p.outputs) ? p.outputs.map((x) => String(x)) : [],
    error_message: parseOptionalString(p.error_message),
    submitted_at_ms: Number(p.submitted_at_ms ?? 0),
  }));

  const ghostEntities =
    d.ghost_entities && typeof d.ghost_entities === "object"
      ? (d.ghost_entities as GhostEntitiesDto)
      : null;
  const ghostAssessment =
    d.ghost_assessment && typeof d.ghost_assessment === "object"
      ? (d.ghost_assessment as GhostAssessmentDto)
      : ghostEntities?.assessment ?? null;
  const hierarchyCommitments =
    rawProofs?.hierarchy_commitments && typeof rawProofs.hierarchy_commitments === "object"
      ? (rawProofs.hierarchy_commitments as HierarchyCommitmentsDto)
      : null;

  const initialSnapshots: SnapshotDto[] = rawCerts.map((c) => {
    const cid = String(c.certificate_id ?? "");
    const cStatus =
      (cid ? certStatusById.get(cid) : undefined) ?? "UNVERIFIED";
    const supports: CertificateSupportDto[] = Array.isArray(c.supports)
      ? (c.supports as Array<Record<string, unknown>>).map((s) => ({
          signer_id: String(s.signer_id ?? ""),
          signer_pubkey_hex: parseOptionalString(s.signer_pubkey_hex) ?? undefined,
          weight: parseOptionalNumber(s.weight) ?? undefined,
          signature: parseOptionalString(s.signature) ?? undefined,
          timestamp_ms: parseOptionalNumber(s.timestamp_ms) ?? undefined,
        }))
      : [];
    return {
      snapshot_id: cid,
      state_root: {
        root_hash: String(c.post_state_root ?? stateRoot),
        event_count: Array.isArray(c.event_hashes) ? c.event_hashes.length : 0,
        logical_clock: Number(c.height ?? logicalClock),
      },
      event_root: eventHistoryRoot ?? null,
      proposal_digest: String(c.proposal_digest ?? ""),
      verification_status: cStatus,
      verification_reason: cid ? certReasonById.get(cid) ?? null : null,
      epoch: parseOptionalNumber(c.epoch) ?? undefined,
      round: parseOptionalNumber(c.round) ?? undefined,
      quorum_threshold_bps: parseOptionalNumber(c.quorum_threshold_bps) ?? undefined,
      approving_weight: parseOptionalNumber(c.approving_weight) ?? undefined,
      total_weight: parseOptionalNumber(c.total_weight) ?? undefined,
      supports,
      replay_hash: replayHash,
      event_count: Array.isArray(c.event_hashes) ? c.event_hashes.length : 0,
      logical_clock: Number(c.height ?? 0),
      dag_heads: Array.isArray(c.event_hashes) ? (c.event_hashes as string[]) : [],
      created_at: Number(c.finalized_at_ms ?? 0),
    };
  });

  const equivocations: EquivocationEvidenceDto[] = rawEquivocations.map((eq) => ({
    signer_id: String(eq.signer_id ?? ""),
    signer_pubkey_hex: parseOptionalString(eq.signer_pubkey_hex) ?? undefined,
    height: parseOptionalNumber(eq.height) ?? undefined,
    round: parseOptionalNumber(eq.round) ?? undefined,
    first_digest: parseOptionalString(eq.first_digest) ?? undefined,
    second_digest: parseOptionalString(eq.second_digest) ?? undefined,
    detected_at_ms: parseOptionalNumber(eq.detected_at_ms) ?? undefined,
    reason: parseOptionalString(eq.reason) ?? undefined,
  }));

  const consensusSummary: ConsensusSummaryDto = {
    network_id: String(rawConsensus.network_id ?? rawStatus.network_id ?? ""),
    genesis_commitment: String(
      rawConsensus.genesis_commitment ?? rawStatus.genesis_commitment ?? rawInfo.genesis_commitment ?? "",
    ),
    height: Number(rawConsensus.height ?? rawStatus.height ?? rawInfo.height ?? 0),
    epoch: Number(rawConsensus.epoch ?? rawStatus.epoch ?? rawInfo.epoch ?? 0),
    current_round: Number(rawConsensus.current_round ?? rawStatus.current_round ?? rawInfo.current_round ?? 0),
    expected_proposer_signer_id:
      parseOptionalString(rawConsensus.expected_proposer_signer_id) ??
      parseOptionalString(rawStatus.expected_proposer_signer_id) ??
      parseOptionalString(rawInfo.expected_proposer_signer_id),
    signer_set_hash: parseOptionalString(rawConsensus.signer_set_hash),
    quorum_threshold_bps: Number(
      rawConsensus.quorum_threshold_bps ?? rawInfo.quorum_threshold_bps ?? 6667,
    ),
    required_weight: Number(
      rawConsensus.required_weight ?? rawStatus.required_quorum_weight ?? 0,
    ),
    total_active_weight: Number(
      rawConsensus.total_active_weight ?? rawStatus.total_signer_weight ?? 0,
    ),
    certificate_count: Number(rawConsensus.certificate_count ?? rawCerts.length),
    equivocation_count: equivocationCount,
    equivocation_store_ok: equivocationStoreOk,
    proposals_committed: Number(rawConsensus.proposals_committed ?? 0),
    proposals_rejected: Number(rawConsensus.proposals_rejected ?? 0),
    supports_cast: Number(rawConsensus.supports_cast ?? 0),
  };

  const verifiedEventCount =
    typeof rawProofs?.certified_event_count === "number"
      ? rawProofs.certified_event_count
      : initialEvents.filter((ev) => ev.certified).length;

  let verificationStatus: VerificationStatus;
  if (
    !dbIntegrityOk ||
    replayStatus === "INVALID" ||
    equivocationCount > 0 ||
    anyInvalidCert ||
    anyTokenInvalid ||
    proofsChainValid === false ||
    proofsNetworkMismatch ||
    proofsProtocolMismatch ||
    d.proofs_error != null ||
    d.state_root_error != null
  ) {
    verificationStatus = "INVALID";
  } else if (
    rawProofs === null ||
    replayStatus !== "VERIFIED" ||
    anyUnverifiedCert ||
    anyTokenUnverified ||
    parseVerificationStatus(rawHealth.verification_status) !== "VERIFIED"
  ) {
    verificationStatus = "UNVERIFIED";
  } else {
    verificationStatus = "VERIFIED";
  }

  const initialStatus: NodeStatusDto = {
    kernel_version: kernelVersion,
    protocol_version: protocolVersion,
    network_name: String(rawStatus.network_id ?? "vector-network"),
    network_mode: String(rawStatus.profile ?? "SANDBOX"),
    node_id: String(rawStatus.node_id ?? ""),
    node_pubkey: String(rawHealth.node_pubkey ?? ""),
    peer_id: parseOptionalString(rawStatus.peer_id) ?? parseOptionalString(rawInfo.peer_id) ?? undefined,
    storage_engine: storageEngine,
    db_path: snapshot.endpoint,
    db_integrity_ok: dbIntegrityOk,
    wal_consistency_ok: walConsistencyOk,
    equivocation_store_ok: equivocationStoreOk,
    equivocation_count: equivocationCount,
    verification_status: verificationStatus,
    replay_status: replayStatus,
    key_storage_mode:
      typeof rawHealth.key_storage_mode === "string" ? rawHealth.key_storage_mode : undefined,
    genesis_commitment: consensusSummary.genesis_commitment || undefined,
    height: consensusSummary.height,
    epoch: consensusSummary.epoch,
    current_round: consensusSummary.current_round,
    expected_proposer_signer_id: consensusSummary.expected_proposer_signer_id,
    quorum_threshold_bps: consensusSummary.quorum_threshold_bps,
    required_quorum_weight: consensusSummary.required_weight,
    total_signer_weight: consensusSummary.total_active_weight,
    signer_set_hash: consensusSummary.signer_set_hash,
    connected_peers: Number(rawStatus.connected_peers ?? initialPeers.length),
    web4_enabled: typeof rawInfo.web4_enabled === "boolean" ? rawInfo.web4_enabled : undefined,
    discovery_mode: parseOptionalString(rawInfo.discovery_mode) ?? undefined,
    bootstrap_peers: Array.isArray(rawInfo.bootstrap_peers)
      ? rawInfo.bootstrap_peers.map((p) => String(p))
      : undefined,
    proposals_committed: consensusSummary.proposals_committed,
    proposals_rejected: consensusSummary.proposals_rejected,
    supports_cast: consensusSummary.supports_cast,
    vector_count: rawBalances ? rawBalances.length : 0,
    record_count: Number(rawStatus.transaction_count ?? rawEvents.length ?? 0),
    event_count: eventCount,
    region_count: rawRegions.length,
    wallet_count: rawWallets.length,
    token_count: rawTokens.length,
    signer_count: rawSigners.length || Number(rawStatus.active_signers ?? 0),
    certificate_count: rawCerts.length,
    finalized_event_count: verifiedEventCount,
    total_drain_rewards_count: 0,
    state_root: {
      root_hash: stateRoot,
      event_count: eventCount,
      logical_clock: logicalClock,
    },
    replay_hash: replayHash,
    replay_verified: replayVerified,
  };

  return {
    initialStatus,
    initialSpaces,
    initialRegions,
    initialWallets,
    initialTokens,
    initialVectors: [],
    initialRewards: [],
    initialSigners,
    initialParticipants,
    initialNodes,
    initialPeers,
    localNodePeer,
    consensusSummary,
    equivocations,
    initialContracts,
    initialLoans,
    initialPrograms,
    ghostEntities,
    ghostAssessment,
    hierarchyCommitments,
    initialRounds: [],
    initialEvents,
    initialRecords: [],
    initialSnapshots,
    drainPolicy: rawDrainPolicy,
    coreEventHash: String(initialEvents[0]?.event_hash ?? ""),
  };
}
