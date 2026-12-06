import { blake3Hex } from "./blake3.js";
import { canonicalJsonBytes } from "./canonical.js";

export { blake3Hex } from "./blake3.js";
export { canonicalJsonBytes, canonicalJsonString, sortJsonValue } from "./canonical.js";

const ED25519_PKCS8_PREFIX = new Uint8Array([
  0x30, 0x2e, 0x02, 0x01, 0x00, 0x30, 0x05, 0x06,
  0x03, 0x2b, 0x65, 0x70, 0x04, 0x22, 0x04, 0x20,
]);

const ED25519_SPKI_PREFIX = new Uint8Array([
  0x30, 0x2a, 0x30, 0x05, 0x06, 0x03, 0x2b, 0x65,
  0x70, 0x03, 0x21, 0x00,
]);

const WEAK_PUBKEY_HEXES = new Set([
  "0".repeat(64),
  "01" + "0".repeat(62),
]);

function bytesToHex(bytes) {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

function hexToBytes(hex) {
  const clean = hex.trim();
  const out = new Uint8Array(clean.length / 2);
  for (let i = 0; i < out.length; i++) {
    out[i] = parseInt(clean.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

export function derivePrefixedId(prefix, domain, materialBytes) {
  const domainBytes = new TextEncoder().encode(`${domain}:`);
  const combined = new Uint8Array(domainBytes.length + materialBytes.length);
  combined.set(domainBytes, 0);
  combined.set(materialBytes, domainBytes.length);
  return `${prefix}_${blake3Hex(combined).slice(0, 24)}`;
}

export function deriveParticipantId(pubkeyHex) {
  return derivePrefixedId("prt", "vnetwork/participant-id-v1", new TextEncoder().encode(pubkeyHex));
}

export function deriveNodeId(pubkeyHex) {
  return derivePrefixedId("nod", "vnetwork/node-id-v1", new TextEncoder().encode(pubkeyHex));
}

export function formatDecimalAmount(amount) {
  if (typeof amount === "bigint") {
    if (amount < 0n) throw new Error("Amount must be non-negative");
    return amount.toString(10);
  }
  if (typeof amount === "number") {
    if (!Number.isSafeInteger(amount) || amount < 0) {
      throw new Error("Numeric amount must be a non-negative safe integer; pass a decimal string or bigint for transfer-approval signing");
    }
    return String(amount);
  }
  const clean = String(amount).trim();
  if (!/^\d+$/.test(clean)) {
    throw new Error(`Invalid unsigned integer amount string: ${amount}`);
  }
  return BigInt(clean).toString(10);
}

export function canonicalProgramSubmitObject({
  actorPubkey,
  fileName,
  sourceBytes,
  modules = {},
  networkId,
  requestId,
  nonce,
  executionParams = {},
}) {
  const sourceHash = blake3Hex(sourceBytes);
  const fileKind = fileName.endsWith(".vdx") ? "vdx" : "vx";
  const moduleHashes = {};
  for (const k of Object.keys(modules).sort()) {
    moduleHashes[k] = blake3Hex(modules[k]);
  }
  return {
    actor_pubkey: actorPubkey,
    compiler_version: COMPILER_VERSION,
    execution_params: executionParams,
    file_kind: fileKind,
    file_name: fileName,
    language_version: LANGUAGE_VERSION,
    module_hashes: moduleHashes,
    network_id: networkId,
    nonce,
    protocol_version: PROTOCOL_VERSION,
    request_id: requestId,
    source_hash: sourceHash,
  };
}

export function canonicalWalletPopObject({
  networkId,
  walletId,
  participantIdentity,
  authorizedPubkey,
  purpose,
  nonce,
  expiresAtMs = null,
}) {
  return {
    authorized_pubkey: authorizedPubkey,
    expires_at_ms: expiresAtMs,
    network_id: networkId,
    nonce,
    participant_identity: participantIdentity,
    protocol_version: PROTOCOL_VERSION,
    purpose,
    wallet_id: walletId,
  };
}

export function canonicalTransferApprovalObject({
  networkId,
  tokenId,
  fromWalletId,
  toWalletId,
  amount,
}) {
  return {
    amount: formatDecimalAmount(amount),
    domain: DOM_TRANSFER_APPROVAL_V1,
    from_wallet_id: fromWalletId,
    network_id: networkId,
    protocol_version: PROTOCOL_VERSION,
    to_wallet_id: toWalletId,
    token_id: tokenId,
  };
}

export async function generateBrowserKeypair(role = "participant") {
  const kp = await globalThis.crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"]);
  const spki = new Uint8Array(await globalThis.crypto.subtle.exportKey("spki", kp.publicKey));
  const pkcs8 = new Uint8Array(await globalThis.crypto.subtle.exportKey("pkcs8", kp.privateKey));
  const publicKeyHex = bytesToHex(spki.slice(spki.length - 32));
  const privateKeyHex = bytesToHex(pkcs8.slice(pkcs8.length - 32));
  const derivedId = role === "node" ? deriveNodeId(publicKeyHex) : deriveParticipantId(publicKeyHex);
  return { key_role: role, derived_id: derivedId, public_key_hex: publicKeyHex, private_key_hex: privateKeyHex };
}

export async function browserKeypairFromPrivateHex(role, privateKeyHex) {
  const clean = String(privateKeyHex).trim().toLowerCase();
  if (!/^[0-9a-f]{64}$/.test(clean)) {
    throw new Error("Ed25519 private key must be 32 bytes hex");
  }
  const raw = hexToBytes(clean);
  const pkcs8 = new Uint8Array(ED25519_PKCS8_PREFIX.length + raw.length);
  pkcs8.set(ED25519_PKCS8_PREFIX, 0);
  pkcs8.set(raw, ED25519_PKCS8_PREFIX.length);
  const privKey = await globalThis.crypto.subtle.importKey("pkcs8", pkcs8, { name: "Ed25519" }, true, ["sign"]);
  const jwk = await globalThis.crypto.subtle.exportKey("jwk", privKey);
  if (!jwk.x) throw new Error("Failed to derive Ed25519 public key in browser WebCrypto");
  const base64 = jwk.x.replace(/-/g, "+").replace(/_/g, "/") + "==".slice(0, (4 - (jwk.x.length % 4)) % 4);
  const pubRaw = Uint8Array.from(atob(base64), (c) => c.charCodeAt(0));
  const publicKeyHex = bytesToHex(pubRaw);
  const derivedId = role === "node" ? deriveNodeId(publicKeyHex) : deriveParticipantId(publicKeyHex);
  return { key_role: role, derived_id: derivedId, public_key_hex: publicKeyHex, private_key_hex: clean };
}

export async function signBrowserEd25519(privateKeyHex, messageBytes) {
  const clean = String(privateKeyHex).trim().toLowerCase();
  if (!/^[0-9a-f]{64}$/.test(clean)) {
    throw new Error("Ed25519 private key must be 32 bytes hex");
  }
  const raw = hexToBytes(clean);
  const pkcs8 = new Uint8Array(ED25519_PKCS8_PREFIX.length + raw.length);
  pkcs8.set(ED25519_PKCS8_PREFIX, 0);
  pkcs8.set(raw, ED25519_PKCS8_PREFIX.length);
  const key = await globalThis.crypto.subtle.importKey("pkcs8", pkcs8, { name: "Ed25519" }, false, ["sign"]);
  const sig = await globalThis.crypto.subtle.sign("Ed25519", key, messageBytes);
  return bytesToHex(new Uint8Array(sig));
}

export async function verifyBrowserEd25519(publicKeyHex, messageBytes, signatureHex) {
  const pkClean = String(publicKeyHex).trim().toLowerCase();
  const sigClean = String(signatureHex).trim().toLowerCase();
  if (
    !/^[0-9a-f]{64}$/.test(pkClean) ||
    WEAK_PUBKEY_HEXES.has(pkClean) ||
    !/^[0-9a-f]{128}$/.test(sigClean)
  ) {
    return false;
  }
  try {
    const pubRaw = hexToBytes(pkClean);
    const sigRaw = hexToBytes(sigClean);
    const spki = new Uint8Array(ED25519_SPKI_PREFIX.length + pubRaw.length);
    spki.set(ED25519_SPKI_PREFIX, 0);
    spki.set(pubRaw, ED25519_SPKI_PREFIX.length);
    const key = await globalThis.crypto.subtle.importKey("spki", spki, { name: "Ed25519" }, false, ["verify"]);
    return await globalThis.crypto.subtle.verify("Ed25519", key, sigRaw, messageBytes);
  } catch {
    return false;
  }
}

export const PROTOCOL_VERSION = "vector-network/2.0.0";
export const LANGUAGE_VERSION = "evebook/1.2.0";
export const COMPILER_VERSION = "evebook-compiler/1.2.0";
export const DOM_TRANSFER_APPROVAL_V1 = "vnetwork/transfer-approval/v1";
export const VERIFICATION_STATUSES = Object.freeze(["VERIFIED", "UNVERIFIED", "INVALID", "UNAVAILABLE"]);

export function normalizeVerificationStatus(raw) {
  const norm = typeof raw === "string" ? raw.trim().toUpperCase() : "";
  if (norm === "VERIFIED" || norm === "UNVERIFIED" || norm === "INVALID" || norm === "UNAVAILABLE") {
    return norm;
  }
  return "UNAVAILABLE";
}

export class BrowserEvechainClient {
  constructor(baseUrl, identity, expectedNetworkId = null, nonceStorage = null, nonceLockManager = null) {
    this.baseUrl = baseUrl.replace(/\/+$/, "");
    this.identity = identity;
    this.expectedNetworkId = expectedNetworkId;
    this.connectedNetworkId = null;
    this.nonceStorage = nonceStorage;
    this.nonceLockManager = nonceLockManager;
    this.nonce = 1;
  }

  async connect() {
    const info = await this.getJson("/v1/network/info");
    if (info.protocol_version !== PROTOCOL_VERSION) {
      throw new Error(`Protocol mismatch: ${info.protocol_version} != ${PROTOCOL_VERSION}`);
    }
    if (this.expectedNetworkId && info.network_id !== this.expectedNetworkId) {
      throw new Error(`Expected network ${this.expectedNetworkId}, got ${info.network_id}`);
    }
    this.connectedNetworkId = info.network_id;
    return info;
  }

  resolvedNetworkId() {
    const net = this.connectedNetworkId || this.expectedNetworkId;
    if (!net) {
      throw new Error("Client must call connect() before write operations");
    }
    return net;
  }

  async reserveNonce(actorPubkey = this.identity.participant_key.public_key_hex) {
    const networkId = this.resolvedNetworkId();
    actorPubkey = String(actorPubkey).trim().toLowerCase();
    if (!/^[0-9a-f]{64}$/.test(actorPubkey)) throw new Error("Nonce actor must be a 32-byte Ed25519 public key in hex");
    const key = blake3Hex(networkId + "::" + actorPubkey);
    let storage = this.nonceStorage;
    let lockManager = this.nonceLockManager;
    try {
      storage = storage ?? globalThis.localStorage;
      lockManager = lockManager ?? globalThis.navigator?.locks ?? null;
    } catch {
      throw new Error("Browser nonce persistence is unavailable; refusing to send a request with an ephemeral nonce");
    }
    if (!storage || typeof storage.getItem !== "function" || typeof storage.setItem !== "function") {
      throw new Error("Browser localStorage is unavailable; refusing to send a request with an ephemeral nonce");
    }
    if (!lockManager || typeof lockManager.request !== "function") {
      throw new Error("Browser Web Locks API is unavailable; refusing to risk duplicate request nonces across tabs");
    }
    const storageKey = `evechain:request-nonce:v1:${key}`;
    return lockManager.request(`evechain-request-nonce-${key}`, async () => {
      const isParticipant = actorPubkey === this.identity.participant_key.public_key_hex.toLowerCase();
      let current = isParticipant ? this.nonce : 1;
      const raw = storage.getItem(storageKey);
      if (raw !== null) {
        let stored;
        try {
          stored = JSON.parse(raw);
        } catch {
          throw new Error("Persisted browser request nonce state is corrupt");
        }
        if (
          stored.version !== 1 ||
          stored.network_id !== networkId ||
          stored.actor_pubkey !== actorPubkey ||
          !Number.isSafeInteger(stored.next_nonce) ||
          stored.next_nonce < 1
        ) {
          throw new Error("Persisted browser request nonce state does not match this network/participant");
        }
        current = Math.max(current, stored.next_nonce);
      }
      if (!Number.isSafeInteger(current) || current < 1 || current >= Number.MAX_SAFE_INTEGER) {
        throw new Error("Request nonce exhausted JavaScript's safe integer range");
      }
      storage.setItem(storageKey, JSON.stringify({
        version: 1,
        network_id: networkId,
        actor_pubkey: actorPubkey,
        next_nonce: current + 1,
      }));
      if (isParticipant) this.nonce = current + 1;
      return current;
    });
  }

  async join(scopes = ["NETWORK", "SPACE", "REGION", "WALLET", "TOKEN"], scopeAuthorizations = []) {
    if (!this.connectedNetworkId) await this.connect();
    const challenge = await this.postJson("/v1/participants/challenge", {});
    const msg = canonicalJsonBytes({
      challenge_id: challenge.challenge_id,
      network_id: challenge.network_id,
      node_pubkey: this.identity.node_key.public_key_hex,
      nonce: challenge.nonce,
      participant_pubkey: this.identity.participant_key.public_key_hex,
      requested_scopes: scopes,
    });
    const participantSig = await signBrowserEd25519(this.identity.participant_key.private_key_hex, msg);
    const nodeSig = await signBrowserEd25519(this.identity.node_key.private_key_hex, msg);
    return this.postJson("/v1/participants/join", {
      challenge_id: challenge.challenge_id,
      participant_pubkey: this.identity.participant_key.public_key_hex,
      node_pubkey: this.identity.node_key.public_key_hex,
      display_name: this.identity.display_name,
      node_kind: "FULL_NODE",
      requested_scopes: scopes,
      advertised_addresses: [],
      participant_signature: participantSig,
      node_signature: nodeSig,
      scope_authorizations: scopeAuthorizations,
      challenge,
    });
  }

  async submitProgram(fileName, sourceBytes, modules = {}, executionParams = {}) {
    if (!this.connectedNetworkId) await this.connect();
    const networkId = this.resolvedNetworkId();
    const requestId = `req_${globalThis.crypto.randomUUID().replace(/-/g, "")}`;
    const nonce = await this.reserveNonce();
    const msg = canonicalJsonBytes(
      canonicalProgramSubmitObject({
        actorPubkey: this.identity.participant_key.public_key_hex,
        fileName,
        sourceBytes,
        modules,
        networkId,
        requestId,
        nonce,
        executionParams,
      }),
    );
    const signature = await signBrowserEd25519(this.identity.participant_key.private_key_hex, msg);
    return this.postJson("/v1/programs/submit", {
      file_name: fileName,
      source_bytes: sourceBytes,
      modules,
      actor_pubkey: this.identity.participant_key.public_key_hex,
      network_id: networkId,
      request_id: requestId,
      nonce,
      signature,
      execution_params: executionParams,
    });
  }

  async signWalletPop(walletId, participantIdentity, purpose, popNonce, authorizedKey, expiresAtMs = null) {
    if (!this.connectedNetworkId && !this.expectedNetworkId) await this.connect();
    const msg = canonicalJsonBytes(
      canonicalWalletPopObject({
        networkId: this.resolvedNetworkId(),
        walletId,
        participantIdentity,
        authorizedPubkey: authorizedKey.public_key_hex,
        purpose,
        nonce: popNonce,
        expiresAtMs,
      }),
    );
    return signBrowserEd25519(authorizedKey.private_key_hex, msg);
  }

  async signTransferApproval(tokenId, fromWalletId, toWalletId, amount, cosignerKey) {
    if (!this.connectedNetworkId && !this.expectedNetworkId) await this.connect();
    const msg = canonicalJsonBytes(
      canonicalTransferApprovalObject({
        networkId: this.resolvedNetworkId(),
        tokenId,
        fromWalletId,
        toWalletId,
        amount,
      }),
    );
    return signBrowserEd25519(cosignerKey.private_key_hex, msg);
  }

  updateWalletReceivePolicy(walletId, mode, allowedSenders = []) {
    return this.submitOperation({
      op: "UpdateWalletReceivePolicy",
      payload: {
        wallet_id: walletId,
        mode,
        allowed_senders: allowedSenders,
      },
    });
  }

  async submitOperation(operation) {
    const participant = this.identity.participant_key;
    return this.submitOperationAs(operation, {
      public_key_hex: participant.public_key_hex,
      sign: (messageBytes) => signBrowserEd25519(participant.private_key_hex, messageBytes),
    });
  }

  /** Submit an operation as an enrolled participant or agent. */
  async submitOperationAs(operation, signer) {
    if (!this.connectedNetworkId) await this.connect();
    const networkId = this.resolvedNetworkId();
    const actorPubkey = String(signer && signer.public_key_hex || "").trim().toLowerCase();
    if (!/^[0-9a-f]{64}$/.test(actorPubkey)) throw new Error("Operation signer must provide a 32-byte Ed25519 public key in hex");
    const requestId = "req_" + globalThis.crypto.randomUUID().replace(/-/g, "");
    const nonce = await this.reserveNonce(actorPubkey);
    const timestampMs = Date.now();
    const payloadHash = blake3Hex(canonicalJsonBytes(operation));
    const signingBytes = canonicalJsonBytes({
      actor_pubkey: actorPubkey,
      network_id: networkId,
      nonce,
      payload_hash: payloadHash,
      request_id: requestId,
      timestamp_ms: timestampMs,
    });
    let signature;
    if (typeof signer.sign === "function") signature = await signer.sign(signingBytes);
    else if (typeof signer.private_key_hex === "string") signature = await signBrowserEd25519(signer.private_key_hex, signingBytes);
    else throw new Error("Operation signer must provide sign(messageBytes) or private_key_hex");
    signature = String(signature).trim().toLowerCase();
    if (!/^[0-9a-f]{128}$/.test(signature)) throw new Error("Operation signer returned an invalid Ed25519 signature");
    return this.postJson("/v1/transactions", {
      request_id: requestId,
      network_id: networkId,
      actor_pubkey: actorPubkey,
      nonce,
      timestamp_ms: timestampMs,
      signature,
      operation,
    });
  }

  getNetworkInfo() { return this.getJson("/v1/network/info"); }
  getNetworkStatus() { return this.getJson("/v1/network/status"); }
  listNodes() { return this.getJson("/v1/nodes"); }
  getNodeDetails(nodeId) { return this.getJson(`/v1/nodes/${nodeId}`); }
  getExplorerNetwork() { return this.getJson("/v1/explorer/network"); }
  compileSource(fileName, sourceBytes, modules = {}) {
    return this.postJson("/v1/language/compile", { file_name: fileName, source_bytes: sourceBytes, modules });
  }
  getProgram(programId) { return this.getJson(`/v1/programs/${programId}`); }
  getProgramStatus(programId) { return this.getJson(`/v1/programs/${programId}/status`); }
  getTransaction(txId) { return this.getJson(`/v1/transactions/${txId}`); }
  listSpaces() { return this.getJson("/v1/spaces"); }
  listRegions() { return this.getJson("/v1/regions"); }
  listWallets() { return this.getJson("/v1/wallets"); }
  getWallet(walletId) { return this.getJson(`/v1/wallets/${walletId}`); }
  listTokens() { return this.getJson("/v1/tokens"); }
  getToken(tokenId) { return this.getJson(`/v1/tokens/${tokenId}`); }
  listContracts() { return this.getJson("/v1/contracts"); }
  getContract(contractId) { return this.getJson(`/v1/contracts/${contractId}`); }
  listLoans() { return this.getJson("/v1/loans"); }
  getLoan(loanId) { return this.getJson(`/v1/loans/${loanId}`); }
  getLedgerEvents() { return this.getJson("/v1/ledger/events"); }
  getLedgerProofs() { return this.getJson("/v1/ledger/proofs"); }
  verifyLedgerReplay() { return this.getJson("/v1/ledger/replay"); }
  verifyTokenSupply(tokenId) { return this.getJson(`/v1/tokens/${tokenId}/supply`); }
  getConsensusStatus() { return this.getJson("/v1/consensus/status"); }
  getEquivocations() { return this.getJson("/v1/consensus/equivocations"); }
  createSpace(name, visibility = "PUBLIC", ghost = false) {
    return this.submitOperation({ op: "CreateSpace", payload: { name, visibility, ghost } });
  }

  createRegion(spaceId, name, options = {}) {
    return this.submitOperation({
      op: "CreateRegion",
      payload: {
        space_id: spaceId,
        name,
        prefix: options.prefix ?? null,
        title: options.title ?? null,
        visibility: options.visibility ?? "PUBLIC",
        section: options.section ?? 1,
        ghost: options.ghost ?? false,
      },
    });
  }

  createEntity(entityId, entityType, name, parentEntityId = null, metadata = {}) {
    return this.submitOperation({
      op: "CreateEntity",
      payload: {
        entity_id: entityId,
        entity_type: entityType,
        name,
        parent_entity_id: parentEntityId,
        metadata,
      },
    });
  }

  updateEntityMetadata(entityId, metadata) {
    return this.submitOperation({
      op: "UpdateEntityMetadata",
      payload: { entity_id: entityId, metadata },
    });
  }

  executeEntityAction(entityId, action, args) {
    return this.submitOperation({
      op: "ExecuteEntityAction",
      payload: { entity_id: entityId, action, args },
    });
  }

  transferEntityOwnership(entityId, newOwner, newController) {
    return this.submitOperation({
      op: "TransferEntityOwnership",
      payload: {
        entity_id: entityId,
        new_owner: newOwner,
        new_controller: newController,
      },
    });
  }

  registerAgent(agentId, controller, metadata = {}) {
    return this.submitOperation({
      op: "RegisterAgent",
      payload: { agent_id: agentId, controller, metadata },
    });
  }

  enrollAgentKey(agentId, publicKeyHex, popNonce, popSignature) {
    return this.submitOperation({
      op: "EnrollAgentKey",
      payload: {
        agent_id: agentId,
        public_key_hex: publicKeyHex,
        pop_nonce: popNonce,
        pop_signature: popSignature,
      },
    });
  }

  rotateAgentKey(agentId, newPublicKeyHex, popNonce, popSignature) {
    return this.submitOperation({
      op: "RotateAgentKey",
      payload: {
        agent_id: agentId,
        new_public_key_hex: newPublicKeyHex,
        pop_nonce: popNonce,
        pop_signature: popSignature,
      },
    });
  }

  revokeAgent(agentId) {
    return this.submitOperation({ op: "RevokeAgent", payload: { agent_id: agentId } });
  }

  assignAgent(assignmentId, entityId, agentId, capabilityGrantIds = [], expiresAtMs = null) {
    return this.submitOperation({
      op: "AssignAgent",
      payload: {
        assignment_id: assignmentId,
        entity_id: entityId,
        agent_id: agentId,
        capability_grant_ids: [...new Set(capabilityGrantIds)].sort(),
        expires_at_ms: expiresAtMs,
      },
    });
  }

  updateAgentAssignment(assignmentId, capabilityGrantIds = [], expiresAtMs = null) {
    return this.submitOperation({
      op: "UpdateAgentAssignment",
      payload: {
        assignment_id: assignmentId,
        capability_grant_ids: [...new Set(capabilityGrantIds)].sort(),
        expires_at_ms: expiresAtMs,
      },
    });
  }

  revokeAgentAssignment(assignmentId) {
    return this.submitOperation({
      op: "RevokeAgentAssignment",
      payload: { assignment_id: assignmentId },
    });
  }

  grantCapability(grant) {
    if (!grant || !grant.constraints) throw new TypeError("capability grant and constraints are required");
    const rightOrder = new Map([["READ", 0], ["WRITE", 1], ["OWN", 2], ["ACT", 3]]);
    const rights = [...new Set(grant.rights ?? [])];
    if (rights.some((right) => !rightOrder.has(right))) throw new TypeError("unknown Web4 right");
    const maxAmount = grant.constraints.max_amount_per_operation;
    if (maxAmount !== undefined && maxAmount !== null && (!Number.isSafeInteger(maxAmount) || maxAmount < 0)) {
      throw new RangeError("max_amount_per_operation must be a non-negative safe integer in the JavaScript SDK");
    }
    const normalized = {
      ...grant,
      rights: rights.sort((a, b) => rightOrder.get(a) - rightOrder.get(b)),
      constraints: {
        ...grant.constraints,
        allowed_operations: [...new Set(grant.constraints.allowed_operations ?? [])].sort(),
      },
    };
    return this.submitOperation({ op: "GrantCapability", payload: { grant: normalized } });
  }

  revokeCapability(grantId) {
    return this.submitOperation({ op: "RevokeCapability", payload: { grant_id: grantId } });
  }

  migrateLegacyParticipant(participantId) {
    return this.submitOperation({
      op: "MigrateLegacyParticipant",
      payload: { participant_id: participantId },
    });
  }

  getWeb4Summary() {
    return this.getJson("/v1/web4/summary");
  }

  readWeb4Entity(entityId, signedReadRequest) {
    return this.postJson(
      `/v1/web4/read/entities/${encodeURIComponent(entityId)}`,
      signedReadRequest,
    );
  }

  readWeb4Person(personId, signedReadRequest) {
    return this.postJson(
      `/v1/web4/read/persons/${encodeURIComponent(personId)}`,
      signedReadRequest,
    );
  }

  createContract(name, regionId, rules, actions) {
    return this.submitOperation({ op: "CreateContract", payload: { name, region_id: regionId, rules, actions } });
  }
  executeContract(contractId, action, args = {}) {
    return this.submitOperation({ op: "ExecuteContract", payload: { contract_id: contractId, action, args } });
  }
  createLoan(name, tokenId, lenderWalletId, borrowerWalletId, principal, collateral, interestBps, maturityAtMs = null) {
    return this.submitOperation({
      op: "CreateLoan",
      payload: {
        name,
        token_id: tokenId,
        lender_wallet_id: lenderWalletId,
        borrower_wallet_id: borrowerWalletId,
        principal,
        collateral,
        interest_bps: interestBps,
        maturity_at_ms: maturityAtMs,
      },
    });
  }
  executeLoan(loanId, action, amount) {
    return this.submitOperation({ op: "ExecuteLoan", payload: { loan_id: loanId, action, amount } });
  }
  verifyReconstruction(entityKind, entityId) {
    return this.postJson("/v1/reconstruction/verify", { entity_kind: entityKind, entity_id: entityId });
  }

  async getJson(path) {
    const res = await fetch(`${this.baseUrl}${path}`);
    const body = await res.json();
    if (!res.ok) throw new Error(`HTTP ${res.status}: ${body.error ?? JSON.stringify(body)}`);
    return body;
  }

  async postJson(path, payload) {
    const res = await fetch(`${this.baseUrl}${path}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(payload),
    });
    const body = await res.json();
    if (!res.ok) throw new Error(`HTTP ${res.status}: ${body.error ?? JSON.stringify(body)}`);
    return body;
  }
}

export function canonicalAgentKeyEnrollmentObject({
  networkId,
  agentId,
  publicKeyHex,
  keyVersion,
  popNonce,
}) {
  return {
    agent_id: agentId,
    domain: "vnetwork/agent-key-enrollment/v1",
    key_version: keyVersion,
    network_id: networkId,
    pop_nonce: popNonce,
    public_key_hex: publicKeyHex,
  };
}

export function canonicalWeb4ReadObject({
  networkId,
  actorPubkey,
  resourceScope,
  timestampMs,
}) {
  return {
    actor_pubkey: actorPubkey,
    domain: "vnetwork/web4/read/v1",
    network_id: networkId,
    resource_scope: resourceScope,
    timestamp_ms: timestampMs,
  };
}
