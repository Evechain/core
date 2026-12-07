import "server-only";
export {
  disconnectedStatusDto,
  mapNetworkSnapshotToWorkbenchProps,
  type WorkbenchInitialProps,
} from "./snapshot-mapper";

export type ExplorerNetworkProfile = "BETA" | "LIVE";

export function parseExplorerNetworkProfile(value: string | null | undefined): ExplorerNetworkProfile {
  return String(value ?? "BETA").trim().toUpperCase() === "LIVE" ? "LIVE" : "BETA";
}

/**
 * Beta and Live have independent RPC targets. A generic production URL is
 * deliberately not used: it can silently point one profile at the other.
 */
function configuredNetworkValue(profile: ExplorerNetworkProfile, suffix: string): string | undefined {
  const prefix = profile === "LIVE" ? "EVECHAIN_LIVE" : "EVECHAIN_BETA";
  return process.env[`${prefix}_${suffix}`]?.trim();
}

export function getNetworkApiCandidates(profile: ExplorerNetworkProfile = "BETA"): string[] {
  const prefix = profile === "LIVE" ? "EVECHAIN_LIVE" : "EVECHAIN_BETA";
  const many = process.env[`${prefix}_API_URLS`]?.split(/[;,\\s]+/).map(v => v.trim()).filter(Boolean) ?? [];
  const single = process.env[`${prefix}_API_URL`]?.trim();
  const values = [...many, ...(single ? [single] : [])]
    .filter(v => v !== "null" && v !== "undefined")
    .map(v => v.replace(/\\/+$/, ""));
  if (process.env.NODE_ENV === "development" && values.length === 0) {
    const local = process.env.EVECHAIN_API_URL?.trim();
    values.push((local && local !== "null" && local !== "undefined" ? local : "http://127.0.0.1:8080").replace(/\\/+$/, ""));
  }
  return [...new Set(values)];
}

export function getNetworkApiUrl(profile: ExplorerNetworkProfile = "BETA"): string | null {
  return getNetworkApiCandidates(profile)[0] ?? null;
}

async function verifyEndpointIdentity(endpoint: string, profile: ExplorerNetworkProfile): Promise<{ok: boolean; reason?: string; info?: Record<string, unknown>}> {
  const expectedNetworkId = configuredNetworkValue(profile, "EXPECTED_NETWORK_ID");
  const expectedGenesis = configuredNetworkValue(profile, "EXPECTED_GENESIS_COMMITMENT");
  if (process.env.NODE_ENV !== "development" && (!expectedNetworkId || !expectedGenesis)) {
    return {ok: false, reason: profile + " trusted network ID and genesis commitment pins are required"};
  }
  try {
    const response = await fetch(endpoint + "/v1/network/info", {cache: "no-store", redirect: "error", signal: AbortSignal.timeout(4000)});
    if (!response.ok) return {ok:false, reason:"network identity endpoint returned HTTP " + response.status};
    const info = await response.json() as Record<string, unknown>;
    const actualProfile = String(info.profile ?? "").toUpperCase();
    const networkId = String(info.network_id ?? "");
    const genesis = String(info.genesis_commitment ?? "");
    if (actualProfile !== profile) return {ok:false, reason:"profile mismatch"};
    if (expectedNetworkId && networkId !== expectedNetworkId) return {ok:false, reason:"network ID does not match trusted pin"};
    if (expectedGenesis && genesis !== expectedGenesis) return {ok:false, reason:"genesis commitment does not match trusted pin"};
    if (!networkId || !/^[0-9a-f]{64}$/i.test(genesis)) return {ok:false, reason:"endpoint returned incomplete network identity"};
    return {ok:true, info};
  } catch (error) {
    return {ok:false, reason:error instanceof Error ? error.message : String(error)};
  }
}

export async function fetchNetworkApiJson<T = Record<string, unknown>>(
  endpointPath: string,
  extraHeaders?: Record<string, string>,
  profile: ExplorerNetworkProfile = "BETA",
): Promise<{ ok: boolean; status: number; data: T | null; error?: string; endpoint?: string }> {
  const candidates = getNetworkApiCandidates(profile);
  if (candidates.length === 0) return {ok:false,status:503,data:null,error:profile + " API providers are not configured"};
  const failures: string[] = [];
  for (const endpoint of candidates) {
    const identity = await verifyEndpointIdentity(endpoint, profile);
    if (!identity.ok) { failures.push(endpoint + ": " + (identity.reason ?? "identity rejected")); continue; }
    try {
      const response = await fetch(endpoint + endpointPath, {headers:extraHeaders,cache:"no-store",redirect:"error",signal:AbortSignal.timeout(5000)});
      const data = await response.json().catch(()=>null) as T | null;
      if (!response.ok) { failures.push(endpoint + ": HTTP " + response.status); continue; }
      if (!data) { failures.push(endpoint + ": empty response"); continue; }
      return {ok:true,status:response.status,data,endpoint};
    } catch (error) {
      failures.push(endpoint + ": " + (error instanceof Error ? error.message : String(error)));
    }
  }
  return {ok:false,status:503,data:null,error:"No trusted " + profile + " RPC provider is available. " + failures.join("; ")};
}

export async function postNetworkApiJson<T = Record<string, unknown>>(
  endpointPath: string,
  payload: unknown,
  extraHeaders?: Record<string, string>,
  profile: ExplorerNetworkProfile = "BETA",
): Promise<{ ok: boolean; status: number; data: T | null; error?: string }> {
  let endpoint: string | null = null;
  for (const candidate of getNetworkApiCandidates(profile)) {
    const identity = await verifyEndpointIdentity(candidate, profile);
    if (identity.ok) { endpoint = candidate; break; }
  }
  if (!endpoint) return {ok:false,status:503,data:null,error:profile + " has no trusted RPC provider available"};
  try {
    const res = await fetch(endpoint + endpointPath, {
      method: "POST",
      headers: { "Content-Type": "application/json", ...extraHeaders },
      body: JSON.stringify(payload),
      cache: "no-store",
      signal: AbortSignal.timeout(8000),
    });
    const data = await res.json().catch(() => null) as T | null;
    if (!res.ok) {
      return {
        ok: false,
        status: res.status,
        data,
        error: (data as Record<string, unknown> | null)?.error?.toString() ??
          "Upstream HTTP " + res.status,
      };
    }
    return { ok: true, status: res.status, data };
  } catch (err) {
    return {
      ok: false,
      status: 503,
      data: null,
      error: err instanceof Error ? err.message : String(err),
    };
  }
}

function asRecord(value: unknown): Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value)
    ? value as Record<string, unknown>
    : {};
}

export async function fetchNetworkExplorerSnapshot(
  profile: ExplorerNetworkProfile = "BETA",
): Promise<{
  reachable: boolean;
  configured: boolean;
  endpoint: string;
  data: Record<string, unknown> | null;
  error?: string;
  profile: ExplorerNetworkProfile;
  network_id: string | null;
  genesis_commitment: string | null;
  identity_verified: boolean;
}> {
  const endpoint = getNetworkApiUrl(profile);
  if (!endpoint) {
    return {
      reachable: false,
      configured: false,
      endpoint: "not configured",
      data: null,
      error: profile + " API endpoint is not configured",
      profile,
      network_id: null,
      genesis_commitment: null,
      identity_verified: false,
    };
  }

  const upstream = await fetchNetworkApiJson<Record<string, unknown>>(
    "/v1/explorer/network",
    undefined,
    profile,
  );
  if (!upstream.ok || !upstream.data) {
    return {
      reachable: false,
      configured: true,
      endpoint,
      data: null,
      error: upstream.error ?? "Evechain node API unavailable",
      profile,
      network_id: null,
      genesis_commitment: null,
      identity_verified: false,
    };
  }

  const info = asRecord(upstream.data.network_info);
  const status = asRecord(upstream.data.status);
  const actualProfile = String(info.profile ?? status.profile ?? "").trim().toUpperCase();
  const networkId = String(info.network_id ?? status.network_id ?? "").trim();
  const genesis = String(info.genesis_commitment ?? status.genesis_commitment ?? "").trim();
  const identityVerified = actualProfile === profile && networkId.length > 0 && genesis.length > 0;

  if (!identityVerified) {
    const identityError = actualProfile !== profile
      ? "Network profile mismatch: requested " + profile + " but endpoint identifies as " + (actualProfile || "UNKNOWN")
      : "Network identity is incomplete: the node did not provide a matching profile, network ID and genesis commitment";
    return {
      reachable: false,
      configured: true,
      endpoint,
      data: null,
      error: identityError,
      profile,
      network_id: networkId || null,
      genesis_commitment: genesis || null,
      identity_verified: false,
    };
  }

  return {
    reachable: true,
    configured: true,
    endpoint,
    data: upstream.data,
    profile,
    network_id: networkId,
    genesis_commitment: genesis,
    identity_verified: true,
  };
}
