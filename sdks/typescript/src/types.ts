export type ParticipationLevel = "NETWORK" | "SPACE" | "REGION" | "WALLET" | "TOKEN";

export type NetworkProfile = "SANDBOX" | "BETA" | "LIVE";

export type ProgramLifecycleStatus =
  | "RECEIVED"
  | "PARSING"
  | "COMPILED"
  | "VALIDATING"
  | "AWAITING_AUTHORIZATION"
  | "AWAITING_CONSENSUS"
  | "COMMITTED"
  | "REJECTED"
  | "FAILED";

export type VerificationStatus = "VERIFIED" | "UNVERIFIED" | "INVALID" | "UNAVAILABLE";

export type ResourceDimensionKind = "TOKEN" | "COMPUTE" | "ENERGY" | "AUTH_RATIO";
export type ResourceMarketSide = "BUY" | "SELL";

export type VectorEconomyAction =
  | {
      action: "REGISTER_DIMENSION";
      payload: {
        dimension_id: "token" | "compute" | "energy" | "authratio";
        kind: ResourceDimensionKind;
        issuer_wallet_id: string;
        max_supply: number;
        unit_value_base: number;
        transferable: true;
      };
    }
  | { action: "UPDATE_DIMENSION_VALUATION"; payload: { dimension_id: string; unit_value_base: number } }
  | { action: "ISSUE_RESOURCE"; payload: { dimension_id: string; to_wallet_id: string; amount: number } }
  | {
      action: "TRANSFER_RESOURCE";
      payload: { dimension_id: string; from_wallet_id: string; to_wallet_id: string; amount: number };
    }
  | {
      action: "CONSUME_RESOURCE";
      payload: { dimension_id: "compute" | "energy"; wallet_id: string; amount: number; reason: string };
    }
  | { action: "ACCRUE_AUTH_RATIO"; payload: { wallet_id: string } }
  | {
      action: "PLACE_RESOURCE_ORDER";
      payload: {
        order_id: string;
        dimension_id: "compute" | "energy" | "authratio";
        quote_dimension_id: "token";
        wallet_id: string;
        side: ResourceMarketSide;
        amount: number;
        limit_price_base: number;
        expires_at_ms: number;
      };
    }
  | { action: "CANCEL_RESOURCE_ORDER"; payload: { order_id: string } }
  | { action: "CLEAR_RESOURCE_MARKET"; payload: { dimension_id: string; quote_dimension_id: "token" } }
  | {
      action: "CREATE_STAKE";
      payload: {
        stake_id: string;
        wallet_id: string;
        asset: { kind: "TOKEN" | "RESOURCE"; id: string };
        amount: number;
        risk_class: "SAFE" | "LENDING" | "PROJECTION" | "VALIDATOR" | "INSURANCE";
        lock_duration_ms: number;
      };
    }
  | { action: "REQUEST_UNSTAKE"; payload: { stake_id: string } }
  | { action: "COMPLETE_UNSTAKE"; payload: { stake_id: string } }
  | {
      action: "FUND_STAKE_REWARDS";
      payload: {
        funding_wallet_id: string;
        asset: { kind: "TOKEN" | "RESOURCE"; id: string };
        risk_class: "SAFE" | "LENDING" | "PROJECTION" | "VALIDATOR" | "INSURANCE";
        amount: number;
        source:
          | "LENDING_INTEREST"
          | "DRAIN_FEES"
          | "PROJECTION_PROFIT"
          | "INFLATION_ALLOCATION"
          | "GOVERNANCE"
          | "AUTH_RATIO_INCENTIVE"
          | "INSURANCE_PREMIUM"
          | "OTHER";
      };
    }
  | { action: "CLAIM_STAKE_REWARDS"; payload: { stake_id: string } }
  | { action: "SLASH_STAKE"; payload: { stake_id: string; amount: number; reason: string } }
  | {
      action: "CREATE_PROJECTION";
      payload: {
        projection_id: string;
        wallet_id: string;
        asset: { kind: "TOKEN" | "RESOURCE"; id: string };
        amount: number;
        payout_wallet_id: string;
        settlement_after_ms: number;
        max_loss_bps: number;
      };
    }
  | { action: "SETTLE_PROJECTION"; payload: { projection_id: string; gain: number; loss: number; outcome_tag: string } }
  | {
      action: "CREATE_INSURANCE_POOL";
      payload: {
        pool_id: string;
        owner_wallet_id: string;
        asset: { kind: "TOKEN" | "RESOURCE"; id: string };
        coverage_bps: number;
        premium_bps: number;
      };
    }
  | { action: "CONTRIBUTE_INSURANCE"; payload: { pool_id: string; provider_wallet_id: string; amount: number } }
  | {
      action: "PURCHASE_INSURANCE_COVERAGE";
      payload: {
        pool_id: string;
        coverage_id: string;
        insured_wallet_id: string;
        reference_kind: "LOAN_DEFAULT" | "PROJECTION_LOSS";
        reference_id: string;
        coverage_amount: number;
      };
    }
  | {
      action: "CLAIM_INSURANCE";
      payload: {
        pool_id: string;
        coverage_id: string;
        claim_id: string;
        reference_kind: "LOAN_DEFAULT" | "PROJECTION_LOSS";
        reference_id: string;
        amount: number;
      };
    }
  | { action: "CLAIM_INSURANCE_PROVIDER_REWARDS"; payload: { pool_id: string; provider_wallet_id: string; amount: number } };

export interface IpfsUploadReceipt {
  cid: string;
  uri: string;
  size: number;
  pinned_replicas: number;
  configured_replicas: number;
  required_replicas: number;
}

export interface IpfsReplicaStatus {
  replica: string;
  healthy: boolean;
}

export interface IpfsStorageStatus {
  enabled: boolean;
  ready: boolean;
  configured_replicas?: number;
  healthy_replicas?: number;
  required_replicas?: number;
  max_upload_bytes?: number;
  replicas?: IpfsReplicaStatus[];
  reason?: string;
  error?: string;
}

export interface KeypairMaterial {
  key_role: string;
  derived_id: string;
  public_key_hex: string;
  private_key_hex: string;
}

/** A signer for one network actor (Participant, Agent, or another enrolled principal). */
export interface NetworkOperationSigner {
  public_key_hex: string;
  sign(message: Uint8Array): string | Promise<string>;
}

export interface NetworkInfo {
  network_id: string;
  network_name: string;
  profile: NetworkProfile;
  protocol_version: string;
  node_id: string;
  peer_id: string;
  listen_addresses: string[];
  advertised_addresses: string[];
  bootstrap_peers: string[];
  height: number;
  state_root: string;
  quorum_threshold_bps: number;
  signer_count: number;
  allow_bootstrap_atlas: boolean;
}

/** A bounded page returned by GET /v1/ledger/events. */
export interface LedgerEventPage {
  network_id: string;
  height: number;
  count: number;
  total: number;
  offset: number;
  limit: number;
  has_more: boolean;
  next_offset: number | null;
  event_history_root: string;
  events: Array<Record<string, unknown>>;
}

export interface NetworkStatus {
  network_id: string;
  profile: NetworkProfile;
  node_id: string;
  peer_id: string;
  height: number;
  logical_clock: number;
  committed_events: number;
  certificates: number;
  connected_peers: number;
  participants: number;
  spaces: number;
  regions: number;
  wallets: number;
  tokens: number;
  contracts: number;
  loans: number;
  programs: number;
  active_signers: number;
  required_quorum_weight: number;
  total_signer_weight: number;
  state_root: string;
  replay_hash: string;
}

export interface CreatedEntitySummary {
  kind: string;
  id: string;
  name: string;
}

export interface QuorumCertificate {
  certificate_id: string;
  network_id: string;
  proposal_id: string;
  height: number;
  epoch: number;
  signer_set_hash?: string;
  state_root: string;
  event_root: string;
  approved_weight: number;
  total_weight: number;
  quorum_threshold_bps: number;
  signatures: Array<{
    signer_id: string;
    signer_pubkey_hex: string;
    signature: string;
  }>;
  finalized_at_ms: number;
}

export interface ProgramSubmission {
  program_id: string;
  file_name: string;
  file_kind: string;
  source_hash: string;
  language_version: string;
  compiler_version: string;
  compiled_program_hash: string;
  protocol_version: string;
  network_id: string;
  submitter_participant_id: string;
  submitter_pubkey: string;
  request_id: string;
  nonce: number;
  status: ProgramLifecycleStatus;
  failed_operation_index?: number | null;
  error_message?: string | null;
  resulting_event_ids: string[];
  consensus_certificate?: QuorumCertificate | null;
  final_state_root?: string | null;
  created_entities: CreatedEntitySummary[];
  outputs: string[];
  submitted_at_ms: number;
  updated_at_ms: number;
}

export interface ReconstructionReport {
  entity_kind: string;
  entity_id: string;
  verified: boolean;
  reconstructed_hash: string;
  live_hash: string;
  event_count: number;
}

export type Web4PrincipalKind = "PERSON" | "ENTITY" | "AGENT";
export type Web4EntityType =
  | "PERSONAL"
  | "ORGANIZATION"
  | "BUSINESS"
  | "DAO"
  | "PROJECT"
  | "GROUP"
  | "INSTITUTION"
  | "OTHER";
export type Web4Right = "READ" | "WRITE" | "OWN" | "ACT";
export type Web4AgentStatus = "PENDING_KEY" | "ACTIVE" | "SUSPENDED" | "REVOKED";
export type Web4CapabilityEffect = "ALLOW" | "DENY";

export interface Web4PrincipalRef {
  kind: Web4PrincipalKind;
  id: string;
}

export interface Web4ResourceScope {
  resource_kind: string;
  resource_id: string;
}

export interface Web4CapabilityConstraints {
  allowed_operations?: string[];
  not_before_ms?: number | null;
  expires_at_ms?: number | null;
  /** Must be a safe integer in JavaScript clients. */
  max_amount_per_operation?: number | null;
  allow_delegation: boolean;
}

export interface Web4CapabilityGrant {
  grant_id: string;
  issuer: Web4PrincipalRef;
  subject: Web4PrincipalRef;
  scope: Web4ResourceScope;
  rights: Web4Right[];
  effect: Web4CapabilityEffect;
  constraints: Web4CapabilityConstraints;
  parent_grant_id?: string | null;
  delegation_depth: number;
  created_at_ms: number;
  revoked_at_ms?: number | null;
}

export interface SignedWeb4ReadRequest {
  network_id: string;
  actor_pubkey: string;
  timestamp_ms: number;
  signature: string;
}

export interface DeEcoBasketItem {
  token_id: string;
  weight_bps: number;
  base_price: number;
}

export interface DeEcoPolicy {
  allow_imports: boolean;
  allow_exports: boolean;
  import_tariff_bps: number;
  export_levy_bps: number;
  minimum_reserve_ratio_bps: number;
  target_inflation_bps: number;
  maximum_price_shock_bps: number;
  maximum_credit_to_gdp_bps: number;
  minimum_price_reporters: number;
  maximum_trade_value?: number | null;
  blocked_token_ids: string[];
  blocked_counterparty_economies: string[];
}

export type DeEcoShockType = "DEMAND" | "SUPPLY";

export type NetworkOperation =
  | { op: "CreateSpace"; payload: { name: string; visibility: string; ghost: boolean } }
  | {
      op: "CreateRegion";
      payload: {
        space_id: string;
        name: string;
        prefix?: string | null;
        title?: string | null;
        visibility: string;
        section: number;
        ghost: boolean;
      };
    }
  | {
      op: "CreateWallet";
      payload: {
        region_id: string;
        name: string;
        ghost: boolean;
        approval_threshold?: number | null;
      };
    }
  | {
      op: "AuthorizeWalletKey";
      payload: {
        wallet_id: string;
        authorized_pubkey: string;
        role: string;
        permissions?: string[];
        allowed_token_ids?: string[];
        max_amount_per_op?: number | null;
        expires_at_ms?: number | null;
        pop_nonce?: string | null;
        pop_signature?: string | null;
        participant_identity?: string | null;
      };
    }
  | {
      op: "RevokeWalletKey";
      payload: { wallet_id: string; target_pubkey: string };
    }
  | {
      op: "RotateWalletKey";
      payload: {
        wallet_id: string;
        old_pubkey: string;
        new_pubkey: string;
        role?: string | null;
        pop_nonce?: string | null;
        pop_signature?: string | null;
        participant_identity?: string | null;
      };
    }
  | {
      op: "GrantParticipantScope";
      payload: {
        target_participant_id: string;
        level: string;
        target_id?: string | null;
        expires_at_ms?: number | null;
      };
    }
  | {
      op: "RevokeParticipantScope";
      payload: {
        target_participant_id: string;
        level: string;
        target_id?: string | null;
      };
    }
  | {
      op: "ReinstateParticipant";
      payload: { target_participant_id: string };
    }
  | {
      op: "CreateToken";
      payload: {
        wallet_id: string;
        name: string;
        symbol: string;
        initial_supply: number;
        max_supply: number;
        unlimited_supply?: boolean;
        initial_compute?: number;
        auth_ratio_au: number;
        energy: number;
        drain_bps: number;
        purpose: string;
        external_monetary_value: string;
        ghost: boolean;
      };
    }
  | {
      op: "TransferToken";
      payload: {
        token_id: string;
        from_wallet_id: string;
        to_wallet_id: string;
        amount: number;
        cosignatures?: Array<[string, string]>;
      };
    }
  | {
      op: "TransferTokenVector";
      payload: {
        token_id: string;
        from_wallet_id: string;
        to_wallet_id: string;
        amount: {
          token: number;
          compute: number;
          energy: number;
          auth_ratio_au: number;
        };
        cosignatures?: Array<[string, string]>;
      };
    }
  | { op: "VectorEconomy"; payload: { action: VectorEconomyAction } }
  | {
      op: "NodeHeartbeat";
      payload: {
        node_id: string;
        sync_height: number;
        node_signature: string;
      };
    }
  | {
      op: "UpdateWalletReceivePolicy";
      payload: {
        wallet_id: string;
        mode: "OPEN" | "RESTRICTED" | "FROZEN";
        allowed_senders?: string[];
      };
    }
  | { op: "DrainToken"; payload: { token_id: string; wallet_id: string; amount: number } }
  | {
      op: "AdjustNonTransferableDimensions";
      payload: {
        token_id: string;
        wallet_id: string;
        new_auth_ratio_au?: number | null;
        new_energy?: number | null;
        reason: string;
      };
    }
  | {
      op: "CreateContract";
      payload: { name: string; region_id?: string | null; rules: unknown; actions: unknown[] };
    }
  | { op: "ExecuteContract"; payload: { contract_id: string; action: string; args: unknown } }
  | {
      op: "CreateLoan";
      payload: {
        name: string;
        token_id: string;
        lender_wallet_id: string;
        borrower_wallet_id: string;
        principal: number;
        collateral: number;
        interest_bps: number;
        maturity_at_ms?: number | null;
      };
    }
  | { op: "ExecuteLoan"; payload: { loan_id: string; action: string; amount: number } }
  | {
      op: "CreateEntity";
      payload: {
        entity_id: string;
        entity_type: Web4EntityType;
        name: string;
        parent_entity_id?: string | null;
        metadata: Record<string, string>;
      };
    }
  | {
      op: "UpdateEntityMetadata";
      payload: { entity_id: string; metadata: Record<string, string> };
    }
  | {
      op: "ExecuteEntityAction";
      payload: { entity_id: string; action: string; args: Record<string, string> };
    }
  | {
      op: "TransferEntityOwnership";
      payload: {
        entity_id: string;
        new_owner: Web4PrincipalRef;
        new_controller: Web4PrincipalRef;
      };
    }
  | {
      op: "RegisterAgent";
      payload: {
        agent_id: string;
        controller: Web4PrincipalRef;
        metadata: Record<string, string>;
      };
    }
  | {
      op: "EnrollAgentKey";
      payload: {
        agent_id: string;
        public_key_hex: string;
        pop_nonce: string;
        pop_signature: string;
      };
    }
  | {
      op: "RotateAgentKey";
      payload: {
        agent_id: string;
        new_public_key_hex: string;
        pop_nonce: string;
        pop_signature: string;
      };
    }
  | { op: "RevokeAgent"; payload: { agent_id: string } }
  | {
      op: "AssignAgent";
      payload: {
        assignment_id: string;
        entity_id: string;
        agent_id: string;
        capability_grant_ids: string[];
        expires_at_ms?: number | null;
      };
    }
  | {
      op: "UpdateAgentAssignment";
      payload: {
        assignment_id: string;
        capability_grant_ids: string[];
        expires_at_ms?: number | null;
      };
    }
  | { op: "RevokeAgentAssignment"; payload: { assignment_id: string } }
  | { op: "MigrateLegacyParticipant"; payload: { participant_id: string } }
  | { op: "GrantCapability"; payload: { grant: Web4CapabilityGrant } }
  | { op: "RevokeCapability"; payload: { grant_id: string } }
  | {
      op: "CreateDeEcoEconomy";
      payload: {
        economy_id: string;
        name: string;
        space_id: string;
        region_id?: string | null;
        base_token_id: string;
        treasury_wallet_id: string;
        reserve_wallet_id: string;
        policy: DeEcoPolicy;
        cpi_basket: DeEcoBasketItem[];
        ppi_basket: DeEcoBasketItem[];
      };
    }
  | {
      op: "RecordDeEcoPriceObservation";
      payload: {
        economy_id: string;
        token_id: string;
        consumer_price: number;
        producer_price: number;
        observer_wallet_id: string;
      };
    }
  | {
      op: "RecordDeEcoProduction";
      payload: {
        economy_id: string;
        activity_id: string;
        sector: string;
        output_token_id: string;
        output_quantity: number;
        gross_output_value: number;
        intermediate_input_value: number;
        producer_wallet_id: string;
      };
    }
  | {
      op: "DeEcoTrade";
      payload: {
        economy_id: string;
        trade_id: string;
        commodity_token_id: string;
        seller_wallet_id: string;
        buyer_wallet_id: string;
        quantity: number;
        unit_price: number;
        counterparty_economy_id?: string | null;
        cosignatures?: Array<[string, string]>;
      };
    }
  | {
      op: "DeEcoOpenMarket";
      payload: { economy_id: string; action: "INJECT" | "ABSORB"; wallet_id: string; amount: number };
    }
  | {
      op: "DeEcoMarketShock";
      payload: { economy_id: string; market_id: string; shock_type: DeEcoShockType; magnitude_bps: number };
    }
  | {
      op: "UpdateDeEcoPolicy";
      payload: { economy_id: string; policy: DeEcoPolicy };
    };
