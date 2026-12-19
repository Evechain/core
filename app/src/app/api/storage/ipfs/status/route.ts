import { NextResponse } from "next/server";
import {
  fetchNetworkApiJson,
  parseExplorerNetworkProfile,
} from "@/lib/server/network-proxy";

export const runtime = "nodejs";
export const dynamic = "force-dynamic";

export async function GET(request: Request) {
  const { searchParams } = new URL(request.url);
  const profile = parseExplorerNetworkProfile(searchParams.get("network"));
  const upstream = await fetchNetworkApiJson<Record<string, unknown>>(
    "/v1/storage/ipfs/status",
    undefined,
    profile,
  );
  return NextResponse.json(
    upstream.data ?? {
      enabled: false,
      ready: false,
      error: upstream.error ?? "IPFS status is unavailable",
    },
    {
      status: upstream.ok ? upstream.status : upstream.status || 503,
      headers: { "Cache-Control": "no-store, max-age=0" },
    },
  );
}
