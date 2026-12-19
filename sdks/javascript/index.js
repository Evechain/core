import crypto from "node:crypto";
import fs from "node:fs/promises";
import path from "node:path";
import os from "node:os";
import { blake3Hex } from "./blake3.js";
import { discoverNetwork } from "./network-discovery.js";
import { canonicalJsonBytes } from "./canonical.js";
import {
  ClientIdentity,
  COMPILER_VERSION,
  LANGUAGE_VERSION,
  PROTOCOL_VERSION,
  canonicalProgramSubmitObject,
  canonicalTransferApprovalObject,
  canonicalWalletPopObject,
  signEd25519,
} from "./crypto.js";

export * from "./blake3.js";
export * from "./canonical.js";
export * from "./crypto.js";
export * from "./network-discovery.js";

const IMPORT_RE = /^\s*import\s+"([^"]+)"(?:\s+(?:blake3|sha256)\s+"([^"]+)")?(?:\s+as\s+[A-Za-z0-9_]+)?\s*;/gm;
const MAX_IMPORT_MODULES = 64;

async function reserveDurableNonce(filePath, networkId, actorPubkey, minimumNextNonce, restrictDirectory) {
  const dir = path.dirname(filePath);
  await fs.mkdir(dir, { recursive: true, mode: 0o700 });
  if (restrictDirectory) await fs.chmod(dir, 0o700).catch(() => {});
  const lockPath = `${filePath}.lock`;
  let lockHandle = null;

  for (let attempt = 0; attempt < 400; attempt += 1) {
    try {
      lockHandle = await fs.open(lockPath, "wx", 0o600);
      await lockHandle.writeFile(JSON.stringify({ pid: process.pid, created_at_ms: Date.now() }));
      await lockHandle.sync();
      break;
    } catch (error) {
      if (error.code !== "EEXIST") throw error;
      try {
        const stat = await fs.stat(lockPath);
        if (Date.now() - stat.mtimeMs > 30_000) {
          let ownerPid = null;
          try {
            const owner = JSON.parse(await fs.readFile(lockPath, "utf8"));
            ownerPid = Number.isSafeInteger(owner.pid) ? owner.pid : null;
          } catch {}
          let ownerAlive = false;
          if (ownerPid !== null) {
            try {
              process.kill(ownerPid, 0);
              ownerAlive = true;
            } catch (probeError) {
              ownerAlive = probeError.code !== "ESRCH";
            }
          }
          if (!ownerAlive) {
            await fs.unlink(lockPath).catch(() => {});
            continue;
          }
        }
      } catch (statError) {
        if (statError.code === "ENOENT") continue;
      }
      await new Promise((resolve) => setTimeout(resolve, 25));
    }
  }
  if (!lockHandle) {
    throw new Error(`Timed out acquiring durable nonce lock ${lockPath}; refusing to risk nonce reuse`);
  }

  try {
    let current = minimumNextNonce;
    try {
      const stored = JSON.parse(await fs.readFile(filePath, "utf8"));
      if (
        stored.version !== 1 ||
        stored.network_id !== networkId ||
        stored.actor_pubkey !== actorPubkey ||
        !Number.isSafeInteger(stored.next_nonce) ||
        stored.next_nonce < 1
      ) {
        throw new Error(`Invalid or mismatched durable nonce state at ${filePath}`);
      }
      current = Math.max(current, stored.next_nonce);
    } catch (error) {
      if (error.code !== "ENOENT") throw error;
    }

    if (!Number.isSafeInteger(current) || current < 1 || current >= Number.MAX_SAFE_INTEGER) {
      throw new Error("Request nonce exhausted JavaScript's safe integer range");
    }
    const nextNonce = current + 1;
    const tempPath = `${filePath}.tmp-${process.pid}-${crypto.randomUUID()}`;
    const tempHandle = await fs.open(tempPath, "wx", 0o600);
    try {
      await tempHandle.writeFile(JSON.stringify({
        version: 1,
        network_id: networkId,
        actor_pubkey: actorPubkey,
        next_nonce: nextNonce,
      }) + "\n");
      await tempHandle.sync();
    } finally {
      await tempHandle.close();
    }
    await fs.rename(tempPath, filePath);
    await fs.chmod(filePath, 0o600).catch(() => {});
    return current;
  } finally {
    await lockHandle.close();
    await fs.unlink(lockPath).catch(() => {});
  }
}


export async function loadModulesForSource(sourceBytes, baseDir) {
  const realBase = await fs.realpath(baseDir);
  const modules = {};
  const queue = [sourceBytes];
  while (queue.length > 0) {
    const current = queue.pop();
    IMPORT_RE.lastIndex = 0;
    let match;
    while ((match = IMPORT_RE.exec(current)) !== null) {
      const importPath = match[1].trim();
      if (
        !importPath ||
        importPath.includes("\\") ||
        path.isAbsolute(importPath) ||
        importPath.split("/").some((seg) => seg === "..")
      ) {
        throw new Error(`Unsafe module import path: ${importPath}`);
      }
      if (!(importPath in modules)) {
        if (Object.keys(modules).length >= MAX_IMPORT_MODULES) {
          throw new Error(`Imported module count exceeded limit (${MAX_IMPORT_MODULES})`);
        }
        const candidate = path.resolve(realBase, importPath);
        if (candidate !== realBase && !candidate.startsWith(realBase + path.sep)) {
          throw new Error(`Module import path escapes base directory: ${importPath}`);
        }
        const realTarget = await fs.realpath(candidate);
        if (realTarget !== realBase && !realTarget.startsWith(realBase + path.sep)) {
          throw new Error(`Module import symlink escapes base directory: ${importPath}`);
        }
        const content = await fs.readFile(realTarget, "utf8");
        modules[importPath] = content;
        queue.push(content);
      }
    }
  }
  return modules;
}

export class EvechainClient {
  static async fromDiscovery(identity, options, nonceStorePath = null) {
    const network = await discoverNetwork(options);
    const client = new EvechainClient(network.base_url, identity, network.network_id, nonceStorePath);
    return { client, network };
  }

  constructor(baseUrl, identity, expectedNetworkId = null, nonceStorePath = null) {
    this.baseUrl = baseUrl.replace(/\/+$/, "");
    this.identity = identity;
    this.expectedNetworkId = expectedNetworkId;
    this.connectedNetworkId = null;
    this.nonce = 1;
    this.nonceStorePath = nonceStorePath;
  }

  async reserveNonce(actorPubkey = this.identity.participant_key.public_key_hex) {
    const networkId = this.resolvedNetworkId();
    actorPubkey = String(actorPubkey).trim().toLowerCase();
    if (!/^[0-9a-f]{64}$/.test(actorPubkey)) throw new Error("Nonce actor must be a 32-byte Ed25519 public key in hex");
    const key = crypto.createHash("sha256").update(networkId + "::" + actorPubkey).digest("hex");
    const useDefaultStore = !this.nonceStorePath;
    let storePath = this.nonceStorePath || path.join(os.homedir(), ".evechain", "nonces", key + ".json");
    if (this.nonceStorePath && actorPubkey !== this.identity.participant_key.public_key_hex.toLowerCase()) {
      storePath = this.nonceStorePath + "." + key.slice(0, 16) + ".json";
    }
    const isParticipant = actorPubkey === this.identity.participant_key.public_key_hex.toLowerCase();
    const minimumNextNonce = isParticipant ? this.nonce : 1;
    const reserved = await reserveDurableNonce(storePath, networkId, actorPubkey, minimumNextNonce, useDefaultStore);
    if (isParticipant) this.nonce = reserved + 1;
    return reserved;
  }

  async connect() {
    const info = await this.getJson("/v1/network/info");
    if (info.protocol_version !== PROTOCOL_VERSION) {
      throw new Error(`Protocol mismatch: remote ${info.protocol_version} != ${PROTOCOL_VERSION}`);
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
    const participantSig = signEd25519(this.identity.participant_key.private_key_hex, msg);
    const nodeSig = signEd25519(this.identity.node_key.private_key_hex, msg);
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

  async participantStatus(participantId = this.identity.participant_id) {
    return this.getJson(`/v1/participants/${participantId}/scope`);
  }

  async loadModulesForSource(sourceBytes, baseDir) {
    return loadModulesForSource(sourceBytes, baseDir);
  }

  async compileSource(fileName, sourceBytes, modules = {}) {
    return this.postJson("/v1/language/compile", {
      file_name: fileName,
      source_bytes: sourceBytes,
      modules,
    });
  }

  async submitVxFile(filePath, executionParams = {}) {
    const abs = path.resolve(filePath);
    const sourceBytes = await fs.readFile(abs, "utf8");
    const modules = await this.loadModulesForSource(sourceBytes, path.dirname(abs));
    return this.submitProgram(path.basename(abs), sourceBytes, modules, executionParams);
  }

  async submitProgram(fileName, sourceBytes, modules = {}, executionParams = {}) {
    if (!this.connectedNetworkId) await this.connect();
    const networkId = this.resolvedNetworkId();
    const requestId = `req_${crypto.randomUUID().replace(/-/g, "")}`;
    const nonce = await this.reserveNonce();
    const signingObj = canonicalProgramSubmitObject({
      actorPubkey: this.identity.participant_key.public_key_hex,
      fileName,
      sourceBytes,
      modules,
      networkId,
      requestId,
      nonce,
      executionParams,
    });
    const signingBytes = canonicalJsonBytes(signingObj);
    const signature = signEd25519(this.identity.participant_key.private_key_hex, signingBytes);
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

  signWalletPop(walletId, participantIdentity, purpose, popNonce, authorizedKey, expiresAtMs = null) {
    const networkId = this.resolvedNetworkId();
    const msg = canonicalJsonBytes(
      canonicalWalletPopObject({
        networkId,
        walletId,
        participantIdentity,
        authorizedPubkey: authorizedKey.public_key_hex,
        purpose,
        nonce: popNonce,
        expiresAtMs,
      }),
    );
    return signEd25519(authorizedKey.private_key_hex, msg);
  }

  signTransferApproval(tokenId, fromWalletId, toWalletId, amount, cosignerKey) {
    const networkId = this.resolvedNetworkId();
    const msg = canonicalJsonBytes(
      canonicalTransferApprovalObject({
        networkId,
        tokenId,
        fromWalletId,
        toWalletId,
        amount,
      }),
    );
    return signEd25519(cosignerKey.private_key_hex, msg);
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

  /** Submit the node-key-signed liveness proof for this participant's enrolled node. */
  nodeHeartbeat(nodeId, syncHeight, nodeSignature) {
    return this.submitOperation({
      op: "NodeHeartbeat",
      payload: {
        node_id: nodeId,
        sync_height: syncHeight,
        node_signature: nodeSignature,
      },
    });
  }

  async submitOperation(operation) {
    const participant = this.identity.participant_key;
    return this.submitOperationAs(operation, {
      public_key_hex: participant.public_key_hex,
      sign: (messageBytes) => signEd25519(participant.private_key_hex, messageBytes),
    });
  }

  /** Submit an operation as an enrolled participant or agent. */
  async submitOperationAs(operation, signer) {
    if (!this.connectedNetworkId) await this.connect();
    const networkId = this.resolvedNetworkId();
    const actorPubkey = String(signer && signer.public_key_hex || "").trim().toLowerCase();
    if (!/^[0-9a-f]{64}$/.test(actorPubkey)) throw new Error("Operation signer must provide a 32-byte Ed25519 public key in hex");
    const requestId = "req_" + crypto.randomUUID().replace(/-/g, "");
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
    else if (typeof signer.private_key_hex === "string") signature = signEd25519(signer.private_key_hex, signingBytes);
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

  getIpfsStorageStatus() {
    return this.getJson("/v1/storage/ipfs/status");
  }

  /**
   * Upload from a trusted Node.js environment. Never expose the upload token
   * in a browser bundle or public client code.
   */
  async uploadIpfsContent(content, uploadToken) {
    if (typeof uploadToken !== "string" || uploadToken.trim().length < 32) {
      throw new Error("An IPFS upload token of at least 32 characters is required");
    }
    const bytes = content instanceof Uint8Array ? content : new Uint8Array(content);
    if (bytes.byteLength === 0) throw new Error("IPFS content cannot be empty");
    const response = await fetch(this.baseUrl + "/v1/storage/ipfs", {
      method: "POST",
      redirect: "error",
      headers: {
        "content-type": "application/octet-stream",
        authorization: "Bearer " + uploadToken.trim(),
      },
      body: Buffer.from(bytes),
    });
    const body = await response.json().catch(() => ({}));
    if (!response.ok) {
      throw new Error("HTTP " + response.status + ": " + (body.error || body.code || "IPFS upload failed"));
    }
    return body;
  }

  async getIpfsContent(cid) {
    if (typeof cid !== "string" || !/^b[a-z2-7]{31,127}$/.test(cid)) {
      throw new Error("Expected a CIDv1 base32 content identifier");
    }
    const response = await fetch(this.baseUrl + "/v1/storage/ipfs/" + encodeURIComponent(cid), {
      redirect: "error",
      cache: "no-store",
    });
    if (!response.ok) {
      const body = await response.json().catch(() => ({}));
      throw new Error("HTTP " + response.status + ": " + (body.error || body.code || "IPFS retrieval failed"));
    }
    return new Uint8Array(await response.arrayBuffer());
  }

  getNetworkInfo() { return this.getJson("/v1/network/info"); }
  getNetworkStatus() { return this.getJson("/v1/network/status"); }
  listNodes() { return this.getJson("/v1/nodes"); }
  getNodeDetails(nodeId) { return this.getJson(`/v1/nodes/${nodeId}`); }
  getExplorerNetwork() { return this.getJson("/v1/explorer/network"); }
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
  getLedgerEvents(limit = 100, offset = 0) {
    if (!Number.isInteger(limit) || limit < 1 || limit > 1000) {
      throw new RangeError("ledger event page limit must be between 1 and 1000");
    }
    if (!Number.isSafeInteger(offset) || offset < 0) {
      throw new RangeError("ledger event page offset must be a non-negative safe integer");
    }
    return this.getJson(`/v1/ledger/events?limit=${limit}&offset=${offset}`);
  }
  getLedgerProofs() { return this.getJson("/v1/ledger/proofs"); }
  verifyLedgerReplay() { return this.getJson("/v1/ledger/replay"); }
  verifyTokenSupply(tokenId) { return this.getJson(`/v1/tokens/${tokenId}/supply`); }
  getConsensusStatus() { return this.getJson("/v1/consensus/status"); }
  getEquivocations() { return this.getJson("/v1/consensus/equivocations"); }

  createSpace(name, visibility = "PUBLIC", ghost = false) {
    return this.submitOperation({
      op: "CreateSpace",
      payload: { name, visibility, ghost },
    });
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

  listDeEcoEconomies() { return this.getJson("/v1/deeco"); }
  getDeEcoEconomy(economyId) {
    return this.getJson("/v1/deeco/" + encodeURIComponent(economyId));
  }
  getDeEcoMacroReport(economyId) {
    return this.getJson("/v1/deeco/" + encodeURIComponent(economyId) + "/report");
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
    return this.submitOperation({
      op: "CreateContract",
      payload: { name, region_id: regionId, rules, actions },
    });
  }

  executeContract(contractId, action, args = {}) {
    return this.submitOperation({
      op: "ExecuteContract",
      payload: { contract_id: contractId, action, args },
    });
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
    return this.submitOperation({
      op: "ExecuteLoan",
      payload: { loan_id: loanId, action, amount },
    });
  }

  verifyReconstruction(entityKind, entityId) {
    return this.postJson("/v1/reconstruction/verify", {
      entity_kind: entityKind,
      entity_id: entityId,
    });
  }

  subscribeEvents(onEvent) {
    const wsUrl = this.baseUrl.replace(/^https:\/\//, "wss://").replace(/^http:\/\//, "ws://") + "/v1/ws";
    const ws = new WebSocket(wsUrl);
    ws.addEventListener("message", (evt) => {
      try {
        onEvent(JSON.parse(String(evt.data)));
      } catch {
        // ignore non-json frames
      }
    });
    return ws;
  }

  async getJson(endpointPath) {
    const res = await fetch(`${this.baseUrl}${endpointPath}`);
    const body = await res.json();
    if (!res.ok) {
      throw new Error(`HTTP ${res.status}: ${body.error ?? JSON.stringify(body)}`);
    }
    return body;
  }

  async postJson(endpointPath, payload) {
    const res = await fetch(`${this.baseUrl}${endpointPath}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(payload),
    });
    const body = await res.json();
    if (!res.ok) {
      throw new Error(`HTTP ${res.status}: ${body.error ?? JSON.stringify(body)}`);
    }
    return body;
  }
}

export { ClientIdentity };
