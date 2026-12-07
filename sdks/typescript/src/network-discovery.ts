import { isIP } from "node:net";
import { blake3Hex } from "./blake3.js";
import { canonicalJsonBytes } from "./canonical.js";
import { PROTOCOL_VERSION, verifyEd25519 } from "./crypto.js";

const MANIFEST_DOMAIN = "evechain/network-manifest/v2";

export interface DiscoverySigner {
  signer_id: string;
  node_id: string;
  signer_pubkey_hex: string;
  weight: number;
  active: boolean;
  joined_epoch: number;
}
export interface DiscoverySignature {
  signer_id: string;
  signature: string;
}
export interface DiscoveryRpcEndpoint {
  url: string;
  operator_id: string;
  node_id: string;
  peer_id: string;
}
export interface NetworkManifestV2 {
  manifest_version: number;
  profile: string;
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
  rpc_endpoints: DiscoveryRpcEndpoint[];
  bootstrap_peers: string[];
  signatures: DiscoverySignature[];
}
export interface NetworkDiscoveryOptions {
  profile: string;
  network_id: string;
  genesis_commitment: string;
  protocol_version?: string;
  signer_epoch: number;
  signer_set_hash: string;
  quorum_threshold_bps: number;
  manifest_sequence: number;
  previous_manifest_hash?: string;
  trusted_signers: DiscoverySigner[];
  manifest_urls: string[];
  allowed_rpc_hosts: string[];
}
export interface VerifiedRpcProvider extends DiscoveryRpcEndpoint {
  height: number;
  state_root: string;
}
export interface DiscoveredNetwork {
  network_id: string;
  profile: string;
  manifest: NetworkManifestV2;
  manifest_hash: string;
  base_url: string;
  providers: VerifiedRpcProvider[];
}

function safeHttpsUrl(value: string, allowedHosts?: Set<string>): URL {
  let parsed: URL;
  try { parsed = new URL(value); } catch { throw new Error("Invalid network discovery URL"); }
  if (parsed.protocol !== "https:" || !parsed.hostname || parsed.username || parsed.password || parsed.search || parsed.hash) {
    throw new Error("Discovery URLs must use HTTPS without credentials, query or fragment");
  }
  const host = parsed.hostname.toLowerCase().replace(/\.$/, "");
  if (host === "localhost" || host.endsWith(".localhost") || host.endsWith(".local") || host.endsWith(".internal")) {
    throw new Error("Local hostnames are not allowed");
  }
  const ip = host.replace(/^\[|\]$/g, "");
  const ipType = isIP(ip);
  if (ipType === 4) {
    const parts = ip.split(".").map(Number);
    const [a, b] = parts;
    if (a === 0 || a === 10 || a === 127 || (a === 169 && b === 254) ||
        (a === 172 && b >= 16 && b <= 31) || (a === 192 && b === 168) ||
        (a === 100 && b >= 64 && b <= 127) || a >= 224 ||
        (a === 192 && b === 0 && parts[2] === 2) ||
        (a === 198 && (b === 18 || b === 19 || (b === 51 && parts[2] === 100))) ||
        (a === 203 && b === 0 && parts[2] === 113)) {
      throw new Error("Private, reserved or non-global IP endpoints are forbidden");
    }
  } else if (ipType === 6) {
    const normalized = ip.toLowerCase();
    if (normalized === "::" || normalized === "::1" || normalized.startsWith("fc") ||
        normalized.startsWith("fd") || normalized.startsWith("fe8") ||
        normalized.startsWith("fe9") || normalized.startsWith("fea") ||
        normalized.startsWith("feb") || normalized.startsWith("ff")) {
      throw new Error("Private, reserved or non-global IPv6 endpoints are forbidden");
    }
  }
  if (allowedHosts && !allowedHosts.has(host)) throw new Error(`RPC hostname ${host} is not allow-listed`);
  return parsed;
}

async function getJson(url: string): Promise<Record<string, unknown>> {
  const response = await fetch(url, {
    method: "GET",
    headers: { accept: "application/json", "cache-control": "no-store" },
    redirect: "error",
    cache: "no-store",
    signal: AbortSignal.timeout(8000),
  });
  if (!response.ok) throw new Error(`GET ${url} returned HTTP ${response.status}`);
  const body = await response.text();
  if (body.length > 2 * 1024 * 1024) throw new Error("Network discovery response exceeds 2 MiB");
  const value: unknown = JSON.parse(body);
  if (value === null || Array.isArray(value) || typeof value !== "object") throw new Error("Expected a JSON object");
  return value as Record<string, unknown>;
}

function verifyManifest(manifest: NetworkManifestV2, options: NetworkDiscoveryOptions): string {
  if (
    manifest.manifest_version !== 2 ||
    manifest.profile.toUpperCase() !== options.profile.toUpperCase() ||
    manifest.network_id !== options.network_id ||
    manifest.genesis_commitment.toLowerCase() !== options.genesis_commitment.toLowerCase() ||
    manifest.protocol_version !== (options.protocol_version ?? PROTOCOL_VERSION) ||
    manifest.signer_epoch !== options.signer_epoch ||
    manifest.signer_set_hash.toLowerCase() !== options.signer_set_hash.toLowerCase() ||
    manifest.quorum_threshold_bps !== options.quorum_threshold_bps ||
    manifest.sequence !== options.manifest_sequence
  ) throw new Error("Manifest does not match the independently pinned network identity");

  const quorum = options.quorum_threshold_bps;
  if (!Number.isInteger(quorum) || quorum < 6667 || quorum > 10000) throw new Error("Invalid pinned quorum threshold");
  const now = Date.now();
  if (!Number.isSafeInteger(manifest.issued_at_ms) || !Number.isSafeInteger(manifest.expires_at_ms) ||
      manifest.issued_at_ms > now || manifest.expires_at_ms <= now ||
      manifest.expires_at_ms <= manifest.issued_at_ms ||
      manifest.expires_at_ms - manifest.issued_at_ms > 31 * 24 * 60 * 60 * 1000) {
    throw new Error("Manifest validity window is invalid or expired");
  }
  if (manifest.sequence === 1) {
    if (manifest.previous_manifest_hash) throw new Error("Initial manifest must not have a predecessor");
  } else if (!options.previous_manifest_hash ||
      String(manifest.previous_manifest_hash).toLowerCase() !== options.previous_manifest_hash.toLowerCase()) {
    throw new Error("Manifest predecessor is not independently pinned");
  }

  if (!Array.isArray(options.trusted_signers) || options.trusted_signers.length < 4) {
    throw new Error("At least four trusted genesis signers are required");
  }
  const signers = [...options.trusted_signers].sort((a, b) => a.signer_id.localeCompare(b.signer_id));
  if (blake3Hex(canonicalJsonBytes(signers)).toLowerCase() !== manifest.signer_set_hash.toLowerCase()) {
    throw new Error("Trusted signer set does not match the manifest signer-set hash");
  }
  const active = new Map<string, DiscoverySigner>();
  const nodeIDs = new Set<string>();
  const pubkeys = new Set<string>();
  let totalWeight = 0;
  for (const signer of signers) {
    if (!signer.signer_id || !signer.node_id || !Number.isSafeInteger(signer.weight) || signer.weight < 0) {
      throw new Error("Invalid trusted signer record");
    }
    if (signer.active) {
      const key = signer.signer_pubkey_hex.toLowerCase();
      if (!/^[0-9a-f]{64}$/.test(key) || signer.weight < 1 ||
          active.has(signer.signer_id) || nodeIDs.has(signer.node_id) || pubkeys.has(key)) {
        throw new Error("Duplicate or invalid active trusted signer");
      }
      active.set(signer.signer_id, signer);
      nodeIDs.add(signer.node_id);
      pubkeys.add(key);
      totalWeight += signer.weight;
    }
  }
  if (active.size < 4 || !Number.isSafeInteger(totalWeight) || totalWeight <= 0) {
    throw new Error("Trusted active signer set is incomplete");
  }
  const unsigned = { ...manifest, signatures: [] };
  const payload = canonicalJsonBytes({ domain: MANIFEST_DOMAIN, manifest: unsigned });
  if (!Array.isArray(manifest.signatures)) throw new Error("Manifest signatures must be an array");
  const seen = new Set<string>();
  let signedWeight = 0;
  for (const sig of manifest.signatures) {
    const signer = active.get(sig.signer_id);
    if (!signer || seen.has(sig.signer_id) || !verifyEd25519(signer.signer_pubkey_hex, payload, sig.signature)) {
      throw new Error("Manifest contains unknown, duplicate or invalid signer signatures");
    }
    seen.add(sig.signer_id);
    signedWeight += signer.weight;
  }
  if (signedWeight * 10000 < totalWeight * quorum) throw new Error("Manifest does not satisfy the signer quorum");

  if (!Array.isArray(manifest.rpc_endpoints) || manifest.rpc_endpoints.length < 2 ||
      !Array.isArray(manifest.bootstrap_peers) || manifest.bootstrap_peers.length < 2) {
    throw new Error("Manifest must include two RPC providers and two bootstrap peers");
  }
  const allow = new Set(options.allowed_rpc_hosts.map((host) => host.toLowerCase().replace(/\.$/, "")));
  const urls = new Set<string>(), operators = new Set<string>(), nodes = new Set<string>(), peers = new Set<string>();
  for (const endpoint of manifest.rpc_endpoints) {
    const parsed = safeHttpsUrl(endpoint.url, allow);
    if ((parsed.pathname !== "" && parsed.pathname !== "/") ||
        !endpoint.operator_id || !endpoint.node_id || !endpoint.peer_id) throw new Error("Invalid RPC provider descriptor");
    const normalized = parsed.origin.toLowerCase();
    if (urls.has(normalized) || operators.has(endpoint.operator_id) ||
        nodes.has(endpoint.node_id) || peers.has(endpoint.peer_id)) {
      throw new Error("RPC URL/operator/node/peer identities must be unique");
    }
    urls.add(normalized); operators.add(endpoint.operator_id); nodes.add(endpoint.node_id); peers.add(endpoint.peer_id);
  }
  if (new Set(manifest.bootstrap_peers).size !== manifest.bootstrap_peers.length ||
      manifest.bootstrap_peers.some((seed) => typeof seed !== "string" || !seed.startsWith("/") || /[\r\n\0]/.test(seed))) {
    throw new Error("Invalid or duplicate bootstrap peer multiaddresses");
  }
  return blake3Hex(canonicalJsonBytes(manifest));
}

export async function discoverNetwork(options: NetworkDiscoveryOptions): Promise<DiscoveredNetwork> {
  if (!options.manifest_urls.length) throw new Error("At least one signed manifest mirror URL is required");
  const accepted: Array<{ manifest: NetworkManifestV2; hash: string }> = [];
  const errors: string[] = [];
  for (const mirror of options.manifest_urls) {
    try {
      safeHttpsUrl(mirror);
      const manifest = await getJson(mirror) as unknown as NetworkManifestV2;
      accepted.push({ manifest, hash: verifyManifest(manifest, options) });
    } catch (error) {
      errors.push(`${mirror}: ${error instanceof Error ? error.message : String(error)}`);
    }
  }
  if (!accepted.length) throw new Error("No manifest mirror returned a valid signed manifest: " + errors.join("; "));
  if (new Set(accepted.map((item) => item.hash)).size !== 1) throw new Error("Manifest mirrors disagree on the pinned signed document");
  const manifest = accepted[0].manifest;
  const manifestHash = accepted[0].hash;
  const allow = new Set(options.allowed_rpc_hosts.map((host) => host.toLowerCase().replace(/\.$/, "")));
  const providers: VerifiedRpcProvider[] = [];
  const roots = new Map<number, string>();
  for (const descriptor of manifest.rpc_endpoints) {
    try {
      const parsed = safeHttpsUrl(descriptor.url, allow);
      if (parsed.pathname !== "" && parsed.pathname !== "/") continue;
      const base = parsed.origin;
      const [info, status, consensus] = await Promise.all([
        getJson(base + "/v1/network/info"),
        getJson(base + "/v1/network/status"),
        getJson(base + "/v1/consensus/status"),
      ]);
      for (const record of [info, status, consensus]) {
        if (String(record.profile).toUpperCase() !== options.profile.toUpperCase() ||
            record.network_id !== options.network_id ||
            String(record.genesis_commitment).toLowerCase() !== options.genesis_commitment.toLowerCase() ||
            record.protocol_version !== manifest.protocol_version) {
          throw new Error("Provider reports a different network identity");
        }
      }
      if (info.node_id !== descriptor.node_id || info.peer_id !== descriptor.peer_id ||
          info.quorum_threshold_bps !== options.quorum_threshold_bps ||
          consensus.epoch !== options.signer_epoch ||
          String(consensus.signer_set_hash).toLowerCase() !== options.signer_set_hash.toLowerCase()) {
        throw new Error("Provider node/peer/epoch/signer-set/quorum mismatch");
      }
      const height = status.height;
      const root = String(status.state_root ?? "").toLowerCase();
      if (!Number.isSafeInteger(height) || Number(height) < 0 || !/^[0-9a-f]{64}$/.test(root)) {
        throw new Error("Provider returned invalid height/state root");
      }
      const prior = roots.get(Number(height));
      if (prior && prior !== root) throw new Error(`Providers disagree at height ${height}`);
      roots.set(Number(height), root);
      providers.push({ ...descriptor, url: base, height: Number(height), state_root: root });
    } catch (error) {
      errors.push(`${descriptor.url}: ${error instanceof Error ? error.message : String(error)}`);
    }
  }
  if (providers.length < 2) throw new Error("Fewer than two verified independent RPC providers are healthy: " + errors.join("; "));
  providers.sort((a, b) => b.height - a.height);
  return {
    network_id: options.network_id,
    profile: options.profile.toUpperCase(),
    manifest,
    manifest_hash: manifestHash,
    base_url: providers[0].url,
    providers,
  };
}
