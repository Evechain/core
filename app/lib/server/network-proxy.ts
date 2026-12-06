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
export function getNetworkApiUrl(profile: ExplorerNetworkProfile = "BETA"): string | null {
  const variable = profile === "LIVE" ? "EVECHAIN_LIVE_API_URL" : "EVECHAIN_BETA_API_URL";
  const configured = process.env[variable]?.trim();
  if (configured && configured !== "null" && configured !== "undefined") {
    return configured.replace(/\/+$/, "");
  }

  // A single endpoint is permitted only for local development.
  if (process.env.NODE_ENV === "development") {
    const local = process.env.EVECHAIN_API_URL?.trim();
    return (local && local !== "null" && local !== "undefined"
      ? local
      : "http://127.0.0.1:8080").replace(/\/+$/, "");
  }

  return null;
}

export async function fetchNetworkApiJson<T = Record<string, unknown>>(
  endpointPath: string,
  extraHeaders?: Record<string, string>,
  profile: ExplorerNetworkProfile = "BETA",
): Promise<{ ok: boolean; status: number; data: T | null; error?: string }> {
  const endpoint = getNetworkApiUrl(profile);
  if (!endpoint) {
    return {
      ok: false,
      status: 503,
      data: null,
      error: profile + " API endpoint is not configured",
    };
  }
  try {
    const res = await fetch(endpoint + endpointPath, {
      headers: extraHeaders,
      cache: "no-store",
      signal: AbortSignal.timeout(5000),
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

export async function postNetworkApiJson<T = Record<string, unknown>>(
  endpointPath: string,
  payload: unknown,
  extraHeaders?: Record<string, string>,
  profile: ExplorerNetworkProfile = "BETA",
): Promise<{ ok: boolean; status: number; data: T | null; error?: string }> {
  const endpoint = getNetworkApiUrl(profile);
  if (!endpoint) {
    return {
      ok: false,
      status: 503,
      data: null,
      error: profile + " API endpoint is not configured",
    };
  }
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
