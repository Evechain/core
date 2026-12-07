import net from "node:net";
import { blake3Hex } from "./blake3.js";
import { canonicalJsonBytes } from "./canonical.js";
import { PROTOCOL_VERSION, verifyEd25519 } from "./crypto.js";

const MANIFEST_DOMAIN = "evechain/network-manifest/v2";

function safeHttpsUrl(value, allowedHosts = null) {
  let parsed;
  try { parsed = new URL(value); } catch { throw new Error("Invalid network discovery URL"); }
  if (parsed.protocol !== "https:" || !parsed.hostname || parsed.username || parsed.password || parsed.search || parsed.hash) {
    throw new Error("Discovery URLs must use HTTPS without credentials, query or fragment");
  }
  const host = parsed.hostname.toLowerCase().replace(/\.$/, "");
  const ipType = net.isIP(host.replace(/^\[|\]$/g, ""));
  if (host === "localhost" || host.endsWith(".localhost") || host.endsWith(".local") || host.endsWith(".internal")) {
    throw new Error("Local hostnames are not permitted");
  }
  const bareIP = host.replace(/^\[|\]$/g, "");
  if (ipType === 4) {
    const parts = bareIP.split(".").map(Number);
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
    const address = bareIP.toLowerCase();
    if (address === "::" || address === "::1" || address.startsWith("fc") ||
        address.startsWith("fd") || address.startsWith("fe8") ||
        address.startsWith("fe9") || address.startsWith("fea") ||
        address.startsWith("feb") || address.startsWith("ff")) {
      throw new Error("Private, reserved or non-global IPv6 endpoints are forbidden");
    }
  }
  if (allowedHosts && !allowedHosts.has(host)) {
    throw new Error(`RPC hostname ${host} is not in the trusted allow-list`);
  }
  return parsed;
}

async function getJson(url) {
  const response = await fetch(url, {
    method: "GET",
    headers: { accept: "application/json", "cache-control": "no-store" },
    redirect: "error",
    cache: "no-store",
    signal: AbortSignal.timeout(8000),
  });
  if (!response.ok) throw new Error(`GET ${url} returned HTTP ${response.status}`);
  const text = await response.text();
  if (text.length > 2 * 1024 * 1024) throw new Error("Network discovery response exceeds 2 MiB");
  const value = JSON.parse(text);
  if (!value || typeof value !== "object" || Array.isArray(value)) throw new Error("Expected a JSON object");
  return value;
}

function verifyManifest(manifest, options) {
  const profile = String(options.profile).toUpperCase();
  if (
    manifest.manifest_version !== 2 ||
    String(manifest.profile).toUpperCase() !== profile ||
    manifest.network_id !== options.network_id ||
    String(manifest.genesis_commitment).toLowerCase() !== String(options.genesis_commitment).toLowerCase() ||
    manifest.protocol_version !== (options.protocol_version || PROTOCOL_VERSION) ||
    manifest.signer_epoch !== options.signer_epoch ||
    String(manifest.signer_set_hash).toLowerCase() !== String(options.signer_set_hash).toLowerCase() ||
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
      String(manifest.previous_manifest_hash).toLowerCase() !== String(options.previous_manifest_hash).toLowerCase()) {
    throw new Error("Manifest predecessor is not independently pinned");
  }

  if (!Array.isArray(options.trusted_signers) || options.trusted_signers.length < 4) {
    throw new Error("At least four trusted genesis signers are required");
  }
  const signers = [...options.trusted_signers].sort((a, b) => String(a.signer_id).localeCompare(String(b.signer_id)));
  const computedSignerHash = blake3Hex(canonicalJsonBytes(signers));
  if (computedSignerHash.toLowerCase() !== String(manifest.signer_set_hash).toLowerCase()) {
    throw new Error("Trusted signer set does not match the manifest signer-set hash");
  }
  const active = new Map();
  const nodeIDs = new Set();
  const pubkeys = new Set();
  let totalWeight = 0;
  for (const signer of signers) {
    if (!signer.signer_id || !signer.node_id || !Number.isSafeInteger(signer.weight) || signer.weight < 0) {
      throw new Error("Invalid trusted signer record");
    }
    if (signer.active === true) {
      const key = String(signer.signer_pubkey_hex || "").toLowerCase();
      if (!key.match(/^[0-9a-f]{64}$/) || signer.weight < 1 ||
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
  const seen = new Set();
  let signedWeight = 0;
  for (const signature of manifest.signatures) {
    const signer = active.get(signature.signer_id);
    if (!signer || seen.has(signature.signer_id) ||
        !verifyEd25519(signer.signer_pubkey_hex, payload, signature.signature)) {
      throw new Error("Manifest contains an unknown, duplicate or invalid signer signature");
    }
    signedWeight += signer.weight;
    seen.add(signature.signer_id);
  }
  if (signedWeight * 10000 < totalWeight * quorum) throw new Error("Manifest does not satisfy the signer quorum");

  if (!Array.isArray(manifest.rpc_endpoints) || manifest.rpc_endpoints.length < 2 ||
      !Array.isArray(manifest.bootstrap_peers) || manifest.bootstrap_peers.length < 2) {
    throw new Error("Manifest must include at least two RPC providers and two bootstrap peers");
  }
  const allow = new Set((options.allowed_rpc_hosts || []).map((h) => String(h).toLowerCase().replace(/\.$/, "")));
  const urls = new Set(), operators = new Set(), nodes = new Set(), peers = new Set();
  for (const endpoint of manifest.rpc_endpoints) {
    const parsed = safeHttpsUrl(endpoint.url, allow);
    if (parsed.pathname !== "" && parsed.pathname !== "/" ||
        !endpoint.operator_id || !endpoint.node_id || !endpoint.peer_id) throw new Error("Invalid RPC provider descriptor");
    const normalized = parsed.origin.toLowerCase();
    if (urls.has(normalized) || operators.has(endpoint.operator_id) ||
        nodes.has(endpoint.node_id) || peers.has(endpoint.peer_id)) {
      throw new Error("RPC URL, operator, node and peer identities must be unique");
    }
    urls.add(normalized); operators.add(endpoint.operator_id); nodes.add(endpoint.node_id); peers.add(endpoint.peer_id);
  }
  const seeds = manifest.bootstrap_peers;
  if (new Set(seeds).size !== seeds.length || seeds.some((seed) => typeof seed !== "string" || !seed.startsWith("/") || /[\r\n\0]/.test(seed))) {
    throw new Error("Manifest contains invalid or duplicate bootstrap multiaddresses");
  }
  return blake3Hex(canonicalJsonBytes(manifest));
}

export async function discoverNetwork(options) {
  if (!options || !Array.isArray(options.manifest_urls) || options.manifest_urls.length === 0) {
    throw new Error("At least one signed manifest mirror URL is required");
  }
  const accepted = [];
  const errors = [];
  for (const mirror of options.manifest_urls) {
    try {
      safeHttpsUrl(mirror);
      const manifest = await getJson(mirror);
      const manifestHash = verifyManifest(manifest, options);
      accepted.push({ manifest, manifestHash });
    } catch (error) {
      errors.push(`${mirror}: ${error.message}`);
    }
  }
  if (accepted.length === 0) throw new Error("No manifest mirror returned a valid signed manifest: " + errors.join("; "));
  if (new Set(accepted.map((item) => item.manifestHash)).size !== 1) {
    throw new Error("Manifest mirrors disagree on the signed document for the pinned sequence");
  }
  const { manifest, manifestHash } = accepted[0];
  const allowed = new Set((options.allowed_rpc_hosts || []).map((h) => String(h).toLowerCase().replace(/\.$/, "")));
  const providers = [];
  const rootsByHeight = new Map();
  for (const descriptor of manifest.rpc_endpoints) {
    try {
      const parsed = safeHttpsUrl(descriptor.url, allowed);
      if (parsed.pathname !== "" && parsed.pathname !== "/") continue;
      const base = parsed.origin;
      const [info, status, consensus] = await Promise.all([
        getJson(base + "/v1/network/info"),
        getJson(base + "/v1/network/status"),
        getJson(base + "/v1/consensus/status"),
      ]);
      for (const record of [info, status, consensus]) {
        if (String(record.profile).toUpperCase() !== String(options.profile).toUpperCase() ||
            record.network_id !== options.network_id ||
            String(record.genesis_commitment).toLowerCase() !== String(options.genesis_commitment).toLowerCase() ||
            record.protocol_version !== manifest.protocol_version) {
          throw new Error("Provider reports a different network identity");
        }
      }
      if (info.node_id !== descriptor.node_id || info.peer_id !== descriptor.peer_id ||
          info.quorum_threshold_bps !== options.quorum_threshold_bps ||
          consensus.epoch !== options.signer_epoch ||
          String(consensus.signer_set_hash).toLowerCase() !== String(options.signer_set_hash).toLowerCase()) {
        throw new Error("Provider node, peer, epoch, signer set or quorum does not match the trust anchor");
      }
      if (!Number.isSafeInteger(status.height) || status.height < 0 || !/^[0-9a-f]{64}$/i.test(status.state_root || "")) {
        throw new Error("Provider returned an invalid height/state root");
      }
      const prior = rootsByHeight.get(status.height);
      if (prior && prior !== status.state_root.toLowerCase()) throw new Error("Providers disagree at a common height");
      rootsByHeight.set(status.height, status.state_root.toLowerCase());
      providers.push({
        url: base,
        operator_id: descriptor.operator_id,
        node_id: descriptor.node_id,
        peer_id: descriptor.peer_id,
        height: status.height,
        state_root: status.state_root.toLowerCase(),
      });
    } catch (error) {
      errors.push(`${descriptor.url}: ${error.message}`);
    }
  }
  if (providers.length < 2) throw new Error("Fewer than two signed, healthy RPC providers passed verification: " + errors.join("; "));
  providers.sort((a, b) => b.height - a.height);
  return {
    network_id: options.network_id,
    profile: String(options.profile).toUpperCase(),
    manifest,
    manifest_hash: manifestHash,
    base_url: providers[0].url,
    providers,
  };
}

export { NetworkDiscoveryOptions };
