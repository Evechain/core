import "server-only";
import * as ed from "@noble/ed25519";
import { blake3 } from "@noble/hashes/blake3.js";
export {
  disconnectedStatusDto,
  mapNetworkSnapshotToWorkbenchProps,
  type WorkbenchInitialProps,
} from "./snapshot-mapper.ts";

export type ExplorerNetworkProfile = "BETA" | "LIVE";

function hasControlCharacters(value: string): boolean {
  for (let index = 0; index < value.length; index += 1) {
    if (value.charCodeAt(index) <= 0x1f) return true;
  }
  return false;
}

type JsonRecord = Record<string, unknown>;
type TrustedSigner = {
  signer_id: string;
  node_id: string;
  signer_pubkey_hex: string;
  weight: number;
  active: boolean;
  joined_epoch: number;
};
type RpcEndpoint = {
  url: string;
  operator_id: string;
  node_id: string;
  peer_id: string;
};
type NetworkManifest = {
  manifest_version: number;
  profile: ExplorerNetworkProfile;
  network_id: string;
  genesis_commitment: string;
  protocol_version: string;
  signer_epoch: number;
  signer_set_hash: string;
  quorum_threshold_bps: number;
  sequence: number;
  previous_manifest_hash: string | null;
  issued_at_ms: number;
  expires_at_ms: number;
  rpc_endpoints: RpcEndpoint[];
  bootstrap_peers: string[];
  signatures: Array<{ signer_id: string; signature: string }>;
};

type VerifiedManifest = {
  manifest: NetworkManifest;
  hash: string;
  trustedSigners: TrustedSigner[];
};

type VerifiedProvider = {
  endpoint: string;
  descriptor: RpcEndpoint;
  info: JsonRecord;
  status: JsonRecord;
  consensus: JsonRecord;
  behind: boolean;
  highestObservedHeight: number;
};

const encoder = new TextEncoder();
const PROTOCOL_VERSION = "vector-network/2.2.0";
const MANIFEST_DOMAIN = "evechain/network-manifest/v2";
const BFT_QUORUM_BPS = 6667;
const MANIFEST_MAX_AGE_MS = 31 * 24 * 60 * 60 * 1000;

export function parseExplorerNetworkProfile(value: string | null | undefined): ExplorerNetworkProfile {
  return String(value ?? "BETA").trim().toUpperCase() === "LIVE" ? "LIVE" : "BETA";
}

function envName(profile: ExplorerNetworkProfile, suffix: string): string {
  return "EVECHAIN_" + profile + "_" + suffix;
}

function configuredNetworkValue(profile: ExplorerNetworkProfile, suffix: string): string | undefined {
  const value = process.env[envName(profile, suffix)]?.trim();
  return value && value !== "null" && value !== "undefined" ? value : undefined;
}

/**
 * These URLs are discovery starting points only. They are not trusted RPC
 * authorities; providers are taken from a quorum-signed manifest.
 */
export function getNetworkApiCandidates(profile: ExplorerNetworkProfile = "BETA"): string[] {
  const prefix = "EVECHAIN_" + profile;
  const many = process.env[prefix + "_API_URLS"]?.split(/[;,\s]+/).map(v => v.trim()).filter(Boolean) ?? [];
  const single = process.env[prefix + "_API_URL"]?.trim();
  const values = [...many, ...(single ? [single] : [])]
    .filter(v => v !== "null" && v !== "undefined")
    .map(v => v.replace(/\/+$/, ""));
  if (process.env.NODE_ENV === "development" && values.length === 0) {
    const local = process.env.EVECHAIN_API_URL?.trim();
    values.push((local && local !== "null" && local !== "undefined" ? local : "http://127.0.0.1:8080").replace(/\/+$/, ""));
  }
  return [...new Set(values)];
}

/** Compatibility helper for callers that need to display configured discovery seeds. */
export function getNetworkApiUrl(profile: ExplorerNetworkProfile = "BETA"): string | null {
  return getNetworkApiCandidates(profile)[0] ?? null;
}

function sortJson(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(sortJson);
  if (value !== null && typeof value === "object") {
    const input = value as Record<string, unknown>;
    const output: Record<string, unknown> = {};
    for (const key of Object.keys(input).sort()) output[key] = sortJson(input[key]);
    return output;
  }
  return value;
}

function canonicalJsonBytes(value: unknown): Uint8Array {
  return encoder.encode(JSON.stringify(sortJson(value)));
}

function bytesToHex(bytes: Uint8Array): string {
  return Array.from(bytes, value => value.toString(16).padStart(2, "0")).join("");
}

function hexToBytes(hex: string, expectedBytes: number): Uint8Array {
  if (!new RegExp("^[0-9a-fA-F]{" + (expectedBytes * 2) + "}$").test(hex)) {
    throw new Error("Invalid hexadecimal field length");
  }
  const output = new Uint8Array(expectedBytes);
  for (let i = 0; i < expectedBytes; i += 1) {
    output[i] = Number.parseInt(hex.slice(i * 2, i * 2 + 2), 16);
  }
  return output;
}

function blake3Hex(bytes: Uint8Array): string {
  return bytesToHex(blake3(bytes));
}

function asRecord(value: unknown): JsonRecord {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? value as JsonRecord
    : {};
}

function parsePositiveInteger(value: string | undefined, fallback: number): number | null {
  if (value === undefined || value === "") return fallback;
  const parsed = Number(value);
  return Number.isSafeInteger(parsed) && parsed > 0 ? parsed : null;
}

function parseTrustedSigners(profile: ExplorerNetworkProfile): TrustedSigner[] {
  const raw = configuredNetworkValue(profile, "TRUSTED_SIGNERS_JSON");
  if (!raw) throw new Error(profile + " trusted signer set is not configured");
  const parsed: unknown = JSON.parse(raw);
  if (!Array.isArray(parsed) || parsed.length < 4) {
    throw new Error(profile + " trusted signer set must contain at least four signers");
  }
  const seenIds = new Set<string>();
  const seenNodes = new Set<string>();
  const seenKeys = new Set<string>();
  const signers: TrustedSigner[] = [];
  for (const value of parsed) {
    const item = asRecord(value);
    const signerId = String(item.signer_id ?? "");
    const nodeId = String(item.node_id ?? "");
    const publicKey = String(item.signer_pubkey_hex ?? "").toLowerCase();
    const weight = Number(item.weight);
    const active = item.active === true;
    const joinedEpoch = Number(item.joined_epoch);
    if (!signerId || !nodeId || !/^[0-9a-f]{64}$/.test(publicKey)
      || !Number.isSafeInteger(weight) || weight < 0
      || !Number.isSafeInteger(joinedEpoch) || joinedEpoch < 1
      || seenIds.has(signerId) || seenNodes.has(nodeId) || seenKeys.has(publicKey)) {
      throw new Error("Configured trusted signer set contains invalid or duplicate signer metadata");
    }
    seenIds.add(signerId);
    seenNodes.add(nodeId);
    seenKeys.add(publicKey);
    signers.push({
      signer_id: signerId,
      node_id: nodeId,
      signer_pubkey_hex: publicKey,
      weight,
      active,
      joined_epoch: joinedEpoch,
    });
  }
  const activeWeight = signers.filter(s => s.active).reduce((sum, s) => sum + s.weight, 0);
  if (!Number.isSafeInteger(activeWeight) || activeWeight <= 0
    || signers.filter(s => s.active && s.weight > 0).length < 4) {
    throw new Error("Trusted signer set has fewer than four active, positively weighted signers");
  }
  return signers;
}

function isPrivateOrReservedHost(hostInput: string): boolean {
  const host = hostInput.toLowerCase().replace(/^\[|\]$/g, "");
  if (host === "localhost" || host.endsWith(".localhost") || host.endsWith(".local")
    || host.endsWith(".internal") || host.endsWith(".onion")) return true;
  if (host.includes(":")) {
    return host === "::" || host === "::1" || host.startsWith("fc")
      || host.startsWith("fd") || /^fe[89ab]/.test(host) || host.startsWith("ff");
  }
  if (/^\d{1,3}(?:\.\d{1,3}){3}$/.test(host)) {
    const octets = host.split(".").map(Number);
    if (octets.some(n => n < 0 || n > 255)) return true;
    const [a, b, c] = octets;
    return a === 0 || a === 10 || a === 127 || a >= 224
      || (a === 169 && b === 254)
      || (a === 172 && b >= 16 && b <= 31)
      || (a === 192 && b === 168)
      || (a === 100 && b >= 64 && b <= 127)
      || (a === 192 && b === 0 && (c === 0 || c === 2))
      || (a === 198 && (b === 18 || b === 19 || b === 51))
      || (a === 203 && b === 0 && c === 113);
  }
  return false;
}

function safeManifestSource(raw: string): string | null {
  try {
    const url = new URL(raw);
    if (url.protocol !== "https:" || url.username || url.password || url.hash
      || isPrivateOrReservedHost(url.hostname)) return null;
    return url.toString();
  } catch {
    return null;
  }
}

function safeRpcEndpoint(raw: string, allowedHosts: Set<string>): string | null {
  try {
    const url = new URL(raw);
    const host = url.hostname.toLowerCase();
    if (url.protocol !== "https:" || url.username || url.password || url.hash || url.search
      || (url.pathname !== "" && url.pathname !== "/")
      || isPrivateOrReservedHost(host)
      || !allowedHosts.has(host)) return null;
    return url.origin;
  } catch {
    return null;
  }
}

function parseRpcAllowedHosts(profile: ExplorerNetworkProfile): Set<string> {
  const raw = configuredNetworkValue(profile, "RPC_ALLOWED_HOSTS");
  if (!raw) throw new Error(profile + " RPC host allow-list is not configured");
  const hosts = raw.split(/[;,\s]+/).map(value => value.trim().toLowerCase()).filter(Boolean);
  if (hosts.some(host => host.includes("/") || host.includes(":") || isPrivateOrReservedHost(host))) {
    throw new Error("RPC allowed-host entries must be public DNS hostnames without ports");
  }
  return new Set(hosts);
}

async function fetchJson(url: string, timeoutMs = 5000): Promise<JsonRecord> {
  const response = await fetch(url, {
    headers: { Accept: "application/json" },
    cache: "no-store",
    redirect: "error",
    signal: AbortSignal.timeout(timeoutMs),
  });
  if (!response.ok) throw new Error("HTTP " + response.status);
  const value: unknown = await response.json();
  const record = asRecord(value);
  if (Object.keys(record).length === 0) throw new Error("empty or invalid JSON response");
  return record;
}

function validateManifestShape(value: unknown): NetworkManifest {
  const item = asRecord(value);
  if (item.manifest_version !== 2
    || (item.profile !== "BETA" && item.profile !== "LIVE")
    || typeof item.network_id !== "string"
    || typeof item.genesis_commitment !== "string"
    || typeof item.protocol_version !== "string"
    || !Number.isSafeInteger(item.signer_epoch)
    || typeof item.signer_set_hash !== "string"
    || !Number.isSafeInteger(item.quorum_threshold_bps)
    || Number(item.quorum_threshold_bps) < BFT_QUORUM_BPS || Number(item.quorum_threshold_bps) > 10000
    || !Number.isSafeInteger(item.sequence)
    || !(item.previous_manifest_hash === null || typeof item.previous_manifest_hash === "string")
    || !Number.isSafeInteger(item.issued_at_ms)
    || !Number.isSafeInteger(item.expires_at_ms)
    || !Array.isArray(item.rpc_endpoints)
    || !Array.isArray(item.bootstrap_peers)
    || !Array.isArray(item.signatures)) {
    throw new Error("Network manifest has an invalid structure");
  }
  return item as unknown as NetworkManifest;
}

export async function verifyNetworkManifestDocument(
  value: unknown,
  profile: ExplorerNetworkProfile,
): Promise<VerifiedManifest> {
  const manifest = validateManifestShape(value);
  const expectedNetworkId = configuredNetworkValue(profile, "EXPECTED_NETWORK_ID");
  const expectedGenesis = configuredNetworkValue(profile, "EXPECTED_GENESIS_COMMITMENT")?.toLowerCase();
  const expectedProtocol = configuredNetworkValue(profile, "EXPECTED_PROTOCOL_VERSION") ?? PROTOCOL_VERSION;
  const expectedEpoch = parsePositiveInteger(configuredNetworkValue(profile, "EXPECTED_SIGNER_EPOCH"), 1);
  const expectedSequence = parsePositiveInteger(configuredNetworkValue(profile, "EXPECTED_MANIFEST_SEQUENCE"), 1);
  const expectedPreviousHash = configuredNetworkValue(profile, "EXPECTED_PREVIOUS_MANIFEST_HASH")?.toLowerCase();
  const expectedQuorum = parsePositiveInteger(configuredNetworkValue(profile, "EXPECTED_QUORUM_THRESHOLD_BPS"), BFT_QUORUM_BPS);

  if (!expectedNetworkId || !expectedGenesis || !/^[0-9a-f]{64}$/.test(expectedGenesis)) {
    throw new Error(profile + " expected network ID and independently pinned genesis commitment are required");
  }
  if (expectedEpoch === null || expectedSequence === null || expectedQuorum === null
    || expectedQuorum < BFT_QUORUM_BPS || expectedQuorum > 10000) {
    throw new Error(profile + " trusted signer epoch or expected manifest sequence is invalid");
  }
  if (manifest.profile !== profile || manifest.network_id !== expectedNetworkId
    || manifest.genesis_commitment.toLowerCase() !== expectedGenesis
    || manifest.protocol_version !== expectedProtocol
    || manifest.signer_epoch !== expectedEpoch
    || manifest.quorum_threshold_bps !== expectedQuorum) {
    throw new Error("Manifest profile, network ID, genesis, protocol or signer epoch does not match the trusted identity");
  }
  if (manifest.sequence !== expectedSequence) {
    throw new Error("Manifest sequence does not match the independently pinned expected sequence");
  }
  if (manifest.sequence === 1 && manifest.previous_manifest_hash !== null) {
    throw new Error("Initial manifest must not reference a previous manifest");
  }
  if (manifest.sequence > 1 && (!expectedPreviousHash
    || manifest.previous_manifest_hash?.toLowerCase() !== expectedPreviousHash
    || !/^[0-9a-f]{64}$/.test(expectedPreviousHash))) {
    throw new Error("Manifest previous hash does not match the independently pinned predecessor");
  }

  const now = Date.now();
  if (manifest.issued_at_ms > now || manifest.expires_at_ms <= now
    || manifest.expires_at_ms <= manifest.issued_at_ms
    || manifest.expires_at_ms - manifest.issued_at_ms > MANIFEST_MAX_AGE_MS) {
    throw new Error("Manifest validity window is expired, future-dated or longer than 31 days");
  }

  const trustedSigners = parseTrustedSigners(profile);
  const signerSetHash = blake3Hex(canonicalJsonBytes(
    [...trustedSigners].sort((a, b) => a.signer_id.localeCompare(b.signer_id)),
  ));
  if (signerSetHash !== manifest.signer_set_hash.toLowerCase()) {
    throw new Error("Manifest signer-set hash does not match the independently pinned signer set");
  }

  if (manifest.rpc_endpoints.length < 2) throw new Error("Manifest requires at least two independent RPC providers");
  const allowedHosts = parseRpcAllowedHosts(profile);
  const urls = new Set<string>();
  const nodeIds = new Set<string>();
  const peerIds = new Set<string>();
  const operatorIds = new Set<string>();
  for (const descriptor of manifest.rpc_endpoints) {
    if (!descriptor || typeof descriptor.url !== "string"
      || typeof descriptor.operator_id !== "string" || !descriptor.operator_id.trim()
      || typeof descriptor.node_id !== "string" || !descriptor.node_id.trim()
      || typeof descriptor.peer_id !== "string" || !descriptor.peer_id.trim()) {
      throw new Error("Manifest RPC provider metadata is incomplete");
    }
    const endpoint = safeRpcEndpoint(descriptor.url, allowedHosts);
    if (!endpoint || urls.has(endpoint) || nodeIds.has(descriptor.node_id)
      || peerIds.has(descriptor.peer_id) || operatorIds.has(descriptor.operator_id)) {
      throw new Error("Manifest contains an unsafe or duplicate RPC provider URL, node ID or peer ID");
    }
    urls.add(endpoint);
    nodeIds.add(descriptor.node_id);
    peerIds.add(descriptor.peer_id);
    operatorIds.add(descriptor.operator_id);
  }
  if (manifest.bootstrap_peers.length < 2) {
    throw new Error("Manifest requires at least two independent bootstrap peers");
  }
  if (manifest.bootstrap_peers.some(peer => typeof peer !== "string" || !peer.startsWith("/")
    || hasControlCharacters(peer))
    || new Set(manifest.bootstrap_peers).size !== manifest.bootstrap_peers.length) {
    throw new Error("Manifest bootstrap peer list is malformed or contains duplicates");
  }

  const unsigned = { ...manifest, signatures: [] };
  const payload = canonicalJsonBytes({ domain: MANIFEST_DOMAIN, manifest: unsigned });
  const seenSigners = new Set<string>();
  let signedWeight = 0;
  const byId = new Map(trustedSigners.map(signer => [signer.signer_id, signer]));
  for (const entry of manifest.signatures) {
    if (!entry || typeof entry.signer_id !== "string" || typeof entry.signature !== "string"
      || seenSigners.has(entry.signer_id)) {
      throw new Error("Manifest contains malformed or duplicate signer entries");
    }
    const signer = byId.get(entry.signer_id);
    if (!signer || !signer.active || signer.weight <= 0) {
      throw new Error("Manifest signature is not from an active trusted signer");
    }
    let valid = false;
    try {
      valid = await ed.verifyAsync(
        hexToBytes(entry.signature, 64),
        payload,
        hexToBytes(signer.signer_pubkey_hex, 32),
      );
    } catch {
      valid = false;
    }
    if (!valid) throw new Error("Manifest contains an invalid Ed25519 signature");
    seenSigners.add(entry.signer_id);
    signedWeight += signer.weight;
  }
  const totalWeight = trustedSigners.filter(signer => signer.active).reduce((sum, signer) => sum + signer.weight, 0);
  if (!Number.isSafeInteger(signedWeight) || totalWeight <= 0
    || signedWeight * 10000 < totalWeight * manifest.quorum_threshold_bps) {
    throw new Error("Manifest does not meet the active signer quorum");
  }

  return {
    manifest,
    hash: blake3Hex(canonicalJsonBytes(manifest)),
    trustedSigners,
  };
}

async function discoverSignedManifest(profile: ExplorerNetworkProfile): Promise<VerifiedManifest> {
  const configuredSources = configuredNetworkValue(profile, "MANIFEST_URLS")
    ?.split(/[;,\s]+/).map(value => value.trim()).filter(Boolean) ?? [];
  const sources = configuredSources.length > 0
    ? configuredSources
    : getNetworkApiCandidates(profile).map(endpoint => endpoint + "/v1/network/manifest");
  if (sources.length === 0) throw new Error(profile + " signed manifest sources are not configured");

  const results = await Promise.all(sources.map(async raw => {
    const source = safeManifestSource(raw);
    if (!source) return { valid: null as VerifiedManifest | null, error: "unsafe manifest source URL" };
    try {
      const document = await fetchJson(source, 5000);
      return {
        valid: await verifyNetworkManifestDocument(document, profile),
        error: null as string | null,
      };
    } catch (error) {
      return { valid: null as VerifiedManifest | null, error: error instanceof Error ? error.message : String(error) };
    }
  }));
  const valid = results.flatMap(result => result.valid ? [result.valid] : []);
  if (valid.length === 0) {
    const errors = results.map(result => result.error).filter(Boolean).join("; ");
    throw new Error("No independently verifiable " + profile + " manifest is available. " + errors);
  }
  const hashes = new Set(valid.map(result => result.hash));
  if (hashes.size !== 1) {
    throw new Error("Conflicting quorum-signed manifests were returned for the same pinned sequence");
  }
  return valid[0];
}

async function verifyEndpointIdentity(
  descriptor: RpcEndpoint,
  manifest: NetworkManifest,
  profile: ExplorerNetworkProfile,
): Promise<{ provider: VerifiedProvider | null; reason?: string }> {
  const allowedHosts = parseRpcAllowedHosts(profile);
  const endpoint = safeRpcEndpoint(descriptor.url, allowedHosts);
  if (!endpoint) return { provider: null, reason: "RPC URL is not allow-listed or is unsafe" };
  try {
    const [info, status, consensus] = await Promise.all([
      fetchJson(endpoint + "/v1/network/info", 4000),
      fetchJson(endpoint + "/v1/network/status", 4000),
      fetchJson(endpoint + "/v1/consensus/status", 4000),
    ]);
    const matchesIdentity = (record: JsonRecord) =>
      String(record.profile ?? "").toUpperCase() === profile
      && String(record.network_id ?? "") === manifest.network_id
      && String(record.genesis_commitment ?? "").toLowerCase() === manifest.genesis_commitment.toLowerCase()
      && String(record.protocol_version ?? "") === manifest.protocol_version;
    if (!matchesIdentity(info) || !matchesIdentity(status) || !matchesIdentity(consensus)) {
      return { provider: null, reason: "node API identity mismatch" };
    }
    if (String(info.node_id ?? "") !== descriptor.node_id
      || String(info.peer_id ?? "") !== descriptor.peer_id) {
      return { provider: null, reason: "node or libp2p peer ID does not match signed manifest" };
    }
    if (Number(info.quorum_threshold_bps) !== manifest.quorum_threshold_bps
      || Number(consensus.quorum_threshold_bps ?? info.quorum_threshold_bps) !== manifest.quorum_threshold_bps
      || Number(consensus.epoch) !== manifest.signer_epoch
      || Number(status.epoch) !== manifest.signer_epoch
      || Number(info.epoch) !== manifest.signer_epoch
      || String(consensus.signer_set_hash ?? "").toLowerCase() !== manifest.signer_set_hash.toLowerCase()) {
      return { provider: null, reason: "consensus signer epoch or signer-set hash mismatch" };
    }
    if (!/^[0-9a-f]{64}$/i.test(String(status.state_root ?? ""))
      || !Number.isSafeInteger(status.height)
      || Number(status.height) < 0
      || Number(consensus.height) !== Number(status.height)
      || Number(info.height) !== Number(status.height)
      || status.storage_ok === false
      || status.equivocation_store_ok === false) {
      return { provider: null, reason: "node status is incomplete, inconsistent or unhealthy" };
    }
    return {
      provider: {
        endpoint, descriptor, info, status, consensus,
        behind: false,
        highestObservedHeight: Number(status.height),
      },
    };
  } catch (error) {
    return { provider: null, reason: error instanceof Error ? error.message : String(error) };
  }
}

function rotateProviderOrder(providers: VerifiedProvider[]): VerifiedProvider[] {
  if (providers.length < 2) return providers;
  const offset = Math.floor(Math.random() * providers.length);
  return providers.slice(offset).concat(providers.slice(0, offset));
}

async function resolveHealthyProviders(profile: ExplorerNetworkProfile): Promise<{
  verified: VerifiedManifest;
  providers: VerifiedProvider[];
  failures: string[];
}> {
  const verified = await discoverSignedManifest(profile);
  const checks = await Promise.all(verified.manifest.rpc_endpoints.map(async descriptor => ({
    descriptor,
    result: await verifyEndpointIdentity(descriptor, verified.manifest, profile),
  })));
  const providers = checks.flatMap(item => item.result.provider ? [item.result.provider] : []);
  const failures = checks.filter(item => !item.result.provider)
    .map(item => item.descriptor.url + ": " + (item.result.reason ?? "rejected"));
  if (providers.length === 0) {
    throw new Error("No healthy " + profile + " provider passed signed-manifest and node identity checks. " + failures.join("; "));
  }

  // A different root at the same height is a safety conflict, not a provider
  // selection preference. Refuse to silently pick one of the competing views.
  const rootsByHeight = new Map<number, string>();
  for (const provider of providers) {
    const height = Number(provider.status.height);
    const root = String(provider.status.state_root).toLowerCase();
    const existing = rootsByHeight.get(height);
    if (existing && existing !== root) {
      throw new Error(
        "CRITICAL: independently identified providers report conflicting state roots at height " + height,
      );
    }
    rootsByHeight.set(height, root);
  }
  const highestObservedHeight = Math.max(...providers.map(provider => Number(provider.status.height)));
  for (const provider of providers) {
    provider.highestObservedHeight = highestObservedHeight;
    provider.behind = Number(provider.status.height) < highestObservedHeight;
  }
  return { verified, providers, failures };
}

export async function fetchNetworkApiJson<T = Record<string, unknown>>(
  endpointPath: string,
  extraHeaders?: Record<string, string>,
  profile: ExplorerNetworkProfile = "BETA",
): Promise<{ ok: boolean; status: number; data: T | null; error?: string; endpoint?: string }> {
  if (!endpointPath.startsWith("/") || endpointPath.startsWith("//")
    || endpointPath.split("/").some(segment => segment === "." || segment === "..")) {
    return { ok: false, status: 400, data: null, error: "Unsafe upstream API path" };
  }
  try {
    const { providers } = await resolveHealthyProviders(profile);
    const failures: string[] = [];
    for (const provider of rotateProviderOrder(providers)) {
      try {
        const response = await fetch(provider.endpoint + endpointPath, {
          headers: extraHeaders,
          cache: "no-store",
          redirect: "error",
          signal: AbortSignal.timeout(5000),
        });
        const data = await response.json().catch(() => null) as T | null;
        if (!response.ok) {
          failures.push(provider.endpoint + ": HTTP " + response.status);
          continue;
        }
        if (!data) {
          failures.push(provider.endpoint + ": empty response");
          continue;
        }
        return { ok: true, status: response.status, data, endpoint: provider.endpoint };
      } catch (error) {
        failures.push(provider.endpoint + ": " + (error instanceof Error ? error.message : String(error)));
      }
    }
    return { ok: false, status: 503, data: null, error: "All verified " + profile + " providers failed. " + failures.join("; ") };
  } catch (error) {
    return { ok: false, status: 503, data: null, error: error instanceof Error ? error.message : String(error) };
  }
}

export async function fetchNetworkApiBytes(
  endpointPath: string,
  profile: ExplorerNetworkProfile = "BETA",
): Promise<{ ok: boolean; status: number; bytes: Uint8Array | null; error?: string; endpoint?: string }> {
  if (!endpointPath.startsWith("/") || endpointPath.startsWith("//")
    || endpointPath.split("/").some(segment => segment === "." || segment === "..")) {
    return { ok: false, status: 400, bytes: null, error: "Unsafe upstream API path" };
  }
  try {
    const { providers } = await resolveHealthyProviders(profile);
    const failures: string[] = [];
    for (const provider of rotateProviderOrder(providers)) {
      try {
        const response = await fetch(provider.endpoint + endpointPath, {
          cache: "no-store",
          redirect: "error",
          signal: AbortSignal.timeout(10000),
        });
        if (!response.ok) {
          failures.push(provider.endpoint + ": HTTP " + response.status);
          continue;
        }
        return {
          ok: true,
          status: response.status,
          bytes: new Uint8Array(await response.arrayBuffer()),
          endpoint: provider.endpoint,
        };
      } catch (error) {
        failures.push(provider.endpoint + ": " + (error instanceof Error ? error.message : String(error)));
      }
    }
    return { ok: false, status: 503, bytes: null, error: "All verified " + profile + " providers failed. " + failures.join("; ") };
  } catch (error) {
    return { ok: false, status: 503, bytes: null, error: error instanceof Error ? error.message : String(error) };
  }
}

export async function postNetworkApiJson<T = Record<string, unknown>>(
  endpointPath: string,
  payload: unknown,
  extraHeaders?: Record<string, string>,
  profile: ExplorerNetworkProfile = "BETA",
): Promise<{ ok: boolean; status: number; data: T | null; error?: string; endpoint?: string }> {
  if (!endpointPath.startsWith("/") || endpointPath.startsWith("//")
    || endpointPath.split("/").some(segment => segment === "." || segment === "..")) {
    return { ok: false, status: 400, data: null, error: "Unsafe upstream API path" };
  }
  try {
    const { providers } = await resolveHealthyProviders(profile);
    const provider = rotateProviderOrder(providers)[0];
    // Do not replay writes on another provider after sending a request: the
    // first node may have committed it even when the HTTP response was lost.
    const response = await fetch(provider.endpoint + endpointPath, {
      method: "POST",
      headers: { "Content-Type": "application/json", ...extraHeaders },
      body: JSON.stringify(payload),
      cache: "no-store",
      redirect: "error",
      signal: AbortSignal.timeout(8000),
    });
    const data = await response.json().catch(() => null) as T | null;
    if (!response.ok) {
      return {
        ok: false,
        status: response.status,
        data,
        endpoint: provider.endpoint,
        error: (data as JsonRecord | null)?.error?.toString() ?? "Upstream HTTP " + response.status,
      };
    }
    return { ok: true, status: response.status, data, endpoint: provider.endpoint };
  } catch (error) {
    return { ok: false, status: 503, data: null, error: error instanceof Error ? error.message : String(error) };
  }
}

export async function fetchNetworkExplorerSnapshot(
  profile: ExplorerNetworkProfile = "BETA",
): Promise<{
  reachable: boolean;
  configured: boolean;
  endpoint: string;
  data: JsonRecord | null;
  error?: string;
  profile: ExplorerNetworkProfile;
  network_id: string | null;
  genesis_commitment: string | null;
  identity_verified: boolean;
  manifest_hash?: string;
  healthy_providers?: number;
  independent_operators?: number;
  provider_height?: number;
  highest_provider_height?: number;
  provider_behind?: boolean;
  finality_verified: false;
}> {
  let resolved: Awaited<ReturnType<typeof resolveHealthyProviders>>;
  try {
    resolved = await resolveHealthyProviders(profile);
  } catch (error) {
    return {
      reachable: false,
      configured: getNetworkApiCandidates(profile).length > 0
        || Boolean(configuredNetworkValue(profile, "MANIFEST_URLS")),
      endpoint: "no verified provider",
      data: null,
      error: error instanceof Error ? error.message : String(error),
      profile,
      network_id: configuredNetworkValue(profile, "EXPECTED_NETWORK_ID") ?? null,
      genesis_commitment: configuredNetworkValue(profile, "EXPECTED_GENESIS_COMMITMENT") ?? null,
      identity_verified: false,
      finality_verified: false,
    };
  }

  const failures: string[] = [];
  for (const provider of rotateProviderOrder(resolved.providers)) {
    try {
      const response = await fetch(provider.endpoint + "/v1/explorer/network", {
        cache: "no-store",
        redirect: "error",
        signal: AbortSignal.timeout(8000),
      });
      const data = await response.json().catch(() => null) as JsonRecord | null;
      if (!response.ok || !data) {
        failures.push(provider.endpoint + ": HTTP " + response.status);
        continue;
      }
      const info = asRecord(data.network_info);
      const status = asRecord(data.status);
      const actualProfile = String(info.profile ?? status.profile ?? "").trim().toUpperCase();
      const networkId = String(info.network_id ?? status.network_id ?? "").trim();
      const genesis = String(info.genesis_commitment ?? status.genesis_commitment ?? "").trim();
      const identityVerified = actualProfile === profile
        && networkId === resolved.verified.manifest.network_id
        && genesis.toLowerCase() === resolved.verified.manifest.genesis_commitment.toLowerCase();
      if (!identityVerified) {
        failures.push(provider.endpoint + ": explorer snapshot identity does not match the signed manifest");
        continue;
      }
      const snapshotHeight = Number(status.height);
      const snapshotRoot = String(status.state_root ?? "").toLowerCase();
      if (!Number.isSafeInteger(snapshotHeight)
        || snapshotHeight !== Number(provider.status.height)
        || snapshotRoot !== String(provider.status.state_root).toLowerCase()) {
        failures.push(provider.endpoint + ": Explorer snapshot height or state root differs from the provider's verified preflight status");
        continue;
      }
      const operators = new Set(resolved.verified.manifest.rpc_endpoints.map(endpoint => endpoint.operator_id));
      return {
        reachable: true,
        configured: true,
        endpoint: provider.endpoint,
        data,
        profile,
        network_id: networkId,
        genesis_commitment: genesis,
        identity_verified: true,
        manifest_hash: resolved.verified.hash,
        healthy_providers: resolved.providers.length,
        independent_operators: operators.size,
        provider_height: Number(provider.status.height),
        highest_provider_height: provider.highestObservedHeight,
        provider_behind: provider.behind,
        finality_verified: false,
      };
    } catch (error) {
      failures.push(provider.endpoint + ": " + (error instanceof Error ? error.message : String(error)));
    }
  }
  return {
    reachable: false,
    configured: true,
    endpoint: "all signed providers unavailable",
    data: null,
    error: "No provider returned a matching Explorer snapshot. " + failures.join("; "),
    profile,
    network_id: resolved.verified.manifest.network_id,
    genesis_commitment: resolved.verified.manifest.genesis_commitment,
    identity_verified: false,
    finality_verified: false,
    manifest_hash: resolved.verified.hash,
    healthy_providers: resolved.providers.length,
    independent_operators: new Set(resolved.verified.manifest.rpc_endpoints.map(endpoint => endpoint.operator_id)).size,
  };
}
